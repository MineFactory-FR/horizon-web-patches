//! Minefactory — HUD Overlays + 3D GPU World Overlays (`Hooks::render_level_stage`).
//!
//! - Top-right quest cards, target marker and banner: drawn by `quest_hud`.
//! - Top-Center WAILA (`Baf2LookTarget`, verbatim English, zero overlap).
//! - Compact Top-Left Power Strip (`Island power` bar + Tier/Island badge + hotkeys).
//! - 3D GPU Overlays (`WorldDrawContext` at `RenderLevelStage::AfterTranslucentBlocks`):
//!   1. The quest guide (`quest_guide`): chevrons on the ground, the target's halo, the arrow
//!   2. Reactor & Battery Plan Mode 3D Ghost Blocks + bright pulsing RED wrong-block highlights
//!   3. Particle Collider 4-Laser magenta beams & Isotope Comet emerald sky beam
//!   4. Ore Lens 3D vein outlines through walls

use crate::{
    BX_AMBER, BX_CYAN, BX_DANGER_RED, BX_DRAIN_ORANGE, BX_GOLD, BX_SAFE_GREEN, BX_SLIDER_BLUE,
    BX_SURPLUS_GREEN, BX_TEXT_MUTED, BX_TEXT_WHITE, BX_VIOLET, draw_item_id, draw_rect_outline,
    draw_scaled_text, fmt_commas, scaled_text_width, truncate_str,
};
use crate::quest_guide;
use crate::quest_hud::{self, QuestHudAnim};
use crate::wilds_minimap::{self, WildsMinimapCache, WildsMinimapMode};
use horizon_baf2_proto::{
    AchievementFrame, AchievementToast, AlertBannerHud, BlockCategory, BlockSnapshot,
    ChannelBarSnapshot, HudSync, WildsHudSnapshot, WildsTransitSnapshot, WildsWaypointSync,
    WorldOverlaySync, fluid_kind_label, format_compact_rate, reactor_port_mode_short,
    tier_short_code, waila_description,
};
use mod_api::{
    ClientHost, DrawContext, RenderLevelStage, RenderLevelStageEvent, WorldBeam, WorldDepth,
    WorldLine, WorldQuad,
};

/// Duration of the large cinematic Wilds biome transition overlay (`88` ticks = `4.4 s`).
pub const WILDS_BANNER_DURATION_TICKS: u16 = 88;
/// Duration of the native modded Minefactory achievement toast (`100` ticks = `5.0 s`).
pub const ACHIEVEMENT_TOAST_DURATION_TICKS: u16 = 100;

/// Formats remaining seconds into crisp `HH:MM:SS` or `MM:SS` countdown text.
pub fn format_countdown(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Multiplies the alpha channel of an `0xAARRGGBB` color by `mul` (`0.0..=1.0`).
fn mul_alpha(argb: u32, mul: f32) -> u32 {
    let a = (((argb >> 24) & 0xFF) as f32 * mul.clamp(0.0, 1.0)).round() as u32;
    (a.min(255) << 24) | (argb & 0x00FF_FFFF)
}

/// Renders the complete in-game HUD overlays on `minecraft:hotbar` in semi-transparent native
/// Minecraft style (BossBar/XP Power Strip, Jade-style WAILA pill, Scoreboard Quest Tracker + Side Quest,
/// Wilds biome mini-badge & cinematic transition banner with item logos, Cosmic Transit overlay,
/// PvP extraction channel bar, Reactor Tutorial banner, ActionBar/Advancement Toast).
#[allow(clippy::too_many_arguments)]
pub fn render_hud_overlays(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    hud: &HudSync,
    quest_anim: &QuestHudAnim,
    wilds_banner_ticks: u16,
    achievement_toast_ticks: u16,
    skyfall_abyss: f32,
    skyfall_veil: f32,
    tick_counter: u32,
    wilds_minimap_mode: WildsMinimapMode,
    wilds_minimap_cache: &mut WildsMinimapCache,
) {
    let [sw, sh] = draw.size();
    // During peak abyssal blackout (`veil >= 0.96`), draw pure pitch-black without HUD clutter or flash!
    if skyfall_veil >= 0.96 {
        draw.fill([0.0, 0.0, sw, sh], 0xFF00_0000);
        return;
    }
    const HUD_BG: u32 = 0x9C0E1016;
    const HUD_BORDER: u32 = 0x88646B7A;
    let opts = horizon_os::minefactory_options();

    // 1. Compact Semi-Transparent Top-Left Island Power & Tier Strip (`[4, 4, 138, 37]`)
    let mut left_stack_y = 4.0;
    if opts.hud_power_strip {
        let hx = 4.0;
        let hy = 4.0;
        let hw = 138.0;
        let hh = if opts.hud_hotkeys { 37.0 } else { 29.0 };
        draw.fill([hx, hy, hw, hh], HUD_BG);
        draw_rect_outline(draw, [hx, hy, hw, hh], 1.0, HUD_BORDER);
        draw.fill(
            [hx + 1.0, hy + 1.0, 2.0, hh - 2.0],
            if hud.current_map == "admin_lab" {
                BX_CYAN
            } else if hud.is_sandbox_island {
                BX_SAFE_GREEN
            } else {
                BX_AMBER
            },
        );

        let island_lbl = if hud.current_map == "hub" {
            format!("HUB · T{}", tier_short_code(hud.core_tier))
        } else if hud.current_map == "wilds" {
            format!("WILDS · T{}", tier_short_code(hud.core_tier))
        } else if hud.current_map == "transit" {
            "TRANSIT WILDS".to_owned()
        } else if hud.current_map == "admin_lab" {
            "ADMIN LAB".to_owned()
        } else if hud.is_sandbox_island {
            format!("ALL A5 · {}×{}", hud.island_size, hud.island_size)
        } else {
            format!("T{} · {}×{}", tier_short_code(hud.core_tier), hud.island_size, hud.island_size)
        };
        draw_scaled_text(draw, &island_lbl, [hx + 6.0, hy + 3.0], 0.76, BX_AMBER, false, true);
        let net = hud.island_power_net.round() as i32;
        let net_str = if net > 0 {
            format!("+{}/s", format_compact_rate(net as u32))
        } else if net < 0 {
            format!("-{}/s", format_compact_rate((-net) as u32))
        } else {
            "0/s".to_owned()
        };
        let net_col = if net > 0 {
            BX_SURPLUS_GREEN
        } else if net < 0 {
            BX_DRAIN_ORANGE
        } else {
            BX_TEXT_MUTED
        };
        let nw = scaled_text_width(draw, &net_str, 0.76, false);
        draw_scaled_text(draw, &net_str, [hx + hw - nw - 4.0, hy + 3.0], 0.76, net_col, false, true);

        let p_ratio = if hud.island_power_cap > 0.0 {
            (hud.island_power / hud.island_power_cap).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        // Crisp BossBar / XP-style thin semi-transparent bar
        draw.fill([hx + 6.0, hy + 13.5, hw - 12.0, 4.5], 0xAA080A10);
        if p_ratio > 0.0 {
            draw.fill([hx + 6.5, hy + 14.0, (hw - 13.0) * p_ratio, 3.5], BX_GOLD);
        }
        draw_rect_outline(draw, [hx + 6.0, hy + 13.5, hw - 12.0, 4.5], 0.75, 0x88383E4C);
        let p_txt = format!(
            "⚡ {}/{}",
            format_compact_rate(hud.island_power.round() as u32),
            format_compact_rate(hud.island_power_cap.round() as u32)
        );
        draw_scaled_text(draw, &p_txt, [hx + 6.0, hy + 20.0], 0.74, BX_TEXT_WHITE, false, true);
        if opts.hud_hotkeys {
            let fr = crate::i18n::client_is_french(host);
            let hotkeys_lbl = format!(
                "[{}] {} · [{}] {} · [{}] {}",
                crate::keybinds::key_badge(crate::keybinds::KEY_DIRECT_CRAFT),
                crate::i18n::tr(fr, "Craft", "Craft"),
                crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS),
                crate::i18n::tr(fr, "Quêtes", "Quests"),
                crate::keybinds::key_badge(crate::keybinds::KEY_ISLANDS),
                crate::i18n::tr(fr, "Île", "Island"),
            );
            draw_scaled_text(
                draw,
                &truncate_str(&hotkeys_lbl, 38),
                [hx + 6.0, hy + 28.5],
                0.66,
                0xFFD0D6E4,
                false,
                true,
            );
        }
        left_stack_y = hy + hh + 4.0;
    }

    let wilds_banner_active =
        wilds_banner_ticks > 0 && hud.wilds_hud.as_ref().is_some_and(|wh| wh.in_wilds);
    let alert_banner_active = hud.alert_banner.is_some();

    // 2. Top-Center Jade / The One Probe Semi-Transparent WAILA Pill
    //    Paused during the 4.4s cinematic Wilds biome banner or prominent red server alert banner
    //    so top-center elements stay 100% uncluttered.
    if opts.hud_waila
        && !wilds_banner_active
        && !alert_banner_active
        && !quest_anim.banner_showing()
        && let Some(ref waila) = hud.waila
    {
        render_waila(host, draw, waila, sw, sh);
    }

    // 2b. Prominent Server / Reset Alert HUD Banner (pulsing red when urgent, warm amber for returning offline notices)
    if let Some(ref alert) = hud.alert_banner {
        render_alert_banner(host, draw, alert, sw, sh, tick_counter);
    }

    // 3. Top-right quest cards, the marker over the guide's target, the hotbar pointer and the
    //    "mission accomplished" banner (`quest_hud`). Paused during the 4.4s Wilds biome banner.
    //    On narrow Touch screens / 4:3 high-scale tablets, clear the top-center Touch HUD bar.
    let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
    let mut qy = if touch_mode && sw < 460.0 {
        touch_top_clearance(true, sh, horizon_os::touch_top_inset_frac(), 4.0)
    } else {
        4.0
    };
    if opts.hud_quests && !wilds_banner_active {
        let target_view = hud
            .world_overlay
            .quest_waypoint
            .as_ref()
            .and_then(|wp| quest_hud::target_view(host, wp.target, [sw, sh]));
        qy = quest_hud::render_cards(host, draw, hud, quest_anim, target_view, tick_counter, qy);
        if let Some(view) = target_view {
            quest_hud::render_target_marker(host, draw, hud, view, qy, tick_counter);
        }
        if let Some(slot) = hud.active_main_card.as_ref().and_then(|card| card.hotbar_slot) {
            quest_hud::render_hotbar_marker(draw, slot, tick_counter);
        }
        quest_hud::render_banner(host, draw, quest_anim);
    }

    // 3a. Native Modded Minefactory Achievement Toast (top-right cleanly below Quest Tracker, zero overlap!)
    if achievement_toast_ticks > 0
        && let Some(ref ach) = hud.achievement_toast
    {
        render_achievement_toast(host, draw, ach, sw, qy.max(4.0), achievement_toast_ticks);
    }

    // 3b. Native Wilds Minimap (top-left directly under Island Power strip, fused with Wilds
    //     biome status footer). Defaults to `Compact` (reduced map); cycles Compact -> Normal ->
    //     Dezoom via `[M]` with server-persisted choice in `player_prefs`.
    if (opts.hud_wilds_minimap || opts.hud_wilds_badge)
        && let Some(ref wh) = hud.wilds_hud
        && wh.in_wilds
    {
        let eff_mode = if opts.hud_wilds_minimap {
            wilds_minimap_mode
        } else {
            WildsMinimapMode::Compact
        };
        left_stack_y += wilds_minimap::render_wilds_minimap(
            host,
            draw,
            wh,
            wilds_minimap_cache,
            eff_mode,
            opts.hud_wilds_minimap,
            4.0,
            left_stack_y,
            tick_counter,
        ) + 4.0;
    }

    // 3c. Wilds-Only Active Waypoint HUD Projected Marker / Screen-Edge Compass Tab
    if let Some(ref wh) = hud.wilds_hud
        && wh.in_wilds
        && let Some(ref wp) = wh.active_waypoint
        && let Some(view) = quest_hud::target_view(host, wp.target, [sw, sh])
    {
        render_wilds_waypoint_hud(draw, wp, view, qy, left_stack_y, tick_counter);
    }

    // 4. Translucent Reactor Construction Tutorial Banner (only when placing an unformed reactor)
    if let Some(ref tut) = hud.reactor_tutorial
        && tut.active
    {
        let fr = crate::i18n::client_is_french(host);
        let tx = 4.0;
        let ty = left_stack_y;
        let tw = 148.0;
        let th = 42.0;
        draw.fill([tx, ty, tw, th], HUD_BG);
        draw_rect_outline(draw, [tx, ty, tw, th], 1.0, HUD_BORDER);
        draw.fill([tx + 1.0, ty + 1.0, 2.0, th - 2.0], BX_AMBER);
        draw_scaled_text(draw, &truncate_str(&tut.title, 26), [tx + 6.0, ty + 3.0], 0.80, BX_AMBER, false, true);
        draw_scaled_text(draw, &truncate_str(&tut.instruction, 28), [tx + 6.0, ty + 13.0], 0.74, BX_TEXT_WHITE, false, true);
        draw_scaled_text(draw, &truncate_str(&tut.progress, 28), [tx + 6.0, ty + 23.0], 0.74, BX_CYAN, false, true);
        draw_scaled_text(
            draw,
            crate::i18n::tr(fr, "Clic droit Réacteur : Mode Plan", "Right-click Reactor for Plan UI"),
            [tx + 6.0, ty + 33.0],
            0.68,
            0xFFD0D6E4,
            false,
            true,
        );
    }

    // 4b. 100% Native "Solar Pop" Wilds Biome Transition Ribbon with Real Item Icons (NO "THE WILDS" eyebrow!)
    if wilds_banner_ticks > 0
        && let Some(ref wh) = hud.wilds_hud
        && wh.in_wilds
    {
        let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
        let top_inset = horizon_os::touch_top_inset_frac();
        let top_clearance = if hud.alert_banner.is_some() {
            touch_top_clearance(touch_mode, sh, top_inset, 5.0) + 42.0
        } else if opts.hud_waila && hud.waila.is_some() {
            touch_top_clearance(touch_mode, sh, top_inset, 4.0) + 27.0
        } else {
            touch_top_clearance(touch_mode, sh, top_inset, 20.0)
        };
        render_wilds_transition_banner(host, draw, wh, sw, sh, top_clearance, wilds_banner_ticks);
    }

    // 4c. Immersive Cosmic `wilds_transit` 3h Regeneration Overlay
    if let Some(ref tr) = hud.wilds_transit
        && tr.active
    {
        render_wilds_transit_overlay(draw, tr, sw, sh);
    }

    // 4d. PvP Extraction Channel Bar (3s `/home` channel in PvP ON Wilds)
    if let Some(ref ch) = hud.channel_bar {
        render_channel_bar(draw, ch, sw, sh);
    }

    // 4e. Active PvP Combat Tag Warning Pill (`ADR-0012` — 15s teleport lock in PvP Wilds)
    if hud.pvp_combat_secs > 0 {
        let fr = crate::i18n::client_is_french(host);
        let txt = if fr {
            format!("⚔ COMBAT PVP · {}s (TP bloqué)", hud.pvp_combat_secs)
        } else {
            format!("⚔ PVP COMBAT · {}s (TP locked)", hud.pvp_combat_secs)
        };
        let tw = (scaled_text_width(draw, &txt, 0.76, true) + 16.0).min(sw - 16.0);
        let tx = ((sw - tw) * 0.5).floor();
        let ty = (sh - 75.0).max(60.0);
        draw.fill([tx, ty, tw, 15.0], 0xD84C0E14);
        draw_rect_outline(draw, [tx, ty, tw, 15.0], 1.0, BX_DANGER_RED);
        draw.fill([tx + 1.0, ty + 1.0, 2.5, 13.0], BX_DANGER_RED);
        draw_scaled_text(draw, &txt, [tx + 7.5, ty + 4.0], 0.76, 0xFFFFECEC, true, true);
    }

    // 4f. Discreet Amber Staff HUD Status Pill (only when Staff has active flags; invisible to players)
    crate::admin_panel::render_staff_hud_pill(draw, hud, sw);

    // 5. Translucent Minecraft ActionBar / Advancement Toast above hotbar
    if let Some(ref msg) = hud.status_toast {
        let clipped = truncate_str(msg, 62);
        let tw = (draw.text_width(&clipped) * 0.84 + 18.0).min(sw - 12.0);
        let tx = ((sw - tw) * 0.5).floor();
        let ty = (sh - 56.0).max(58.0);
        draw.fill([tx, ty, tw, 15.0], 0xBA101218);
        draw_rect_outline(draw, [tx, ty, tw, 15.0], 1.0, 0x99707888);
        draw.fill([tx + 1.0, ty + 1.0, 2.5, 13.0], BX_SAFE_GREEN);
        draw_scaled_text(draw, &clipped, [tx + 7.0, ty + 4.0], 0.84, BX_TEXT_WHITE, false, true);
    }

    // 6. Abyssal Sky-Fall Cinematic Wind Streaks & Smooth Fullscreen Depth Veil (`ADR-0012`)
    if skyfall_abyss > 0.12 && skyfall_veil < 0.94 {
        let streak_alpha = ((skyfall_abyss * (1.0 - skyfall_veil * 0.85)) * 0.36).clamp(0.0, 0.36);
        let col = mul_alpha(0xFFD8E8FF, streak_alpha);
        let t = tick_counter as f32;
        for i in 0..8 {
            let side = if i % 2 == 0 { 0.0 } else { 1.0 };
            let lane = (i / 2) as f32;
            let x = if side < 0.5 {
                8.0 + lane * 14.0
            } else {
                sw - 10.0 - lane * 14.0
            };
            let phase = ((t * (14.0 + lane * 3.5) + (i as f32) * 53.0) % (sh + 70.0)) - 35.0;
            let len = 26.0 + lane * 8.0;
            draw.fill([x, sh - phase - len, 1.2, len], col);
        }
    }
    if skyfall_veil > 0.01 {
        let a = (skyfall_veil.clamp(0.0, 1.0) * 255.0).round() as u32;
        draw.fill([0.0, 0.0, sw, sh], a << 24);
    }
}

pub(crate) fn touch_top_clearance(
    touch_mode: bool,
    sh: f32,
    top_inset_frac: f32,
    default_y: f32,
) -> f32 {
    if !touch_mode {
        return default_y;
    }
    let frac = if top_inset_frac.is_finite() {
        top_inset_frac.clamp(0.0, 0.35)
    } else {
        0.0
    };
    let dynamic_y = if sh.is_finite() && sh > 0.0 && frac > 0.0 {
        (sh * frac).ceil().min((sh * 0.32).max(34.0))
    } else {
        34.0
    };
    dynamic_y.max(34.0)
}

pub(crate) fn alert_banner_badge_label(urgent: bool, is_french: bool) -> &'static str {
    if urgent {
        if is_french {
            "⚠ ALERTE SERVEUR"
        } else {
            "⚠ SERVER ALERT"
        }
    } else if is_french {
        "ℹ INFO RESET"
    } else {
        "ℹ RESET NOTICE"
    }
}

fn render_alert_banner(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    alert: &AlertBannerHud,
    sw: f32,
    sh: f32,
    tick_counter: u32,
) {
    let w = 344.0f32.min(sw - 16.0).max(160.0);
    let h = 38.0;
    let x = ((sw - w) * 0.5).floor();
    let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
    let y = touch_top_clearance(touch_mode, sh, horizon_os::touch_top_inset_frac(), 5.0);
    let fr = crate::i18n::client_is_french(host);
    let badge_txt = alert_banner_badge_label(alert.urgent, fr);

    let pulse = ((tick_counter as f32 * 0.25).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    let (bg, border, accent, badge_bg, title_col) = if alert.urgent {
        let bdr = if pulse > 0.5 { 0xFFFF5A5F } else { BX_DANGER_RED };
        (
            0xEB3B0910u32,
            bdr,
            0xFFFF3B3F,
            0xFF7A0D18,
            0xFFFFF4E6,
        )
    } else {
        (
            0xE429160Au32,
            BX_AMBER,
            BX_GOLD,
            0xFF5C3408,
            0xFFFFF7DC,
        )
    };

    // Soft outer glow/frame
    draw.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], if alert.urgent { 0x66FF2228 } else { 0x44F5A623 });
    draw.fill([x, y, w, h], bg);
    draw_rect_outline(draw, [x, y, w, h], 1.25, border);
    draw.fill([x + 1.0, y + 1.0, 4.0, h - 2.0], accent);

    // Top row: badge + bold title + optional live countdown pill on right
    let badge_w = scaled_text_width(draw, badge_txt, 0.66, true) + 8.0;
    draw.fill([x + 8.0, y + 4.0, badge_w, 11.0], badge_bg);
    draw_rect_outline(draw, [x + 8.0, y + 4.0, badge_w, 11.0], 0.75, border);
    draw_scaled_text(draw, badge_txt, [x + 12.0, y + 6.0], 0.66, 0xFFFFFFFF, true, true);

    let mut right_reserved = 8.0;
    if let Some(secs) = alert.countdown_secs {
        let cd_txt = format!("⏱ {}", format_countdown(secs));
        let cd_w = scaled_text_width(draw, &cd_txt, 0.86, true) + 12.0;
        let cd_x = x + w - cd_w - 6.0;
        let cd_y = y + 6.0;
        draw.fill([cd_x, cd_y, cd_w, 24.0], if alert.urgent { 0xFF6B0A14 } else { 0xFF4A2A08 });
        draw_rect_outline(draw, [cd_x, cd_y, cd_w, 24.0], 1.0, border);
        draw_scaled_text(draw, &cd_txt, [cd_x + 6.0, cd_y + 8.0], 0.86, 0xFFFFF0A0, true, true);
        right_reserved = cd_w + 14.0;
    }

    let title_x = x + 12.0 + badge_w;
    let title_avail = (w - (title_x - x) - right_reserved).max(40.0);
    let title_max = ((title_avail / 4.8).floor() as usize).max(12);
    draw_scaled_text(
        draw,
        &truncate_str(&alert.title, title_max),
        [title_x, y + 5.5],
        0.82,
        title_col,
        true,
        true,
    );

    // Body line
    let body_avail = (w - 16.0 - right_reserved).max(60.0);
    let body_max = ((body_avail / 4.2).floor() as usize).max(18);
    draw_scaled_text(
        draw,
        &truncate_str(&alert.body, body_max),
        [x + 10.0, y + 20.5],
        0.74,
        0xFFFFE4E4,
        false,
        true,
    );
}

fn render_waila(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    waila: &BlockSnapshot,
    sw: f32,
    sh: f32,
) {
    let fr = crate::i18n::client_is_french(host);
    let accent = match waila.category {
        BlockCategory::ReactorCore | BlockCategory::ReactorPart => BX_AMBER,
        BlockCategory::Fluid => if waila.fluid_kind == 2 { BX_CYAN } else { BX_SLIDER_BLUE },
        BlockCategory::Generator | BlockCategory::PowerStorage | BlockCategory::Battery => BX_GOLD,
        BlockCategory::Core | BlockCategory::StarForge => BX_SAFE_GREEN,
        _ => 0xAA8890A2,
    };

    let detail = if matches!(waila.block_id.as_str(), "baf2:storage_silo" | "baf2:dense_silo") {
        if let Some(ref item) = waila.silo_item {
            format!(
                "{} · {}/{}",
                crate::i18n::item_label(host, fr, item),
                fmt_commas(waila.silo_count as u64),
                fmt_commas(waila.silo_cap as u64)
            )
        } else {
            format!(
                "{} · 0/{}",
                crate::i18n::tr(fr, "Vide", "Empty"),
                fmt_commas(waila.silo_cap as u64)
            )
        }
    } else if waila.block_id == "baf2:reactor_port" {
        format!(
            "Port : {} · {}",
            reactor_port_mode_short(waila.reactor_port_mode),
            crate::i18n::tr(fr, "Clé = mode · Clic = Réacteur", "Wrench cycles · Click: Reactor")
        )
    } else if waila.block_id == "baf2:fluid_pipe" || waila.block_id == "baf2:fluid_tank" {
        if waila.fluid_kind > 0 {
            let fl = match (waila.fluid_kind, fr) {
                (1, true) => "Eau",
                (2, _) => "Cryo",
                _ => fluid_kind_label(waila.fluid_kind),
            };
            format!(
                "{fl} · {}/s · {}/{}",
                format_compact_rate(waila.fluid_rate),
                format_compact_rate(waila.fluid_stored),
                format_compact_rate(waila.fluid_cap)
            )
        } else {
            crate::i18n::tr(
                fr,
                "Tuyau vide · Relie Condenseur / Mixeur",
                "Empty Pipe · Connect Condenser / Mixer",
            )
            .to_owned()
        }
    } else if let Some(ref dep) = waila.deposit_yield {
        format!(
            "{} : {} · {}",
            crate::i18n::tr(fr, "Gisement", "Deposit"),
            dep,
            crate::i18n::tr(fr, "Pose une Foreuse", "Place Drill on top")
        )
    } else if let Some(ref stall) = waila.stalled_reason {
        crate::i18n::said(stall, fr)
    } else if waila.coupler_level > 0 {
        let cname = match (waila.coupler_level, fr) {
            (3, true) => "Coupleur Nova (8×)",
            (2, true) => "Coupleur Avancé (4×)",
            (_, true) => "Coupleur (2×)",
            (3, false) => "Nova Coupler (8x)",
            (2, false) => "Advanced Coupler (4x)",
            (_, false) => "Power Coupler (2x)",
        };
        format!(
            "{cname} · {}",
            if waila.progress > 0 {
                crate::i18n::tr(fr, "En marche", "Running")
            } else {
                crate::i18n::tr(fr, "Prêt", "Ready")
            }
        )
    } else if waila.power_rate > 0 {
        format!(
            "+{}/s {}",
            format_compact_rate(waila.power_rate as u32),
            crate::i18n::tr(fr, "Courant d'île", "Island Power")
        )
    } else {
        crate::i18n::said(waila_description(&waila.block_id), fr)
    };

    let localized_name = if waila.block_id.starts_with("baf2:") || waila.block_id.starts_with("minecraft:") {
        let tn = crate::i18n::item_label(host, fr, &waila.block_id);
        if tn.is_empty() { waila.display_name.clone() } else { tn }
    } else {
        waila.display_name.clone()
    };
    let title_str = truncate_str(&localized_name, 22);
    let detail_str = truncate_str(&detail, 34);
    let text_w = scaled_text_width(draw, &title_str, 0.86, false)
        .max(scaled_text_width(draw, &detail_str, 0.74, false));
    let (x, w) = crate::i18n::waila_layout(sw, text_w);
    let h = 23.0;
    // On mobile Touch mode, shift WAILA cleanly below the top-center Touch HUD shortcut bar
    // using its live measured viewport fraction so short Safari Landscape viewports (~283 CSS px)
    // never overlap `Cœur d'Île` or other block tooltips.
    let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
    let y = touch_top_clearance(touch_mode, sh, horizon_os::touch_top_inset_frac(), 4.0);
    let max_chars = ((w - 28.0) / 4.2).floor().max(12.0) as usize;
    let title_fit = truncate_str(&title_str, max_chars);
    let detail_fit = truncate_str(&detail_str, (max_chars + 6).min(34));

    // Jade / The One Probe semi-transparent Minecraft tooltip pill!
    draw.fill([x, y, w, h], 0xAE0D0F16);
    draw_rect_outline(draw, [x, y, w, h], 1.0, 0x9970788A);
    draw.fill([x + 1.0, y + 1.0, 2.0, h - 2.0], accent);
    draw_item_id(host, draw, &waila.block_id, [x + 5.5, y + 3.5], 16.0);
    draw_scaled_text(draw, &title_fit, [x + 24.0, y + 3.0], 0.86, BX_TEXT_WHITE, false, true);
    draw_scaled_text(draw, &detail_fit, [x + 24.0, y + 13.5], 0.74, 0xFFC8D0E0, false, true);
}

/// Renders the projected HUD marker (or off-screen directional compass tab) for the active
/// Wilds-only waypoint (death, pinned supply drop, shooting star, or tablet wonder).
fn render_wilds_waypoint_hud(
    draw: &mut dyn DrawContext,
    wp: &WildsWaypointSync,
    view: quest_hud::TargetView,
    right_cards_bottom: f32,
    left_stack_bottom: f32,
    tick_counter: u32,
) {
    if view.dist < 4.0 {
        return;
    }
    let [sw, sh] = draw.size();
    let dist_txt = format!("{} m", view.dist.round() as u32);
    let label = wp.label.trim();
    let accent = wp.accent_argb;

    if let Some(at) = view.screen {
        let mut l_scale = 0.74f32;
        let mut lw = scaled_text_width(draw, label, l_scale, true);
        let dw = scaled_text_width(draw, &dist_txt, 0.70, false);
        let max_pill_w = (sw - 12.0).max(96.0);
        if 13.0 + lw + 6.0 + dw + 6.0 > max_pill_w {
            l_scale = 0.62;
            lw = scaled_text_width(draw, label, l_scale, true);
        }
        let w = (13.0 + lw + 6.0 + dw + 6.0).min(max_pill_w);
        let h = 13.0;
        let mut x = (at[0] - w * 0.5).round().clamp(4.0, (sw - w - 4.0).max(4.0));
        let y = (at[1] - 18.0).round().clamp(16.0, (sh - 58.0).max(16.0));
        if y < right_cards_bottom && x + w > sw - quest_hud::CARD_W - 8.0 {
            x = (sw - quest_hud::CARD_W - 8.0 - w).max(4.0);
        }
        draw.fill([x, y, w, h], 0xD80A_0E1A);
        draw_rect_outline(draw, [x, y, w, h], 0.9, accent);
        // Glowing diamond pin icon
        let dx = x + 6.5;
        let dy = y + h * 0.5;
        draw.quad(
            [[dx, dy - 3.0], [dx + 3.0, dy], [dx, dy + 3.0], [dx - 3.0, dy]],
            accent,
        );
        draw_scaled_text(draw, label, [x + 12.5, y + 3.2], l_scale, BX_TEXT_WHITE, true, true);
        draw_scaled_text(draw, &dist_txt, [x + 12.5 + lw + 5.0, y + 3.4], 0.70, accent, false, true);
        return;
    }

    // Off-screen: sleek edge compass tab pointing left or right (zero "..." truncation)
    let to_right = view.angle >= 0.0;
    let mut l_scale = 0.70f32;
    let mut lw = scaled_text_width(draw, label, l_scale, true);
    let dw = scaled_text_width(draw, &dist_txt, 0.70, false);
    let max_tab_w = (sw * 0.46).max(118.0).min(sw - 8.0);
    if 14.0 + lw + 5.0 + dw + 10.0 > max_tab_w {
        l_scale = 0.60;
        lw = scaled_text_width(draw, label, l_scale, true);
    }
    let w = (14.0 + lw + 5.0 + dw + 10.0).min(max_tab_w);
    let h = 15.0;
    let nudge = ((tick_counter as f32) * 0.30).sin().abs() * 2.0;
    let x = if to_right { sw - w - 4.0 + nudge } else { 4.0 - nudge };
    let mut y = (sh * 0.46).round();
    if to_right && y < right_cards_bottom + 4.0 {
        y = right_cards_bottom + 4.0;
    } else if !to_right && y < left_stack_bottom + 4.0 {
        y = (left_stack_bottom + 4.0).min((sh - 62.0).max(20.0));
    }
    draw.fill([x, y, w, h], 0xDE0B_0F1A);
    draw_rect_outline(draw, [x, y, w, h], 1.0, accent);
    let chev_x = if to_right { x + w - 9.0 } else { x + 4.0 };
    let dir = if to_right { 1.0 } else { -1.0 };
    let cy = y + h * 0.5;
    draw.quad(
        [
            [chev_x, cy - 3.5],
            [chev_x + dir * 4.0, cy],
            [chev_x, cy + 3.5],
            [chev_x + dir * 1.6, cy],
        ],
        accent,
    );
    let tx = if to_right { x + 5.0 } else { x + 12.0 };
    draw_scaled_text(draw, label, [tx, y + 4.2], l_scale, BX_TEXT_WHITE, true, true);
    draw_scaled_text(draw, &dist_txt, [tx + lw + 4.5, y + 4.2], 0.70, accent, false, true);
}

/// 100% Native "Solar Pop" cinematic Wilds biome transition ribbon:
/// - ZERO `"THE WILDS"` / `"LE WILD"` eyebrow
/// - Feathered translucent twilight ribbon (`fill_gradient`) with biome-accent top/bottom hairlines
///   & glowing diamond finials (`quad`), smooth cubic ease-out entrance, SAFE/PVP + TIER pills,
///   large bold localized biome title, short bilingual benefits line, and native item loot chips!
fn render_wilds_transition_banner(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    wh: &WildsHudSnapshot,
    sw: f32,
    sh: f32,
    top_clearance_y: f32,
    ticks_left: u16,
) {
    let elapsed = WILDS_BANNER_DURATION_TICKS.saturating_sub(ticks_left);
    let alpha = if elapsed < 10 {
        let t = (f32::from(elapsed) + 1.0) / 10.0;
        1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
    } else if ticks_left < 18 {
        let t = f32::from(ticks_left) / 18.0;
        t * t
    } else {
        1.0
    };
    if alpha <= 0.03 {
        return;
    }

    let fr = crate::i18n::client_is_french(host);
    let biome_title = crate::i18n::wilds_biome_name(wh.biome_index, &wh.biome_name, fr);
    let benefits_loc = crate::i18n::wilds_biome_benefits(wh.biome_index, &wh.benefits, fr);
    let has_chips = !wh.loot_items.is_empty();

    let title_scale = if sw < 380.0 { 1.32 } else { 1.56 };
    let title_w = scaled_text_width(draw, &biome_title, title_scale, true);
    let max_w = (sw - 16.0).clamp(210.0, 420.0);
    let ben_lines = crate::wilds_minimap::wrap_words_no_ellipsis(
        &benefits_loc,
        (max_w - 44.0).max(150.0),
        |s| scaled_text_width(draw, s, 0.74, false),
    );
    let ben_w = ben_lines
        .iter()
        .map(|l| scaled_text_width(draw, l, 0.74, false))
        .fold(0.0f32, f32::max);

    let mut chip_entries: Vec<(String, String, f32)> = Vec::with_capacity(wh.loot_items.len().min(5));
    let mut chips_total_w = 0.0f32;
    for chip in wh.loot_items.iter().take(5) {
        let lbl = if fr {
            chip.label.clone()
        } else {
            crate::i18n::item_label(host, false, &chip.item_id)
        };
        let lw = scaled_text_width(draw, &lbl, 0.70, false);
        let cw = 15.5 + lw + 6.0;
        chip_entries.push((chip.item_id.clone(), lbl, cw));
        chips_total_w += cw + 4.0;
    }
    if chips_total_w > 4.0 {
        chips_total_w -= 4.0;
    }

    let w = title_w
        .max(ben_w)
        .max(chips_total_w)
        .add_pad(52.0)
        .clamp(224.0, max_w)
        .floor();
    let ben_extra_h = (ben_lines.len().saturating_sub(1)) as f32 * 9.0;
    let h = (if has_chips { 70.0 } else { 50.0 }) + ben_extra_h;
    let x = ((sw - w) * 0.5).floor();

    let base_y = top_clearance_y.min((sh * 0.48 - h).max(12.0));
    let slide_in = if elapsed < 10 {
        let rem = 1.0 - (f32::from(elapsed) + 1.0) / 10.0;
        -10.0 * rem * rem * rem
    } else {
        0.0
    };
    let y = (base_y + slide_in).floor();

    // Feathered Solar Pop translucent ribbon (horizontal soft fade wings + vertical twilight gradient)
    let wing = (w * 0.14).clamp(18.0, 44.0);
    let core_x = x + wing;
    let core_w = (w - wing * 2.0).max(80.0);
    let bg_top = mul_alpha(0xD208_0D19, alpha);
    let bg_bot = mul_alpha(0xB80E_1628, alpha);
    draw.fill_gradient([core_x, y, core_w, h], bg_top, bg_bot);
    // 5 smooth alpha steps on left and right wings for a silky feathered edge
    let steps = 5usize;
    let step_w = wing / steps as f32;
    for i in 0..steps {
        let frac = (i as f32 + 0.5) / steps as f32;
        let w_top = mul_alpha(0xD208_0D19, alpha * frac * frac);
        let w_bot = mul_alpha(0xB80E_1628, alpha * frac * frac);
        let lx = x + i as f32 * step_w;
        let rx = core_x + core_w + (steps - 1 - i) as f32 * step_w;
        draw.fill_gradient([lx, y, step_w + 0.5, h], w_top, w_bot);
        draw.fill_gradient([rx, y, step_w + 0.5, h], w_top, w_bot);
    }

    // Top & bottom biome-accent hairlines with glowing diamond finials (Solar Pop ornament)
    let line_x = x + wing * 0.45;
    let line_w = (w - wing * 0.90).max(60.0);
    let accent_hi = mul_alpha(wh.accent_argb, alpha);
    let accent_soft = mul_alpha(wh.accent_argb, alpha * 0.65);
    draw.fill([line_x, y, line_w, 1.5], accent_hi);
    draw.fill([line_x, y + h - 1.5, line_w, 1.5], accent_soft);
    // Subtle inner accent halo directly under the top line
    draw.fill_gradient(
        [core_x, y + 1.5, core_w, 10.0],
        mul_alpha(wh.accent_argb, alpha * 0.20),
        0x0000_0000,
    );
    for &(dx, dy) in &[
        (line_x, y + 0.75),
        (line_x + line_w, y + 0.75),
        (line_x, y + h - 0.75),
        (line_x + line_w, y + h - 0.75),
    ] {
        draw.quad(
            [[dx, dy - 2.6], [dx + 2.6, dy], [dx, dy + 2.6], [dx - 2.6, dy]],
            accent_hi,
        );
    }

    // Row 1: Status Pill (ZONE CALME / ZONE PVP) + Biome Tier Pill (PALIER X / TIER X) — NO "THE WILDS"!
    let (badge_txt, badge_bg, badge_fg, badge_border) = if wh.pvp_enabled {
        (
            crate::i18n::tr(fr, "⚔ ZONE PVP · EXTRACTION 3s", "⚔ PVP ZONE · 3s EXTRACTION"),
            0xD696_1C20,
            0xFFFF_EAEB,
            0xFFFF_5E63,
        )
    } else {
        (
            crate::i18n::tr(fr, "ZONE CALME", "SAFE ZONE"),
            0xD019_6C3B,
            0xFFE2_FFEC,
            0xFF4A_DE80,
        )
    };
    let tier_num = wh.biome_tier.clamp(1, 5);
    let tier_txt = if fr {
        format!("PALIER {tier_num}")
    } else {
        format!("TIER {tier_num}")
    };
    let bw = scaled_text_width(draw, badge_txt, 0.64, true) + 9.0;
    let tw_p = scaled_text_width(draw, &tier_txt, 0.64, true) + 8.0;
    let row1_w = bw + 6.0 + tw_p;
    let r1x = x + ((w - row1_w) * 0.5).floor();
    draw.fill([r1x, y + 5.0, bw, 10.5], mul_alpha(badge_bg, alpha));
    draw_rect_outline(draw, [r1x, y + 5.0, bw, 10.5], 0.75, mul_alpha(badge_border, alpha * 0.85));
    draw_scaled_text(draw, badge_txt, [r1x + 4.5, y + 6.8], 0.64, mul_alpha(badge_fg, alpha), true, false);

    let tpx = r1x + bw + 6.0;
    draw.fill([tpx, y + 5.0, tw_p, 10.5], mul_alpha(0xCC14_1C2E, alpha));
    draw_rect_outline(draw, [tpx, y + 5.0, tw_p, 10.5], 0.75, mul_alpha(wh.accent_argb, alpha * 0.90));
    draw_scaled_text(draw, &tier_txt, [tpx + 4.0, y + 6.8], 0.64, mul_alpha(BX_TEXT_WHITE, alpha), true, false);

    // Row 2: Hero Bold Biome Title
    let title_x = x + ((w - title_w) * 0.5).floor();
    draw_scaled_text(
        draw,
        &biome_title,
        [title_x, y + 18.0],
        title_scale,
        mul_alpha(BX_TEXT_WHITE, alpha),
        true,
        true,
    );

    // Row 3: Concise Localized Benefits Subtitle (word-wrapped cleanly, zero "...")
    for (li, line) in ben_lines.iter().enumerate() {
        let lw = scaled_text_width(draw, line, 0.74, false);
        let ben_x = x + ((w - lw) * 0.5).floor();
        draw_scaled_text(
            draw,
            line,
            [ben_x, y + 36.5 + li as f32 * 9.0],
            0.74,
            mul_alpha(0xFFD6_E0F2, alpha),
            false,
            true,
        );
    }

    // Row 4: Native Item Loot Chips (`draw_item_id`)
    if !chip_entries.is_empty() {
        let mut cx = x + ((w - chips_total_w) * 0.5).max(8.0).floor();
        let cy = y + 49.5 + ben_extra_h;
        for (item_id, lbl, cw) in chip_entries {
            if cx + cw > x + w - 6.0 {
                break;
            }
            draw.fill([cx, cy, cw, 16.0], mul_alpha(0xBE10_1624, alpha));
            draw_rect_outline(draw, [cx, cy, cw, 16.0], 0.80, mul_alpha(wh.accent_argb, alpha * 0.85));
            if alpha >= 0.25 {
                draw_item_id(host, draw, &item_id, [cx + 2.0, cy + 1.5], 12.5);
            }
            draw_scaled_text(
                draw,
                &lbl,
                [cx + 16.0, cy + 4.6],
                0.70,
                mul_alpha(BX_TEXT_WHITE, alpha),
                false,
                true,
            );
            cx += cw + 4.0;
        }
    }
}

fn render_wilds_transit_overlay(draw: &mut dyn DrawContext, tr: &WildsTransitSnapshot, sw: f32, sh: f32) {
    let w = 276.0f32.min(sw - 24.0);
    let h = 72.0;
    let x = ((sw - w) * 0.5).floor();
    let y = (sh * 0.30).floor().max(42.0);

    draw.fill([x, y, w, h], 0xE20A0C1E);
    draw.fill([x, y, w, 2.5], BX_VIOLET);
    draw.fill([x, y + h - 2.0, w, 2.0], BX_CYAN);
    draw_rect_outline(draw, [x, y, w, h], 1.0, 0xCC7064B8);

    let hw = scaled_text_width(draw, &tr.headline, 1.10, true);
    draw_scaled_text(draw, &tr.headline, [x + ((w - hw) * 0.5).floor(), y + 9.0], 1.10, BX_TEXT_WHITE, true, true);

    let sub = truncate_str(&tr.subtitle, 56);
    let sub_w = scaled_text_width(draw, &sub, 0.76, false);
    draw_scaled_text(draw, &sub, [x + ((w - sub_w) * 0.5).floor(), y + 25.0], 0.76, 0xFFC8D4F0, false, true);

    let ret = format!("Retour sky-drop : {}", tr.returning_biome);
    let ret_w = scaled_text_width(draw, &ret, 0.78, false);
    draw_scaled_text(draw, &ret, [x + ((w - ret_w) * 0.5).floor(), y + 38.0], 0.78, BX_CYAN, false, true);

    let bar_x = x + 16.0;
    let bar_y = y + 53.0;
    let bar_w = w - 32.0;
    draw.fill([bar_x, bar_y, bar_w, 7.0], 0xCC060812);
    let fill_w = (bar_w - 2.0) * tr.progress.clamp(0.0, 1.0);
    if fill_w > 0.5 {
        draw.fill([bar_x + 1.0, bar_y + 1.0, fill_w, 5.0], BX_VIOLET);
    }
    draw_rect_outline(draw, [bar_x, bar_y, bar_w, 7.0], 0.85, 0xAA8880D4);
}

fn render_achievement_toast(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    ach: &AchievementToast,
    sw: f32,
    top_y: f32,
    ticks_left: u16,
) {
    let elapsed = ACHIEVEMENT_TOAST_DURATION_TICKS.saturating_sub(ticks_left);
    let slide = if elapsed < 10 {
        let t = (f32::from(elapsed) + 1.0) / 10.0;
        1.0 - (1.0 - t) * (1.0 - t)
    } else if ticks_left < 14 {
        let t = f32::from(ticks_left) / 14.0;
        t * t
    } else {
        1.0
    };
    if slide <= 0.02 {
        return;
    }
    let w = 156.0f32.min(sw - 12.0);
    let h = 34.0;
    let x = (sw - (w + 4.0) * slide).floor();
    let y = top_y.min(180.0);

    let (eyebrow, accent) = match ach.frame {
        AchievementFrame::Task => ("Succès débloqué !", BX_GOLD),
        AchievementFrame::Goal => ("Objectif atteint !", BX_SAFE_GREEN),
        AchievementFrame::Challenge => ("Défi accompli !", BX_VIOLET),
    };

    draw.fill([x, y, w, h], 0xE6141722);
    draw_rect_outline(draw, [x, y, w, h], 1.0, accent);
    draw.fill([x + 1.0, y + 1.0, 2.5, h - 2.0], accent);
    draw.fill([x + 6.0, y + 6.0, 22.0, 22.0], 0xCC0C0E16);
    draw_rect_outline(draw, [x + 6.0, y + 6.0, 22.0, 22.0], 0.85, accent);
    draw_item_id(host, draw, &ach.icon_item, [x + 9.0, y + 9.0], 16.0);

    draw_scaled_text(draw, eyebrow, [x + 32.0, y + 5.0], 0.68, accent, true, true);
    draw_scaled_text(
        draw,
        &truncate_str(&ach.title, 22),
        [x + 32.0, y + 14.5],
        0.78,
        BX_TEXT_WHITE,
        true,
        true,
    );
    draw_scaled_text(
        draw,
        &truncate_str(&ach.description, 26),
        [x + 32.0, y + 24.0],
        0.62,
        0xFFBCC6DA,
        false,
        true,
    );
}

fn render_channel_bar(draw: &mut dyn DrawContext, ch: &ChannelBarSnapshot, sw: f32, sh: f32) {
    let w = 192.0f32.min(sw - 24.0);
    let h = 23.0;
    let x = ((sw - w) * 0.5).floor();
    let y = (sh - 76.0).max(96.0);

    draw.fill([x, y, w, h], 0xD2120E18);
    draw_rect_outline(draw, [x, y, w, h], 1.0, BX_AMBER);
    draw_scaled_text(draw, &truncate_str(&ch.label, 28), [x + 6.0, y + 3.5], 0.74, BX_TEXT_WHITE, false, true);

    let rem = format!("{:.1}s", f32::from(ch.remaining_tenths) / 10.0);
    let rw = scaled_text_width(draw, &rem, 0.74, true);
    draw_scaled_text(draw, &rem, [x + w - rw - 6.0, y + 3.5], 0.74, BX_AMBER, true, true);

    let bx = x + 6.0;
    let by = y + 14.0;
    let bw = w - 12.0;
    draw.fill([bx, by, bw, 5.0], 0xBB080810);
    let fw = (bw - 1.0) * ch.progress.clamp(0.0, 1.0);
    if fw > 0.5 {
        draw.fill([bx + 0.5, by + 0.5, fw, 4.0], BX_CYAN);
    }
}

trait AddPad {
    fn add_pad(self, pad: f32) -> f32;
}
impl AddPad for f32 {
    fn add_pad(self, pad: f32) -> f32 {
        self + pad
    }
}

// =========================================================================
// 3D GPU OVERLAYS (`Hooks::render_level_stage` -> `WorldDrawContext`)
// =========================================================================

/// Draws the frame's world overlays. `cam_look` is the camera's heading and pitch in degrees
/// when the engine has them, for the quest guide's arrow.
pub fn render_world_overlay(
    event: &mut RenderLevelStageEvent<'_>,
    overlay: &WorldOverlaySync,
    cam_look: Option<(f32, f32)>,
    wilds_waypoint: Option<&WildsWaypointSync>,
) {
    if event.stage != RenderLevelStage::AfterTranslucentBlocks {
        return;
    }
    let cam = event.view.camera;
    let time_s = (event.view.game_time as f64 + event.view.partial_tick as f64) * 0.05;
    let mut quads: Vec<WorldQuad> = Vec::new();
    let mut lines: Vec<WorldLine> = Vec::new();

    // 1. The quest guide: chevrons to the target, its halo, the pointer and the arrow.
    if horizon_os::minefactory_options().quest_guide_3d
        && let Some(ref wp) = overlay.quest_waypoint
    {
        quest_guide::push_quest_guide(&mut quads, &mut lines, cam, cam_look, wp, time_s);
    }

    // 1b. Wilds-Only 3D GPU Sky Beacon + Pulsing Ground Diamond Ring (`death` / `drop` / `star` / `wonder`)
    if let Some(wp) = wilds_waypoint {
        let [tx, ty, tz] = wp.target;
        let _ = event.draw.beam(&WorldBeam::new(
            [tx, ty.max(1.0), tz],
            128,
            wp.accent_argb,
            WorldDepth::Tested,
        ));
        let dist = (tx - cam[0]).hypot(tz - cam[2]);
        let r = 1.2 + 0.35 * (time_s * 4.5).sin().abs();
        let ring_y = ty + 0.25;
        let p0 = [tx, ring_y, tz - r];
        let p1 = [tx + r, ring_y, tz];
        let p2 = [tx, ring_y, tz + r];
        let p3 = [tx - r, ring_y, tz];
        let depth = if dist <= 160.0 {
            WorldDepth::ThroughWalls
        } else {
            WorldDepth::Tested
        };
        let fill_col = (0x54 << 24) | (wp.accent_argb & 0x00FF_FFFF);
        quads.push(WorldQuad::new([p0, p1, p2, p3], fill_col, depth));
        quads.push(WorldQuad::new([p3, p2, p1, p0], fill_col, depth));
        for (a, b) in [(p0, p1), (p1, p2), (p2, p3), (p3, p0)] {
            lines.push(WorldLine::new(a, b, wp.accent_argb, 2.8, depth));
        }
    }

    // 2. Reactor & Battery Plan Mode 3D Ghost Blocks + Pulsing RED Misplaced Block Alert!
    let pulse = 0.55 + 0.45 * (time_s * 6.0).sin().abs();
    for g in overlay.guide_ghosts.iter().take(240) {
        let bx = g.pos[0] as f64;
        let by = g.pos[1] as f64;
        let bz = g.pos[2] as f64;
        let d2 = (bx - cam[0]).powi(2) + (bz - cam[2]).powi(2);
        if d2 > 64.0 * 64.0 {
            continue;
        }
        let (fill_col, line_col, depth) = match g.kind {
            3 => {
                // Wrong block in the way: bright pulsing RED through walls!
                let a = (110.0 + pulse * 100.0) as u32;
                ((a << 24) | 0x00FF2A2A, 0xFFFF4A4A, WorldDepth::ThroughWalls)
            }
            2 => (0x36F2C94C, 0xCCF2C94C, WorldDepth::Tested), // Battery Cell gold ghost
            1 => (0x283FD0F0, 0xB83FD0F0, WorldDepth::Tested), // Reactor Glass cyan ghost
            _ => (0x34467EE6, 0xCC689CF2, WorldDepth::Tested), // Reactor Frame blue ghost
        };
        if g.kind == 3 || quads.len() < 900 {
            push_cube_faces(&mut quads, [bx, by, bz], if g.kind == 3 { 1.03 } else { 0.96 }, fill_col, depth);
        }
        push_box_wireframe(&mut lines, [bx, by, bz], if g.kind == 3 { 1.04 } else { 0.98 }, line_col, if g.kind == 3 { 3.0 } else { 1.6 }, depth);
    }

    // 3. Particle Collider 4-Laser Volumetric Beams & Isotope Comet Sky Beam
    for &(from, to, col) in &overlay.beams {
        if (to[1] - from[1]).abs() > 20.0 {
            let _ = event.draw.beam(&WorldBeam::new(from, 96, col, WorldDepth::Tested));
        } else {
            push_volumetric_laser_beam(&mut quads, &mut lines, from, to, col, time_s);
        }
    }

    // 4. Ore Lens 3D Vein Outlines (`WorldDepth::ThroughWalls`)
    for &(opos, col) in overlay.ore_highlights.iter().take(48) {
        push_box_wireframe(
            &mut lines,
            [opos[0] as f64, opos[1] as f64, opos[2] as f64],
            1.01,
            col,
            2.4,
            WorldDepth::ThroughWalls,
        );
    }

    if !quads.is_empty() {
        let _ = event.draw.quads(&quads);
    }
    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
}

fn push_volumetric_laser_beam(
    quads: &mut Vec<WorldQuad>,
    lines: &mut Vec<WorldLine>,
    from: [f64; 3],
    to: [f64; 3],
    col: u32,
    time_s: f64,
) {
    let dir = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len < 0.01 {
        return;
    }
    let fwd = [dir[0] / len, dir[1] / len, dir[2] / len];
    let up_ref = if fwd[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u_raw = [
        fwd[1] * up_ref[2] - fwd[2] * up_ref[1],
        fwd[2] * up_ref[0] - fwd[0] * up_ref[2],
        fwd[0] * up_ref[1] - fwd[1] * up_ref[0],
    ];
    let u_len = (u_raw[0] * u_raw[0] + u_raw[1] * u_raw[1] + u_raw[2] * u_raw[2]).sqrt().max(1e-6);
    let u = [u_raw[0] / u_len, u_raw[1] / u_len, u_raw[2] / u_len];
    let v = [
        u[1] * fwd[2] - u[2] * fwd[1],
        u[2] * fwd[0] - u[0] * fwd[2],
        u[0] * fwd[1] - u[1] * fwd[0],
    ];

    let rgb = col & 0x00FFFFFF;
    let pulse = 0.92 + 0.08 * (time_s * 12.0).sin();

    // 3 massive volumetric square-prism shells when Collider is ACTIVE:
    // outer plasma aura `0.84` wide, solid beam body `0.54` wide, blazing white-pink core `0.26` wide!
    let layers: [(f64, u32); 3] = [
        (0.42 * pulse, 0x4200_0000 | rgb),
        (0.27 * pulse, 0xAC00_0000 | rgb),
        (0.13 * pulse, 0xF6FF_ECFF),
    ];
    let pt = |base: [f64; 3], su: f64, sv: f64| -> [f64; 3] {
        [
            base[0] + u[0] * su + v[0] * sv,
            base[1] + u[1] * su + v[1] * sv,
            base[2] + u[2] * su + v[2] * sv,
        ]
    };

    for (r, lcol) in layers {
        let a0 = pt(from, -r, -r);
        let a1 = pt(from, r, -r);
        let a2 = pt(from, r, r);
        let a3 = pt(from, -r, r);
        let b0 = pt(to, -r, -r);
        let b1 = pt(to, r, -r);
        let b2 = pt(to, r, r);
        let b3 = pt(to, -r, r);
        // Push outward-facing prism sides (+v, -v, +u, -u) + reverse faces for guaranteed double-sided visibility
        let faces = [
            [a2, b2, b3, a3],
            [a0, b0, b1, a1],
            [a1, b1, b2, a2],
            [a3, b3, b0, a0],
        ];
        for f in faces {
            quads.push(WorldQuad::new(f, lcol, WorldDepth::Tested));
            quads.push(WorldQuad::new([f[3], f[2], f[1], f[0]], lcol, WorldDepth::Tested));
        }
    }
    // Traveling plasma surge rings moving from Laser cannon (`from`) into the Collider (`to`)
    for ring_i in 0..2 {
        let t_frac = ((time_s * 1.45 + ring_i as f64 * 0.5).fract()) * 0.72 + 0.14;
        let ring_pos = [
            from[0] + dir[0] * t_frac - 0.5,
            from[1] + dir[1] * t_frac - 0.5,
            from[2] + dir[2] * t_frac - 0.5,
        ];
        push_cube_faces(quads, ring_pos, 0.58 * pulse, 0x58FF_D0F4, WorldDepth::Tested);
    }
    // Massive glowing plasma convergence core at Collider impact center (`to`)
    push_cube_faces(
        quads,
        [to[0] - 0.5, to[1] - 0.5, to[2] - 0.5],
        0.78 * pulse,
        0x6600_0000 | rgb,
        WorldDepth::Tested,
    );
    push_cube_faces(
        quads,
        [to[0] - 0.5, to[1] - 0.5, to[2] - 0.5],
        0.46 * pulse,
        0xD8FF_ECFF,
        WorldDepth::Tested,
    );
    // Crisp high-distance beam centerlines
    lines.push(WorldLine::new(from, to, col, 8.0, WorldDepth::Tested));
    lines.push(WorldLine::new(from, to, 0xFFFFFFFF, 3.6, WorldDepth::Tested));
}

fn push_cube_faces(out: &mut Vec<WorldQuad>, origin: [f64; 3], size: f64, color: u32, depth: WorldDepth) {
    let pad = (1.0 - size) * 0.5;
    let x0 = origin[0] + pad;
    let y0 = origin[1] + pad;
    let z0 = origin[2] + pad;
    let x1 = x0 + size;
    let y1 = y0 + size;
    let z1 = z0 + size;
    // Top, Bottom, North, South, West, East
    out.push(WorldQuad::new([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], color, depth));
    out.push(WorldQuad::new([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], color, depth));
    out.push(WorldQuad::new([[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]], color, depth));
    out.push(WorldQuad::new([[x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [x0, y0, z1]], color, depth));
    out.push(WorldQuad::new([[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]], color, depth));
    out.push(WorldQuad::new([[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], color, depth));
}

fn push_box_wireframe(
    out: &mut Vec<WorldLine>,
    origin: [f64; 3],
    size: f64,
    color: u32,
    width: f32,
    depth: WorldDepth,
) {
    let pad = (1.0 - size) * 0.5;
    let x0 = origin[0] + pad;
    let y0 = origin[1] + pad;
    let z0 = origin[2] + pad;
    let x1 = x0 + size;
    let y1 = y0 + size;
    let z1 = z0 + size;
    let edges = [
        ([x0, y0, z0], [x1, y0, z0]),
        ([x1, y0, z0], [x1, y0, z1]),
        ([x1, y0, z1], [x0, y0, z1]),
        ([x0, y0, z1], [x0, y0, z0]),
        ([x0, y1, z0], [x1, y1, z0]),
        ([x1, y1, z0], [x1, y1, z1]),
        ([x1, y1, z1], [x0, y1, z1]),
        ([x0, y1, z1], [x0, y1, z0]),
        ([x0, y0, z0], [x0, y1, z0]),
        ([x1, y0, z0], [x1, y1, z0]),
        ([x1, y0, z1], [x1, y1, z1]),
        ([x0, y0, z1], [x0, y1, z1]),
    ];
    for (a, b) in edges {
        out.push(WorldLine::new(a, b, color, width, depth));
    }
}

#[allow(dead_code)]
const _KEEP_RED: u32 = BX_DANGER_RED;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wilds_countdown_and_alpha_envelope_helpers_are_exact() {
        assert_eq!(format_countdown(10_800), "03:00:00");
        assert_eq!(format_countdown(3661), "01:01:01");
        assert_eq!(format_countdown(65), "01:05");
        assert_eq!(format_countdown(0), "00:00");

        assert_eq!(mul_alpha(0xFF11_2233, 1.0), 0xFF11_2233);
        assert_eq!(mul_alpha(0xFF11_2233, 0.0), 0x0011_2233);
        assert_eq!(mul_alpha(0x80AA_BBCC, 0.5), 0x40AA_BBCC);

        assert_eq!(touch_top_clearance(false, 0.0, 0.0, 5.0), 5.0);
        assert_eq!(touch_top_clearance(true, 0.0, 0.0, 5.0), 34.0);
        assert_eq!(touch_top_clearance(false, 283.0, 0.16, 4.0), 4.0);
        assert_eq!(touch_top_clearance(true, 283.0, 0.16, 4.0), 46.0);
        assert_eq!(touch_top_clearance(true, 262.0, 0.12, 4.0), 34.0);
        assert_eq!(touch_top_clearance(true, 283.0, f32::NAN, 4.0), 34.0);
        assert_eq!(alert_banner_badge_label(true, true), "⚠ ALERTE SERVEUR");
        assert_eq!(alert_banner_badge_label(true, false), "⚠ SERVER ALERT");
        assert_eq!(alert_banner_badge_label(false, true), "ℹ INFO RESET");
        assert_eq!(alert_banner_badge_label(false, false), "ℹ RESET NOTICE");
    }

    #[test]
    fn wilds_biome_banner_labels_are_localized_and_omit_wilds_eyebrow() {
        for idx in 0..7u8 {
            for fr in [true, false] {
                let name = crate::i18n::wilds_biome_name(idx, "", fr);
                let ben = crate::i18n::wilds_biome_benefits(idx, "", fr);
                assert!(!name.is_empty(), "empty biome name for idx {idx} fr={fr}");
                assert!(!ben.is_empty(), "empty biome benefits for idx {idx} fr={fr}");
                let upper = name.to_uppercase();
                assert!(!upper.contains("THE WILDS"), "biome name must not contain THE WILDS: {name}");
                assert!(!upper.contains("LE WILD"), "biome name must not contain LE WILD: {name}");
            }
        }
    }
}
