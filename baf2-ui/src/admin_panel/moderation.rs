//! Tab 0 (Players, Live Moderation, Sanctions & Visual 9x4 InvSee) and
//! Tab 1 (Resolvable In-Game `/report` v2 Queue with Chat Evidence).

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_badge, draw_clipped_button,
    draw_clipped_confirm_button, draw_empty_monitor, draw_quick_reason_chips, draw_section_title,
    rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_DANGER_RED, BX_GOLD, BX_SAFE_GREEN, BX_TEXT_MUTED, BX_TEXT_WHITE,
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_BG_LIGHT, MC_MONITOR_BG,
    MC_TEXT_DARK, MC_TEXT_SUB, draw_item_id, draw_mc_slot, draw_mc_stone_card, draw_rect_outline,
    draw_scaled_text, point_in, truncate_str,
};
use horizon_baf2_proto::{
    AdminUiAction, BAF2_ACHIEVEMENTS, STAFF_QUICK_REASONS_MOD, StaffHudState, StaffInvSeeSnapshot,
    StaffPlayerEntry, StaffRole, UiAction, pretty_item_name,
};
use mod_api::{ClientHost, DrawContext, Text};

/// Tab 0 — Live Online Roster, Per-Player Actions, Inline Sanctions Drawer & Visual 9×4 `InvSee`.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_players_tab(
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
    // Visual 9×4 `InvSee` modal sub-view when an inventory snapshot is open!
    if let Some(ref inv) = staff.invsee {
        return render_invsee_subview(host, draw, inv, buttons, mouse, inner, clip, scroll);
    }

    let [ix, iy, iw, _] = inner;
    let mut cy = iy - scroll;

    // Search bar (Slowmode lives exclusively in the `Serveur` tab — zero duplicate)
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 15.0],
        AdminInputField::PlayerSearch,
        &st.admin.player_search,
        "Filtrer joueur, map, île…",
        st.admin.focused == AdminInputField::PlayerSearch,
        st.tick_counter,
    );
    cy += 19.0;

    // Build effective roster (structured `online_roster`, falling back to `recent_players` if empty)
    let roster: Vec<StaffPlayerEntry> = if !staff.online_roster.is_empty() {
        staff.online_roster.clone()
    } else {
        staff
            .recent_players
            .iter()
            .map(|name| StaffPlayerEntry {
                name: name.clone(),
                map: "islands".into(),
                ..Default::default()
            })
            .collect()
    };

    let q = st.admin.player_search.trim().to_ascii_lowercase();
    let filtered: Vec<&StaffPlayerEntry> = roster
        .iter()
        .filter(|p| {
            q.is_empty()
                || p.name.to_ascii_lowercase().contains(&q)
                || p.map.to_ascii_lowercase().contains(&q)
                || p.island_id.to_ascii_lowercase().contains(&q)
        })
        .collect();

    draw_section_title(
        draw,
        clip,
        ix,
        cy,
        &format!("Joueurs en ligne ({}/{})", filtered.len(), roster.len()),
    );
    cy += 11.0;

    if filtered.is_empty() {
        draw_empty_monitor(
            draw,
            clip,
            [ix, cy, iw, 22.0],
            "Aucun joueur trouvé — utilisez /sc <msg> ou /invsee <joueur>.",
        );
        cy += 26.0;
    } else {
        for p in filtered {
            let selected = st.admin.selected_player.as_deref() == Some(p.name.as_str());
            let card_h = 34.0;
            let card = [ix, cy, iw, card_h];
            if rect_visible_in(card, clip) {
                let bg = if selected { Some(0xFFE6E0C4) } else { Some(MC_BG_LIGHT) };
                let rail = if p.frozen {
                    Some(BX_CYAN)
                } else if p.role == StaffRole::Admin {
                    Some(BX_GOLD)
                } else if p.role == StaffRole::Moderator {
                    Some(BX_AMBER)
                } else {
                    None
                };
                draw_mc_stone_card(draw, card, bg, None, rail);

                // Top row: Name + map + status pills
                draw_scaled_text(
                    draw,
                    &truncate_str(&p.name, 18),
                    [card[0] + 6.0, card[1] + 4.0],
                    0.74,
                    MC_TEXT_DARK,
                    true,
                    false,
                );
                let mut bx = card[0] + 84.0;
                let map_lbl = match p.map.as_str() {
                    "hub" => "HUB",
                    "wilds" => "WILDS",
                    "admin_lab" => "LAB",
                    _ => "ÎLES",
                };
                bx += draw_badge(draw, bx, card[1] + 3.0, map_lbl, 0xFF28344D, BX_TEXT_WHITE) + 3.0;
                if p.role.is_staff() {
                    let rl = if p.role.is_admin() { "ADM" } else { "MOD" };
                    bx += draw_badge(draw, bx, card[1] + 3.0, rl, 0xFF6B4808, BX_GOLD) + 3.0;
                }
                if p.frozen {
                    bx += draw_badge(draw, bx, card[1] + 3.0, "GELÉ", 0xFF0E5E73, BX_CYAN) + 3.0;
                }
                if p.muted {
                    bx += draw_badge(draw, bx, card[1] + 3.0, "MUTE", 0xFF7A2424, 0xFFFFB0A8) + 3.0;
                }
                if p.vanished && bx < card[0] + iw - 36.0 {
                    draw_badge(draw, bx, card[1] + 3.0, "VSH", 0xFF254575, BX_TEXT_WHITE);
                }

                // Bottom row: 6 compact action buttons
                let by = card[1] + 17.0;
                let gap = 2.0;
                let bw = ((iw - 10.0 - gap * 5.0) / 6.0).floor();
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + 5.0, by, bw, 13.0],
                    "TP",
                    BxButtonStyle::PrimaryBlue,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::VisitPlayer(p.name.clone())))),
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + 5.0 + (bw + gap), by, bw, 13.0],
                    "Summon",
                    BxButtonStyle::PrimaryBlue,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SummonPlayer(p.name.clone())))),
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + 5.0 + 2.0 * (bw + gap), by, bw, 13.0],
                    "Unstuck",
                    BxButtonStyle::Secondary,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::UnstuckPlayer(p.name.clone())))),
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + 5.0 + 3.0 * (bw + gap), by, bw, 13.0],
                    if p.frozen { "Dégeler" } else { "Geler" },
                    if p.frozen { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::PrimaryGold },
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::FreezePlayer {
                        target: p.name.clone(),
                        freeze: !p.frozen,
                        reason: st.admin.effective_sanction_reason("Contrôle Staff en jeu"),
                    }))),
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + 5.0 + 4.0 * (bw + gap), by, bw, 13.0],
                    "InvSee",
                    BxButtonStyle::Secondary,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::InspectInventory(p.name.clone())))),
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + 5.0 + 5.0 * (bw + gap), by, bw, 13.0],
                    if selected { "Cible ✓" } else { "Cibler" },
                    if selected { BxButtonStyle::ActiveTab } else { BxButtonStyle::PrimaryGold },
                    false,
                    Some(ButtonAction::Admin(if selected {
                        AdminAction::ClearSelectedPlayer
                    } else {
                        AdminAction::SelectPlayer(p.name.clone())
                    })),
                );
            }
            cy += card_h + 3.0;
        }
    }

    // Inline Sanction Drawer when a target player is selected
    if let Some(ref target) = st.admin.selected_player {
        cy += 3.0;
        let drawer_top = cy;
        let box_h = 104.0;
        let box_r = [ix, drawer_top, iw, box_h];
        if rect_visible_in(box_r, clip) {
            draw_mc_stone_card(draw, box_r, Some(0xFFE0D5D5), Some(BX_DANGER_RED), Some(BX_DANGER_RED));
        }
        draw_section_title(draw, clip, ix + 6.0, cy + 4.0, &format!("Sanction persistante -> {target}"));
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + iw - 44.0, cy + 2.0, 40.0, 12.0],
            "Fermer",
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Admin(AdminAction::ClearSelectedPlayer)),
        );
        cy += 16.0;

        // Kind selector chips
        let kinds: Vec<(&str, &str)> = if staff.role.is_admin() {
            vec![("warn", "Warn"), ("kick", "Kick"), ("mute", "Mute"), ("ban_account", "Tempban ≤7j")]
        } else {
            vec![("warn", "Warn"), ("kick", "Kick"), ("mute", "Mute")]
        };
        let kw = ((iw - 12.0 - (kinds.len() as f32 - 1.0) * 3.0) / (kinds.len() as f32)).floor();
        for (i, &(k, lbl)) in kinds.iter().enumerate() {
            let active = st.admin.sanction_kind == k;
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [ix + 6.0 + (i as f32) * (kw + 3.0), cy, kw, 14.0],
                lbl,
                if active { BxButtonStyle::DangerRed } else { BxButtonStyle::Secondary },
                false,
                Some(ButtonAction::Admin(AdminAction::SetSanctionKind(k.to_owned()))),
            );
        }
        cy += 17.0;

        // Duration selector when Mute or Tempban
        if matches!(st.admin.sanction_kind.as_str(), "mute" | "ban_account") {
            let durs: [(&str, u64); 4] = [("15m", 900), ("1h", 3600), ("24h", 86_400), ("7j", 604_800)];
            let dw = ((iw - 12.0 - 9.0) / 4.0).floor();
            for (i, &(lbl, secs)) in durs.iter().enumerate() {
                let active = st.admin.sanction_duration_secs == Some(secs);
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [ix + 6.0 + (i as f32) * (dw + 3.0), cy, dw, 13.0],
                    lbl,
                    if active { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
                    false,
                    Some(ButtonAction::Admin(AdminAction::SetSanctionDuration(Some(secs)))),
                );
            }
            cy += 16.0;
        }

        // Quick 1-click contextual reasons (isolated to Sanctions!)
        let chips_h = draw_quick_reason_chips(
            draw,
            buttons,
            mouse,
            clip,
            ix + 6.0,
            cy,
            iw - 12.0,
            STAFF_QUICK_REASONS_MOD,
            &st.admin.sanction_reason,
            AdminInputField::SanctionReason,
        );
        cy += chips_h + 3.0;

        // Custom editable reason input + Submit
        let inp_w = (iw - 86.0).max(80.0);
        draw_admin_input(
            draw,
            buttons,
            mouse,
            clip,
            [ix + 6.0, cy, inp_w, 15.0],
            AdminInputField::SanctionReason,
            &st.admin.sanction_reason,
            "Motif sanction (3–120 car.)…",
            st.admin.focused == AdminInputField::SanctionReason,
            st.tick_counter,
        );
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + 10.0 + inp_w, cy, iw - inp_w - 16.0, 15.0],
            "Appliquer",
            BxButtonStyle::DangerRed,
            false,
            Some(ButtonAction::Admin(AdminAction::SubmitSanction)),
        );
        cy += 20.0;
        if rect_visible_in([ix, cy, iw, 10.0], clip) {
            draw_scaled_text(
                draw,
                "Permaban / Ban IP / Step-Up Passkey : admin.minefactory.fr",
                [ix + 6.0, cy],
                0.62,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        cy += 14.0;

        // Admin-only Player Support Drawer: Direct Recovery shortcut + Explicit Achievements unlock
        if staff.role.is_admin() {
            draw_section_title(draw, clip, ix, cy, &format!("Support & Succès -> {target}"));
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [ix + iw - 118.0, cy - 2.0, 118.0, 13.0],
                "Don Recovery -> Spawner",
                BxButtonStyle::PrimaryGold,
                false,
                Some(ButtonAction::Admin(AdminAction::OpenRecoveryForSelectedPlayer)),
            );
            cy += 13.0;
            draw_admin_input(
                draw,
                buttons,
                mouse,
                clip,
                [ix, cy, iw, 14.0],
                AdminInputField::ProgSearch,
                &st.admin.prog_search,
                "Filtrer un succès à débloquer pour ce joueur…",
                st.admin.focused == AdminInputField::ProgSearch,
                st.tick_counter,
            );
            cy += 17.0;
            let aq = st.admin.prog_search.trim().to_ascii_lowercase();
            let achs: Vec<_> = BAF2_ACHIEVEMENTS
                .iter()
                .filter(|a| {
                    aq.is_empty()
                        || a.id.to_ascii_lowercase().contains(&aq)
                        || a.title.to_ascii_lowercase().contains(&aq)
                })
                .take(8)
                .collect();
            let reason = st.admin.effective_sanction_reason("Support succès Admin");
            if achs.is_empty() {
                draw_empty_monitor(draw, clip, [ix, cy, iw, 18.0], "Aucun succès correspondant.");
                cy += 21.0;
            } else {
                for ach in achs {
                    let row = [ix, cy, iw, 18.0];
                    if rect_visible_in(row, clip) {
                        draw_mc_stone_card(draw, row, Some(MC_BG_LIGHT), None, Some(BX_GOLD));
                        draw_item_id(host, draw, ach.icon_item, [row[0] + 3.0, row[1] + 2.0], 14.0);
                        let lbl = format!("{} ({})", ach.title, ach.id);
                        draw_scaled_text(
                            draw,
                            &truncate_str(&lbl, 38),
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
                            [row[0] + iw - 54.0, row[1] + 2.5, 50.0, 13.0],
                            "Débloquer",
                            BxButtonStyle::PrimaryGold,
                            false,
                            Some(ButtonAction::Send(UiAction::Admin(
                                AdminUiAction::IslandUnlockAchievement {
                                    target: target.clone(),
                                    achievement_id: ach.id.to_owned(),
                                    reason: reason.clone(),
                                },
                            ))),
                        );
                    }
                    cy += 20.0;
                }
            }
        }
    }

    ((cy + scroll - iy).max(10.0), None)
}

/// Renders the visual 9×4 Minecraft `InvSee` grid with authentic `#8B8B8B` slots, real `baf2.hmod`
/// item textures (`draw_item_id`), stack counts, and native hover tooltips.
#[allow(clippy::too_many_arguments)]
fn render_invsee_subview(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    inv: &StaffInvSeeSnapshot,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    inner: [f32; 4],
    clip: [f32; 4],
    scroll: f32,
) -> (f32, Option<Vec<Text>>) {
    let [ix, iy, iw, _] = inner;
    let mut cy = iy - scroll;
    let mut tooltip: Option<Vec<Text>> = None;

    draw_section_title(draw, clip, ix, cy + 2.0, &format!("InvSee 9×4 · {}", inv.target_name));
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + iw - 106.0, cy, 52.0, 14.0],
        "Rafraîchir",
        BxButtonStyle::PrimaryBlue,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::InspectInventory(
            inv.target_name.clone(),
        )))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + iw - 50.0, cy, 50.0, 14.0],
        "Retour",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::CloseInvSee))),
    );
    cy += 19.0;

    let find_slot = |slot_idx: u32| inv.slots.iter().find(|s| s.slot == slot_idx);
    let slot_sz = 18.0;
    let grid_w = 9.0 * slot_sz;
    let gx = ix + ((iw - grid_w) * 0.5).max(0.0).floor();

    let mut draw_slot_cell = |draw: &mut dyn DrawContext, sx: f32, sy: f32, slot_idx: u32, label_hint: &str| {
        let r = [sx, sy, slot_sz, slot_sz];
        if !rect_visible_in(r, clip) {
            return;
        }
        draw_mc_slot(draw, r, None);
        if let Some(entry) = find_slot(slot_idx) {
            draw_item_id(host, draw, &entry.item_id, [sx + 1.0, sy + 1.0], 16.0);
            if entry.count > 1 {
                let cnt = entry.count.to_string();
                let cw = cnt.len() as f32 * 4.2;
                draw_scaled_text(
                    draw,
                    &cnt,
                    [sx + slot_sz - cw - 1.5, sy + slot_sz - 6.5],
                    0.66,
                    BX_TEXT_WHITE,
                    true,
                    true,
                );
            }
            if point_in(mouse, clip) && point_in(mouse, r) {
                draw.fill([sx + 1.0, sy + 1.0, 16.0, 16.0], 0x55FFFFFF);
                tooltip = Some(vec![
                    Text::literal(pretty_item_name(&entry.item_id)),
                    Text::literal(format!("{} · ×{}", entry.item_id, entry.count)),
                    Text::literal(format!("Slot #{slot_idx} ({label_hint})")),
                ]);
            }
        }
    };

    // Backpack rows (slots 9..36)
    draw_scaled_text(draw, "Sac à dos (9×3)", [gx, cy], 0.66, MC_TEXT_SUB, false, false);
    cy += 9.0;
    for row in 0..3u32 {
        for col in 0..9u32 {
            let slot_idx = 9 + row * 9 + col;
            draw_slot_cell(draw, gx + col as f32 * slot_sz, cy + row as f32 * slot_sz, slot_idx, "Sac");
        }
    }
    cy += 3.0 * slot_sz + 6.0;

    // Hotbar row (slots 0..9)
    draw_scaled_text(draw, "Barre d'accès rapide (0–8)", [gx, cy], 0.66, MC_TEXT_SUB, false, false);
    cy += 9.0;
    for col in 0..9u32 {
        draw_slot_cell(draw, gx + col as f32 * slot_sz, cy, col, "Hotbar");
    }
    cy += slot_sz + 8.0;

    // Armor + Offhand (slots 36..41)
    draw_scaled_text(draw, "Armure & Main secondaire", [gx, cy], 0.66, MC_TEXT_SUB, false, false);
    cy += 9.0;
    let equip_labels = [(39u32, "Casque"), (38, "Plastron"), (37, "Jambières"), (36, "Bottes"), (40, "Main G.")];
    for (idx, &(slot_idx, lbl)) in equip_labels.iter().enumerate() {
        draw_slot_cell(draw, gx + idx as f32 * (slot_sz + 4.0), cy, slot_idx, lbl);
    }
    cy += slot_sz + 10.0;

    let summary = format!("{} slot(s) occupé(s) · Lecture seule (anti-dupe)", inv.slots.len());
    if rect_visible_in([gx, cy, iw, 10.0], clip) {
        draw_scaled_text(draw, &summary, [gx, cy], 0.66, MC_TEXT_SUB, false, false);
    }
    cy += 14.0;

    ((cy + scroll - iy).max(10.0), tooltip)
}

/// Tab 1 — Resolvable In-Game `/report` v2 Queue with Chat Evidence & 1-Click Actions.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_reports_tab(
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

    // Status filter bar
    let filters = [(0u8, "Tous"), (1, "Ouverts"), (2, "Pris"), (3, "Résolus"), (4, "Classés")];
    let fw = ((iw - 12.0) / 5.0).floor();
    for (i, &(fid, lbl)) in filters.iter().enumerate() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (fw + 3.0), cy, fw, 14.0],
            lbl,
            if st.admin.report_filter == fid { BxButtonStyle::ActiveTab } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Admin(AdminAction::SetReportFilter(fid))),
        );
    }
    cy += 18.0;

    // Isolated resolution note input + quick resolution presets (never leaks into Islands/Sanctions)
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 14.0],
        AdminInputField::ReportNote,
        &st.admin.report_note,
        "Note de résolution (partagée avec /admin web)…",
        st.admin.focused == AdminInputField::ReportNote,
        st.tick_counter,
    );
    cy += 17.0;
    let chips_h = draw_quick_reason_chips(
        draw,
        buttons,
        mouse,
        clip,
        ix,
        cy,
        iw,
        &["Traité en jeu", "Sanction appliquée", "Faux positif", "Doublon"],
        &st.admin.report_note,
        AdminInputField::ReportNote,
    );
    cy += chips_h + 5.0;

    let filtered: Vec<_> = staff
        .reports_inbox
        .iter()
        .filter(|r| match st.admin.report_filter {
            1 => r.status == "open",
            2 => r.status == "claimed",
            3 => r.status == "resolved",
            4 => r.status == "dismissed",
            _ => true,
        })
        .collect();

    if filtered.is_empty() {
        draw_empty_monitor(
            draw,
            clip,
            [ix, cy, iw, 24.0],
            "Aucun signalement dans ce filtre — file synchronisée avec admin.minefactory.fr.",
        );
        return (((cy + 28.0) + scroll - iy).max(10.0), None);
    }

    for rep in filtered {
        let expanded = st.admin.expanded_report_id == Some(rep.id);
        let ev_lines = if expanded { rep.evidence.len().min(6) } else { rep.evidence.len().min(1) };
        let ev_h = if ev_lines > 0 { 6.0 + (ev_lines as f32) * 8.5 } else { 0.0 };
        let card_h = 44.0 + ev_h;
        let card = [ix, cy, iw, card_h];

        if rect_visible_in(card, clip) {
            let (badge_bg, badge_fg, rail) = match rep.status.as_str() {
                "open" => (0xFF8A2222, 0xFFFFE0DC, Some(BX_DANGER_RED)),
                "claimed" => (0xFF7A5008, BX_GOLD, Some(BX_AMBER)),
                "resolved" => (0xFF1F6332, BX_SAFE_GREEN, Some(BX_SAFE_GREEN)),
                _ => (0xFF424A5C, BX_TEXT_MUTED, None),
            };
            draw_mc_stone_card(draw, card, Some(MC_BG_LIGHT), None, rail);

            let hdr = format!("#{} {} -> {}", rep.id, rep.reporter_name, rep.target_name);
            draw_scaled_text(
                draw,
                &truncate_str(&hdr, 34),
                [card[0] + 6.0, card[1] + 3.5],
                0.72,
                MC_TEXT_DARK,
                true,
                false,
            );
            let st_lbl = rep.status.to_uppercase();
            let bw = draw_badge(draw, card[0] + iw - 54.0, card[1] + 2.5, &st_lbl, badge_bg, badge_fg);
            if let Some(ref claimer) = rep.claimed_by
                && bw < 56.0
            {
                draw_scaled_text(
                    draw,
                    &truncate_str(claimer, 10),
                    [card[0] + iw - 104.0, card[1] + 4.0],
                    0.62,
                    MC_TEXT_SUB,
                    false,
                    false,
                );
            }

            draw_scaled_text(
                draw,
                &truncate_str(&rep.reason, 56),
                [card[0] + 6.0, card[1] + 14.5],
                0.68,
                MC_TEXT_DARK,
                false,
                false,
            );

            // Recessed chat evidence box
            if ev_lines > 0 {
                let ev_r = [card[0] + 6.0, card[1] + 24.5, iw - 12.0, ev_h];
                draw.fill(ev_r, MC_MONITOR_BG);
                draw_rect_outline(draw, ev_r, 0.8, 0xFF333F59);
                for (li, line) in rep.evidence.iter().rev().take(ev_lines).rev().enumerate() {
                    draw_scaled_text(
                        draw,
                        &truncate_str(line, 58),
                        [ev_r[0] + 4.0, ev_r[1] + 3.0 + (li as f32) * 8.5],
                        0.62,
                        BX_TEXT_WHITE,
                        false,
                        true,
                    );
                }
            }

            // Action row
            let ay = card[1] + 27.0 + ev_h;
            let note = st.admin.effective_report_note("Traité via Console Staff");
            let gap = 2.0;
            let abw = ((iw - 12.0 - gap * 5.0) / 6.0).floor();
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [card[0] + 6.0, ay, abw, 13.0],
                "Prendre",
                BxButtonStyle::PrimaryGold,
                rep.status == "claimed",
                Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::UpdateInGameReport {
                    report_id: rep.id,
                    status: "claimed".into(),
                    note: note.clone(),
                }))),
            );
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [card[0] + 6.0 + (abw + gap), ay, abw, 13.0],
                "Résoudre",
                BxButtonStyle::PrimaryGreen,
                rep.status == "resolved",
                Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::UpdateInGameReport {
                    report_id: rep.id,
                    status: "resolved".into(),
                    note: note.clone(),
                }))),
            );
            draw_clipped_confirm_button(
                draw,
                buttons,
                mouse,
                clip,
                [card[0] + 6.0 + 2.0 * (abw + gap), ay, abw, 13.0],
                "Classer",
                BxButtonStyle::Secondary,
                rep.status == "dismissed",
                format!("Classer report #{}", rep.id),
                AdminUiAction::UpdateInGameReport {
                    report_id: rep.id,
                    status: "dismissed".into(),
                    note,
                },
            );
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [card[0] + 6.0 + 3.0 * (abw + gap), ay, abw, 13.0],
                "TP Cible",
                BxButtonStyle::PrimaryBlue,
                false,
                Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::VisitPlayer(
                    rep.target_name.clone(),
                )))),
            );
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [card[0] + 6.0 + 4.0 * (abw + gap), ay, abw, 13.0],
                "Sanction",
                BxButtonStyle::DangerRed,
                false,
                Some(ButtonAction::Admin(AdminAction::SanctionFromReport {
                    target: rep.target_name.clone(),
                    reason: format!("Suite report #{}: {}", rep.id, rep.reason),
                })),
            );
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [card[0] + 6.0 + 5.0 * (abw + gap), ay, abw, 13.0],
                &format!("Preuv({})", rep.evidence.len()),
                BxButtonStyle::Secondary,
                rep.evidence.is_empty(),
                Some(ButtonAction::Admin(AdminAction::ToggleReportEvidence(rep.id))),
            );
        }
        cy += card_h + 4.0;
    }

    ((cy + scroll - iy).max(10.0), None)
}
