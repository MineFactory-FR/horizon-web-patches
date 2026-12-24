//! Tab 0 — `Moi` (Personal Staff Cockpit, Quick Navigation, Personal Skies, 3D Debug Overlays
//! & Complete Anti-Reset Admin Vault `/data/admin-vault`).

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_clipped_button,
    draw_clipped_confirm_button, draw_quick_reason_chips, draw_section_title, rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_SAFE_GREEN, BX_TEXT_MUTED, BX_TEXT_WHITE, ButtonAction,
    BxButtonStyle, ClientUiState, HitButton, MC_AMBER_DARK, MC_MONITOR_BG, MC_MONITOR_BORDER,
    MC_TEXT_SUB, draw_rect_outline, draw_scaled_text, truncate_str,
};
use horizon_baf2_proto::{
    AdminLabZone, AdminUiAction, DEBUG_OVERLAY_CELL_BOUNDS, DEBUG_OVERLAY_CULL_RANGES,
    DEBUG_OVERLAY_WILDS_PVP, STAFF_QUICK_REASONS_ISLANDS, StaffHudState, UiAction,
};
use mod_api::{DrawContext, Text};

fn preferred_lab_zone() -> AdminLabZone {
    match horizon_os::minefactory_options().staff_default_lab_zone {
        1 => AdminLabZone::Sandbox,
        2 => AdminLabZone::BugClone,
        3 => AdminLabZone::CombatWilds,
        4 => AdminLabZone::QaShowroom,
        _ => AdminLabZone::Hub,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_me_tab(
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

    // -------------------------------------------------------------------------
    // 1. Ma Session Staff (ACID quarantine, Flight, God, Vanish, Speed)
    // -------------------------------------------------------------------------
    draw_section_title(draw, clip, ix, cy, "Ma Session Staff");
    cy += 11.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 19.0],
        if staff.staff_mode {
            "Mode /staff : ACTIF (Quarantaine survie) — Quitter"
        } else {
            "Activer Mode /staff (Sauvegarde ACID survie)"
        },
        if staff.staff_mode {
            BxButtonStyle::PrimaryGold
        } else {
            BxButtonStyle::PrimaryGreen
        },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleStaffMode))),
    );
    cy += 22.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 17.0],
        if staff.flying { "Vol Créatif (/fly) : ON" } else { "Vol Créatif (/fly) : OFF" },
        if staff.flying { BxButtonStyle::PrimaryBlue } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleFly))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 6.0, cy, half, 17.0],
        if staff.god_mode { "God Mode (/god) : ON" } else { "God Mode (/god) : OFF" },
        if staff.god_mode { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleGod))),
    );
    cy += 20.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 17.0],
        if staff.vanished { "Vanish : ACTIF (Invisible)" } else { "Vanish : OFF" },
        if staff.vanished { BxButtonStyle::PrimaryBlue } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleVanish))),
    );
    let sw3 = ((half - 6.0) / 3.0).floor();
    for (idx, tier) in [1u8, 2, 4].iter().enumerate() {
        let sx = ix + half + 6.0 + (idx as f32) * (sw3 + 3.0);
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [sx, cy, sw3, 17.0],
            &format!("Vit ×{tier}"),
            if staff.speed_tier == *tier {
                BxButtonStyle::PrimaryGreen
            } else {
                BxButtonStyle::Secondary
            },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SetSpeed(*tier)))),
        );
    }
    cy += 20.0;

    if rect_visible_in([ix, cy, iw, 9.0], clip) {
        draw_scaled_text(
            draw,
            "/fly, /god et Vit activent /staff automatiquement (inventaire survie protégé).",
            [ix, cy],
            0.64,
            MC_AMBER_DARK,
            false,
            false,
        );
    }
    cy += 13.0;

    // -------------------------------------------------------------------------
    // 2. Navigation Rapide, Calques Debug 3D & Ciel Perso
    // -------------------------------------------------------------------------
    draw_section_title(draw, clip, ix, cy, "Navigation Rapide & Vue Personnelle");
    cy += 11.0;

    let nw3 = ((iw - 6.0) / 3.0).floor();
    let lab_zone = if staff.role.is_admin() {
        preferred_lab_zone()
    } else {
        AdminLabZone::Hub
    };
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, nw3, 16.0],
        if staff.in_admin_lab {
            "Quitter Lab"
        } else {
            "Admin Lab"
        },
        if staff.in_admin_lab {
            BxButtonStyle::DangerRed
        } else {
            BxButtonStyle::PrimaryBlue
        },
        false,
        Some(ButtonAction::Send(UiAction::Admin(if staff.in_admin_lab {
            AdminUiAction::LeaveAdminLab
        } else {
            AdminUiAction::EnterAdminLab(lab_zone)
        }))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + nw3 + 3.0, cy, nw3, 16.0],
        "Mon Île (/home)",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::QuickTeleportHome))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + 2.0 * (nw3 + 3.0), cy, nw3, 16.0],
        "Hub (/hub)",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::QuickTeleportHub))),
    );
    cy += 20.0;

    let layers = [
        (DEBUG_OVERLAY_CELL_BOUNDS, "Grille 192×192"),
        (DEBUG_OVERLAY_WILDS_PVP, "Bordure PvP"),
        (DEBUG_OVERLAY_CULL_RANGES, "Culling 34/56"),
    ];
    for (i, &(bit, lbl)) in layers.iter().enumerate() {
        let on = (staff.debug_overlay_mask & bit) != 0;
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (nw3 + 3.0), cy, nw3, 15.0],
            lbl,
            if on { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleDebugMask(bit)))),
        );
    }
    cy += 19.0;

    // Personal Client Solar Pop Skies (Admin)
    if staff.role.is_admin() {
        draw_section_title(draw, clip, ix, cy, "Ciel Personnel (Solar Pop · votre client uniquement)");
        cy += 11.0;
        let tw6 = ((iw - 15.0) / 6.0).floor();
        let skies: [(&str, i64); 6] = [
            ("Aube", 23_468),
            ("Zénith", 6_000),
            ("Doré", 11_960),
            ("Coucher", 12_557),
            ("Crép.", 13_396),
            ("Nuit", 14_117),
        ];
        for (i, &(lbl, ticks)) in skies.iter().enumerate() {
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [ix + (i as f32) * (tw6 + 3.0), cy, tw6, 14.0],
                lbl,
                BxButtonStyle::Secondary,
                false,
                Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SetLocalTime(ticks)))),
            );
        }
        cy += 19.0;
    }

    // -------------------------------------------------------------------------
    // 3. Edit-Override d'urgence (Admin Only, isolated motif)
    // -------------------------------------------------------------------------
    if staff.role.is_admin() {
        draw_section_title(
            draw,
            clip,
            ix,
            cy,
            "Edit-Override d'urgence (10 min · Pin pré-édition auto)",
        );
        cy += 11.0;
        let chips_h = draw_quick_reason_chips(
            draw,
            buttons,
            mouse,
            clip,
            ix,
            cy,
            iw,
            STAFF_QUICK_REASONS_ISLANDS,
            &st.admin.edit_override_reason,
            AdminInputField::EditOverrideReason,
        );
        cy += chips_h + 3.0;
        draw_admin_input(
            draw,
            buttons,
            mouse,
            clip,
            [ix, cy, iw, 14.0],
            AdminInputField::EditOverrideReason,
            &st.admin.edit_override_reason,
            "Motif d'Edit-Override (enregistré dans le pin)…",
            st.admin.focused == AdminInputField::EditOverrideReason,
            st.tick_counter,
        );
        cy += 17.0;
        let ov_lbl = if staff.edit_override_secs > 0 {
            format!("Edit-Override ACTIF ({}s) — Désactiver", staff.edit_override_secs)
        } else {
            "Activer Edit-Override (10 min · Pin auto)".into()
        };
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix, cy, iw, 17.0],
            &ov_lbl,
            if staff.edit_override_secs > 0 {
                BxButtonStyle::DangerRed
            } else {
                BxButtonStyle::Secondary
            },
            false,
            Some(ButtonAction::Send(UiAction::Admin(
                AdminUiAction::ToggleEditOverride {
                    reason: st.admin.effective_edit_reason("Support Console Staff"),
                },
            ))),
        );
        cy += 22.0;

        // ---------------------------------------------------------------------
        // 4. Mon Coffre Anti-Reset (`/data/admin-vault`, Admin Only)
        // ---------------------------------------------------------------------
        draw_section_title(draw, clip, ix, cy, "Mon Coffre Anti-Reset (/data/admin-vault)");
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + iw - 48.0, cy - 2.0, 48.0, 12.0],
            "Actu.",
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::RefreshAdminVault))),
        );
        cy += 12.0;

        let vault = staff.admin_vault.as_ref();
        let has_saved = vault.is_some_and(|v| v.has_saved_profile);
        let can_save = vault.is_none_or(|v| v.can_save);
        let has_world_saved = vault.is_some_and(|v| {
            (v.save_island && v.saved_island_tier.is_some())
                || (v.save_inventory && v.saved_inventory_slots > 0)
        });

        let mon = [ix, cy, iw, 28.0];
        if rect_visible_in(mon, clip) {
            draw.fill(mon, MC_MONITOR_BG);
            draw_rect_outline(
                draw,
                mon,
                1.0,
                if has_saved { BX_SAFE_GREEN } else { MC_MONITOR_BORDER },
            );
            let line1 = match vault {
                Some(v) if v.has_saved_profile => {
                    let ts = v
                        .updated_at
                        .as_deref()
                        .map(|s| truncate_str(s, 16))
                        .unwrap_or_else(|| "OK".into());
                    format!(
                        "PROTÉGÉ ({ts}) · Ancres: {} · Skins: {} · Passkeys: {}",
                        v.anchors_count, v.saved_custom_skins_count, v.saved_passkeys_count
                    )
                }
                Some(v) if !v.can_save => {
                    "NON ÉLIGIBLE — liez Google/Discord/GitHub ou email vérifié sur play.minefactory.fr".into()
                }
                Some(_) => "AUCUNE SAUVEGARDE — sélectionnez vos blocs et cliquez Sauvegarder.".into(),
                None => "Synchronisation du Coffre Anti-Reset avec la passerelle…".into(),
            };
            let line2 = match vault {
                Some(v) if v.has_saved_profile => {
                    let isl_txt = match (v.save_island, v.saved_island_tier, v.saved_island_blocks) {
                        (true, Some(t), Some(b)) => format!("Île T{t} ({b} blocs)"),
                        (true, Some(t), None) => format!("Île T{t}"),
                        _ => "Île: non".into(),
                    };
                    let inv_txt = if v.save_inventory {
                        format!("Inv.: {} slots", v.saved_inventory_slots)
                    } else {
                        "Inv.: non".into()
                    };
                    format!("{isl_txt} · {inv_txt} · Auto-restore 1× post-reset")
                }
                _ => "Inclut Pseudo, Skins, Réglages, Passkeys, Île 192×192 & Inventaire survie.".into(),
            };
            let max_c = ((iw - 12.0) / 4.0).floor() as usize;
            draw_scaled_text(
                draw,
                &truncate_str(&line1, max_c.max(24)),
                [mon[0] + 5.0, mon[1] + 4.5],
                0.64,
                if has_saved {
                    BX_SAFE_GREEN
                } else if !can_save {
                    BX_AMBER
                } else {
                    BX_TEXT_WHITE
                },
                true,
                true,
            );
            draw_scaled_text(
                draw,
                &truncate_str(&line2, max_c.max(24)),
                [mon[0] + 5.0, mon[1] + 15.5],
                0.62,
                if has_saved { BX_CYAN } else { BX_TEXT_MUTED },
                false,
                true,
            );
        }
        cy += 31.0;

        // 6 Granular Toggle Chips (2 rows x 3 cols)
        let opts: [(u8, &str, bool); 6] = [
            (0, "Pseudo", st.admin.vault_save_username),
            (1, "Skins (Tous)", st.admin.vault_save_skin),
            (2, "Réglages", st.admin.vault_save_settings),
            (3, "Passkeys", st.admin.vault_save_passkeys),
            (4, "Mon Île", st.admin.vault_save_island),
            (5, "Inventaire", st.admin.vault_save_inventory),
        ];
        for (idx, &(oid, lbl, active)) in opts.iter().enumerate() {
            let col = (idx % 3) as f32;
            let row = (idx / 3) as f32;
            let bx = ix + col * (nw3 + 3.0);
            let by = cy + row * 16.0;
            let text = if active { format!("[✓] {lbl}") } else { format!("[ ] {lbl}") };
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [bx, by, nw3, 14.0],
                &text,
                if active { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
                false,
                Some(ButtonAction::Admin(AdminAction::ToggleVaultOpt(oid))),
            );
        }
        cy += 35.0;

        // 3 Vault Action Buttons: Save / Manual Restore Island+Inv / Delete
        let any_opt = st.admin.vault_save_username
            || st.admin.vault_save_skin
            || st.admin.vault_save_settings
            || st.admin.vault_save_passkeys
            || st.admin.vault_save_island
            || st.admin.vault_save_inventory;
        let save_w = (iw * 0.44).floor();
        let rest_w = (iw * 0.34).floor();
        let del_w = (iw - save_w - rest_w - 6.0).max(40.0);

        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix, cy, save_w, 17.0],
            "Sauvegarder Coffre",
            BxButtonStyle::PrimaryGreen,
            !can_save || !any_opt,
            Some(ButtonAction::Admin(AdminAction::SaveAdminVaultNow)),
        );
        let want_r_isl = vault.is_some_and(|v| v.save_island && v.saved_island_tier.is_some());
        let want_r_inv = vault.is_some_and(|v| v.save_inventory);
        draw_clipped_confirm_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + save_w + 3.0, cy, rest_w, 17.0],
            "Restaurer Île/Inv.",
            BxButtonStyle::PrimaryBlue,
            !has_world_saved,
            "Restaurer mon Île & Inventaire (pin auto avant)".into(),
            AdminUiAction::RestoreAdminVaultWorld {
                restore_island: want_r_isl,
                restore_inventory: want_r_inv,
            },
        );
        draw_clipped_confirm_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + save_w + rest_w + 6.0, cy, del_w, 17.0],
            "Suppr.",
            BxButtonStyle::DangerRed,
            !has_saved,
            "Supprimer ma sauvegarde anti-reset".into(),
            AdminUiAction::DeleteAdminVault,
        );
        cy += 21.0;
    }

    if rect_visible_in([ix, cy, iw, 10.0], clip) {
        draw_scaled_text(
            draw,
            "Options Staff (Pilule HUD, Zone Lab, Confirm 5s) : Échap > Options > Horizon.",
            [ix, cy],
            0.62,
            MC_TEXT_SUB,
            false,
            false,
        );
    }
    cy += 14.0;

    ((cy + scroll - iy).max(10.0), None)
}
