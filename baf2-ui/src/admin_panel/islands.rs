//! Tab 4 — Islands & 5-Point Snapshots Browser (Admin Only):
//! Search, quick-select current island, Pin Snapshot, Quarantine ON/OFF, Unload, Clone to Lab,
//! Reset T1 (+Pin Auto) with inline 5s confirm, and Rollback any snapshot.

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_badge, draw_clipped_button,
    draw_clipped_confirm_button, draw_empty_monitor, draw_quick_reason_chips, draw_section_title,
    rect_visible_in,
};
use crate::{
    BX_CYAN, BX_DANGER_RED, BX_GOLD, BX_SAFE_GREEN, BX_TEXT_MUTED, ButtonAction,
    BxButtonStyle, ClientUiState, HitButton, MC_BG_LIGHT, MC_TEXT_DARK, MC_TEXT_SUB,
    draw_mc_stone_card, draw_scaled_text, truncate_str,
};
use horizon_baf2_proto::{AdminUiAction, STAFF_QUICK_REASONS_ISLANDS, StaffHudState, UiAction};
use mod_api::{DrawContext, Text};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_islands_tab(
    draw: &mut dyn DrawContext,
    staff: &StaffHudState,
    st: &ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    inner: [f32; 4],
    clip: [f32; 4],
    scroll: f32,
) -> (f32, Option<Vec<Text>>) {
    let [ix, iy, iw, _] = inner;
    let mut cy = iy - scroll;

    // Search + Quick-select current island under feet
    let has_cur = staff.current_island_id.is_some();
    let search_w = if has_cur { (iw - 86.0).max(80.0) } else { iw };
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, search_w, 15.0],
        AdminInputField::IslandSearch,
        &st.admin.island_search,
        "Filtrer par ID d'île ou propriétaire…",
        st.admin.focused == AdminInputField::IslandSearch,
        st.tick_counter,
    );
    if let Some(ref cur_id) = staff.current_island_id {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + search_w + 4.0, cy, iw - search_w - 4.0, 15.0],
            "Île Actuelle",
            BxButtonStyle::PrimaryGold,
            false,
            Some(ButtonAction::Admin(AdminAction::SelectIsland(cur_id.clone()))),
        );
    }
    cy += 19.0;

    // Contextual audit reason chips + editable reason input
    let chips_h = draw_quick_reason_chips(
        draw,
        buttons,
        mouse,
        clip,
        ix,
        cy,
        iw,
        STAFF_QUICK_REASONS_ISLANDS,
        &st.admin.reason_input,
    );
    cy += chips_h + 3.0;
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 14.0],
        AdminInputField::Reason,
        &st.admin.reason_input,
        "Motif d'audit (Pin / Quarantaine / Rollback / Reset)…",
        st.admin.focused == AdminInputField::Reason,
        st.tick_counter,
    );
    cy += 18.0;

    // Determine active selected island (client choice -> server selected -> current underfoot)
    let active_island_id = st
        .admin
        .selected_island_id
        .as_deref()
        .or(staff.selected_island_id.as_deref())
        .or(staff.current_island_id.as_deref())
        .map(str::to_owned);

    // Filter islands list
    let q = st.admin.island_search.trim().to_ascii_lowercase();
    let filtered: Vec<_> = staff
        .islands_list
        .iter()
        .filter(|isl| {
            q.is_empty()
                || isl.island_id.to_ascii_lowercase().contains(&q)
                || isl.owner_name.to_ascii_lowercase().contains(&q)
        })
        .collect();

    draw_section_title(
        draw,
        clip,
        ix,
        cy,
        &format!("Îles ({}/{}) — Cliquer pour inspecter & snapshots", filtered.len(), staff.islands_list.len()),
    );
    cy += 11.0;

    if filtered.is_empty() {
        draw_empty_monitor(draw, clip, [ix, cy, iw, 20.0], "Aucune île correspondante trouvée.");
        cy += 24.0;
    } else {
        for isl in filtered.iter().take(18) {
            let is_sel = active_island_id.as_deref() == Some(isl.island_id.as_str());
            let row = [ix, cy, iw, 19.0];
            if rect_visible_in(row, clip) {
                let rail = if isl.quarantined {
                    Some(BX_DANGER_RED)
                } else if isl.loaded {
                    Some(BX_SAFE_GREEN)
                } else {
                    None
                };
                draw_mc_stone_card(
                    draw,
                    row,
                    Some(if is_sel { 0xFFE6E0C4 } else { MC_BG_LIGHT }),
                    None,
                    rail,
                );
                draw_scaled_text(
                    draw,
                    &truncate_str(&format!("{} ({})", isl.owner_name, isl.island_id), 26),
                    [row[0] + 6.0, row[1] + 5.5],
                    0.68,
                    MC_TEXT_DARK,
                    is_sel,
                    false,
                );
                let mut bx = row[0] + iw - 146.0;
                bx += draw_badge(draw, bx, row[1] + 4.5, &format!("T{}", isl.core_tier), 0xFF5A4208, BX_GOLD) + 3.0;
                if let Some(ms) = isl.tick_ms {
                    let t_col = if ms > 5.0 { BX_DANGER_RED } else { BX_CYAN };
                    bx += draw_badge(draw, bx, row[1] + 4.5, &format!("{ms:.1}ms"), 0xFF1A2438, t_col) + 3.0;
                }
                if isl.quarantined {
                    draw_badge(draw, bx, row[1] + 4.5, "QUAR", 0xFF8A2222, 0xFFFFE0DC);
                } else if isl.loaded {
                    draw_badge(draw, bx, row[1] + 4.5, "LIVE", 0xFF1F6332, BX_SAFE_GREEN);
                } else {
                    draw_badge(draw, bx, row[1] + 4.5, "OFF", 0xFF424A5C, BX_TEXT_MUTED);
                }
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [row[0] + iw - 44.0, row[1] + 3.0, 40.0, 13.0],
                    if is_sel { "Actif" } else { "Ouvrir" },
                    if is_sel { BxButtonStyle::ActiveTab } else { BxButtonStyle::Secondary },
                    false,
                    Some(ButtonAction::Admin(AdminAction::SelectIsland(isl.island_id.clone()))),
                );
            }
            cy += 21.0;
        }
    }

    // Selected Island Action Bar + Snapshots List
    if let Some(ref sel_id) = active_island_id {
        let sel_entry = staff.islands_list.iter().find(|i| i.island_id == *sel_id);
        let quarantined = sel_entry.is_some_and(|i| i.quarantined);
        let reason = st.admin.effective_reason("Intervention Staff Console");

        cy += 4.0;
        draw_section_title(draw, clip, ix, cy, &format!("Actions Île : {sel_id}"));
        cy += 11.0;
        let gap = 3.0;
        let bw5 = ((iw - gap * 4.0) / 5.0).floor();
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix, cy, bw5, 16.0],
            "Pin Snap",
            BxButtonStyle::PrimaryBlue,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::IslandSnapshotById {
                island_id: sel_id.clone(),
                reason: reason.clone(),
            }))),
        );
        draw_clipped_confirm_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (bw5 + gap), cy, bw5, 16.0],
            if quarantined { "Lev. Quar" } else { "Quarant." },
            if quarantined { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::PrimaryGold },
            false,
            format!("{} quarantaine {}", if quarantined { "Lever" } else { "Activer" }, sel_id),
            AdminUiAction::IslandQuarantineById {
                island_id: sel_id.clone(),
                quarantine: !quarantined,
                reason: reason.clone(),
            },
        );
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + 2.0 * (bw5 + gap), cy, bw5, 16.0],
            "Décharger",
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::IslandUnloadById {
                island_id: sel_id.clone(),
                reason: reason.clone(),
            }))),
        );
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + 3.0 * (bw5 + gap), cy, bw5, 16.0],
            "Clone Lab",
            BxButtonStyle::PrimaryBlue,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabCloneIsland {
                island_id: sel_id.clone(),
            }))),
        );
        draw_clipped_confirm_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + 4.0 * (bw5 + gap), cy, bw5, 16.0],
            "Reset T1",
            BxButtonStyle::DangerRed,
            false,
            format!("Reset T1 (+Pin Auto) sur {sel_id}"),
            AdminUiAction::IslandResetById {
                island_id: sel_id.clone(),
                reason: reason.clone(),
            },
        );
        cy += 21.0;

        // Snapshots history list for selected island
        draw_section_title(
            draw,
            clip,
            ix,
            cy,
            &format!("Snapshots ({}) — {}", staff.selected_island_snapshots.len(), sel_id),
        );
        cy += 11.0;
        if staff.selected_island_snapshots.is_empty() {
            draw_empty_monitor(
                draw,
                clip,
                [ix, cy, iw, 19.0],
                "Aucun snapshot chargé — cliquez « Ouvrir » ou « Pin Snap ».",
            );
            cy += 23.0;
        } else {
            for snap in &staff.selected_island_snapshots {
                let row = [ix, cy, iw, 18.0];
                if rect_visible_in(row, clip) {
                    let is_pin = snap.pin_kind.is_some();
                    draw_mc_stone_card(
                        draw,
                        row,
                        Some(MC_BG_LIGHT),
                        None,
                        if is_pin { Some(BX_GOLD) } else { None },
                    );
                    let tag = snap.pin_kind.as_deref().unwrap_or("auto");
                    let txt = format!("#{} [{}] {} ({}b)", snap.id, tag, truncate_str(&snap.note, 22), snap.block_count);
                    draw_scaled_text(
                        draw,
                        &truncate_str(&txt, 46),
                        [row[0] + 6.0, row[1] + 5.0],
                        0.66,
                        MC_TEXT_DARK,
                        is_pin,
                        false,
                    );
                    draw_clipped_confirm_button(
                        draw,
                        buttons,
                        mouse,
                        clip,
                        [row[0] + iw - 54.0, row[1] + 2.5, 50.0, 13.0],
                        "Rollback",
                        BxButtonStyle::DangerRed,
                        false,
                        format!("Rollback {} vers snapshot #{}", sel_id, snap.id),
                        AdminUiAction::IslandRollbackById {
                            island_id: sel_id.clone(),
                            snapshot_id: snap.id,
                            reason: reason.clone(),
                        },
                    );
                }
                cy += 20.0;
            }
        }
    } else if rect_visible_in([ix, cy, iw, 12.0], clip) {
        draw_scaled_text(
            draw,
            "Sélectionnez une île ci-dessus pour accéder aux actions & snapshots.",
            [ix, cy],
            0.66,
            MC_TEXT_SUB,
            false,
            false,
        );
        cy += 14.0;
    }

    ((cy + scroll - iy).max(10.0), None)
}
