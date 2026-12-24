//! Tab 2 — Staff Mode ACID, Native Creative Flight, Vanish, Speed, Edit-Override,
//! Inline Staff Chat (`/sc`) & 3D Debug Overlays.

use super::{
    AdminAction, AdminInputField, draw_admin_input, draw_clipped_button, draw_quick_reason_chips,
    draw_section_title, rect_visible_in,
};
use crate::{
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_AMBER_DARK, MC_TEXT_SUB,
    draw_scaled_text,
};
use horizon_baf2_proto::{
    AdminUiAction, DEBUG_OVERLAY_CELL_BOUNDS, DEBUG_OVERLAY_CULL_RANGES, DEBUG_OVERLAY_WILDS_PVP,
    STAFF_QUICK_REASONS_ISLANDS, StaffHudState, UiAction,
};
use mod_api::{DrawContext, Text};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_staff_tools_tab(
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

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, iw, 20.0],
        if staff.staff_mode {
            "Mode /staff : ACTIF (Quarantaine survie) — Quitter"
        } else {
            "Activer Mode /staff (Sauvegarde ACID survie)"
        },
        if staff.staff_mode { BxButtonStyle::PrimaryGold } else { BxButtonStyle::PrimaryGreen },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleStaffMode))),
    );
    cy += 24.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 18.0],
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
        [ix + half + 6.0, cy, half, 18.0],
        if staff.god_mode { "God Mode (/god) : ON" } else { "God Mode (/god) : OFF" },
        if staff.god_mode { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleGod))),
    );
    cy += 22.0;

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 18.0],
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
            [sx, cy, sw3, 18.0],
            &format!("Vit ×{tier}"),
            if staff.speed_tier == *tier { BxButtonStyle::PrimaryGreen } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SetSpeed(*tier)))),
        );
    }
    cy += 22.0;

    if rect_visible_in([ix, cy, iw, 10.0], clip) {
        draw_scaled_text(
            draw,
            "Double-Espace natif actif en /fly · Quarantaine anti-dupe en /staff.",
            [ix, cy],
            0.66,
            MC_AMBER_DARK,
            false,
            false,
        );
    }
    cy += 13.0;

    // Admin Edit-Override with contextual motif
    if staff.role.is_admin() {
        draw_section_title(draw, clip, ix, cy, "Edit-Override d'urgence (10 min · Pin pré-édition auto)");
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
            &st.admin.reason_input,
        );
        cy += chips_h + 3.0;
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
            [ix, cy, iw, 18.0],
            &ov_lbl,
            if staff.edit_override_secs > 0 { BxButtonStyle::DangerRed } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleEditOverride {
                reason: st.admin.effective_reason("Support Panel Staff"),
            }))),
        );
        cy += 23.0;
    }

    // Inline Staff Chat (`/sc`)
    draw_section_title(draw, clip, ix, cy, "Chat Staff Rapide (/sc · privé Staff uniquement)");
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
    cy += 21.0;

    // 3D Debug Overlays
    draw_section_title(draw, clip, ix, cy, "Calques Debug 3D (Client Staff uniquement · F3 baf2_ui:*)");
    cy += 11.0;
    let dw3 = ((iw - 6.0) / 3.0).floor();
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
            [ix + (i as f32) * (dw3 + 3.0), cy, dw3, 17.0],
            lbl,
            if on { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::ToggleDebugMask(bit)))),
        );
    }
    cy += 22.0;

    if rect_visible_in([ix, cy, iw, 10.0], clip) {
        draw_scaled_text(
            draw,
            "Options Staff (Pilule HUD, Zone Lab, Confirm 5s) : Échap > Options > Horizon.",
            [ix, cy],
            0.64,
            MC_TEXT_SUB,
            false,
            false,
        );
    }
    cy += 14.0;

    ((cy + scroll - iy).max(10.0), None)
}
