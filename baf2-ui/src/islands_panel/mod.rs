//! Revamped Native Full-Frame In-Game Multi-Island & Travel Console (`ModalKind::Islands`, `B`).
//!
//! 100% Native Horizon Solar Pop architecture (`ADR-0021`):
//! - Left navigation rail with 4 focused tabs (`Mon Île`, `Mes Îles`, `Équipe & Accès` with live
//!   incoming request badge, `Voyages`) + pinned footer shortcuts (`Quêtes [J]`, `Succès [L]`,
//!   `Nouveautés [N]`, plus stealth `Staff [V]` only when `st.hud.staff.is_some()` — `DA-16`).
//! - Scrollable GPU-clipped right viewport (`#BDBDBD` stone chassis + `#141824` recessed industrial
//!   monitors) with native scrollbar and pinned 5-second destructive confirmation banner.
//! - Zero HTML `<dialog>`, fully bilingual FR/EN, `WASD` preserved outside active text inputs.

pub mod state;

mod my_islands;
mod overview;
mod team;
mod travel;

pub use state::{IslandInputField, IslandPanelAction, IslandPanelState};

use crate::{
    BX_AMBER, BX_CYAN, BX_DANGER_RED, BX_GOLD, BX_SAFE_GREEN, BX_SLIDER_BLUE, BX_TEXT_WHITE,
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_BG_INSET, MC_BORDER, MC_TEXT_DARK,
    MC_TEXT_SUB, SPR_TEXT_FIELD, SPR_TEXT_FIELD_HI, draw_bx_button, draw_bx_close_btn,
    draw_item_id, draw_mc_divider, draw_mc_panel_inset, draw_mc_window, draw_rect_outline,
    draw_scaled_text, draw_scrollbar, point_in, scaled_text_width, truncate_str,
};
use horizon_baf2_proto::{
    DEFAULT_ISLAND_ICON_ITEM, ISLAND_ICON_PRESETS, IslandAccessMode, IslandHubSnapshot,
    IslandProfileCard, UiAction,
};
use mod_api::{ClientHost, DrawContext, Text};

/// Renders the revamped adaptive 100% native Multi-Island Console (`ModalKind::Islands`, `B`).
pub fn render_islands_panel_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let hub_opt = st.hud.island_hub.clone();
    let active_card = hub_opt.as_ref().and_then(find_active_card);

    // Adaptive full-frame sizing respecting Smart TV 5% overscan & narrow viewports (`clamp_modal_rect`)
    let req_w = (sw - 14.0).clamp(320.0, 468.0);
    let req_h = (sh - 12.0).clamp(212.0, 278.0);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, req_w, req_h);
    let [x, y, w, h] = rect;

    draw_mc_window(draw, rect, "");

    // Top persistent identity header
    let active_icon = active_card
        .map(|c| c.icon_item.as_str())
        .unwrap_or(DEFAULT_ISLAND_ICON_ITEM);
    let active_name = active_card
        .map(|c| c.name.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            (!st.hud.active_island_name.is_empty()).then_some(st.hud.active_island_name.as_str())
        })
        .or_else(|| st.hud.islands.first().map(|i| i.name.as_str()))
        .unwrap_or_else(|| crate::i18n::tr(fr, "Mon Île", "My Island"));

    draw_item_id(host, draw, active_icon, [x + 8.0, y + 4.0], 14.0);
    let key_badge = crate::keybinds::key_badge(crate::keybinds::KEY_ISLANDS);
    let header_title_max = if w >= 420.0 { 24 } else { 16 };
    let title_str = truncate_str(active_name, header_title_max);
    draw_scaled_text(
        draw,
        &title_str,
        [x + 25.0, y + 7.0],
        0.88,
        MC_TEXT_DARK,
        false,
        false,
    );

    let mut bx = x + 29.0 + scaled_text_width(draw, &title_str, 0.88, false);
    if let Some(card) = active_card {
        let role_lbl = if card.is_owner {
            crate::i18n::tr(fr, "PROPRIO", "OWNER")
        } else {
            "CO-OP"
        };
        let role_bg = if card.is_owner { 0xFF4A3810 } else { 0xFF1A3A5C };
        let role_fg = if card.is_owner { BX_GOLD } else { BX_CYAN };
        if bx + 42.0 < x + w - 98.0 {
            bx += draw_badge(draw, bx, y + 6.5, role_lbl, role_bg, role_fg) + 3.0;
        }
        let (acc_bg, acc_fg) = access_mode_colors(card.access_mode);
        let acc_lbl = card.access_mode.label(fr);
        if bx + 54.0 < x + w - 82.0 {
            bx += draw_badge(draw, bx, y + 6.5, acc_lbl, acc_bg, acc_fg) + 3.0;
        }
    }
    if bx + 26.0 < x + w - 82.0 && !key_badge.is_empty() && key_badge != "?" {
        draw_scaled_text(
            draw,
            &format!("[{key_badge}]"),
            [bx, y + 7.5],
            0.70,
            MC_TEXT_SUB,
            false,
            false,
        );
    }

    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + w - 74.0, y + 4.5, 50.0, 14.0],
        "Sync",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::RequestIslandHub)),
    );
    draw_bx_close_btn(
        draw,
        buttons,
        mouse,
        [x + w - 19.0, y + 4.5, 13.0, 13.0],
        ButtonAction::CloseModScreen,
    );
    draw_mc_divider(draw, x + 8.0, y + 21.0, w - 16.0);

    // Left Navigation Rail + Pinned Footer Shortcuts
    let sidebar_w = if w >= 420.0 { 98.0 } else { 84.0 };
    let content_y = y + 25.0;
    let content_h = (h - 33.0).max(110.0);
    let sidebar_rect = [x + 8.0, content_y, sidebar_w, content_h];
    draw_mc_panel_inset(draw, sidebar_rect, Some(MC_BG_INSET), None);

    let pending_reqs = hub_opt
        .as_ref()
        .map(|h| h.pending_requests.len() as u16)
        .unwrap_or(u16::from(st.hud.pending_social_requests));
    let owned_cnt_lbl = hub_opt
        .as_ref()
        .map(|h| format!(" ({}/{})", h.owned_islands.len(), h.owned_max))
        .unwrap_or_default();

    let tab_defs: [(u8, String, bool); 4] = [
        (0, crate::i18n::tr(fr, "Mon Île", "My Island").to_owned(), false),
        (
            1,
            format!(
                "{}{}",
                crate::i18n::tr(fr, "Mes Îles", "Islands"),
                if sidebar_w >= 94.0 {
                    owned_cnt_lbl
                } else {
                    String::new()
                }
            ),
            false,
        ),
        (
            2,
            if pending_reqs > 0 {
                format!(
                    "{} ({})",
                    crate::i18n::tr(fr, "Équipe", "Team"),
                    pending_reqs
                )
            } else {
                crate::i18n::tr(fr, "Équipe & Accès", "Team & Access").to_owned()
            },
            pending_reqs > 0,
        ),
        (3, crate::i18n::tr(fr, "Voyages", "Travel").to_owned(), false),
    ];

    let tab_btn_h = 20.0;
    for (idx, (tid, lbl, has_alert)) in tab_defs.iter().enumerate() {
        let ty = sidebar_rect[1] + 4.0 + (idx as f32) * (tab_btn_h + 3.0);
        let active = st.islands_ui.tab == *tid;
        let style = if active {
            BxButtonStyle::ActiveTab
        } else if *has_alert {
            BxButtonStyle::PrimaryGold
        } else {
            BxButtonStyle::Secondary
        };
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [sidebar_rect[0] + 3.0, ty, sidebar_w - 6.0, tab_btn_h],
            lbl,
            style,
            false,
            Some(ButtonAction::IslandPanel(IslandPanelAction::SelectTab(*tid))),
        );
    }

    // Pinned Footer Shortcuts in Left Rail (Quests, Achievements, Patch Notes + stealth Staff)
    let is_staff = st.hud.staff.is_some();
    let footer_count = if is_staff { 4 } else { 3 };
    let footer_btn_h = if content_h >= 210.0 { 16.0 } else { 14.0 };
    let footer_gap = 2.5;
    let footer_total_h =
        (footer_count as f32) * footer_btn_h + ((footer_count - 1) as f32) * footer_gap;
    let footer_top = (sidebar_rect[1] + sidebar_rect[3] - footer_total_h - 4.0)
        .max(sidebar_rect[1] + 98.0);
    draw_mc_divider(
        draw,
        sidebar_rect[0] + 4.0,
        footer_top - 4.0,
        sidebar_w - 8.0,
    );

    let q_lbl = format!(
        "{} [{}]",
        crate::i18n::tr(fr, "Quêtes", "Quests"),
        crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS)
    );
    let a_lbl = format!(
        "{} [{}]",
        crate::i18n::tr(fr, "Succès", "Achiev."),
        crate::keybinds::key_badge(crate::keybinds::KEY_ACHIEVEMENTS)
    );
    let n_lbl = format!(
        "{} [{}]",
        crate::i18n::tr(fr, "Notes", "News"),
        crate::keybinds::key_badge(crate::keybinds::KEY_PATCH_NOTES)
    );
    let mut fy = footer_top;
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [sidebar_rect[0] + 3.0, fy, sidebar_w - 6.0, footer_btn_h],
        &q_lbl,
        BxButtonStyle::PrimaryBlue,
        false,
        Some(ButtonAction::Send(UiAction::OpenQuests)),
    );
    fy += footer_btn_h + footer_gap;
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [sidebar_rect[0] + 3.0, fy, sidebar_w - 6.0, footer_btn_h],
        &a_lbl,
        BxButtonStyle::PrimaryGold,
        false,
        Some(ButtonAction::Send(UiAction::OpenAchievements)),
    );
    fy += footer_btn_h + footer_gap;
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [sidebar_rect[0] + 3.0, fy, sidebar_w - 6.0, footer_btn_h],
        &n_lbl,
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::OpenPatchNotes),
    );
    if is_staff {
        fy += footer_btn_h + footer_gap;
        let s_lbl = format!(
            "Staff [{}]",
            crate::keybinds::key_badge(crate::keybinds::KEY_ADMIN_PANEL)
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [sidebar_rect[0] + 3.0, fy, sidebar_w - 6.0, footer_btn_h],
            &s_lbl,
            BxButtonStyle::PrimaryGold,
            false,
            Some(ButtonAction::OpenAdminPanel),
        );
    }

    // Right Content Viewport + Optional Pinned 5-second Destructive Confirmation Banner
    let confirm_h = if st.islands_ui.confirm_pending.is_some() {
        24.0
    } else {
        0.0
    };
    let pane_x = x + 12.0 + sidebar_w;
    let pane_w = (w - sidebar_w - 20.0).max(160.0);
    let viewport_h = (content_h - confirm_h - if confirm_h > 0.0 { 4.0 } else { 0.0 }).max(70.0);
    let viewport = [pane_x, content_y, pane_w, viewport_h];
    draw_mc_panel_inset(draw, viewport, Some(0xFFBDBDBD), None);
    st.modal_clip_rect = Some(viewport);

    let inner = [
        viewport[0] + 4.0,
        viewport[1] + 4.0,
        viewport[2] - 14.0,
        viewport[3] - 8.0,
    ];
    let scroll = st.modal_scroll.max(0.0);

    let _ = draw.push_clip([
        viewport[0] + 1.0,
        viewport[1] + 1.0,
        viewport[2] - 8.0,
        viewport[3] - 2.0,
    ]);
    let (content_total_h, tooltip) = match st.islands_ui.tab {
        0 => overview::render_overview_tab(
            host,
            draw,
            st,
            hub_opt.as_ref(),
            buttons,
            mouse,
            inner,
            viewport,
            scroll,
            fr,
        ),
        1 => my_islands::render_my_islands_tab(
            host,
            draw,
            st,
            hub_opt.as_ref(),
            buttons,
            mouse,
            inner,
            viewport,
            scroll,
            fr,
        ),
        2 => team::render_team_tab(
            draw,
            st,
            hub_opt.as_ref(),
            buttons,
            mouse,
            inner,
            viewport,
            scroll,
            fr,
        ),
        _ => travel::render_travel_tab(
            host,
            draw,
            st,
            hub_opt.as_ref(),
            buttons,
            mouse,
            inner,
            viewport,
            scroll,
            fr,
        ),
    };
    let _ = draw.pop_clip();

    st.modal_max_scroll = (content_total_h - inner[3]).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);
    draw_scrollbar(
        draw,
        [
            viewport[0] + viewport[2] - 7.0,
            viewport[1] + 2.0,
            5.0,
            viewport[3] - 4.0,
        ],
        st.modal_scroll,
        st.modal_max_scroll,
    );

    // Inline 5-second destructive confirmation banner pinned outside scroll clip
    if let Some((ref label, _, rem_ticks)) = st.islands_ui.confirm_pending.clone() {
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
            crate::i18n::tr(fr, "CONFIRMER", "CONFIRM"),
            BxButtonStyle::DangerRed,
            false,
            Some(ButtonAction::IslandPanel(IslandPanelAction::ExecuteConfirm)),
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [bar[0] + bar[2] - 48.0, bar[1] + 4.0, 44.0, 16.0],
            crate::i18n::tr(fr, "Annuler", "Cancel"),
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::IslandPanel(IslandPanelAction::CancelConfirm)),
        );
    }

    (rect, tooltip)
}

// =========================================================================
// SHARED CLIP-SAFE PRIMITIVES & HELPERS
// =========================================================================

pub(super) fn find_active_card(hub: &IslandHubSnapshot) -> Option<&IslandProfileCard> {
    hub.owned_islands
        .iter()
        .chain(hub.coop_islands.iter())
        .find(|c| c.is_active || c.island_id == hub.active_island_id)
}

pub(super) fn access_mode_colors(mode: IslandAccessMode) -> (u32, u32) {
    match mode {
        IslandAccessMode::Private => (0xFF4A1A1A, 0xFFFFB0B0),
        IslandAccessMode::Request => (0xFF1A3A5C, BX_CYAN),
        IslandAccessMode::Open => (0xFF163D24, BX_SAFE_GREEN),
    }
}

pub(super) fn fmt_countdown(secs: u64) -> String {
    if secs == 0 {
        return "0m".to_owned();
    }
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

pub(super) fn rect_visible_in(rect: [f32; 4], clip: [f32; 4]) -> bool {
    rect[1] + rect[3] >= clip[1] && rect[1] <= clip[1] + clip[3]
}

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
    let eff_mouse = if point_in(mouse, clip) {
        mouse
    } else {
        [-9999.0, -9999.0]
    };
    draw_bx_button(
        draw,
        &mut Vec::new(),
        eff_mouse,
        rect,
        label,
        style,
        disabled,
        None,
    );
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
    ui_action: UiAction,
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
        Some(ButtonAction::IslandPanel(IslandPanelAction::RequestConfirm {
            label: confirm_label,
            action: ui_action,
        })),
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_island_input(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    clip: [f32; 4],
    rect: [f32; 4],
    field: IslandInputField,
    value: &str,
    placeholder: &str,
    focused: bool,
    tick: u32,
) {
    if !rect_visible_in(rect, clip) {
        return;
    }
    let eff_mouse = if point_in(mouse, clip) {
        mouse
    } else {
        [-9999.0, -9999.0]
    };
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
        if value.is_empty() {
            0xFF9E9E9E
        } else {
            BX_TEXT_WHITE
        },
        false,
        true,
    );
    if let Some(hr) = clip_hit_rect(rect, clip) {
        buttons.push(HitButton {
            rect: hr,
            kind: ButtonAction::IslandPanel(IslandPanelAction::FocusInput(field)),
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
            Some(ButtonAction::IslandPanel(IslandPanelAction::ClearInput(field))),
        );
    }
}

/// Renders the 12-item native emblem selector grid (`ISLAND_ICON_PRESETS`) inside a drawer.
/// Returns the height consumed (`px`).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_icon_picker_grid(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    clip: [f32; 4],
    x: f32,
    y: f32,
    w: f32,
    selected_icon: &str,
    for_edit: bool,
) -> f32 {
    let cols = if w >= 250.0 { 12usize } else { 6usize };
    let gap = 3.0;
    let cell = ((w - gap * (cols as f32 - 1.0)) / cols as f32)
        .clamp(16.0, 22.0)
        .floor();
    let rows = ISLAND_ICON_PRESETS.len().div_ceil(cols);
    let eff_mouse = if point_in(mouse, clip) {
        mouse
    } else {
        [-9999.0, -9999.0]
    };
    for (idx, &(item_id, _, _)) in ISLAND_ICON_PRESETS.iter().enumerate() {
        let col = (idx % cols) as f32;
        let row = (idx / cols) as f32;
        let cr = [x + col * (cell + gap), y + row * (cell + gap), cell, cell];
        if !rect_visible_in(cr, clip) {
            continue;
        }
        let sel = item_id == selected_icon;
        let hov = point_in(eff_mouse, cr);
        draw.fill(
            cr,
            if sel {
                0xFF2B2210
            } else if hov {
                0xFF222A3A
            } else {
                0xFF141824
            },
        );
        draw_rect_outline(
            draw,
            cr,
            1.0,
            if sel {
                BX_GOLD
            } else if hov {
                BX_SLIDER_BLUE
            } else {
                0xFF3A4256
            },
        );
        let pad = ((cell - 14.0) * 0.5).max(1.0);
        draw_item_id(host, draw, item_id, [cr[0] + pad, cr[1] + pad], 14.0);
        if let Some(hr) = clip_hit_rect(cr, clip) {
            let act = if for_edit {
                IslandPanelAction::SetEditIcon(item_id.to_owned())
            } else {
                IslandPanelAction::SetCreateIcon(item_id.to_owned())
            };
            buttons.push(HitButton {
                rect: hr,
                kind: ButtonAction::IslandPanel(act),
            });
        }
    }
    (rows as f32) * (cell + gap) - gap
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
    draw_rect_outline(draw, [x, y, w, 10.0], 1.0, 0xFF10131C);
    draw_scaled_text(draw, text, [x + 3.5, y + 2.5], 0.62, fg, true, true);
    w
}

pub(super) fn draw_amber_banner(
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    rect: [f32; 4],
    text: &str,
) {
    if !rect_visible_in(rect, clip) {
        return;
    }
    draw.fill(rect, 0xFF342710);
    draw_rect_outline(draw, rect, 1.0, BX_AMBER);
    draw.fill([rect[0] + 1.0, rect[1] + 1.0, 2.5, rect[3] - 2.0], BX_GOLD);
    let max_ch = (((rect[2] - 12.0).max(30.0)) / 3.9).floor() as usize;
    draw_scaled_text(
        draw,
        &truncate_str(text, max_ch),
        [rect[0] + 7.0, rect[1] + (rect[3] - 6.0) * 0.5],
        0.65,
        0xFFFFF3CC,
        false,
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_panel_state_typing_escape_and_confirm_lifecycle() {
        let mut st = IslandPanelState::default();
        assert!(!st.is_typing());
        let mut scroll = 12.0;
        let mut out = Vec::new();

        // Opening Create drawer focuses CreateName cleanly
        st.handle_action(IslandPanelAction::ToggleCreateDrawer, &mut scroll, &mut out);
        assert!(st.create_open);
        assert_eq!(st.focused, IslandInputField::CreateName);
        assert!(st.is_typing());

        for ch in "Usine Alpha".chars() {
            assert!(st.handle_char(ch, &mut scroll));
        }
        assert_eq!(st.create_name, "Usine Alpha");

        // Escape unfocuses first, second Escape closes drawer, third returns false (modal close)
        assert!(st.handle_key("key.keyboard.escape", &mut scroll, &mut out));
        assert!(!st.is_typing());
        assert!(st.create_open);
        assert!(st.handle_key("key.keyboard.escape", &mut scroll, &mut out));
        assert!(!st.create_open);
        assert!(!st.handle_key("key.keyboard.escape", &mut scroll, &mut out));

        // Join code auto-uppercases and strips spaces/punctuation
        st.handle_action(
            IslandPanelAction::FocusInput(IslandInputField::JoinCode),
            &mut scroll,
            &mut out,
        );
        for ch in "ab 12-cd!".chars() {
            st.handle_char(ch, &mut scroll);
        }
        assert_eq!(st.join_code, "AB12-CD");
        assert!(st.handle_key("key.keyboard.enter", &mut scroll, &mut out));
        assert!(matches!(
            out.last(),
            Some(UiAction::JoinCoopCode { code }) if code == "AB12-CD"
        ));

        // 5-second destructive confirm banner expires cleanly
        st.handle_action(
            IslandPanelAction::RequestConfirm {
                label: "Supprimer Test ?".into(),
                action: UiAction::DeleteIsland {
                    island_id: "isl-1".into(),
                },
            },
            &mut scroll,
            &mut out,
        );
        assert!(st.confirm_pending.is_some());
        for _ in 0..100 {
            st.tick();
        }
        assert!(st.confirm_pending.is_none());
    }
}
