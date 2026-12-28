//! Tab 3 — Admin Lab Complete Control Suite:
//! 6 Zones, Leave/Close Lab, Factory Presets, Quarantine Kits, Simulation Control,
//! Arena/Showroom/Eco Bench, 8 Bug Clone Slots (`clone_0..7`) & Invited Guests.

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_badge, draw_clipped_button,
    draw_clipped_confirm_button, draw_empty_monitor, draw_section_title, rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_SAFE_GREEN, BX_TEXT_WHITE, ButtonAction, BxButtonStyle,
    ClientUiState, HitButton, MC_BG_LIGHT, MC_MONITOR_BG, MC_TEXT_DARK, MC_TEXT_SUB,
    draw_mc_stone_card, draw_rect_outline, draw_scaled_text, truncate_str,
};
use horizon_baf2_proto::{AdminLabZone, AdminUiAction, StaffHudState, UiAction};
use mod_api::{DrawContext, Text};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_lab_tab(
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
    let half = ((iw - 6.0) * 0.5).floor();

    // Recessed Lab Status strip
    let mon = [ix, cy, iw, 18.0];
    if rect_visible_in(mon, clip) {
        draw.fill(mon, MC_MONITOR_BG);
        draw_rect_outline(draw, mon, 1.0, 0xFF333F59);
        let zone_lbl = if staff.in_admin_lab {
            staff.lab_zone.map(|z| z.label_fr()).unwrap_or("Hub Lab")
        } else if staff.lab_open {
            "Ouvert (hors Lab)"
        } else {
            "Fermé (0 CPU/RAM)"
        };
        let status_txt = format!(
            "Lab : {} · Clones: {}/8 · Invités: {} · Sim: {}",
            zone_lbl,
            staff.lab_slots.len(),
            staff.lab_guests.len(),
            if staff.lab_sim_paused { "PAUSE" } else { "ACTIF" }
        );
        draw_scaled_text(
            draw,
            &truncate_str(&status_txt, 64),
            [mon[0] + 6.0, mon[1] + 5.0],
            0.66,
            if staff.lab_open { BX_SAFE_GREEN } else { BX_TEXT_WHITE },
            true,
            true,
        );
    }
    cy += 22.0;

    // 6 Zones grid (Moderator: Hub + Showroom; Admin: all 6)
    draw_section_title(draw, clip, ix, cy, "Zones de l'Admin Lab (baf2_engine:admin_lab)");
    cy += 11.0;
    let zones: Vec<AdminLabZone> = if staff.role.is_admin() {
        AdminLabZone::ALL.to_vec()
    } else {
        vec![AdminLabZone::Hub, AdminLabZone::QaShowroom]
    };
    for (idx, zone) in zones.iter().enumerate() {
        let col = (idx % 2) as f32;
        let row = (idx / 2) as f32;
        let zx = ix + col * (half + 6.0);
        let zy = cy + row * 19.0;
        let current = staff.in_admin_lab && staff.lab_zone == Some(*zone);
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [zx, zy, half, 16.0],
            zone.label_fr(),
            if current { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::PrimaryBlue },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::EnterAdminLab(*zone)))),
        );
    }
    cy += (zones.len().div_ceil(2) as f32) * 19.0 + 3.0;

    // Leave Lab + (Admin) Close Lab
    if staff.role.is_admin() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix, cy, half, 17.0],
            "Quitter Lab (Survie)",
            if staff.in_admin_lab { BxButtonStyle::DangerRed } else { BxButtonStyle::Secondary },
            !staff.in_admin_lab,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LeaveAdminLab))),
        );
        draw_clipped_confirm_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + half + 6.0, cy, half, 17.0],
            "Fermer & Décharger Lab",
            if staff.lab_open { BxButtonStyle::DangerRed } else { BxButtonStyle::Secondary },
            !staff.lab_open,
            "Expulser tous et fermer l'Admin Lab".into(),
            AdminUiAction::LabClose,
        );
    } else {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix, cy, iw, 17.0],
            "Quitter l'Admin Lab (Restaurer survie)",
            if staff.in_admin_lab { BxButtonStyle::DangerRed } else { BxButtonStyle::Secondary },
            !staff.in_admin_lab,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LeaveAdminLab))),
        );
    }
    cy += 22.0;

    if !staff.role.is_admin() {
        return ((cy + scroll - iy).max(10.0), None);
    }

    // Admin Section: Presets + Kits
    draw_section_title(draw, clip, ix, cy, "Zone 1 · Presets Usine & Kits de test quarantaine");
    cy += 11.0;
    let pw = ((iw - 12.0) / 5.0).floor();
    for (i, preset) in ["T1", "T5", "T10", "T15", "ALL"].iter().enumerate() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (pw + 3.0), cy, pw, 16.0],
            preset,
            if *preset == "ALL" { BxButtonStyle::PrimaryGold } else { BxButtonStyle::PrimaryBlue },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ApplyLabPreset(
                (*preset).into(),
            )))),
        );
    }
    cy += 19.0;
    let kw = ((iw - 6.0) / 3.0).floor();
    for (i, (key, lbl)) in [("starter", "Kit Starter T1"), ("atomic", "Kit Atomic T10"), ("nova", "Kit Nova T15")]
        .iter()
        .enumerate()
    {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (kw + 3.0), cy, kw, 16.0],
            lbl,
            BxButtonStyle::PrimaryGreen,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::GrantLabKit((*key).into())))),
        );
    }
    cy += 21.0;

    // Simulation + Lab Cleanups
    draw_section_title(draw, clip, ix, cy, "Simulation Lab & Nettoyage Quarantaine");
    cy += 11.0;
    let sw4 = ((iw - 9.0) / 4.0).floor();
    let sim_btns = [
        (
            if staff.lab_sim_paused { "resume" } else { "pause" },
            if staff.lab_sim_paused { "Reprendre" } else { "Pause Sim" },
        ),
        ("step 20", "Step +20t"),
        ("catchup 8", "Catchup 8h"),
        ("power", "Énergie ∞"),
    ];
    for (i, (cmd, lbl)) in sim_btns.iter().enumerate() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (sw4 + 3.0), cy, sw4, 16.0],
            lbl,
            if i == 0 && staff.lab_sim_paused { BxButtonStyle::PrimaryGold } else { BxButtonStyle::PrimaryBlue },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabSimControl((*cmd).into())))),
        );
    }
    cy += 19.0;
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 16.0],
        "Vider mon Inv. Lab",
        BxButtonStyle::Secondary,
        !staff.in_admin_lab,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabClearInventory))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 6.0, cy, half, 16.0],
        "Purger Entités Lab",
        BxButtonStyle::PrimaryGold,
        !staff.lab_open,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabClearEntities))),
    );
    cy += 21.0;

    // Arena, Showroom & Economy Bench
    draw_section_title(draw, clip, ix, cy, "Zone 3 Arène · Zone 4 Showroom QA · Zone 5 Économie");
    cy += 11.0;
    let aw3 = ((iw - 6.0) / 3.0).floor();
    for (i, (cmd, lbl)) in [("pvp", "Arène PvP"), ("dummy", "Mannequin DPS"), ("reset", "Reset Arène")]
        .iter()
        .enumerate()
    {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (aw3 + 3.0), cy, aw3, 15.0],
            lbl,
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabArenaAction((*cmd).into())))),
        );
    }
    cy += 18.0;
    for (i, (cmd, lbl)) in [("status", "Éco Statut"), ("list baf2:nova_coupler 2000", "AH +Annonce"), ("buy", "AH Acheter")]
        .iter()
        .enumerate()
    {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (aw3 + 3.0), cy, aw3, 15.0],
            lbl,
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabEcoBenchAction(
                (*cmd).into(),
            )))),
        );
    }
    cy += 18.0;
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 16.0],
        "Régénérer Complexe QA",
        BxButtonStyle::PrimaryGreen,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabShowroomAction(
            "rebuild".into(),
        )))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 6.0, cy, half, 16.0],
        "Recharger 4 lignes (Nef)",
        BxButtonStyle::PrimaryGold,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabShowroomAction(
            "refill".into(),
        )))),
    );
    cy += 21.0;

    // 8 Bug Clone Slots Grid (`clone_0..7`)
    draw_section_title(draw, clip, ix, cy, "Zone 2 · 8 Slots Bug Clone (clone_0..7)");
    cy += 11.0;
    for slot_idx in 0..8usize {
        let col = (slot_idx % 2) as f32;
        let row = (slot_idx / 2) as f32;
        let sx = ix + col * (half + 6.0);
        let sy = cy + row * 24.0;
        let card = [sx, sy, half, 21.0];
        if rect_visible_in(card, clip) {
            let entry = staff.lab_slots.iter().find(|s| s.slot_index == slot_idx);
            draw_mc_stone_card(
                draw,
                card,
                Some(if entry.is_some() { 0xFFE5DFC5 } else { MC_BG_LIGHT }),
                None,
                entry.map(|_| BX_CYAN),
            );
            if let Some(slot) = entry {
                let mins = slot.expires_in_secs / 60;
                draw_scaled_text(
                    draw,
                    &format!("#{slot_idx} {}", truncate_str(&slot.source_island_id, 13)),
                    [card[0] + 5.0, card[1] + 2.5],
                    0.64,
                    MC_TEXT_DARK,
                    true,
                    false,
                );
                draw_scaled_text(
                    draw,
                    &format!("{}b · {mins}m", slot.block_count),
                    [card[0] + 5.0, card[1] + 11.5],
                    0.60,
                    MC_TEXT_SUB,
                    false,
                    false,
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + half - 54.0, card[1] + 4.0, 22.0, 13.0],
                    "TP",
                    BxButtonStyle::PrimaryBlue,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabTeleportCloneSlot(
                        slot_idx,
                    )))),
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [card[0] + half - 30.0, card[1] + 4.0, 26.0, 13.0],
                    "Vid.",
                    BxButtonStyle::DangerRed,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabResetCloneSlot(
                        slot_idx,
                    )))),
                );
            } else {
                draw_scaled_text(
                    draw,
                    &format!("Slot #{slot_idx} — Libre"),
                    [card[0] + 5.0, card[1] + 6.5],
                    0.66,
                    MC_TEXT_SUB,
                    false,
                    false,
                );
            }
        }
    }
    cy += 4.0 * 24.0 + 4.0;

    // Invited Guests Section
    draw_section_title(draw, clip, ix, cy, "Testeurs Invités (Quarantaine temporaire 30 min)");
    cy += 11.0;
    let inp_w = (iw - 70.0).max(80.0);
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, inp_w, 15.0],
        AdminInputField::LabGuest,
        &st.admin.lab_guest_input,
        "Pseudo du joueur à inviter…",
        st.admin.focused == AdminInputField::LabGuest,
        st.tick_counter,
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + inp_w + 4.0, cy, iw - inp_w - 4.0, 15.0],
        "Inviter 30m",
        BxButtonStyle::PrimaryGreen,
        st.admin.lab_guest_input.trim().is_empty(),
        Some(ButtonAction::Admin(AdminAction::InviteLabGuestNow)),
    );
    cy += 19.0;

    if staff.lab_guests.is_empty() {
        draw_empty_monitor(draw, clip, [ix, cy, iw, 19.0], "Aucun testeur invité actuellement dans l'Admin Lab.");
        cy += 23.0;
    } else {
        for guest in &staff.lab_guests {
            let row = [ix, cy, iw, 18.0];
            if rect_visible_in(row, clip) {
                draw_mc_stone_card(draw, row, Some(MC_BG_LIGHT), None, Some(BX_AMBER));
                draw_scaled_text(
                    draw,
                    &truncate_str(&guest.name, 22),
                    [row[0] + 6.0, row[1] + 5.0],
                    0.70,
                    MC_TEXT_DARK,
                    true,
                    false,
                );
                let ttl_lbl = format!("{} min", (guest.expires_in_secs / 60).max(1));
                draw_badge(draw, row[0] + iw - 102.0, row[1] + 4.0, &ttl_lbl, 0xFF5A4208, BX_GOLD);
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [row[0] + iw - 54.0, row[1] + 2.5, 50.0, 13.0],
                    "Expulser",
                    BxButtonStyle::DangerRed,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::LabEvictGuest(
                        guest.uuid.clone(),
                    )))),
                );
            }
            cy += 21.0;
        }
    }

    ((cy + scroll - iy).max(10.0), None)
}
