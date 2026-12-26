//! Tab 2 (`Équipe & Accès` / `Team & Access`): 3-mode visitor access selector (`Privée` /
//! `Sur demande` / `Portes ouvertes`), incoming `/visit` & `/tpa` approvals, Co-op roster (`N/8`)
//! with Ownership Transfer & Kick, Co-op invite code generator/revoker, and live Visitor kick list
//! (`ADR-0021`).

use super::{
    draw_badge, draw_clipped_button, draw_clipped_confirm_button, draw_section_title,
    find_active_card, fmt_countdown, rect_visible_in,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_SAFE_GREEN, BX_TEXT_MUTED, BX_TEXT_WHITE, ButtonAction,
    BxButtonStyle, ClientUiState, HitButton, MC_BG_LIGHT, MC_MONITOR_BORDER, MC_MONITOR_CARD,
    MC_TEXT_DARK, MC_TEXT_SUB, draw_mc_monitor, draw_mc_stone_card, draw_rect_outline,
    draw_scaled_text, truncate_str,
};
use horizon_baf2_proto::{IslandAccessMode, IslandHubSnapshot, UiAction};
use mod_api::{DrawContext, Text};

const MAX_COOP_MEMBERS_PER_ISLAND: usize = 8;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_team_tab(
    draw: &mut dyn DrawContext,
    _st: &mut ClientUiState,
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
                crate::i18n::tr(fr, "Chargement de l'équipe et des accès...", "Loading team & access..."),
                [x, y + 4.0],
                0.76,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        return (24.0, None);
    };

    let active_card = find_active_card(hub);
    let is_owner = active_card.map(|c| c.is_owner).unwrap_or(false);
    let active_mode = active_card
        .map(|c| c.access_mode)
        .unwrap_or(IslandAccessMode::Request);
    let active_island_id = active_card
        .map(|c| c.island_id.clone())
        .unwrap_or_else(|| hub.active_island_id.clone());

    // 1. Visitor Access Mode Card (3 explicit modes)
    let acc_h = 46.0;
    let ar = [x, y, w, acc_h];
    if rect_visible_in(ar, clip) {
        draw_mc_monitor(draw, ar, Some(BX_CYAN));
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "ACCÈS VISITEURS (LECTURE SEULE ANTI-GRIEF)", "VISITOR ACCESS (READ-ONLY ANTI-GRIEF)"),
            [ar[0] + 7.0, ar[1] + 5.0],
            0.66,
            BX_CYAN,
            true,
            true,
        );
        let modes = [
            IslandAccessMode::Private,
            IslandAccessMode::Request,
            IslandAccessMode::Open,
        ];
        let bw = ((w - 22.0) / 3.0).floor();
        for (idx, mode) in modes.iter().enumerate() {
            let active = active_mode == *mode;
            let style = if active {
                match mode {
                    IslandAccessMode::Private => BxButtonStyle::DangerRed,
                    IslandAccessMode::Request => BxButtonStyle::PrimaryBlue,
                    IslandAccessMode::Open => BxButtonStyle::PrimaryGreen,
                }
            } else {
                BxButtonStyle::Secondary
            };
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [ar[0] + 7.0 + (idx as f32) * (bw + 4.0), ar[1] + 16.0, bw, 15.0],
                mode.label(fr),
                style,
                !is_owner || active,
                Some(ButtonAction::Send(UiAction::SetIslandAccessMode {
                    island_id: active_island_id.clone(),
                    access_mode: *mode,
                })),
            );
        }
        let desc = match active_mode {
            IslandAccessMode::Private => crate::i18n::tr(
                fr,
                "Privée : seuls les membres de l'île peuvent y accéder.",
                "Private: only island members can enter.",
            ),
            IslandAccessMode::Request => crate::i18n::tr(
                fr,
                "Sur demande : chaque visiteur doit être accepté ci-dessous ou via /visit accept.",
                "On Request: each visitor must be approved below or via /visit accept.",
            ),
            IslandAccessMode::Open => crate::i18n::tr(
                fr,
                "Portes ouvertes : visite libre en lecture seule tant qu'un membre est connecté.",
                "Open Doors: free read-only visits while any island member is online.",
            ),
        };
        let desc_max = (((w - 14.0).max(40.0)) / 3.8).floor() as usize;
        draw_scaled_text(
            draw,
            &truncate_str(desc, desc_max),
            [ar[0] + 7.0, ar[1] + 34.5],
            0.62,
            BX_TEXT_MUTED,
            false,
            true,
        );
    }
    y += acc_h + 7.0;

    // 2. Incoming `/visit` & `/tpa` Requests (highlighted immediately when present!)
    if !hub.pending_requests.is_empty() {
        let req_hdr = if fr {
            format!("Demandes en attente ({})", hub.pending_requests.len())
        } else {
            format!("Pending Requests ({})", hub.pending_requests.len())
        };
        draw_section_title(draw, clip, x, y, &req_hdr);
        y += 11.0;

        for req in &hub.pending_requests {
            let rr = [x, y, w, 24.0];
            if rect_visible_in(rr, clip) {
                draw_mc_stone_card(draw, rr, Some(0xFFF3E8CC), Some(0xFF8A6A1E), Some(BX_GOLD));
                let kind_lbl = match req.kind.as_str() {
                    "visit" => crate::i18n::tr(fr, "Visite", "Visit"),
                    "tpahere" => "TPA Here",
                    _ => "TPA",
                };
                let bx = draw_badge(draw, rr[0] + 6.0, rr[1] + 7.0, kind_lbl, 0xFF3E2D0F, BX_GOLD);
                let txt = format!("{} ({}s)", req.requester_name, req.expires_in_secs);
                let max_ch = (((w - bx - 116.0).max(24.0)) / 4.2).floor() as usize;
                draw_scaled_text(
                    draw,
                    &truncate_str(&txt, max_ch),
                    [rr[0] + 10.0 + bx, rr[1] + 8.5],
                    0.72,
                    MC_TEXT_DARK,
                    true,
                    false,
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [rr[0] + rr[2] - 102.0, rr[1] + 4.5, 50.0, 15.0],
                    crate::i18n::tr(fr, "Accepter", "Accept"),
                    BxButtonStyle::PrimaryGreen,
                    false,
                    Some(ButtonAction::Send(UiAction::RespondSocialRequest {
                        kind: req.kind.clone(),
                        requester_name: req.requester_name.clone(),
                        accept: true,
                    })),
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [rr[0] + rr[2] - 48.0, rr[1] + 4.5, 44.0, 15.0],
                    crate::i18n::tr(fr, "Refuser", "Deny"),
                    BxButtonStyle::DangerRed,
                    false,
                    Some(ButtonAction::Send(UiAction::RespondSocialRequest {
                        kind: req.kind.clone(),
                        requester_name: req.requester_name.clone(),
                        accept: false,
                    })),
                );
            }
            y += 27.0;
        }
        y += 3.0;
    }

    // 3. Co-op Roster (`N/8`)
    let team_hdr = if fr {
        format!(
            "Équipe Co-op ({}/{})",
            hub.active_members.len(),
            MAX_COOP_MEMBERS_PER_ISLAND
        )
    } else {
        format!(
            "Co-op Team ({}/{})",
            hub.active_members.len(),
            MAX_COOP_MEMBERS_PER_ISLAND
        )
    };
    draw_section_title(draw, clip, x, y + 2.0, &team_hdr);
    if is_owner {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [x + w - 98.0, y - 1.0, 98.0, 15.0],
            crate::i18n::tr(fr, "+ Générer code", "+ Invite Code"),
            BxButtonStyle::PrimaryGold,
            hub.active_members.len() >= MAX_COOP_MEMBERS_PER_ISLAND,
            Some(ButtonAction::Send(UiAction::SocialCoopInvite)),
        );
    }
    y += 17.0;

    for mem in &hub.active_members {
        let mr = [x, y, w, 22.0];
        if rect_visible_in(mr, clip) {
            draw_mc_stone_card(
                draw,
                mr,
                Some(MC_BG_LIGHT),
                Some(0xFF5A5A5A),
                Some(if mem.online { BX_SAFE_GREEN } else { 0xFF777777 }),
            );
            // Status dot + Name + Role badge
            draw.fill(
                [mr[0] + 8.0, mr[1] + 8.5, 5.0, 5.0],
                if mem.online { BX_SAFE_GREEN } else { 0xFF888888 },
            );
            let name_txt = truncate_str(&mem.name, 16);
            draw_scaled_text(
                draw,
                &name_txt,
                [mr[0] + 17.0, mr[1] + 7.5],
                0.76,
                MC_TEXT_DARK,
                mem.is_owner,
                false,
            );
            let role_lbl = if mem.is_owner {
                crate::i18n::tr(fr, "PROPRIO", "OWNER")
            } else {
                "CO-OP"
            };
            let role_x = mr[0] + 21.0 + crate::scaled_text_width(draw, &name_txt, 0.76, mem.is_owner);
            let mut rx = mr[0] + mr[2] - 4.0;
            if is_owner && !mem.is_owner {
                rx -= 46.0;
                draw_clipped_confirm_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [rx, mr[1] + 3.5, 46.0, 15.0],
                    crate::i18n::tr(fr, "Retirer", "Kick"),
                    BxButtonStyle::DangerRed,
                    false,
                    if fr {
                        format!("Retirer {} de l'équipe Co-op ?", mem.name)
                    } else {
                        format!("Remove {} from Co-op team?", mem.name)
                    },
                    UiAction::SocialCoopKick {
                        target: mem.name.clone(),
                    },
                );
                rx -= 62.0;
                draw_clipped_confirm_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [rx, mr[1] + 3.5, 58.0, 15.0],
                    crate::i18n::tr(fr, "Transférer", "Transfer"),
                    BxButtonStyle::PrimaryGold,
                    false,
                    if fr {
                        format!("Transférer la propriété de l'île à {} ?", mem.name)
                    } else {
                        format!("Transfer island ownership to {}?", mem.name)
                    },
                    UiAction::TransferIslandOwnership {
                        island_id: active_island_id.clone(),
                        target_name: mem.name.clone(),
                    },
                );
            }
            rx -= 44.0;
            draw_clipped_button(
                draw,
                buttons,
                mouse,
                clip,
                [rx, mr[1] + 3.5, 40.0, 15.0],
                crate::i18n::tr(fr, "Profil", "Profile"),
                BxButtonStyle::Secondary,
                false,
                Some(ButtonAction::Send(UiAction::OpenPlayerProfile {
                    target: mem.name.clone(),
                })),
            );
            if role_x + 36.0 < rx {
                draw_badge(
                    draw,
                    role_x,
                    mr[1] + 6.0,
                    role_lbl,
                    if mem.is_owner { 0xFF3E2D0F } else { 0xFF1A3A5C },
                    if mem.is_owner { BX_GOLD } else { BX_CYAN },
                );
            }
        }
        y += 25.0;
    }

    // 4. Active Co-op Invite Codes (Owner only)
    if is_owner {
        y += 3.0;
        draw_section_title(
            draw,
            clip,
            x,
            y,
            crate::i18n::tr(fr, "Codes d'invitation actifs", "Active Invite Codes"),
        );
        y += 11.0;
        if hub.active_invites.is_empty() {
            if rect_visible_in([x, y, w, 14.0], clip) {
                draw_scaled_text(
                    draw,
                    crate::i18n::tr(
                        fr,
                        "Aucun code actif — cliquez sur « + Générer code » pour inviter un ami.",
                        "No active codes — click '+ Invite Code' above to invite a friend.",
                    ),
                    [x + 2.0, y + 2.0],
                    0.64,
                    MC_TEXT_SUB,
                    false,
                    false,
                );
            }
            y += 16.0;
        } else {
            for inv in &hub.active_invites {
                let ir = [x, y, w, 20.0];
                if rect_visible_in(ir, clip) {
                    draw.fill(ir, MC_MONITOR_CARD);
                    draw_rect_outline(draw, ir, 1.0, MC_MONITOR_BORDER);
                    draw_scaled_text(
                        draw,
                        &inv.code,
                        [ir[0] + 7.0, ir[1] + 6.5],
                        0.76,
                        BX_GOLD,
                        true,
                        true,
                    );
                    let meta = format!(
                        "{}/{} {} · {}",
                        inv.uses_count,
                        inv.max_uses,
                        crate::i18n::tr(fr, "usages", "uses"),
                        fmt_countdown(inv.expires_in_secs)
                    );
                    draw_scaled_text(
                        draw,
                        &meta,
                        [ir[0] + 76.0, ir[1] + 6.5],
                        0.66,
                        BX_TEXT_MUTED,
                        false,
                        true,
                    );
                    draw_clipped_button(
                        draw,
                        buttons,
                        mouse,
                        clip,
                        [ir[0] + ir[2] - 58.0, ir[1] + 2.5, 54.0, 15.0],
                        crate::i18n::tr(fr, "Révoquer", "Revoke"),
                        BxButtonStyle::DangerRed,
                        false,
                        Some(ButtonAction::Send(UiAction::RevokeCoopInvite {
                            code: inv.code.clone(),
                        })),
                    );
                }
                y += 23.0;
            }
        }
    }

    // 5. Live Non-Member Visitors Currently on the Island
    y += 4.0;
    let vis_hdr = if fr {
        format!("Visiteurs sur votre île ({})", hub.active_visitors.len())
    } else {
        format!("Visitors on Your Island ({})", hub.active_visitors.len())
    };
    draw_section_title(draw, clip, x, y, &vis_hdr);
    y += 11.0;
    if hub.active_visitors.is_empty() {
        if rect_visible_in([x, y, w, 14.0], clip) {
            draw_scaled_text(
                draw,
                crate::i18n::tr(
                    fr,
                    "Aucun visiteur actuellement sur votre île.",
                    "No visitors currently on your island.",
                ),
                [x + 2.0, y + 2.0],
                0.65,
                MC_TEXT_SUB,
                false,
                false,
            );
        }
        y += 16.0;
    } else {
        for vis in &hub.active_visitors {
            let vr = [x, y, w, 20.0];
            if rect_visible_in(vr, clip) {
                draw_mc_stone_card(draw, vr, Some(MC_BG_LIGHT), Some(0xFF5A5A5A), Some(BX_AMBER));
                draw_scaled_text(
                    draw,
                    &truncate_str(&vis.name, 22),
                    [vr[0] + 8.0, vr[1] + 6.5],
                    0.74,
                    MC_TEXT_DARK,
                    false,
                    false,
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [vr[0] + vr[2] - 60.0, vr[1] + 2.5, 56.0, 15.0],
                    crate::i18n::tr(fr, "Expulser", "Kick"),
                    BxButtonStyle::DangerRed,
                    false,
                    Some(ButtonAction::Send(UiAction::KickIslandVisitor {
                        target_name: vis.name.clone(),
                    })),
                );
            }
            y += 23.0;
        }
    }

    let _ = BX_TEXT_WHITE;
    (y - start_y + 4.0, None)
}
