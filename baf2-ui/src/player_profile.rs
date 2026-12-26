//! 100% Native Horizon Player Social & RBAC Moderation Modal (`ModalKind::PlayerProfile`).
//!
//! Opened by clicking any player username in chat (`/profile <player>`) or running `/profile`.
//! - **Social tab** (every player): live status, map, island tier/privacy, and one-click actions
//!   (Whisper `/msg`, Visit `/visit`, TPA `/tpa`, TPA Here `/tpahere`, Trade `/trade`, Co-op Invite/Kick,
//!   Ignore/Unignore, and Report with 1-click reasons or custom `/report`).
//! - **Staff / Admin tab** (strictly hidden unless `HudSync::staff` is present, server RBAC enforced):
//!   TP, Summon, Unstuck, Freeze/Unfreeze, InvSee, Inspect Island, Quick Sanctions (Warn, Kick,
//!   Mute 15m/1h/24h, Tempban 24h/7j for Admins) with 5-second destructive confirmation, Eco-Freeze,
//!   and direct jump into the full `AdminPanel` pre-targeted on this player.

use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_SAFE_GREEN, BX_TEXT_WHITE, ButtonAction,
    BxButtonStyle, ClientUiState, HitButton, MC_BG_INSET, MC_BG_LIGHT, MC_TEXT_DARK, MC_TEXT_SUB,
    draw_bx_button, draw_bx_close_btn, draw_mc_divider, draw_mc_panel_inset, draw_mc_stone_card,
    draw_mc_window, draw_scaled_text, scaled_text_width, truncate_str,
};
use horizon_baf2_proto::{AdminUiAction, PlayerProfileSnapshot, StaffRole, UiAction, tier_short_code};
use mod_api::{ClientHost, DrawContext, Text};

fn parse_hex_argb(hex: Option<&str>, fallback: u32) -> u32 {
    let Some(raw) = hex else {
        return fallback;
    };
    let clean = raw.trim().trim_start_matches('#');
    if clean.len() == 6
        && let Ok(rgb) = u32::from_str_radix(clean, 16)
    {
        return 0xFF00_0000 | rgb;
    }
    fallback
}

fn draw_pill(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    text: &str,
    bg: u32,
    fg: u32,
) -> f32 {
    let w = (scaled_text_width(draw, text, 0.64, false) + 8.0).max(22.0);
    draw.fill([x, y, w, 11.0], bg);
    draw_scaled_text(draw, text, [x + 4.0, y + 2.0], 0.64, fg, false, false);
    w
}

pub fn render_player_profile_modal(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let profile: PlayerProfileSnapshot = st.hud.open_profile.clone().unwrap_or_default();
    let staff_opt = st.hud.staff.clone();
    let viewer_is_staff = staff_opt.as_ref().is_some_and(|s| s.role.is_staff());
    let viewer_is_admin = staff_opt.as_ref().is_some_and(|s| s.role.is_admin());

    // Enforce RBAC: regular players can never stay on the Staff tab.
    if !viewer_is_staff {
        st.profile_tab = 0;
    }

    let modal_h = if st.profile_tab == 1 && viewer_is_staff {
        236.0
    } else if st.profile_report_open && !profile.is_self {
        242.0
    } else {
        204.0
    };
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 316.0, modal_h);
    let [x, y, w, h] = rect;
    draw_mc_window(draw, rect, "");

    // Header: colored player name + role/status pills + Refresh + Close
    let display_name = if profile.name.is_empty() {
        "Joueur"
    } else {
        profile.name.as_str()
    };
    let name_color = parse_hex_argb(profile.name_color_hex.as_deref(), MC_TEXT_DARK);
    let name_bg_dark = profile.name_color_hex.is_some();
    if name_bg_dark {
        let short_name = truncate_str(display_name, 18);
        let nw = (scaled_text_width(draw, &short_name, 0.92, true) + 10.0).min(130.0);
        draw.fill([x + 8.0, y + 5.0, nw, 14.0], 0xD0161C28);
        draw_scaled_text(
            draw,
            &short_name,
            [x + 13.0, y + 7.5],
            0.92,
            name_color,
            true,
            false,
        );
    } else {
        draw_scaled_text(
            draw,
            &truncate_str(display_name, 18),
            [x + 10.0, y + 7.5],
            0.92,
            MC_TEXT_DARK,
            false,
            false,
        );
    }

    let mut px = x + 114.0;
    if profile.online {
        px += draw_pill(
            draw,
            px,
            y + 6.5,
            crate::i18n::tr(fr, "EN LIGNE", "ONLINE"),
            0xFF1D5E36,
            BX_SAFE_GREEN,
        ) + 3.0;
    } else {
        px += draw_pill(
            draw,
            px,
            y + 6.5,
            crate::i18n::tr(fr, "HORS LIGNE", "OFFLINE"),
            0xFF474E5A,
            0xFFD8DEE9,
        ) + 3.0;
    }
    if profile.role == StaffRole::Admin {
        px += draw_pill(draw, px, y + 6.5, "ADMIN", 0xFF6B4808, BX_GOLD) + 3.0;
    } else if profile.role == StaffRole::Moderator {
        px += draw_pill(draw, px, y + 6.5, "MOD", 0xFF5C3E0B, BX_AMBER) + 3.0;
    }
    if profile.is_ignored && px < x + w - 68.0 {
        px += draw_pill(
            draw,
            px,
            y + 6.5,
            crate::i18n::tr(fr, "IGNORÉ", "IGNORED"),
            0xFF7A2424,
            0xFFFFB4B4,
        ) + 3.0;
    }
    if viewer_is_staff && profile.is_frozen && px < x + w - 64.0 {
        px += draw_pill(draw, px, y + 6.5, "GELÉ", 0xFF0E5E73, BX_CYAN) + 3.0;
    }
    if viewer_is_staff && profile.is_muted && px < x + w - 60.0 {
        px += draw_pill(draw, px, y + 6.5, "MUTE", 0xFF7A2424, 0xFFFFB0A8) + 3.0;
    }
    if viewer_is_staff && profile.is_vanished && px < x + w - 58.0 {
        let _ = draw_pill(draw, px, y + 6.5, "VSH", 0xFF254575, BX_TEXT_WHITE);
    }

    // Refresh + Close buttons
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + w - 40.0, y + 5.5, 17.0, 13.0],
        "↻",
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::OpenPlayerProfile {
            target: display_name.to_owned(),
        })),
    );
    draw_bx_close_btn(
        draw,
        buttons,
        mouse,
        [x + w - 19.0, y + 5.5, 13.0, 13.0],
        ButtonAction::CloseModScreen,
    );

    let mut cy = y + 23.0;
    draw_mc_divider(draw, x + 8.0, cy, w - 16.0);
    cy += 4.0;

    // RBAC tab bar: strictly shown only to Staff/Admin
    if viewer_is_staff {
        let tab_w = ((w - 22.0) * 0.5).floor();
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 9.0, cy, tab_w, 16.0],
            crate::i18n::tr(fr, "Social & Profil", "Social & Profile"),
            if st.profile_tab == 0 {
                BxButtonStyle::ActiveTab
            } else {
                BxButtonStyle::Secondary
            },
            false,
            Some(ButtonAction::SelectProfileTab(0)),
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [x + 13.0 + tab_w, cy, tab_w, 16.0],
            if viewer_is_admin {
                crate::i18n::tr(fr, "Staff / Admin", "Staff / Admin")
            } else {
                crate::i18n::tr(fr, "Modération", "Moderation")
            },
            if st.profile_tab == 1 {
                BxButtonStyle::PrimaryGold
            } else {
                BxButtonStyle::Secondary
            },
            false,
            Some(ButtonAction::SelectProfileTab(1)),
        );
        cy += 20.0;
    }

    // Compact Live Info Card (shared across both tabs)
    let info_rect = [x + 9.0, cy, w - 18.0, 34.0];
    draw_mc_stone_card(draw, info_rect, Some(MC_BG_LIGHT), None, None);
    let map_text = if profile.map_label.is_empty() {
        crate::i18n::tr(fr, "Hors ligne", "Offline")
    } else {
        profile.map_label.as_str()
    };
    let isl_text = if profile.island_name.is_empty() {
        crate::i18n::tr(fr, "Aucune île", "No island").to_owned()
    } else {
        format!(
            "{} (T{} · {})",
            truncate_str(&profile.island_name, 16),
            tier_short_code(profile.island_tier.max(1)),
            if profile.island_public {
                crate::i18n::tr(fr, "Publique", "Public")
            } else {
                crate::i18n::tr(fr, "Privée", "Private")
            }
        )
    };
    draw_scaled_text(
        draw,
        &format!("{}: {}", crate::i18n::tr(fr, "Carte", "Map"), map_text),
        [info_rect[0] + 6.0, info_rect[1] + 5.0],
        0.74,
        MC_TEXT_DARK,
        false,
        false,
    );
    draw_scaled_text(
        draw,
        &format!(
            "{}: {}",
            crate::i18n::tr(fr, "Succès", "Achievements"),
            profile.achievements_count
        ),
        [info_rect[0] + info_rect[2] * 0.54, info_rect[1] + 5.0],
        0.74,
        MC_TEXT_SUB,
        false,
        false,
    );
    draw_scaled_text(
        draw,
        &format!("{}: {}", crate::i18n::tr(fr, "Île", "Island"), isl_text),
        [info_rect[0] + 6.0, info_rect[1] + 19.0],
        0.74,
        MC_TEXT_SUB,
        false,
        false,
    );
    if profile.same_coop && !profile.is_self {
        draw_pill(
            draw,
            info_rect[0] + info_rect[2] - 58.0,
            info_rect[1] + 18.0,
            "CO-OP",
            0xFF155E54,
            0xFF4FE0C6,
        );
    } else if profile.pvp_combat_secs > 0 {
        draw_pill(
            draw,
            info_rect[0] + info_rect[2] - 66.0,
            info_rect[1] + 18.0,
            &format!("PVP {}s", profile.pvp_combat_secs),
            0xFF7A2424,
            0xFFFFB0A8,
        );
    }
    cy += 39.0;

    if st.profile_tab == 1 && viewer_is_staff {
        render_staff_tab(
            draw,
            st,
            buttons,
            mouse,
            &profile,
            viewer_is_admin,
            fr,
            x + 9.0,
            cy,
            w - 18.0,
        );
    } else if profile.is_self {
        render_self_social_tab(draw, buttons, mouse, &profile, fr, x + 9.0, cy, w - 18.0);
    } else {
        render_peer_social_tab(draw, st, buttons, mouse, &profile, fr, x + 9.0, cy, w - 18.0);
    }

    // Subtle footer hint
    draw_scaled_text(
        draw,
        crate::i18n::tr(
            fr,
            "Astuce : Shift+clic sur un pseudo dans le chat insère @Pseudo",
            "Tip: Shift+click any username in chat to insert @Name",
        ),
        [x + 10.0, y + h - 13.0],
        0.64,
        MC_TEXT_SUB,
        false,
        false,
    );

    (rect, None)
}

#[allow(clippy::too_many_arguments)]
fn render_self_social_tab(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    profile: &PlayerProfileSnapshot,
    fr: bool,
    ix: f32,
    mut cy: f32,
    iw: f32,
) {
    let col_w = ((iw - 6.0) * 0.5).floor();
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, col_w, 20.0],
        crate::i18n::tr(fr, "Mon Île (B)", "My Island (B)"),
        BxButtonStyle::PrimaryGreen,
        false,
        Some(ButtonAction::Send(UiAction::TeleportHome)),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + col_w + 6.0, cy, col_w, 20.0],
        crate::i18n::tr(fr, "Couleurs (/couleur)", "Colors (/couleur)"),
        BxButtonStyle::PrimaryBlue,
        false,
        Some(ButtonAction::ProfileOpenChatPrefill("/couleur".to_owned())),
    );
    cy += 24.0;
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, col_w, 20.0],
        crate::i18n::tr(fr, "Succès (L)", "Achievements (L)"),
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::OpenAchievements)),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + col_w + 6.0, cy, col_w, 20.0],
        crate::i18n::tr(fr, "Nouveautés (N)", "Patch Notes (N)"),
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::OpenPatchNotes),
    );
    cy += 24.0;
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, col_w, 20.0],
        crate::i18n::tr(fr, "Inviter en Co-op", "Create Co-op Code"),
        BxButtonStyle::PrimaryGold,
        false,
        Some(ButtonAction::Send(UiAction::SocialCoopInvite)),
    );
    let priv_lbl = if profile.island_public {
        crate::i18n::tr(fr, "Île : Publique → Privée", "Island: Public → Private")
    } else {
        crate::i18n::tr(fr, "Île : Privée → Publique", "Island: Private → Public")
    };
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + col_w + 6.0, cy, col_w, 20.0],
        priv_lbl,
        BxButtonStyle::Secondary,
        !profile.viewer_is_island_owner,
        Some(ButtonAction::Send(UiAction::SocialSetIslandPrivacy {
            public: !profile.island_public,
        })),
    );
}

#[allow(clippy::too_many_arguments)]
fn render_peer_social_tab(
    draw: &mut dyn DrawContext,
    st: &ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    profile: &PlayerProfileSnapshot,
    fr: bool,
    ix: f32,
    mut cy: f32,
    iw: f32,
) {
    let col_w = ((iw - 6.0) * 0.5).floor();
    let target = profile.name.clone();
    let offline = !profile.online;

    // Row 1: Whisper + Visit Island
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, col_w, 19.0],
        crate::i18n::tr(fr, "Message privé (/msg)", "Whisper (/msg)"),
        BxButtonStyle::PrimaryBlue,
        offline,
        Some(ButtonAction::ProfileOpenChatPrefill(format!("/msg {target} "))),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + col_w + 6.0, cy, col_w, 19.0],
        crate::i18n::tr(fr, "Visiter l'île (/visit)", "Visit Island (/visit)"),
        BxButtonStyle::PrimaryGreen,
        offline || !profile.island_public || profile.island_name.is_empty(),
        Some(ButtonAction::Send(UiAction::SocialVisitPlayer {
            target: target.clone(),
        })),
    );
    cy += 22.0;

    // Row 2: TPA + TPA Here
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, col_w, 19.0],
        crate::i18n::tr(fr, "Me téléporter (/tpa)", "Teleport To (/tpa)"),
        BxButtonStyle::Secondary,
        offline,
        Some(ButtonAction::Send(UiAction::SocialTpaPlayer {
            target: target.clone(),
            here: false,
        })),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + col_w + 6.0, cy, col_w, 19.0],
        crate::i18n::tr(fr, "Inviter ici (/tpahere)", "Invite Here (/tpahere)"),
        BxButtonStyle::Secondary,
        offline,
        Some(ButtonAction::Send(UiAction::SocialTpaPlayer {
            target: target.clone(),
            here: true,
        })),
    );
    cy += 22.0;

    // Row 3: Trade + Co-op (Invite or Kick member)
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, col_w, 19.0],
        crate::i18n::tr(fr, "Échanger (/trade)", "Trade (/trade)"),
        BxButtonStyle::PrimaryGold,
        offline,
        Some(ButtonAction::Send(UiAction::SocialTradePlayer {
            target: target.clone(),
        })),
    );
    if profile.target_is_my_coop_member {
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ix + col_w + 6.0, cy, col_w, 19.0],
            crate::i18n::tr(fr, "Retirer du Co-op", "Kick from Co-op"),
            BxButtonStyle::DangerRed,
            false,
            Some(ButtonAction::Send(UiAction::SocialCoopKick {
                target: target.clone(),
            })),
        );
    } else {
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ix + col_w + 6.0, cy, col_w, 19.0],
            crate::i18n::tr(fr, "Inviter Co-op (/coop)", "Co-op Invite (/coop)"),
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::Send(UiAction::SocialCoopInvite)),
        );
    }
    cy += 22.0;

    // Row 4: Ignore toggle + Report drawer
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, col_w, 19.0],
        if profile.is_ignored {
            crate::i18n::tr(fr, "Ne plus ignorer", "Unignore Player")
        } else {
            crate::i18n::tr(fr, "Ignorer (/ignore)", "Ignore (/ignore)")
        },
        if profile.is_ignored {
            BxButtonStyle::PrimaryGold
        } else {
            BxButtonStyle::Secondary
        },
        false,
        Some(ButtonAction::Send(UiAction::SocialToggleIgnore {
            target: target.clone(),
        })),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + col_w + 6.0, cy, col_w, 19.0],
        crate::i18n::tr(fr, "Signaler (/report)", "Report (/report)"),
        if st.profile_report_open {
            BxButtonStyle::ActiveTab
        } else {
            BxButtonStyle::DangerRed
        },
        false,
        Some(ButtonAction::ProfileToggleReportDrawer),
    );
    cy += 23.0;

    // Inline 1-click Report Drawer
    if st.profile_report_open {
        let box_r = [ix, cy, iw, 54.0];
        draw_mc_panel_inset(draw, box_r, Some(MC_BG_INSET), None);
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Motif rapide (1 clic) :", "Quick reason (1 click):"),
            [ix + 5.0, cy + 4.0],
            0.70,
            MC_TEXT_DARK,
            false,
            false,
        );
        let reasons: [(&str, &str); 4] = [
            (
                crate::i18n::tr(fr, "Spam / Flood", "Spam / Flood"),
                "Spam ou flood dans le chat",
            ),
            (
                crate::i18n::tr(fr, "Insultes", "Harassment"),
                "Propos irrespectueux ou harcèlement",
            ),
            (
                crate::i18n::tr(fr, "Arnaque / Grief", "Scam / Grief"),
                "Tentative d'arnaque ou grief",
            ),
            (
                crate::i18n::tr(fr, "Triche / Bug", "Cheat / Exploit"),
                "Suspicion de triche ou exploitation de bug",
            ),
        ];
        let chip_w = ((iw - 14.0) * 0.5).floor();
        for (i, &(lbl, full_reason)) in reasons.iter().enumerate() {
            let rx = ix + 5.0 + ((i % 2) as f32) * (chip_w + 4.0);
            let ry = cy + 15.0 + ((i / 2) as f32) * 16.0;
            draw_bx_button(
                draw,
                buttons,
                mouse,
                [rx, ry, chip_w, 14.0],
                lbl,
                BxButtonStyle::Secondary,
                false,
                Some(ButtonAction::Send(UiAction::SocialReportPlayer {
                    target: target.clone(),
                    reason: full_reason.to_owned(),
                })),
            );
        }
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ix + iw - 92.0, cy + 2.0, 88.0, 12.0],
            crate::i18n::tr(fr, "Motif libre ↗", "Custom ↗"),
            BxButtonStyle::PrimaryBlue,
            false,
            Some(ButtonAction::ProfileOpenChatPrefill(format!("/report {target} "))),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_staff_tab(
    draw: &mut dyn DrawContext,
    st: &ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    profile: &PlayerProfileSnapshot,
    viewer_is_admin: bool,
    fr: bool,
    ix: f32,
    mut cy: f32,
    iw: f32,
) {
    let target = profile.name.clone();
    let offline = !profile.online;

    draw_scaled_text(
        draw,
        crate::i18n::tr(fr, "Actions Staff immédiates :", "Instant Staff Actions:"),
        [ix, cy],
        0.72,
        MC_TEXT_DARK,
        false,
        false,
    );
    cy += 11.0;

    // 6-button instant tools row
    let gap = 3.0;
    let bw = ((iw - gap * 5.0) / 6.0).floor();
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix, cy, bw, 17.0],
        "TP",
        BxButtonStyle::PrimaryBlue,
        offline,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::VisitPlayer(
            target.clone(),
        )))),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + (bw + gap), cy, bw, 17.0],
        "Summon",
        BxButtonStyle::PrimaryBlue,
        offline,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::SummonPlayer(
            target.clone(),
        )))),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + 2.0 * (bw + gap), cy, bw, 17.0],
        "Unstuck",
        BxButtonStyle::Secondary,
        offline,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::UnstuckPlayer(
            target.clone(),
        )))),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + 3.0 * (bw + gap), cy, bw, 17.0],
        if profile.is_frozen {
            crate::i18n::tr(fr, "Dégeler", "Unfreeze")
        } else {
            crate::i18n::tr(fr, "Geler", "Freeze")
        },
        if profile.is_frozen {
            BxButtonStyle::PrimaryGreen
        } else {
            BxButtonStyle::PrimaryGold
        },
        offline,
        Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::FreezePlayer {
            target: target.clone(),
            freeze: !profile.is_frozen,
            reason: "Contrôle Staff en jeu".to_owned(),
        }))),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + 4.0 * (bw + gap), cy, bw, 17.0],
        "InvSee",
        BxButtonStyle::Secondary,
        offline,
        Some(ButtonAction::Send(UiAction::Admin(
            AdminUiAction::InspectInventory(target.clone()),
        ))),
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [ix + 5.0 * (bw + gap), cy, bw, 17.0],
        crate::i18n::tr(fr, "Île", "Island"),
        BxButtonStyle::Secondary,
        profile.island_id.is_empty(),
        Some(ButtonAction::ProfileInspectIsland(profile.island_id.clone())),
    );
    cy += 22.0;

    // Quick Sanctions (2-click safety confirmation on destructive actions)
    draw_scaled_text(
        draw,
        crate::i18n::tr(
            fr,
            "Sanctions rapides (2 clics pour confirmer) :",
            "Quick Sanctions (2 clicks to confirm):",
        ),
        [ix, cy],
        0.72,
        MC_TEXT_DARK,
        false,
        false,
    );
    cy += 11.0;

    let pending_key = st.profile_confirm_sanction.as_ref().map(|(k, d, _)| (k.as_str(), *d));
    let mut sanctions: Vec<(&str, &str, Option<u64>, &str)> = vec![
        ("Warn", "warn", None, "Avertissement Staff en jeu"),
        ("Kick", "kick", None, "Expulsion Staff en jeu"),
        ("Mute 15m", "mute", Some(900), "Mute 15 min — Comportement chat"),
        ("Mute 1h", "mute", Some(3600), "Mute 1h — Récidive chat"),
        ("Mute 24h", "mute", Some(86_400), "Mute 24h — Infraction grave"),
    ];
    if viewer_is_admin {
        sanctions.push(("Ban 24h", "ban_account", Some(86_400), "Suspension 24h — Admin"));
        sanctions.push(("Ban 7j", "ban_account", Some(604_800), "Suspension 7j — Admin"));
    }

    let row1_cnt = sanctions.len().min(4);
    let r1w = ((iw - 3.0 * (row1_cnt as f32 - 1.0)) / row1_cnt as f32).floor();
    for (i, &(lbl, kind, dur, reason)) in sanctions.iter().take(row1_cnt).enumerate() {
        let armed = pending_key == Some((kind, dur));
        let txt = if armed {
            crate::i18n::tr(fr, "Confirmer ?", "Confirm?")
        } else {
            lbl
        };
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ix + (i as f32) * (r1w + 3.0), cy, r1w, 17.0],
            txt,
            if armed {
                BxButtonStyle::DangerRed
            } else if kind == "warn" {
                BxButtonStyle::PrimaryGold
            } else {
                BxButtonStyle::Secondary
            },
            profile.is_self,
            Some(ButtonAction::ProfileQuickSanction {
                target: target.clone(),
                kind: kind.to_owned(),
                duration_secs: dur,
                reason: reason.to_owned(),
            }),
        );
    }
    cy += 20.0;

    if sanctions.len() > row1_cnt {
        let rest = &sanctions[row1_cnt..];
        let r2w = ((iw - 3.0 * (rest.len() as f32 - 1.0)) / rest.len() as f32).floor();
        for (i, &(lbl, kind, dur, reason)) in rest.iter().enumerate() {
            let armed = pending_key == Some((kind, dur));
            let txt = if armed {
                crate::i18n::tr(fr, "Confirmer ?", "Confirm?")
            } else {
                lbl
            };
            draw_bx_button(
                draw,
                buttons,
                mouse,
                [ix + (i as f32) * (r2w + 3.0), cy, r2w, 17.0],
                txt,
                if armed {
                    BxButtonStyle::DangerRed
                } else {
                    BxButtonStyle::Secondary
                },
                profile.is_self,
                Some(ButtonAction::ProfileQuickSanction {
                    target: target.clone(),
                    kind: kind.to_owned(),
                    duration_secs: dur,
                    reason: reason.to_owned(),
                }),
            );
        }
        cy += 21.0;
    }

    // Bottom Admin bar: Instant Island Snapshot + Jump to full AdminPanel targeted on this player
    let col_w = ((iw - 6.0) * 0.5).floor();
    if viewer_is_admin {
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ix, cy, col_w, 19.0],
            crate::i18n::tr(fr, "Snapshot Île", "Island Snapshot"),
            BxButtonStyle::PrimaryBlue,
            profile.island_id.is_empty(),
            Some(ButtonAction::Send(UiAction::Admin(
                AdminUiAction::IslandSnapshotById {
                    island_id: profile.island_id.clone(),
                    reason: format!("Snapshot manuel via profil de {target}"),
                },
            ))),
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ix + col_w + 6.0, cy, col_w, 19.0],
            crate::i18n::tr(fr, "Ouvrir Panel Admin ↗", "Open Admin Panel ↗"),
            BxButtonStyle::PrimaryGold,
            false,
            Some(ButtonAction::ProfileOpenAdminTargeted(target)),
        );
    } else {
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [ix, cy, iw, 19.0],
            crate::i18n::tr(fr, "Ouvrir Panel Modération ↗", "Open Moderation Panel ↗"),
            BxButtonStyle::PrimaryGold,
            false,
            Some(ButtonAction::ProfileOpenAdminTargeted(target)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_argb_accepts_valid_hex_and_falls_back_safely() {
        assert_eq!(parse_hex_argb(Some("#FFE066"), 0xFF112233), 0xFFFFE066);
        assert_eq!(parse_hex_argb(Some("55dfff"), 0xFF112233), 0xFF55DFFF);
        assert_eq!(parse_hex_argb(Some("invalid"), 0xFF112233), 0xFF112233);
        assert_eq!(parse_hex_argb(None, 0xFF112233), 0xFF112233);
    }
}
