//! Tab 3 (`Voyages` / `Travel`): 3 illustrated destination cards (My Island, Community Hub,
//! The Wilds with live 3h countdown), searchable Online Players directory (anti-vanish `DA-16`),
//! and owner-deduplicated Top-10 Islands Leaderboard with direct/request visit buttons (`ADR-0021`).

use super::{
    IslandInputField, access_mode_colors, clip_hit_rect, draw_badge, draw_clipped_button,
    draw_island_input, draw_section_title, find_active_card, fmt_countdown, rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_SAFE_GREEN, BX_SLIDER_BLUE, BX_TEXT_MUTED, BX_TEXT_WHITE,
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_BG_LIGHT, MC_MONITOR_BORDER,
    MC_MONITOR_CARD, MC_TEXT_DARK, MC_TEXT_SUB, draw_item_id, draw_mc_stone_card,
    draw_rect_outline, draw_scaled_text, point_in, truncate_str,
};
use horizon_baf2_proto::{
    DEFAULT_ISLAND_ICON_ITEM, IslandAccessMode, IslandHubSnapshot, UiAction, tier_short_code,
};
use mod_api::{ClientHost, DrawContext, Text};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_travel_tab(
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

    // 1. Three Illustrated Destination Cards
    draw_section_title(
        draw,
        clip,
        x,
        y,
        crate::i18n::tr(fr, "Destinations", "Destinations"),
    );
    y += 11.0;

    let gap = 4.0;
    let cw = ((w - gap * 2.0) / 3.0).floor();
    let ch = 50.0;
    let eff_mouse = if point_in(mouse, clip) {
        mouse
    } else {
        [-9999.0, -9999.0]
    };
    let active_card = hub_opt.and_then(find_active_card);
    let my_icon = active_card
        .map(|c| c.icon_item.as_str())
        .unwrap_or(DEFAULT_ISLAND_ICON_ITEM);
    let hub_cnt = hub_opt.map(|h| h.hub_players_count).unwrap_or(0);
    let wilds_cnt = hub_opt.map(|h| h.wilds_players_count).unwrap_or(0);
    let wilds_cd = hub_opt
        .map(|h| fmt_countdown(h.wilds_regen_secs))
        .unwrap_or_else(|| "—".to_owned());

    let dests: [(&str, &str, String, String, u32, UiAction); 3] = [
        (
            my_icon,
            crate::i18n::tr(fr, "Mon Île", "My Island"),
            format!("T{}", tier_short_code(st.hud.core_tier)),
            crate::i18n::tr(fr, "Votre base (/home)", "Your base (/home)").to_owned(),
            BX_SAFE_GREEN,
            UiAction::TeleportHome,
        ),
        (
            "minecraft:beacon",
            crate::i18n::tr(fr, "Hub", "Hub"),
            format!(
                "{} {}",
                hub_cnt,
                crate::i18n::tr(fr, "en ligne", "online")
            ),
            crate::i18n::tr(fr, "Podium & Trade", "Podium & Trade").to_owned(),
            BX_SLIDER_BLUE,
            UiAction::TeleportHub,
        ),
        (
            "baf2:comet_shard",
            crate::i18n::tr(fr, "Le Wild", "The Wilds"),
            format!(
                "{} · {}",
                wilds_cnt,
                wilds_cd
            ),
            crate::i18n::tr(fr, "Récolte & PvP avancé", "Harvest & late PvP").to_owned(),
            BX_GOLD,
            UiAction::TeleportWilds { biome: 0 },
        ),
    ];

    for (idx, (icon, title, stat, sub, accent, act)) in dests.into_iter().enumerate() {
        let cr = [
            x + (idx as f32) * (cw + gap),
            y,
            if idx == 2 {
                (w - (cw + gap) * 2.0).max(50.0)
            } else {
                cw
            },
            ch,
        ];
        if rect_visible_in(cr, clip) {
            let hov = point_in(eff_mouse, cr);
            draw.fill(cr, if hov { 0xFF1F273B } else { MC_MONITOR_CARD });
            draw_rect_outline(draw, cr, 1.0, if hov { accent } else { MC_MONITOR_BORDER });
            draw.fill([cr[0] + 1.0, cr[1] + 1.0, cr[2] - 2.0, 2.0], accent);
            draw_item_id(host, draw, icon, [cr[0] + 5.0, cr[1] + 7.0], 16.0);
            draw_scaled_text(
                draw,
                title,
                [cr[0] + 24.0, cr[1] + 7.5],
                0.76,
                BX_TEXT_WHITE,
                true,
                true,
            );
            draw_scaled_text(
                draw,
                &truncate_str(&stat, ((cr[2] - 28.0) / 3.8).max(6.0) as usize),
                [cr[0] + 24.0, cr[1] + 18.0],
                0.62,
                accent,
                true,
                true,
            );
            draw_scaled_text(
                draw,
                &truncate_str(&sub, ((cr[2] - 10.0) / 3.6).max(8.0) as usize),
                [cr[0] + 5.0, cr[1] + 30.0],
                0.60,
                BX_TEXT_MUTED,
                false,
                true,
            );
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Voyager →", "Travel →"),
                [cr[0] + 5.0, cr[1] + 40.5],
                0.60,
                BX_CYAN,
                false,
                true,
            );
            if let Some(hr) = clip_hit_rect(cr, clip) {
                buttons.push(HitButton {
                    rect: hr,
                    kind: ButtonAction::Send(act),
                });
            }
        }
    }
    y += ch + 8.0;

    let Some(hub) = hub_opt else {
        if rect_visible_in([x, y, w, 14.0], clip) {
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Chargement des joueurs et du classement...", "Loading players & leaderboard..."),
                [x, y + 2.0],
                0.70,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        return (y - start_y + 20.0, None);
    };

    // 2. Searchable Online Players Directory (anti-vanish `DA-16`)
    let online_hdr = if fr {
        format!("Joueurs en ligne ({})", hub.online_players.len())
    } else {
        format!("Online Players ({})", hub.online_players.len())
    };
    draw_section_title(draw, clip, x, y + 2.0, &online_hdr);
    let search_w = (w * 0.48).clamp(96.0, 156.0).floor();
    draw_island_input(
        draw,
        buttons,
        mouse,
        clip,
        [x + w - search_w, y - 2.0, search_w, 15.0],
        IslandInputField::PlayerSearch,
        &st.islands_ui.player_search,
        crate::i18n::tr(fr, "Filtrer un joueur...", "Filter player..."),
        st.islands_ui.focused == IslandInputField::PlayerSearch,
        st.tick_counter,
    );
    y += 17.0;

    let needle = st.islands_ui.player_search.trim().to_ascii_lowercase();
    let mut matched_players = 0usize;
    for p in &hub.online_players {
        if !needle.is_empty()
            && !p.name.to_ascii_lowercase().contains(&needle)
            && !p.island_name.to_ascii_lowercase().contains(&needle)
        {
            continue;
        }
        matched_players += 1;
        let pr = [x, y, w, 22.0];
        if rect_visible_in(pr, clip) {
            draw_mc_stone_card(
                draw,
                pr,
                Some(MC_BG_LIGHT),
                Some(0xFF5A5A5A),
                Some(if p.is_self { BX_SAFE_GREEN } else { BX_SLIDER_BLUE }),
            );
            draw_scaled_text(
                draw,
                &truncate_str(&p.name, 15),
                [pr[0] + 7.0, pr[1] + 7.0],
                0.74,
                MC_TEXT_DARK,
                p.is_self,
                false,
            );
            let mut bx = pr[0] + 11.0 + crate::scaled_text_width(draw, &truncate_str(&p.name, 15), 0.74, p.is_self);
            let mut rx = pr[0] + pr[2] - 4.0;
            if !p.is_self {
                rx -= 38.0;
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [rx, pr[1] + 3.5, 38.0, 15.0],
                    crate::i18n::tr(fr, "Profil", "Info"),
                    BxButtonStyle::Secondary,
                    false,
                    Some(ButtonAction::Send(UiAction::OpenPlayerProfile {
                        target: p.name.clone(),
                    })),
                );
                rx -= 34.0;
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [rx, pr[1] + 3.5, 31.0, 15.0],
                    "TPA",
                    BxButtonStyle::PrimaryBlue,
                    false,
                    Some(ButtonAction::Send(UiAction::SocialTpaPlayer {
                        target: p.name.clone(),
                        here: false,
                    })),
                );
                let can_visit = p.island_loaded
                    && !p.island_id.is_empty()
                    && p.access_mode != IslandAccessMode::Private;
                let v_lbl = if p.access_mode == IslandAccessMode::Open {
                    crate::i18n::tr(fr, "Visiter", "Visit")
                } else {
                    crate::i18n::tr(fr, "Demander", "Ask")
                };
                rx -= 52.0;
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [rx, pr[1] + 3.5, 49.0, 15.0],
                    v_lbl,
                    if p.access_mode == IslandAccessMode::Open {
                        BxButtonStyle::PrimaryGreen
                    } else {
                        BxButtonStyle::Secondary
                    },
                    !can_visit,
                    Some(ButtonAction::Send(UiAction::VisitIslandById {
                        island_id: p.island_id.clone(),
                    })),
                );
            } else {
                rx -= 36.0;
                draw_badge(
                    draw,
                    rx,
                    pr[1] + 6.0,
                    crate::i18n::tr(fr, "VOUS", "YOU"),
                    0xFF163D24,
                    BX_SAFE_GREEN,
                );
            }
            if bx + 28.0 < rx {
                bx += draw_badge(draw, bx, pr[1] + 6.0, &p.map_label, 0xFF1F273B, BX_CYAN) + 3.0;
            }
            if bx + 24.0 < rx {
                draw_badge(
                    draw,
                    bx,
                    pr[1] + 6.0,
                    &format!("T{}", tier_short_code(p.island_tier)),
                    0xFF3E2D0F,
                    BX_GOLD,
                );
            }
        }
        y += 24.0;
    }
    if matched_players == 0 {
        if rect_visible_in([x, y, w, 14.0], clip) {
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Aucun joueur correspondant.", "No matching players."),
                [x + 2.0, y + 2.0],
                0.66,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        y += 16.0;
    }

    // 3. Top-10 Islands Leaderboard (1 best owned island per owner)
    y += 5.0;
    draw_section_title(
        draw,
        clip,
        x,
        y,
        crate::i18n::tr(
            fr,
            "Top-10 des Îles (1 meilleure île par joueur)",
            "Top-10 Islands (1 best island per owner)",
        ),
    );
    y += 12.0;

    if hub.leaderboard.is_empty() {
        if rect_visible_in([x, y, w, 14.0], clip) {
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Classement en cours d'initialisation.", "Leaderboard initializing."),
                [x + 2.0, y + 2.0],
                0.66,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        y += 16.0;
    } else {
        for entry in &hub.leaderboard {
            let lr = [x, y, w, 24.0];
            if rect_visible_in(lr, clip) {
                draw.fill(lr, MC_MONITOR_CARD);
                draw_rect_outline(
                    draw,
                    lr,
                    1.0,
                    if entry.rank == 1 {
                        BX_GOLD
                    } else {
                        MC_MONITOR_BORDER
                    },
                );
                let rank_col = match entry.rank {
                    1 => BX_GOLD,
                    2 => 0xFFE2E8F0,
                    3 => BX_AMBER,
                    _ => BX_TEXT_MUTED,
                };
                draw_scaled_text(
                    draw,
                    &format!("#{}", entry.rank),
                    [lr[0] + 5.0, lr[1] + 8.0],
                    0.74,
                    rank_col,
                    entry.rank <= 3,
                    true,
                );
                draw_item_id(host, draw, &entry.icon_item, [lr[0] + 22.0, lr[1] + 4.0], 15.0);

                let btn_w = 58.0;
                let info_max = (((w - 110.0).max(30.0)) / 4.0).floor() as usize;
                draw_scaled_text(
                    draw,
                    &truncate_str(&entry.name, info_max),
                    [lr[0] + 41.0, lr[1] + 4.0],
                    0.72,
                    BX_TEXT_WHITE,
                    true,
                    true,
                );
                let meta = format!(
                    "{} · T{} · Forge {}",
                    entry.owner_name,
                    tier_short_code(entry.core_tier),
                    entry.star_forge_deliveries
                );
                draw_scaled_text(
                    draw,
                    &truncate_str(&meta, info_max + 6),
                    [lr[0] + 41.0, lr[1] + 13.5],
                    0.60,
                    BX_TEXT_MUTED,
                    false,
                    true,
                );

                let (acc_bg, acc_fg) = access_mode_colors(entry.access_mode);
                if entry.is_own_island {
                    draw_clipped_button(
                        draw,
                        buttons,
                        mouse,
                        clip,
                        [lr[0] + lr[2] - btn_w - 4.0, lr[1] + 4.5, btn_w, 15.0],
                        crate::i18n::tr(fr, "Aller", "Go"),
                        BxButtonStyle::PrimaryGreen,
                        false,
                        Some(ButtonAction::Send(UiAction::SwitchIslandById {
                            island_id: entry.island_id.clone(),
                        })),
                    );
                } else if entry.online_visitable && entry.access_mode == IslandAccessMode::Open {
                    draw_clipped_button(
                        draw,
                        buttons,
                        mouse,
                        clip,
                        [lr[0] + lr[2] - btn_w - 4.0, lr[1] + 4.5, btn_w, 15.0],
                        crate::i18n::tr(fr, "Visiter", "Visit"),
                        BxButtonStyle::PrimaryGreen,
                        false,
                        Some(ButtonAction::Send(UiAction::VisitIslandById {
                            island_id: entry.island_id.clone(),
                        })),
                    );
                } else if entry.online_visitable && entry.access_mode == IslandAccessMode::Request {
                    draw_clipped_button(
                        draw,
                        buttons,
                        mouse,
                        clip,
                        [lr[0] + lr[2] - btn_w - 4.0, lr[1] + 4.5, btn_w, 15.0],
                        crate::i18n::tr(fr, "Demander", "Request"),
                        BxButtonStyle::PrimaryBlue,
                        false,
                        Some(ButtonAction::Send(UiAction::VisitIslandById {
                            island_id: entry.island_id.clone(),
                        })),
                    );
                } else {
                    let lbl = if entry.access_mode == IslandAccessMode::Private {
                        crate::i18n::tr(fr, "Privée", "Private")
                    } else {
                        crate::i18n::tr(fr, "Hors ligne", "Offline")
                    };
                    draw_badge(
                        draw,
                        lr[0] + lr[2] - 48.0,
                        lr[1] + 7.0,
                        lbl,
                        if entry.access_mode == IslandAccessMode::Private {
                            acc_bg
                        } else {
                            0xFF282E3E
                        },
                        if entry.access_mode == IslandAccessMode::Private {
                            acc_fg
                        } else {
                            BX_TEXT_MUTED
                        },
                    );
                }
            }
            y += 27.0;
        }
    }

    (y - start_y + 4.0, None)
}
