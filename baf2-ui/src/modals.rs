//! Minefactory — 100% Native Horizon / Minecraft `ModScreen` Modals (ZERO Inventory Clutter).
//!
//! Renders all 15 standalone modals in authentic `#C6C6C6` stone-grey beveled Minecraft windows
//! with `draw.blur_behind()`, real vanilla nine-slice widgets (`widget/button`, `widget/text_field`,
//! `widget/slider`, `widget/checkbox`, `widget/scroller`), `#8B8B8B` recessed slots, subtle stone `[×]`,
//! AND recessed dark industrial monitors (`#141824` Mekanism/Create/AE2 style) for luminous telemetry:
//! - **4 Telemetry Modals (`#C6C6C6` frame + `#141824` monitors)**: `Reactor` (Plan + Running),
//!   `Collider` (7×7 radar + beams + cards), `Battery` (Plan + Running), `IslandPower`, `WaterNetwork`.
//! - **5 Dedicated Crafting Benches (`Bench`)**: Each shows STRICTLY its own recipes (NO top switcher tabs),
//!   native `widget/text_field`, 6-col `#8B8B8B` slot grid (red-tinted even when selected if uncraftable!).
//! - **9 Pure Stone Modals**: `WirelessTerminal`, `Quests` (15 tiers + native `widget/checkbox` 3D Guide),
//!   `Condenser`, `HomesteadCore`, `StarForge`, `Silo`, `SortingGate`, `DropPad`, `Islands`.

mod core_moves;

use crate::{
    BX_AMBER, BX_CARD_BORDER, BX_CELL_AIR, BX_CELL_GRAPHITE, BX_CELL_U_COOL, BX_CELL_U_MED,
    BX_CELL_U_WARM, BX_CELL_WATER, BX_CRYO, BX_CYAN, BX_DANGER_RED, BX_DRAIN_ORANGE, BX_GOLD,
    BX_HEAT_AMBER, BX_HEAT_BLUE, BX_HEAT_ORANGE, BX_HEAT_RED, BX_LIME, BX_SAFE_GREEN, BX_SCRIM,
    BX_SLIDER_BLUE, BX_STROKE_DARK, BX_SURPLUS_GREEN, BX_TEXT_MUTED, BX_TEXT_WHITE, ButtonAction,
    BxButtonStyle, ClientUiState, HitButton, MC_AMBER_DARK, MC_BG_INSET, MC_BG_LIGHT, MC_BLUE_DARK,
    MC_CYAN_DARK, MC_GREEN_DARK, MC_MONITOR_BG, MC_MONITOR_BORDER, MC_MONITOR_CARD, MC_RED_DARK,
    MC_SLOT_RED, MC_SLOT_RED_HOV, MC_SLOT_RED_SEL, MC_TEXT_DARK, MC_TEXT_SUB, draw_bx_bar,
    draw_bx_button, draw_bx_card, draw_bx_close_btn, draw_dashed_outline, draw_item_id,
    draw_mc_checkbox, draw_mc_divider, draw_mc_monitor, draw_mc_panel_inset, draw_mc_slider,
    draw_mc_slot, draw_mc_stone_card, draw_mc_text_field, draw_mc_window, draw_rect_outline,
    draw_scaled_text, draw_scrollbar, fmt_commas, point_in, scaled_text_width, truncate_str,
};
use horizon_baf2_proto::{
    AchievementCategory, AchievementFrame, BAF2_ACHIEVEMENTS, BENCH_RECIPES, BatterySnapshot,
    BenchRecipe, BlockSnapshot, ColliderSnapshot, CoreChargeSnapshot, CoreReqProgress, MAX_CORE_TIER,
    MAX_CRAFT_TIMES, ModalKind, PowerBreakdownRow, ReactorSnapshot,
    SORTING_FILTER_PRESETS, TerminalSnapshot, UiAction, WILDS_BIOMES, fluid_kind_label,
    format_compact_rate, reactor_heat_label, recipes_for_bench, tier_belt_cap,
    tier_display_name_i18n, tier_machine_cap, tier_short_code,
};
use mod_api::{ClientHost, DrawContext, Text};

/// Renders the active pure `ModScreen` modal and returns `(modal_rect, optional_tooltip)`.
pub fn render_mod_screen(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    // Full-height right Quests Sidebar keeps the 3D world crisp and unobstructed on the left (zero blur/scrim).
    if st.active_modal != ModalKind::Quests {
        draw.blur_behind();
        draw.fill([0.0, 0.0, sw, sh], BX_SCRIM);
    }
    st.modal_clip_rect = None;
    st.reactor_slider_rect = None;

    match st.active_modal {
        ModalKind::IslandPower => render_island_power(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::WaterNetwork => render_water_network(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Reactor => render_reactor_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Battery => render_battery_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Bench => render_bench_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::WirelessTerminal => render_terminal_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Quests => crate::quest_sidebar::render_quests_sidebar(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Condenser => render_condenser_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::HomesteadCore => render_core_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Collider => render_collider_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::StarForge => render_star_forge_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Silo => render_silo_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::SortingGate => render_sorting_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::DropPad => render_drop_pad_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::Achievements => render_achievements_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::PatchNotes => crate::patch_notes::render_patch_notes_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::PlayerProfile => crate::player_profile::render_player_profile_modal(host, draw, st, buttons, mouse, sw, sh),
        ModalKind::AdminPanel if st.hud.staff.is_some() => {
            crate::admin_panel::render_admin_panel_modal(host, draw, st, buttons, mouse, sw, sh)
        }
        ModalKind::AdminPanel | ModalKind::Islands | ModalKind::None => {
            crate::islands_panel::render_islands_panel_modal(host, draw, st, buttons, mouse, sw, sh)
        }
    }
}

// =========================================================================
// 1. ISLAND POWER & WATER / CRYO NETWORK (`#C6C6C6` Frame + `#141824` Monitor)
// =========================================================================

fn render_island_power(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 298.0, 232.0);

    let snap = st.hud.island_power_detail.clone().unwrap_or_default();
    let status_loc = crate::i18n::said(&snap.status_text, fr);
    render_three_section_network_modal(
        host,
        draw,
        st,
        buttons,
        mouse,
        rect,
        "baf2:charge_vault",
        crate::i18n::tr(fr, "Courant d'île", "Island Power"),
        BX_GOLD,
        &format!("{} / {}", fmt_commas(snap.stored), fmt_commas(snap.cap)),
        if snap.cap > 0 { snap.stored as f32 / snap.cap as f32 } else { 0.0 },
        &status_loc,
        (crate::i18n::tr(fr, "PRODUCTION", "MAKING"), format!("+{}/s", fmt_commas(snap.making_total as u64)), &snap.making),
        (crate::i18n::tr(fr, "STOCKAGE", "STORAGE"), fmt_commas(snap.storage_total), &snap.storage),
        (crate::i18n::tr(fr, "CONSOMMATION", "USING"), format!("-{}/s", fmt_commas(snap.using_total as u64)), &snap.using),
    )
}

fn render_water_network(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 298.0, 228.0);

    let snap = st.hud.water_detail.clone().unwrap_or_default();
    let is_cryo = snap.fluid_kind == 2;
    let title = if is_cryo {
        crate::i18n::tr(fr, "Réseau Cryo", "Cryo Coolant Network")
    } else {
        crate::i18n::tr(fr, "Réseau d'Eau", "Water Network")
    };
    let bar_col = if is_cryo { BX_CRYO } else { BX_CYAN };
    let status_loc = crate::i18n::said(&snap.status_text, fr);
    render_three_section_network_modal(
        host,
        draw,
        st,
        buttons,
        mouse,
        rect,
        "baf2:fluid_tank",
        title,
        bar_col,
        &format!("{} / {}", fmt_commas(snap.stored as u64), fmt_commas(snap.cap as u64)),
        if snap.cap > 0 { snap.stored as f32 / snap.cap as f32 } else { 0.0 },
        &status_loc,
        (crate::i18n::tr(fr, "PRODUCTION", "MAKING"), format!("+{}/s", fmt_commas(snap.making_total as u64)), &snap.making),
        (crate::i18n::tr(fr, "STOCKAGE", "STORAGE"), fmt_commas(snap.storage_total as u64), &snap.storage),
        (crate::i18n::tr(fr, "CONSOMMATION", "USING"), format!("-{}/s", fmt_commas(snap.using_total as u64)), &snap.using),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_three_section_network_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    rect: [f32; 4],
    icon_id: &str,
    title: &str,
    accent: u32,
    bar_val_txt: &str,
    bar_ratio: f32,
    status_text: &str,
    sec_making: (&str, String, &[PowerBreakdownRow]),
    sec_storage: (&str, String, &[PowerBreakdownRow]),
    sec_using: (&str, String, &[PowerBreakdownRow]),
) -> ([f32; 4], Option<Vec<Text>>) {
    let [x, y, w, h] = rect;
    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, icon_id, [x + 7.0, y + 5.0], 14.0);
    draw_scaled_text(draw, title, [x + 25.0, y + 8.0], 0.94, MC_TEXT_DARK, false, false);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.0, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 7.0, y + 22.0, w - 14.0);

    // Recessed Dark Telemetry Header Monitor
    let top_mon = [x + 8.0, y + 26.0, w - 16.0, 26.0];
    draw_mc_monitor(draw, top_mon, Some(accent));
    draw_bx_bar(draw, [top_mon[0] + 7.0, top_mon[1] + 4.0, top_mon[2] - 14.0, 8.0], bar_ratio, accent);
    draw_scaled_text(draw, bar_val_txt, [top_mon[0] + 7.0, top_mon[1] + 15.0], 0.78, BX_TEXT_WHITE, true, false);
    let sw_txt = scaled_text_width(draw, status_text, 0.76, false);
    draw_scaled_text(
        draw,
        status_text,
        [top_mon[0] + top_mon[2] - sw_txt - 7.0, top_mon[1] + 15.0],
        0.76,
        if status_text.starts_with('-') { BX_DRAIN_ORANGE } else { BX_SURPLUS_GREEN },
        false,
        false,
    );

    // Recessed Dark Industrial Monitor holding GPU-clipped scrollable `MAKING / STORAGE / USING` rows
    let list = [x + 8.0, y + 56.0, w - 16.0, h - 64.0];
    draw_mc_monitor(draw, list, None);
    st.modal_clip_rect = Some(list);

    let row_h = 22.0;
    let hdr_h = 14.0;
    let total_h = (hdr_h * 3.0)
        + ((sec_making.2.len().max(1) + sec_storage.2.len().max(1) + sec_using.2.len().max(1)) as f32) * row_h
        + 12.0;
    st.modal_max_scroll = (total_h - list[3]).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);

    let clip_inner = [list[0] + 2.0, list[1] + 2.0, list[2] - 9.0, list[3] - 4.0];
    let _ = draw.push_clip(clip_inner);
    let mut cy = list[1] + 3.0 - st.modal_scroll;
    for (hdr, total_str, rows) in [sec_making, sec_storage, sec_using] {
        if cy + hdr_h >= list[1] && cy <= list[1] + list[3] {
            draw_scaled_text(draw, hdr, [clip_inner[0] + 4.0, cy + 3.0], 0.72, BX_TEXT_MUTED, true, false);
            let tw = scaled_text_width(draw, &total_str, 0.72, true);
            draw_scaled_text(draw, &total_str, [clip_inner[0] + clip_inner[2] - tw - 4.0, cy + 3.0], 0.72, accent, true, false);
        }
        cy += hdr_h;
        if rows.is_empty() {
            if cy + row_h >= list[1] && cy <= list[1] + list[3] {
                draw_scaled_text(
                    draw,
                    crate::i18n::tr(crate::i18n::client_is_french(host), "Aucun", "None"),
                    [clip_inner[0] + 10.0, cy + 5.0],
                    0.74,
                    BX_TEXT_MUTED,
                    false,
                    false,
                );
            }
            cy += row_h;
        } else {
            let fr = crate::i18n::client_is_french(host);
            for r in rows {
                if cy + row_h >= list[1] && cy <= list[1] + list[3] {
                    let rr = [clip_inner[0] + 2.0, cy, clip_inner[2] - 4.0, row_h - 2.0];
                    draw.fill(rr, MC_MONITOR_CARD);
                    draw_rect_outline(draw, rr, 1.0, MC_MONITOR_BORDER);
                    draw_item_id(host, draw, &r.icon_item, [rr[0] + 4.0, rr[1] + 2.0], 16.0);
                    let row_title = if fr && (r.icon_item.starts_with("baf2:") || r.icon_item.starts_with("minecraft:")) {
                        crate::i18n::said(&r.title, fr)
                    } else {
                        r.title.clone()
                    };
                    draw_scaled_text(draw, &truncate_str(&row_title, 30), [rr[0] + 24.0, rr[1] + 2.5], 0.78, BX_TEXT_WHITE, true, false);
                    if !r.subtitle.is_empty() {
                        let sub_loc = crate::i18n::said(&r.subtitle, fr);
                        draw_scaled_text(draw, &truncate_str(&sub_loc, 34), [rr[0] + 24.0, rr[1] + 11.5], 0.66, BX_TEXT_MUTED, false, false);
                    }
                    let vcol = match r.tone {
                        1 => BX_SURPLUS_GREEN,
                        2 => BX_DRAIN_ORANGE,
                        3 => BX_GOLD,
                        _ => BX_TEXT_MUTED,
                    };
                    let valw = scaled_text_width(draw, &r.value_text, 0.78, true);
                    draw_scaled_text(draw, &r.value_text, [rr[0] + rr[2] - valw - 6.0, rr[1] + 6.0], 0.78, vcol, true, false);
                }
                cy += row_h;
            }
        }
        cy += 4.0;
    }
    let _ = draw.pop_clip();
    draw_scrollbar(draw, [list[0] + list[2] - 6.0, list[1] + 2.0, 5.0, list[3] - 4.0], st.modal_scroll, st.modal_max_scroll);
    (rect, None)
}

// =========================================================================
// 2. NUCLEAR REACTOR — PLAN & RUNNING (`#C6C6C6` Frame + `#141824` Monitors + Native Slider/Checkbox)
// =========================================================================

fn render_reactor_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 396.0, 232.0);
    let [x, y, w, _h] = rect;

    let Some(rsnap) = st.hud.open_reactor.clone() else {
        draw_mc_window(draw, rect, crate::i18n::tr(fr, "Réacteur", "Reactor"));
        draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.0, 13.0, 13.0], ButtonAction::CloseModScreen);
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Analyse du multibloc réacteur...", "Scanning reactor multiblock..."),
            [x + 14.0, y + 40.0],
            0.88,
            MC_TEXT_SUB,
            false,
            false,
        );
        return (rect, None);
    };

    if rsnap.plan_mode || !rsnap.valid {
        return render_reactor_plan_mode(host, draw, st, buttons, mouse, rect, &rsnap);
    }
    render_reactor_running_mode(fr, draw, st, buttons, mouse, rect, &rsnap)
}

fn render_reactor_plan_mode(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    _st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    rect: [f32; 4],
    r: &ReactorSnapshot,
) -> ([f32; 4], Option<Vec<Text>>) {
    use crate::i18n::tr;
    let [x, y, w, h] = rect;
    let fr = crate::i18n::client_is_french(host);
    draw_mc_window(draw, rect, "");
    draw_reactor_face_icon(draw, [x + 8.0, y + 5.0, 18.0, 18.0]);
    draw_scaled_text(draw, tr(fr, "Réacteur", "Reactor"), [x + 31.0, y + 5.0], 1.00, MC_TEXT_DARK, false, false);
    let sub = format!("{}×{}×{} · {}", r.plan_dims[0], r.plan_dims[1], r.plan_dims[2], tr(fr, "Plan", "Plan Mode"));
    draw_scaled_text(draw, &sub, [x + 31.0, y + 16.0], 0.76, MC_CYAN_DARK, false, false);
    if r.valid {
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + w - 104.0, y + 5.5, 80.0, 16.0],
            tr(fr, "Commandes", "Back to Running"),
            BxButtonStyle::PrimaryGreen,
            false,
            Some(ButtonAction::Send(UiAction::ReactorEnterPlan { pos: r.min_pos })),
        );
    }
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 27.0, w - 16.0);

    // Dimension steppers + native Guide toggle + Fill Shell
    let axes = [(tr(fr, "large", "wide"), 0u8, r.plan_dims[0]), (tr(fr, "haut", "tall"), 1u8, r.plan_dims[1]), (tr(fr, "prof.", "deep"), 2u8, r.plan_dims[2])];
    for (i, (lbl, ax, val)) in axes.into_iter().enumerate() {
        let ax_x = x + 10.0 + (i as f32) * 78.0;
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ax_x, y + 33.0, 16.0, 17.0],
            "-",
            BxButtonStyle::Secondary,
            val <= 4,
            Some(ButtonAction::Send(UiAction::ReactorPlanResize { pos: r.min_pos, axis: ax, delta: -1 })),
        );
        draw_mc_panel_inset(draw, [ax_x + 17.0, y + 33.0, 38.0, 17.0], Some(MC_BG_LIGHT), None);
        let txt = format!("{val} {lbl}");
        let tw = scaled_text_width(draw, &txt, 0.72, false);
        draw_scaled_text(draw, &txt, [ax_x + 36.0 - tw * 0.5, y + 38.5], 0.72, MC_TEXT_DARK, false, false);
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ax_x + 56.0, y + 33.0, 16.0, 17.0],
            "+",
            BxButtonStyle::Secondary,
            val >= 12,
            Some(ButtonAction::Send(UiAction::ReactorPlanResize { pos: r.min_pos, axis: ax, delta: 1 })),
        );
    }

    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 250.0, y + 33.0, 62.0, 17.0],
        if r.guide_on { tr(fr, "Guide actif", "Guide: ON") } else { tr(fr, "Guide inactif", "Guide: OFF") },
        if r.guide_on { BxButtonStyle::PrimaryBlue } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Send(UiAction::ReactorToggleGuide { pos: r.min_pos })),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 316.0, y + 33.0, 70.0, 17.0],
        tr(fr, "Remplir", "Fill Shell"),
        BxButtonStyle::PrimaryGold,
        false,
        Some(ButtonAction::Send(UiAction::ReactorFillShell { pos: r.min_pos })),
    );

    if r.wrong_count > 0 {
        let alert = [x + 10.0, y + 55.0, w - 20.0, 19.0];
        draw_mc_monitor(draw, alert, Some(BX_DANGER_RED));
        let msg = if r.wrong_count == 1 {
            tr(fr, "Retirez le bloc mal placé, indiqué en rouge.", "1 block is in the wrong place: break the red one.").to_owned()
        } else {
            format!("{} {}", r.wrong_count, tr(fr, "blocs à retirer, indiqués en rouge.", "misplaced blocks highlighted in red."))
        };
        draw_scaled_text(draw, &msg, [alert[0] + 8.0, alert[1] + 5.5], 0.80, 0xFFFFB4B4, true, false);
    }

    let card_y = if r.wrong_count > 0 { y + 79.0 } else { y + 58.0 };
    // Frame Card (recessed stone)
    let fc = [x + 10.0, card_y, 184.0, 56.0];
    draw_mc_stone_card(draw, fc, None, None, Some(BX_SLIDER_BLUE));
    draw_mc_slot(draw, [fc[0] + 8.0, fc[1] + 10.0, 22.0, 22.0], None);
    draw_item_id(host, draw, "baf2:reactor_frame", [fc[0] + 11.0, fc[1] + 13.0], 16.0);
    draw_scaled_text(draw, tr(fr, "Châssis du réacteur", "Reactor Frame"), [fc[0] + 36.0, fc[1] + 8.0], 0.86, MC_TEXT_DARK, false, false);
    let f_short = r.frame_need.saturating_sub(r.frame_have);
    let f_txt = if r.frame_need == 0 {
        tr(fr, "Châssis en place ✓", "Frames in place ✓").to_owned()
    } else if f_short > 0 {
        format!("{}/{} · {} {}", r.frame_have, r.frame_need, f_short, tr(fr, if f_short == 1 { "manquant" } else { "manquants" }, "short"))
    } else {
        format!("{}/{} ✓ {}", r.frame_have, r.frame_need, tr(fr, "Prêt", "Ready"))
    };
    draw_scaled_text(
        draw,
        &f_txt,
        [fc[0] + 36.0, fc[1] + 22.0],
        0.74,
        if f_short > 0 { MC_RED_DARK } else { MC_GREEN_DARK },
        false,
        false,
    );
    draw_scaled_text(draw, tr(fr, "Arêtes et sol par défaut", "Edges and floor by default"), [fc[0] + 36.0, fc[1] + 36.0], 0.70, MC_TEXT_SUB, false, false);

    // Glass Card (recessed stone + native `widget/checkbox`!)
    let gc = [x + 202.0, card_y, 184.0, 56.0];
    draw_mc_stone_card(draw, gc, None, None, Some(BX_CYAN));
    draw_mc_slot(draw, [gc[0] + 8.0, gc[1] + 10.0, 22.0, 22.0], None);
    draw_item_id(host, draw, "baf2:reactor_glass", [gc[0] + 11.0, gc[1] + 13.0], 16.0);
    draw_scaled_text(draw, tr(fr, "Vitre du réacteur", "Reactor Glass"), [gc[0] + 36.0, gc[1] + 8.0], 0.86, MC_TEXT_DARK, false, false);
    let g_short = r.glass_need.saturating_sub(r.glass_have);
    let g_txt = if !r.use_glass {
        tr(fr, "Murs en châssis", "Using Frames for walls").to_owned()
    } else if r.glass_need == 0 {
        tr(fr, "Vitrage terminé ✓", "Wall windows complete ✓").to_owned()
    } else if g_short > 0 {
        format!("{}/{} · {} {}", r.glass_have, r.glass_need, g_short, tr(fr, if g_short == 1 { "manquante" } else { "manquantes" }, "short"))
    } else {
        format!("{}/{} ✓ {}", r.glass_have, r.glass_need, tr(fr, "Prêt", "Ready"))
    };
    draw_scaled_text(
        draw,
        &g_txt,
        [gc[0] + 36.0, gc[1] + 22.0],
        0.74,
        if g_short > 0 && r.use_glass { MC_RED_DARK } else { MC_GREEN_DARK },
        false,
        false,
    );
    draw_mc_checkbox(
        draw,
        buttons,
        mouse,
        [gc[0] + 36.0, gc[1] + 36.0, 96.0, 14.0],
        [gc[0] + 36.0, gc[1] + 36.0],
        r.use_glass,
        tr(fr, "Vitrage", "Use Glass"),
        MC_TEXT_DARK,
        ButtonAction::Send(UiAction::ReactorToggleGlass { pos: r.min_pos }),
    );

    // Build Guide Summary Footer
    let foot_y = y + h - 76.0;
    draw_mc_panel_inset(draw, [x + 10.0, foot_y, w - 20.0, 66.0], None, Some(BX_AMBER));
    draw_scaled_text(draw, tr(fr, "Construction du réacteur nucléaire", "How to build a Nuclear Reactor"), [x + 18.0, foot_y + 6.0], 0.82, MC_AMBER_DARK, false, false);
    draw_scaled_text(
        draw,
        tr(fr, "1. Choisissez la taille (4 à 12) puis Remplir pour utiliser vos stocks et silos.", "1. Set size (4×4×4 to 12×12×12) & press Fill Shell (pulls from inventory & Silos)."),
        [x + 18.0, foot_y + 19.0],
        0.72,
        MC_TEXT_DARK,
        false,
        false,
    );
    draw_scaled_text(
        draw,
        tr(fr, "2. Ajoutez barres, graphite (+50 % par barre voisine) et canaux de refroidissement.", "2. Place Fuel Rods, Graphite (boosts adjacent Rods +50%) & Coolant Channels inside."),
        [x + 18.0, foot_y + 31.0],
        0.72,
        MC_TEXT_DARK,
        false,
        false,
    );
    draw_scaled_text(
        draw,
        tr(fr,
            "3. Ports · Clé pour alterner combustible / déchets / eau ou cryo / courant.",
            "3. Wall ports · Wrench cycles fuel / waste / water or cryo / power."),
        [x + 18.0, foot_y + 43.0],
        0.72,
        MC_TEXT_SUB,
        false,
        false,
    );
    let missing = r.frame_need.saturating_add(r.glass_need);
    let hint = if r.wrong_count > 0 && r.interior_cells.contains(&4) {
        tr(fr, "Vérifiez l’intérieur. Retirez les scories et les blocs incompatibles.",
            "Check inside. Clear any slag and incompatible blocks.").to_owned()
    } else if r.wrong_count > 0 {
        tr(fr, "Vérifiez les faces. Les arêtes exigent un châssis ou le plan.",
            "Check the shell. Edges require a frame or a blueprint.").to_owned()
    } else if missing == 0 {
        tr(fr, "Enveloppe fermée. Vérifiez le combustible et les ports.",
            "Shell closed. Check fuel and ports.").to_owned()
    } else if missing == 1 {
        tr(fr, "Il reste un bloc à poser. Suivez le guide ou utilisez Remplir.",
            "One block left. Follow the guide or use Fill Shell.").to_owned()
    } else if fr {
        format!("Il reste {missing} blocs à poser. Suivez le guide ou utilisez Remplir.")
    } else {
        format!("{missing} blocks left. Follow the guide or use Fill Shell.")
    };
    draw_scaled_text(
        draw,
        &hint,
        [x + 18.0, foot_y + 54.0],
        0.70,
        MC_CYAN_DARK,
        false,
        false,
    );

    (rect, None)
}

fn render_reactor_running_mode(
    fr: bool,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    rect: [f32; 4],
    r: &ReactorSnapshot,
) -> ([f32; 4], Option<Vec<Text>>) {
    use crate::i18n::tr;
    let [x, y, w, h] = rect;
    let mut tooltip = None;

    let max_layers = r.interior_dims[1].max(1) as usize;
    st.reactor_max_layer = max_layers.saturating_sub(1);
    if st.reactor_layer > st.reactor_max_layer {
        st.reactor_layer = st.reactor_max_layer / 2;
    }
    st.reactor_origin_pos = Some(r.min_pos);

    draw_mc_window(draw, rect, "");
    draw_reactor_face_icon(draw, [x + 8.0, y + 5.0, 18.0, 18.0]);
    draw_scaled_text(draw, tr(fr, "Réacteur", "Reactor"), [x + 31.0, y + 5.0], 1.00, MC_TEXT_DARK, false, false);

    // Clickable `10×11×10 ✎ · Running` header badge (click dimensions to enter Plan Mode!)
    let dims_str = format!("{}×{}×{} ✎", r.dims[0], r.dims[1], r.dims[2]);
    let dw = scaled_text_width(draw, &dims_str, 0.78, false);
    let dim_rect = [x + 30.0, y + 15.5, dw + 6.0, 10.5];
    draw_scaled_text(
        draw,
        &dims_str,
        [x + 31.0, y + 16.0],
        0.78,
        if point_in(mouse, dim_rect) { MC_BLUE_DARK } else { MC_GREEN_DARK },
        false,
        false,
    );
    buttons.push(HitButton {
        rect: dim_rect,
        kind: ButtonAction::Send(UiAction::ReactorEnterPlan { pos: r.min_pos }),
    });
    if point_in(mouse, dim_rect) {
        tooltip = Some(vec![Text::literal(tr(fr, "Ouvrez le plan pour modifier les dimensions du réacteur", "Click to open Reactor Plan & Resize Mode"))]);
    }
    let st_lbl = if r.running { tr(fr, " · En marche", " · Running") } else { tr(fr, " · Arrêté", " · Stopped") };
    draw_scaled_text(
        draw,
        st_lbl,
        [x + 31.0 + dw + 2.0, y + 16.0],
        0.78,
        if r.running { MC_GREEN_DARK } else { MC_RED_DARK },
        false,
        false,
    );

    // Native stone `Take apart` + subtle stone `[×]`
    let ta_lbl = if st.take_apart_confirm_ticks > 0 { tr(fr, "Confirmer ?", "Confirm?") } else { tr(fr, "Démonter", "Take apart") };
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + w - 82.0, y + 5.5, 58.0, 16.0],
        ta_lbl,
        if st.take_apart_confirm_ticks > 0 { BxButtonStyle::DangerRed } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::ReactorTakeApartClick(r.min_pos)),
    );
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 27.0, w - 16.0);

    // === 3-COLUMN FLUX: RECESSED DARK INDUSTRIAL MONITORS (`#141824`) INSIDE `#C6C6C6` STONE FRAME ===
    let top_y = y + 32.0;

    // Left Column: Fuel & Water recessed dark monitors
    let fuel_card = [x + 10.0, top_y, 92.0, 55.0];
    draw_mc_monitor(draw, fuel_card, Some(BX_LIME));
    draw_scaled_text(draw, tr(fr, "Combustible", "Fuel"), [fuel_card[0] + 8.0, fuel_card[1] + 6.0], 0.78, BX_TEXT_MUTED, false, false);
    let fuel = if r.fuel_cap == 0 {
        fmt_commas(r.fuel_pellets as u64)
    } else {
        format!("{}/{}", r.fuel_pellets, r.fuel_cap)
    };
    draw_scaled_text(draw, &fuel, [fuel_card[0] + 8.0, fuel_card[1] + 18.0], 1.12, BX_TEXT_WHITE, true, true);
    let fl_sub = if r.fuel_minutes_left >= 999 { tr(fr, "au repos", "idle").into() } else { format!("{} {}", r.fuel_minutes_left, tr(fr, "min restantes", "min left")) };
    draw_scaled_text(draw, &fl_sub, [fuel_card[0] + 8.0, fuel_card[1] + 36.0], 0.74, BX_TEXT_WHITE, false, false);
    buttons.push(HitButton {
        rect: fuel_card,
        kind: ButtonAction::Send(UiAction::ReactorFeedFuel { pos: r.min_pos }),
    });
    if point_in(mouse, fuel_card) {
        let hint = match r.fuel_cap.saturating_sub(r.fuel_pellets) {
            0 if r.fuel_cap > 0 => tr(fr, "Réservoir plein", "Fuel buffer full"),
            1..=3 => tr(fr, "Ajoutez des pastilles. Une barre prend 4 places.", "Use pellets. A rod needs 4 free spaces."),
            _ => tr(fr, "Ajoutez des pastilles ou des barres de combustible", "Add pellets or fuel rods from your inventory"),
        };
        tooltip = Some(vec![Text::literal(hint)]);
    }

    let water_card = [x + 10.0, top_y + 59.0, 92.0, 56.0];
    let w_col = if r.coolant_kind == 2 { BX_CRYO } else { BX_CYAN };
    draw_mc_monitor(draw, water_card, Some(w_col));
    draw_scaled_text(draw, if r.coolant_kind == 2 { "Cryo" } else { tr(fr, "Eau", "Water") }, [water_card[0] + 8.0, water_card[1] + 6.0], 0.78, BX_TEXT_MUTED, false, false);
    draw_scaled_text(draw, &format!("{}/s", format_compact_rate(r.water_rate_per_s)), [water_card[0] + 8.0, water_card[1] + 18.0], 1.08, BX_TEXT_WHITE, true, true);
    let w_sub = format!("{} · {}", if r.water_rate_per_s == 0 { tr(fr, "au repos", "idle") } else if r.water_enough { tr(fr, "suffisant", "enough") } else { tr(fr, "faible !", "low!") }, format_compact_rate(r.water_stored));
    draw_scaled_text(draw, &w_sub, [water_card[0] + 8.0, water_card[1] + 35.0], 0.72, if r.water_enough { BX_TEXT_WHITE } else { BX_DANGER_RED }, false, false);
    draw_scaled_text(draw, tr(fr, "en réserve", "stored"), [water_card[0] + 8.0, water_card[1] + 44.0], 0.70, BX_TEXT_MUTED, false, false);

    // Dark-contrast flux arrows on `#C6C6C6` stone between monitors
    draw_scaled_text(draw, "→", [x + 105.0, top_y + 22.0], 1.05, MC_GREEN_DARK, true, false);
    draw_scaled_text(draw, "→", [x + 105.0, top_y + 83.0], 1.05, MC_CYAN_DARK, true, false);
    draw_scaled_text(draw, "→", [x + 281.0, top_y + 22.0], 1.05, MC_AMBER_DARK, true, false);
    draw_scaled_text(draw, "→", [x + 281.0, top_y + 83.0], 1.05, MC_AMBER_DARK, true, false);

    // Center Recessed Dark Core Monitor (`x+117..x+279`, `h=115`)
    let mid = [x + 117.0, top_y, 162.0, 115.0];
    draw_mc_monitor(draw, mid, None);
    draw_rect_outline(draw, [mid[0] + 1.0, mid[1] + 1.0, mid[2] - 2.0, mid[3] - 2.0], 1.0, BX_AMBER);

    // 2D Layer Slice Grid (`max 60×60`)
    let iw = r.interior_dims[0].max(1) as usize;
    let id = r.interior_dims[2].max(1) as usize;
    let max_side = iw.max(id) as f32;
    let cell_sz = (60.0 / max_side).floor().clamp(4.0, 14.0);
    let grid_w = cell_sz * iw as f32;
    let grid_h = cell_sz * id as f32;
    let gx0 = mid[0] + 7.0 + (62.0 - grid_w) * 0.5;
    let gy0 = mid[1] + 5.0 + (60.0 - grid_h) * 0.5;
    draw.fill([gx0 - 1.0, gy0 - 1.0, grid_w + 2.0, grid_h + 2.0], BX_STROKE_DARK);
    let layer_offset = st.reactor_layer * iw * id;
    for lz in 0..id {
        for lx in 0..iw {
            let cell = r.interior_cells.get(layer_offset + lz * iw + lx).copied().unwrap_or(0);
            let col = match cell {
                1 => BX_CELL_U_WARM,
                5 => BX_CELL_U_MED,
                6 => BX_CELL_U_COOL,
                2 => BX_CELL_GRAPHITE,
                3 => BX_CELL_WATER,
                4 => BX_DANGER_RED,
                _ => BX_CELL_AIR,
            };
            let cx = gx0 + (lx as f32) * cell_sz;
            let cy = gy0 + (lz as f32) * cell_sz;
            draw.fill([cx, cy, (cell_sz - 1.0).max(2.0), (cell_sz - 1.0).max(2.0)], col);
        }
    }

    // Layer Stepper (`▼ Layer 5 of 9 ▲`) with crisp native stone micro-buttons
    let ly_row = mid[1] + 68.0;
    draw.fill([mid[0] + 5.0, ly_row, 70.0, 12.0], MC_MONITOR_CARD);
    draw_bx_button(draw, buttons, mouse, [mid[0] + 5.0, ly_row, 12.0, 12.0], "▼", BxButtonStyle::Secondary, st.reactor_layer == 0, Some(ButtonAction::ReactorLayerDelta(-1)));
    let ltxt = format!("{} {}/{}", tr(fr, "Couche", "Layer"), st.reactor_layer + 1, max_layers);
    let lw = scaled_text_width(draw, &ltxt, 0.66, false);
    draw_scaled_text(draw, &ltxt, [mid[0] + 40.0 - lw * 0.5, ly_row + 3.0], 0.66, BX_TEXT_WHITE, false, false);
    draw_bx_button(draw, buttons, mouse, [mid[0] + 63.0, ly_row, 12.0, 12.0], "▲", BxButtonStyle::Secondary, st.reactor_layer >= st.reactor_max_layer, Some(ButtonAction::ReactorLayerDelta(1)));

    // Heat Readout + Vertical 4-Band Thermometer (`50 / 90 / 100` + white triangle pointer)
    let hx0 = mid[0] + 79.0;
    draw_scaled_text(draw, tr(fr, "Chaleur", "Heat"), [hx0, mid[1] + 6.0], 0.86, BX_TEXT_WHITE, true, false);
    let hcol = match r.heat_pct {
        0..=49 => BX_HEAT_BLUE,
        50..=89 => BX_AMBER,
        90..=99 => BX_HEAT_ORANGE,
        _ => BX_HEAT_RED,
    };
    draw_scaled_text(draw, &format!("{}%", r.heat_pct), [hx0, mid[1] + 17.0], 1.05, BX_TEXT_WHITE, true, true);
    let heat = match reactor_heat_label(r.heat_pct) {
        "cold" if fr => "froid",
        "warm" if fr => "tiède",
        "hot" if fr => "chaud",
        "critical" if fr => "critique",
        label => label,
    };
    draw_scaled_text(draw, heat, [hx0, mid[1] + 31.0], 0.80, hcol, true, false);

    let tx = mid[0] + 125.0;
    let ty = mid[1] + 6.0;
    let th = 68.0;
    let h_red = th * (20.0 / 120.0);
    let h_org = th * (10.0 / 120.0);
    let h_amb = th * (40.0 / 120.0);
    let h_blu = th * (50.0 / 120.0);
    draw.fill([tx, ty, 8.0, h_red], BX_HEAT_RED);
    draw.fill([tx, ty + h_red, 8.0, h_org], BX_HEAT_ORANGE);
    draw.fill([tx, ty + h_red + h_org, 8.0, h_amb], BX_HEAT_AMBER);
    draw.fill([tx, ty + h_red + h_org + h_amb, 8.0, h_blu], BX_HEAT_BLUE);
    draw_scaled_text(draw, "100", [tx + 15.5, ty + h_red - 3.5], 0.62, BX_TEXT_MUTED, false, false);
    draw_scaled_text(draw, "90", [tx + 15.5, ty + h_red + h_org - 1.5], 0.62, BX_TEXT_MUTED, false, false);
    draw_scaled_text(draw, "50", [tx + 15.5, ty + h_red + h_org + h_amb - 3.0], 0.62, BX_TEXT_MUTED, false, false);
    let ptr_y = ty + th * (1.0 - (r.heat_pct.min(120) as f32 / 120.0));
    draw.fill([tx - 2.0, ptr_y - 2.0, 12.0, 4.0], BX_TEXT_WHITE);
    draw_rect_outline(draw, [tx - 2.0, ptr_y - 2.0, 12.0, 4.0], 1.0, BX_STROKE_DARK);
    draw.fill([tx + 10.0, ptr_y - 1.5, 1.5, 3.0], BX_TEXT_WHITE);
    draw.fill([tx + 11.5, ptr_y - 2.5, 1.5, 5.0], BX_TEXT_WHITE);
    draw.fill([tx + 13.0, ptr_y - 3.5, 1.5, 7.0], BX_TEXT_WHITE);

    // Most it can make + Rods / Cooling / Size bars + per Pellet
    draw_scaled_text(
        draw,
        &format!("{} ⚡ {}/s", tr(fr, "Maximum", "Maximum output"), format_compact_rate(r.max_power_mw.max(0) as u32)),
        [mid[0] + 6.0, mid[1] + 83.0],
        0.74,
        BX_TEXT_WHITE,
        true,
        false,
    );
    let bars = [
        (tr(fr, "Barres", "Rods"), r.rods_pct, r.bottleneck == "rods", BX_LIME),
        (tr(fr, "Refroid.", "Cooling"), r.cooling_pct, r.bottleneck == "cooling", BX_CYAN),
        (tr(fr, "Taille", "Size"), r.size_pct, r.bottleneck == "size", BX_AMBER),
    ];
    for (bi, (blbl, pct, is_bn, bcol)) in bars.into_iter().enumerate() {
        let bx = mid[0] + 6.0 + (bi as f32) * 50.0;
        draw_scaled_text(draw, blbl, [bx, mid[1] + 93.0], 0.66, if is_bn { BX_AMBER } else { BX_TEXT_MUTED }, is_bn, false);
        draw_bx_bar(draw, [bx, mid[1] + 100.5, 45.0, 3.5], pct as f32 / 100.0, bcol);
    }
    draw_scaled_text(
        draw,
        &format!("⚡ {} {}", format_compact_rate(r.energy_per_pellet), tr(fr, "par pastille", "per pellet")),
        [mid[0] + 6.0, mid[1] + 106.0],
        0.70,
        BX_GOLD,
        true,
        false,
    );

    // Right Column: Power & Waste recessed dark monitors
    let pwr_card = [x + 294.0, top_y, 92.0, 55.0];
    draw_mc_monitor(draw, pwr_card, Some(BX_AMBER));
    draw_scaled_text(draw, tr(fr, "Puissance", "Power"), [pwr_card[0] + 8.0, pwr_card[1] + 6.0], 0.78, BX_TEXT_MUTED, false, false);
    draw_scaled_text(
        draw,
        &format!("⚡ {}/s", format_compact_rate(r.power_mw.max(0) as u32)),
        [pwr_card[0] + 8.0, pwr_card[1] + 18.0],
        1.00,
        BX_TEXT_WHITE,
        true,
        true,
    );
    if !r.running || r.power_mw <= 0 {
        draw_scaled_text(draw, tr(fr, "Aucune production", "No output"), [pwr_card[0] + 8.0, pwr_card[1] + 36.0], 0.68, BX_TEXT_MUTED, false, false);
    } else if r.power_store_full {
        draw_scaled_text(draw, tr(fr, "Stock plein, baissez", "store full: lower"), [pwr_card[0] + 8.0, pwr_card[1] + 35.0], 0.66, BX_TEXT_WHITE, false, false);
        draw_scaled_text(draw, tr(fr, "la puissance", "Power to save fuel"), [pwr_card[0] + 8.0, pwr_card[1] + 44.0], 0.66, BX_TEXT_MUTED, false, false);
    } else {
        draw_scaled_text(draw, tr(fr, "Alimente l’île", "feeding island grid"), [pwr_card[0] + 8.0, pwr_card[1] + 36.0], 0.68, BX_SURPLUS_GREEN, false, false);
    }

    let waste_card = [x + 294.0, top_y + 59.0, 92.0, 56.0];
    draw_mc_monitor(draw, waste_card, Some(BX_AMBER));
    draw_scaled_text(draw, tr(fr, "Déchets", "Waste"), [waste_card[0] + 8.0, waste_card[1] + 6.0], 0.78, BX_TEXT_MUTED, false, false);
    draw_scaled_text(
        draw,
        &format!("{}/{}", r.waste_stored, r.waste_cap),
        [waste_card[0] + 8.0, waste_card[1] + 18.0],
        1.05,
        BX_TEXT_WHITE,
        true,
        true,
    );
    let ws_sub = if r.waste_minutes_to_full >= 999 { tr(fr, "stable", "steady").into() } else { format!("{} {} min", tr(fr, "plein dans", "full in"), r.waste_minutes_to_full) };
    draw_scaled_text(draw, &ws_sub, [waste_card[0] + 8.0, waste_card[1] + 36.0], 0.72, BX_TEXT_WHITE, false, false);
    buttons.push(HitButton {
        rect: waste_card,
        kind: ButtonAction::Send(UiAction::ReactorTakeWaste { pos: r.min_pos }),
    });
    if point_in(mouse, waste_card) {
        tooltip = Some(vec![Text::literal(tr(fr, "Récupérez les pastilles usées", "Click to collect Spent Pellets into inventory"))]);
    }

    // Bottleneck Diagnostic Line (shadowless `#404040` on `#C6C6C6`)
    let warn = r.running && r.water_rate_per_s > 0 && !r.water_enough;
    let advice = match r.bottleneck.as_str() {
        _ if warn => tr(fr, "Refroidissement insuffisant. Arrêtez la production et vérifiez le débit.",
            "Insufficient cooling. Stop production and check the coolant supply.").to_owned(),
        _ if r.running && r.power_mw > 0 && r.power_store_full =>
            tr(fr, "Stock plein. Réduisez la puissance pour économiser les pastilles.",
                "Power store full. Lower output to save fuel.").to_owned(),
        "fuel" => tr(fr, "Ajoutez des pastilles d’uranium via le port ou la case Combustible.",
            "Add uranium pellets through the fuel port or Fuel panel.").to_owned(),
        "size" if fr => format!("Agrandissez le réacteur. Vous utilisez {} barres sur {}.", r.effective_rods, r.uranium_blocks),
        "size" => format!("Enlarge the reactor. You use {} of {} rods.", r.effective_rods, r.uranium_blocks),
        "cooling" => tr(fr, "Placez des canaux près des barres ou passez à la cryo.",
            "Add channels next to the rods or switch to cryo.").to_owned(),
        "rods" => tr(fr, "Ajoutez des barres et du graphite à l’intérieur.",
            "Add fuel rods and graphite inside.").to_owned(),
        _ => truncate_str(&r.bottleneck_hint, 74).to_owned(),
    };
    draw_scaled_text(
        draw,
        &advice,
        [x + 12.0, top_y + 121.0],
        0.78,
        if warn { MC_RED_DARK } else { MC_TEXT_DARK },
        false,
        false,
    );
    draw_mc_divider(draw, x + 10.0, y + h - 62.0, w - 20.0);

    // Bottom Native Controls on `#C6C6C6` stone: `widget/slider` Power + green safe bar + `widget/checkbox` Overdrive + stone `Shut down / Start`
    let ctrl_y = y + h - 54.0;
    let disp_pct = st.reactor_slider_preview_pct.unwrap_or(r.power_pct);
    let slider_rect = [x + 12.0, ctrl_y + 1.0, 214.0, 16.0];
    st.reactor_slider_track_x = slider_rect[0] + 4.0;
    st.reactor_slider_track_w = slider_rect[2] - 8.0;
    st.reactor_slider_rect = Some([slider_rect[0] - 2.0, slider_rect[1] - 2.0, slider_rect[2] + 4.0, slider_rect[3] + 8.0]);
    let s_hov = st.dragging_reactor_slider || point_in(mouse, slider_rect);
    let s_lbl = format!("{} {disp_pct}%", tr(fr, "Puissance", "Power"));
    draw_mc_slider(draw, slider_rect, disp_pct as f32 / 100.0, s_hov, Some(&s_lbl));

    // Green safe-cap guide bar cleanly tucked directly under the native slider!
    let safe_w = (slider_rect[2] - 2.0) * (r.safe_power_pct as f32 / 100.0);
    draw.fill([slider_rect[0] + 1.0, slider_rect[1] + 18.0, slider_rect[2] - 2.0, 2.5], 0xFF8B8B8B);
    draw.fill([slider_rect[0] + 1.0, slider_rect[1] + 18.0, safe_w, 2.5], MC_GREEN_DARK);
    draw.fill([slider_rect[0] + 1.0 + safe_w, slider_rect[1] + 17.0, 1.5, 4.5], MC_TEXT_DARK);

    // Native Horizon `widget/checkbox` for Overdrive
    draw_mc_checkbox(
        draw,
        buttons,
        mouse,
        [x + 236.0, ctrl_y + 2.0, 74.0, 15.0],
        [x + 236.0, ctrl_y + 2.5],
        r.overdrive,
        tr(fr, "Surrégime", "Overdrive"),
        if r.overdrive { MC_AMBER_DARK } else { MC_TEXT_DARK },
        ButtonAction::Send(UiAction::ReactorToggleOverdrive { pos: r.min_pos }),
    );

    // Native stone Shut down / Start button
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 318.0, ctrl_y + 1.0, 68.0, 18.0],
        if r.running { tr(fr, "Arrêter", "Shut down") } else { tr(fr, "Démarrer", "Start") },
        if r.running { BxButtonStyle::DangerRed } else { BxButtonStyle::PrimaryGreen },
        false,
        Some(ButtonAction::Send(UiAction::ReactorTogglePower { pos: r.min_pos })),
    );

    // Bottom Telemetry Summary Line
    let foot = format!(
        "{disp_pct}% · ⚡ {}/s · {} {}% · {} {}/s · {:.0} {}/min",
        format_compact_rate(r.power_mw.max(0) as u32),
        tr(fr, "chaleur", "heat"), r.heat_pct,
        format_compact_rate(r.water_rate_per_s),
        if r.coolant_kind == 2 { "cryo" } else { tr(fr, "eau", "water") },
        r.pellets_per_min, tr(fr, "pastilles", "pellets")
    );
    draw_scaled_text(draw, &foot, [x + 12.0, y + h - 18.0], 0.76, MC_TEXT_SUB, false, false);

    (rect, tooltip)
}

// =========================================================================
// 3. BATTERY MULTIBLOCK — PLAN & RUNNING (`#C6C6C6` Frame + `#141824` Monitor)
// =========================================================================

fn render_battery_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 314.0, 188.0);
    let [x, y, w, _h] = rect;

    let b = st.hud.open_battery.clone().unwrap_or(BatterySnapshot {
        dims: [2, 2, 2],
        plan_mode: true,
        plan_dims: [2, 2, 2],
        preview_cap: 200_000,
        ..Default::default()
    });

    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, "baf2:battery_cell", [x + 8.0, y + 6.0], 16.0);
    draw_scaled_text(draw, crate::i18n::tr(fr, "Batterie", "Battery"), [x + 28.0, y + 5.0], 0.98, MC_TEXT_DARK, false, false);
    let state_loc = if b.plan_mode {
        crate::i18n::tr(fr, "Plan", "Plan").to_owned()
    } else {
        crate::i18n::said(&b.state, fr)
    };
    let sub = format!(
        "{}×{}×{} ✎ · {}",
        if b.plan_mode { b.plan_dims[0] } else { b.dims[0] },
        if b.plan_mode { b.plan_dims[1] } else { b.dims[1] },
        if b.plan_mode { b.plan_dims[2] } else { b.dims[2] },
        state_loc
    );
    let sw_sub = scaled_text_width(draw, &sub, 0.76, false);
    draw_scaled_text(draw, &sub, [x + 28.0, y + 16.0], 0.76, MC_GREEN_DARK, false, false);
    if b.formed {
        buttons.push(HitButton {
            rect: [x + 27.0, y + 15.0, sw_sub + 6.0, 11.0],
            kind: ButtonAction::Send(UiAction::BatteryEnterPlan { pos: b.origin_pos }),
        });
        let ta_lbl = if st.battery_take_apart_ticks > 0 {
            crate::i18n::tr(fr, "Confirmer ?", "Confirm?")
        } else {
            crate::i18n::tr(fr, "Démonter", "Take apart")
        };
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + w - 80.0, y + 5.5, 56.0, 16.0],
            ta_lbl,
            if st.battery_take_apart_ticks > 0 { BxButtonStyle::DangerRed } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::BatteryTakeApartClick(b.origin_pos)),
        );
    }
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 27.0, w - 16.0);

    if b.plan_mode || !b.formed {
        let cap_val = format_compact_rate(b.preview_cap.min(u32::MAX as u64) as u32);
        let cap_str = if fr {
            format!("Capacité une fois construite : {cap_val}")
        } else {
            format!("Holds {cap_val} once built")
        };
        draw_scaled_text(draw, &cap_str, [x + 12.0, y + 34.0], 0.88, MC_AMBER_DARK, false, false);

        let axes = [
            (crate::i18n::tr(fr, "larg.", "wide"), 0u8, b.plan_dims[0]),
            (crate::i18n::tr(fr, "haut.", "tall"), 1u8, b.plan_dims[1]),
            (crate::i18n::tr(fr, "prof.", "deep"), 2u8, b.plan_dims[2]),
        ];
        for (i, (lbl, ax, val)) in axes.into_iter().enumerate() {
            let ax_x = x + 12.0 + (i as f32) * 98.0;
            draw_bx_button(draw, buttons, mouse, [ax_x, y + 50.0, 18.0, 18.0], "-", BxButtonStyle::Secondary, val <= 2, Some(ButtonAction::Send(UiAction::BatteryPlanResize { pos: b.origin_pos, axis: ax, delta: -1 })));
            draw_mc_panel_inset(draw, [ax_x + 20.0, y + 50.0, 50.0, 18.0], Some(MC_BG_LIGHT), None);
            let t = format!("{val} {lbl}");
            let tw = scaled_text_width(draw, &t, 0.74, false);
            draw_scaled_text(draw, &t, [ax_x + 45.0 - tw * 0.5, y + 56.0], 0.74, MC_TEXT_DARK, false, false);
            draw_bx_button(draw, buttons, mouse, [ax_x + 72.0, y + 50.0, 18.0, 18.0], "+", BxButtonStyle::Secondary, val >= 12, Some(ButtonAction::Send(UiAction::BatteryPlanResize { pos: b.origin_pos, axis: ax, delta: 1 })));
        }

        // Shortfall stone card
        let sc = [x + 12.0, y + 76.0, w - 24.0, 52.0];
        draw_mc_stone_card(draw, sc, None, None, Some(BX_GOLD));
        draw_mc_slot(draw, [sc[0] + 10.0, sc[1] + 14.0, 22.0, 22.0], None);
        draw_item_id(host, draw, "baf2:battery_cell", [sc[0] + 13.0, sc[1] + 17.0], 16.0);
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Cellule de batterie", "Battery Cell"),
            [sc[0] + 38.0, sc[1] + 10.0],
            0.88,
            MC_TEXT_DARK,
            false,
            false,
        );
        let short = b.cells_need.saturating_sub(b.cells_have);
        let stxt = if short > 0 {
            if fr {
                format!("{} requises · En sac : {} (manque {})", b.cells_need, b.cells_have, short)
            } else {
                format!("{} left · Have {} ({} short)", b.cells_need, b.cells_have, short)
            }
        } else if fr {
            format!("{} requises · En sac : {} ✓ Prêt à remplir", b.cells_need, b.cells_have)
        } else {
            format!("{} left · Have {} ✓ Ready to fill", b.cells_need, b.cells_have)
        };
        draw_scaled_text(draw, &stxt, [sc[0] + 38.0, sc[1] + 24.0], 0.76, if short > 0 { MC_RED_DARK } else { MC_GREEN_DARK }, false, false);
        if b.wrong_count > 0 {
            let block_warn = if fr {
                format!("{} bloc(s) gênant(s) : cassez les blocs rouges !", b.wrong_count)
            } else {
                format!("{} block(s) in the way: break the red ones!", b.wrong_count)
            };
            draw_scaled_text(draw, &block_warn, [sc[0] + 38.0, sc[1] + 37.0], 0.72, MC_RED_DARK, false, false);
        }

        draw_mc_checkbox(
            draw,
            buttons,
            mouse,
            [x + 12.0, y + 145.0, 118.0, 16.0],
            [x + 12.0, y + 146.0],
            b.guide_on,
            crate::i18n::tr(fr, "Guide 3D", "3D Build Guide"),
            MC_TEXT_DARK,
            ButtonAction::Send(UiAction::BatteryToggleGuide { pos: b.origin_pos }),
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 150.0, y + 142.0, 152.0, 22.0],
            crate::i18n::tr(fr, "Remplir le cadre", "Fill Shell"),
            BxButtonStyle::PrimaryGold,
            false,
            Some(ButtonAction::Send(UiAction::BatteryFillShell { pos: b.origin_pos })),
        );
    } else {
        // Running Battery Mode — Recessed Dark Telemetry Monitor inside `#C6C6C6` stone!
        let mon = [x + 10.0, y + 33.0, w - 20.0, 102.0];
        draw_mc_monitor(draw, mon, None);
        let ratio = if b.capacity > 0 { b.stored as f32 / b.capacity as f32 } else { 0.0 };
        draw_bx_bar(draw, [mon[0] + 8.0, mon[1] + 8.0, mon[2] - 16.0, 13.0], ratio, BX_GOLD);
        let pct_txt = format!("{} / {} ({:.0}%)", fmt_commas(b.stored), fmt_commas(b.capacity), ratio * 100.0);
        draw_scaled_text(draw, &pct_txt, [mon[0] + 8.0, mon[1] + 26.0], 0.84, BX_TEXT_WHITE, true, false);

        let cards = [
            (crate::i18n::tr(fr, "Prod.", "Made"), format!("+{}/s", format_compact_rate(b.made_per_s)), BX_SURPLUS_GREEN),
            ("Net", format!("{:+}/s", b.net_per_s), if b.net_per_s >= 0 { BX_GOLD } else { BX_DRAIN_ORANGE }),
            (crate::i18n::tr(fr, "Conso.", "Used"), format!("-{}/s", format_compact_rate(b.used_per_s)), BX_DRAIN_ORANGE),
        ];
        for (i, (lbl, val, col)) in cards.into_iter().enumerate() {
            let cr = [mon[0] + 8.0 + (i as f32) * 94.0, mon[1] + 44.0, 88.0, 48.0];
            draw_bx_card(draw, cr, MC_MONITOR_BORDER, Some(col));
            draw_scaled_text(draw, lbl, [cr[0] + 8.0, cr[1] + 8.0], 0.78, BX_TEXT_MUTED, false, false);
            draw_scaled_text(draw, &val, [cr[0] + 8.0, cr[1] + 24.0], 0.94, col, true, true);
        }
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 12.0, y + 146.0, 138.0, 22.0],
            crate::i18n::tr(fr, "Réseau île", "Island Power"),
            BxButtonStyle::PrimaryBlue,
            false,
            Some(ButtonAction::Send(UiAction::OpenIslandPower)),
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 160.0, y + 146.0, 142.0, 22.0],
            crate::i18n::tr(fr, "Modifier plan ✎", "Resize Plan ✎"),
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Send(UiAction::BatteryEnterPlan { pos: b.origin_pos })),
        );
    }
    (rect, None)
}

// =========================================================================
// 4. ALL 5 DEDICATED CRAFTING BENCHES (`#C6C6C6` Stone, STRICTLY NO CROSS-BENCH TABS!)
// =========================================================================

/// Pure helper (`P0-26`): Hand crafting (`minecraft:crafting_table`) works anywhere (Wilds/Hub/Visits)
/// even when `open_pos` is `None`; physical benches require an open block position.
pub(crate) fn can_execute_bench_craft(
    bench_id: &str,
    max_craftable: u32,
    open_pos: Option<[i32; 3]>,
) -> bool {
    let is_hand_craft = bench_id == "minecraft:crafting_table";
    max_craftable > 0 && (is_hand_craft || open_pos.is_some())
}

/// Pure helper (`D-BETA-08`): how many times (`0..=MAX_CRAFT_TIMES`) the inventory allows a bench recipe.
pub(crate) fn max_craftable_batches(
    ingredients: &[(&str, u32)],
    inv: &std::collections::BTreeMap<String, u32>,
) -> u32 {
    let mut max_n = MAX_CRAFT_TIMES;
    for &(iid, need) in ingredients {
        let have = inv.get(iid).copied().unwrap_or(0);
        max_n = max_n.min(have / need.max(1));
    }
    max_n
}

/// Orders the recipes of a bench: what the missions ask for comes first, in the order `wanted`
/// names it, then (with `ready_first`) what the inventory allows.
fn sort_bench_recipes(
    recipes: &mut [&'static BenchRecipe],
    wanted: &[String],
    ready_first: bool,
    inv: &std::collections::BTreeMap<String, u32>,
) {
    recipes.sort_by_key(|r| {
        let rank = wanted.iter().position(|item| item == r.output_item).unwrap_or(usize::MAX);
        (rank, ready_first && max_craftable_batches(r.ingredients, inv) == 0)
    });
}

fn is_repair_recipe(rec: &BenchRecipe) -> bool {
    rec.id.starts_with("repair_")
}

fn bench_recipe_display_name(fr: bool, is_repair: bool, loc_item_name: &str) -> String {
    if is_repair {
        format!(
            "{} {loc_item_name}",
            crate::i18n::tr(fr, "Réparer", "Repair")
        )
    } else {
        loc_item_name.to_owned()
    }
}

fn matches_bench_search(rec: &BenchRecipe, loc_name_lower: &str, q_low: &str) -> bool {
    if q_low.is_empty() {
        return true;
    }
    if rec.label.to_lowercase().contains(q_low)
        || loc_name_lower.contains(q_low)
        || rec.output_item.to_lowercase().contains(q_low)
    {
        return true;
    }
    if is_repair_recipe(rec) {
        return "repair".contains(q_low)
            || "réparer".contains(q_low)
            || "reparer".contains(q_low)
            || "réparation".contains(q_low)
            || "reparation".contains(q_low);
    }
    false
}

fn render_bench_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 368.0, 232.0);
    let [x, y, w, h] = rect;
    let mut tooltip = None;

    let bench_id = match st.active_bench_id.as_str() {
        "baf2:machine_bench" | "machine" => "baf2:machine_bench".to_owned(),
        "baf2:parts_bench" | "parts" => "baf2:parts_bench".to_owned(),
        "baf2:tool_bench" | "tool" => "baf2:tool_bench".to_owned(),
        "baf2:atomic_bench" | "atomic" => "baf2:atomic_bench".to_owned(),
        _ => "minecraft:crafting_table".to_owned(),
    };
    let title = crate::i18n::bench_title(&bench_id, fr);

    // Pure Native `#C6C6C6` Dedicated Bench Window — ZERO cross-bench tabs!
    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, &bench_id, [x + 8.0, y + 5.0], 16.0);
    draw_scaled_text(draw, title, [x + 28.0, y + 8.0], 0.98, MC_TEXT_DARK, false, false);
    let tier_note = format!("{} {}", crate::i18n::tr(fr, "Palier", "Tier"), tier_short_code(st.hud.effective_tier));
    let tnw = scaled_text_width(draw, &tier_note, 0.74, false);
    draw_scaled_text(draw, &tier_note, [x + w - 26.0 - tnw, y + 9.0], 0.74, MC_TEXT_SUB, false, false);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 24.0, w - 16.0);

    // Native Horizon `widget/text_field` Live Search Box + "Ready first" stone toggle (`D-BETA-08`)
    let left_w = (w - 182.0).max(120.0);
    let ready_w = 56.0;
    let search_w = (left_w - ready_w - 4.0).max(76.0);
    draw_mc_text_field(
        draw,
        buttons,
        mouse,
        [x + 10.0, y + 29.0, search_w, 16.0],
        &st.search_query,
        crate::i18n::tr(fr, "Chercher...", "Search..."),
        st.search_focused,
        st.tick_counter,
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 10.0 + search_w + 4.0, y + 29.0, ready_w, 16.0],
        crate::i18n::tr(fr, "Faisables", "Ready"),
        if st.bench_ready_first { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::ToggleBenchReadyFirst),
    );

    // Filter strictly to THIS bench's recipes unlocked at current tier + live search query
    let is_tool_bench = bench_id == "baf2:tool_bench";
    if !is_tool_bench {
        st.bench_repair_tab = false;
    }
    let eff_tier = st.hud.effective_tier;
    let q_low = st.search_query.to_lowercase();
    let all_recs = recipes_for_bench(&bench_id);
    let unlocked_repair_count = if is_tool_bench {
        all_recs
            .iter()
            .filter(|r| r.min_tier <= eff_tier && is_repair_recipe(r))
            .count()
    } else {
        0
    };
    let unlocked_craft_count = if is_tool_bench {
        all_recs
            .iter()
            .filter(|r| r.min_tier <= eff_tier && !is_repair_recipe(r))
            .count()
    } else {
        0
    };

    // Tool Bench dedicated stone sub-tabs: `Outils` / `Tools` vs `Réparation` / `Repair`
    let grid_top_y = if is_tool_bench {
        let half_tab = ((left_w - 4.0) * 0.5).floor();
        let tools_lbl = format!("{} ({unlocked_craft_count})", crate::i18n::tr(fr, "Outils", "Tools"));
        let repair_lbl = format!(
            "{} ({unlocked_repair_count})",
            crate::i18n::tr(fr, "Réparation", "Repair")
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 10.0, y + 48.0, half_tab, 15.0],
            &tools_lbl,
            if !st.bench_repair_tab { BxButtonStyle::PrimaryBlue } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::SetBenchRepairTab(false)),
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 10.0 + half_tab + 4.0, y + 48.0, left_w - half_tab - 4.0, 15.0],
            &repair_lbl,
            if st.bench_repair_tab { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::SetBenchRepairTab(true)),
        );
        y + 67.0
    } else {
        y + 49.0
    };

    let mut filtered: Vec<_> = all_recs
        .into_iter()
        .filter(|r| {
            if is_tool_bench && is_repair_recipe(r) != st.bench_repair_tab {
                return false;
            }
            let loc_name = crate::i18n::item_label(host, fr, r.output_item).to_lowercase();
            r.min_tier <= eff_tier && matches_bench_search(r, &loc_name, &q_low)
        })
        .collect();
    sort_bench_recipes(
        &mut filtered,
        &st.hud.quest_highlight_items,
        st.bench_ready_first,
        &st.hud.inventory_counts,
    );
    // The recipe picked stays picked while the list moves under it.
    if !filtered.iter().any(|r| Some(r.id) == st.bench_selected) {
        st.bench_selected = filtered.first().map(|r| r.id);
    }

    // Left 6-Column Native `#8B8B8B` Scrollable Slot Grid
    let grid_rect = [x + 10.0, grid_top_y, left_w, (y + h - 10.0 - grid_top_y).max(60.0)];
    draw_mc_panel_inset(draw, grid_rect, Some(0xFFA0A0A0), None);
    st.modal_clip_rect = Some(grid_rect);

    let cols = ((left_w - 14.0) / 28.0).floor().clamp(4.0, 6.0) as usize;
    let cell = 28.0;
    let rows_cnt = filtered.len().div_ceil(cols);
    let content_h = (rows_cnt as f32) * cell + 6.0;
    st.modal_max_scroll = (content_h - grid_rect[3]).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);

    let clip_inner = [grid_rect[0] + 1.0, grid_rect[1] + 1.0, grid_rect[2] - 8.0, grid_rect[3] - 2.0];
    let _ = draw.push_clip(clip_inner);
    for (idx, rec) in filtered.iter().enumerate() {
        let c = idx % cols;
        let r = idx / cols;
        let cx = grid_rect[0] + 5.0 + (c as f32) * cell;
        let cy = grid_rect[1] + 4.0 + (r as f32) * cell - st.modal_scroll;
        if cy + cell < grid_rect[1] || cy > grid_rect[1] + grid_rect[3] {
            continue;
        }
        let tile = [cx, cy, 25.0, 25.0];
        let can_craft = max_craftable_batches(rec.ingredients, &st.hud.inventory_counts) > 0;
        let need_quest = st.hud.quest_highlight_items.iter().any(|h| h == rec.output_item);
        let sel = Some(rec.id) == st.bench_selected;
        let hov = point_in(mouse, tile) && point_in(mouse, clip_inner);

        // STRICT USER RULE: Uncraftable slot MUST stay unmistakably RED even when selected!
        let slot_bg = if !can_craft {
            if sel {
                Some(MC_SLOT_RED_SEL)
            } else if hov {
                Some(MC_SLOT_RED_HOV)
            } else {
                Some(MC_SLOT_RED)
            }
        } else if sel {
            Some(0xFF5D7BB0)
        } else if hov {
            Some(0xFFA0A0A0)
        } else {
            None
        };
        draw_mc_slot(draw, tile, slot_bg);
        if sel {
            draw_rect_outline(draw, tile, 1.0, if !can_craft { 0xFFFF6E6E } else { BX_GOLD });
            draw.fill([tile[0], tile[1], 5.0, 1.5], BX_GOLD);
            draw.fill([tile[0], tile[1], 1.5, 5.0], BX_GOLD);
            draw.fill([tile[0] + 20.0, tile[1] + 23.5, 5.0, 1.5], BX_GOLD);
            draw.fill([tile[0] + 23.5, tile[1] + 20.0, 1.5, 5.0], BX_GOLD);
        }

        draw_item_id(host, draw, rec.output_item, [tile[0] + 4.5, tile[1] + 4.5], 16.0);
        let repair_rec = is_repair_recipe(rec);
        if repair_rec {
            draw.fill([tile[0] + 1.0, tile[1] + 1.0, 8.0, 8.0], BX_CYAN);
            draw_scaled_text(draw, "+", [tile[0] + 2.5, tile[1] + 1.0], 0.68, BX_STROKE_DARK, true, false);
        }
        if rec.output_count > 1 {
            draw_scaled_text(draw, &format!("{}", rec.output_count), [tile[0] + 15.0, tile[1] + 16.0], 0.66, BX_TEXT_WHITE, true, true);
        }
        if need_quest && !repair_rec {
            draw.fill([tile[0] + 16.0, tile[1] + 1.0, 8.0, 8.0], BX_AMBER);
            draw_scaled_text(draw, "!", [tile[0] + 18.5, tile[1] + 1.5], 0.68, BX_STROKE_DARK, true, false);
        }
        if let Some(hr) = crate::clip_hit_rect(tile, clip_inner) {
            buttons.push(HitButton {
                rect: hr,
                kind: ButtonAction::SelectBenchRecipe(rec.id),
            });
        }
        if hov {
            let loc = crate::i18n::item_label(host, fr, rec.output_item);
            let disp_title = bench_recipe_display_name(fr, repair_rec, &loc);
            let mut lines = if repair_rec {
                vec![
                    Text::literal(disp_title),
                    Text::literal(crate::i18n::tr(
                        fr,
                        "Répare 1 exemplaire endommagé (100 %)",
                        "Repairs 1 damaged item (100%)",
                    )),
                ]
            } else {
                vec![
                    Text::literal(format!("{disp_title} (×{})", rec.output_count)),
                    Text::literal(if can_craft {
                        crate::i18n::tr(fr, "Prêt à fabriquer", "Ready to craft")
                    } else {
                        crate::i18n::tr(fr, "Ingrédients manquants", "Missing ingredients")
                    }),
                ]
            };
            let hint = match rec.output_item {
                "baf2:sky_pack" => Some(crate::i18n::tr(
                    fr,
                    "En main · Utilisez une charge pour monter.",
                    "Hold and use to spend one charge and ascend.",
                )),
                "baf2:voltplate_gauntlets" | "baf2:nova_gauntlets" => Some(crate::i18n::tr(
                    fr,
                    "Collection · Gardez les gantelets dans votre sac.",
                    "Collection · Keep the gauntlets in your bag.",
                )),
                _ => None,
            };
            if let Some(hint) = hint {
                lines.push(Text::literal(hint));
            }
            tooltip = Some(lines);
        }
    }
    let _ = draw.pop_clip();
    draw_scrollbar(draw, [grid_rect[0] + grid_rect[2] - 6.0, grid_rect[1] + 1.0, 5.0, grid_rect[3] - 2.0], st.modal_scroll, st.modal_max_scroll);

    // Right Recessed Stone Detail & Craft Pane
    let dp_x = x + 10.0 + left_w + 8.0;
    let dp = [dp_x, y + 29.0, (x + w - 10.0 - dp_x).max(120.0), (h - 39.0).max(120.0)];
    draw_mc_panel_inset(draw, dp, Some(MC_BG_INSET), None);

    if let Some(rec) = filtered.iter().find(|r| Some(r.id) == st.bench_selected) {
        let repair_rec = is_repair_recipe(rec);
        let loc_out = crate::i18n::item_label(host, fr, rec.output_item);
        let disp_out = bench_recipe_display_name(fr, repair_rec, &loc_out);
        draw_mc_slot(draw, [dp[0] + 8.0, dp[1] + 8.0, 24.0, 24.0], None);
        draw_item_id(host, draw, rec.output_item, [dp[0] + 12.0, dp[1] + 12.0], 16.0);
        draw_scaled_text(draw, &truncate_str(&disp_out, 20), [dp[0] + 36.0, dp[1] + 10.0], 0.86, MC_TEXT_DARK, false, false);
        let qty_str = if repair_rec {
            format!(
                "{} · {} {}",
                crate::i18n::tr(fr, "Réparation 100 %", "Full Repair"),
                crate::i18n::tr(fr, "Palier", "Tier"),
                tier_short_code(rec.min_tier)
            )
        } else {
            format!(
                "{} {} · {} {}",
                crate::i18n::tr(fr, "Donne", "Makes"),
                rec.output_count,
                crate::i18n::tr(fr, "Palier", "Tier"),
                tier_short_code(rec.min_tier)
            )
        };
        draw_scaled_text(draw, &qty_str, [dp[0] + 36.0, dp[1] + 22.0], 0.72, if repair_rec { MC_CYAN_DARK } else { MC_AMBER_DARK }, false, false);

        draw_mc_divider(draw, dp[0] + 8.0, dp[1] + 36.0, dp[2] - 16.0);
        draw_scaled_text(draw, crate::i18n::tr(fr, "Ingrédients", "Ingredients"), [dp[0] + 8.0, dp[1] + 41.0], 0.76, MC_TEXT_SUB, false, false);

        let max_craftable = max_craftable_batches(rec.ingredients, &st.hud.inventory_counts);
        let mut iy = dp[1] + 52.0;
        let ing_row_h = if rec.ingredients.len() >= 4 { 19.0 } else { 22.0 };
        let ing_pitch = ing_row_h + 2.5;
        for &(iid, need) in rec.ingredients {
            let have = st.hud.inventory_counts.get(iid).copied().unwrap_or(0);
            let ok = have >= need;
            let ir = [dp[0] + 8.0, iy, dp[2] - 16.0, ing_row_h];
            draw_mc_stone_card(
                draw,
                ir,
                Some(if ok { 0xFFD2E8D6 } else { 0xFFE8CACA }),
                Some(if ok { MC_GREEN_DARK } else { MC_RED_DARK }),
                None,
            );
            let ico_sz = (ing_row_h - 4.0).min(16.0);
            draw_item_id(host, draw, iid, [ir[0] + 4.0, ir[1] + (ing_row_h - ico_sz) * 0.5], ico_sz);
            let ing_loc = crate::i18n::item_label(host, fr, iid);
            draw_scaled_text(draw, &truncate_str(&ing_loc, 18), [ir[0] + 22.0, ir[1] + (ing_row_h - 7.0) * 0.5], 0.70, MC_TEXT_DARK, false, false);
            let cnt_txt = format!("{have}/{need}");
            let cw = scaled_text_width(draw, &cnt_txt, 0.72, false);
            draw_scaled_text(draw, &cnt_txt, [ir[0] + ir[2] - cw - 4.0, ir[1] + (ing_row_h - 7.0) * 0.5], 0.72, if ok { MC_GREEN_DARK } else { MC_RED_DARK }, false, false);
            iy += ing_pitch;
        }

        let open_pos = st.hud.open_block.as_ref().map(|b| b.pos);
        let can_craft = can_execute_bench_craft(&bench_id, max_craftable, open_pos);
        let bpos = open_pos.unwrap_or([0, 0, 0]);

        if repair_rec {
            draw_scaled_text(
                draw,
                crate::i18n::tr(
                    fr,
                    "Répare 1 outil endommagé dans votre sac.",
                    "Repairs 1 damaged item in your bag.",
                ),
                [dp[0] + 8.0, dp[1] + dp[3] - 44.0],
                0.68,
                MC_TEXT_SUB,
                false,
                false,
            );
            draw_bx_button(
                draw,
                buttons,
                mouse,
                [dp[0] + 8.0, dp[1] + dp[3] - 28.0, dp[2] - 16.0, 20.0],
                crate::i18n::tr(fr, "Réparer (100 %)", "Repair (100%)"),
                BxButtonStyle::PrimaryGreen,
                !can_craft,
                can_craft.then(|| {
                    ButtonAction::Send(UiAction::BenchCraft {
                        pos: bpos,
                        bench_id,
                        recipe_id: rec.id.to_owned(),
                        times: 1,
                    })
                }),
            );
        } else {
            // Surgical Quantity Selector (`- / [n] / + / MAX`) on existing `#C6C6C6` stone pane (`D-BETA-08`)
            let qy = dp[1] + dp[3] - 48.0;
            if max_craftable == 0 {
                draw_scaled_text(
                    draw,
                    crate::i18n::tr(fr, "Ingrédients manquants", "Missing ingredients"),
                    [dp[0] + 10.0, qy + 4.0],
                    0.72,
                    MC_RED_DARK,
                    false,
                    false,
                );
            } else {
                st.bench_times = st.bench_times.clamp(1, max_craftable.max(1));
                let times = st.bench_times;
                let qx = dp[0] + 8.0;
                draw_bx_button(draw, buttons, mouse, [qx, qy, 18.0, 15.0], "-", BxButtonStyle::Secondary, times <= 1, Some(ButtonAction::BenchTimesDelta(-1)));
                let val_box = [qx + 21.0, qy, 34.0, 15.0];
                draw_mc_panel_inset(draw, val_box, Some(MC_BG_LIGHT), None);
                let vt = format!("×{times}");
                let vtw = scaled_text_width(draw, &vt, 0.74, false);
                draw_scaled_text(draw, &vt, [val_box[0] + (val_box[2] - vtw) * 0.5, qy + 4.0], 0.74, MC_TEXT_DARK, false, false);
                draw_bx_button(draw, buttons, mouse, [qx + 58.0, qy, 18.0, 15.0], "+", BxButtonStyle::Secondary, times >= max_craftable, Some(ButtonAction::BenchTimesDelta(1)));
                draw_bx_button(
                    draw,
                    buttons,
                    mouse,
                    [qx + 80.0, qy, (dp[2] - 96.0).max(46.0), 15.0],
                    &format!("MAX {max_craftable}"),
                    BxButtonStyle::Secondary,
                    times >= max_craftable,
                    Some(ButtonAction::BenchTimesMax(max_craftable)),
                );
            }

            let craft_times = st.bench_times.clamp(1, max_craftable.max(1));
            let made_cnt = craft_times * rec.output_count;
            let craft_lbl = if max_craftable > 0 && made_cnt > 1 {
                format!("{} ×{made_cnt}", crate::i18n::tr(fr, "Créer", "Craft"))
            } else {
                crate::i18n::tr(fr, "Fabriquer", "Craft").to_owned()
            };
            // In parentheses, how many items the inventory allows in all.
            let all_lbl = format!(
                "{} ({})",
                crate::i18n::tr(fr, "Tout", "Craft All"),
                max_craftable * rec.output_count
            );
            let half_btn = ((dp[2] - 20.0) * 0.5).floor();
            draw_bx_button(
                draw,
                buttons,
                mouse,
                [dp[0] + 8.0, dp[1] + dp[3] - 28.0, half_btn - 6.0, 20.0],
                &craft_lbl,
                BxButtonStyle::PrimaryGreen,
                !can_craft,
                can_craft.then(|| {
                    ButtonAction::Send(UiAction::BenchCraft {
                        pos: bpos,
                        bench_id: bench_id.clone(),
                        recipe_id: rec.id.to_owned(),
                        times: craft_times,
                    })
                }),
            );
            draw_bx_button(
                draw,
                buttons,
                mouse,
                [dp[0] + 6.0 + half_btn, dp[1] + dp[3] - 28.0, (dp[2] - 14.0 - half_btn).max(48.0), 20.0],
                &all_lbl,
                BxButtonStyle::PrimaryBlue,
                !can_craft,
                can_craft.then(|| {
                    ButtonAction::Send(UiAction::BenchCraft {
                        pos: bpos,
                        bench_id,
                        recipe_id: rec.id.to_owned(),
                        times: max_craftable.max(1),
                    })
                }),
            );
        }
    } else if is_tool_bench && st.bench_repair_tab && q_low.is_empty() {
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Réparation d'outils", "Tool Repair"),
            [dp[0] + 10.0, dp[1] + 16.0],
            0.84,
            MC_TEXT_DARK,
            false,
            false,
        );
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Débloquée au Palier 2", "Unlocks at Tier 2"),
            [dp[0] + 10.0, dp[1] + 34.0],
            0.74,
            MC_CYAN_DARK,
            false,
            false,
        );
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "(Marteau en Fer + lingot)", "(Iron Hammer + 1 ingot)"),
            [dp[0] + 10.0, dp[1] + 46.0],
            0.70,
            MC_TEXT_SUB,
            false,
            false,
        );
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Palier 4 : Borne de Recharge", "Tier 4: Charging Pad repair"),
            [dp[0] + 10.0, dp[1] + 64.0],
            0.70,
            MC_TEXT_SUB,
            false,
            false,
        );
    } else {
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Aucune recette.", "No matching recipes."),
            [dp[0] + 14.0, dp[1] + 24.0],
            0.80,
            MC_TEXT_SUB,
            false,
            false,
        );
    }

    (rect, tooltip)
}

// =========================================================================
// 5. WIRELESS / POCKET TERMINAL (`#C6C6C6` Stone + `widget/text_field` + `#8B8B8B` Slots)
// =========================================================================

fn render_terminal_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 342.0, 232.0);
    let [x, y, w, h] = rect;
    let mut tooltip = None;

    let snap = st.hud.open_terminal.clone().unwrap_or(TerminalSnapshot {
        is_pocket: false,
        silo_count: 0,
        entries: Vec::new(),
    });

    draw_mc_window(draw, rect, "");
    let title = if snap.is_pocket {
        crate::i18n::tr(fr, "Terminal de poche", "Pocket Terminal")
    } else {
        crate::i18n::tr(fr, "Terminal sans fil", "Wireless Terminal")
    };
    draw_scaled_text(draw, title, [x + 10.0, y + 7.5], 0.94, MC_TEXT_DARK, false, false);
    draw_scaled_text(draw, &format!("{} Silos", snap.silo_count), [x + 124.0, y + 8.5], 0.74, MC_TEXT_SUB, false, false);

    draw_bx_button(draw, buttons, mouse, [x + w - 126.0, y + 5.0, 46.0, 15.0], crate::i18n::tr(fr, "Prendre", "Take"), if !st.terminal_store_mode { BxButtonStyle::PrimaryBlue } else { BxButtonStyle::Secondary }, false, Some(ButtonAction::TerminalSetStoreMode(false)));
    draw_bx_button(draw, buttons, mouse, [x + w - 77.0, y + 5.0, 48.0, 15.0], crate::i18n::tr(fr, "Ranger", "Store"), if st.terminal_store_mode { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::Secondary }, false, Some(ButtonAction::TerminalSetStoreMode(true)));
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 23.0, w - 16.0);

    // Category tabs + Sort
    let cats = [
        (0u8, crate::i18n::tr(fr, "Tous", "All")),
        (1, crate::i18n::tr(fr, "Minerai", "Ores")),
        (2, crate::i18n::tr(fr, "Lingots", "Bars")),
        (3, crate::i18n::tr(fr, "Pièces", "Parts")),
        (4, crate::i18n::tr(fr, "Ferme", "Farm")),
        (5, crate::i18n::tr(fr, "Atome", "Nuclear")),
    ];
    for (i, &(cid, clbl)) in cats.iter().enumerate() {
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 10.0 + (i as f32) * 41.0, y + 27.0, 39.0, 15.0],
            clbl,
            if st.terminal_category == cid { BxButtonStyle::ActiveTab } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::TerminalCategory(cid)),
        );
    }
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + w - 50.0, y + 27.0, 40.0, 15.0],
        if st.terminal_sort_alpha { "A-Z" } else { crate::i18n::tr(fr, "Qté", "Count") },
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::TerminalToggleSort),
    );

    // Native `widget/text_field` Search Bar
    draw_mc_text_field(
        draw,
        buttons,
        mouse,
        [x + 10.0, y + 46.0, w - 20.0, 15.0],
        &st.search_query,
        crate::i18n::tr(fr, "Chercher un objet...", "Search items..."),
        st.search_focused,
        st.tick_counter,
    );

    let q_low = st.search_query.to_lowercase();
    let mut items: Vec<(String, String, u32)> = if st.terminal_store_mode {
        st.hud
            .inventory_counts
            .iter()
            .filter_map(|(id, &cnt)| {
                if cnt == 0 {
                    return None;
                }
                let loc = crate::i18n::item_label(host, fr, id);
                if q_low.is_empty() || loc.to_lowercase().contains(&q_low) || id.to_lowercase().contains(&q_low) {
                    Some((id.clone(), loc, cnt))
                } else {
                    None
                }
            })
            .collect()
    } else {
        snap.entries
            .iter()
            .filter_map(|e| {
                if st.terminal_category != 0 && e.category != st.terminal_category {
                    return None;
                }
                let loc = crate::i18n::item_label(host, fr, &e.item_id);
                if q_low.is_empty() || loc.to_lowercase().contains(&q_low) || e.label.to_lowercase().contains(&q_low) {
                    Some((e.item_id.clone(), loc, e.count))
                } else {
                    None
                }
            })
            .collect()
    };
    if st.terminal_sort_alpha {
        items.sort_by(|a, b| a.1.cmp(&b.1));
    } else {
        items.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    }
    if st.terminal_selected >= items.len() {
        st.terminal_selected = 0;
    }

    // 7-Column Native `#8B8B8B` Slot Grid (dynamically sized to never overlap bottom action bar on compact screens)
    let grid = [x + 10.0, y + 65.0, w - 20.0, (h - 97.0).max(56.0)];
    draw_mc_panel_inset(draw, grid, Some(0xFFA0A0A0), None);
    st.modal_clip_rect = Some(grid);

    let cols = 7usize;
    let cw = 43.0;
    let ch = 36.0;
    let rows_cnt = items.len().div_ceil(cols);
    st.modal_max_scroll = ((rows_cnt as f32) * ch + 6.0 - grid[3]).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);

    let clip_inner = [grid[0] + 1.0, grid[1] + 1.0, grid[2] - 8.0, grid[3] - 2.0];
    let _ = draw.push_clip(clip_inner);
    for (idx, (iid, lbl, cnt)) in items.iter().enumerate() {
        let c = idx % cols;
        let r = idx / cols;
        let cx = grid[0] + 6.0 + (c as f32) * cw;
        let cy = grid[1] + 4.0 + (r as f32) * ch - st.modal_scroll;
        if cy + ch < grid[1] || cy > grid[1] + grid[3] {
            continue;
        }
        let tile = [cx, cy, 39.0, 32.0];
        let sel = idx == st.terminal_selected;
        let hov = point_in(mouse, tile) && point_in(mouse, clip_inner);
        draw_mc_slot(
            draw,
            tile,
            if sel {
                Some(0xFF5D7BB0)
            } else if hov {
                Some(0xFFA2A2A2)
            } else {
                None
            },
        );
        if sel {
            draw_rect_outline(draw, tile, 1.0, BX_GOLD);
        }
        draw_item_id(host, draw, iid, [tile[0] + 11.5, tile[1] + 3.0], 16.0);
        let cstr = format_compact_rate(*cnt);
        let ctw = scaled_text_width(draw, &cstr, 0.68, false);
        draw_scaled_text(draw, &cstr, [tile[0] + 19.5 - ctw * 0.5, tile[1] + 21.0], 0.68, BX_TEXT_WHITE, false, true);
        if let Some(hr) = crate::clip_hit_rect(tile, clip_inner) {
            buttons.push(HitButton { rect: hr, kind: ButtonAction::SelectTerminalItem(idx) });
        }
        if hov {
            tooltip = Some(vec![Text::literal(format!("{lbl} ({})", fmt_commas(*cnt as u64)))]);
        }
    }
    let _ = draw.pop_clip();
    draw_scrollbar(draw, [grid[0] + grid[2] - 6.0, grid[1] + 1.0, 5.0, grid[3] - 2.0], st.modal_scroll, st.modal_max_scroll);

    // Bottom Native Action Bar
    let ay = y + h - 28.0;
    if let Some((iid, lbl, cnt)) = items.get(st.terminal_selected) {
        draw_scaled_text(draw, &truncate_str(&format!("{lbl} ({})", fmt_commas(*cnt as u64)), 24), [x + 10.0, ay + 6.0], 0.78, MC_TEXT_DARK, false, false);
        if st.terminal_store_mode {
            draw_bx_button(draw, buttons, mouse, [x + 164.0, ay, 56.0, 19.0], crate::i18n::tr(fr, "Ranger 64", "Store 64"), BxButtonStyle::PrimaryGreen, false, Some(ButtonAction::Send(UiAction::TerminalStore { item_id: iid.clone(), all: false })));
            draw_bx_button(draw, buttons, mouse, [x + 224.0, ay, 108.0, 19.0], crate::i18n::tr(fr, "Tout ranger", "Store All"), BxButtonStyle::PrimaryBlue, false, Some(ButtonAction::Send(UiAction::TerminalStore { item_id: iid.clone(), all: true })));
        } else {
            draw_bx_button(draw, buttons, mouse, [x + 164.0, ay, 50.0, 19.0], crate::i18n::tr(fr, "Prend 1", "Take 1"), BxButtonStyle::Secondary, false, Some(ButtonAction::Send(UiAction::TerminalTake { item_id: iid.clone(), amount: 1 })));
            draw_bx_button(draw, buttons, mouse, [x + 218.0, ay, 56.0, 19.0], crate::i18n::tr(fr, "Prend 64", "Take 64"), BxButtonStyle::PrimaryGreen, false, Some(ButtonAction::Send(UiAction::TerminalTake { item_id: iid.clone(), amount: 64 })));
            draw_bx_button(draw, buttons, mouse, [x + 278.0, ay, 54.0, 19.0], crate::i18n::tr(fr, "Remplir", "Fill"), BxButtonStyle::PrimaryBlue, false, Some(ButtonAction::Send(UiAction::TerminalTakeFill { item_id: iid.clone() })));
        }
    } else {
        draw_scaled_text(draw, crate::i18n::tr(fr, "Aucun objet disponible.", "No items available."), [x + 10.0, ay + 6.0], 0.78, MC_TEXT_SUB, false, false);
    }

    (rect, tooltip)
}

// =========================================================================
// 6. QUESTS -> delegated to `crate::quest_sidebar` (full-height right sidebar)
// =========================================================================

// =========================================================================
// 7. PARTICLE COLLIDER (`#C6C6C6` Stone Frame + `#141824` Industrial Monitors + Native `Take`/`Hold`)
// =========================================================================

fn render_collider_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    // Compacted `404×228` + clamped so 1280×720 (`427×240`) NEVER clips close or timing strip (`P0-27`)!
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 404.0, 228.0);
    let [x, y, w, _h] = rect;
    let mut tooltip = None;

    let c = st.hud.open_collider.clone().unwrap_or(ColliderSnapshot {
        focus_need: 480_000,
        state: "Waiting for 16 Star Alloy".into(),
        ..Default::default()
    });
    let ready_count = c.lasers_ready.max(c.lasers_firing);

    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, "baf2:collider", [x + 9.0, y + 5.0], 18.0);
    draw_scaled_text(draw, crate::i18n::tr(fr, "Collisionneur", "Collider"), [x + 32.0, y + 5.0], 1.00, MC_TEXT_DARK, false, false);
    draw_scaled_text(
        draw,
        &if fr {
            format!("{ready_count}/4 Lasers · produit de la Matière Nova")
        } else {
            format!("{ready_count} of 4 Lasers · makes Nova Matter")
        },
        [x + 32.0, y + 16.5],
        0.74,
        MC_TEXT_SUB,
        false,
        false,
    );
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.0, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 26.5, w - 16.0);

    // === LEFT COLUMN (`w = 206`) ===
    let lx = x + 10.0;
    let lw = 206.0;

    let top_mon = [lx, y + 30.0, lw, 68.0];
    draw_mc_monitor(draw, top_mon, None);
    draw_scaled_text(draw, crate::i18n::tr(fr, "Prochaine Matière Nova", "Next Nova Matter"), [lx + 7.0, top_mon[1] + 5.0], 0.96, BX_TEXT_WHITE, true, true);

    let fr_ratio = if c.focus_need > 0 {
        (c.focus as f32 / c.focus_need as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let fbar = [lx + 7.0, top_mon[1] + 19.0, lw - 14.0, 6.5];
    draw.fill(fbar, 0xFF0D111E);
    draw_rect_outline(draw, fbar, 1.0, MC_MONITOR_BORDER);
    if fr_ratio > 0.0 {
        draw.fill([fbar[0] + 1.0, fbar[1] + 1.0, (fbar[2] - 2.0) * fr_ratio, fbar[3] - 2.0], 0xFFD946EF);
    }

    let f_num = fmt_commas(c.focus_per_s as u64);
    let fn_w = scaled_text_width(draw, &f_num, 0.80, true);
    draw_scaled_text(draw, &f_num, [lx + 7.0, top_mon[1] + 29.0], 0.80, BX_TEXT_WHITE, true, false);
    let f_lbl = " focus/s";
    let fl_w = scaled_text_width(draw, f_lbl, 0.76, false);
    draw_scaled_text(draw, f_lbl, [lx + 7.0 + fn_w, top_mon[1] + 29.5], 0.76, BX_TEXT_MUTED, false, false);
    let p_txt = format!("⚡ {}/s", format_compact_rate(c.power_draw));
    draw_scaled_text(draw, &p_txt, [lx + 7.0 + fn_w + fl_w + 8.0, top_mon[1] + 29.0], 0.78, BX_GOLD, true, false);

    let banner = [lx + 6.0, top_mon[1] + 43.0, lw - 12.0, 18.0];
    let is_running = c.lasers_firing > 0;
    let accent_bar = if is_running { BX_SURPLUS_GREEN } else { BX_AMBER };
    draw.fill(banner, MC_MONITOR_CARD);
    draw.fill([banner[0], banner[1], 2.5, banner[3]], accent_bar);
    let state_loc = crate::i18n::said(&c.state, fr);
    draw_scaled_text(
        draw,
        &truncate_str(&state_loc, 35),
        [banner[0] + 7.0, banner[1] + 5.0],
        0.74,
        if is_running { BX_SURPLUS_GREEN } else { 0xFFF2AA52 },
        true,
        false,
    );

    // 3 Side-by-Side Resource Cards (`y + 102`, `h = 66`)
    let cy = y + 102.0;
    let cw = 66.0;
    let ch = 66.0;
    let gap = 4.0;
    let sky_fill = 0xFF66C5F2;
    let click_load_tip = crate::i18n::tr(
        fr,
        "Clic : charger Alliage Stellaire & Poudre Luminescente (ou convoyeurs)",
        "Click to load Star Alloy & Glow Dust (or feed by belt)",
    );

    let sa_card = [lx, cy, cw, ch];
    let sa_hov = point_in(mouse, sa_card);
    draw_mc_monitor(draw, sa_card, None);
    if sa_hov {
        draw_rect_outline(draw, [sa_card[0] + 1.0, sa_card[1] + 1.0, cw - 2.0, ch - 2.0], 1.0, BX_GOLD);
        tooltip = Some(vec![Text::literal(click_load_tip)]);
    }
    draw_item_id(host, draw, "baf2:star_alloy", [sa_card[0] + 4.0, sa_card[1] + 5.0], 11.0);
    draw_scaled_text(draw, &truncate_str(&crate::i18n::item_label(host, fr, "baf2:star_alloy"), 10), [sa_card[0] + 16.5, sa_card[1] + 7.0], 0.64, BX_TEXT_WHITE, false, false);
    let sa_rdy = c.star_alloy.min(16);
    draw_scaled_text(draw, &format!("{sa_rdy}/16"), [sa_card[0] + 5.0, sa_card[1] + 22.0], 0.78, if sa_rdy < 16 { 0xFFF2AA52 } else { BX_TEXT_WHITE }, true, false);
    draw_bx_bar(draw, [sa_card[0] + 5.0, sa_card[1] + 35.0, cw - 10.0, 5.5], sa_rdy as f32 / 16.0, sky_fill);
    draw_scaled_text(draw, &format!("{}/64", c.star_alloy), [sa_card[0] + 5.0, sa_card[1] + 46.0], 0.66, BX_TEXT_MUTED, false, false);
    buttons.push(HitButton { rect: sa_card, kind: ButtonAction::Send(UiAction::ColliderInsertInputs { pos: c.pos }) });

    let gd_card = [lx + cw + gap, cy, cw, ch];
    let gd_hov = point_in(mouse, gd_card);
    draw_mc_monitor(draw, gd_card, None);
    if gd_hov {
        draw_rect_outline(draw, [gd_card[0] + 1.0, gd_card[1] + 1.0, cw - 2.0, ch - 2.0], 1.0, BX_GOLD);
        tooltip = Some(vec![Text::literal(click_load_tip)]);
    }
    draw_item_id(host, draw, "baf2:glow_dust", [gd_card[0] + 4.0, gd_card[1] + 5.0], 11.0);
    draw_scaled_text(draw, &truncate_str(&crate::i18n::item_label(host, fr, "baf2:glow_dust"), 10), [gd_card[0] + 16.5, gd_card[1] + 7.0], 0.64, BX_TEXT_WHITE, false, false);
    let gd_rdy = c.glow_dust.min(4);
    draw_scaled_text(draw, &format!("{gd_rdy}/4"), [gd_card[0] + 5.0, gd_card[1] + 22.0], 0.78, if gd_rdy < 4 { 0xFFF2AA52 } else { BX_TEXT_WHITE }, true, false);
    draw_bx_bar(draw, [gd_card[0] + 5.0, gd_card[1] + 35.0, cw - 10.0, 5.5], gd_rdy as f32 / 4.0, sky_fill);
    draw_scaled_text(draw, &format!("{}/32", c.glow_dust), [gd_card[0] + 5.0, gd_card[1] + 46.0], 0.66, BX_TEXT_MUTED, false, false);
    buttons.push(HitButton { rect: gd_card, kind: ButtonAction::Send(UiAction::ColliderInsertInputs { pos: c.pos }) });

    let nm_card = [lx + (cw + gap) * 2.0, cy, cw, ch];
    draw_mc_monitor(draw, nm_card, None);
    draw_item_id(host, draw, "baf2:nova_matter", [nm_card[0] + 4.0, nm_card[1] + 5.0], 11.0);
    draw_scaled_text(draw, &truncate_str(&crate::i18n::item_label(host, fr, "baf2:nova_matter"), 10), [nm_card[0] + 16.5, nm_card[1] + 7.0], 0.62, BX_TEXT_WHITE, false, false);
    draw_scaled_text(draw, &format!("{}/16", c.nova_out), [nm_card[0] + 5.0, nm_card[1] + 22.0], 0.76, BX_TEXT_WHITE, true, false);
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [nm_card[0] + 5.0, nm_card[1] + 40.0, cw - 10.0, 19.0],
        crate::i18n::tr(fr, "Prendre", "Take"),
        if c.nova_out > 0 { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::Secondary },
        c.nova_out == 0,
        Some(ButtonAction::Send(UiAction::ColliderTakeOutput { pos: c.pos })),
    );

    let hy = y + 174.0;
    draw_mc_checkbox(
        draw,
        buttons,
        mouse,
        [lx, hy, lw, 34.0],
        [lx + 2.0, hy + 4.0],
        c.hold,
        crate::i18n::tr(fr, "Retenir", "Hold"),
        if c.hold { MC_AMBER_DARK } else { MC_TEXT_DARK },
        ButtonAction::Send(UiAction::ColliderToggleHold { pos: c.pos }),
    );
    draw_scaled_text(
        draw,
        crate::i18n::tr(
            fr,
            "Met en pause pour garder le courant",
            "Pauses new Nova Matter so the Core",
        ),
        [lx + 18.0, hy + 19.0],
        0.64,
        MC_TEXT_SUB,
        false,
        false,
    );
    draw_scaled_text(
        draw,
        crate::i18n::tr(fr, "pour la Charge du Cœur", "Charge gets the power"),
        [lx + 18.0, hy + 27.5],
        0.64,
        MC_TEXT_SUB,
        false,
        false,
    );

    // === RIGHT COLUMN (`w = 172`) ===
    let rx: f32 = x + 224.0;
    let rw: f32 = (x + w - 10.0 - rx).max(150.0);

    let cell: f32 = 13.0;
    let gsz: f32 = cell * 7.0;
    let radar_box = [rx + ((rw - (gsz + 6.0)) * 0.5).floor(), y + 30.0, gsz + 6.0, gsz + 6.0];
    draw_mc_monitor(draw, radar_box, None);
    let gx0 = radar_box[0] + 3.0;
    let gy0 = radar_box[1] + 3.0;
    for i in 1..7 {
        let off = i as f32 * cell;
        draw.fill([gx0 + off, gy0, 1.0, gsz], 0x2E4B5B82);
        draw.fill([gx0, gy0 + off, gsz, 1.0], 0x2E4B5B82);
    }

    let center_x = gx0 + 3.0 * cell + cell * 0.5;
    let center_y = gy0 + 3.0 * cell + cell * 0.5;
    let cardinal_offsets: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

    for (i, &(dx, dy)) in cardinal_offsets.iter().enumerate() {
        let s = c.laser_slots[i];
        let dist = c.laser_dists[i].clamp(0, 3) as i32;
        if (s == 1 || s == 2) && dist > 0 {
            let beam_col = if s == 2 { 0xEEFF45C6 } else { 0xBB67306F };
            let lx_c = gx0 + (3 + dx * dist) as f32 * cell + cell * 0.5;
            let ly_c = gy0 + (3 + dy * dist) as f32 * cell + cell * 0.5;
            if dx == 0 {
                draw.fill([center_x - 2.0, ly_c.min(center_y), 4.0, (ly_c - center_y).abs()], beam_col);
            } else {
                draw.fill([lx_c.min(center_x), center_y - 2.0, (lx_c - center_x).abs(), 4.0], beam_col);
            }
        }
    }

    for (i, &(dx, dy)) in cardinal_offsets.iter().enumerate() {
        let s = c.laser_slots[i];
        let dist = c.laser_dists[i].clamp(0, 3) as i32;
        if s > 0 && dist > 0 {
            let box_r = [
                gx0 + (3 + dx * dist) as f32 * cell + 0.5,
                gy0 + (3 + dy * dist) as f32 * cell + 0.5,
                cell - 1.0,
                cell - 1.0,
            ];
            let (fill, edge) = match s {
                2 => (0xFF56476A, 0xFFFF72DE),
                1 => (0xFF474E5E, 0xFFB8C2D4),
                3 | 4 => (0xFF5B222A, BX_DANGER_RED),
                _ => (0xFF33394A, BX_CARD_BORDER),
            };
            draw.fill(box_r, fill);
            draw_rect_outline(draw, box_r, 1.0, edge);
        }
    }

    let cbox = [gx0 + 3.0 * cell, gy0 + 3.0 * cell, cell, cell];
    draw.fill([cbox[0] - 2.0, cbox[1] - 2.0, cell + 4.0, cell + 4.0], 0x38FFB820);
    draw.fill([cbox[0] - 1.0, cbox[1] - 1.0, cell + 2.0, cell + 2.0], 0x66FFB820);
    draw.fill(cbox, 0xFF363C4A);
    draw_rect_outline(draw, cbox, 1.5, BX_GOLD);

    let dir_names = if fr {
        ["Nord", "Est", "Sud", "Ouest"]
    } else {
        ["North", "East", "South", "West"]
    };
    let mut dy_row = y + 131.0;
    for (i, dname) in dir_names.iter().enumerate() {
        let rr = [rx, dy_row, rw, 12.5];
        let s = c.laser_slots[i];
        let (bar_col, status_word, txt_col) = match s {
            2 => (0xFFFF5AD6, crate::i18n::tr(fr, "actif", "firing"), BX_TEXT_WHITE),
            1 => (0xFF58B9F2, crate::i18n::tr(fr, "prêt", "ready"), BX_TEXT_WHITE),
            3 => (BX_DANGER_RED, crate::i18n::tr(fr, "bloqué", "blocked"), 0xFFFF9898),
            4 => (BX_AMBER, crate::i18n::tr(fr, "mal orienté", "aimed wrong"), 0xFFF2AA52),
            _ => (0xFF444F6B, crate::i18n::tr(fr, "vide", "empty"), BX_TEXT_MUTED),
        };
        draw_mc_monitor(draw, rr, Some(bar_col));
        draw_scaled_text(draw, &format!("{dname} : {status_word}"), [rr[0] + 7.0, rr[1] + 2.5], 0.74, txt_col, true, false);
        dy_row += 13.8;
    }

    draw_scaled_text(
        draw,
        crate::i18n::tr(fr, "Durée par Matière Nova :", "Nova Matter every:"),
        [rx, y + 190.0],
        0.66,
        MC_TEXT_SUB,
        false,
        false,
    );
    let pills: [(u8, &str, f32); 4] = [
        (1, "1 · 8m", 35.0),
        (2, "2 · 3m12", 44.0),
        (3, "3 · 1m36", 44.0),
        (4, "4 · 1m", 35.0),
    ];
    let mut px_pill = rx;
    for (cnt, lbl, pw) in pills {
        let pr = [px_pill, y + 201.0, pw, 15.0];
        let active_pill = ready_count == cnt;
        draw_mc_monitor(draw, pr, None);
        if active_pill {
            draw_rect_outline(draw, pr, 1.5, BX_GOLD);
        }
        let tw = scaled_text_width(draw, lbl, 0.66, true);
        draw_scaled_text(
            draw,
            lbl,
            [pr[0] + (pr[2] - tw) * 0.5, pr[1] + 4.5],
            0.66,
            if active_pill { BX_GOLD } else { BX_TEXT_WHITE },
            true,
            false,
        );
        px_pill += pw + 2.5;
    }

    (rect, tooltip)
}

// =========================================================================
// 8. PURE `#C6C6C6` STONE SPECIALIST MODALS (Condenser, Core, Star Forge, Silo, Sorting Gate, Drop Pad, Islands)
// =========================================================================

fn render_condenser_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 254.0, 168.0);
    let [x, y, w, _h] = rect;
    let snap = st.hud.open_block.clone().unwrap_or_default();

    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, &snap.block_id, [x + 8.0, y + 5.0], 16.0);
    draw_scaled_text(draw, crate::i18n::tr(fr, "Condenseur", "Condenser"), [x + 28.0, y + 8.0], 0.94, MC_TEXT_DARK, false, false);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 23.0, w - 16.0);

    let mult = horizon_baf2_proto::coupler_multiplier(snap.coupler_level);
    let w_rate = horizon_baf2_proto::water_maker_rate("baf2:condenser", true, snap.coupler_level);
    let p_draw = snap.power_rate.unsigned_abs();
    draw_scaled_text(
        draw,
        &format!("⚡ {p_draw}/s · max +{w_rate} {}/s ({mult}×)", crate::i18n::tr(fr, "eau", "water")),
        [x + 12.0, y + 30.0],
        0.78,
        MC_AMBER_DARK,
        false,
        false,
    );

    // Upgrade Coupler Stone Slot
    let urect = [x + 12.0, y + 45.0, w - 24.0, 26.0];
    draw_mc_panel_inset(draw, urect, Some(if snap.coupler_level > 0 { 0xFFAEC7D4 } else { MC_BG_INSET }), None);
    draw_dashed_outline(draw, urect, if snap.coupler_level > 0 { MC_CYAN_DARK } else { MC_TEXT_SUB });
    let ulbl = if snap.coupler_level > 0 {
        crate::i18n::tr(fr, "Cliquez pour retirer le coupleur", "Click to remove coupler")
    } else {
        crate::i18n::tr(fr, "Cliquez pour installer un coupleur", "Click to install coupler")
    };
    draw_scaled_text(draw, ulbl, [urect[0] + 8.0, urect[1] + 9.0], 0.72, MC_TEXT_DARK, false, false);
    buttons.push(HitButton {
        rect: urect,
        kind: ButtonAction::Send(if snap.coupler_level > 0 {
            UiAction::RemoveCoupler { pos: snap.pos }
        } else {
            UiAction::InstallCoupler { pos: snap.pos }
        }),
    });

    // Water bar + Details
    let w_stored = snap.fluid_stored;
    let w_cap = snap.fluid_cap;
    draw_scaled_text(draw, &format!("{} {}/{}", crate::i18n::tr(fr, "Eau", "Water"), format_compact_rate(w_stored), format_compact_rate(w_cap)), [x + 12.0, y + 81.0], 0.74, MC_CYAN_DARK, false, false);
    draw_bx_button(draw, buttons, mouse, [x + w - 58.0, y + 78.0, 46.0, 14.0], crate::i18n::tr(fr, "Détails", "Details"), BxButtonStyle::Secondary, false, Some(ButtonAction::Send(UiAction::OpenWaterDetails { pos: snap.pos, cryo: false })));
    draw_bx_bar(draw, [x + 12.0, y + 95.0, w - 24.0, 7.0], (w_stored as f32 / w_cap.max(1) as f32).clamp(0.0, 1.0), BX_CYAN);

    // Island power bar + Details
    draw_scaled_text(
        draw,
        &format!(
            "{} {}/{}",
            crate::i18n::tr(fr, "Courant", "Island power"),
            format_compact_rate(st.hud.island_power.round() as u32),
            format_compact_rate(st.hud.island_power_cap.round() as u32)
        ),
        [x + 12.0, y + 111.0],
        0.74,
        MC_AMBER_DARK,
        false,
        false,
    );
    draw_bx_button(draw, buttons, mouse, [x + w - 58.0, y + 108.0, 46.0, 14.0], crate::i18n::tr(fr, "Détails", "Details"), BxButtonStyle::Secondary, false, Some(ButtonAction::Send(UiAction::OpenIslandPower)));
    let pr = if st.hud.island_power_cap > 0.0 {
        (st.hud.island_power / st.hud.island_power_cap).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    draw_bx_bar(draw, [x + 12.0, y + 125.0, w - 24.0, 7.0], pr, BX_GOLD);

    let (st_txt, st_col) = if let Some(why) = &snap.stalled_reason {
        (crate::i18n::said(why, fr), MC_RED_DARK)
    } else if snap.activity == Some(horizon_baf2_proto::MachineActivity::Running) {
        (format!("{} · +{w_rate}/s", crate::i18n::tr(fr, "En marche", "Running")), MC_GREEN_DARK)
    } else {
        (crate::i18n::tr(fr, "En attente de demande", "Waiting for demand").to_owned(), MC_AMBER_DARK)
    };
    draw_scaled_text(draw, &st_txt, [x + 12.0, y + 144.0], 0.76, st_col, false, false);
    (rect, None)
}

/// `(row_h, pitch)` for the Core's list, so that every item a tier asks for fits in `avail_h`:
/// two lines a row where there is room (`CORE_ROW_TWO_LINES`), one line on a small screen.
pub(crate) fn core_req_row_metrics(req_count: usize, avail_h: f32) -> (f32, f32) {
    let pitch = (avail_h / req_count.max(1) as f32).clamp(13.5, 26.0);
    ((pitch - 2.0).max(12.0), pitch)
}

/// Rows at least this tall show the progress bar under the name of the item.
const CORE_ROW_TWO_LINES: f32 = 17.5;

/// How far the next tier is, from 0 to 1: each item it asks for weighs the same.
pub(crate) fn core_progress(reqs: &[CoreReqProgress]) -> f32 {
    if reqs.is_empty() {
        return 1.0;
    }
    let parts: f32 = reqs
        .iter()
        .map(|req| req.delivered.min(req.required) as f32 / req.required.max(1) as f32)
        .sum();
    parts / reqs.len() as f32
}

/// What the player carries of an item the Core still wants.
pub(crate) fn core_deliverable(req: &CoreReqProgress, carried: u32) -> u32 {
    carried.min(req.required.saturating_sub(req.delivered))
}

/// The Core: on the left what it asks for, one row and its own buttons per item; on the right
/// what the next tier brings.
fn render_core_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    use crate::i18n::tr;
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 412.0, 232.0);
    let [x, y, w, h] = rect;
    let pos_opt = st.hud.open_block.as_ref().map(|b| b.pos);
    let tier = st.hud.core_tier.clamp(1, MAX_CORE_TIER);
    let next = (tier + 1).min(MAX_CORE_TIER);
    let at_max = st.hud.core_reqs.is_empty();
    let mut tooltip = None;

    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, "baf2:homestead_core", [x + 8.0, y + 5.0], 16.0);
    draw_scaled_text(draw, tier_display_name_i18n(tier, fr), [x + 28.0, y + 9.0], 0.90, MC_TEXT_DARK, false, false);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);

    if let (Some(report), Some(page)) = (&st.hud.core_moves, st.core_moves_page) {
        core_moves::draw_report(host, draw, buttons, mouse, rect, report, page, pos_opt, fr);
        return (rect, None);
    }

    // The way to the next tier, over the whole width.
    let done = core_progress(&st.hud.core_reqs);
    let goal = if at_max {
        tr(fr, "Palier maximum atteint", "Maximum tier reached").to_owned()
    } else {
        format!("{} {}", tr(fr, "Vers :", "Next:"), tier_display_name_i18n(next, fr))
    };
    let goal_w = scaled_text_width(draw, &goal, 0.74, false);
    draw_scaled_text(
        draw,
        &goal,
        [x + w - 25.0 - goal_w, y + 9.5],
        0.74,
        if at_max { MC_GREEN_DARK } else { MC_AMBER_DARK },
        false,
        false,
    );
    draw_bx_bar(draw, [x + 10.0, y + 25.0, w - 20.0, 8.0], done, BX_SAFE_GREEN);
    // Rounded down: 100 % only once everything is in.
    let percent = format!("{} %", (done * 100.0).floor() as u32);
    let percent_w = scaled_text_width(draw, &percent, 0.66, true);
    draw_scaled_text(draw, &percent, [x + (w - percent_w) * 0.5, y + 26.2], 0.66, BX_TEXT_WHITE, true, true);

    let pane_y = y + 37.0;
    let pane_h = (h - 67.0).max(60.0);
    let gains_w = ((w - 26.0) * 0.34).floor().clamp(96.0, 136.0);
    let list = [x + 10.0, pane_y, w - 26.0 - gains_w, pane_h];
    let gains = [x + w - 10.0 - gains_w, pane_y, gains_w, pane_h];
    draw_mc_panel_inset(draw, list, Some(MC_BG_INSET), None);
    draw_mc_panel_inset(draw, gains, Some(MC_BG_INSET), None);
    render_core_gains(host, draw, st, gains, at_max, fr);

    let (lx, lw) = (list[0] + 4.0, list[2] - 8.0);
    let mut bottom = list[1] + list[3] - 3.0;
    if let Some(ref charge) = st.hud.core_charge {
        let charge_h = if charge.items.is_empty() { 28.0 } else { 41.0 };
        bottom -= charge_h;
        render_core_charge(host, draw, buttons, mouse, charge, pos_opt, [lx, bottom, lw, charge_h], fr);
        bottom -= 2.0;
    }
    if !st.hud.core_mission.is_empty() {
        let title = if fr && !st.hud.core_mission_fr.is_empty() {
            st.hud.core_mission_fr.as_str()
        } else {
            st.hud.core_mission.as_str()
        };
        bottom -= 10.0;
        let line = format!("! {} {title}", tr(fr, "Mission à finir :", "Mission to finish:"));
        draw_scaled_text(draw, &truncate_str(&line, (lw / 4.0) as usize), [lx + 2.0, bottom + 2.0], 0.68, MC_AMBER_DARK, false, false);
    }

    let mut ready = 0;
    if at_max {
        draw_scaled_text(
            draw,
            tr(fr, "Le Cœur n'a plus besoin de rien.", "The Core needs nothing more."),
            [lx + 4.0, list[1] + 9.0],
            0.78,
            MC_GREEN_DARK,
            false,
            false,
        );
        draw_scaled_text(
            draw,
            tr(fr, "La suite se joue à la Forge Stellaire.", "The Star Forge comes next."),
            [lx + 4.0, list[1] + 21.0],
            0.72,
            MC_TEXT_SUB,
            false,
            false,
        );
    }
    let top = list[1] + 4.0;
    let (row_h, pitch) = core_req_row_metrics(st.hud.core_reqs.len(), bottom - top);
    let two_lines = row_h >= CORE_ROW_TWO_LINES;
    for (i, req) in st.hud.core_reqs.iter().enumerate() {
        let row = [lx, top + i as f32 * pitch, lw, row_h];
        let complete = req.delivered >= req.required;
        let carried = st.hud.inventory_counts.get(&req.item_id).copied().unwrap_or(0);
        let deliverable = core_deliverable(req, carried);
        ready += deliverable;
        draw_mc_stone_card(draw, row, complete.then_some(0xFFD2E8D6), complete.then_some(MC_GREEN_DARK), None);

        let icon = (row_h - 4.0).clamp(9.0, 16.0);
        draw_item_id(host, draw, &req.item_id, [row[0] + 4.0, row[1] + (row_h - icon) * 0.5], icon);
        let name = crate::i18n::item_label(host, fr, &req.item_id);
        let count = format!("{}/{}", req.delivered.min(req.required), req.required);
        let count_col = if complete { MC_GREEN_DARK } else { MC_TEXT_DARK };
        let count_w = scaled_text_width(draw, &count, 0.70, false);

        // The two buttons at the end of the row, or the word that says it is over.
        let all_w = 56.0;
        let one_w = 20.0;
        let all_btn = [row[0] + row[2] - all_w - 3.0, row[1] + 1.5, all_w, row_h - 3.0];
        let one_btn = [all_btn[0] - one_w - 2.0, all_btn[1], one_w, all_btn[3]];
        if complete {
            let over = tr(fr, "Livré ✓", "Delivered ✓");
            let over_w = scaled_text_width(draw, over, 0.74, false);
            let at = [row[0] + row[2] - over_w - 8.0, row[1] + (row_h - 6.0) * 0.5];
            draw_scaled_text(draw, over, at, 0.74, MC_GREEN_DARK, false, false);
        } else {
            let send = |amount| pos_opt.map(|pos| ButtonAction::Send(UiAction::CoreDeliver { pos, item_id: req.item_id.clone(), amount }));
            let nothing = deliverable == 0 || pos_opt.is_none();
            let label = if deliverable > 0 {
                format!("{} {deliverable}", tr(fr, "Livrer", "Deliver"))
            } else {
                tr(fr, "Livrer", "Deliver").to_owned()
            };
            draw_bx_button(draw, buttons, mouse, one_btn, "+1", BxButtonStyle::Secondary, nothing, send(1));
            draw_bx_button(draw, buttons, mouse, all_btn, &label, BxButtonStyle::PrimaryGreen, nothing, send(deliverable));
        }

        let text_x = row[0] + icon + 8.0;
        let text_w = (one_btn[0] - 4.0 - text_x).max(20.0);
        if two_lines {
            let name_y = row[1] + (row_h - 16.0) * 0.5;
            draw_scaled_text(draw, &truncate_str(&name, (text_w / 4.2) as usize), [text_x, name_y], 0.74, MC_TEXT_DARK, false, false);
            let bar_w = (text_w - count_w - 4.0).max(12.0);
            let ratio = req.delivered as f32 / req.required.max(1) as f32;
            draw_bx_bar(draw, [text_x, name_y + 9.5, bar_w, 5.0], ratio, if complete { BX_SAFE_GREEN } else { BX_GOLD });
            draw_scaled_text(draw, &count, [text_x + bar_w + 4.0, name_y + 9.0], 0.70, count_col, false, false);
        } else {
            let text_y = row[1] + (row_h - 6.0) * 0.5;
            let name_chars = ((text_w - count_w - 4.0) / 4.2).max(4.0) as usize;
            draw_scaled_text(draw, &truncate_str(&name, name_chars), [text_x, text_y], 0.70, MC_TEXT_DARK, false, false);
            draw_scaled_text(draw, &count, [text_x + text_w - count_w, text_y], 0.70, count_col, false, false);
        }
        if point_in(mouse, [row[0], row[1], one_btn[0] - row[0], row_h]) {
            let missing = req.required.saturating_sub(req.delivered);
            tooltip = Some(vec![
                Text::literal(name),
                Text::literal(format!("{} {}", tr(fr, "Reste à livrer :", "Still wanted:"), fmt_commas(u64::from(missing)))),
                Text::literal(format!("{} {}", tr(fr, "Sur vous :", "You carry:"), fmt_commas(u64::from(carried)))),
            ]);
        }
    }

    let report = st.hud.core_moves.as_ref();
    let btn_w = if let Some(report) = report {
        let pending = report.links.iter().filter(|l| !l.repaired).count();
        let label = if pending > 0 {
            format!("{} ({pending})", tr(fr, "Raccords", "Connections"))
        } else {
            format!("{} ✓", tr(fr, "Raccords", "Connections"))
        };
        let style = if pending > 0 {
            BxButtonStyle::PrimaryGold
        } else {
            BxButtonStyle::Secondary
        };
        let width = scaled_text_width(draw, &label, 0.80, false).ceil() + 16.0;
        draw_bx_button(
            draw, buttons, mouse, [x + w - width - 10.0, y + h - 25.0, width, 18.0],
            &label, style, false, Some(ButtonAction::CoreMovesPage(Some(0))),
        );
        ((w - width - 32.0) * 0.5).floor()
    } else {
        ((w - 26.0) * 0.5).floor()
    };
    let all_label = if ready > 0 {
        format!("{} ({ready})", tr(fr, "Tout livrer", "Deliver All"))
    } else if report.is_some() {
        tr(fr, "Rien à livrer", "Nothing to deliver").to_owned()
    } else {
        tr(fr, "Rien à livrer sur vous", "Nothing to Deliver").to_owned()
    };
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 10.0, y + h - 25.0, btn_w, 18.0],
        &all_label,
        BxButtonStyle::PrimaryGreen,
        pos_opt.is_none() || ready == 0,
        pos_opt.map(|pos| ButtonAction::Send(UiAction::CoreDeliverAll { pos })),
    );
    // Never greyed out for want of moss: the answer says where it grows.
    let moss = st.hud.inventory_counts.get("baf2:dusk_moss").copied().unwrap_or(0);
    let feed = [x + 16.0 + btn_w, y + h - 25.0, btn_w, 18.0];
    draw_bx_button(
        draw,
        buttons,
        mouse,
        feed,
        &format!("{} ({moss}) : +500 E", if report.is_some() { tr(fr, "Mousse", "Moss") } else { tr(fr, "Mousse Crépusculaire", "Dusk Moss") }),
        BxButtonStyle::PrimaryBlue,
        pos_opt.is_none(),
        pos_opt.map(|pos| ButtonAction::Send(UiAction::CoreFeedDuskMoss { pos })),
    );
    if point_in(mouse, feed) {
        tooltip = Some(vec![
            Text::literal(tr(fr, "Donne une Mousse Crépusculaire au Cœur", "Feeds one Dusk Moss to the Core")),
            Text::literal(format!(
                "{} {}/{}",
                tr(fr, "Énergie de l'île :", "Island power:"),
                format_compact_rate(st.hud.island_power.round() as u32),
                format_compact_rate(st.hud.island_power_cap.round() as u32)
            )),
        ]);
    }
    (rect, tooltip)
}

/// What the island has today and what the next tier makes of it.
fn render_core_gains(host: &dyn ClientHost, draw: &mut dyn DrawContext, st: &ClientUiState, pane: [f32; 4], at_max: bool, fr: bool) {
    use crate::i18n::tr;
    let tier = st.hud.core_tier.clamp(1, MAX_CORE_TIER);
    let next = (tier + 1).min(MAX_CORE_TIER);
    let (gx, gw) = (pane[0] + 6.0, pane[2] - 12.0);
    let floor = pane[1] + pane[3] - 3.0;
    let mut gy = pane[1] + 5.0;
    let head = if at_max { tr(fr, "Votre île", "Your Island") } else { tr(fr, "Ce que vous gagnez", "What You Get") };
    draw_scaled_text(draw, head, [gx, gy], 0.74, MC_TEXT_SUB, false, false);
    gy += 10.0;
    draw_mc_divider(draw, gx, gy, gw);
    gy += 5.0;

    let (size, bigger) = (st.hud.island_size, st.hud.next_island_size.max(st.hud.island_size));
    let lines = if at_max {
        [
            (tr(fr, "Île", "Island"), format!("{size}×{size}")),
            (tr(fr, "Machines", "Machines"), format!("{}/{}", st.hud.machine_count, st.hud.machine_cap)),
            (tr(fr, "Convoyeurs", "Belts"), format!("{}/{}", st.hud.belt_count, st.hud.belt_cap)),
        ]
    } else {
        [
            (tr(fr, "Île", "Island"), format!("{size} → {bigger}")),
            (tr(fr, "Machines", "Machines"), format!("{} → {}", tier_machine_cap(tier), tier_machine_cap(next))),
            (tr(fr, "Convoyeurs", "Belts"), format!("{} → {}", tier_belt_cap(tier), tier_belt_cap(next))),
        ]
    };
    for (label, value) in lines {
        draw_scaled_text(draw, label, [gx, gy], 0.72, MC_TEXT_DARK, false, false);
        let value_w = scaled_text_width(draw, &value, 0.72, false);
        draw_scaled_text(draw, &value, [gx + gw - value_w, gy], 0.72, MC_GREEN_DARK, false, false);
        gy += 11.0;
    }
    if at_max {
        return;
    }
    let recipes = BENCH_RECIPES.iter().filter(|r| r.min_tier == next).count();
    if recipes > 0 && gy + 9.0 < floor {
        let line = format!("+{recipes} {}", tr(fr, "nouvelles recettes", "new recipes"));
        draw_scaled_text(draw, &line, [gx, gy], 0.72, MC_BLUE_DARK, false, false);
        gy += 12.0;
    }
    if st.hud.next_tier_reward_items.is_empty() || gy + 28.0 > floor {
        return;
    }
    draw_mc_divider(draw, gx, gy, gw);
    gy += 5.0;
    draw_scaled_text(draw, tr(fr, "En cadeau", "Gifts"), [gx, gy], 0.72, MC_TEXT_SUB, false, false);
    gy += 10.0;
    for (item, count) in &st.hud.next_tier_reward_items {
        if gy + 14.0 > floor {
            break;
        }
        draw_item_id(host, draw, item, [gx, gy], 13.0);
        let line = format!("{count}× {}", crate::i18n::item_label(host, fr, item));
        draw_scaled_text(draw, &truncate_str(&line, ((gw - 16.0) / 4.0) as usize), [gx + 16.0, gy + 3.5], 0.70, MC_TEXT_DARK, false, false);
        gy += 15.0;
    }
}

/// The charge the high tiers must hold: time, power and the items they take in the meantime.
#[allow(clippy::too_many_arguments)]
fn render_core_charge(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    charge: &CoreChargeSnapshot,
    pos_opt: Option<[i32; 3]>,
    card: [f32; 4],
    fr: bool,
) {
    use crate::i18n::tr;
    draw_mc_monitor(draw, card, Some(BX_GOLD));
    let mut line = format!("{} {}/{} s", tr(fr, "Charge", "Charge"), charge.elapsed_s, charge.required_s);
    if charge.power_req > 0 {
        line.push_str(&format!(" · ⚡ {}/{} W/s", format_compact_rate(charge.power_cur), format_compact_rate(charge.power_req)));
    }
    let btn = [card[0] + card[2] - 50.0, card[1] + 6.0, 45.0, 15.0];
    let room = ((btn[0] - card[0] - 10.0) / 4.0) as usize;
    draw_scaled_text(draw, &truncate_str(&line, room), [card[0] + 7.0, card[1] + 5.0], 0.70, BX_GOLD, true, false);
    draw_bx_bar(
        draw,
        [card[0] + 7.0, card[1] + 15.0, btn[0] - card[0] - 13.0, 6.0],
        charge.elapsed_s as f32 / charge.required_s.max(1) as f32,
        BX_GOLD,
    );
    let label = if charge.active { tr(fr, "Pause", "Pause") } else { tr(fr, "Lancer", "Charge") };
    draw_bx_button(
        draw,
        buttons,
        mouse,
        btn,
        label,
        BxButtonStyle::PrimaryBlue,
        pos_opt.is_none(),
        pos_opt.map(|pos| ButtonAction::Send(UiAction::CoreToggleCharge { pos })),
    );
    let mut ix = card[0] + 7.0;
    for item in charge.items.iter().take(3) {
        draw_item_id(host, draw, &item.item_id, [ix, card[1] + 25.0], 12.0);
        let rate = format!("{}/{}/min", item.cur_per_min, item.req_per_min);
        let color = if item.cur_per_min >= item.req_per_min { BX_SURPLUS_GREEN } else { BX_AMBER };
        draw_scaled_text(draw, &rate, [ix + 14.0, card[1] + 28.0], 0.68, color, true, false);
        ix += 14.0 + scaled_text_width(draw, &rate, 0.68, true) + 8.0;
    }
}

fn render_star_forge_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 314.0, 188.0);
    let [x, y, w, h] = rect;
    let pos_opt = st.hud.open_block.as_ref().map(|b| b.pos);

    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, "baf2:forge_hopper", [x + 8.0, y + 5.0], 16.0);
    draw_scaled_text(draw, crate::i18n::tr(fr, "La Forge Stellaire", "The Endless Forge"), [x + 28.0, y + 8.0], 0.94, MC_TEXT_DARK, false, false);
    draw_scaled_text(draw, &format!("{} {}", crate::i18n::tr(fr, "Rang", "Rank"), st.hud.forge_rank), [x + w - 64.0, y + 8.5], 0.78, MC_AMBER_DARK, false, false);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 23.0, w - 16.0);

    let kind = if st.hud.forge_is_matter {
        crate::i18n::tr(fr, "Commande Matière", "Matter Order")
    } else {
        crate::i18n::tr(fr, "Commande Étoile", "Star Order")
    };
    draw_scaled_text(draw, &format!("{kind} #{}", st.hud.forge_order_num.max(1)), [x + 12.0, y + 30.0], 0.88, MC_TEXT_DARK, false, false);
    let hint_loc = crate::i18n::said(&st.hud.forge_reward_hint, fr);
    draw_scaled_text(draw, &truncate_str(&hint_loc, 56), [x + 12.0, y + 42.0], 0.72, MC_TEXT_SUB, false, false);

    let mut cy = y + 58.0;
    for chip in st.hud.forge_chips.iter().take(4) {
        let rr = [x + 12.0, cy, w - 24.0, 20.0];
        let done = chip.have >= chip.need;
        draw_mc_stone_card(
            draw,
            rr,
            Some(if done { 0xFFD2E8D6 } else { MC_BG_LIGHT }),
            Some(if done { MC_GREEN_DARK } else { MC_TEXT_SUB }),
            None,
        );
        draw_item_id(host, draw, &chip.item_id, [rr[0] + 4.0, rr[1] + 2.0], 16.0);
        draw_scaled_text(draw, &crate::i18n::item_label(host, fr, &chip.item_id), [rr[0] + 24.0, rr[1] + 6.0], 0.76, MC_TEXT_DARK, false, false);
        let ct = format!("{}/{}", chip.have, chip.need);
        let cw = scaled_text_width(draw, &ct, 0.76, false);
        draw_scaled_text(draw, &ct, [rr[0] + rr[2] - cw - 6.0, rr[1] + 6.0], 0.76, if done { MC_GREEN_DARK } else { MC_AMBER_DARK }, false, false);
        cy += 23.0;
    }

    draw_bx_button(draw, buttons, mouse, [x + 12.0, y + h - 28.0, w - 24.0, 20.0], crate::i18n::tr(fr, "Livrer les objets de la commande", "Deliver Order Items"), BxButtonStyle::PrimaryGreen, pos_opt.is_none(), pos_opt.map(|pos| ButtonAction::Send(UiAction::StarForgeDeliver { pos })));
    (rect, None)
}

fn render_silo_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 266.0, 156.0);
    let [x, y, w, _h] = rect;
    let snap = st.hud.open_block.clone().unwrap_or(BlockSnapshot { silo_cap: 4096, ..Default::default() });

    draw_mc_window(draw, rect, "");
    draw_item_id(host, draw, &snap.block_id, [x + 8.0, y + 5.0], 16.0);
    draw_scaled_text(draw, &crate::i18n::item_label(host, fr, &snap.block_id), [x + 28.0, y + 8.0], 0.94, MC_TEXT_DARK, false, false);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 23.0, w - 16.0);

    let sc = [x + 12.0, y + 30.0, w - 24.0, 49.0];
    draw_mc_stone_card(draw, sc, None, None, Some(BX_GOLD));
    draw_mc_slot(draw, [sc[0] + 9.0, sc[1] + 12.0, 24.0, 24.0], None);
    if let Some(ref item) = snap.silo_item {
        draw_item_id(host, draw, item, [sc[0] + 13.0, sc[1] + 16.0], 16.0);
        draw_scaled_text(draw, &crate::i18n::item_label(host, fr, item), [sc[0] + 40.0, sc[1] + 9.0], 0.86, MC_TEXT_DARK, false, false);
    } else {
        draw_scaled_text(draw, crate::i18n::tr(fr, "Silo vide", "Empty Silo"), [sc[0] + 40.0, sc[1] + 9.0], 0.86, MC_TEXT_SUB, false, false);
    }
    let ratio = if snap.silo_cap > 0 { snap.silo_count as f32 / snap.silo_cap as f32 } else { 0.0 };
    draw_bx_bar(draw, [sc[0] + 40.0, sc[1] + 23.0, sc[2] - 50.0, 7.0], ratio, BX_GOLD);
    draw_scaled_text(draw, &format!("{} / {}", fmt_commas(snap.silo_count as u64), fmt_commas(snap.silo_cap as u64)), [sc[0] + 40.0, sc[1] + 34.0], 0.76, MC_AMBER_DARK, false, false);

    draw_bx_button(draw, buttons, mouse, [x + 12.0, y + 90.0, 76.0, 19.0], crate::i18n::tr(fr, "Déposer 64", "Deposit 64"), BxButtonStyle::PrimaryBlue, false, Some(ButtonAction::Send(UiAction::SiloDeposit { pos: snap.pos, all: false })));
    draw_bx_button(draw, buttons, mouse, [x + 95.0, y + 90.0, 76.0, 19.0], crate::i18n::tr(fr, "Tout déposer", "Deposit All"), BxButtonStyle::PrimaryGreen, false, Some(ButtonAction::Send(UiAction::SiloDeposit { pos: snap.pos, all: true })));
    draw_bx_button(draw, buttons, mouse, [x + 178.0, y + 90.0, 76.0, 19.0], if snap.silo_locked { crate::i18n::tr(fr, "Verrouillé", "Locked") } else { crate::i18n::tr(fr, "Verrouiller", "Lock Item") }, if snap.silo_locked { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary }, false, Some(ButtonAction::Send(UiAction::SiloToggleLock { pos: snap.pos })));

    draw_bx_button(draw, buttons, mouse, [x + 12.0, y + 116.0, 76.0, 19.0], crate::i18n::tr(fr, "Prendre 1", "Take 1"), BxButtonStyle::Secondary, snap.silo_count == 0, Some(ButtonAction::Send(UiAction::SiloWithdraw { pos: snap.pos, amount: 1 })));
    draw_bx_button(draw, buttons, mouse, [x + 95.0, y + 116.0, 76.0, 19.0], crate::i18n::tr(fr, "Prendre 64", "Take 64"), BxButtonStyle::PrimaryBlue, snap.silo_count == 0, Some(ButtonAction::Send(UiAction::SiloWithdraw { pos: snap.pos, amount: 64 })));
    draw_bx_button(draw, buttons, mouse, [x + 178.0, y + 116.0, 76.0, 19.0], crate::i18n::tr(fr, "Prendre 256", "Take 256"), BxButtonStyle::Secondary, snap.silo_count == 0, Some(ButtonAction::Send(UiAction::SiloWithdraw { pos: snap.pos, amount: 256 })));
    (rect, None)
}

fn render_sorting_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 278.0, 154.0);
    let [x, y, w, h] = rect;
    let mut tooltip = None;
    let snap = st.hud.open_block.clone().unwrap_or_default();

    draw_mc_window(draw, rect, "");
    draw_scaled_text(draw, crate::i18n::tr(fr, "Porte de tri — Filtre gauche", "Sorting Gate — Left Filter"), [x + 10.0, y + 8.0], 0.90, MC_TEXT_DARK, false, false);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 23.0, w - 16.0);

    let cur_lbl = snap
        .filter_item
        .as_deref()
        .map(|id| crate::i18n::item_label(host, fr, id))
        .unwrap_or_else(|| crate::i18n::tr(fr, "Aucun (passe tout droit)", "None (passes straight)").to_owned());
    draw_scaled_text(draw, &format!("{} : {cur_lbl}", crate::i18n::tr(fr, "Filtre actif", "Active filter")), [x + 12.0, y + 29.0], 0.78, MC_BLUE_DARK, false, false);

    // 10×2 Native `#8B8B8B` Recessed Preset Slots
    for (idx, &pid) in SORTING_FILTER_PRESETS.iter().take(20).enumerate() {
        let col = (idx % 10) as f32;
        let row = (idx / 10) as f32;
        let tile = [x + 12.0 + col * 25.0, y + 46.0 + row * 25.0, 22.0, 22.0];
        let sel = snap.filter_item.as_deref() == Some(pid);
        let hov = point_in(mouse, tile);
        draw_mc_slot(
            draw,
            tile,
            if sel {
                Some(0xFF4F8C5F)
            } else if hov {
                Some(0xFFA2A2A2)
            } else {
                None
            },
        );
        if sel {
            draw_rect_outline(draw, tile, 1.0, BX_GOLD);
        }
        draw_item_id(host, draw, pid, [tile[0] + 3.0, tile[1] + 3.0], 16.0);
        buttons.push(HitButton { rect: tile, kind: ButtonAction::Send(UiAction::SetSortingFilter { pos: snap.pos, item_id: Some(pid.to_owned()) }) });
        if hov {
            tooltip = Some(vec![Text::literal(crate::i18n::item_label(host, fr, pid))]);
        }
    }

    draw_bx_button(draw, buttons, mouse, [x + 12.0, y + h - 28.0, 120.0, 19.0], crate::i18n::tr(fr, "Effacer le filtre", "Clear Filter"), BxButtonStyle::DangerRed, false, Some(ButtonAction::Send(UiAction::SetSortingFilter { pos: snap.pos, item_id: None })));
    draw_bx_button(draw, buttons, mouse, [x + 142.0, y + h - 28.0, 124.0, 19.0], crate::i18n::tr(fr, "Tourner la porte", "Rotate Gate"), BxButtonStyle::Secondary, false, Some(ButtonAction::Send(UiAction::RotateBlock { pos: snap.pos })));
    (rect, tooltip)
}

fn render_drop_pad_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    // Compacted `356×228` + clamped so 1280×720 (`427×240`) NEVER clips (`P0-27`)!
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 356.0, 228.0);
    let [x, y, w, h] = rect;

    draw_mc_window(draw, rect, "");
    draw_scaled_text(draw, crate::i18n::tr(fr, "Drop Pad — Le Wild", "Drop Pad — The Wilds"), [x + 10.0, y + 7.5], 0.94, MC_TEXT_DARK, false, false);
    if let Some(ref wh) = st.hud.wilds_hud {
        let timer = format!("Reset {}", crate::world_overlay::format_countdown(wh.reset_in_secs));
        let tw = scaled_text_width(draw, &timer, 0.74, false);
        draw_scaled_text(draw, &timer, [x + w - tw - 26.0, y + 8.5], 0.74, MC_CYAN_DARK, false, false);
    }
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.0, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 22.0, w - 16.0);

    draw_scaled_text(
        draw,
        crate::i18n::tr(
            fr,
            "Une seule entrée : atterrissage au hasard en zone calme. Nouvelle carte à chaque reset.",
            "Single entry: random landing in a calm zone. Fresh map on every 3h reset.",
        ),
        [x + 10.0, y + 26.5],
        0.66,
        MC_TEXT_SUB,
        false,
        false,
    );
    let enter = if st.in_wilds() {
        crate::i18n::tr(fr, "Atterrir ailleurs dans le Wild", "Land elsewhere in the Wilds")
    } else {
        crate::i18n::tr(fr, "Entrer dans le Wild", "Enter the Wilds")
    };
    draw_bx_button(draw, buttons, mouse, [x + 10.0, y + 38.0, w - 20.0, 20.0], enter, BxButtonStyle::PrimaryGreen, false, Some(ButtonAction::Send(UiAction::TeleportWilds { biome: 0 })));

    draw_scaled_text(draw, crate::i18n::tr(fr, "Les sept contrées du Wild", "The Seven Biomes of the Wilds"), [x + 10.0, y + 63.0], 0.72, MC_TEXT_DARK, false, false);
    let mut tooltip: Option<Vec<Text>> = None;
    let footer_y = y + h - 25.0;
    let grid_top = y + 73.0;
    let avail_grid_h = (footer_y - 4.0 - grid_top).max(60.0);
    let card_w = ((w - 24.0) * 0.5).floor();
    let row_stride = (avail_grid_h / 4.0).clamp(15.0, 30.0);
    let card_h = (row_stride - 2.0).max(13.0);
    let show_icons = card_h >= 22.0;
    for (i, b) in WILDS_BIOMES.iter().take(7).enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let cr = [x + 10.0 + col * (card_w + 4.0), grid_top + row * row_stride, card_w, card_h];
        let hov = point_in(mouse, cr);
        let (b_name, b_wonder, b_benefits) = if fr {
            (b.name, b.wonder, b.benefits)
        } else {
            match b.index {
                0 => ("Struck Woods", "The Struck Tree", "Safe zone · Wood, coal, iron, farms and wheat"),
                1 => ("Salt Sea", "The Beached Freighter", "Safe zone · Abundant copper, iron, wrecks"),
                2 => ("Shattered Peaks", "The Broken Bridge", "PvP · Voltite & diamond (Vein Breaker), gold"),
                3 => ("Forge Marsh", "The Forge City", "Safe zone · Iron, copper, Dusk Moss, some gold"),
                4 => ("Ochre Badlands", "The Great Pit", "Safe zone · Deep mines, gold (Iron Hammer)"),
                5 => ("Ashlands", "The Crater Forge", "PvP · Uranium (Starbore Drill), Voltite, lava"),
                _ => ("Impact Field", "The Comet Heart", "PvP · Comet ore & Uranium (Starbore Drill)"),
            }
        };
        draw_mc_stone_card(draw, cr, Some(MC_BG_LIGHT), if hov { Some(MC_AMBER_DARK) } else { None }, Some(b.accent_argb));
        draw_scaled_text(draw, &truncate_str(b_name, 20), [cr[0] + 7.0, cr[1] + 3.0], 0.72, MC_TEXT_DARK, false, false);
        let (ptxt, pbg, pfg) = if b.pvp_enabled {
            ("PVP", 0xFF9E1F1F, 0xFFFFE4E4)
        } else {
            (crate::i18n::tr(fr, "CALME", "SAFE"), 0xFF1A6B2A, 0xFFE2FFE8)
        };
        let pw = scaled_text_width(draw, ptxt, 0.60, true) + 6.0;
        let px = cr[0] + cr[2] - pw - 4.0;
        draw.fill([px, cr[1] + 2.5, pw, 8.5], pbg);
        draw_scaled_text(draw, ptxt, [px + 3.0, cr[1] + 4.0], 0.60, pfg, true, false);

        if show_icons {
            let mut ix = cr[0] + 7.0;
            for &(item_id, _lbl) in b.loot_items.iter().take(5) {
                draw_item_id(host, draw, item_id, [ix, cr[1] + 13.0], 10.0);
                ix += 13.0;
            }
        }
        if hov {
            let loot_list: Vec<String> = b.loot_items.iter().map(|&(id, _)| crate::i18n::item_label(host, fr, id)).collect();
            tooltip = Some(vec![
                Text::literal(format!("{} ({})", b_name, if b.pvp_enabled { crate::i18n::tr(fr, "PvP actif", "PvP ON") } else { crate::i18n::tr(fr, "zone calme", "safe zone") })),
                Text::literal(format!("{} : {}", crate::i18n::tr(fr, "Merveille", "Wonder"), b_wonder)),
                Text::literal(b_benefits),
                Text::literal(format!("{} : {}", crate::i18n::tr(fr, "Ressources", "Resources"), loot_list.join(", "))),
            ]);
        }
    }
    let note = [x + 10.0 + card_w + 10.0, grid_top + 3.0 * row_stride + 1.0];
    if row_stride >= 20.0 {
        draw_scaled_text(draw, crate::i18n::tr(fr, "Grottes, mines, fermes, coffres :", "Caves, mines, farms, chests:"), note, 0.60, MC_TEXT_SUB, false, false);
        draw_scaled_text(draw, crate::i18n::tr(fr, "le bord de carte est plus riche.", "the outer edge holds richer loot."), [note[0], note[1] + 7.0], 0.60, MC_TEXT_SUB, false, false);
        if row_stride >= 24.0 {
            draw_scaled_text(draw, crate::i18n::tr(fr, "Les coffres rares exigent une clé.", "Rare chests require a Wilds key."), [note[0], note[1] + 14.0], 0.60, MC_TEXT_SUB, false, false);
        }
    }

    let home_w = ((w - 26.0) * 0.60).floor().max(110.0);
    let hub_w = (w - 26.0 - home_w).max(80.0);
    draw_bx_button(draw, buttons, mouse, [x + 10.0, footer_y, home_w, 18.0], crate::i18n::tr(fr, "Retour Île (/home)", "Return Home (/home)"), BxButtonStyle::PrimaryBlue, false, Some(ButtonAction::Send(UiAction::TeleportHome)));
    draw_bx_button(draw, buttons, mouse, [x + 16.0 + home_w, footer_y, hub_w, 18.0], "Hub (/hub)", BxButtonStyle::PrimaryBlue, false, Some(ButtonAction::Send(UiAction::TeleportHub)));
    (rect, tooltip)
}

fn render_achievements_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 346.0, 216.0);
    let [x, y, w, h] = rect;

    let total = BAF2_ACHIEVEMENTS.len();
    let unlocked_count = st.hud.unlocked_achievements.len().min(total);
    let title = if fr {
        format!("Succès Minefactory ({unlocked_count}/{total})")
    } else {
        format!("Minefactory Achievements ({unlocked_count}/{total})")
    };
    draw_mc_window(draw, rect, &title);
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 22.0, w - 16.0);

    let pct = if total > 0 { unlocked_count as f32 / total as f32 } else { 0.0 };
    draw_bx_bar(draw, [x + 10.0, y + 26.0, w - 20.0, 7.0], pct, BX_GOLD);

    let tabs: [(u8, &str); 6] = [
        (0, crate::i18n::tr(fr, "Tous", "All")),
        (1, crate::i18n::tr(fr, "Île", "Island")),
        (2, "Wilds"),
        (3, crate::i18n::tr(fr, "Ingé", "Eng.")),
        (4, "Social"),
        (5, crate::i18n::tr(fr, "Quêtes", "Quests")),
    ];
    let tab_w = ((w - 20.0 - 15.0) / 6.0).floor();
    for (idx, (id, lbl)) in tabs.iter().enumerate() {
        let tx = x + 10.0 + (idx as f32) * (tab_w + 3.0);
        let active = st.achievement_category_tab == *id;
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [tx, y + 37.0, tab_w, 15.0],
            lbl,
            if active { BxButtonStyle::ActiveTab } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::SelectAchievementTab(*id)),
        );
    }

    let filter_cat = match st.achievement_category_tab {
        1 => Some(AchievementCategory::Island),
        2 => Some(AchievementCategory::Wilds),
        3 => Some(AchievementCategory::Engineering),
        4 => Some(AchievementCategory::Community),
        5 => Some(AchievementCategory::Quests),
        _ => None,
    };
    let filtered: Vec<_> = BAF2_ACHIEVEMENTS
        .iter()
        .filter(|a| filter_cat.is_none_or(|c| a.category == c))
        .collect();

    let list_y = y + 56.0;
    let list_h = (h - 66.0).max(60.0);
    let list_w = w - 26.0;
    let list_rect = [x + 10.0, list_y, list_w, list_h];
    draw_mc_panel_inset(draw, list_rect, None, None);
    st.modal_clip_rect = Some(list_rect);

    let cols = 2usize;
    let card_w = ((list_w - 14.0) / 2.0).floor();
    let card_h = 34.0;
    let rows = filtered.len().div_ceil(cols);
    let content_h = (rows as f32) * (card_h + 4.0) + 6.0;
    st.modal_max_scroll = (content_h - list_h).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);

    let mut tip: Option<Vec<Text>> = None;
    let _ = draw.push_clip([list_rect[0] + 2.0, list_rect[1] + 2.0, list_rect[2] - 4.0, list_rect[3] - 4.0]);
    for (idx, ach) in filtered.iter().enumerate() {
        let col = (idx % cols) as f32;
        let row = (idx / cols) as f32;
        let cx = list_rect[0] + 5.0 + col * (card_w + 4.0);
        let cy = list_rect[1] + 5.0 + row * (card_h + 4.0) - st.modal_scroll;
        if cy + card_h < list_rect[1] || cy > list_rect[1] + list_rect[3] {
            continue;
        }
        let cr = [cx, cy, card_w, card_h];
        let unlocked = st.hud.unlocked_achievements.iter().any(|id| id == ach.id);
        let accent = match ach.frame {
            AchievementFrame::Task => BX_GOLD,
            AchievementFrame::Goal => BX_SAFE_GREEN,
            AchievementFrame::Challenge => crate::BX_VIOLET,
        };
        draw_mc_stone_card(
            draw,
            cr,
            Some(if unlocked { 0xFFDFF0E0 } else { MC_BG_INSET }),
            Some(if unlocked { MC_GREEN_DARK } else { MC_TEXT_SUB }),
            Some(if unlocked { accent } else { MC_TEXT_SUB }),
        );
        draw_mc_slot(draw, [cx + 5.0, cy + 7.0, 20.0, 20.0], None);
        draw_item_id(host, draw, ach.icon_item, [cx + 7.0, cy + 9.0], 16.0);
        let badge = if unlocked { "✓ " } else { "" };
        let ach_title = ach.title_for(fr);
        let ach_desc = ach.description_for(fr);
        draw_scaled_text(
            draw,
            &truncate_str(&format!("{badge}{ach_title}"), 19),
            [cx + 28.0, cy + 6.0],
            0.76,
            if unlocked { MC_GREEN_DARK } else { MC_TEXT_DARK },
            false,
            false,
        );
        draw_scaled_text(
            draw,
            &truncate_str(ach_desc, 24),
            [cx + 28.0, cy + 17.5],
            0.62,
            MC_TEXT_SUB,
            false,
            false,
        );
        if point_in(mouse, cr) && point_in(mouse, list_rect) {
            tip = Some(vec![
                Text::literal(format!("{ach_title} [{}]", ach.category.label_for(fr))),
                Text::literal(ach_desc),
                Text::literal(if unlocked {
                    crate::i18n::tr(fr, "Statut : Débloqué ✓", "Status: Unlocked ✓")
                } else {
                    crate::i18n::tr(fr, "Statut : Verrouillé", "Status: Locked")
                }),
            ]);
        }
    }
    let _ = draw.pop_clip();
    if st.modal_max_scroll > 0.5 {
        draw_scrollbar(draw, [x + w - 14.0, list_y, 6.0, list_h], st.modal_scroll, st.modal_max_scroll);
    }
    (rect, tip)
}

fn draw_reactor_face_icon(draw: &mut dyn DrawContext, r: [f32; 4]) {
    draw.fill(r, MC_MONITOR_BG);
    draw_rect_outline(draw, r, 1.0, BX_STROKE_DARK);
    draw.fill([r[0] + 3.5, r[1] + 3.5, 3.5, 3.5], BX_AMBER);
    draw.fill([r[0] + 11.0, r[1] + 3.5, 3.5, 3.5], BX_AMBER);
    draw.fill([r[0] + 3.5, r[1] + 11.5, 11.0, 2.5], BX_AMBER);
}

#[allow(dead_code)]
fn _keep_fluid_lbl(k: u8) -> &'static str {
    fluid_kind_label(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn the_missions_craft_comes_first_at_the_bench() {
        let mut recipes = recipes_for_bench("minecraft:crafting_table");
        let logs = BTreeMap::from([("minecraft:oak_log".to_owned(), 3)]);
        let wanted = ["minecraft:oak_planks".to_owned(), "baf2:machine_bench".to_owned()];
        for ready_first in [true, false] {
            sort_bench_recipes(&mut recipes, &wanted, ready_first, &logs);
            let first: Vec<&str> = recipes.iter().take(2).map(|r| r.output_item).collect();
            // The step at hand, then what it is for, though the player has nothing to make it yet.
            assert_eq!(first, wanted, "ready_first {ready_first}");
        }
        sort_bench_recipes(&mut recipes, &[], true, &logs);
        assert!(max_craftable_batches(recipes[0].ingredients, &logs) > 0);
    }

    #[test]
    fn craft_all_counts_the_whole_inventory() {
        let inv = BTreeMap::from([("minecraft:oak_log".to_owned(), 200), ("minecraft:coal".to_owned(), 7)]);
        assert_eq!(max_craftable_batches(&[("minecraft:oak_log", 1)], &inv), 200);
        assert_eq!(max_craftable_batches(&[("minecraft:oak_log", 1), ("minecraft:coal", 2)], &inv), 3);
        assert_eq!(max_craftable_batches(&[("minecraft:stick", 1)], &inv), 0);
    }

    #[test]
    fn hand_craft_is_enabled_in_wilds_and_hub_without_open_block() {
        // `P0-26`: Hand Crafting (`minecraft:crafting_table`) MUST stay clickable even when
        // `open_block` is `None` (in the Wilds, Hub, or visiting another island)!
        assert!(can_execute_bench_craft("minecraft:crafting_table", 3, None));
        assert!(!can_execute_bench_craft("minecraft:crafting_table", 0, None));
        // Physical benches still require an open block position.
        assert!(!can_execute_bench_craft("baf2:machine_bench", 3, None));
        assert!(can_execute_bench_craft("baf2:machine_bench", 3, Some([0, 65, 0])));
    }

    #[test]
    fn core_modal_fits_all_six_tier5_requirements_without_truncation() {
        // Tier 5 asks for six items: two lines each on a 1280x720 screen, one line on less.
        for (avail_h, two_lines) in [(136.0, true), (96.0, false)] {
            let (row_h, pitch) = core_req_row_metrics(6, avail_h);
            assert!(row_h >= 12.0, "row height {row_h} too small");
            assert!(pitch * 6.0 <= avail_h + 0.5, "6 rows overflow available height");
            assert_eq!(row_h >= CORE_ROW_TWO_LINES, two_lines, "{avail_h}");
        }
        // Tier 14: five items above the charge, its item and the mission.
        assert!(core_req_row_metrics(5, 232.0 - 67.0 - 7.0 - 43.0 - 10.0).0 >= CORE_ROW_TWO_LINES);
    }

    #[test]
    fn the_core_counts_each_item_it_asks_for() {
        let req = |delivered, required| CoreReqProgress {
            item_id: "baf2:motor".to_owned(),
            label: "Motor".to_owned(),
            delivered,
            required,
        };
        assert_eq!(core_progress(&[]), 1.0);
        assert_eq!(core_progress(&[req(0, 40), req(2, 2)]), 0.5);
        assert_eq!(core_progress(&[req(40, 40), req(3, 2)]), 1.0);
        // Never more than the Core still wants, never more than what is carried.
        assert_eq!(core_deliverable(&req(30, 40), 64), 10);
        assert_eq!(core_deliverable(&req(30, 40), 4), 4);
        assert_eq!(core_deliverable(&req(40, 40), 64), 0);
    }

    #[test]
    fn max_craftable_batches_respects_all_ingredients_and_the_size_of_a_bag() {
        let mut inv = BTreeMap::new();
        inv.insert("minecraft:iron_ingot".to_owned(), 500);
        inv.insert("minecraft:coal".to_owned(), 7);
        assert_eq!(
            max_craftable_batches(&[("minecraft:iron_ingot", 2), ("minecraft:coal", 3)], &inv),
            2
        );
        inv.insert("minecraft:coal".to_owned(), 500);
        assert_eq!(
            max_craftable_batches(&[("minecraft:iron_ingot", 1)], &inv),
            500
        );
        inv.insert("minecraft:iron_ingot".to_owned(), 9_000);
        assert_eq!(
            max_craftable_batches(&[("minecraft:iron_ingot", 1)], &inv),
            MAX_CRAFT_TIMES
        );
    }

    #[test]
    fn tool_bench_repair_recipes_separate_cleanly_and_match_bilingual_search() {
        let recs = recipes_for_bench("baf2:tool_bench");
        let repair_recs: Vec<_> = recs.iter().copied().filter(|r| is_repair_recipe(r)).collect();
        let craft_recs: Vec<_> = recs.iter().copied().filter(|r| !is_repair_recipe(r)).collect();
        assert_eq!(repair_recs.len(), 13);
        assert_eq!(craft_recs.len(), 26);

        let hammer_repair = repair_recs
            .iter()
            .find(|r| r.id == "repair_iron_hammer")
            .expect("repair_iron_hammer");
        assert!(matches_bench_search(hammer_repair, "iron hammer", "repair"));
        assert!(matches_bench_search(hammer_repair, "iron hammer", "répar"));
        assert!(matches_bench_search(hammer_repair, "iron hammer", "repar"));
        assert!(matches_bench_search(hammer_repair, "iron hammer", "hammer"));
        assert_eq!(
            bench_recipe_display_name(false, true, "Iron Hammer"),
            "Repair Iron Hammer"
        );
        assert_eq!(
            bench_recipe_display_name(true, true, "Marteau en Fer"),
            "Réparer Marteau en Fer"
        );
    }
}
