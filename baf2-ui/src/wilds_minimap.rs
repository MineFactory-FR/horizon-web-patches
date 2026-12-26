//! Lightweight, 100% Native Horizon Wilds Minimap (`baf2-ui`).
//!
//! Positioned top-left directly beneath the Island Power strip and fused with the Wilds biome
//! status footer (replacing any duplicate mini-badge).
//!
//! - Defaults to `Compact` (reduced badge-only map) and persists the player's choice across
//!   sessions/devices via `player_prefs.wilds_minimap_mode` (`UiAction::SetWildsMinimapMode`).
//! - Pressing `[M]` (`keybinds::KEY_WILDS_MINIMAP`) cycles:
//!   `Compact (0, reduced)` -> `Normal (1, local radar ±128 bl)` -> `Dezoom (2, global 1536×1536)` -> `Compact`.
//! - Never prints written relative directions (`"à droite"`, `"à gauche"`, `"devant"`, `"derrière"`):
//!   renders a sharp, high-contrast 60 FPS vector compass arrow pointing smoothly in the live
//!   relative heading toward the nearest monument and active waypoint.
//! - Zero `"..."` / `"…"` text truncation: panel width adapts dynamically to every row's real
//!   measured width and wraps cleanly at word boundaries on ultra-narrow viewports.

use crate::world_overlay::{
    HUD_KEYCAP_BG, HUD_KEYCAP_BORDER, HUD_MON_BG, HUD_MON_BORDER, HUD_MON_INSET, era_monitor_accent,
    format_countdown,
};
use crate::{
    BX_AMBER, BX_DANGER_RED, BX_TEXT_WHITE, draw_item_id, draw_rect_outline, draw_scaled_text,
    scaled_text_width,
};
use horizon_baf2_proto::wilds_map::BiomeMap;
use horizon_baf2_proto::{
    WILDS_HALF_SIZE, WildsHudSnapshot, WildsMarkerKind, WildsMinimapMarker, WildsWaypointSync,
    tier_short_code, wilds_biome_is_pvp, wilds_biome_key_items, wilds_biome_map_color,
    wilds_minimap_display_item,
};
use mod_api::{ClientHost, DrawContext};

/// Half-span of the Normal local radar in world blocks (`256×256` area centered on player).
const LOCAL_HALF_BLOCKS: f32 = 128.0;
/// Resolution of the Normal local biome grid (`28×28` cells).
const LOCAL_GRID: usize = 28;
/// Resolution of the Global Dezoom biome grid (`48×48` cells covering `1536×1536`).
const GLOBAL_GRID: usize = 48;

/// Display mode of the native Wilds minimap cycled by `[M]` and persisted in SQLite `player_prefs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WildsMinimapMode {
    /// Reduced/collapsed map (compact status card with live directional arrow — DEFAULT).
    #[default]
    Compact,
    /// Local tactical radar (`±128` blocks centered on player).
    Normal,
    /// Full global `1536×1536` Wilds world overview with biome signature item icons.
    Dezoom,
}

impl WildsMinimapMode {
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Normal,
            2 => Self::Dezoom,
            _ => Self::Compact,
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Compact => 0,
            Self::Normal => 1,
            Self::Dezoom => 2,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Compact => Self::Normal,
            Self::Normal => Self::Dezoom,
            Self::Dezoom => Self::Compact,
        }
    }

    pub const fn badge(self, fr: bool) -> &'static str {
        match (self, fr) {
            (Self::Compact, true) => "CARTE",
            (Self::Compact, false) => "MAP",
            (Self::Normal, _) => "RADAR",
            (Self::Dezoom, true) => "MONDE",
            (Self::Dezoom, false) => "WORLD",
        }
    }
}

/// Coalesced horizontal terrain run (`row`, `col_start`, `col_len`, `argb`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MapSpan {
    row: u8,
    col: u8,
    len: u8,
    argb: u32,
}

/// Cached Wilds terrain & biome-centroid data rebuilt lazily on seed change or 4-block movement.
#[derive(Clone, Debug, Default)]
pub struct WildsMinimapCache {
    seed: Option<i64>,
    map: Option<BiomeMap>,
    global_spans: Vec<MapSpan>,
    /// World `[x, z]` centroids for each of the 7 biomes (computed once per cycle for Dezoom icons).
    biome_centroids: [Option<[f32; 2]>; 7],
    local_anchor: Option<[i32; 2]>,
    local_spans: Vec<MapSpan>,
}

impl WildsMinimapCache {
    /// Ensures the `BiomeMap` and global `48×48` span cache match `seed`.
    pub fn ensure_seed(&mut self, seed: i64) {
        if self.seed == Some(seed) && self.map.is_some() {
            return;
        }
        let (bmap, _) = BiomeMap::draw(seed);
        let half = WILDS_HALF_SIZE as f32;
        let full = half * 2.0;
        let step = full / GLOBAL_GRID as f32;

        let mut grid = [0u8; GLOBAL_GRID * GLOBAL_GRID];
        let mut sum_x = [0.0f64; 7];
        let mut sum_z = [0.0f64; 7];
        let mut cnt = [0u32; 7];

        for row in 0..GLOBAL_GRID {
            let wz = -half + (row as f32 + 0.5) * step;
            for col in 0..GLOBAL_GRID {
                let wx = -half + (col as f32 + 0.5) * step;
                let b = bmap.biome(wx.round() as i32, wz.round() as i32).min(6);
                grid[row * GLOBAL_GRID + col] = b;
                let bi = usize::from(b);
                sum_x[bi] += f64::from(wx);
                sum_z[bi] += f64::from(wz);
                cnt[bi] += 1;
            }
        }

        let mut centroids = [None; 7];
        for b in 0..7 {
            if cnt[b] > 0 {
                centroids[b] = Some([
                    (sum_x[b] / f64::from(cnt[b])) as f32,
                    (sum_z[b] / f64::from(cnt[b])) as f32,
                ]);
            }
        }

        self.global_spans = build_spans(&grid, GLOBAL_GRID);
        self.biome_centroids = centroids;
        self.map = Some(bmap);
        self.seed = Some(seed);
        self.local_anchor = None;
        self.local_spans.clear();
    }

    /// Recomputes the sliding `28×28` local radar grid ONLY when the player moves `>= 4` blocks
    /// from the last cached anchor.
    fn ensure_local(&mut self, seed: i64, px: f32, pz: f32) -> [f32; 2] {
        self.ensure_seed(seed);
        // Snap anchor to a 4-block grid to prevent shimmering while walking!
        let ax = (px / 4.0).round() as i32 * 4;
        let az = (pz / 4.0).round() as i32 * 4;
        if self.local_anchor == Some([ax, az]) && !self.local_spans.is_empty() {
            return [ax as f32, az as f32];
        }
        let Some(ref bmap) = self.map else {
            return [ax as f32, az as f32];
        };
        let step = (LOCAL_HALF_BLOCKS * 2.0) / LOCAL_GRID as f32;
        let mut grid = [0u8; LOCAL_GRID * LOCAL_GRID];
        let half_world = WILDS_HALF_SIZE as f32;
        for row in 0..LOCAL_GRID {
            let wz = (az as f32 - LOCAL_HALF_BLOCKS) + (row as f32 + 0.5) * step;
            for col in 0..LOCAL_GRID {
                let wx = (ax as f32 - LOCAL_HALF_BLOCKS) + (col as f32 + 0.5) * step;
                if wx.abs() > half_world || wz.abs() > half_world {
                    grid[row * LOCAL_GRID + col] = 255; // Out-of-bounds dark rim
                } else {
                    grid[row * LOCAL_GRID + col] = bmap.biome(wx.round() as i32, wz.round() as i32).min(6);
                }
            }
        }
        self.local_spans = build_spans(&grid, LOCAL_GRID);
        self.local_anchor = Some([ax, az]);
        [ax as f32, az as f32]
    }
}

/// Coalesces a `side × side` biome grid into horizontal run-length spans, darkening biome borders
/// and highlighting Calm <-> PvP frontiers in crimson so players immediately read PvP boundaries.
fn build_spans(grid: &[u8], side: usize) -> Vec<MapSpan> {
    let mut spans = Vec::with_capacity(side * 3);
    for row in 0..side {
        let mut col = 0;
        let mut run_col = 0usize;
        let mut run_argb = 0u32;
        while col < side {
            let b = grid[row * side + col];
            let argb = cell_color(grid, side, row, col, b);
            if col == 0 {
                run_col = 0;
                run_argb = argb;
            } else if argb != run_argb {
                spans.push(MapSpan {
                    row: row as u8,
                    col: run_col as u8,
                    len: (col - run_col) as u8,
                    argb: run_argb,
                });
                run_col = col;
                run_argb = argb;
            }
            col += 1;
        }
        if side > 0 {
            spans.push(MapSpan {
                row: row as u8,
                col: run_col as u8,
                len: (side - run_col) as u8,
                argb: run_argb,
            });
        }
    }
    spans
}

fn cell_color(grid: &[u8], side: usize, row: usize, col: usize, b: u8) -> u32 {
    if b == 255 {
        return 0xEE0B_0E16;
    }
    let pvp = wilds_biome_is_pvp(b);
    let mut touches_pvp_border = false;
    let mut touches_other_biome = false;
    let neighbors = [
        (row > 0).then(|| (row - 1, col)),
        (row + 1 < side).then(|| (row + 1, col)),
        (col > 0).then(|| (row, col - 1)),
        (col + 1 < side).then(|| (row, col + 1)),
    ];
    for nb in neighbors.into_iter().flatten() {
        let nb_b = grid[nb.0 * side + nb.1];
        if nb_b == 255 || nb_b == b {
            continue;
        }
        touches_other_biome = true;
        if wilds_biome_is_pvp(nb_b) != pvp {
            touches_pvp_border = true;
        }
    }
    let base = wilds_biome_map_color(b);
    if touches_pvp_border && pvp {
        // Crisp crimson edge along the PvP frontier
        return blend_argb(base, 0xFFFF_4545, 0.58);
    }
    if touches_other_biome {
        return darken_argb(base, 0.78);
    }
    // Subtle horizontal topographic banding preserves full horizontal RLE span coalescing
    // (~10x fewer quads than a per-column checkerboard) while keeping a crisp cartographic feel.
    if (row >> 1) & 1 == 1 {
        darken_argb(base, 0.95)
    } else {
        base
    }
}

fn darken_argb(argb: u32, factor: f32) -> u32 {
    let a = (argb >> 24) & 0xFF;
    let r = (((argb >> 16) & 0xFF) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let g = (((argb >> 8) & 0xFF) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let b = ((argb & 0xFF) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

fn blend_argb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let mix = |shift: u32| -> u32 {
        let va = ((a >> shift) & 0xFF) as f32;
        let vb = ((b >> shift) & 0xFF) as f32;
        (va * inv + vb * t).round().clamp(0.0, 255.0) as u32
    };
    (0xFF << 24) | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// Computes the relative clockwise turn angle in `[0, 360)` degrees from the player's facing
/// `player_yaw_deg` (Minecraft convention: `0 = +Z`, `90 = -X`, `180 = -Z`, `270 = +X`) toward
/// target offset `(dx, dz)`.
/// - `0°` = straight ahead
/// - `90°` = player's right
/// - `180°` = behind
/// - `270°` = player's left
pub(crate) fn relative_heading_deg(dx: f32, dz: f32, player_yaw_deg: f32) -> f32 {
    let bearing = (-dx).atan2(dz).to_degrees();
    (bearing - player_yaw_deg).rem_euclid(360.0)
}

/// Converts a relative clockwise heading angle (`0°` = ahead/up, `90°` = right, `180°` = down,
/// `270°` = left) into a unit screen-space direction vector `[fx, fy]` (`+x` right, `+y` down).
pub(crate) fn heading_screen_vec(rel_deg: f32) -> [f32; 2] {
    let rad = rel_deg.to_radians();
    [rad.sin(), -rad.cos()]
}

/// Strips any legacy written direction suffix (`", devant"`, `", à droite"`, `", à gauche"`,
/// `", derrière"`, `", dev. dr."`, `", arr. g."`, etc.) from a monument hint string so no text
/// direction ever appears on the Wilds minimap or compact card.
pub(crate) fn strip_written_direction(hint: &str) -> String {
    let trimmed = hint.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_dir = match trimmed.rsplit_once(',') {
        Some((head, tail)) => {
            let t = tail.trim().to_ascii_lowercase();
            let is_dir = matches!(
                t.as_str(),
                "devant"
                    | "derrière"
                    | "derriere"
                    | "à droite"
                    | "a droite"
                    | "à gauche"
                    | "a gauche"
                    | "dev. dr."
                    | "dev. g."
                    | "arr. dr."
                    | "arr. g."
                    | "ahead"
                    | "behind"
                    | "right"
                    | "left"
            );
            if is_dir { head.trim() } else { trimmed }
        }
        None => trimmed,
    };
    without_dir.replace(" : ", " · ")
}

/// Wraps `text` cleanly at word boundaries to fit within `max_px` without EVER appending `"..."`
/// or `"…"`! Single tokens wider than `max_px` stay whole so no character is dropped.
pub(crate) fn wrap_words_no_ellipsis<F>(text: &str, max_px: f32, mut measure: F) -> Vec<String>
where
    F: FnMut(&str) -> f32,
{
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if !max_px.is_finite() || max_px <= 0.0 || measure(trimmed) <= max_px {
        return vec![trimmed.to_owned()];
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in trimmed.split_whitespace() {
        if cur.is_empty() {
            cur.push_str(word);
        } else {
            let candidate = format!("{cur} {word}");
            if measure(&candidate) <= max_px {
                cur = candidate;
            } else {
                lines.push(cur);
                cur = word.to_owned();
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Structured footer extra row (optional live 60 FPS directional compass arrow + wrapped text lines).
struct FooterExtraRow {
    color: u32,
    bold: bool,
    scale: f32,
    /// `Some((accent_argb, Some(rel_deg)))` = live directional arrow;
    /// `Some((accent_argb, None))` = arrived beacon diamond; `None` = plain text row.
    compass: Option<(u32, Option<f32>)>,
    raw_text: String,
    lines: Vec<String>,
}

/// Renders the native Wilds minimap (or reduced compact card when `Compact` / disabled in options)
/// at top-left `(x, y)` as the unified Wilds HUD block (absorbing the Core Tier chip so only one
/// clean industrial monitor sits top-left). Returns `(panel_width, total_height_consumed)`.
#[allow(clippy::too_many_arguments)]
pub fn render_wilds_minimap(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    wh: &WildsHudSnapshot,
    cache: &mut WildsMinimapCache,
    mode: WildsMinimapMode,
    minimap_enabled: bool,
    core_tier: u32,
    x: f32,
    y: f32,
    tick_counter: u32,
) -> (f32, f32) {
    let [sw, sh] = draw.size();
    let fr = crate::i18n::client_is_french(host);
    let show_canvas = minimap_enabled && mode != WildsMinimapMode::Compact;

    let map_side: f32 = if !show_canvas {
        0.0
    } else if mode == WildsMinimapMode::Dezoom {
        if sh < 255.0 { 98.0 } else if sh < 320.0 { 116.0 } else { 130.0 }
    } else if sh < 255.0 {
        84.0
    } else if sh < 320.0 {
        102.0
    } else {
        118.0
    };

    let cam = host.camera();
    let player_x = cam.as_ref().map_or(0.0, |c| c.position[0] as f32);
    let player_z = cam.as_ref().map_or(0.0, |c| c.position[2] as f32);
    let player_yaw = cam.as_ref().map_or(180.0, |c| c.yaw);

    // --- Prepare ALL footer content BEFORE computing panel_w (ZERO `"..."` truncation!) ---
    let biome_lbl = crate::i18n::wilds_biome_name(wh.biome_index, &wh.biome_name, fr);
    let (pill_txt, pill_bg, pill_fg) = if wh.pvp_enabled {
        ("PVP", 0xD49E_1E1E, 0xFFFF_D8D6)
    } else if fr {
        ("CALME", 0xD41B_6E36, 0xFFD9_FFE4)
    } else {
        ("SAFE", 0xD41B_6E36, 0xFFD9_FFE4)
    };
    let pill_w = scaled_text_width(draw, pill_txt, 0.62, true) + 6.0;
    let tier_chip = format!("T{}", tier_short_code(core_tier));
    let tier_accent = era_monitor_accent(core_tier);
    let tier_chip_w = scaled_text_width(draw, &tier_chip, 0.62, true) + 6.0;
    let right_pills_w = tier_chip_w + 3.0 + pill_w;
    let biome_scale = 0.74f32;
    let biome_w = scaled_text_width(draw, &biome_lbl, biome_scale, true);

    let timer_str = format!("Reset {}", format_countdown(wh.reset_in_secs));
    let timer_w = scaled_text_width(draw, &timer_str, 0.66, false);
    let key_tag = if minimap_enabled {
        Some(format!(
            "[{}] {}",
            crate::keybinds::key_badge(crate::keybinds::KEY_WILDS_MINIMAP),
            mode.badge(fr)
        ))
    } else {
        None
    };
    let key_w = key_tag
        .as_deref()
        .map_or(0.0, |k| scaled_text_width(draw, k, 0.60, false) + 5.0);

    let mut extras: Vec<FooterExtraRow> = Vec::with_capacity(3);

    // 1. Active Waypoint row with crisp 60 FPS live directional compass arrow
    if let Some(ref wp) = wh.active_waypoint {
        let dx = wp.target[0] as f32 - player_x;
        let dz = wp.target[2] as f32 - player_z;
        let dist = dx.hypot(dz);
        let rel = if dist <= 8.0 {
            None
        } else {
            Some(relative_heading_deg(dx, dz, player_yaw))
        };
        let txt = if dist <= 8.0 {
            format!("{} · {}", wp.label, crate::i18n::tr(fr, "ici", "here"))
        } else {
            format!("{} · {} m", wp.label, dist.round() as u32)
        };
        extras.push(FooterExtraRow {
            color: wp.accent_argb,
            bold: true,
            scale: 0.66,
            compass: Some((wp.accent_argb, rel)),
            raw_text: txt,
            lines: Vec::new(),
        });
    }

    // 2. Nearest Monument row with crisp 60 FPS live directional compass arrow (ZERO written directions!)
    if let Some([mx_w, mz_w]) = wh.monument_target
        && !wh.monument_name.is_empty()
    {
        let dx = (mx_w as f32 + 0.5) - player_x;
        let dz = (mz_w as f32 + 0.5) - player_z;
        let dist = dx.hypot(dz);
        let (compass_angle, txt) = if dist <= 12.0 {
            (
                None,
                format!("{} · {}", wh.monument_name, crate::i18n::tr(fr, "ici", "here")),
            )
        } else {
            (
                Some(relative_heading_deg(dx, dz, player_yaw)),
                format!("{} · {} m", wh.monument_name, dist.round() as u32),
            )
        };
        extras.push(FooterExtraRow {
            color: 0xFFFF_E4A0,
            bold: false,
            scale: 0.66,
            compass: Some((0xFFFF_CA4A, compass_angle)),
            raw_text: txt,
            lines: Vec::new(),
        });
    } else if !wh.monument_hint.is_empty() {
        let clean = strip_written_direction(&wh.monument_hint);
        if !clean.is_empty() {
            extras.push(FooterExtraRow {
                color: 0xFFFF_E4A0,
                bold: false,
                scale: 0.66,
                compass: None,
                raw_text: clean,
                lines: Vec::new(),
            });
        }
    }

    // 3. Expedition Streak row
    if wh.streak > 0 {
        let pct = horizon_baf2_proto::wilds_streak_bonus_percent(wh.streak);
        let txt = if fr {
            format!("Série {} · butin +{} %", wh.streak, pct)
        } else {
            format!("Streak {} · loot +{}%", wh.streak, pct)
        };
        extras.push(FooterExtraRow {
            color: 0xFF9F_E0B0,
            bold: false,
            scale: 0.65,
            compass: None,
            raw_text: txt,
            lines: Vec::new(),
        });
    }

    // Compute exact dynamic panel width so NO text is clipped or truncated with `"..."`!
    const ARROW_SLOT_W: f32 = 13.5;
    let row1_need = 6.5 + biome_w + 6.0 + right_pills_w + 5.0;
    let row2_need = 6.5 + timer_w + if key_w > 0.0 { 6.0 + key_w } else { 0.0 } + 5.0;
    let mut needed_w = 138.0f32.max(map_side + 8.0).max(row1_need).max(row2_need);
    for row in &extras {
        let prefix_w = if row.compass.is_some() { ARROW_SLOT_W } else { 0.0 };
        let rw = 6.5 + prefix_w + scaled_text_width(draw, &row.raw_text, row.scale, row.bold) + 6.0;
        needed_w = needed_w.max(rw);
    }
    let max_panel_w = (sw - 8.0).max(138.0).min((sw * 0.56).max(176.0));
    let panel_w = needed_w.min(max_panel_w).ceil();

    // Word-wrap any extra row ONLY if viewport was ultra-narrow (never appends `"..."`!)
    let mut extra_visual_lines = 0usize;
    for row in &mut extras {
        let prefix_w = if row.compass.is_some() { ARROW_SLOT_W } else { 0.0 };
        let avail_w = (panel_w - 6.5 - prefix_w - 5.0).max(48.0);
        let scale = row.scale;
        let bold = row.bold;
        row.lines = wrap_words_no_ellipsis(&row.raw_text, avail_w, |s| {
            scaled_text_width(draw, s, scale, bold)
        });
        extra_visual_lines += row.lines.len().max(1);
    }

    // Wrap biome title ONLY on ultra-narrow viewports where row1 exceeds `panel_w`
    let biome_avail_w = (panel_w - 6.5 - right_pills_w - 10.0).max(48.0);
    let biome_lines = wrap_words_no_ellipsis(&biome_lbl, biome_avail_w, |s| {
        scaled_text_width(draw, s, biome_scale, true)
    });
    let biome_extra_h = (biome_lines.len().saturating_sub(1)) as f32 * 9.0;

    let extra_h: f32 = extras
        .iter()
        .map(|r| {
            let line_cnt = r.lines.len().max(1);
            let first_h = if r.compass.is_some() { 12.0 } else { 9.5 };
            first_h + (line_cnt.saturating_sub(1)) as f32 * 8.5
        })
        .sum();
    let _ = extra_visual_lines;

    let footer_h = 24.5 + biome_extra_h + extra_h;
    let total_h = if show_canvas {
        4.0 + map_side + 4.0 + footer_h
    } else {
        footer_h + 2.5
    };

    // Outer unified #141824 Industrial Monitor card matching Top-Left, WAILA & Quest HUD
    draw.fill([x, y, panel_w, total_h], HUD_MON_BG);
    draw_rect_outline(draw, [x, y, panel_w, total_h], 1.0, HUD_MON_BORDER);
    draw.fill([x + 1.0, y + 1.0, 2.5, total_h - 2.0], wh.accent_argb);

    let mut fy = y + 2.0;
    if show_canvas {
        let mx = (x + (panel_w - map_side) * 0.5).floor();
        let my = (y + 4.0).floor();
        draw.fill([mx - 1.0, my - 1.0, map_side + 2.0, map_side + 2.0], HUD_MON_INSET);
        draw_rect_outline(draw, [mx - 1.0, my - 1.0, map_side + 2.0, map_side + 2.0], 1.0, HUD_MON_BORDER);

        let (center_x, center_z, half_span, grid_side) = if mode == WildsMinimapMode::Dezoom {
            cache.ensure_seed(wh.wilds_seed);
            (0.0f32, 0.0f32, WILDS_HALF_SIZE as f32, GLOBAL_GRID)
        } else {
            let anchor = cache.ensure_local(wh.wilds_seed, player_x, player_z);
            (anchor[0], anchor[1], LOCAL_HALF_BLOCKS, LOCAL_GRID)
        };
        let spans = if mode == WildsMinimapMode::Dezoom {
            &cache.global_spans
        } else {
            &cache.local_spans
        };

        let world_to_map = |wx: f32, wz: f32| -> [f32; 2] {
            let nx = (wx - center_x) / (half_span * 2.0) + 0.5;
            let nz = (wz - center_z) / (half_span * 2.0) + 0.5;
            [mx + nx * map_side, my + nz * map_side]
        };

        let clipped = draw.push_clip([mx, my, map_side, map_side]).is_ok();

        // 1. Coalesced biome terrain spans (ultra-fast run-length fills)
        let cell_px = map_side / grid_side as f32;
        for span in spans {
            let sx = mx + f32::from(span.col) * cell_px;
            let sy = my + f32::from(span.row) * cell_px;
            let sw_c = f32::from(span.len) * cell_px + 0.35;
            let sh_c = cell_px + 0.35;
            draw.fill([sx, sy, sw_c, sh_c], span.argb);
        }

        // 2. Subtle tactical crosshair in Normal mode
        if mode == WildsMinimapMode::Normal {
            let cx = mx + map_side * 0.5;
            let cy = my + map_side * 0.5;
            draw.fill([cx, my, 0.75, map_side], 0x24FF_FFFF);
            draw.fill([mx, cy, map_side, 0.75], 0x24FF_FFFF);
        }

        // 3. In Dezoom mode: render signature item icon at each of the 7 biome centroids
        if mode == WildsMinimapMode::Dezoom {
            for (b_idx, centroid_opt) in cache.biome_centroids.iter().enumerate() {
                if let Some([bx, bz]) = *centroid_opt {
                    let pt = world_to_map(bx, bz);
                    if let Some(&item_id) = wilds_biome_key_items(b_idx as u8).first() {
                        let icon_id = wilds_minimap_display_item(item_id);
                        draw.fill([pt[0] - 5.5, pt[1] - 5.5, 11.0, 11.0], 0x8809_0D16);
                        draw_item_id(host, draw, icon_id, [pt[0] - 4.5, pt[1] - 4.5], 9.0);
                    }
                }
            }
        }

        // 4. Dynamic markers
        let pulse = 0.55 + 0.45 * ((tick_counter as f32) * 0.28).sin().abs();
        let is_dezoom = mode == WildsMinimapMode::Dezoom;
        let mut resource_icons_drawn = 0usize;
        for marker in &wh.minimap_markers {
            if is_dezoom && !marker.global {
                continue;
            }
            let pt = world_to_map(marker.x as f32 + 0.5, marker.z as f32 + 0.5);
            if pt[0] < mx - 6.0 || pt[0] > mx + map_side + 6.0 || pt[1] < my - 6.0 || pt[1] > my + map_side + 6.0 {
                continue;
            }
            draw_minimap_marker(
                host,
                draw,
                marker,
                pt,
                is_dezoom,
                pulse,
                &mut resource_icons_drawn,
            );
        }

        // 5. Active Wilds Waypoint pulsing beacon
        if let Some(ref wp) = wh.active_waypoint {
            draw_waypoint_ping(
                draw,
                wp,
                world_to_map(wp.target[0] as f32, wp.target[2] as f32),
                [mx, my, map_side, map_side],
                pulse,
            );
        }

        // 6. 60 FPS Player heading arrow (always on top)
        let p_pt = world_to_map(player_x, player_z);
        let p_clamped = [
            p_pt[0].clamp(mx + 4.0, mx + map_side - 4.0),
            p_pt[1].clamp(my + 4.0, my + map_side - 4.0),
        ];
        draw_player_arrow(draw, p_clamped, player_yaw);

        // 7. Micro-coordinates readout in bottom-left corner of map canvas
        let coords = format!("{}, {}", player_x.floor() as i32, player_z.floor() as i32);
        let cw = scaled_text_width(draw, &coords, 0.58, false) + 5.0;
        draw.fill([mx + 2.0, my + map_side - 9.0, cw, 7.5], 0xB808_0C14);
        draw_scaled_text(draw, &coords, [mx + 4.5, my + map_side - 7.8], 0.58, 0xFFDCE6F8, false, false);

        if clipped {
            let _ = draw.pop_clip();
        }

        // Crisp `N` North indicator pill centered on top frame edge
        let nx = (mx + map_side * 0.5 - 4.5).floor();
        let ny = (my - 2.0).floor();
        draw.fill([nx, ny, 9.0, 8.0], 0xEE0B_0F18);
        draw_rect_outline(draw, [nx, ny, 9.0, 8.0], 0.75, 0xCC70_7C96);
        draw_scaled_text(draw, "N", [nx + 2.6, ny + 1.4], 0.62, 0xFFFF_E27A, true, false);

        fy = my + map_side + 4.0;
    }

    // --- Fused Wilds Footer (Biome Name + CALME/PVP pill + Reset Timer + [M] Mode + Live Compass Rows) ---
    for (li, line) in biome_lines.iter().enumerate() {
        draw_scaled_text(
            draw,
            line,
            [x + 6.5, fy + 1.5 + li as f32 * 9.0],
            biome_scale,
            BX_TEXT_WHITE,
            true,
            true,
        );
    }

    let px = x + panel_w - pill_w - 4.0;
    draw.fill([px, fy + 1.0, pill_w, 9.0], pill_bg);
    draw_scaled_text(draw, pill_txt, [px + 3.0, fy + 2.5], 0.62, pill_fg, true, false);

    // Fused Core Tier chip directly left of CALME/PVP pill (replaces separate top-left power strip)
    let tx = px - tier_chip_w - 3.0;
    draw.fill([tx, fy + 1.0, tier_chip_w, 9.0], HUD_KEYCAP_BG);
    draw_rect_outline(draw, [tx, fy + 1.0, tier_chip_w, 9.0], 0.6, tier_accent);
    draw_scaled_text(draw, &tier_chip, [tx + 3.0, fy + 2.5], 0.62, tier_accent, true, false);

    let row2_y = fy + 12.0 + biome_extra_h;
    let timer_col = if wh.reset_in_secs <= 60 {
        BX_DANGER_RED
    } else if wh.reset_in_secs <= 300 {
        BX_AMBER
    } else {
        0xFFC8_D2E4
    };
    draw_scaled_text(draw, &timer_str, [x + 6.5, row2_y], 0.66, timer_col, false, true);

    if let Some(ref ktag) = key_tag {
        let kx = x + panel_w - key_w - 4.0;
        draw.fill([kx, row2_y - 1.0, key_w, 8.5], HUD_KEYCAP_BG);
        draw_rect_outline(draw, [kx, row2_y - 1.0, key_w, 8.5], 0.6, HUD_KEYCAP_BORDER);
        draw_scaled_text(draw, ktag, [kx + 2.5, row2_y + 0.3], 0.60, 0xFFD6_E2F5, false, false);
    }

    let mut ey = row2_y + 10.5;
    for row in &extras {
        let text_x = if let Some((arrow_col, rel_opt)) = row.compass {
            let center = [x + 11.5, ey + 4.5];
            draw_directional_compass_arrow(draw, center, rel_opt, arrow_col);
            x + 6.5 + ARROW_SLOT_W
        } else {
            x + 6.5
        };
        let text_y_off = if row.compass.is_some() { 1.4 } else { 0.0 };
        for (li, line) in row.lines.iter().enumerate() {
            draw_scaled_text(
                draw,
                line,
                [text_x, ey + text_y_off + li as f32 * 8.5],
                row.scale,
                row.color,
                row.bold,
                true,
            );
        }
        let first_h = if row.compass.is_some() { 12.0 } else { 9.5 };
        ey += first_h + (row.lines.len().saturating_sub(1)) as f32 * 8.5;
    }

    (panel_w, total_h)
}

/// Draws a high-contrast, ultra-clear 60 FPS live directional compass arrow inside a crisp dark
/// circular-feel bezel. Points UP (`0°`) when target is straight ahead, RIGHT (`90°`) when right,
/// DOWN (`180°`) when behind, LEFT (`270°`) when left; switches to a glowing emerald diamond when
/// arrived (`rel_deg == None`). Zero allocations, 4 lightweight GPU primitives.
fn draw_directional_compass_arrow(
    draw: &mut dyn DrawContext,
    center: [f32; 2],
    rel_deg: Option<f32>,
    accent_argb: u32,
) {
    let [cx, cy] = center;
    // Subtle dark bezel ring for >= 7:1 contrast against any world backdrop
    draw.fill([cx - 5.0, cy - 5.0, 10.0, 10.0], 0xD806_0912);
    let aligned = rel_deg.is_some_and(|d| !(18.0..=342.0).contains(&d));
    let rim = if rel_deg.is_none() {
        0xCC4A_DE80
    } else if aligned {
        accent_argb
    } else {
        0xAA5C_6C8C
    };
    draw_rect_outline(draw, [cx - 5.0, cy - 5.0, 10.0, 10.0], 0.75, rim);

    let Some(deg) = rel_deg else {
        // Arrived beacon diamond
        draw_diamond(draw, center, 2.7, 0xFF4A_DE80);
        draw.fill([cx - 0.8, cy - 0.8, 1.6, 1.6], 0xFFFF_FFFF);
        return;
    };

    let [fx, fy] = heading_screen_vec(deg);
    let rx = -fy;
    let ry = fx;
    let pt = |fwd: f32, side: f32| [cx + fx * fwd + rx * side, cy + fy * fwd + ry * side];

    // Crisp dark contrast outline + vivid high-visibility dart chevron
    draw.quad([pt(4.3, 0.0), pt(-3.1, 3.0), pt(-1.2, 0.0), pt(-3.1, -3.0)], 0xFF05_070E);
    let fill_col = if aligned {
        blend_argb(accent_argb, 0xFFFF_FFFF, 0.22)
    } else {
        accent_argb
    };
    draw.quad([pt(3.5, 0.0), pt(-2.4, 2.2), pt(-0.7, 0.0), pt(-2.4, -2.2)], fill_col);
}

fn draw_minimap_marker(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    marker: &WildsMinimapMarker,
    pt: [f32; 2],
    is_dezoom: bool,
    pulse: f32,
    resource_icons_drawn: &mut usize,
) {
    let [x, y] = pt;
    match marker.kind {
        WildsMarkerKind::Resource => {
            if !is_dezoom && *resource_icons_drawn < 14 && !marker.item_id.is_empty() {
                let icon_id = wilds_minimap_display_item(&marker.item_id);
                draw.fill([x - 4.0, y - 4.0, 8.0, 8.0], 0x7A08_0C14);
                draw_item_id(host, draw, icon_id, [x - 3.5, y - 3.5], 7.0);
                *resource_icons_drawn += 1;
            } else {
                draw.fill([x - 1.5, y - 1.5, 3.0, 3.0], 0xFFE2_E8F0);
            }
        }
        WildsMarkerKind::Chest => {
            draw.fill([x - 2.5, y - 2.5, 5.0, 5.0], 0xFF14_1006);
            draw.fill([x - 1.5, y - 1.5, 3.0, 3.0], 0xFFFA_CC15);
        }
        WildsMarkerKind::Site => {
            draw_diamond(draw, pt, 2.8, 0xCC0A_0E16);
            draw_diamond(draw, pt, 1.9, 0xFFE2_E8F0);
        }
        WildsMarkerKind::Relay => {
            let r = if is_dezoom { 2.4 } else { 3.2 };
            draw_diamond(draw, pt, r + 1.0, 0xEE06_1822);
            draw_diamond(draw, pt, r, 0xFF38_BDF8);
        }
        WildsMarkerKind::Wonder => {
            let r = if is_dezoom { 3.4 } else { 4.2 };
            draw_diamond(draw, pt, r + 1.1, 0xEE18_1004);
            draw_diamond(draw, pt, r, 0xFFFB_BF24);
            draw.fill([x - 0.8, y - 0.8, 1.6, 1.6], 0xFFFF_FBEB);
        }
        WildsMarkerKind::MobAnimal => {
            draw.fill([x - 1.5, y - 1.5, 3.0, 3.0], 0xFF0A_2414);
            draw.fill([x - 1.0, y - 1.0, 2.0, 2.0], 0xFF4A_DE80);
        }
        WildsMarkerKind::MobHostile => {
            draw.fill([x - 2.0, y - 2.0, 4.0, 4.0], 0xFF28_0808);
            draw.fill([x - 1.25, y - 1.25, 2.5, 2.5], 0xFFEF_4444);
        }
        WildsMarkerKind::MobElite => {
            draw_diamond(draw, pt, 3.2, 0xFF22_1204);
            draw_diamond(draw, pt, 2.2, 0xFFF5_9E0B);
        }
        WildsMarkerKind::MobBoss => {
            let r = 3.5 + pulse * 0.8;
            draw_diamond(draw, pt, r + 1.0, 0xFF1A_0626);
            draw_diamond(draw, pt, r, 0xFFC0_84FC);
            draw.fill([x - 1.0, y - 1.0, 2.0, 2.0], 0xFFFA_CC15);
        }
        WildsMarkerKind::PlayerSafe => {
            draw.fill([x - 2.5, y - 2.5, 5.0, 5.0], 0xFFFF_FFFF);
            draw.fill([x - 1.75, y - 1.75, 3.5, 3.5], 0xFF38_BDF8);
        }
        WildsMarkerKind::PlayerPvp => {
            let s = 2.5 + pulse * 0.6;
            draw.fill([x - s, y - s, s * 2.0, s * 2.0], 0xFFFF_FFFF);
            draw.fill([x - 1.8, y - 1.8, 3.6, 3.6], 0xFFFF_4545);
        }
        WildsMarkerKind::SupplyDrop => {
            let halo = 5.0 + pulse * 2.5;
            draw_diamond(draw, pt, halo, 0x5538_BDF8);
            draw.fill([x - 4.5, y - 4.5, 9.0, 9.0], 0xDD0A_1828);
            draw_item_id(host, draw, "baf2:wilds_chest_2", [x - 4.0, y - 4.0], 8.0);
        }
        WildsMarkerKind::ShootingStar => {
            let halo = 5.0 + pulse * 2.5;
            draw_diamond(draw, pt, halo, 0x66FA_CC15);
            draw.fill([x - 4.5, y - 4.5, 9.0, 9.0], 0xDD1A_1406);
            draw_item_id(host, draw, "minecraft:nether_star", [x - 4.0, y - 4.0], 8.0);
        }
        WildsMarkerKind::Comet => {
            let halo = 5.0 + pulse * 2.5;
            draw_diamond(draw, pt, halo, 0x66C0_84FC);
            draw.fill([x - 4.5, y - 4.5, 9.0, 9.0], 0xDD14_0A22);
            draw_item_id(host, draw, "baf2:comet_shard", [x - 4.0, y - 4.0], 8.0);
        }
        WildsMarkerKind::Death => {
            draw.fill([x - 3.5, y - 3.5, 7.0, 7.0], 0xCC1C_0606);
            draw.quad([[x - 3.0, y - 2.0], [x - 2.0, y - 3.0], [x + 3.0, y + 2.0], [x + 2.0, y + 3.0]], 0xFFFF_5A5F);
            draw.quad([[x + 2.0, y - 3.0], [x + 3.0, y - 2.0], [x - 2.0, y + 3.0], [x - 3.0, y + 2.0]], 0xFFFF_5A5F);
        }
    }
}

fn draw_waypoint_ping(
    draw: &mut dyn DrawContext,
    wp: &WildsWaypointSync,
    raw_pt: [f32; 2],
    rect: [f32; 4],
    pulse: f32,
) {
    let [mx, my, mw, mh] = rect;
    let cx = raw_pt[0].clamp(mx + 4.0, mx + mw - 4.0);
    let cy = raw_pt[1].clamp(my + 4.0, my + mh - 4.0);
    let rgb = wp.accent_argb & 0x00FF_FFFF;
    let ring_r = 4.2 + pulse * 3.0;
    draw_diamond(draw, [cx, cy], ring_r + 1.0, (0x55 << 24) | rgb);
    draw_diamond(draw, [cx, cy], 3.8, 0xFF0A_0D16);
    draw_diamond(draw, [cx, cy], 2.7, 0xFF00_0000 | rgb);
    draw.fill([cx - 0.9, cy - 0.9, 1.8, 1.8], 0xFFFF_FFFF);
}

fn draw_diamond(draw: &mut dyn DrawContext, at: [f32; 2], r: f32, argb: u32) {
    draw.quad(
        [
            [at[0], at[1] - r],
            [at[0] + r, at[1]],
            [at[0], at[1] + r],
            [at[0] - r, at[1]],
        ],
        argb,
    );
}

/// Draws the 60 FPS rotated player heading arrow on the North-up minimap (`yaw`: 0=South, 180=North).
fn draw_player_arrow(draw: &mut dyn DrawContext, at: [f32; 2], yaw_deg: f32) {
    let rad = yaw_deg.to_radians();
    // On a North-up map (+X right, +Z down): forward = (-sin(yaw), cos(yaw))
    let fx = -rad.sin();
    let fz = rad.cos();
    let rx = -fz;
    let rz = fx;
    let pt = |fwd: f32, side: f32| [at[0] + fx * fwd + rx * side, at[1] + fz * fwd + rz * side];
    draw.quad([pt(5.4, 0.0), pt(-3.8, 4.0), pt(-1.6, 0.0), pt(-3.8, -4.0)], 0xFF08_0A12);
    draw.quad([pt(4.2, 0.0), pt(-2.8, 2.9), pt(-1.0, 0.0), pt(-2.8, -2.9)], 0xFFFF_F6C2);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_is_compact_and_roundtrips_with_persistence_codes() {
        assert_eq!(WildsMinimapMode::default(), WildsMinimapMode::Compact);
        assert_eq!(WildsMinimapMode::from_u8(0), WildsMinimapMode::Compact);
        assert_eq!(WildsMinimapMode::from_u8(1), WildsMinimapMode::Normal);
        assert_eq!(WildsMinimapMode::from_u8(2), WildsMinimapMode::Dezoom);
        assert_eq!(WildsMinimapMode::from_u8(99), WildsMinimapMode::Compact);

        let m = WildsMinimapMode::Compact;
        assert_eq!(m.as_u8(), 0);
        assert_eq!(m.next(), WildsMinimapMode::Normal);
        assert_eq!(m.next().as_u8(), 1);
        assert_eq!(m.next().next(), WildsMinimapMode::Dezoom);
        assert_eq!(m.next().next().as_u8(), 2);
        assert_eq!(m.next().next().next(), WildsMinimapMode::Compact);
    }

    #[test]
    fn compass_arrow_heading_matches_cardinal_relative_directions() {
        // Facing +Z (yaw = 0):
        // Ahead (+Z) -> 0 deg -> screen UP (0, -1)
        let ahead = relative_heading_deg(0.0, 80.0, 0.0);
        assert!(ahead.abs() < 0.01 || (ahead - 360.0).abs() < 0.01);
        let v_up = heading_screen_vec(ahead);
        assert!(v_up[0].abs() < 1e-4 && (v_up[1] + 1.0).abs() < 1e-4);

        // Right (-X) -> 90 deg -> screen RIGHT (+1, 0)
        let right = relative_heading_deg(-80.0, 0.0, 0.0);
        assert!((right - 90.0).abs() < 0.01, "got {right}");
        let v_right = heading_screen_vec(right);
        assert!((v_right[0] - 1.0).abs() < 1e-4 && v_right[1].abs() < 1e-4);

        // Behind (-Z) -> 180 deg -> screen DOWN (0, +1)
        let behind = relative_heading_deg(0.0, -80.0, 0.0);
        assert!((behind - 180.0).abs() < 0.01, "got {behind}");
        let v_down = heading_screen_vec(behind);
        assert!(v_down[0].abs() < 1e-4 && (v_down[1] - 1.0).abs() < 1e-4);

        // Left (+X) -> 270 deg -> screen LEFT (-1, 0)
        let left = relative_heading_deg(80.0, 0.0, 0.0);
        assert!((left - 270.0).abs() < 0.01, "got {left}");
        let v_left = heading_screen_vec(left);
        assert!((v_left[0] + 1.0).abs() < 1e-4 && v_left[1].abs() < 1e-4);

        // Facing -X (yaw = 90), target at -X is straight ahead!
        let turned_ahead = relative_heading_deg(-80.0, 0.0, 90.0);
        assert!(turned_ahead.abs() < 0.01 || (turned_ahead - 360.0).abs() < 0.01);
    }

    #[test]
    fn strips_all_written_directions_and_wraps_without_ellipsis() {
        for raw in [
            "Mine : 80 m, devant",
            "Cargo Échoué : 142 m, à droite",
            "Ruines : 64 m, à gauche",
            "Pont Brisé : 95 m, derrière",
            "Cratère : 50 m, dev. dr.",
            "Cratère : 50 m, arr. g.",
        ] {
            let cleaned = strip_written_direction(raw);
            assert!(!cleaned.contains("droite"), "leaked direction: {cleaned}");
            assert!(!cleaned.contains("gauche"), "leaked direction: {cleaned}");
            assert!(!cleaned.contains("devant"), "leaked direction: {cleaned}");
            assert!(!cleaned.contains("derrière"), "leaked direction: {cleaned}");
            assert!(!cleaned.contains("dev."), "leaked direction: {cleaned}");
            assert!(!cleaned.contains("arr."), "leaked direction: {cleaned}");
            assert!(!cleaned.contains("..."), "must never truncate: {cleaned}");
            assert!(!cleaned.contains('…'), "must never truncate: {cleaned}");
        }

        // Wrapping never loses characters or appends "..." / "…"
        let sample = "Plateau des Cendres · Largage de ravitaillement · 248 m";
        let wrapped = wrap_words_no_ellipsis(sample, 90.0, |s| s.chars().count() as f32 * 4.5);
        assert!(wrapped.len() >= 2);
        let rejoined = wrapped.join(" ");
        assert_eq!(rejoined, sample);
        for line in &wrapped {
            assert!(!line.contains("...") && !line.contains('…'));
        }
    }

    #[test]
    fn cache_builds_compact_spans_and_all_seven_biome_centroids() {
        let mut cache = WildsMinimapCache::default();
        cache.ensure_seed(42);
        assert!(cache.map.is_some());
        assert!(!cache.global_spans.is_empty());
        assert!(
            cache.global_spans.len() < 700,
            "expected compact RLE spans, got {}",
            cache.global_spans.len()
        );
        let covered_cells: usize = cache.global_spans.iter().map(|s| usize::from(s.len)).sum();
        assert_eq!(covered_cells, GLOBAL_GRID * GLOBAL_GRID);
        for (i, c) in cache.biome_centroids.iter().enumerate() {
            assert!(c.is_some(), "missing centroid for Wilds biome {i}");
        }

        let a1 = cache.ensure_local(42, 1.0, 1.0);
        let a2 = cache.ensure_local(42, 1.5, 1.2);
        assert_eq!(a1, a2);
        let local_cells: usize = cache.local_spans.iter().map(|s| usize::from(s.len)).sum();
        assert_eq!(local_cells, LOCAL_GRID * LOCAL_GRID);
    }

    #[test]
    fn minimap_resource_icons_normalize_ores_and_raw_metals_to_ingots() {
        assert_eq!(wilds_minimap_display_item("minecraft:iron_ore"), "minecraft:iron_ingot");
        assert_eq!(wilds_minimap_display_item("minecraft:deepslate_iron_ore"), "minecraft:iron_ingot");
        assert_eq!(wilds_minimap_display_item("minecraft:raw_iron"), "minecraft:iron_ingot");
        assert_eq!(wilds_minimap_display_item("minecraft:copper_ore"), "minecraft:copper_ingot");
        assert_eq!(wilds_minimap_display_item("minecraft:raw_copper"), "minecraft:copper_ingot");
        assert_eq!(wilds_minimap_display_item("minecraft:gold_ore"), "minecraft:gold_ingot");
        assert_eq!(wilds_minimap_display_item("minecraft:raw_gold"), "minecraft:gold_ingot");
        assert_eq!(wilds_minimap_display_item("minecraft:coal_ore"), "minecraft:coal");
        assert_eq!(wilds_minimap_display_item("minecraft:diamond_ore"), "minecraft:diamond");
        assert_eq!(wilds_minimap_display_item("baf2:comet_ore"), "baf2:comet_shard");

        for b in 0..7u8 {
            for &id in wilds_biome_key_items(b) {
                let shown = wilds_minimap_display_item(id);
                assert_eq!(shown, id, "biome {b} key item {id} should already be normalized");
                assert!(!shown.ends_with("_ore"), "biome {b} must not show raw ore block: {shown}");
                assert!(
                    !matches!(shown, "minecraft:raw_iron" | "minecraft:raw_copper" | "minecraft:raw_gold"),
                    "biome {b} must use ingot instead of {shown}"
                );
            }
        }
    }
}
