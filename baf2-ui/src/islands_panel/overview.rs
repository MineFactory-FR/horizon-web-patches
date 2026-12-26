//! Tab 0 (`Mon Île` / `My Island`): active island identity monitor, inline owner identity editor,
//! 3 live telemetry cards (Power, Factory, Forge & Quests), quick travel express, and contextual
//! Recovery Chest / Guest banners (`ADR-0021`).

use super::{
    IslandInputField, IslandPanelAction, access_mode_colors, clip_hit_rect, draw_amber_banner,
    draw_badge, draw_clipped_button, draw_icon_picker_grid, draw_island_input, draw_section_title,
    find_active_card, fmt_countdown, rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_DRAIN_ORANGE, BX_GOLD, BX_SAFE_GREEN, BX_SLIDER_BLUE, BX_SURPLUS_GREEN,
    BX_TEXT_MUTED, BX_TEXT_WHITE, ButtonAction, BxButtonStyle, ClientUiState, HitButton,
    MC_MONITOR_BORDER, MC_MONITOR_CARD, MC_TEXT_DARK, MC_TEXT_SUB, draw_bx_bar, draw_item_id,
    draw_mc_monitor, draw_mc_stone_card, draw_rect_outline, draw_scaled_text, fmt_commas, point_in,
    truncate_str,
};
use horizon_baf2_proto::{
    DEFAULT_ISLAND_ICON_ITEM, IslandHubSnapshot, UiAction, tier_short_code,
};
use mod_api::{ClientHost, DrawContext, Text};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_overview_tab(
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

    // 1. Contextual Recovery Chest 1-click claim banner (highest priority so nothing is ever lost)
    let recovery_batches = hub_opt
        .map(|h| h.unclaimed_recovery_batches)
        .unwrap_or(u32::from(st.hud.unclaimed_recovery_batches));
    if recovery_batches > 0 {
        let rr = [x, y, w, 20.0];
        if rect_visible_in(rr, clip) {
            draw.fill(rr, 0xFF1F361C);
            draw_rect_outline(draw, rr, 1.0, BX_SAFE_GREEN);
            draw.fill([rr[0] + 1.0, rr[1] + 1.0, 2.5, rr[3] - 2.0], BX_SAFE_GREEN);
            let msg = if fr {
                format!("Coffre de récupération : {recovery_batches} lot(s) prêt(s)")
            } else {
                format!("Recovery Chest: {recovery_batches} batch(es) ready")
            };
            let max_ch = (((w - 88.0).max(30.0)) / 4.0).floor() as usize;
            draw_scaled_text(
                draw,
                &truncate_str(&msg, max_ch),
                [rr[0] + 7.0, rr[1] + 6.5],
                0.68,
                0xFFE4FFE4,
                true,
                true,
            );
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [rr[0] + rr[2] - 74.0, rr[1] + 2.5, 70.0, 15.0],
                crate::i18n::tr(fr, "Récupérer", "Claim All"),
                BxButtonStyle::PrimaryGreen,
                false,
                Some(ButtonAction::Send(UiAction::ClaimRecoveryChest)),
            );
        }
        y += 24.0;
    }

    // 2. Soft Guest prompt (zero pop-up annoyance, clear 0% P2W free-account benefit)
    if st.hud.is_guest {
        draw_amber_banner(
            draw,
            clip,
            [x, y, w, 17.0],
            crate::i18n::tr(
                fr,
                "Mode Invité (1 île) — Créez un compte gratuit au menu titre pour débloquer 3 îles + 3 Co-op.",
                "Guest mode (1 island) — Create a free account on the title screen to unlock 3 islands + 3 Co-op.",
            ),
        );
        y += 21.0;
    }

    // 3. Recessed Dark Identity Monitor (`#141824`)
    let active_card = hub_opt.and_then(find_active_card);
    let active_id = active_card
        .map(|c| c.island_id.clone())
        .unwrap_or_else(|| st.hud.active_island_id.clone());
    let active_name = active_card
        .map(|c| c.name.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            (!st.hud.active_island_name.is_empty()).then_some(st.hud.active_island_name.clone())
        })
        .unwrap_or_else(|| crate::i18n::tr(fr, "Mon Île", "My Island").to_owned());
    let active_icon = active_card
        .map(|c| c.icon_item.clone())
        .unwrap_or_else(|| DEFAULT_ISLAND_ICON_ITEM.to_owned());
    let active_tagline = active_card
        .map(|c| c.tagline.clone())
        .unwrap_or_default();
    let is_owner = active_card.map(|c| c.is_owner).unwrap_or(true);
    let access_mode = active_card
        .map(|c| c.access_mode)
        .unwrap_or(horizon_baf2_proto::IslandAccessMode::Request);
    let member_count = active_card.map(|c| c.member_count).unwrap_or(1);

    let mon_h = 54.0;
    let mon = [x, y, w, mon_h];
    if rect_visible_in(mon, clip) {
        draw_mc_monitor(draw, mon, Some(BX_GOLD));
        draw_item_id(host, draw, &active_icon, [mon[0] + 8.0, mon[1] + 8.0], 22.0);

        let edit_btn_w = if is_owner && !active_id.is_empty() {
            64.0
        } else {
            0.0
        };
        let title_max = (((w - 42.0 - edit_btn_w).max(40.0)) / 4.7).floor() as usize;
        draw_scaled_text(
            draw,
            &truncate_str(&active_name, title_max),
            [mon[0] + 35.0, mon[1] + 7.0],
            0.88,
            BX_TEXT_WHITE,
            true,
            true,
        );

        let tag_display = if !active_tagline.is_empty() {
            active_tagline.clone()
        } else if is_owner {
            crate::i18n::tr(
                fr,
                "Ajoutez une devise ou un emblème avec ✎ Modifier.",
                "Add a tagline or custom emblem with ✎ Edit.",
            )
            .to_owned()
        } else {
            format!(
                "{} {}",
                crate::i18n::tr(fr, "Île Co-op de", "Co-op island of"),
                active_card
                    .map(|c| c.owner_name.as_str())
                    .unwrap_or("—")
            )
        };
        let tag_max = (((w - 42.0 - edit_btn_w).max(40.0)) / 3.9).floor() as usize;
        draw_scaled_text(
            draw,
            &truncate_str(&tag_display, tag_max),
            [mon[0] + 35.0, mon[1] + 18.5],
            0.66,
            BX_TEXT_MUTED,
            false,
            true,
        );

        if is_owner && !active_id.is_empty() {
            let is_editing_this =
                st.islands_ui.edit_open && st.islands_ui.edit_island_id == active_id;
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [mon[0] + mon[2] - 66.0, mon[1] + 7.0, 60.0, 15.0],
                if is_editing_this {
                    crate::i18n::tr(fr, "Fermer", "Close")
                } else {
                    crate::i18n::tr(fr, "✎ Modifier", "✎ Edit")
                },
                if is_editing_this {
                    BxButtonStyle::ActiveTab
                } else {
                    BxButtonStyle::Secondary
                },
                false,
                Some(ButtonAction::IslandPanel(if is_editing_this {
                    IslandPanelAction::CloseEditDrawer
                } else {
                    IslandPanelAction::OpenEditDrawer {
                        island_id: active_id.clone(),
                        name: active_name.clone(),
                        icon_item: active_icon.clone(),
                        tagline: active_tagline.clone(),
                    }
                })),
            );
        }

        // Bottom badges strip inside Identity Monitor: Core Tier, Size, Access Mode, Members
        let mut bx = mon[0] + 8.0;
        let by = mon[1] + 36.0;
        let tier_txt = format!(
            "T{} · {}×{}",
            tier_short_code(st.hud.core_tier),
            st.hud.island_size,
            st.hud.island_size
        );
        bx += draw_badge(draw, bx, by, &tier_txt, 0xFF3E2D0F, BX_GOLD) + 4.0;
        let (acc_bg, acc_fg) = access_mode_colors(access_mode);
        bx += draw_badge(draw, bx, by, access_mode.label(fr), acc_bg, acc_fg) + 4.0;
        let mem_txt = format!(
            "{} {}",
            member_count,
            if member_count <= 1 {
                crate::i18n::tr(fr, "membre", "member")
            } else {
                crate::i18n::tr(fr, "membres", "members")
            }
        );
        bx += draw_badge(draw, bx, by, &mem_txt, 0xFF1F273B, BX_TEXT_WHITE) + 4.0;
        let map_lbl = match st.hud.current_map.as_str() {
            "hub" => "Hub",
            "wilds" => "Wilds",
            "admin_lab" => "Admin Lab",
            _ => crate::i18n::tr(fr, "Sur l'île", "On Island"),
        };
        if bx + 44.0 < mon[0] + mon[2] - 4.0 {
            draw_badge(draw, bx, by, map_lbl, 0xFF163D24, BX_SAFE_GREEN);
        }
    }
    y += mon_h + 6.0;

    // 4. Optional Inline Owner Edit Identity Drawer
    if st.islands_ui.edit_open && is_owner && st.islands_ui.edit_island_id == active_id {
        let icon_rows = if w - 16.0 >= 250.0 { 1.0 } else { 2.0 };
        let drawer_h = 84.0 + icon_rows * 21.0;
        let dr = [x, y, w, drawer_h];
        if rect_visible_in(dr, clip) {
            draw_mc_stone_card(draw, dr, Some(0xFFD5D5D5), Some(0xFF4F4F4F), Some(BX_GOLD));
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Identité de l'île", "Island Identity"),
                [dr[0] + 8.0, dr[1] + 5.0],
                0.74,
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
                IslandInputField::EditName,
                &st.islands_ui.edit_name,
                crate::i18n::tr(fr, "Nom de l'île...", "Island name..."),
                st.islands_ui.focused == IslandInputField::EditName,
                st.tick_counter,
            );
            draw_island_input(
                draw,
                buttons,
                mouse,
                clip,
                [dr[0] + 12.0 + half, dr[1] + 17.0, w - 20.0 - half, 16.0],
                IslandInputField::EditTagline,
                &st.islands_ui.edit_tagline,
                crate::i18n::tr(fr, "Devise (<= 64 car.)...", "Tagline (<= 64 chars)..."),
                st.islands_ui.focused == IslandInputField::EditTagline,
                st.tick_counter,
            );
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "Emblème :", "Emblem:"),
                [dr[0] + 8.0, dr[1] + 37.0],
                0.68,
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
                dr[1] + 47.0,
                w - 16.0,
                &st.islands_ui.edit_icon,
                true,
            );
            let btn_y = dr[1] + 53.0 + grid_h;
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [dr[0] + 8.0, btn_y, 92.0, 16.0],
                crate::i18n::tr(fr, "Enregistrer", "Save Changes"),
                BxButtonStyle::PrimaryGreen,
                st.islands_ui.edit_name.trim().chars().count() < 2,
                Some(ButtonAction::IslandPanel(IslandPanelAction::SubmitEditMeta)),
            );
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [dr[0] + 104.0, btn_y, 62.0, 16.0],
                crate::i18n::tr(fr, "Annuler", "Cancel"),
                BxButtonStyle::Secondary,
                false,
                Some(ButtonAction::IslandPanel(IslandPanelAction::CloseEditDrawer)),
            );
        }
        y += drawer_h + 6.0;
    }

    // 5. Three Live Telemetry Cards (Power · Factory · Forge & Quests)
    draw_section_title(
        draw,
        clip,
        x,
        y,
        crate::i18n::tr(fr, "Télémétrie en direct", "Live Telemetry"),
    );
    y += 11.0;

    let card_gap = 4.0;
    let card_w = ((w - card_gap * 2.0) / 3.0).floor();
    let card_h = 54.0;
    let eff_mouse = if point_in(mouse, clip) {
        mouse
    } else {
        [-9999.0, -9999.0]
    };

    // Card 1: Power (clickable -> OpenIslandPower)
    let c1 = [x, y, card_w, card_h];
    if rect_visible_in(c1, clip) {
        let hov = point_in(eff_mouse, c1);
        draw.fill(c1, if hov { 0xFF1D2436 } else { MC_MONITOR_CARD });
        draw_rect_outline(draw, c1, 1.0, if hov { BX_GOLD } else { MC_MONITOR_BORDER });
        draw.fill([c1[0] + 1.0, c1[1] + 1.0, c1[2] - 2.0, 2.0], BX_GOLD);
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "ÉNERGIE", "POWER"),
            [c1[0] + 5.0, c1[1] + 6.0],
            0.66,
            BX_GOLD,
            true,
            true,
        );
        let pct = if st.hud.island_power_cap > 0.0 {
            (st.hud.island_power / st.hud.island_power_cap).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        draw_bx_bar(draw, [c1[0] + 5.0, c1[1] + 17.0, c1[2] - 10.0, 5.0], pct, BX_GOLD);
        let pow_txt = format!(
            "{} / {}",
            fmt_commas(st.hud.island_power as u64),
            fmt_commas(st.hud.island_power_cap as u64)
        );
        draw_scaled_text(
            draw,
            &truncate_str(&pow_txt, ((card_w - 10.0) / 3.8) as usize),
            [c1[0] + 5.0, c1[1] + 25.0],
            0.64,
            BX_TEXT_WHITE,
            false,
            true,
        );
        let net = st.hud.island_power_net;
        let net_txt = if net >= 0.0 {
            format!("+{:.0} E/s", net)
        } else {
            format!("{:.0} E/s", net)
        };
        draw_scaled_text(
            draw,
            &net_txt,
            [c1[0] + 5.0, c1[1] + 35.0],
            0.64,
            if net < 0.0 { BX_DRAIN_ORANGE } else { BX_SURPLUS_GREEN },
            true,
            true,
        );
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Réseau →", "Network →"),
            [c1[0] + 5.0, c1[1] + 44.5],
            0.58,
            BX_CYAN,
            false,
            true,
        );
        if let Some(hr) = clip_hit_rect(c1, clip) {
            buttons.push(HitButton {
                rect: hr,
                kind: ButtonAction::Send(UiAction::OpenIslandPower),
            });
        }
    }

    // Card 2: Factory (Machines / Belts / Storage)
    let c2 = [x + card_w + card_gap, y, card_w, card_h];
    if rect_visible_in(c2, clip) {
        draw.fill(c2, MC_MONITOR_CARD);
        draw_rect_outline(draw, c2, 1.0, MC_MONITOR_BORDER);
        draw.fill([c2[0] + 1.0, c2[1] + 1.0, c2[2] - 2.0, 2.0], BX_CYAN);
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "USINE", "FACTORY"),
            [c2[0] + 5.0, c2[1] + 6.0],
            0.66,
            BX_CYAN,
            true,
            true,
        );
        draw_scaled_text(
            draw,
            &format!(
                "{} {}/{}",
                crate::i18n::tr(fr, "Mach.", "Mach."),
                st.hud.machine_count,
                st.hud.machine_cap
            ),
            [c2[0] + 5.0, c2[1] + 17.5],
            0.65,
            BX_TEXT_WHITE,
            false,
            true,
        );
        draw_scaled_text(
            draw,
            &format!(
                "{} {}/{}",
                crate::i18n::tr(fr, "Conv.", "Belts"),
                st.hud.belt_count,
                st.hud.belt_cap
            ),
            [c2[0] + 5.0, c2[1] + 28.0],
            0.65,
            BX_TEXT_WHITE,
            false,
            true,
        );
        draw_scaled_text(
            draw,
            &format!(
                "{} {}/{}",
                crate::i18n::tr(fr, "Silos", "Silos"),
                st.hud.storage_count,
                st.hud.storage_cap
            ),
            [c2[0] + 5.0, c2[1] + 38.5],
            0.65,
            BX_TEXT_MUTED,
            false,
            true,
        );
    }

    // Card 3: Forge & Quests (clickable -> OpenQuests)
    let c3 = [x + (card_w + card_gap) * 2.0, y, (w - (card_w + card_gap) * 2.0).max(50.0), card_h];
    if rect_visible_in(c3, clip) {
        let hov = point_in(eff_mouse, c3);
        draw.fill(c3, if hov { 0xFF1D2436 } else { MC_MONITOR_CARD });
        draw_rect_outline(draw, c3, 1.0, if hov { BX_SLIDER_BLUE } else { MC_MONITOR_BORDER });
        draw.fill([c3[0] + 1.0, c3[1] + 1.0, c3[2] - 2.0, 2.0], BX_SLIDER_BLUE);
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "PROGRESSION", "PROGRESS"),
            [c3[0] + 5.0, c3[1] + 6.0],
            0.66,
            BX_SLIDER_BLUE,
            true,
            true,
        );
        draw_scaled_text(
            draw,
            &format!(
                "{} {}/{}",
                crate::i18n::tr(fr, "Quêtes", "Quests"),
                st.hud.main_quests_done,
                st.hud.main_quests_total
            ),
            [c3[0] + 5.0, c3[1] + 17.5],
            0.65,
            BX_TEXT_WHITE,
            false,
            true,
        );
        draw_scaled_text(
            draw,
            &format!(
                "Forge #{}: {}/{}",
                st.hud.starwright_stage, st.hud.starwright_done, st.hud.starwright_needed
            ),
            [c3[0] + 5.0, c3[1] + 28.0],
            0.65,
            BX_GOLD,
            false,
            true,
        );
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Ouvrir Quêtes →", "Open Quests →"),
            [c3[0] + 5.0, c3[1] + 44.5],
            0.58,
            BX_CYAN,
            false,
            true,
        );
        if let Some(hr) = clip_hit_rect(c3, clip) {
            buttons.push(HitButton {
                rect: hr,
                kind: ButtonAction::Send(UiAction::OpenQuests),
            });
        }
    }
    y += card_h + 7.0;

    // 6. Quick Travel Express Strip
    draw_section_title(
        draw,
        clip,
        x,
        y,
        crate::i18n::tr(fr, "Accès rapide", "Quick Travel"),
    );
    y += 11.0;

    let third = ((w - 8.0) / 3.0).floor();
    let wilds_timer = hub_opt
        .map(|h| h.wilds_regen_secs)
        .filter(|&s| s > 0)
        .map(|s| format!(" ({})", fmt_countdown(s)))
        .unwrap_or_default();
    let home_lbl = if st.hud.current_map == "islands" {
        crate::i18n::tr(fr, "Spawn Île (/home)", "Island Spawn")
    } else {
        crate::i18n::tr(fr, "Mon Île (/home)", "My Island")
    };
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [x, y, third, 19.0],
        home_lbl,
        BxButtonStyle::PrimaryGreen,
        false,
        Some(ButtonAction::Send(UiAction::TeleportHome)),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [x + third + 4.0, y, third, 19.0],
        crate::i18n::tr(fr, "Hub (/hub)", "Hub (/hub)"),
        BxButtonStyle::PrimaryBlue,
        false,
        Some(ButtonAction::Send(UiAction::TeleportHub)),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [
            x + (third + 4.0) * 2.0,
            y,
            (w - (third + 4.0) * 2.0).max(60.0),
            19.0,
        ],
        &format!("{}{}", crate::i18n::tr(fr, "Le Wild", "The Wilds"), wilds_timer),
        BxButtonStyle::PrimaryGold,
        false,
        Some(ButtonAction::Send(UiAction::TeleportWilds { biome: 0 })),
    );
    y += 24.0;

    // 7. Quick Multi-Island Summary Hint (guides player to Tab 1 if they want a 2nd/3rd profile)
    if let Some(hub) = hub_opt {
        let info_txt = if fr {
            format!(
                "Profils : {}/{} îles possédées · {}/{} Co-op · Inventaires et quêtes isolés par île.",
                hub.owned_islands.len(),
                hub.owned_max,
                hub.coop_islands.len(),
                hub.coop_max
            )
        } else {
            format!(
                "Profiles: {}/{} owned islands · {}/{} Co-op · Inventories & quests isolated per island.",
                hub.owned_islands.len(),
                hub.owned_max,
                hub.coop_islands.len(),
                hub.coop_max
            )
        };
        if rect_visible_in([x, y, w, 12.0], clip) {
            draw_scaled_text(
                draw,
                &truncate_str(&info_txt, ((w / 3.9).floor() as usize).max(20)),
                [x, y],
                0.64,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        y += 14.0;
    } else if rect_visible_in([x, y, w, 12.0], clip) {
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Synchronisation des profils d'îles...", "Syncing island profiles..."),
            [x, y],
            0.66,
            MC_TEXT_SUB,
            false,
            false,
        );
        y += 14.0;
    }

    let _ = BX_AMBER;
    (y - start_y + 4.0, None)
}
