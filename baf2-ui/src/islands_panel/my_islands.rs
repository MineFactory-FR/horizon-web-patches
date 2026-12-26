//! Tab 1 (`Mes Îles` / `My Islands`): owned islands (`X/3`), Co-op islands (`Y/3`), inline
//! `+ Nouvelle Île` creation drawer, `Rejoindre par code` input, 1-click profile switching,
//! and 2-step safe Reset T1 / Delete lifecycle actions (`ADR-0021`).

use super::{
    IslandInputField, IslandPanelAction, access_mode_colors, draw_amber_banner, draw_badge,
    draw_clipped_button, draw_clipped_confirm_button, draw_icon_picker_grid, draw_island_input,
    draw_section_title, fmt_countdown, rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_SAFE_GREEN, BX_SLIDER_BLUE, BX_TEXT_MUTED, BX_TEXT_WHITE,
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_BG_LIGHT, MC_TEXT_DARK, MC_TEXT_SUB,
    draw_item_id, draw_mc_monitor, draw_mc_stone_card, draw_scaled_text, fmt_commas, truncate_str,
};
use horizon_baf2_proto::{
    IslandAccessMode, IslandHubSnapshot, IslandProfileCard, UiAction, tier_short_code,
};
use mod_api::{ClientHost, DrawContext, Text};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_my_islands_tab(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    hub_opt: Option<&IslandHubSnapshot>,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    inner: [f32; 4],
    clip: [f32; 4],
    scroll: f32,
    fr: bool,
) -> (f32, Option<Vec<Text>>) {
    let x = inner[0];
    let w = inner[2];
    let mut y = inner[1] - scroll;
    let start_y = y;

    let Some(hub) = hub_opt else {
        if rect_visible_in([x, y, w, 16.0], clip) {
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Chargement de vos profils d'îles...", "Loading your island profiles..."),
                [x, y + 4.0],
                0.76,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        return (24.0, None);
    };

    if hub.is_guest {
        draw_amber_banner(
            draw,
            clip,
            [x, y, w, 17.0],
            crate::i18n::tr(
                fr,
                "Invité : 1 île max. Créez un compte gratuit au menu titre pour 3 îles + 3 Co-op.",
                "Guest: 1 island max. Create a free account on the title screen for 3 islands + 3 Co-op.",
            ),
        );
        y += 21.0;
    }

    // 1. Owned Islands Header + `+ Nouvelle Île` CTA
    let can_create = !hub.is_guest && (hub.owned_islands.len() as u8) < hub.owned_max;
    let header_lbl = if fr {
        format!("Mes Îles ({}/{})", hub.owned_islands.len(), hub.owned_max)
    } else {
        format!("My Islands ({}/{})", hub.owned_islands.len(), hub.owned_max)
    };
    draw_section_title(draw, clip, x, y + 3.0, &header_lbl);
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [x + w - 92.0, y, 92.0, 15.0],
        if st.islands_ui.create_open {
            crate::i18n::tr(fr, "Fermer", "Close")
        } else {
            crate::i18n::tr(fr, "+ Nouvelle Île", "+ New Island")
        },
        if st.islands_ui.create_open {
            BxButtonStyle::ActiveTab
        } else {
            BxButtonStyle::PrimaryGold
        },
        !can_create && !st.islands_ui.create_open,
        Some(ButtonAction::IslandPanel(
            IslandPanelAction::ToggleCreateDrawer,
        )),
    );
    y += 19.0;

    // 2. Inline `+ Nouvelle Île` Drawer
    if st.islands_ui.create_open {
        let icon_rows = if w - 16.0 >= 250.0 { 1.0 } else { 2.0 };
        let drawer_h = 104.0 + icon_rows * 21.0;
        let dr = [x, y, w, drawer_h];
        if rect_visible_in(dr, clip) {
            draw_mc_stone_card(draw, dr, Some(0xFFD5D5D5), Some(0xFF4F4F4F), Some(BX_GOLD));
            draw_scaled_text(
                draw,
                crate::i18n::tr(
                    fr,
                    "Nouveau profil d'île (inventaire, quêtes & Core T1 indépendants)",
                    "New island profile (isolated inventory, quests & Core T1)",
                ),
                [dr[0] + 8.0, dr[1] + 5.0],
                0.68,
                MC_TEXT_DARK,
                true,
                false,
            );
            let half = ((w - 22.0) * 0.48).floor();
            draw_island_input(
                draw,
                buttons,
                mouse,
                clip,
                [dr[0] + 8.0, dr[1] + 17.0, half, 16.0],
                IslandInputField::CreateName,
                &st.islands_ui.create_name,
                crate::i18n::tr(fr, "Nom (ex: Usine Nord)...", "Name (e.g. North Hub)..."),
                st.islands_ui.focused == IslandInputField::CreateName,
                st.tick_counter,
            );
            draw_island_input(
                draw,
                buttons,
                mouse,
                clip,
                [dr[0] + 12.0 + half, dr[1] + 17.0, w - 20.0 - half, 16.0],
                IslandInputField::CreateTagline,
                &st.islands_ui.create_tagline,
                crate::i18n::tr(fr, "Devise optionnelle...", "Optional tagline..."),
                st.islands_ui.focused == IslandInputField::CreateTagline,
                st.tick_counter,
            );

            // Access Mode selector row inside creation drawer
            let modes = [
                IslandAccessMode::Private,
                IslandAccessMode::Request,
                IslandAccessMode::Open,
            ];
            let mw = ((w - 24.0) / 3.0).floor();
            for (idx, mode) in modes.iter().enumerate() {
                let sel = st.islands_ui.create_access == *mode;
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [dr[0] + 8.0 + (idx as f32) * (mw + 4.0), dr[1] + 37.0, mw, 15.0],
                    mode.label(fr),
                    if sel {
                        BxButtonStyle::PrimaryBlue
                    } else {
                        BxButtonStyle::Secondary
                    },
                    false,
                    Some(ButtonAction::IslandPanel(
                        IslandPanelAction::SetCreateAccess(*mode),
                    )),
                );
            }

            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Emblème :", "Emblem:"),
                [dr[0] + 8.0, dr[1] + 56.0],
                0.66,
                MC_TEXT_SUB,
                false,
                false,
            );
            let grid_h = draw_icon_picker_grid(
                host,
                draw,
                buttons,
                mouse,
                clip,
                dr[0] + 8.0,
                dr[1] + 66.0,
                w - 16.0,
                &st.islands_ui.create_icon,
                false,
            );
            let btn_y = dr[1] + 72.0 + grid_h;
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [dr[0] + 8.0, btn_y, 108.0, 16.0],
                crate::i18n::tr(fr, "Créer & Rejoindre", "Create & Travel"),
                BxButtonStyle::PrimaryGreen,
                st.islands_ui.create_name.trim().chars().count() < 2,
                Some(ButtonAction::IslandPanel(IslandPanelAction::SubmitCreate)),
            );
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [dr[0] + 120.0, btn_y, 62.0, 16.0],
                crate::i18n::tr(fr, "Annuler", "Cancel"),
                BxButtonStyle::Secondary,
                false,
                Some(ButtonAction::IslandPanel(
                    IslandPanelAction::ToggleCreateDrawer,
                )),
            );
        }
        y += drawer_h + 6.0;
    }

    // 3. Owned Island Profile Cards
    let total_islands = hub.owned_islands.len() + hub.coop_islands.len();
    for card in &hub.owned_islands {
        y += render_island_card(
            host,
            draw,
            buttons,
            mouse,
            clip,
            x,
            y,
            w,
            card,
            total_islands <= 1,
            hub.delete_cooldown_secs,
            fr,
        );
    }

    y += 4.0;

    // 4. Co-op Islands Section + Inline Join By Code Bar
    let coop_hdr = if fr {
        format!("Îles Co-op ({}/{})", hub.coop_islands.len(), hub.coop_max)
    } else {
        format!("Co-op Islands ({}/{})", hub.coop_islands.len(), hub.coop_max)
    };
    draw_section_title(draw, clip, x, y, &coop_hdr);
    y += 12.0;

    // Join by invite code bar (replaces typing `/coop_join <code>` in chat!)
    let can_join_coop = !hub.is_guest && (hub.coop_islands.len() as u8) < hub.coop_max;
    let join_btn_w = 82.0;
    draw_island_input(
        draw,
        buttons,
        mouse,
        clip,
        [x, y, (w - join_btn_w - 4.0).max(90.0), 16.0],
        IslandInputField::JoinCode,
        &st.islands_ui.join_code,
        crate::i18n::tr(fr, "Code d'invitation Co-op...", "Co-op invite code..."),
        st.islands_ui.focused == IslandInputField::JoinCode,
        st.tick_counter,
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [x + w - join_btn_w, y, join_btn_w, 16.0],
        crate::i18n::tr(fr, "Rejoindre", "Join Code"),
        BxButtonStyle::PrimaryBlue,
        !can_join_coop || st.islands_ui.join_code.trim().len() < 4,
        Some(ButtonAction::IslandPanel(
            IslandPanelAction::SubmitJoinCode,
        )),
    );
    y += 20.0;

    if hub.coop_islands.is_empty() {
        if rect_visible_in([x, y, w, 14.0], clip) {
            draw_scaled_text(
                draw,
                crate::i18n::tr(
                    fr,
                    "Aucune île Co-op — entrez un code ci-dessus pour rejoindre un ami.",
                    "No Co-op islands yet — enter an invite code above to join a friend.",
                ),
                [x + 2.0, y + 2.0],
                0.66,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        y += 16.0;
    } else {
        for card in &hub.coop_islands {
            y += render_island_card(
                host,
                draw,
                buttons,
                mouse,
                clip,
                x,
                y,
                w,
                card,
                false,
                hub.delete_cooldown_secs,
                fr,
            );
        }
    }

    (y - start_y + 4.0, None)
}

#[allow(clippy::too_many_arguments)]
fn render_island_card(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    clip: [f32; 4],
    x: f32,
    y: f32,
    w: f32,
    card: &IslandProfileCard,
    is_last_island: bool,
    cooldown_secs: u32,
    fr: bool,
) -> f32 {
    let card_h = 50.0;
    let cr = [x, y, w, card_h];
    if !rect_visible_in(cr, clip) {
        return card_h + 5.0;
    }

    if card.is_active {
        draw_mc_monitor(draw, cr, Some(BX_SAFE_GREEN));
    } else {
        draw_mc_stone_card(
            draw,
            cr,
            Some(MC_BG_LIGHT),
            Some(0xFF5A5A5A),
            Some(if card.is_owner { BX_GOLD } else { BX_SLIDER_BLUE }),
        );
    }

    let text_primary = if card.is_active {
        BX_TEXT_WHITE
    } else {
        MC_TEXT_DARK
    };
    let text_sub = if card.is_active {
        BX_TEXT_MUTED
    } else {
        MC_TEXT_SUB
    };

    draw_item_id(host, draw, &card.icon_item, [cr[0] + 7.0, cr[1] + 6.0], 18.0);

    // Primary right action button (`Activer & Aller` or `Aller (/home)`)
    let main_btn_w = if card.is_active { 66.0 } else { 86.0 };
    let title_max = (((w - 36.0 - main_btn_w).max(40.0)) / 4.4).floor() as usize;
    draw_scaled_text(
        draw,
        &truncate_str(&card.name, title_max),
        [cr[0] + 29.0, cr[1] + 5.5],
        0.82,
        text_primary,
        card.is_active,
        card.is_active,
    );

    let sub_line = if !card.tagline.is_empty() {
        card.tagline.clone()
    } else if !card.is_owner {
        format!(
            "{} {}",
            crate::i18n::tr(fr, "Propriétaire :", "Owner:"),
            card.owner_name
        )
    } else {
        format!(
            "{} {} · {} {} · {} E",
            card.member_count,
            if card.member_count <= 1 {
                crate::i18n::tr(fr, "membre", "member")
            } else {
                crate::i18n::tr(fr, "membres", "members")
            },
            card.machines,
            crate::i18n::tr(fr, "mach.", "mach."),
            fmt_commas(card.power as u64)
        )
    };
    let sub_max = (((w - 36.0 - main_btn_w).max(40.0)) / 3.8).floor() as usize;
    draw_scaled_text(
        draw,
        &truncate_str(&sub_line, sub_max),
        [cr[0] + 29.0, cr[1] + 16.5],
        0.64,
        text_sub,
        false,
        card.is_active,
    );

    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [cr[0] + cr[2] - main_btn_w - 5.0, cr[1] + 5.0, main_btn_w, 16.0],
        if card.is_active {
            crate::i18n::tr(fr, "Aller", "Go Home")
        } else {
            crate::i18n::tr(fr, "Activer & Aller", "Switch & Go")
        },
        if card.is_active {
            BxButtonStyle::PrimaryGreen
        } else {
            BxButtonStyle::PrimaryBlue
        },
        false,
        Some(ButtonAction::Send(if card.is_active {
            UiAction::TeleportHome
        } else {
            UiAction::SwitchIslandById {
                island_id: card.island_id.clone(),
            }
        })),
    );

    // Bottom row: Status + Tier + Access badges (left) & Lifecycle buttons (right)
    let mut bx = cr[0] + 7.0;
    let by = cr[1] + 33.0;
    if card.is_active {
        bx += draw_badge(
            draw,
            bx,
            by,
            crate::i18n::tr(fr, "ACTIF", "ACTIVE"),
            0xFF163D24,
            BX_SAFE_GREEN,
        ) + 3.0;
    } else if card.loaded {
        bx += draw_badge(
            draw,
            bx,
            by,
            crate::i18n::tr(fr, "EN LIGNE", "ONLINE"),
            0xFF1A3A5C,
            BX_CYAN,
        ) + 3.0;
    } else {
        bx += draw_badge(
            draw,
            bx,
            by,
            crate::i18n::tr(fr, "PAUSE", "PAUSED"),
            0xFF282E3E,
            BX_TEXT_MUTED,
        ) + 3.0;
    }
    bx += draw_badge(
        draw,
        bx,
        by,
        &format!("T{}", tier_short_code(card.core_tier)),
        0xFF3E2D0F,
        BX_GOLD,
    ) + 3.0;
    let (acc_bg, acc_fg) = access_mode_colors(card.access_mode);
    let _ = draw_badge(draw, bx, by, card.access_mode.label(fr), acc_bg, acc_fg);

    // Right bottom lifecycle buttons
    let mut rx = cr[0] + cr[2] - 5.0;
    let ry = cr[1] + 30.0;

    if card.is_owner {
        if card.member_count > 1 {
            // Protected Co-op island: direct user to Tab 2 to transfer ownership
            let lbl = crate::i18n::tr(fr, "Co-op → Équipe", "Co-op → Team");
            let bw = 74.0;
            rx -= bw;
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [rx, ry, bw, 15.0],
                lbl,
                BxButtonStyle::Secondary,
                false,
                Some(ButtonAction::IslandPanel(IslandPanelAction::SelectTab(2))),
            );
        } else if is_last_island {
            let cd_blocked = cooldown_secs > 0;
            let lbl = if cd_blocked {
                format!("Reset ({})", fmt_countdown(u64::from(cooldown_secs)))
            } else {
                crate::i18n::tr(fr, "Reset T1", "Reset T1").to_owned()
            };
            let bw = if cd_blocked { 72.0 } else { 58.0 };
            rx -= bw;
            draw_clipped_confirm_button(
                draw,
                buttons,
                mouse,
                clip,
                [rx, ry, bw, 15.0],
                &lbl,
                BxButtonStyle::DangerRed,
                cd_blocked,
                if fr {
                    format!("Réinitialiser '{}' au Tier 1 ?", card.name)
                } else {
                    format!("Reset '{}' back to Tier 1?", card.name)
                },
                UiAction::ResetIsland {
                    island_id: card.island_id.clone(),
                },
            );
        } else {
            let cd_blocked = cooldown_secs > 0;
            let lbl = if cd_blocked {
                format!("Suppr. ({})", fmt_countdown(u64::from(cooldown_secs)))
            } else {
                crate::i18n::tr(fr, "Supprimer", "Delete").to_owned()
            };
            let bw = if cd_blocked { 74.0 } else { 58.0 };
            rx -= bw;
            draw_clipped_confirm_button(
                draw,
                buttons,
                mouse,
                clip,
                [rx, ry, bw, 15.0],
                &lbl,
                BxButtonStyle::DangerRed,
                cd_blocked,
                if fr {
                    format!("Supprimer définitivement '{}' ?", card.name)
                } else {
                    format!("Permanently delete '{}'?", card.name)
                },
                UiAction::DeleteIsland {
                    island_id: card.island_id.clone(),
                },
            );
        }
    } else {
        let bw = 58.0;
        rx -= bw;
        draw_clipped_confirm_button(
            draw,
            buttons,
            mouse,
            clip,
            [rx, ry, bw, 15.0],
            crate::i18n::tr(fr, "Quitter", "Leave"),
            BxButtonStyle::DangerRed,
            false,
            if fr {
                format!("Quitter l'île Co-op '{}' ?", card.name)
            } else {
                format!("Leave Co-op island '{}'?", card.name)
            },
            UiAction::LeaveCoopIsland {
                island_id: card.island_id.clone(),
            },
        );
    }

    let _ = (BX_AMBER, rx);
    card_h + 5.0
}
