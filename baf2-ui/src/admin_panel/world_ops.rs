//! Tab 6 — `Serveur` (Global Scope):
//! - Moderator & Admin: Private Staff Chat (`/sc`) & Global Chat Slowmode.
//! - Admin Only: Economy Kill Switches (`/trade`, `/claim_recovery`), Global Server Weather,
//!   The Wilds Regeneration, Live Server HUD Alert Broadcast & Top-5 Island Tick Telemetry.

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_clipped_button,
    draw_clipped_confirm_button, draw_section_title, rect_visible_in,
};
use crate::{
    BX_CYAN, BX_DANGER_RED, BX_GOLD, BX_TEXT_MUTED, BX_TEXT_WHITE, ButtonAction, BxButtonStyle,
    ClientUiState, HitButton, MC_MONITOR_BG, MC_MONITOR_BORDER, MC_TEXT_SUB, draw_rect_outline,
    draw_scaled_text, truncate_str,
};
use horizon_baf2_proto::{AdminUiAction, StaffHudState, UiAction};
use mod_api::{DrawContext, Text};

/// Tab 6 — Global Server Controls, Staff Chat, Economy Kill Switches, Global Weather & HUD Alerts.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_server_tab(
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
    // 1. Chat Staff Privé (`/sc`) & Slowmode Chat Global (Moderator + Admin)
    // -------------------------------------------------------------------------
    draw_section_title(draw, clip, ix, cy, "Chat Staff Privé (/sc · visible Staff uniquement)");
    cy += 11.0;
    let chat_w = (iw - 58.0).max(80.0);
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, chat_w, 15.0],
        AdminInputField::StaffChat,
        &st.admin.staff_chat_input,
        "Message Staff (/sc) + Entrée…",
        st.admin.focused == AdminInputField::StaffChat,
        st.tick_counter,
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + chat_w + 4.0, cy, iw - chat_w - 4.0, 15.0],
        "Envoyer",
        BxButtonStyle::PrimaryBlue,
        st.admin.staff_chat_input.trim().is_empty(),
        Some(ButtonAction::Admin(AdminAction::SendStaffChatNow)),
    );
    cy += 20.0;

    draw_section_title(draw, clip, ix, cy, "Modération Chat Global");
    cy += 11.0;
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 17.0],
        &format!(
            "Slowmode Chat Global : {}s (cliquer pour basculer 0 → 3 → 5 → 10 → 30s)",
            staff.slowmode_secs
        ),
        if staff.slowmode_secs > 0 {
            BxButtonStyle::PrimaryGold
        } else {
            BxButtonStyle::Secondary
        },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::CycleSlowmode))),
    );
    cy += 22.0;

    if !staff.role.is_admin() {
        return ((cy + scroll - iy).max(10.0), None);
    }

    // -------------------------------------------------------------------------
    // 2. Coupe-Circuits Économie (Admin Only)
    // -------------------------------------------------------------------------
    draw_section_title(draw, clip, ix, cy, "Coupe-Circuits Économie (Effet immédiat serveur)");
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
        if staff.recovery_claim_enabled {
            "/claim_recovery : ACTIF"
        } else {
            "/claim_recovery : COUPÉ"
        },
        if staff.recovery_claim_enabled {
            BxButtonStyle::PrimaryGreen
        } else {
            BxButtonStyle::DangerRed
        },
        false,
        Some(ButtonAction::Send(UiAction::Admin(
            AdminUiAction::ToggleRecoveryClaimEnabled,
        ))),
    );
    cy += 22.0;

    // -------------------------------------------------------------------------
    // 3. Météo Serveur (Globale) & Régénération The Wilds (Admin Only)
    // -------------------------------------------------------------------------
    draw_section_title(draw, clip, ix, cy, "Météo Serveur (Globale) & The Wilds");
    cy += 11.0;
    let ww3 = ((iw - 6.0) / 3.0).floor();
    for (mode, lbl) in [(0u8, "Clair"), (1, "Pluie"), (2, "Orage")] {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (mode as f32) * (ww3 + 3.0), cy, ww3, 15.0],
            lbl,
            if staff.weather_mode == mode {
                BxButtonStyle::PrimaryGold
            } else {
                BxButtonStyle::Secondary
            },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SetWeather(mode)))),
        );
    }
    cy += 18.0;
    draw_clipped_confirm_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 16.0],
        "Régénérer The Wilds maintenant (Alerte HUD + Transit sécurisé)",
        BxButtonStyle::PrimaryGold,
        false,
        "Régénérer The Wilds (Alerte HUD + Transit)".into(),
        AdminUiAction::TriggerWildsReset,
    );
    cy += 21.0;

    // -------------------------------------------------------------------------
    // 4. Bannière Alerte HUD Serveur (Temps réel)
    // -------------------------------------------------------------------------
    draw_section_title(draw, clip, ix, cy, "Bannière Alerte HUD Serveur (Tous les joueurs)");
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

    // -------------------------------------------------------------------------
    // 5. Top-5 Island Tick Telemetry Monitor
    // -------------------------------------------------------------------------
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
                let col = if *ms > 8.0 {
                    BX_DANGER_RED
                } else if *ms > 4.0 {
                    BX_GOLD
                } else {
                    BX_TEXT_WHITE
                };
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
