//! Tab 6 (World, Weather, Solar Pop Skies & Island Progression: Core Tier / Quests / Achievements)
//! and Tab 7 (Emergency Kill Switches, Custom HUD Broadcast & Top-5 Island Tick Telemetry).

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_clipped_button,
    draw_clipped_confirm_button, draw_empty_monitor, draw_section_title, rect_visible_in,
};
use crate::{
    BX_CYAN, BX_DANGER_RED, BX_GOLD, BX_TEXT_MUTED, BX_TEXT_WHITE, ButtonAction, BxButtonStyle,
    ClientUiState, HitButton, MC_BG_LIGHT, MC_MONITOR_BG, MC_MONITOR_BORDER, MC_TEXT_DARK,
    MC_TEXT_SUB, draw_item_id, draw_mc_stone_card, draw_rect_outline, draw_scaled_text,
    truncate_str,
};
use horizon_baf2_proto::{
    AdminUiAction, BAF2_ACHIEVEMENTS, MAIN_QUESTS, SIDE_QUESTS, StaffHudState, UiAction,
};
use mod_api::{ClientHost, DrawContext, Text};

/// Tab 6 — Local Weather, 6 Solar Pop Skies, Core Tier Stepper, Searchable Quests & Achievements.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_world_quests_tab(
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

    // Local Weather Controls
    draw_section_title(draw, clip, ix, cy, "Météo Locale (Dimension courante)");
    cy += 11.0;
    let ww3 = ((iw - 6.0) / 3.0).floor();
    for (mode, lbl) in [(0u8, "Clair"), (1, "Pluie"), (2, "Orage")] {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (mode as f32) * (ww3 + 3.0), cy, ww3, 16.0],
            lbl,
            if staff.weather_mode == mode { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SetWeather(mode)))),
        );
    }
    cy += 20.0;

    // 6 Solar Pop Skies
    draw_section_title(draw, clip, ix, cy, "Heure Locale & 6 Ciels Solar Pop");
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
            [ix + (i as f32) * (tw6 + 3.0), cy, tw6, 15.0],
            lbl,
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SetLocalTime(ticks)))),
        );
    }
    cy += 20.0;

    // Target Island Core Tier Stepper
    let target_island = st
        .admin
        .selected_island_id
        .as_deref()
        .or(staff.selected_island_id.as_deref())
        .or(staff.current_island_id.as_deref())
        .map(str::to_owned);
    let reason = st.admin.effective_reason("Support progression Staff");

    draw_section_title(
        draw,
        clip,
        ix,
        cy,
        &format!(
            "Progression Île : {}",
            target_island.as_deref().unwrap_or("(Sélectionner une île dans 5. Îles)")
        ),
    );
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
            target_island.is_none(),
            target_island.as_ref().map(|isl| {
                ButtonAction::Send(UiAction::Admin(AdminUiAction::IslandSetCoreTier {
                    island_id: isl.clone(),
                    tier: *tier,
                    reason: reason.clone(),
                }))
            }),
        );
    }
    cy += 20.0;

    // Searchable Quests + Achievements filter
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 14.0],
        AdminInputField::ProgSearch,
        &st.admin.prog_search,
        "Filtrer une quête ou un succès par titre / ID…",
        st.admin.focused == AdminInputField::ProgSearch,
        st.tick_counter,
    );
    cy += 18.0;

    let q = st.admin.prog_search.trim().to_ascii_lowercase();

    // Quests catalog (MAIN + SIDE)
    draw_section_title(draw, clip, ix, cy, "Valider une Quête sur l'île cible");
    cy += 11.0;
    let quests: Vec<_> = MAIN_QUESTS
        .iter()
        .chain(SIDE_QUESTS.iter())
        .filter(|qd| {
            q.is_empty()
                || qd.id.to_ascii_lowercase().contains(&q)
                || qd.title.to_ascii_lowercase().contains(&q)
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
                    target_island.is_none(),
                    target_island.as_ref().map(|isl| {
                        ButtonAction::Send(UiAction::Admin(AdminUiAction::IslandGrantQuest {
                            island_id: isl.clone(),
                            quest_id: qd.id.to_owned(),
                            reason: reason.clone(),
                        }))
                    }),
                );
            }
            cy += 20.0;
        }
    }

    cy += 4.0;
    let ach_target = st
        .admin
        .selected_player
        .clone()
        .or_else(|| staff.online_roster.first().map(|p| p.name.clone()));
    draw_section_title(
        draw,
        clip,
        ix,
        cy,
        &format!(
            "Débloquer un Succès (Joueur : {})",
            ach_target.as_deref().unwrap_or("Sélectionner dans 1. Joueurs")
        ),
    );
    cy += 11.0;
    let achs: Vec<_> = BAF2_ACHIEVEMENTS
        .iter()
        .filter(|a| {
            q.is_empty()
                || a.id.to_ascii_lowercase().contains(&q)
                || a.title.to_ascii_lowercase().contains(&q)
        })
        .take(10)
        .collect();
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
                    [row[0] + iw - 54.0, row[1] + 2.5, 50.0, 13.0],
                    "Débloquer",
                    BxButtonStyle::PrimaryGold,
                    ach_target.is_none(),
                    ach_target.as_ref().map(|t| {
                        ButtonAction::Send(UiAction::Admin(AdminUiAction::IslandUnlockAchievement {
                            target: t.clone(),
                            achievement_id: ach.id.to_owned(),
                            reason: reason.clone(),
                        }))
                    }),
                );
            }
            cy += 20.0;
        }
    }

    ((cy + scroll - iy).max(10.0), None)
}

/// Tab 7 — Emergency Kill Switches, Wilds Reset, Custom HUD Broadcast & Top-5 Island Tick Monitor.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_ops_emergency_tab(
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

    draw_section_title(draw, clip, ix, cy, "Coupe-Circuits d'Urgence & Protections Économie");
    cy += 11.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 17.0],
        if staff.trade_enabled { "/trade : ACTIF (Couper)" } else { "/trade : COUPÉ (Activer)" },
        if staff.trade_enabled { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::DangerRed },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleTradeEnabled))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 6.0, cy, half, 17.0],
        if staff.recovery_claim_enabled { "/claim_recovery : ACTIF" } else { "/claim_recovery : COUPÉ" },
        if staff.recovery_claim_enabled { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::DangerRed },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleRecoveryClaimEnabled))),
    );
    cy += 20.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 17.0],
        &format!("Slowmode Chat : {}s", staff.slowmode_secs),
        if staff.slowmode_secs > 0 { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::CycleSlowmode))),
    );
    draw_clipped_confirm_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 6.0, cy, half, 17.0],
        "Régénérer The Wilds",
        BxButtonStyle::PrimaryGold,
        false,
        "Régénérer The Wilds (Alerte HUD + Transit)".into(),
        AdminUiAction::TriggerWildsReset,
    );
    cy += 20.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 17.0],
        "Pin Île Courante",
        BxButtonStyle::PrimaryBlue,
        false,
        Some(ButtonAction::Send(UiAction::Admin(
            AdminUiAction::PinCurrentIslandSnapshot {
                reason: st.admin.effective_reason("Pin rapide Secours Staff"),
            },
        ))),
    );
    draw_clipped_confirm_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 6.0, cy, half, 17.0],
        "Reset Île Courante (+Pin)",
        BxButtonStyle::DangerRed,
        false,
        "Reset Île Courante vers T1 (+Pin pré-reset)".into(),
        AdminUiAction::ResetCurrentIslandWithBackup {
            reason: st.admin.effective_reason("Reset Île via Console Staff"),
        },
    );
    cy += 23.0;

    // Custom HUD Alert Broadcast
    draw_section_title(draw, clip, ix, cy, "Bannière Alerte HUD Serveur (Temps réel)");
    cy += 11.0;
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 15.0],
        AdminInputField::Broadcast,
        &st.admin.broadcast_input,
        "Message d'alerte HUD à diffuser à tous les joueurs…",
        st.admin.focused == AdminInputField::Broadcast,
        st.tick_counter,
    );
    cy += 18.0;
    let bw3 = ((iw - 6.0) / 3.0).floor();
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, bw3, 15.0],
        if st.admin.broadcast_urgent { "Style : ROUGE Urgent" } else { "Style : Ambre Info" },
        if st.admin.broadcast_urgent { BxButtonStyle::DangerRed } else { BxButtonStyle::PrimaryGold },
        false,
        Some(ButtonAction::Admin(AdminAction::SetBroadcastUrgent(!st.admin.broadcast_urgent))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + bw3 + 3.0, cy, bw3, 15.0],
        "Diffuser HUD",
        if st.admin.broadcast_urgent { BxButtonStyle::DangerRed } else { BxButtonStyle::PrimaryBlue },
        st.admin.broadcast_input.trim().is_empty(),
        Some(ButtonAction::Admin(AdminAction::SendBroadcastNow)),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + 2.0 * (bw3 + 3.0), cy, bw3, 15.0],
        "Effacer Bannière",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ClearAlertBanner))),
    );
    cy += 18.0;
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 15.0],
        "Preset : Maintenance 60s",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::BroadcastMaintenance {
            message: "[Minefactory] Maintenance programmée dans 60 secondes — sauvegardez vos actions.".into(),
            urgent: false,
        }))),
    );
    draw_clipped_confirm_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 6.0, cy, half, 15.0],
        "Preset : Urgence Rouge",
        BxButtonStyle::DangerRed,
        false,
        "Diffuser bannière ROUGE d'urgence serveur".into(),
        AdminUiAction::BroadcastMaintenance {
            message: "[Minefactory] Intervention technique urgente en cours — reconnexion imminente.".into(),
            urgent: true,
        },
    );
    cy += 21.0;

    // Top-5 Island Tick Telemetry Monitor
    let mon_h = 64.0;
    let box_r = [ix, cy, iw, mon_h];
    if rect_visible_in(box_r, clip) {
        draw.fill(box_r, MC_MONITOR_BG);
        draw_rect_outline(draw, box_r, 1.0, MC_MONITOR_BORDER);
        draw_scaled_text(
            draw,
            "Top 5 Îles (Tick ms) — Resets Niv. 3/4 & Permabans : admin.minefactory.fr",
            [box_r[0] + 6.0, box_r[1] + 4.0],
            0.66,
            BX_CYAN,
            true,
            true,
        );
        if staff.top_islands.is_empty() {
            draw_scaled_text(
                draw,
                "Aucune anomalie de tick détectée sur les îles chargées.",
                [box_r[0] + 6.0, box_r[1] + 22.0],
                0.66,
                BX_TEXT_MUTED,
                false,
                true,
            );
        } else {
            for (i, (id, ms)) in staff.top_islands.iter().take(5).enumerate() {
                let col = if *ms > 8.0 { BX_DANGER_RED } else if *ms > 4.0 { BX_GOLD } else { BX_TEXT_WHITE };
                draw_scaled_text(
                    draw,
                    &format!("• {} : {:.2} ms/tick", truncate_str(id, 30), ms),
                    [box_r[0] + 6.0, box_r[1] + 15.0 + (i as f32) * 9.0],
                    0.66,
                    col,
                    false,
                    true,
                );
            }
        }
    }
    cy += mon_h + 6.0;

    if rect_visible_in([ix, cy, iw, 10.0], clip) {
        draw_scaled_text(
            draw,
            "Back-Office Web Complet (Step-Up Passkey, RGPD, Backups SHA-256) : admin.minefactory.fr",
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
