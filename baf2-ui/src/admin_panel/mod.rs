//! Native Full-Frame In-Game Staff & Admin Lab Console (`ModalKind::AdminPanel`, default `V`)
//! and Discreet Amber Staff HUD Status Pill (`ADR-0018`).
//!
//! Clean 7-Tab Scope Architecture (zero numeric clutter, zero duplicate controls):
//! - `0: Moi`       (Personal Staff session, quick nav, 3D debug, personal skies & Anti-Reset Vault)
//! - `1: Joueurs`   (Live roster, neutral targeting, InvSee 9x4, Sanctions & Player Achievements)
//! - `2: Reports`   (Bidirectional `/report` v2 queue with chat evidence)
//! - `3: Admin Lab` (6 testing zones, presets, kits, sim control, 8 clone slots & guests)
//! - `4: Spawner`   (Quarantine Lab Spawner & Audited Recovery Chest Grant with inline target picker)
//! - `5: Îles`      (Islands browser, snapshots/rollback, Core Tier & Quests)
//! - `6: Serveur`   (Staff Chat `/sc`, Slowmode, global kill switches, global weather, Wilds & HUD alerts)

pub mod state;

mod islands;
mod lab;
mod me;
mod moderation;
mod spawner;
mod world_ops;

pub use state::{AdminAction, AdminConsoleState, AdminInputField};

use crate::{
    BX_AMBER, BX_DANGER_RED, BX_GOLD, BX_SAFE_GREEN, BX_TEXT_WHITE, ButtonAction, BxButtonStyle,
    ClientUiState, HitButton, MC_BG_INSET, MC_BORDER, MC_MONITOR_BG, MC_TEXT_DARK, MC_TEXT_SUB,
    SPR_TEXT_FIELD, SPR_TEXT_FIELD_HI, draw_bx_button, draw_bx_close_btn, draw_mc_divider,
    draw_mc_monitor, draw_mc_panel_inset, draw_mc_window, draw_rect_outline, draw_scaled_text,
    draw_scrollbar, point_in, scaled_text_width, truncate_str,
};
use horizon_baf2_proto::{AdminUiAction, HudSync, StaffHudState, StaffRole, UiAction};
use mod_api::{ClientHost, DrawContext, Text};

/// Returns the ordered `(tab_id, label)` sidebar sections visible for `role`.
/// Players receive an empty list; Moderators see 5 sections; Admins see all 7 sections.
/// Tab `0` (`Moi`) is always the default landing view.
pub fn visible_tabs_for_role(role: StaffRole) -> Vec<(u8, &'static str)> {
    match role {
        StaffRole::Player => Vec::new(),
        StaffRole::Moderator => vec![
            (0, "Moi"),
            (1, "Joueurs"),
            (2, "Reports"),
            (3, "Admin Lab"),
            (6, "Serveur"),
        ],
        StaffRole::Admin => vec![
            (0, "Moi"),
            (1, "Joueurs"),
            (2, "Reports"),
            (3, "Admin Lab"),
            (4, "Spawner"),
            (5, "Îles"),
            (6, "Serveur"),
        ],
    }
}

/// Builds the concise Staff HUD pill label when any Staff state is active (`None` otherwise).
/// Honors `staff_pill_mode`: `0 = Full`, `1 = Compact`, `2 = Hidden`.
pub fn staff_pill_text_for_mode(
    staff: &StaffHudState,
    pill_mode: u8,
    key_badge: &str,
) -> Option<String> {
    if !staff.role.is_staff() || pill_mode >= 2 {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if staff.staff_mode {
        parts.push("STAFF".into());
    }
    if staff.vanished {
        parts.push(if pill_mode == 1 { "VSH".into() } else { "VANISH".into() });
    }
    if staff.god_mode && pill_mode == 0 {
        parts.push("GOD".into());
    }
    if staff.edit_override_secs > 0 {
        parts.push(format!("EDIT {}s", staff.edit_override_secs));
    }
    if staff.in_admin_lab {
        if pill_mode == 1 {
            parts.push("LAB".into());
        } else {
            let z = staff
                .lab_zone
                .map(|z| z.key().to_uppercase())
                .unwrap_or_else(|| "HUB".into());
            parts.push(format!("LAB:{z}"));
        }
    }
    if parts.is_empty() {
        return None;
    }
    if !key_badge.is_empty() && key_badge != "?" {
        parts.push(key_badge.to_owned());
    }
    Some(parts.join(" · "))
}

pub fn staff_pill_text(staff: &StaffHudState) -> Option<String> {
    let mode = horizon_os::minefactory_options().staff_pill_mode;
    let badge = crate::keybinds::key_badge(crate::keybinds::KEY_ADMIN_PANEL);
    staff_pill_text_for_mode(staff, mode, &badge)
}

pub(crate) fn staff_hud_pill_y(has_alert: bool, has_waila: bool, touch_mode: bool) -> f32 {
    if has_alert {
        if touch_mode { 76.0 } else { 48.0 }
    } else if has_waila {
        if touch_mode { 60.0 } else { 30.0 }
    } else if touch_mode {
        34.0
    } else {
        4.0
    }
}

/// Renders the discreet amber Staff status pill top-center ONLY when Staff has active flags.
/// Shifts below Touch HUD top bar, WAILA, and Alert Banner so top-center elements never overlap.
pub fn render_staff_hud_pill(draw: &mut dyn DrawContext, hud: &HudSync, sw: f32) {
    let Some(ref staff) = hud.staff else {
        return;
    };
    let Some(raw_txt) = staff_pill_text(staff) else {
        return;
    };
    let max_chars = (((sw - 32.0).max(48.0)) / 4.4).floor() as usize;
    let txt = truncate_str(&raw_txt, max_chars.max(12));
    let tw = (scaled_text_width(draw, &txt, 0.72, true) + 16.0).min(sw - 16.0);
    let tx = ((sw - tw) * 0.5).floor();
    let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
    let ty = staff_hud_pill_y(hud.alert_banner.is_some(), hud.waila.is_some(), touch_mode);
    draw.fill([tx, ty, tw, 14.0], 0xD82A1E08);
    draw_rect_outline(draw, [tx, ty, tw, 14.0], 1.0, BX_AMBER);
    draw.fill([tx + 1.0, ty + 1.0, 2.5, 12.0], BX_GOLD);
    draw_scaled_text(draw, &txt, [tx + 7.5, ty + 3.5], 0.72, 0xFFFFF3CC, true, true);
}

/// Renders the full-frame adaptive 100% native Minecraft Admin Console V2 (`V`).
pub fn render_admin_panel_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let Some(staff) = st.hud.staff.clone() else {
        return ([0.0, 0.0, 0.0, 0.0], None);
    };
    let tabs = visible_tabs_for_role(staff.role);
    if tabs.is_empty() {
        return ([0.0, 0.0, 0.0, 0.0], None);
    }
    if !tabs.iter().any(|(id, _)| *id == st.admin_tab) {
        st.admin_tab = tabs[0].0;
    }
    if let Some(ref vault) = staff.admin_vault {
        st.admin.sync_vault_toggles_once(vault);
    }

    // Adaptive full-frame window sizing (never overflows small viewports)
    let w = (sw - 14.0).clamp(320.0, 476.0).min(sw - 6.0).floor();
    let h = (sh - 12.0).clamp(212.0, 286.0).min(sh - 6.0).floor();
    let x = ((sw - w) * 0.5).floor();
    let y = ((sh - h) * 0.5).floor();
    let rect = [x, y, w, h];

    let role_lbl = if staff.role.is_admin() { "ADMIN" } else { "MODÉRATEUR" };
    let key_badge = crate::keybinds::key_badge(crate::keybinds::KEY_ADMIN_PANEL);
    draw_mc_window(draw, rect, "");
    draw_scaled_text(
        draw,
        &format!("Minefactory Staff · {role_lbl} [{key_badge}]"),
        [x + 10.0, y + 6.5],
        0.88,
        MC_TEXT_DARK,
        false,
        false,
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + w - 76.0, y + 4.5, 52.0, 14.0],
        "Sync",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::RequestSync)),
    );
    draw_bx_close_btn(
        draw,
        buttons,
        mouse,
        [x + w - 19.0, y + 4.5, 13.0, 13.0],
        ButtonAction::CloseModScreen,
    );
    draw_mc_divider(draw, x + 8.0, y + 20.0, w - 16.0);

    // Recessed dark telemetry strip (`#141824`)
    let mon = [x + 8.0, y + 23.0, w - 16.0, 18.0];
    draw_mc_monitor(draw, mon, Some(BX_GOLD));
    let tps_col = if staff.server_tps >= 18.0 {
        BX_SAFE_GREEN
    } else if staff.server_tps >= 15.0 {
        BX_AMBER
    } else {
        BX_DANGER_RED
    };
    let tps_txt = format!("TPS {:.1} ({:.1}ms)", staff.server_tps, staff.tick_ms_avg);
    draw_scaled_text(draw, &tps_txt, [mon[0] + 6.0, mon[1] + 5.0], 0.70, tps_col, true, true);
    let meta_x = mon[0] + 12.0 + scaled_text_width(draw, &tps_txt, 0.70, true);
    let meta_avail = (mon[0] + mon[2] - meta_x - 6.0).max(24.0);
    let meta_max_chars = ((meta_avail / 4.2).floor() as usize).max(10);
    let meta_txt = format!(
        "Joueurs: {} · Îles: {} · Reports: {} · Quar.: {} · Lab: {}",
        staff.online_players,
        staff.active_islands,
        staff.open_reports,
        staff.quarantined_islands,
        if staff.lab_open { "OUVERT" } else { "FERMÉ" }
    );
    draw_scaled_text(
        draw,
        &truncate_str(&meta_txt, meta_max_chars),
        [meta_x, mon[1] + 5.0],
        0.68,
        BX_TEXT_WHITE,
        false,
        true,
    );

    // Left sidebar (`88px` wide) + Main content pane on the right
    let sidebar_w = if w >= 410.0 { 90.0 } else { 78.0 };
    let content_y = y + 45.0;
    let content_h = (h - 53.0).max(90.0);
    let sidebar_rect = [x + 8.0, content_y, sidebar_w, content_h];
    draw_mc_panel_inset(draw, sidebar_rect, Some(MC_BG_INSET), None);

    let btn_h = ((content_h - 10.0 - (tabs.len() as f32 - 1.0) * 3.0) / (tabs.len() as f32))
        .clamp(15.0, 21.0)
        .floor();
    for (idx, &(tab_id, lbl)) in tabs.iter().enumerate() {
        let ty = sidebar_rect[1] + 4.0 + (idx as f32) * (btn_h + 3.0);
        let active = st.admin_tab == tab_id;
        let dyn_lbl = if tab_id == 2 && staff.open_reports > 0 {
            format!("Reports ({})", staff.open_reports)
        } else {
            lbl.to_owned()
        };
        let style = if active {
            BxButtonStyle::ActiveTab
        } else if tab_id == 2 && staff.open_reports > 0 {
            BxButtonStyle::PrimaryGold
        } else if tab_id == 6 && staff.role.is_admin() && (!staff.trade_enabled || !staff.recovery_claim_enabled) {
            BxButtonStyle::DangerRed
        } else {
            BxButtonStyle::Secondary
        };
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [sidebar_rect[0] + 3.0, ty, sidebar_w - 6.0, btn_h],
            &dyn_lbl,
            style,
            false,
            Some(ButtonAction::SelectAdminTab(tab_id)),
        );
    }

    // Reserve bottom space for inline 5-second destructive confirmation banner when active
    let confirm_h = if st.admin.confirm_pending.is_some() { 24.0 } else { 0.0 };
    let pane_x = x + 12.0 + sidebar_w;
    let pane_w = (w - sidebar_w - 20.0).max(160.0);
    let viewport_h = (content_h - confirm_h - if confirm_h > 0.0 { 4.0 } else { 0.0 }).max(70.0);
    let viewport = [pane_x, content_y, pane_w, viewport_h];
    draw_mc_panel_inset(draw, viewport, Some(0xFFBDBDBD), None);
    st.modal_clip_rect = Some(viewport);

    // Inner clipped scrollable region (reserves 7px right gutter for native scroller)
    let inner = [viewport[0] + 4.0, viewport[1] + 4.0, viewport[2] - 14.0, viewport[3] - 8.0];
    let scroll = st.modal_scroll.max(0.0);

    let _ = draw.push_clip([viewport[0] + 1.0, viewport[1] + 1.0, viewport[2] - 8.0, viewport[3] - 2.0]);
    let (content_total_h, tooltip) = match st.admin_tab {
        0 => me::render_me_tab(draw, &staff, st, buttons, mouse, inner, viewport, scroll),
        1 => moderation::render_players_tab(host, draw, &staff, st, buttons, mouse, inner, viewport, scroll),
        2 => moderation::render_reports_tab(draw, &staff, st, buttons, mouse, inner, viewport, scroll),
        3 => lab::render_lab_tab(draw, &staff, st, buttons, mouse, inner, viewport, scroll),
        4 => spawner::render_spawner_tab(host, draw, &staff, st, buttons, mouse, inner, viewport, scroll),
        5 => islands::render_islands_tab(host, draw, &staff, st, buttons, mouse, inner, viewport, scroll),
        _ => world_ops::render_server_tab(draw, &staff, st, buttons, mouse, inner, viewport, scroll),
    };
    let _ = draw.pop_clip();

    st.modal_max_scroll = (content_total_h - inner[3]).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);
    draw_scrollbar(
        draw,
        [viewport[0] + viewport[2] - 7.0, viewport[1] + 2.0, 5.0, viewport[3] - 4.0],
        st.modal_scroll,
        st.modal_max_scroll,
    );

    // Inline 5-second destructive confirmation banner pinned outside scroll clip
    if let Some((ref label, _, rem_ticks)) = st.admin.confirm_pending.clone() {
        let bar = [pane_x, content_y + viewport_h + 4.0, pane_w, 24.0];
        draw.fill(bar, 0xFF3A1214);
        draw_rect_outline(draw, bar, 1.0, BX_DANGER_RED);
        draw.fill([bar[0] + 1.0, bar[1] + 1.0, 3.0, bar[3] - 2.0], BX_DANGER_RED);
        let secs = ((rem_ticks as f32) / 20.0).ceil() as u16;
        let max_ch = (((bar[2] - 122.0).max(40.0)) / 4.2).floor() as usize;
        draw_scaled_text(
            draw,
            &truncate_str(&format!("⚠ {} ({secs}s)", label), max_ch),
            [bar[0] + 7.0, bar[1] + 8.0],
            0.70,
            0xFFFFE4E0,
            true,
            true,
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [bar[0] + bar[2] - 114.0, bar[1] + 4.0, 62.0, 16.0],
            "CONFIRMER",
            BxButtonStyle::DangerRed,
            false,
            Some(ButtonAction::Admin(AdminAction::ExecuteConfirm)),
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [bar[0] + bar[2] - 48.0, bar[1] + 4.0, 44.0, 16.0],
            "Annuler",
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Admin(AdminAction::CancelConfirm)),
        );
    }

    (rect, tooltip)
}

// =========================================================================
// SHARED ADMIN CONSOLE V2 PRIMITIVES (CLIP-SAFE)
// =========================================================================

/// Returns true if a vertically scrolled widget overlaps the visible viewport.
pub(super) fn rect_visible_in(rect: [f32; 4], clip: [f32; 4]) -> bool {
    rect[1] + rect[3] >= clip[1] && rect[1] <= clip[1] + clip[3]
}

/// Returns true if a scrolled button's center falls inside the visible viewport so offscreen
/// clipped widgets never intercept mouse clicks outside the scroll pane.
pub(super) fn clip_hit_rect(rect: [f32; 4], clip: [f32; 4]) -> Option<[f32; 4]> {
    let top = rect[1].max(clip[1]);
    let bot = (rect[1] + rect[3]).min(clip[1] + clip[3]);
    if bot - top < 2.0 {
        return None;
    }
    Some([rect[0], top, rect[2], bot - top])
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_clipped_button(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    clip: [f32; 4],
    rect: [f32; 4],
    label: &str,
    style: BxButtonStyle,
    disabled: bool,
    action: Option<ButtonAction>,
) {
    if !rect_visible_in(rect, clip) {
        return;
    }
    let hit = if !disabled {
        clip_hit_rect(rect, clip).zip(action)
    } else {
        None
    };
    let eff_mouse = if point_in(mouse, clip) { mouse } else { [-9999.0, -9999.0] };
    draw_bx_button(draw, &mut Vec::new(), eff_mouse, rect, label, style, disabled, None);
    if let Some((hr, act)) = hit {
        buttons.push(HitButton { rect: hr, kind: act });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_clipped_confirm_button(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    clip: [f32; 4],
    rect: [f32; 4],
    label: &str,
    style: BxButtonStyle,
    disabled: bool,
    confirm_label: String,
    admin_action: AdminUiAction,
) {
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        rect,
        label,
        style,
        disabled,
        Some(ButtonAction::Admin(AdminAction::RequestConfirm {
            label: confirm_label,
            action: admin_action,
        })),
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_admin_input(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    clip: [f32; 4],
    rect: [f32; 4],
    field: AdminInputField,
    value: &str,
    placeholder: &str,
    focused: bool,
    tick: u32,
) {
    if !rect_visible_in(rect, clip) {
        return;
    }
    let eff_mouse = if point_in(mouse, clip) { mouse } else { [-9999.0, -9999.0] };
    let sprite = if focused || point_in(eff_mouse, rect) {
        SPR_TEXT_FIELD_HI
    } else {
        SPR_TEXT_FIELD
    };
    draw.fill(rect, MC_BORDER);
    draw.gui_nine_slice(sprite, rect, 0xFFFFFFFF);
    let disp = if value.is_empty() {
        if focused && (tick / 10).is_multiple_of(2) {
            "|".to_owned()
        } else {
            placeholder.to_owned()
        }
    } else if focused && (tick / 10).is_multiple_of(2) {
        format!("{value}|")
    } else {
        value.to_owned()
    };
    let max_ch = ((rect[2] - 20.0) / 4.2).max(8.0) as usize;
    draw_scaled_text(
        draw,
        &truncate_str(&disp, max_ch),
        [rect[0] + 4.5, rect[1] + (rect[3] - 6.0) * 0.5],
        0.72,
        if value.is_empty() { 0xFF9E9E9E } else { BX_TEXT_WHITE },
        false,
        true,
    );
    if let Some(hr) = clip_hit_rect(rect, clip) {
        buttons.push(HitButton {
            rect: hr,
            kind: ButtonAction::Admin(AdminAction::FocusInput(field)),
        });
    }
    if !value.is_empty() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [rect[0] + rect[2] - 13.0, rect[1] + 1.0, 12.0, rect[3] - 2.0],
            "×",
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Admin(AdminAction::ClearInput(field))),
        );
    }
}

pub(super) fn draw_section_title(
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    x: f32,
    y: f32,
    title: &str,
) {
    if y + 10.0 < clip[1] || y > clip[1] + clip[3] {
        return;
    }
    draw_scaled_text(draw, title, [x, y], 0.74, MC_TEXT_DARK, true, false);
}

pub(super) fn draw_badge(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    text: &str,
    bg: u32,
    fg: u32,
) -> f32 {
    let w = (scaled_text_width(draw, text, 0.62, true) + 7.0).ceil();
    draw.fill([x, y, w, 10.0], bg);
    draw_rect_outline(draw, [x, y, w, 10.0], 0.8, 0x44000000);
    draw_scaled_text(draw, text, [x + 3.5, y + 2.2], 0.62, fg, true, true);
    w
}

/// Renders 1-click contextual quick reason chips in a compact wrapping flow; returns height consumed.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_quick_reason_chips(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    clip: [f32; 4],
    x: f32,
    y: f32,
    w: f32,
    reasons: &[&str],
    active_reason: &str,
    target_field: AdminInputField,
) -> f32 {
    let mut cx = x;
    let mut cy = y;
    let chip_h = 13.0;
    for &reason in reasons {
        let short = truncate_str(reason, 22);
        let cw = (scaled_text_width(draw, &short, 0.64, false) + 10.0).clamp(44.0, w);
        if cx > x && cx + cw > x + w {
            cx = x;
            cy += chip_h + 2.0;
        }
        let selected = active_reason.eq_ignore_ascii_case(reason);
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [cx, cy, cw, chip_h],
            &short,
            if selected { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Admin(AdminAction::SetContextReason {
                field: target_field,
                value: reason.to_owned(),
            })),
        );
        cx += cw + 3.0;
    }
    (cy - y) + chip_h
}

pub(super) fn draw_empty_monitor(
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    rect: [f32; 4],
    msg: &str,
) {
    if !rect_visible_in(rect, clip) {
        return;
    }
    draw.fill(rect, MC_MONITOR_BG);
    draw_rect_outline(draw, rect, 1.0, 0xFF333F59);
    draw_scaled_text(draw, msg, [rect[0] + 6.0, rect[1] + 6.0], 0.68, MC_TEXT_SUB.max(0xFFA6B2C8), false, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_tabs_strictly_hide_panel_from_players_and_put_moi_first() {
        assert!(visible_tabs_for_role(StaffRole::Player).is_empty());
        let mod_tabs = visible_tabs_for_role(StaffRole::Moderator);
        assert_eq!(mod_tabs.len(), 5);
        assert_eq!(mod_tabs[0], (0, "Moi"));
        assert_eq!(mod_tabs.last().copied(), Some((6, "Serveur")));
        assert!(!mod_tabs.iter().any(|(id, _)| *id == 4 || *id == 5));

        let admin_tabs = visible_tabs_for_role(StaffRole::Admin);
        assert_eq!(admin_tabs.len(), 7);
        assert_eq!(admin_tabs[0], (0, "Moi"));
        assert_eq!(admin_tabs.last().copied(), Some((6, "Serveur")));
    }

    #[test]
    fn isolated_reasons_and_vault_toggles_do_not_leak_between_tabs() {
        let mut st = AdminConsoleState::default();
        let mut tab = 2u8;
        let mut scroll = 0.0;
        let mut out = Vec::new();
        st.handle_action(
            AdminAction::SetContextReason {
                field: AdminInputField::ReportNote,
                value: "Faux positif".into(),
            },
            &mut tab,
            &mut scroll,
            &mut out,
        );
        assert_eq!(st.report_note, "Faux positif");
        assert!(st.island_reason.is_empty());
        assert!(st.sanction_reason.is_empty());
        assert!(st.recovery_reason.is_empty());

        st.handle_action(AdminAction::ToggleVaultOpt(4), &mut tab, &mut scroll, &mut out);
        assert!(!st.vault_save_island);
        st.handle_action(AdminAction::SaveAdminVaultNow, &mut tab, &mut scroll, &mut out);
        assert!(matches!(
            out.as_slice(),
            [UiAction::Admin(AdminUiAction::SaveAdminVault { save_island: false, save_inventory: true, .. })]
        ));
    }

    #[test]
    fn staff_hud_pill_is_hidden_for_players_and_idle_staff() {
        let mut s = StaffHudState {
            role: StaffRole::Player,
            staff_mode: true,
            ..Default::default()
        };
        assert!(staff_pill_text_for_mode(&s, 0, "V").is_none());

        s.role = StaffRole::Moderator;
        s.staff_mode = false;
        assert!(staff_pill_text_for_mode(&s, 0, "V").is_none());

        s.staff_mode = true;
        s.vanished = true;
        s.in_admin_lab = true;
        s.lab_zone = Some(horizon_baf2_proto::AdminLabZone::Sandbox);
        let txt = staff_pill_text_for_mode(&s, 0, "V").expect("active staff pill");
        assert!(txt.contains("STAFF") && txt.contains("VANISH") && txt.contains("LAB:SANDBOX") && txt.contains("V"));

        let compact = staff_pill_text_for_mode(&s, 1, "F8").expect("compact staff pill");
        assert!(compact.contains("STAFF") && compact.contains("VSH") && compact.contains("LAB") && compact.contains("F8"));

        assert!(staff_pill_text_for_mode(&s, 2, "V").is_none());
    }

    #[test]
    fn inline_destructive_confirmation_ticks_down_and_respects_bypass() {
        let mut st = AdminConsoleState::default();
        let mut out = Vec::new();
        st.request_or_send_destructive("Reset Île".into(), AdminUiAction::TriggerWildsReset, true, &mut out);
        assert!(out.is_empty());
        assert!(st.confirm_pending.is_some());
        for _ in 0..100 {
            st.tick();
        }
        assert!(st.confirm_pending.is_none());

        st.request_or_send_destructive("Reset Direct".into(), AdminUiAction::TriggerWildsReset, false, &mut out);
        assert_eq!(out.len(), 1);
        assert!(st.confirm_pending.is_none());
    }

    #[test]
    fn admin_input_typing_and_enter_send_staff_chat() {
        let mut st = AdminConsoleState::default();
        let mut scroll = 12.0;
        let mut out = Vec::new();
        st.focused = AdminInputField::StaffChat;
        for ch in "Salut".chars() {
            assert!(st.handle_char(ch, &mut scroll));
        }
        assert_eq!(st.staff_chat_input, "Salut");
        assert!(st.handle_key("key.keyboard.backspace", &mut scroll, &mut out));
        assert_eq!(st.staff_chat_input, "Salu");
        assert!(st.handle_key("key.keyboard.enter", &mut scroll, &mut out));
        assert!(st.staff_chat_input.is_empty());
        assert!(!st.is_typing());
        assert!(matches!(
            out.as_slice(),
            [UiAction::Admin(AdminUiAction::SendStaffChat(m))] if m == "Salu"
        ));
    }

    #[test]
    fn staff_hud_pill_clears_touch_bar_waila_and_alert_banner() {
        assert_eq!(staff_hud_pill_y(false, false, false), 4.0);
        assert_eq!(staff_hud_pill_y(false, true, false), 30.0);
        assert_eq!(staff_hud_pill_y(true, false, false), 48.0);
        assert_eq!(staff_hud_pill_y(false, false, true), 34.0);
        assert_eq!(staff_hud_pill_y(false, true, true), 60.0);
        assert_eq!(staff_hud_pill_y(true, false, true), 76.0);
    }

    #[test]
    fn spawner_catalog_populates_from_baf2_proto_and_filters_by_category() {
        let items = spawner::spawner_catalog();
        assert!(items.len() >= 40, "expected rich SSOT spawner catalog, got {}", items.len());
        assert!(items.iter().any(|i| i.id == "baf2:homestead_core"));
        assert!(items.iter().any(|i| i.category == 1), "Machines category non-empty");
        assert!(items.iter().any(|i| i.category == 6), "Vanilla category non-empty");
    }
}
