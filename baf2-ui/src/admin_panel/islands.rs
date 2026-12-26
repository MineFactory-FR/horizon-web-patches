//! Tab 5 — `Îles` (Admin Only, `ADR-0018` + `ADR-0021`):
//! Clean 2-view embedded navigation inside `(V)`:
//! - **List view**: Search, quick-open island underfoot, emblem + name + owner + Tier + tick ms +
//!   status (`LIVE` / `INSP` / `OFF` / `QUAR`) + `Ouvrir`.
//! - **Embedded Detail sub-panel** (`← Retour aux îles`): Full identity & telemetry dark monitor,
//!   members list (online/offline), **`TP sur l'île`** (works even when offline via paused
//!   `StaffInspection`), Pin Snap, Quarantine, Unload, Clone Lab, Reset T1 (5s confirm),
//!   Snapshots & Rollback, and Core Tier + Quests progression.

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_badge, draw_clipped_button,
    draw_clipped_confirm_button, draw_empty_monitor, draw_quick_reason_chips, draw_section_title,
    rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_DANGER_RED, BX_GOLD, BX_SAFE_GREEN, BX_TEXT_MUTED, BX_TEXT_WHITE,
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_BG_LIGHT, MC_TEXT_DARK, MC_TEXT_SUB,
    draw_item_id, draw_mc_monitor, draw_mc_stone_card, draw_scaled_text, fmt_commas, truncate_str,
};
use horizon_baf2_proto::{
    AdminUiAction, DEFAULT_ISLAND_ICON_ITEM, MAIN_QUESTS, SIDE_QUESTS, STAFF_QUICK_REASONS_ISLANDS,
    StaffHudState, UiAction, tier_short_code,
};
use mod_api::{ClientHost, DrawContext, Text};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_islands_tab(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    staff: &StaffHudState,
    st: &ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    inner: [f32; 4],
    clip: [f32; 4],
    scroll: f32,
) -> (f32, Option<Vec<Text>>) {
    if st.admin.island_detail_open
        && let Some(sel_id) = st
            .admin
            .selected_island_id
            .as_deref()
            .or(staff.selected_island_id.as_deref())
    {
        return render_island_detail_subpanel(
            host,
            draw,
            staff,
            st,
            buttons,
            mouse,
            inner,
            clip,
            scroll,
            sel_id,
        );
    }
    render_islands_list_view(host, draw, staff, st, buttons, mouse, inner, clip, scroll)
}

#[allow(clippy::too_many_arguments)]
fn render_islands_list_view(
    host: &dyn ClientHost,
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

    // Search + Quick-open island under feet
    let has_cur = staff.current_island_id.is_some();
    let search_w = if has_cur { (iw - 92.0).max(80.0) } else { iw };
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, search_w, 15.0],
        AdminInputField::IslandSearch,
        &st.admin.island_search,
        "Filtrer par nom, ID d'île ou propriétaire…",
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

    let q = st.admin.island_search.trim().to_ascii_lowercase();
    let filtered: Vec<_> = staff
        .islands_list
        .iter()
        .filter(|isl| {
            q.is_empty()
                || isl.name.to_ascii_lowercase().contains(&q)
                || isl.island_id.to_ascii_lowercase().contains(&q)
                || isl.owner_name.to_ascii_lowercase().contains(&q)
        })
        .collect();

    draw_section_title(
        draw,
        clip,
        ix,
        cy,
        &format!(
            "Îles ({}/{}) — « Ouvrir » affiche la fiche complète + TP même hors ligne",
            filtered.len(),
            staff.islands_list.len()
        ),
    );
    cy += 11.0;

    if filtered.is_empty() {
        draw_empty_monitor(draw, clip, [ix, cy, iw, 22.0], "Aucune île correspondante trouvée.");
        cy += 26.0;
    } else {
        for isl in filtered.iter().take(28) {
            let row = [ix, cy, iw, 24.0];
            if rect_visible_in(row, clip) {
                let rail = if isl.quarantined {
                    Some(BX_DANGER_RED)
                } else if isl.inspecting {
                    Some(BX_AMBER)
                } else if isl.loaded {
                    Some(BX_SAFE_GREEN)
                } else {
                    None
                };
                draw_mc_stone_card(draw, row, Some(MC_BG_LIGHT), None, rail);
                let icon = if isl.icon_item.is_empty() {
                    DEFAULT_ISLAND_ICON_ITEM
                } else {
                    isl.icon_item.as_str()
                };
                draw_item_id(host, draw, icon, [row[0] + 5.0, row[1] + 4.0], 15.0);
                let title = if isl.name.is_empty() {
                    isl.island_id.as_str()
                } else {
                    isl.name.as_str()
                };
                draw_scaled_text(
                    draw,
                    &truncate_str(title, 26),
                    [row[0] + 24.0, row[1] + 3.0],
                    0.72,
                    MC_TEXT_DARK,
                    true,
                    false,
                );
                let sub = format!(
                    "{} · {} mb. · {}",
                    isl.owner_name,
                    isl.member_count.max(1),
                    isl.access_mode.label(true)
                );
                draw_scaled_text(
                    draw,
                    &truncate_str(&sub, 34),
                    [row[0] + 24.0, row[1] + 13.0],
                    0.60,
                    MC_TEXT_SUB,
                    false,
                    false,
                );

                let mut bx = row[0] + iw - 150.0;
                bx += draw_badge(
                    draw,
                    bx,
                    row[1] + 6.5,
                    &format!("T{}", tier_short_code(isl.core_tier)),
                    0xFF5A4208,
                    BX_GOLD,
                ) + 3.0;
                if let Some(ms) = isl.tick_ms {
                    let t_col = if ms > 5.0 { BX_DANGER_RED } else { BX_CYAN };
                    bx += draw_badge(
                        draw,
                        bx,
                        row[1] + 6.5,
                        &format!("{ms:.1}ms"),
                        0xFF1A2438,
                        t_col,
                    ) + 3.0;
                }
                if isl.quarantined {
                    draw_badge(draw, bx, row[1] + 6.5, "QUAR", 0xFF8A2222, 0xFFFFE0DC);
                } else if isl.inspecting {
                    draw_badge(draw, bx, row[1] + 6.5, "INSP", 0xFF5C3E0B, BX_AMBER);
                } else if isl.loaded {
                    draw_badge(draw, bx, row[1] + 6.5, "LIVE", 0xFF1F6332, BX_SAFE_GREEN);
                } else {
                    draw_badge(draw, bx, row[1] + 6.5, "OFF", 0xFF424A5C, BX_TEXT_MUTED);
                }
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [row[0] + iw - 46.0, row[1] + 4.5, 42.0, 15.0],
                    "Ouvrir",
                    BxButtonStyle::PrimaryBlue,
                    false,
                    Some(ButtonAction::Admin(AdminAction::SelectIsland(isl.island_id.clone()))),
                );
            }
            cy += 26.0;
        }
    }

    ((cy + scroll - iy).max(10.0), None)
}

#[allow(clippy::too_many_arguments)]
fn render_island_detail_subpanel(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    staff: &StaffHudState,
    st: &ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    inner: [f32; 4],
    clip: [f32; 4],
    scroll: f32,
    sel_id: &str,
) -> (f32, Option<Vec<Text>>) {
    let [ix, iy, iw, _] = inner;
    let mut cy = iy - scroll;
    let detail = staff
        .selected_island_detail
        .as_ref()
        .filter(|d| d.island_id == sel_id);
    let fallback_entry = staff.islands_list.iter().find(|i| i.island_id == sel_id);
    let quarantined = detail
        .map(|d| d.quarantined)
        .or_else(|| fallback_entry.map(|i| i.quarantined))
        .unwrap_or(false);
    let loaded = detail
        .map(|d| d.loaded)
        .or_else(|| fallback_entry.map(|i| i.loaded))
        .unwrap_or(false);
    let inspecting = detail
        .map(|d| d.inspecting)
        .or_else(|| fallback_entry.map(|i| i.inspecting))
        .unwrap_or(false);
    let reason = st.admin.effective_island_reason("Intervention Console Staff");

    // 1. Embedded sub-panel top bar: `← Retour` + Island Name + Status + TP Button
    let hdr_row = [ix, cy, iw, 17.0];
    if rect_visible_in(hdr_row, clip) {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix, cy, 56.0, 16.0],
            "← Retour",
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Admin(AdminAction::CloseIslandDetail)),
        );
        let icon = detail
            .map(|d| d.icon_item.as_str())
            .or_else(|| fallback_entry.map(|e| e.icon_item.as_str()))
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_ISLAND_ICON_ITEM);
        draw_item_id(host, draw, icon, [ix + 60.0, cy + 1.0], 14.0);
        let name = detail
            .map(|d| d.name.as_str())
            .or_else(|| fallback_entry.map(|e| e.name.as_str()))
            .filter(|s| !s.is_empty())
            .unwrap_or(sel_id);
        draw_scaled_text(
            draw,
            &truncate_str(name, 26),
            [ix + 78.0, cy + 3.5],
            0.80,
            MC_TEXT_DARK,
            true,
            false,
        );
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + iw - 90.0, cy, 90.0, 16.0],
            if loaded { "TP sur l'île" } else { "TP (Hors ligne)" },
            BxButtonStyle::PrimaryGreen,
            false,
            Some(ButtonAction::Send(UiAction::Admin(
                AdminUiAction::IslandTeleportById {
                    island_id: sel_id.to_owned(),
                },
            ))),
        );
    }
    cy += 21.0;

    // 2. Recessed Dark Telemetry Monitor (`#141824`): Complete Island Overview
    let mon_h = if detail.is_some_and(|d| !d.tagline.is_empty() || d.quarantine_reason.is_some()) {
        60.0
    } else {
        48.0
    };
    let mon = [ix, cy, iw, mon_h];
    if rect_visible_in(mon, clip) {
        let accent = if quarantined {
            BX_DANGER_RED
        } else if inspecting {
            BX_AMBER
        } else if loaded {
            BX_SAFE_GREEN
        } else {
            BX_CYAN
        };
        draw_mc_monitor(draw, mon, Some(accent));
        if let Some(d) = detail {
            let status_txt = if d.quarantined {
                "QUARANTAINE"
            } else if d.inspecting {
                "INSPECTION (SIM PAUSE)"
            } else if d.loaded {
                "EN LIGNE"
            } else {
                "HORS LIGNE"
            };
            let slot_txt = match d.slot_xz {
                Some([sx, sz]) => format!("Slot ({sx},{sz})"),
                None => "Non chargée".to_owned(),
            };
            draw_scaled_text(
                draw,
                &format!(
                    "Proprio : {} · {} · T{} ({}×{}) · {}",
                    d.owner_name,
                    d.access_mode.label(true),
                    tier_short_code(d.core_tier),
                    d.island_size,
                    d.island_size,
                    status_txt
                ),
                [mon[0] + 7.0, mon[1] + 5.0],
                0.66,
                BX_TEXT_WHITE,
                true,
                false,
            );
            let tick_str = d
                .tick_ms
                .map(|m| format!(" · {m:.2} ms"))
                .unwrap_or_default();
            draw_scaled_text(
                draw,
                &format!(
                    "Énergie : {}/{} E · Mach. {} · Conv. {} · Forge {} · {slot_txt}{tick_str}",
                    fmt_commas(d.power.round() as u64),
                    fmt_commas(d.power_cap.round() as u64),
                    d.machines,
                    d.belts,
                    d.star_forge_deliveries
                ),
                [mon[0] + 7.0, mon[1] + 17.0],
                0.63,
                BX_CYAN,
                false,
                false,
            );
            draw_scaled_text(
                draw,
                &format!("ID : {}", d.island_id),
                [mon[0] + 7.0, mon[1] + 29.0],
                0.60,
                BX_TEXT_MUTED,
                false,
                false,
            );
            if let Some(ref qr) = d.quarantine_reason {
                draw_scaled_text(
                    draw,
                    &truncate_str(&format!("Quarantaine : {qr}"), 66),
                    [mon[0] + 7.0, mon[1] + 41.0],
                    0.62,
                    0xFFFFB0B0,
                    true,
                    false,
                );
            } else if !d.tagline.is_empty() {
                draw_scaled_text(
                    draw,
                    &truncate_str(&format!("Tag : {}", d.tagline), 66),
                    [mon[0] + 7.0, mon[1] + 41.0],
                    0.62,
                    BX_GOLD,
                    false,
                    false,
                );
            }
        } else {
            draw_scaled_text(
                draw,
                &format!("Chargement de la fiche {sel_id}…"),
                [mon[0] + 8.0, mon[1] + 16.0],
                0.70,
                BX_TEXT_MUTED,
                false,
                false,
            );
        }
    }
    cy += mon_h + 5.0;

    // 3. Members Strip
    if let Some(d) = detail {
        draw_section_title(
            draw,
            clip,
            ix,
            cy,
            &format!("Membres ({}) — cliquer « TP » pour charger et inspecter", d.members.len()),
        );
        cy += 10.0;
        let mrow = [ix, cy, iw, 18.0];
        if rect_visible_in(mrow, clip) {
            draw_mc_stone_card(draw, mrow, Some(MC_BG_LIGHT), None, None);
            let mut mx = mrow[0] + 5.0;
            for m in d.members.iter().take(6) {
                let role_tag = if m.is_owner { "★" } else { "•" };
                let lbl = format!("{role_tag} {}", truncate_str(&m.name, 12));
                let bg = if m.online { 0xFF1F6332 } else { 0xFF424A5C };
                let fg = if m.online { BX_SAFE_GREEN } else { BX_TEXT_MUTED };
                let bw = draw_badge(draw, mx, mrow[1] + 3.5, &lbl, bg, fg);
                mx += bw + 3.0;
                if mx > mrow[0] + iw - 42.0 {
                    break;
                }
            }
        }
        cy += 22.0;
    }

    // 4. Audit Reason Chips + Input
    let chips_h = draw_quick_reason_chips(
        draw,
        buttons,
        mouse,
        clip,
        ix,
        cy,
        iw,
        STAFF_QUICK_REASONS_ISLANDS,
        &st.admin.island_reason,
        AdminInputField::IslandReason,
    );
    cy += chips_h + 3.0;
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 14.0],
        AdminInputField::IslandReason,
        &st.admin.island_reason,
        "Motif d'audit (Pin / Quarantaine / Rollback / Reset / Progression)…",
        st.admin.focused == AdminInputField::IslandReason,
        st.tick_counter,
    );
    cy += 18.0;

    // 5. Complete Action Bar
    draw_section_title(draw, clip, ix, cy, "Actions administratives");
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
            island_id: sel_id.to_owned(),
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
            island_id: sel_id.to_owned(),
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
        !loaded,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::IslandUnloadById {
            island_id: sel_id.to_owned(),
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
            island_id: sel_id.to_owned(),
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
            island_id: sel_id.to_owned(),
            reason: reason.clone(),
        },
    );
    cy += 21.0;

    // 6. Snapshots & Rollback
    draw_section_title(
        draw,
        clip,
        ix,
        cy,
        &format!("Snapshots ({}) — historique & rollback", staff.selected_island_snapshots.len()),
    );
    cy += 11.0;
    if staff.selected_island_snapshots.is_empty() {
        draw_empty_monitor(
            draw,
            clip,
            [ix, cy, iw, 19.0],
            "Aucun snapshot enregistré — cliquez « Pin Snap » pour en créer un.",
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
                let txt = format!(
                    "#{} [{}] {} ({}b)",
                    snap.id,
                    tag,
                    truncate_str(&snap.note, 22),
                    snap.block_count
                );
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
                        island_id: sel_id.to_owned(),
                        snapshot_id: snap.id,
                        reason: reason.clone(),
                    },
                );
            }
            cy += 20.0;
        }
    }

    // 7. Consolidated Island Progression (Core Tier + Quests)
    cy += 5.0;
    draw_section_title(draw, clip, ix, cy, "Progression Île (Core Tier & Quêtes)");
    cy += 11.0;
    let tier_w = ((iw - 12.0) / 5.0).floor();
    for (i, tier) in [1u32, 4, 8, 12, 15].iter().enumerate() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (tier_w + 3.0), cy, tier_w, 15.0],
            &format!("Core T{tier}"),
            BxButtonStyle::PrimaryBlue,
            false,
            Some(ButtonAction::Send(UiAction::Admin(
                AdminUiAction::IslandSetCoreTier {
                    island_id: sel_id.to_owned(),
                    tier: *tier,
                    reason: reason.clone(),
                },
            ))),
        );
    }
    cy += 19.0;

    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 14.0],
        AdminInputField::ProgSearch,
        &st.admin.prog_search,
        "Filtrer une quête à valider sur cette île…",
        st.admin.focused == AdminInputField::ProgSearch,
        st.tick_counter,
    );
    cy += 17.0;

    let pq = st.admin.prog_search.trim().to_ascii_lowercase();
    let quests: Vec<_> = MAIN_QUESTS
        .iter()
        .chain(SIDE_QUESTS.iter())
        .filter(|qd| {
            pq.is_empty()
                || qd.id.to_ascii_lowercase().contains(&pq)
                || qd.title.to_ascii_lowercase().contains(&pq)
        })
        .take(10)
        .collect();
    if quests.is_empty() {
        draw_empty_monitor(draw, clip, [ix, cy, iw, 18.0], "Aucune quête correspondante.");
        cy += 21.0;
    } else {
        for qd in quests {
            let row = [ix, cy, iw, 18.0];
            if rect_visible_in(row, clip) {
                draw_mc_stone_card(draw, row, Some(MC_BG_LIGHT), None, None);
                draw_item_id(host, draw, qd.reward_item, [row[0] + 3.0, row[1] + 2.0], 14.0);
                let lbl = format!("T{} · {} ({})", qd.phase, qd.title, qd.id);
                draw_scaled_text(
                    draw,
                    &truncate_str(&lbl, 40),
                    [row[0] + 20.0, row[1] + 5.0],
                    0.64,
                    MC_TEXT_DARK,
                    false,
                    false,
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [row[0] + iw - 48.0, row[1] + 2.5, 44.0, 13.0],
                    "Valider",
                    BxButtonStyle::PrimaryGreen,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(
                        AdminUiAction::IslandGrantQuest {
                            island_id: sel_id.to_owned(),
                            quest_id: qd.id.to_owned(),
                            reason: reason.clone(),
                        },
                    ))),
                );
            }
            cy += 20.0;
        }
    }

    ((cy + scroll - iy).max(10.0), None)
}
