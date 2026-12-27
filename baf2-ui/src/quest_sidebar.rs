//! Full-height right-docked native Horizon Quests Sidebar (`[J]`).
//!
//! - **Visual Identity**: Authentic Minecraft beveled stone-grey chassis (`#C6C6C6`, shadowless
//!   `#404040` text, `#D8D8D8` raised cards, native Horizon `widget/*` controls) paired with
//!   recessed dark industrial monitors (`#141824`) for the active mission, Endless Forge orders,
//!   and distant classified tiers, accented subtly per Era (Industry Amber, Starwright Cyan/Gold,
//!   Atomic Lime/Violet).
//! - **Non-Blocking Pin Mode**: `[J]` opens interactively without blur or full-screen scrim
//!   (`WASD` active, sharp 3D world to the left). Clicking the pin toggle keeps the sidebar live
//!   in the HUD (`gui_layer_post`) at ~88% opacity while playing with full camera/mining/placing;
//!   pressing `[J]` regains cursor focus seamlessly without resetting scroll or selected tier.
//! - **3 Eras × 5 Tiers Navigation**: `Industry (1..5)`, `Starwright (S1..S5)`, `Atomic (A1..A5)`
//!   with status pips (`✓` done, `●` active, padlock locked) and keyboard `←/→` stepping.
//! - **Graduated Locked Tier Teasing**: Next tier (`N+1`) displays desaturated locked preview cards
//!   (titles + reward chips to motivate progression); distant tiers (`N+2..A5`) display a sealed
//!   classified dark monitor showing non-spoiler tier milestones (quest counts, island size, caps).

use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_LIME, BX_SAFE_GREEN, BX_TEXT_MUTED, BX_TEXT_WHITE, BX_VIOLET,
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_AMBER_DARK, MC_BEVEL_HI,
    MC_BEVEL_LO, MC_BG, MC_BG_LIGHT, MC_BLUE_DARK, MC_BORDER, MC_CYAN_DARK,
    MC_GREEN_DARK, MC_MONITOR_BG, MC_MONITOR_CARD, MC_SLOT_HI, MC_SLOT_LO, MC_TEXT_DARK,
    MC_TEXT_SUB, SPR_BTN, SPR_BTN_DIS, SPR_BTN_HI, SPR_CHECKBOX, SPR_CHECKBOX_HI,
    SPR_CHECKBOX_SEL, SPR_CHECKBOX_SEL_HI, SPR_SCROLLER, SPR_SCROLLER_BG, clip_hit_rect,
    draw_bx_bar, draw_bx_button, draw_bx_close_btn, draw_item_id, draw_rect_outline,
    draw_scaled_text, point_in, scaled_text_width, truncate_str,
};
use crate::patch_notes::wrap_text;
use crate::quest_hud::{self, QuestHudAnim, StepWords, TargetView};
use horizon_baf2_proto::{
    ActiveQuestCard, BENCH_RECIPES, CORE_TIER_MISSIONS, HudSync, MAX_CORE_TIER, QUEST_CARD_FORGE,
    QUEST_CARD_SIDE, QuestDef, QuestGoal, QuestProgress, StepVerb, UiAction, find_quest,
    island_diameter_for_tier, tier_belt_cap, tier_display_name_i18n, tier_gear_perk,
    tier_machine_cap, tier_short_code,
};
use mod_api::{ClientHost, DrawContext, Text};

/// Target slide-in duration in seconds (`~140 ms` cubic ease-out).
const SLIDE_DURATION_SECS: f32 = 0.14;
/// Opacity blend duration between Interactive (`1.0`) and Pinned HUD (`0.88`).
const PIN_BLEND_DURATION_SECS: f32 = 0.12;
/// Pinned HUD chassis opacity (~88%).
const PINNED_ALPHA: f32 = 0.88;
/// Duration of the golden completion flash on a newly validated quest row.
const JUST_COMPLETED_FLASH_SECS: f32 = 2.4;

/// Persistent client state for the right-docked Quests Sidebar.
#[derive(Clone, Debug)]
pub struct QuestSidebarState {
    /// Whether the sidebar stays visible on the live HUD (`gui_layer_post`) while playing.
    pub pinned: bool,
    /// Currently expanded quest ID (click-to-expand accordion in interactive mode).
    pub expanded_quest_id: Option<String>,
    /// Whether the completed quests group at the bottom of an open tier is expanded.
    pub completed_expanded: bool,
    /// Smoothly interpolated vertical scroll offset (`60+ FPS`).
    pub scroll_display: f32,
    /// Slide-in animation progress `0.0` (offscreen right) .. `1.0` (fully docked).
    pub slide: f32,
    /// Smooth opacity blend `0.0` (interactive 100%) .. `1.0` (pinned HUD ~88%).
    pub pin_blend: f32,
    /// Last frame timestamp for frame-rate independent animation (`horizon_os::time::Instant`).
    pub last_frame: Option<horizon_os::time::Instant>,
    /// Outer screen rect `[x, y, w, h]` of the sidebar from the last rendered frame.
    pub last_rect: Option<[f32; 4]>,
    /// Last observed `core_tier` so upgrading the Core auto-follows when viewing the active tier.
    pub last_core_tier: u32,
    /// Newly completed quest `(id, completed_at)` for live golden celebration highlight.
    pub just_completed: Option<(String, horizon_os::time::Instant)>,
    /// Last observed `quest_banner.seq` used to trigger `just_completed`.
    pub last_banner_seq: u32,
}

impl Default for QuestSidebarState {
    fn default() -> Self {
        Self {
            pinned: false,
            expanded_quest_id: None,
            completed_expanded: false,
            scroll_display: 0.0,
            slide: 0.0,
            pin_blend: 0.0,
            last_frame: None,
            last_rect: None,
            last_core_tier: 1,
            just_completed: None,
            last_banner_seq: 0,
        }
    }
}

impl QuestSidebarState {
    /// Prepares state when opening the Quests Sidebar interactively (`[J]` or `OpenQuests`).
    /// If already pinned on HUD, preserves current tier & scroll with zero visual jump!
    pub fn on_open_interactive(&mut self, core_tier: u32, quest_tier_tab: &mut u32, modal_scroll: &mut f32) {
        let clamped_core = core_tier.clamp(1, MAX_CORE_TIER);
        self.last_core_tier = clamped_core;
        self.last_frame = Some(horizon_os::time::Instant::now());
        if self.pinned {
            // Already visible on HUD — instant zero-jump handoff to interactive cursor focus!
            self.slide = 1.0;
            self.scroll_display = *modal_scroll;
        } else {
            *quest_tier_tab = clamped_core;
            *modal_scroll = 0.0;
            self.scroll_display = 0.0;
            self.expanded_quest_id = None;
            self.slide = 0.0;
            self.pin_blend = 0.0;
        }
    }

    /// Observes live `HudSync` updates to auto-follow Core tier-ups and highlight newly completed quests.
    pub fn observe_sync(&mut self, hud: &HudSync, quest_tier_tab: &mut u32, modal_scroll: &mut f32) {
        let cur_core = hud.core_tier.clamp(1, MAX_CORE_TIER);
        if self.last_core_tier != 0 && cur_core > self.last_core_tier && *quest_tier_tab == self.last_core_tier {
            *quest_tier_tab = cur_core;
            *modal_scroll = 0.0;
            self.scroll_display = 0.0;
            self.expanded_quest_id = None;
        }
        self.last_core_tier = cur_core;

        if let Some(ref banner) = hud.quest_banner
            && banner.seq != 0
            && banner.seq != self.last_banner_seq
        {
            self.last_banner_seq = banner.seq;
            if !banner.quest_id.is_empty() {
                self.just_completed = Some((banner.quest_id.clone(), horizon_os::time::Instant::now()));
            }
        }
    }

    /// Returns `true` when the sidebar should be drawn on the live playing HUD.
    pub fn is_hud_visible(&self) -> bool {
        self.pinned && horizon_os::active_input_mode() != horizon_os::INPUT_MODE_TOUCH
    }

    /// Returns the active golden flash strength `0.0..=1.0` for `quest_id`.
    fn completion_flash(&self, quest_id: &str, now: horizon_os::time::Instant) -> f32 {
        let Some((ref id, at)) = self.just_completed else {
            return 0.0;
        };
        if id != quest_id {
            return 0.0;
        }
        let age = now.saturating_duration_since(at).as_secs_f32();
        if age >= JUST_COMPLETED_FLASH_SECS {
            0.0
        } else {
            let t = 1.0 - (age / JUST_COMPLETED_FLASH_SECS);
            t * t
        }
    }

    /// Advances 60+ FPS animations (`slide`, `pin_blend`, `scroll_display`).
    fn step_animations(&mut self, interactive: bool, target_scroll: f32, snap_scroll: bool) -> horizon_os::time::Instant {
        let now = horizon_os::time::Instant::now();
        let dt = self
            .last_frame
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0)
            .clamp(0.0, 0.05);
        self.last_frame = Some(now);

        self.slide = (self.slide + dt / SLIDE_DURATION_SECS).min(1.0);

        let target_blend = if interactive { 0.0 } else { 1.0 };
        let step = dt / PIN_BLEND_DURATION_SECS;
        if self.pin_blend < target_blend {
            self.pin_blend = (self.pin_blend + step).min(target_blend);
        } else {
            self.pin_blend = (self.pin_blend - step).max(target_blend);
        }

        if snap_scroll || (self.scroll_display - target_scroll).abs() < 0.35 {
            self.scroll_display = target_scroll;
        } else {
            let lerp_t = 1.0 - (-dt * 20.0).exp();
            self.scroll_display += (target_scroll - self.scroll_display) * lerp_t;
        }

        if let Some((_, at)) = self.just_completed
            && now.saturating_duration_since(at).as_secs_f32() >= JUST_COMPLETED_FLASH_SECS
        {
            self.just_completed = None;
        }

        now
    }
}

/// Era index for any Core tier `1..=15`: `0 = Industry (1..5)`, `1 = Starwright (S1..S5)`, `2 = Atomic (A1..A5)`.
pub const fn era_for_tier(tier: u32) -> u8 {
    match tier {
        1..=5 => 0,
        6..=10 => 1,
        _ => 2,
    }
}

/// First tier of Era `era` (`0 -> 1`, `1 -> 6`, `2 -> 11`).
pub const fn era_first_tier(era: u8) -> u32 {
    match era {
        0 => 1,
        1 => 6,
        _ => 11,
    }
}

/// Picks the best tier to jump to when clicking Era tab `era`: the player's `core_tier` if it
/// belongs to that Era, otherwise the Era's first tier.
pub fn tier_for_era_click(era: u8, core_tier: u32) -> u32 {
    let clamped = core_tier.clamp(1, MAX_CORE_TIER);
    if era_for_tier(clamped) == era {
        clamped
    } else {
        era_first_tier(era)
    }
}

/// Era visual accents: `(bright_monitor_accent, stone_dark_accent, label_fr, label_en)`.
fn era_palette(era: u8) -> (u32, u32, &'static str, &'static str) {
    match era {
        0 => (BX_AMBER, MC_AMBER_DARK, "Industrie", "Industry"),
        1 => (BX_CYAN, MC_BLUE_DARK, "Stellaire", "Starwright"),
        _ => (BX_LIME, MC_GREEN_DARK, "Atomique", "Atomic"),
    }
}

/// Compact adaptive width of the right sidebar in GUI pixels:
/// `~188 px` at `1280×720` (`sw = 427`, clear of crosshair at `213.5`), up to `224 px` at `1080p+`.
pub fn sidebar_width(sw: f32) -> f32 {
    let target = (sw * 0.44).clamp(188.0, 224.0);
    target.min((sw - 40.0).max(160.0)).floor()
}

/// Full-height right-docked outer rect `[x, y, w, h]` respecting Smart TV overscan (`ADR-0019`).
pub fn sidebar_rect(sw: f32, sh: f32) -> [f32; 4] {
    let (tv, overscan_pct) = horizon_os::tv_mode();
    let (mx, my) = if tv && overscan_pct > 0 {
        let frac = f32::from(overscan_pct.min(10)) / 100.0;
        ((sw * frac).max(4.0).floor(), (sh * frac).max(4.0).floor())
    } else {
        (0.0, 0.0)
    };
    let avail_h = (sh - my * 2.0).max(120.0);
    let w = sidebar_width(sw - mx * 2.0);
    let x = (sw - mx - w).floor();
    // On narrow/portrait viewports where the right sidebar overlaps the centered vanilla hotbar
    // (`sw/2 + 91px` + 2px margin) and there is sufficient vertical height (`>= 300` GUI px),
    // stop above the hearts/hunger/hotbar strip (`44` GUI px) so no hotbar slot is ever masked.
    let hotbar_clearance = if x < sw * 0.5 + 93.0 && avail_h >= 300.0 {
        44.0
    } else {
        0.0
    };
    let h = (avail_h - hotbar_clearance).max(120.0).floor();
    [x, my, w, h]
}

/// Lock tier status for a tier relative to the island's `core_tier`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TierLockState {
    /// Open and playable (`tier <= core_tier`).
    Open,
    /// Next tier teaser (`tier == core_tier + 1`): cards visible desaturated + padlocked.
    NextTeaser,
    /// Distant locked tier (`tier >= core_tier + 2`): sealed classified dark monitor.
    Classified,
}

pub const fn tier_lock_state(tier: u32, core_tier: u32) -> TierLockState {
    let core = if core_tier == 0 { 1 } else { core_tier };
    if tier <= core {
        TierLockState::Open
    } else if tier == core + 1 {
        TierLockState::NextTeaser
    } else {
        TierLockState::Classified
    }
}

/// Scales ARGB alpha by `alpha` (`0.0..=1.0`).
#[inline]
fn mul_a(argb: u32, alpha: f32) -> u32 {
    let a = (((argb >> 24) & 0xFF) as f32 * alpha.clamp(0.0, 1.0)).round() as u32;
    (a.min(255) << 24) | (argb & 0x00FF_FFFF)
}

/// Best representative icon item ID for any quest (`chip_item`, `highlight_item`, or Homestead Core).
fn quest_icon_item(def: Option<&QuestDef>) -> &'static str {
    let Some(d) = def else {
        return "baf2:homestead_core";
    };
    if let Some(chip) = d.chip_item() {
        return chip;
    }
    if let Some(hi) = d.highlight_item {
        return hi;
    }
    match d.goals.first() {
        Some(QuestGoal::CoreTier(_) | QuestGoal::CoreFed | QuestGoal::CoreCharge(_) | QuestGoal::CoreChargeHalf(_)) => {
            "baf2:homestead_core"
        }
        Some(QuestGoal::ReactorBuilt) => "baf2:reactor_core",
        Some(QuestGoal::ForgeDeliveries) => "baf2:forge_hopper",
        Some(QuestGoal::MobFarmStocked) => "baf2:mob_farm",
        Some(QuestGoal::Coupled(3)) => "baf2:nova_coupler",
        Some(QuestGoal::Coupled(2)) => "baf2:advanced_coupler",
        Some(QuestGoal::Coupled(_)) => "baf2:power_coupler",
        _ => d.reward_item,
    }
}

/// Role of a quest with respect to Homestead Core progression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoreQuestRole {
    /// Regular mission or side quest.
    None,
    /// Mandatory mission the Core waits for before advancing (`CORE_TIER_MISSIONS`).
    CoreGate,
    /// Tier-up milestone quest (`QuestGoal::CoreTier(_)`).
    CoreTierUpgrade,
}

fn core_quest_role(quest_id: &str, def: Option<&QuestDef>) -> CoreQuestRole {
    if CORE_TIER_MISSIONS.iter().any(|(_, id)| *id == quest_id) {
        return CoreQuestRole::CoreGate;
    }
    if def.is_some_and(|d| matches!(d.goals.first(), Some(QuestGoal::CoreTier(_)))) {
        return CoreQuestRole::CoreTierUpgrade;
    }
    CoreQuestRole::None
}

/// Crisp 5×5 golden diamond micro-icon for Core milestone badges (avoids bitmap font glyph variance).
fn draw_diamond_icon(draw: &mut dyn DrawContext, x: f32, y: f32, col: u32) {
    draw.quad(
        [[x + 2.5, y], [x + 5.0, y + 2.5], [x + 2.5, y + 5.0], [x, y + 2.5]],
        col,
    );
}

/// Whether `item_id` can be hand-crafted in the `[K]` direct crafting modal (`minecraft:crafting_table`).
fn is_hand_craftable(item_id: &str) -> bool {
    !item_id.is_empty()
        && BENCH_RECIPES
            .iter()
            .any(|r| r.bench == "minecraft:crafting_table" && r.output_item == item_id)
}

/// Whether an active `QuestStep` should offer the contextual `Fabriquer [K]` hand-craft shortcut.
fn step_offers_hand_craft(step: &horizon_baf2_proto::QuestStep) -> bool {
    step.verb == StepVerb::Craft
        && (step.place.is_empty()
            || step.place == "minecraft:crafting_table"
            || step.hint == "by_hand"
            || is_hand_craftable(&step.item))
}

// =========================================================================
// CRISP PIXEL-ART MICRO-ICONS (ZERO EMOJI FONT DEPENDENCY)
// =========================================================================

/// Crisp 6×7 pixel padlock icon (U-shackle + body + keyhole).
fn draw_padlock_small(draw: &mut dyn DrawContext, x: f32, y: f32, body: u32, shackle: u32) {
    // Shackle arch
    draw.fill([x + 1.5, y, 3.0, 1.0], shackle);
    draw.fill([x + 1.0, y + 1.0, 1.0, 2.0], shackle);
    draw.fill([x + 4.0, y + 1.0, 1.0, 2.0], shackle);
    // Lock body
    draw.fill([x, y + 3.0, 6.0, 4.0], body);
    // Keyhole pixel
    draw.fill([x + 2.5, y + 4.3, 1.0, 1.7], 0xFF14_1824);
}

/// Larger 14×16 pixel padlock icon for the classified distant-tier dark monitor.
fn draw_padlock_large(draw: &mut dyn DrawContext, x: f32, y: f32, body: u32, shackle: u32) {
    // Shackle
    draw.fill([x + 3.0, y, 8.0, 2.0], shackle);
    draw.fill([x + 2.0, y + 1.0, 2.0, 6.0], shackle);
    draw.fill([x + 10.0, y + 1.0, 2.0, 6.0], shackle);
    // Outer shadow + body
    draw.fill([x, y + 7.0, 14.0, 9.0], MC_BORDER);
    draw.fill([x + 1.0, y + 8.0, 12.0, 7.0], body);
    draw.fill([x + 1.0, y + 8.0, 12.0, 1.0], 0x55FF_FFFF);
    // Keyhole
    draw.fill([x + 6.0, y + 10.0, 2.0, 2.0], 0xFF10_141F);
    draw.fill([x + 6.4, y + 11.5, 1.2, 2.5], 0xFF10_141F);
}

/// Crisp 7×7 pixel pushpin icon (straight & gold when pinned, angled & light when unpinned).
fn draw_pin_icon(draw: &mut dyn DrawContext, x: f32, y: f32, pinned: bool, col: u32) {
    if pinned {
        // Upright locked pin
        draw.fill([x + 1.0, y, 5.0, 1.5], col);
        draw.fill([x + 2.0, y + 1.5, 3.0, 2.0], col);
        draw.fill([x + 0.5, y + 3.5, 6.0, 1.2], col);
        draw.fill([x + 3.0, y + 4.7, 1.0, 2.3], col);
    } else {
        // Tilted unpinned outline-feel pin
        draw.fill([x + 3.0, y, 3.5, 1.2], col);
        draw.fill([x + 2.5, y + 1.2, 3.0, 1.6], col);
        draw.fill([x + 1.5, y + 2.8, 4.0, 1.1], col);
        draw.fill([x + 2.0, y + 3.9, 1.1, 1.3], col);
        draw.fill([x + 1.0, y + 5.1, 1.1, 1.5], col);
    }
}

/// Crisp 6×5 pixel checkmark.
fn draw_check_icon(draw: &mut dyn DrawContext, x: f32, y: f32, col: u32) {
    draw.fill([x, y + 2.5, 1.3, 1.3], col);
    draw.fill([x + 1.0, y + 3.5, 1.5, 1.3], col);
    draw.fill([x + 2.2, y + 2.4, 1.3, 1.4], col);
    draw.fill([x + 3.3, y + 1.3, 1.3, 1.4], col);
    draw.fill([x + 4.4, y + 0.2, 1.4, 1.3], col);
}

/// Crisp 5×5 expand/collapse chevron (`▸` right or `▾` down).
fn draw_chevron_icon(draw: &mut dyn DrawContext, x: f32, y: f32, expanded: bool, col: u32) {
    if expanded {
        draw.quad(
            [[x, y + 1.0], [x + 5.0, y + 1.0], [x + 2.5, y + 4.2], [x + 2.5, y + 4.2]],
            col,
        );
    } else {
        draw.quad(
            [[x + 1.0, y], [x + 4.2, y + 2.5], [x + 1.0, y + 5.0], [x + 1.0, y + 5.0]],
            col,
        );
    }
}

/// Draws a full-height right-docked Minecraft beveled stone chassis with soft left drop shadow
/// and subtle Era status rail.
fn draw_sidebar_chassis(
    draw: &mut dyn DrawContext,
    rect: [f32; 4],
    alpha: f32,
    era_rail_col: u32,
    interactive: bool,
) {
    let [x, y, w, h] = rect;
    // Soft directional left drop shadow to detach the stone sidebar cleanly from the crisp 3D world
    const SHADOW_STEPS: &[(f32, f32, u32)] = &[
        (12.0, 3.0, 0x0A06_0810),
        (9.0, 3.0, 0x1606_0810),
        (6.0, 2.0, 0x2406_0810),
        (4.0, 2.0, 0x3606_0810),
        (2.0, 2.0, 0x4C06_0810),
    ];
    for &(dx, sw_strip, col) in SHADOW_STEPS {
        draw.fill([x - dx, y, sw_strip, h], mul_a(col, alpha));
    }

    // Outer 1px crisp black Minecraft edge (left, top, bottom; right flush with screen edge)
    draw.fill([x, y, 1.0, h], mul_a(MC_BORDER, alpha));
    draw.fill([x, y, w, 1.0], mul_a(MC_BORDER, alpha));
    draw.fill([x, y + h - 1.0, w, 1.0], mul_a(MC_BORDER, alpha));
    draw.fill([x + w - 1.0, y, 1.0, h], mul_a(MC_BORDER, alpha));

    // Stone-grey body `#C6C6C6`
    draw.fill([x + 1.0, y + 1.0, w - 2.0, h - 2.0], mul_a(MC_BG, alpha));

    // Authentic Minecraft 2px white top/left bevel highlight & 2px dark-grey bottom/right shadow
    draw.fill([x + 1.0, y + 1.0, w - 2.0, 2.0], mul_a(MC_BEVEL_HI, alpha * 0.92));
    draw.fill([x + 1.0, y + 1.0, 2.0, h - 2.0], mul_a(MC_BEVEL_HI, alpha * 0.92));
    draw.fill([x + 1.0, y + h - 3.0, w - 2.0, 2.0], mul_a(MC_BEVEL_LO, alpha * 0.92));
    draw.fill([x + w - 3.0, y + 1.0, 2.0, h - 2.0], mul_a(MC_BEVEL_LO, alpha * 0.92));

    // Subtle 2px vertical Era rail along the left edge (bright when interactive, calm when pinned HUD)
    let rail_alpha = if interactive { 0.92 } else { 0.45 * alpha };
    draw.fill([x + 1.0, y + 1.0, 2.0, h - 2.0], mul_a(era_rail_col, rail_alpha));
}

/// Recessed dark industrial monitor (`#141824` + `#373737`/`#FFFFFF` Minecraft inset bevel) with alpha.
fn draw_monitor_alpha(draw: &mut dyn DrawContext, rect: [f32; 4], alpha: f32, rail: Option<u32>) {
    let [x, y, w, h] = rect;
    draw.fill(rect, mul_a(MC_MONITOR_BG, alpha));
    draw.fill([x, y, w, 1.0], mul_a(MC_SLOT_LO, alpha));
    draw.fill([x, y, 1.0, h], mul_a(MC_SLOT_LO, alpha));
    draw.fill([x, y + h - 1.0, w, 1.0], mul_a(MC_SLOT_HI, alpha * 0.85));
    draw.fill([x + w - 1.0, y, 1.0, h], mul_a(MC_SLOT_HI, alpha * 0.85));
    if let Some(rc) = rail {
        draw.fill([x + 1.0, y + 1.0, 2.5, (h - 2.0).max(1.0)], mul_a(rc, alpha));
    }
}

/// Raised light-stone card with alpha, hover tint, and semantic left rail.
fn draw_stone_card_alpha(
    draw: &mut dyn DrawContext,
    rect: [f32; 4],
    bg: u32,
    border: Option<u32>,
    rail: Option<u32>,
    alpha: f32,
) {
    let [x, y, w, h] = rect;
    draw.fill(rect, mul_a(bg, alpha));
    if let Some(bc) = border {
        draw_rect_outline(draw, rect, 1.0, mul_a(bc, alpha));
    } else {
        draw.fill([x, y, w, 1.0], mul_a(MC_BEVEL_HI, alpha));
        draw.fill([x, y, 1.0, h], mul_a(MC_BEVEL_HI, alpha));
        draw.fill([x, y + h - 1.0, w, 1.0], mul_a(MC_BEVEL_LO, alpha));
        draw.fill([x + w - 1.0, y, 1.0, h], mul_a(MC_BEVEL_LO, alpha));
    }
    if let Some(rc) = rail {
        draw.fill([x + 1.0, y + 1.0, 2.5, (h - 2.0).max(1.0)], mul_a(rc, alpha));
    }
}

/// Recessed item slot (`18×18` or arbitrary size) with optional dark monitor fill.
fn draw_item_slot_box(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    rect: [f32; 4],
    item_id: &str,
    bg: u32,
    border: Option<u32>,
    alpha: f32,
) {
    let [x, y, w, h] = rect;
    draw.fill(rect, mul_a(bg, alpha));
    if let Some(bc) = border {
        draw_rect_outline(draw, rect, 1.0, mul_a(bc, alpha));
    } else {
        draw.fill([x, y, w, 1.0], mul_a(MC_SLOT_LO, alpha));
        draw.fill([x, y, 1.0, h], mul_a(MC_SLOT_LO, alpha));
        draw.fill([x, y + h - 1.0, w, 1.0], mul_a(MC_SLOT_HI, alpha * 0.8));
        draw.fill([x + w - 1.0, y, 1.0, h], mul_a(MC_SLOT_HI, alpha * 0.8));
    }
    let pad = 1.0;
    let icon_sz = (w - pad * 2.0).min(h - pad * 2.0).max(8.0);
    draw_item_id(
        host,
        draw,
        item_id,
        [x + ((w - icon_sz) * 0.5).floor(), y + ((h - icon_sz) * 0.5).floor()],
        icon_sz,
    );
}

/// Draws a progress bar inside the dark monitor (segmented when `need <= 10`, smooth bar otherwise).
#[allow(clippy::too_many_arguments)]
fn draw_monitor_progress_row(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    w: f32,
    have: u32,
    need: u32,
    view: Option<TargetView>,
    gain_flash: f32,
    accent: u32,
    alpha: f32,
) {
    let mut right = x + w;
    if let Some(v) = view {
        let dist = format!("{} m", v.dist.round() as u32);
        let dw = scaled_text_width(draw, &dist, 0.72, false);
        right -= dw;
        draw_scaled_text(draw, &dist, [right, y + 0.5], 0.72, mul_a(accent, alpha), false, true);
        right -= 7.0;
        quest_hud::draw_arrow(draw, [right + 2.5, y + 3.5], v.angle, 3.0, mul_a(accent, alpha));
        right -= 4.0;
    }
    if need <= 1 {
        return;
    }
    let count = format!("{}/{}", have.min(need), need);
    let cw = scaled_text_width(draw, &count, 0.74, false);
    right -= cw;
    let count_col = if gain_flash > 0.0 { BX_TEXT_WHITE } else { BX_LIME };
    draw_scaled_text(draw, &count, [right, y + 0.5], 0.74, mul_a(count_col, alpha), false, true);

    let bar_w = (right - 4.0 - x).max(0.0);
    if bar_w < 14.0 {
        return;
    }
    let (bx, by, bh) = (x, y + 1.0, 5.5);
    let track = mul_a(0xFF0B_0F1B, alpha);
    let track_edge = mul_a(0xFF2A_3350, alpha);
    if need <= 10 {
        let gap = 1.5;
        let seg = ((bar_w - gap * (need - 1) as f32) / need as f32).floor().max(2.0);
        for i in 0..need {
            let sx = bx + i as f32 * (seg + gap);
            draw.fill([sx, by, seg, bh], track_edge);
            let done = i < have;
            draw.fill(
                [sx + 0.8, by + 0.8, (seg - 1.6).max(1.0), (bh - 1.6).max(1.0)],
                if done { mul_a(BX_LIME, alpha) } else { track },
            );
            if done && i + 1 == have && gain_flash > 0.0 {
                draw.fill(
                    [sx + 0.8, by + 0.8, (seg - 1.6).max(1.0), (bh - 1.6).max(1.0)],
                    mul_a(0xFFFF_FFFF, gain_flash * alpha),
                );
            }
        }
    } else {
        let ratio = (have as f32 / need as f32).clamp(0.0, 1.0);
        draw.fill([bx, by, bar_w, bh], track_edge);
        draw.fill([bx + 1.0, by + 1.0, bar_w - 2.0, bh - 2.0], track);
        let fill_w = ((bar_w - 2.0) * ratio).round();
        if fill_w > 0.0 {
            draw.fill([bx + 1.0, by + 1.0, fill_w, bh - 2.0], mul_a(BX_LIME, alpha));
            if gain_flash > 0.0 {
                draw.fill(
                    [bx + 1.0, by + 1.0, fill_w, bh - 2.0],
                    mul_a(0xFFFF_FFFF, gain_flash * 0.75 * alpha),
                );
            }
        }
    }
}

#[inline]
fn text_hex(argb: u32) -> String {
    format!("#{:06x}", argb & 0x00FF_FFFF)
}

/// Builds a native Minecraft hover tooltip for an item icon (`Nom` + optional subtitle).
fn item_tooltip(host: &dyn ClientHost, fr: bool, item_id: &str, subtitle: Option<&str>) -> Vec<Text> {
    let mut name = Text::literal(crate::i18n::item_label(host, fr, item_id));
    name.style.color = Some(text_hex(0xFFF2_C94C));
    let mut lines = vec![name];
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        let mut s = Text::literal(sub);
        s.style.color = Some(text_hex(0xFFAA_B4C8));
        lines.push(s);
    }
    lines
}

/// Computes wrapped lines for `text` at `scale` fitting within `max_w`.
fn wrap_scaled(draw: &dyn DrawContext, text: &str, max_w: f32, scale: f32) -> Vec<String> {
    wrap_text(text, max_w.max(24.0), &|s| scaled_text_width(draw, s, scale, false))
}

/// Localized compact gear perk line for classified distant tiers (`S1..A5`).
fn localized_gear_perk(tier: u32, fr: bool) -> &'static str {
    if !fr {
        return tier_gear_perk(tier);
    }
    match tier {
        6 => "Barrière : capacité 60",
        7 => "Lance-Arc : perce 2 créatures",
        8 => "Lance-Arc : 45 dégâts",
        9 => "Barrière 80 et recharge ×2",
        10 => "Lance-Arc : rebond sur 2e cible",
        11 => "Lance-Arc : 50 dégâts",
        12 => "Barrière : capacité 90",
        13 => "Lance-Arc : 55 dégâts",
        14 => "Barrière : capacité 100",
        15 => "Barrière : recharge rapide (20/s)",
        _ => "",
    }
}

// =========================================================================
// MAIN SIDEBAR RENDERER (SHARED BETWEEN INTERACTIVE MODSCREEN & PINNED HUD)
// =========================================================================

/// Renders the full-height right-docked Quests Sidebar in **Interactive** `ModScreen` mode
/// (100% opaque, clickable, scrollable, tooltips active, ZERO blur/scrim over the 3D world).
pub fn render_quests_sidebar(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    render_sidebar_core(host, draw, st, Some(buttons), Some(mouse), sw, sh, true)
}

/// Renders the full-height right-docked Quests Sidebar in **Pinned HUD** mode (`gui_layer_post`)
/// while the player plays freely (~88% opacity, live progress updates, `[J]` focus badge).
pub fn render_quests_sidebar_hud(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    sw: f32,
    sh: f32,
) {
    let _ = render_sidebar_core(host, draw, st, None, None, sw, sh, false);
}

#[allow(clippy::too_many_arguments)]
fn render_sidebar_core(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    mut buttons: Option<&mut Vec<HitButton>>,
    mouse_opt: Option<[f32; 2]>,
    sw: f32,
    sh: f32,
    interactive: bool,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
    if touch_mode && st.quest_sidebar.pinned {
        st.quest_sidebar.pinned = false;
    }

    let now = st.quest_sidebar.step_animations(
        interactive,
        st.modal_scroll,
        st.dragging_modal_scrollbar,
    );
    let ease = 1.0 - (1.0 - st.quest_sidebar.slide).powi(3);
    let alpha = 1.0 - st.quest_sidebar.pin_blend * (1.0 - PINNED_ALPHA);

    let base_rect = sidebar_rect(sw, sh);
    let slide_offset = ((1.0 - ease) * base_rect[2]).round();
    let rect = [base_rect[0] + slide_offset, base_rect[1], base_rect[2], base_rect[3]];
    let [x, y, w, h] = rect;
    st.quest_sidebar.last_rect = Some(rect);

    let core_tier = st.hud.core_tier.clamp(1, MAX_CORE_TIER);
    let cur_t = st.quest_tier_tab.clamp(1, MAX_CORE_TIER);
    let cur_era = era_for_tier(cur_t);
    let (era_bright, era_dark, _, _) = era_palette(cur_era);
    let mouse = mouse_opt.unwrap_or([-1000.0, -1000.0]);
    let mut tooltip: Option<Vec<Text>> = None;

    // 1. Full-Height Beveled Minecraft Stone Chassis (`#C6C6C6`) + Soft Left Drop Shadow
    draw_sidebar_chassis(draw, rect, alpha, era_bright, interactive);

    let pad_x = 7.0;
    let inner_x = x + pad_x;
    let inner_w = (w - pad_x * 2.0).max(120.0);

    // 2. Header Row (`y + 5..23`)
    let title = crate::i18n::tr(fr, "Quêtes", "Quests");
    draw_scaled_text(
        draw,
        title,
        [inner_x + 2.0, y + 6.5],
        0.94,
        mul_a(MC_TEXT_DARK, alpha),
        false,
        false,
    );
    let title_w = scaled_text_width(draw, title, 0.94, false);
    let done_str = format!(
        "{}/{} · {}/{}",
        st.hud.main_quests_done,
        st.hud.main_quests_total.max(1),
        st.hud.side_quests_done,
        st.hud.side_quests_total.max(1),
    );
    let right_controls_w = if interactive {
        if touch_mode { 18.0 } else { 36.0 }
    } else {
        30.0
    };
    let stats_x = inner_x + 2.0 + title_w + 5.0;
    if stats_x + scaled_text_width(draw, &done_str, 0.66, false) <= x + w - right_controls_w - 4.0 {
        draw_scaled_text(
            draw,
            &done_str,
            [stats_x, y + 8.5],
            0.66,
            mul_a(MC_GREEN_DARK, alpha),
            false,
            false,
        );
    }

    if interactive {
        let close_r = [x + w - 18.0, y + 5.0, 13.0, 13.0];
        if let Some(btns) = buttons.as_deref_mut() {
            draw_bx_close_btn(draw, btns, mouse, close_r, ButtonAction::QuestSidebarClose);
        }
        if point_in(mouse, close_r) {
            tooltip = Some(vec![Text::literal(crate::i18n::tr(
                fr,
                "Fermer la sidebar Quêtes",
                "Close Quests sidebar",
            ))]);
        }

        if !touch_mode {
            let pin_r = [x + w - 35.0, y + 5.0, 15.0, 13.0];
            let pin_hov = point_in(mouse, pin_r);
            let pinned = st.quest_sidebar.pinned;
            let pin_spr = if pin_hov || pinned { SPR_BTN_HI } else { SPR_BTN };
            let pin_tint = if pinned { 0xFFFF_E49E } else { 0xFFFF_FFFF };
            draw.gui_nine_slice(pin_spr, pin_r, pin_tint);
            let icon_col = if pinned {
                0xFFFF_D24A
            } else if pin_hov {
                0xFFFF_FFA0
            } else {
                0xFFE4_E8F0
            };
            draw_pin_icon(draw, pin_r[0] + 4.0, pin_r[1] + 3.0, pinned, icon_col);
            if let Some(btns) = buttons.as_deref_mut() {
                btns.push(HitButton {
                    rect: pin_r,
                    kind: ButtonAction::ToggleQuestSidebarPin,
                });
            }
            if pin_hov {
                let mut l1 = Text::literal(if pinned {
                    crate::i18n::tr(fr, "Épinglée en jeu (clic : désépingler)", "Pinned in-game (click to unpin)")
                } else {
                    crate::i18n::tr(fr, "Épingler pour jouer en l'affichant", "Pin to keep open while playing")
                });
                l1.style.color = Some(text_hex(0xFFF2_C94C));
                let mut l2 = Text::literal(if pinned {
                    crate::i18n::tr(
                        fr,
                        "Cliquez le monde à gauche ou Échap pour jouer",
                        "Click the world on the left or Esc to play",
                    )
                } else {
                    crate::i18n::tr(
                        fr,
                        "Reste affichée en direct pendant le minage et la construction",
                        "Stays live on-screen while mining & building",
                    )
                });
                l2.style.color = Some(text_hex(0xFFAA_B4C8));
                tooltip = Some(vec![l1, l2]);
            }
        }
    } else {
        // Pinned HUD mode: compact `[J]` keycap + golden pin indicator
        let key = crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS);
        let kw = (scaled_text_width(draw, &key, 0.72, false) + 8.0).max(15.0);
        let kx = x + w - kw - 6.0;
        let ky = y + 5.5;
        draw.fill([kx, ky, kw, 11.5], mul_a(0xFF14_1824, alpha));
        draw_rect_outline(draw, [kx, ky, kw, 11.5], 0.9, mul_a(era_bright, alpha * 0.9));
        let ktw = scaled_text_width(draw, &key, 0.72, false);
        draw_scaled_text(
            draw,
            &key,
            [kx + (kw - ktw) * 0.5, ky + 2.6],
            0.72,
            mul_a(BX_TEXT_WHITE, alpha),
            false,
            true,
        );
        draw_pin_icon(draw, kx - 10.0, ky + 2.2, true, mul_a(BX_GOLD, alpha));
    }

    draw_mc_divider_alpha(draw, inner_x, y + 21.5, inner_w, alpha);

    // 3. Navigation Level 1 — 3 Era Tabs (`Industrie` · `Stellaire` · `Atomique`)
    let era_y = y + 25.0;
    let era_h = 14.0;
    let era_gap = 2.0;
    let era_w = ((inner_w - era_gap * 2.0) / 3.0).floor();
    for era in 0u8..3 {
        let ex = inner_x + (era as f32) * (era_w + era_gap);
        let er = [ex, era_y, era_w, era_h];
        let (e_bright, _, lbl_fr, lbl_en) = era_palette(era);
        let active = cur_era == era;
        let era_locked = era_first_tier(era) > core_tier;
        let hov = interactive && point_in(mouse, er);

        let spr = if active || hov {
            SPR_BTN_HI
        } else if era_locked {
            SPR_BTN_DIS
        } else {
            SPR_BTN
        };
        let tint = if active {
            0xFFD8_EAFF
        } else if era_locked {
            0xFFDD_DDDD
        } else {
            0xFFFF_FFFF
        };
        draw.gui_nine_slice(spr, er, mul_a(tint, alpha));

        // Crisp 2px Era signature underline on active tab (1px subtle when inactive & unlocked)
        if active {
            draw.fill([ex + 1.5, era_y + era_h - 2.5, era_w - 3.0, 2.0], mul_a(e_bright, alpha));
        } else if !era_locked {
            draw.fill([ex + 2.0, era_y + era_h - 2.0, era_w - 4.0, 1.0], mul_a(e_bright, alpha * 0.55));
        }

        let lbl = crate::i18n::tr(fr, lbl_fr, lbl_en);
        let scale = if era_w < 58.0 { 0.64 } else { 0.70 };
        let lw = scaled_text_width(draw, lbl, scale, false);
        let lock_extra = if era_locked { 7.5 } else { 0.0 };
        let start_x = ex + ((era_w - (lw + lock_extra)) * 0.5).max(3.0);
        if era_locked {
            draw_padlock_small(
                draw,
                start_x,
                era_y + 3.0,
                mul_a(0xFFB4_BAC8, alpha),
                mul_a(0xFF8A_90A0, alpha),
            );
        }
        let txt_col = if active {
            0xFFFF_FFA0
        } else if hov {
            0xFFFF_FFD0
        } else if era_locked {
            0xFFB8_BCC8
        } else {
            BX_TEXT_WHITE
        };
        draw_scaled_text(
            draw,
            lbl,
            [start_x + lock_extra, era_y + (era_h - 8.0 * scale) * 0.5 - 0.5],
            scale,
            mul_a(txt_col, alpha),
            false,
            true,
        );

        if interactive
            && let Some(btns) = buttons.as_deref_mut()
        {
            btns.push(HitButton {
                rect: er,
                kind: ButtonAction::SelectQuestTier(tier_for_era_click(era, core_tier)),
            });
        }
    }

    // 4. Navigation Level 2 — 5 Tier Pills of the Selected Era (`1..5`, `S1..S5`, `A1..A5`)
    let pill_y = era_y + era_h + 2.5;
    let pill_h = 15.0;
    let pill_gap = 2.0;
    let pill_w = ((inner_w - pill_gap * 4.0) / 5.0).floor();
    let first_t = era_first_tier(cur_era);
    for idx in 0u32..5 {
        let t = first_t + idx;
        let px = inner_x + (idx as f32) * (pill_w + pill_gap);
        let pr = [px, pill_y, pill_w, pill_h];
        let active = cur_t == t;
        let locked = t > core_tier;
        let is_current_core = t == core_tier;
        let all_done = !locked
            && st.hud.quests.iter().filter(|q| q.phase == t).count() > 0
            && st.hud.quests.iter().filter(|q| q.phase == t).all(|q| q.completed);
        let hov = interactive && point_in(mouse, pr);

        let spr = if active || hov {
            SPR_BTN_HI
        } else if locked {
            SPR_BTN_DIS
        } else {
            SPR_BTN
        };
        let tint = if active {
            0xFFCC_E2FF
        } else if all_done {
            0xFFC2_F0CB
        } else if is_current_core {
            0xFFFF_ECC2
        } else {
            0xFFFF_FFFF
        };
        draw.gui_nine_slice(spr, pr, mul_a(tint, alpha));

        if active {
            draw.fill([px + 1.5, pill_y + pill_h - 2.2, pill_w - 3.0, 1.8], mul_a(era_bright, alpha));
        }

        let code = tier_short_code(t);
        let code_w = scaled_text_width(draw, code, 0.74, false);
        let icon_extra = if locked || all_done { 7.0 } else { 0.0 };
        let sx = px + ((pill_w - (code_w + icon_extra)) * 0.5).max(2.5);
        let txt_col = if active {
            0xFFFF_FFA0
        } else if locked {
            0xFFAA_B0BE
        } else {
            BX_TEXT_WHITE
        };
        draw_scaled_text(
            draw,
            code,
            [sx, pill_y + 4.0],
            0.74,
            mul_a(txt_col, alpha),
            false,
            true,
        );
        if locked {
            draw_padlock_small(
                draw,
                sx + code_w + 1.5,
                pill_y + 3.8,
                mul_a(0xFFB0_B6C4, alpha),
                mul_a(0xFF82_8896, alpha),
            );
        } else if all_done {
            draw_check_icon(draw, sx + code_w + 1.5, pill_y + 4.8, mul_a(BX_LIME, alpha));
        }
        // Bright Amber active-tier pip in top-right corner of the player's current Core tier
        if is_current_core {
            draw.fill([px + pill_w - 4.5, pill_y + 2.0, 2.5, 2.5], mul_a(BX_AMBER, alpha));
        }

        if interactive
            && let Some(btns) = buttons.as_deref_mut()
        {
            btns.push(HitButton {
                rect: pr,
                kind: ButtonAction::SelectQuestTier(t),
            });
        }
        if hov {
            let lock_note = match tier_lock_state(t, core_tier) {
                TierLockState::Open => None,
                TierLockState::NextTeaser => Some(crate::i18n::tr(
                    fr,
                    "Aperçu verrouillé · prochain palier",
                    "Locked preview · next tier",
                )),
                TierLockState::Classified => Some(crate::i18n::tr(
                    fr,
                    "Palier classifié · verrouillé",
                    "Classified tier · locked",
                )),
            };
            let mut l1 = Text::literal(tier_display_name_i18n(t, fr));
            l1.style.color = Some(text_hex(era_bright));
            let mut lines = vec![l1];
            if let Some(note) = lock_note {
                let mut l2 = Text::literal(note);
                l2.style.color = Some(text_hex(0xFFAA_B4C8));
                lines.push(l2);
            }
            tooltip = Some(lines);
        }
    }

    // 5. Tier Sub-Header: Tier Name + Completion Bar + Instant `↩ Mon palier` Jump Button
    let hdr_y = pill_y + pill_h + 3.5;
    let tier_quests: Vec<QuestProgress> = st
        .hud
        .quests
        .iter()
        .filter(|q| q.phase == cur_t)
        .cloned()
        .collect();
    let t_done = tier_quests.iter().filter(|q| q.completed).count();
    let t_tot = tier_quests.len().max(1);
    let lock_state = tier_lock_state(cur_t, core_tier);

    let show_jump_btn = interactive && cur_t != core_tier;
    let jump_w = if show_jump_btn {
        let lbl = crate::i18n::tr(fr, "Mon palier", "My tier");
        (scaled_text_width(draw, lbl, 0.64, false) + 10.0).max(46.0)
    } else {
        0.0
    };
    let count_str = format!("{t_done}/{t_tot}");
    let count_w = scaled_text_width(draw, &count_str, 0.72, false);
    let name_max_w = inner_w - if show_jump_btn { jump_w + 4.0 } else { count_w + 4.0 };
    let tier_name = tier_display_name_i18n(cur_t, fr);
    let tier_name_fit = fit_scaled_str(draw, tier_name, name_max_w, 0.78);
    draw_scaled_text(
        draw,
        &tier_name_fit,
        [inner_x + 1.0, hdr_y],
        0.78,
        mul_a(if lock_state == TierLockState::Open { MC_TEXT_DARK } else { MC_TEXT_SUB }, alpha),
        false,
        false,
    );

    if show_jump_btn {
        let jr = [inner_x + inner_w - jump_w, hdr_y - 1.5, jump_w, 11.5];
        if let Some(btns) = buttons.as_deref_mut() {
            draw_bx_button(
                draw,
                btns,
                mouse,
                jr,
                crate::i18n::tr(fr, "Mon palier", "My tier"),
                BxButtonStyle::PrimaryGold,
                false,
                Some(ButtonAction::SelectQuestTier(core_tier)),
            );
        }
    } else {
        draw_scaled_text(
            draw,
            &count_str,
            [inner_x + inner_w - count_w - 1.0, hdr_y + 0.5],
            0.72,
            mul_a(if t_done == t_tot { MC_GREEN_DARK } else { era_dark }, alpha),
            false,
            false,
        );
    }

    let bar_y = hdr_y + 10.5;
    let bar_ratio = if lock_state == TierLockState::Open {
        t_done as f32 / t_tot as f32
    } else {
        0.0
    };
    let bar_fill = if t_done == t_tot && lock_state == TierLockState::Open {
        BX_SAFE_GREEN
    } else {
        era_bright
    };
    let bar_w = if show_jump_btn { inner_w - count_w - 5.0 } else { inner_w };
    draw_bar_alpha(draw, [inner_x, bar_y, bar_w.max(40.0), 5.0], bar_ratio, bar_fill, alpha);
    if show_jump_btn {
        draw_scaled_text(
            draw,
            &count_str,
            [inner_x + inner_w - count_w - 1.0, bar_y - 0.5],
            0.66,
            mul_a(MC_TEXT_SUB, alpha),
            false,
            false,
        );
    }

    // 6. Scrollable Main Quest Viewport (`list_y .. footer_y - 3`)
    let footer_h = 18.0;
    let footer_y = y + h - footer_h;
    let list_y = bar_y + 7.5;
    let list_h = (footer_y - 3.0 - list_y).max(52.0);
    let list = [inner_x, list_y, inner_w, list_h];

    // Recessed stone groove background
    draw.fill(list, mul_a(0xFFA2_A2A2, alpha));
    draw.fill([list[0], list[1], list[2], 1.0], mul_a(MC_BEVEL_LO, alpha));
    draw.fill([list[0], list[1], 1.0, list[3]], mul_a(MC_BEVEL_LO, alpha));
    draw.fill([list[0], list[1] + list[3] - 1.0, list[2], 1.0], mul_a(MC_BEVEL_HI, alpha));
    draw.fill([list[0] + list[2] - 1.0, list[1], 1.0, list[3]], mul_a(MC_BEVEL_HI, alpha));

    if interactive {
        st.modal_clip_rect = Some(list);
    }

    match lock_state {
        TierLockState::Classified => {
            if interactive {
                st.modal_max_scroll = 0.0;
                st.modal_scroll = 0.0;
                st.quest_sidebar.scroll_display = 0.0;
            }
            render_classified_tier_monitor(
                draw,
                list,
                cur_t,
                cur_era,
                core_tier,
                &tier_quests,
                fr,
                alpha,
                interactive,
                buttons.as_deref_mut(),
                mouse,
            );
        }
        TierLockState::NextTeaser => {
            let clip = [list[0] + 1.0, list[1] + 1.0, list[2] - 8.0, list[3] - 2.0];
            let card_w = (clip[2] - 4.0).max(110.0);
            let content_h = measure_next_tier_teaser_height(draw, &tier_quests, card_w, fr);
            let max_scroll = (content_h - clip[3]).max(0.0);
            if interactive {
                st.modal_max_scroll = max_scroll;
                st.modal_scroll = st.modal_scroll.clamp(0.0, max_scroll);
            }
            let scroll = st.quest_sidebar.scroll_display.clamp(0.0, max_scroll);

            let _ = draw.push_clip(clip);
            let tip = render_next_tier_teaser_list(
                host,
                draw,
                clip,
                scroll,
                cur_t,
                era_bright,
                &tier_quests,
                fr,
                alpha,
                interactive,
                mouse,
            );
            let _ = draw.pop_clip();
            if tip.is_some() {
                tooltip = tip;
            }
            let sb_track = [list[0] + list[2] - 6.5, list[1] + 1.0, 5.5, list[3] - 2.0];
            if interactive && max_scroll > 0.5 {
                st.modal_scrollbar_rect = Some(sb_track);
            }
            draw_scrollbar_alpha(draw, sb_track, scroll, max_scroll, alpha);
        }
        TierLockState::Open => {
            let target_view = st
                .hud
                .world_overlay
                .quest_waypoint
                .as_ref()
                .and_then(|wp| quest_hud::target_view(host, wp.target, [sw, sh]));
            let clip = [list[0] + 1.0, list[1] + 1.0, list[2] - 8.0, list[3] - 2.0];
            let card_w = (clip[2] - 4.0).max(110.0);

            // Partition quests cleanly: Active hero, Open Main, Open Side, Completed
            let active_main_card = st
                .hud
                .active_main_card
                .as_ref()
                .filter(|c| {
                    if c.kind == QUEST_CARD_FORGE {
                        cur_t == core_tier && tier_quests.iter().filter(|q| !q.is_side).all(|q| q.completed)
                    } else {
                        tier_quests.iter().any(|q| q.id == c.quest_id && !q.completed)
                    }
                })
                .cloned();
            let active_side_card = st
                .hud
                .active_side_card
                .as_ref()
                .filter(|c| c.kind == QUEST_CARD_SIDE && tier_quests.iter().any(|q| q.id == c.quest_id && !q.completed))
                .cloned();

            let active_main_id = active_main_card
                .as_ref()
                .filter(|c| c.kind != QUEST_CARD_FORGE)
                .map(|c| c.quest_id.as_str())
                .unwrap_or("");
            let active_side_id = active_side_card
                .as_ref()
                .map(|c| c.quest_id.as_str())
                .unwrap_or("");

            let open_main: Vec<&QuestProgress> = tier_quests
                .iter()
                .filter(|q| !q.is_side && !q.completed && q.id != active_main_id)
                .collect();
            let open_side: Vec<&QuestProgress> = tier_quests
                .iter()
                .filter(|q| q.is_side && !q.completed && q.id != active_side_id)
                .collect();
            let completed: Vec<&QuestProgress> = tier_quests
                .iter()
                .filter(|q| q.completed)
                .collect();
            let all_open_done = active_main_card.is_none()
                && active_side_card.is_none()
                && open_main.is_empty()
                && open_side.is_empty();
            let show_completed_rows = st.quest_sidebar.completed_expanded || all_open_done;
            let expanded_id = st.quest_sidebar.expanded_quest_id.clone();

            // Pass 1 (measure) & Pass 2 (draw) via shared row geometry so scroll bounds are exact!
            let total_h = layout_open_tier(
                host,
                draw,
                clip,
                card_w,
                0.0,
                fr,
                era_bright,
                alpha,
                interactive,
                mouse,
                now,
                &st.quest_anim,
                &st.quest_sidebar,
                st.tick_counter,
                target_view,
                active_main_card.as_ref(),
                active_side_card.as_ref(),
                &open_main,
                &open_side,
                &completed,
                show_completed_rows,
                expanded_id.as_deref(),
                None,
                true,
            )
            .0;

            let max_scroll = (total_h - clip[3]).max(0.0);
            if interactive {
                st.modal_max_scroll = max_scroll;
                st.modal_scroll = st.modal_scroll.clamp(0.0, max_scroll);
            }
            let scroll = st.quest_sidebar.scroll_display.clamp(0.0, max_scroll);

            let _ = draw.push_clip(clip);
            let (_, tip) = layout_open_tier(
                host,
                draw,
                clip,
                card_w,
                scroll,
                fr,
                era_bright,
                alpha,
                interactive,
                mouse,
                now,
                &st.quest_anim,
                &st.quest_sidebar,
                st.tick_counter,
                target_view,
                active_main_card.as_ref(),
                active_side_card.as_ref(),
                &open_main,
                &open_side,
                &completed,
                show_completed_rows,
                expanded_id.as_deref(),
                buttons.as_deref_mut(),
                false,
            );
            let _ = draw.pop_clip();
            if tip.is_some() {
                tooltip = tip;
            }
            let sb_track = [list[0] + list[2] - 6.5, list[1] + 1.0, 5.5, list[3] - 2.0];
            if interactive && max_scroll > 0.5 {
                st.modal_scrollbar_rect = Some(sb_track);
            }
            draw_scrollbar_alpha(draw, sb_track, scroll, max_scroll, alpha);
        }
    }

    // 7. Slim Footer Bar (`Guide 3D` native checkbox + contextual `[J]` hint)
    draw_mc_divider_alpha(draw, inner_x, footer_y, inner_w, alpha);
    let cb_y = footer_y + 3.0;
    let guide_lbl = crate::i18n::tr(fr, "Guide 3D", "3D Guide");
    let cb_w = 16.0 + scaled_text_width(draw, guide_lbl, 0.74, false) + 4.0;
    let cb_hit = [inner_x, cb_y, cb_w, 12.0];
    let cb_hov = interactive && point_in(mouse, cb_hit);
    let cb_spr = match (st.hud.quest_guide_enabled, cb_hov) {
        (true, true) => SPR_CHECKBOX_SEL_HI,
        (true, false) => SPR_CHECKBOX_SEL,
        (false, true) => SPR_CHECKBOX_HI,
        (false, false) => SPR_CHECKBOX,
    };
    let box_r = [inner_x, cb_y, 11.5, 11.5];
    if !draw.sprite(cb_spr, [0.0, 0.0, 20.0, 20.0], box_r, Some(mul_a(0xFFFF_FFFF, alpha))) {
        draw.fill(box_r, mul_a(MC_MONITOR_BG, alpha));
        if st.hud.quest_guide_enabled {
            draw_check_icon(draw, box_r[0] + 3.0, box_r[1] + 3.0, mul_a(BX_LIME, alpha));
        }
    }
    draw_scaled_text(
        draw,
        guide_lbl,
        [inner_x + 14.5, cb_y + 2.5],
        0.74,
        mul_a(MC_TEXT_DARK, alpha),
        false,
        false,
    );
    if interactive
        && let Some(btns) = buttons
    {
        btns.push(HitButton {
            rect: cb_hit,
            kind: ButtonAction::Send(UiAction::ToggleQuestGuide),
        });
    }

    let key = crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS);
    let hint = if !interactive {
        if fr { format!("[{key}] Interagir") } else { format!("[{key}] Interact") }
    } else if st.quest_sidebar.pinned {
        crate::i18n::tr(fr, "Clic monde : jouer", "Click world: play").to_owned()
    } else if fr {
        format!("←→ Palier · [{key}] Fermer")
    } else {
        format!("←→ Tier · [{key}] Close")
    };
    let hint_max_w = (inner_w - cb_w - 4.0).max(36.0);
    let hint_fit = fit_scaled_str(draw, &hint, hint_max_w, 0.62);
    let hw = scaled_text_width(draw, &hint_fit, 0.62, false);
    draw_scaled_text(
        draw,
        &hint_fit,
        [inner_x + inner_w - hw - 1.0, cb_y + 3.2],
        0.62,
        mul_a(MC_TEXT_SUB, alpha),
        false,
        false,
    );

    (rect, tooltip)
}

// =========================================================================
// CASE A: OPEN TIER LIST (ACTIVE HERO MONITOR + ACCORDION CARDS + SIDE + COMPLETED)
// =========================================================================

#[allow(clippy::too_many_arguments)]
fn layout_open_tier(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    card_w: f32,
    scroll: f32,
    fr: bool,
    era_bright: u32,
    alpha: f32,
    interactive: bool,
    mouse: [f32; 2],
    now: horizon_os::time::Instant,
    anim: &QuestHudAnim,
    sb: &QuestSidebarState,
    tick: u32,
    target_view: Option<TargetView>,
    active_main: Option<&ActiveQuestCard>,
    active_side: Option<&ActiveQuestCard>,
    open_main: &[&QuestProgress],
    open_side: &[&QuestProgress],
    completed: &[&QuestProgress],
    show_completed_rows: bool,
    expanded_id: Option<&str>,
    mut buttons: Option<&mut Vec<HitButton>>,
    measure_only: bool,
) -> (f32, Option<Vec<Text>>) {
    let cx = clip[0] + 2.0;
    let mut y = clip[1] + 3.0 - scroll;
    let start_y = y;
    let mut tooltip: Option<Vec<Text>> = None;

    // 1. Active Main Quest (or Endless Forge) inside a recessed `#141824` Dark Industrial Monitor
    if let Some(card) = active_main {
        let is_expanded = expanded_id.is_some_and(|id| id == card.quest_id && !id.is_empty());
        let (h, tip) = draw_active_hero_monitor(
            host,
            draw,
            clip,
            [cx, y, card_w],
            card,
            era_bright,
            false,
            anim,
            target_view,
            tick,
            fr,
            alpha,
            interactive,
            mouse,
            is_expanded,
            buttons.as_deref_mut(),
            measure_only,
        );
        if tip.is_some() {
            tooltip = tip;
        }
        y += h + 4.0;
    }

    // 2. Remaining Open Main Quests (Scannable Raised Stone Cards + Click-to-Expand Accordion)
    for q in open_main {
        let is_expanded = expanded_id.is_some_and(|id| id == q.id);
        let flash = sb.completion_flash(&q.id, now);
        let (h, tip) = draw_open_quest_card(
            host,
            draw,
            clip,
            [cx, y, card_w],
            q,
            era_bright,
            alpha,
            fr,
            interactive,
            mouse,
            is_expanded,
            flash,
            buttons.as_deref_mut(),
            measure_only,
        );
        if tip.is_some() {
            tooltip = tip;
        }
        y += h + 3.0;
    }

    // 3. Open Side Quests Section (Cyan Accent)
    if active_side.is_some() || !open_side.is_empty() {
        let sec_h = 12.0;
        if !measure_only && y + sec_h >= clip[1] && y <= clip[1] + clip[3] {
            draw.fill([cx + 1.0, y + 4.5, 4.0, 4.0], mul_a(BX_CYAN, alpha));
            let side_hdr = crate::i18n::tr(fr, "QUÊTES ANNEXES", "SIDE QUESTS");
            draw_scaled_text(
                draw,
                side_hdr,
                [cx + 8.0, y + 3.0],
                0.66,
                mul_a(MC_CYAN_DARK, alpha),
                true,
                false,
            );
            let sw_lbl = scaled_text_width(draw, side_hdr, 0.66, true);
            let line_x = cx + 11.0 + sw_lbl;
            let line_w = (card_w - (line_x - cx) - 2.0).max(0.0);
            if line_w > 6.0 {
                draw.fill([line_x, y + 6.0, line_w, 1.0], mul_a(MC_BEVEL_LO, alpha * 0.7));
            }
        }
        y += sec_h + 2.0;

        if let Some(scard) = active_side {
            let is_expanded = expanded_id.is_some_and(|id| id == scard.quest_id);
            let (h, tip) = draw_active_hero_monitor(
                host,
                draw,
                clip,
                [cx, y, card_w],
                scard,
                BX_CYAN,
                true,
                anim,
                None,
                tick,
                fr,
                alpha,
                interactive,
                mouse,
                is_expanded,
                buttons.as_deref_mut(),
                measure_only,
            );
            if tip.is_some() {
                tooltip = tip;
            }
            y += h + 3.5;
        }

        for q in open_side {
            let is_expanded = expanded_id.is_some_and(|id| id == q.id);
            let flash = sb.completion_flash(&q.id, now);
            let (h, tip) = draw_open_quest_card(
                host,
                draw,
                clip,
                [cx, y, card_w],
                q,
                BX_CYAN,
                alpha,
                fr,
                interactive,
                mouse,
                is_expanded,
                flash,
                buttons.as_deref_mut(),
                measure_only,
            );
            if tip.is_some() {
                tooltip = tip;
            }
            y += h + 3.0;
        }
    }

    // 4. Collapsible Completed Section at the Bottom
    if !completed.is_empty() {
        let hdr_h = 15.0;
        let hr = [cx, y, card_w, hdr_h];
        if !measure_only && y + hdr_h >= clip[1] && y <= clip[1] + clip[3] {
            let hov = interactive && point_in(mouse, hr) && point_in(mouse, clip);
            let bg = if hov { 0xFFD9_ECDD } else { 0xFFCC_DFD0 };
            draw_stone_card_alpha(draw, hr, bg, Some(MC_GREEN_DARK), Some(BX_SAFE_GREEN), alpha);
            draw_chevron_icon(
                draw,
                hr[0] + 6.5,
                hr[1] + 5.0,
                show_completed_rows,
                mul_a(MC_GREEN_DARK, alpha),
            );
            let lbl = if fr {
                format!("Terminées ({})", completed.len())
            } else {
                format!("Completed ({})", completed.len())
            };
            draw_scaled_text(
                draw,
                &lbl,
                [hr[0] + 15.0, hr[1] + 4.3],
                0.72,
                mul_a(MC_GREEN_DARK, alpha),
                false,
                false,
            );
            if interactive
                && let Some(btns) = buttons.as_deref_mut()
                && let Some(clipped) = clip_hit_rect(hr, clip)
            {
                btns.push(HitButton {
                    rect: clipped,
                    kind: ButtonAction::ToggleQuestCompletedSection,
                });
            }
        }
        y += hdr_h + 2.5;

        if show_completed_rows {
            for q in completed {
                let is_expanded = expanded_id.is_some_and(|id| id == q.id);
                let flash = sb.completion_flash(&q.id, now);
                let (h, tip) = draw_completed_quest_row(
                    host,
                    draw,
                    clip,
                    [cx, y, card_w],
                    q,
                    alpha,
                    fr,
                    interactive,
                    mouse,
                    is_expanded,
                    flash,
                    buttons.as_deref_mut(),
                    measure_only,
                );
                if tip.is_some() {
                    tooltip = tip;
                }
                y += h + 2.0;
            }
        }
    }

    ((y - start_y) + 4.0, tooltip)
}

/// Recessed dark industrial monitor (`#141824`) for the Active Main Quest, Active Side Quest,
/// or Endless Forge order. Shows exact live `QuestStep`, live progress bar, reward sprite,
/// and contextual `Fabriquer [K]` shortcut when hand-crafting applies.
#[allow(clippy::too_many_arguments)]
fn draw_active_hero_monitor(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    pos_w: [f32; 3],
    card: &ActiveQuestCard,
    accent: u32,
    is_side: bool,
    anim: &QuestHudAnim,
    target_view: Option<TargetView>,
    tick: u32,
    fr: bool,
    alpha: f32,
    interactive: bool,
    mouse: [f32; 2],
    expanded: bool,
    mut buttons: Option<&mut Vec<HitButton>>,
    measure_only: bool,
) -> (f32, Option<Vec<Text>>) {
    let [x, y, w] = pos_w;
    let is_forge = card.kind == QUEST_CARD_FORGE;
    let objective = quest_hud::card_objective(card, fr);
    let words: StepWords = quest_hud::step_words(host, fr, &card.step, &objective);

    let title = if is_forge {
        match (fr, card.headline.contains("Matter")) {
            (true, true) => format!("Commande Matière n°{}", card.index),
            (true, false) => format!("Commande Étoile n°{}", card.index),
            (false, true) => format!("Matter Order #{}", card.index),
            (false, false) => format!("Star Order #{}", card.index),
        }
    } else {
        quest_hud::quest_title(&card.quest_id, &card.title, &card.title_fr, fr)
    };

    let title_lines = wrap_scaled(draw, &title, w - 18.0, 0.80);
    let title_h = (title_lines.len().max(1) as f32) * 9.0;

    // Step box measurement
    let step_text_w = (w - 14.0 - 24.0).max(60.0);
    let obj_lines = wrap_scaled(draw, &words.object, step_text_w, 0.76);
    let mut step_line_count = 1 + obj_lines.len().min(3);
    if !words.place.is_empty() {
        step_line_count += 1;
    }
    if !words.hint.is_empty() {
        step_line_count += 1;
    }
    let step_inner_h = ((step_line_count as f32) * 8.2).max(20.0);
    let step_box_h = step_inner_h + 6.0;

    // Optional expanded full objective flavor text
    let extra_obj_lines = if expanded && !objective.is_empty() && card.step.verb != StepVerb::Objective {
        wrap_scaled(draw, &objective, w - 14.0, 0.66)
    } else {
        Vec::new()
    };
    let extra_obj_h = if extra_obj_lines.is_empty() {
        0.0
    } else {
        (extra_obj_lines.len() as f32) * 7.8 + 4.0
    };

    let has_progress = card.need > 1 || target_view.is_some();
    let progress_h = if has_progress { 11.0 } else { 0.0 };
    let reward_h = if is_forge { 15.0 } else { 13.0 };
    let show_craft_btn = interactive && !is_forge && step_offers_hand_craft(&card.step);
    let craft_btn_h = if show_craft_btn { 16.0 } else { 0.0 };

    let total_h = 14.0 + title_h + 3.0 + step_box_h + extra_obj_h + 3.5 + progress_h + reward_h + craft_btn_h + 4.0;
    if measure_only || y + total_h < clip[1] || y > clip[1] + clip[3] {
        return (total_h, None);
    }

    let rect = [x, y, w, total_h];
    let mut tooltip = None;

    // Breathing halo while a new mission just started
    if !is_side && !is_forge && anim.new_ticks > 0 {
        let pulse = 0.40 + 0.45 * ((tick as f32) * 0.22).sin().abs();
        draw_rect_outline(draw, [x - 1.0, y - 1.0, w + 2.0, total_h + 2.0], 1.0, mul_a(accent, pulse * alpha));
    }

    draw_monitor_alpha(draw, rect, alpha, Some(accent));
    // Subtle Era tinted top strip inside monitor
    draw.fill([x + 3.5, y + 1.0, w - 4.5, 11.0], mul_a(0xFF1A_2236, alpha));
    draw.fill([x + 3.5, y + 12.0, w - 4.5, 1.0], mul_a(accent, alpha * 0.45));

    let eyebrow = if is_forge {
        crate::i18n::tr(fr, "FORGE SANS FIN", "ENDLESS FORGE").to_owned()
    } else if is_side {
        crate::i18n::tr(fr, "ANNEXE EN COURS", "ACTIVE SIDE QUEST").to_owned()
    } else if anim.new_ticks > 0 {
        crate::i18n::tr(fr, "NOUVELLE MISSION", "NEW MISSION").to_owned()
    } else if card.total > 0 {
        if fr {
            format!("EN COURS · MISSION {}/{}", card.index, card.total)
        } else {
            format!("ACTIVE · MISSION {}/{}", card.index, card.total)
        }
    } else {
        crate::i18n::tr(fr, "MISSION EN COURS", "ACTIVE MISSION").to_owned()
    };
    draw_scaled_text(draw, &eyebrow, [x + 6.5, y + 3.3], 0.64, mul_a(accent, alpha), true, false);

    // Expand chevron (if clicking toggles full objective text)
    if interactive && !is_forge && !card.quest_id.is_empty() && card.step.verb != StepVerb::Objective {
        draw_chevron_icon(draw, x + w - 10.5, y + 4.0, expanded, mul_a(BX_TEXT_MUTED, alpha));
    }

    // Quest Title
    let mut ty = y + 14.5;
    for line in &title_lines {
        draw_scaled_text(draw, line, [x + 6.5, ty], 0.80, mul_a(BX_TEXT_WHITE, alpha), true, true);
        ty += 9.0;
    }

    // Recessed Inner Step Box (`#1D2436`)
    let sb_x = x + 6.0;
    let sb_y = ty + 2.0;
    let sb_w = w - 12.0;
    draw.fill([sb_x, sb_y, sb_w, step_box_h], mul_a(MC_MONITOR_CARD, alpha));
    let step_flash = if !is_side {
        f32::from(anim.step_flash) / 24.0
    } else {
        0.0
    };
    draw_rect_outline(
        draw,
        [sb_x, sb_y, sb_w, step_box_h],
        0.85,
        mul_a(if step_flash > 0.0 { accent } else { 0xFF33_3F59 }, alpha),
    );

    // 18×18 Step Icon Slot
    let icon_id = if !words.icon.is_empty() {
        words.icon.as_str()
    } else if !card.icon_item.is_empty() {
        card.icon_item.as_str()
    } else {
        quest_icon_item(find_quest(&card.quest_id))
    };
    let slot_r = [sb_x + 3.0, sb_y + ((step_box_h - 18.0) * 0.5).floor(), 18.0, 18.0];
    draw_item_slot_box(host, draw, slot_r, icon_id, 0xFF10_141F, Some(accent), alpha);
    if step_flash > 0.0 {
        draw.fill([slot_r[0] + 1.0, slot_r[1] + 1.0, 16.0, 16.0], mul_a(accent, 0.45 * step_flash * alpha));
    }
    if interactive && point_in(mouse, slot_r) && point_in(mouse, clip) {
        tooltip = Some(item_tooltip(host, fr, icon_id, None));
    }

    // Step text lines (Verb, Object, Place, Hint)
    let stx = sb_x + 24.0;
    let mut sty = sb_y + 3.0;
    draw_fitted_text(draw, &words.verb, [stx, sty], step_text_w, 0.68, mul_a(accent, alpha), true, false);
    sty += 8.0;
    for line in obj_lines.iter().take(3) {
        draw_scaled_text(draw, line, [stx, sty], 0.76, mul_a(BX_TEXT_WHITE, alpha), false, true);
        sty += 8.2;
    }
    if !words.place.is_empty() {
        draw.fill([stx + 1.0, sty + 2.5, 2.5, 1.0], mul_a(accent, alpha));
        draw.fill([stx + 1.8, sty + 1.8, 1.0, 2.5], mul_a(accent, alpha));
        draw_fitted_text(
            draw,
            &words.place,
            [stx + 5.5, sty],
            step_text_w - 6.0,
            0.66,
            mul_a(BX_TEXT_MUTED, alpha),
            false,
            false,
        );
        sty += 8.0;
    }
    if !words.hint.is_empty() {
        draw_fitted_text(
            draw,
            &words.hint,
            [stx, sty],
            step_text_w,
            0.64,
            mul_a(BX_TEXT_MUTED, alpha),
            false,
            false,
        );
    }

    let mut cur_y = sb_y + step_box_h + 3.0;

    // Optional expanded full objective text
    if !extra_obj_lines.is_empty() {
        for line in &extra_obj_lines {
            draw_scaled_text(draw, line, [x + 7.0, cur_y], 0.66, mul_a(0xFFC0_CAE0, alpha), false, false);
            cur_y += 7.8;
        }
        cur_y += 2.5;
    }

    // Live progress bar + target distance arrow
    if has_progress {
        let gain_flash = if !is_side {
            f32::from(anim.gain_flash) / 30.0
        } else {
            0.0
        };
        draw_monitor_progress_row(
            draw,
            x + 6.5,
            cur_y,
            w - 13.0,
            card.have,
            card.need,
            target_view,
            gain_flash,
            accent,
            alpha,
        );
        cur_y += progress_h;
    }

    // Divider + Reward row (or Endless Forge chips)
    draw.fill([x + 6.0, cur_y, w - 12.0, 1.0], mul_a(0x28FF_FFFF, alpha));
    cur_y += 2.5;
    if is_forge {
        quest_hud::draw_chips(host, draw, card, x + 6.5, cur_y, w - 13.0);
        cur_y += 13.0;
    } else if !card.reward_item.is_empty() {
        let rew_lbl = crate::i18n::tr(fr, "Récompense", "Reward");
        let item_name = crate::i18n::item_label(host, fr, &card.reward_item);
        let full_rew = format!("+{} {}", card.reward_count, item_name);
        let rw_max = w - 13.0;
        let show_head = scaled_text_width(draw, rew_lbl, 0.64, false)
            + 16.0
            + scaled_text_width(draw, &full_rew, 0.68, false)
            <= rw_max;
        if show_head {
            draw_scaled_text(draw, rew_lbl, [x + 6.5, cur_y + 1.5], 0.64, mul_a(BX_TEXT_MUTED, alpha), false, false);
        }
        let rew_fit = fit_scaled_str(draw, &full_rew, rw_max - 13.0, 0.68);
        let rfw = scaled_text_width(draw, &rew_fit, 0.68, false);
        let icon_x = x + w - 6.5 - rfw - 11.5;
        let rew_r = [icon_x, cur_y, 10.0, 10.0];
        draw_item_id(host, draw, &card.reward_item, [icon_x, cur_y], 10.0);
        draw_scaled_text(
            draw,
            &rew_fit,
            [x + w - 6.5 - rfw, cur_y + 1.3],
            0.68,
            mul_a(BX_GOLD, alpha),
            false,
            true,
        );
        if interactive && point_in(mouse, [icon_x, cur_y, rfw + 12.0, 11.0]) && point_in(mouse, clip) {
            tooltip = Some(item_tooltip(
                host,
                fr,
                &card.reward_item,
                Some(&format!(
                    "{}: ×{}",
                    crate::i18n::tr(fr, "Récompense", "Reward"),
                    card.reward_count
                )),
            ));
        }
        let _ = rew_r;
        cur_y += 12.0;
    }

    // Contextual `Fabriquer [K]` button if step asks to hand-craft
    let mut craft_rect: Option<[f32; 4]> = None;
    if show_craft_btn {
        let cr = [x + 6.5, cur_y + 1.5, w - 13.0, 13.5];
        craft_rect = Some(cr);
        let key = crate::keybinds::key_badge(crate::keybinds::KEY_DIRECT_CRAFT);
        let lbl = if fr {
            format!("Fabriquer [{key}]")
        } else {
            format!("Hand Craft [{key}]")
        };
        if let Some(btns) = buttons.as_deref_mut()
            && let Some(clipped) = clip_hit_rect(cr, clip)
        {
            let clipped_mouse = if point_in(mouse, clip) { mouse } else { [-1000.0, -1000.0] };
            draw_bx_button(
                draw,
                btns,
                clipped_mouse,
                cr,
                &lbl,
                BxButtonStyle::PrimaryGreen,
                false,
                None,
            );
            btns.push(HitButton {
                rect: clipped,
                kind: ButtonAction::Send(UiAction::OpenDirectCraft),
            });
        }
    }

    // Clicking the hero monitor toggles expanded flavor description (excluding craft button rect)
    if interactive
        && !is_forge
        && !card.quest_id.is_empty()
        && card.step.verb != StepVerb::Objective
        && let Some(btns) = buttons
    {
        let hit_h = craft_rect.map_or(total_h, |cr| (cr[1] - y - 1.0).max(20.0));
        if let Some(clipped) = clip_hit_rect([x, y, w, hit_h], clip) {
            btns.push(HitButton {
                rect: clipped,
                kind: ButtonAction::ToggleQuestExpanded(card.quest_id.clone()),
            });
        }
    }

    (total_h, tooltip)
}

/// Scannable raised stone card for an open Main or Side quest with click-to-expand accordion.
#[allow(clippy::too_many_arguments)]
fn draw_open_quest_card(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    pos_w: [f32; 3],
    q: &QuestProgress,
    rail_accent: u32,
    alpha: f32,
    fr: bool,
    interactive: bool,
    mouse: [f32; 2],
    expanded: bool,
    flash: f32,
    mut buttons: Option<&mut Vec<HitButton>>,
    measure_only: bool,
) -> (f32, Option<Vec<Text>>) {
    let [x, y, w] = pos_w;
    let def = find_quest(&q.id);
    let icon_id = quest_icon_item(def);
    let reward_item = def.map(|d| d.reward_item).unwrap_or("");
    let reward_count = def.map(|d| d.reward_count).unwrap_or(1);
    let core_role = core_quest_role(&q.id, def);
    let is_core = core_role != CoreQuestRole::None;
    let q_title = if fr && !q.title_fr.is_empty() { q.title_fr.as_str() } else { q.title.as_str() };
    let q_obj = if fr && !q.objective_fr.is_empty() { q.objective_fr.as_str() } else { q.objective.as_str() };

    let text_x = x + 28.0;
    let text_w = (w - 38.0).max(60.0);
    let title_lines = wrap_scaled(draw, q_title, text_w, 0.76);
    let shown_title_lines = if expanded { title_lines.len().max(1) } else { title_lines.len().clamp(1, 2) };
    let top_h = ((shown_title_lines as f32) * 8.4 + 12.5).max(26.0);

    let obj_lines = if expanded {
        wrap_scaled(draw, q_obj, w - 14.0, 0.68)
    } else {
        Vec::new()
    };
    let show_craft = expanded && interactive && is_hand_craftable(icon_id);
    let exp_h = if expanded {
        4.0 + (obj_lines.len() as f32) * 8.0 + 12.5 + if show_craft { 15.5 } else { 0.0 }
    } else {
        0.0
    };
    let total_h = top_h + exp_h + 2.0;

    if measure_only || y + total_h < clip[1] || y > clip[1] + clip[3] {
        return (total_h, None);
    }

    let rect = [x, y, w, total_h];
    let hov = interactive && point_in(mouse, rect) && point_in(mouse, clip);
    let bg = if hov {
        0xFFE4_E4E4
    } else if expanded {
        0xFFDF_DFDF
    } else {
        MC_BG_LIGHT
    };
    let rail = if is_core { BX_GOLD } else { rail_accent };
    let border = if flash > 0.0 {
        Some(BX_GOLD)
    } else if expanded {
        Some(MC_BEVEL_LO)
    } else {
        None
    };
    draw_stone_card_alpha(draw, rect, bg, border, Some(rail), alpha);

    // 18×18 Item Icon Slot
    let slot_r = [x + 6.0, y + 4.0, 18.0, 18.0];
    draw_item_slot_box(host, draw, slot_r, icon_id, 0xFF8B_8B8B, None, alpha);
    let mut tooltip = None;
    if interactive && point_in(mouse, slot_r) && point_in(mouse, clip) {
        tooltip = Some(item_tooltip(host, fr, icon_id, None));
    }

    // Expand chevron top-right
    if interactive {
        draw_chevron_icon(
            draw,
            x + w - 9.5,
            y + 5.5,
            expanded,
            mul_a(if hov { MC_TEXT_DARK } else { MC_TEXT_SUB }, alpha),
        );
    }

    // Quest Title
    let mut ty = y + 3.5;
    for line in title_lines.iter().take(shown_title_lines) {
        draw_scaled_text(draw, line, [text_x, ty], 0.76, mul_a(MC_TEXT_DARK, alpha), false, false);
        ty += 8.4;
    }

    // Compact bottom meta row: Core badge or mini progress bar + right-aligned reward icon chip
    let meta_y = (ty + 0.5).max(y + 15.0);
    let mut rew_right_w = 0.0;
    if !reward_item.is_empty() {
        let count_lbl = format!("×{reward_count}");
        let cw = scaled_text_width(draw, &count_lbl, 0.66, false);
        rew_right_w = 11.5 + cw + 4.0;
        let rx = x + w - 4.0 - cw;
        let ix = rx - 11.0;
        draw_item_id(host, draw, reward_item, [ix, meta_y - 1.5], 10.0);
        draw_scaled_text(draw, &count_lbl, [rx, meta_y], 0.66, mul_a(MC_AMBER_DARK, alpha), false, false);
        if interactive && point_in(mouse, [ix - 1.0, meta_y - 2.0, rew_right_w, 11.0]) && point_in(mouse, clip) {
            tooltip = Some(item_tooltip(
                host,
                fr,
                reward_item,
                Some(&format!(
                    "{}: ×{}",
                    crate::i18n::tr(fr, "Récompense", "Reward"),
                    reward_count
                )),
            ));
        }
    }

    let left_meta_w = (w - (text_x - x) - rew_right_w - 4.0).max(20.0);
    if is_core {
        draw_diamond_icon(draw, text_x, meta_y + 0.5, mul_a(BX_GOLD, alpha));
        let base_tag = match core_role {
            CoreQuestRole::CoreGate => crate::i18n::tr(fr, "REQUIS CŒUR", "CORE GATE"),
            CoreQuestRole::CoreTierUpgrade => crate::i18n::tr(fr, "PALIER CŒUR", "CORE TIER"),
            CoreQuestRole::None => "",
        };
        let tag = if q.target > 1 {
            format!("{base_tag} {}/{}", q.current.min(q.target), q.target)
        } else {
            base_tag.to_owned()
        };
        draw_fitted_text(
            draw,
            &tag,
            [text_x + 7.0, meta_y + 0.5],
            (left_meta_w - 7.0).max(16.0),
            0.62,
            mul_a(MC_AMBER_DARK, alpha),
            true,
            false,
        );
    } else if q.target > 1 {
        let prog_lbl = format!("{}/{}", q.current.min(q.target), q.target);
        let pw = scaled_text_width(draw, &prog_lbl, 0.64, false);
        let bw = (left_meta_w - pw - 4.0).max(16.0);
        draw_bar_alpha(
            draw,
            [text_x, meta_y + 1.2, bw, 4.0],
            (q.current as f32 / q.target.max(1) as f32).clamp(0.0, 1.0),
            rail,
            alpha,
        );
        draw_scaled_text(draw, &prog_lbl, [text_x + bw + 3.0, meta_y], 0.64, mul_a(MC_TEXT_SUB, alpha), false, false);
    } else if let Some(d) = def
        && !d.steps().is_empty()
    {
        let st_lbl = if fr {
            format!("{} étapes", d.steps().len())
        } else {
            format!("{} steps", d.steps().len())
        };
        draw_scaled_text(draw, &st_lbl, [text_x, meta_y], 0.62, mul_a(MC_TEXT_SUB, alpha), false, false);
    } else if !expanded {
        // Subtle 1-line objective teaser when collapsed & single-target
        draw_fitted_text(draw, q_obj, [text_x, meta_y + 0.3], left_meta_w, 0.62, mul_a(MC_TEXT_SUB, alpha), false, false);
    }

    // Expanded accordion detail: full wrapped objective + full localized reward + contextual Craft button
    let mut craft_y: Option<f32> = None;
    if expanded {
        let mut ey = y + top_h + 1.0;
        draw_mc_divider_alpha(draw, x + 6.0, ey, w - 12.0, alpha);
        ey += 3.5;
        for line in &obj_lines {
            draw_scaled_text(draw, line, [x + 7.0, ey], 0.68, mul_a(MC_TEXT_SUB, alpha), false, false);
            ey += 8.0;
        }
        ey += 1.5;
        if !reward_item.is_empty() {
            let full_rew = format!(
                "{} : +{} {}",
                crate::i18n::tr(fr, "Récompense", "Reward"),
                reward_count,
                crate::i18n::item_label(host, fr, reward_item)
            );
            draw_fitted_text(draw, &full_rew, [x + 7.0, ey], w - 14.0, 0.66, mul_a(MC_AMBER_DARK, alpha), false, false);
            ey += 10.5;
        }
        if show_craft {
            craft_y = Some(ey);
            let cr = [x + 7.0, ey, w - 14.0, 13.0];
            let key = crate::keybinds::key_badge(crate::keybinds::KEY_DIRECT_CRAFT);
            let lbl = if fr {
                format!("Fabriquer [{key}]")
            } else {
                format!("Hand Craft [{key}]")
            };
            if let Some(btns) = buttons.as_deref_mut()
                && let Some(clipped) = clip_hit_rect(cr, clip)
            {
                let clipped_mouse = if point_in(mouse, clip) { mouse } else { [-1000.0, -1000.0] };
                draw_bx_button(draw, btns, clipped_mouse, cr, &lbl, BxButtonStyle::PrimaryGreen, false, None);
                btns.push(HitButton {
                    rect: clipped,
                    kind: ButtonAction::Send(UiAction::OpenDirectCraft),
                });
            }
        }
    }

    // Click card body to toggle accordion expansion (excluding contextual Craft button)
    if interactive
        && let Some(btns) = buttons
    {
        let hit_h = craft_y.map_or(total_h, |cy| (cy - y - 1.0).max(20.0));
        if let Some(clipped) = clip_hit_rect([x, y, w, hit_h], clip) {
            btns.push(HitButton {
                rect: clipped,
                kind: ButtonAction::ToggleQuestExpanded(q.id.clone()),
            });
        }
    }

    (total_h, tooltip)
}

/// Compact muted-green row for a completed quest, expandable on click to re-read details.
#[allow(clippy::too_many_arguments)]
fn draw_completed_quest_row(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    pos_w: [f32; 3],
    q: &QuestProgress,
    alpha: f32,
    fr: bool,
    interactive: bool,
    mouse: [f32; 2],
    expanded: bool,
    flash: f32,
    buttons: Option<&mut Vec<HitButton>>,
    measure_only: bool,
) -> (f32, Option<Vec<Text>>) {
    let [x, y, w] = pos_w;
    let def = find_quest(&q.id);
    let icon_id = quest_icon_item(def);
    let reward_item = def.map(|d| d.reward_item).unwrap_or("");
    let reward_count = def.map(|d| d.reward_count).unwrap_or(1);
    let q_title = if fr && !q.title_fr.is_empty() { q.title_fr.as_str() } else { q.title.as_str() };
    let q_obj = if fr && !q.objective_fr.is_empty() { q.objective_fr.as_str() } else { q.objective.as_str() };

    let obj_lines = if expanded {
        wrap_scaled(draw, q_obj, w - 14.0, 0.66)
    } else {
        Vec::new()
    };
    let base_h = 17.0;
    let total_h = base_h + if expanded { (obj_lines.len() as f32) * 7.8 + 13.0 } else { 0.0 };

    if measure_only || y + total_h < clip[1] || y > clip[1] + clip[3] {
        return (total_h, None);
    }

    let rect = [x, y, w, total_h];
    let hov = interactive && point_in(mouse, rect) && point_in(mouse, clip);
    let bg = if flash > 0.0 {
        0xFFE8_F0C8
    } else if hov {
        0xFFDC_EEDF
    } else {
        0xFFD2_E4D6
    };
    let border = if flash > 0.0 { Some(BX_GOLD) } else { Some(0xFF6B_9676) };
    let rail = if flash > 0.0 {
        BX_GOLD
    } else if q.is_side {
        BX_CYAN
    } else {
        BX_SAFE_GREEN
    };
    draw_stone_card_alpha(draw, rect, bg, border, Some(rail), alpha);

    draw_check_icon(draw, x + 6.0, y + 6.0, mul_a(MC_GREEN_DARK, alpha));
    draw_item_id(host, draw, icon_id, [x + 14.0, y + 2.5], 12.0);

    let title_max = (w - 44.0).max(40.0);
    draw_fitted_text(draw, q_title, [x + 28.5, y + 5.0], title_max, 0.72, mul_a(MC_GREEN_DARK, alpha), false, false);

    let mut tooltip = None;
    if !reward_item.is_empty() {
        let rx = x + w - 14.0;
        draw_item_id(host, draw, reward_item, [rx, y + 3.5], 10.0);
        if interactive && point_in(mouse, [rx - 1.0, y + 2.0, 12.0, 12.0]) && point_in(mouse, clip) {
            tooltip = Some(item_tooltip(
                host,
                fr,
                reward_item,
                Some(&format!(
                    "{}: ×{}",
                    crate::i18n::tr(fr, "Récompense reçue", "Reward claimed"),
                    reward_count
                )),
            ));
        }
    }

    if expanded {
        let mut ey = y + base_h + 1.0;
        draw.fill([x + 6.0, ey, w - 12.0, 1.0], mul_a(0xFF94_B89D, alpha));
        ey += 3.0;
        for line in &obj_lines {
            draw_scaled_text(draw, line, [x + 7.0, ey], 0.66, mul_a(MC_TEXT_SUB, alpha), false, false);
            ey += 7.8;
        }
        if !reward_item.is_empty() {
            let full_rew = format!(
                "+{} {}",
                reward_count,
                crate::i18n::item_label(host, fr, reward_item)
            );
            draw_scaled_text(draw, &full_rew, [x + 7.0, ey + 1.0], 0.64, mul_a(MC_AMBER_DARK, alpha), false, false);
        }
    }

    if interactive
        && let Some(btns) = buttons
        && let Some(clipped) = clip_hit_rect(rect, clip)
    {
        btns.push(HitButton {
            rect: clipped,
            kind: ButtonAction::ToggleQuestExpanded(q.id.clone()),
        });
    }

    (total_h, tooltip)
}

// =========================================================================
// CASE B: NEXT TIER TEASER (`N+1` — LOCKED PREVIEW CARDS TO MOTIVATE)
// =========================================================================

fn measure_next_tier_teaser_height(
    draw: &dyn DrawContext,
    quests: &[QuestProgress],
    card_w: f32,
    fr: bool,
) -> f32 {
    let mut h = 36.0; // Dark locked teaser banner (29 + 4 gap + 3 top pad)
    for q in quests {
        let q_title = if fr && !q.title_fr.is_empty() { q.title_fr.as_str() } else { q.title.as_str() };
        let lines = wrap_scaled(draw, q_title, (card_w - 44.0).max(50.0), 0.72);
        h += ((lines.len().clamp(1, 2) as f32) * 8.0 + 11.5).max(25.0) + 3.0;
    }
    h + 6.0
}

#[allow(clippy::too_many_arguments)]
fn render_next_tier_teaser_list(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    clip: [f32; 4],
    scroll: f32,
    tier: u32,
    era_bright: u32,
    quests: &[QuestProgress],
    fr: bool,
    alpha: f32,
    interactive: bool,
    mouse: [f32; 2],
) -> Option<Vec<Text>> {
    let cx = clip[0] + 2.0;
    let card_w = (clip[2] - 4.0).max(110.0);
    let mut y = clip[1] + 3.0 - scroll;
    let mut tooltip = None;

    // Top dark teaser monitor strip
    let hdr_h = 29.0;
    if y + hdr_h >= clip[1] && y <= clip[1] + clip[3] {
        draw_monitor_alpha(draw, [cx, y, card_w, hdr_h], alpha, Some(era_bright));
        draw_padlock_small(
            draw,
            cx + 7.0,
            y + 5.0,
            mul_a(era_bright, alpha),
            mul_a(BX_TEXT_MUTED, alpha),
        );
        let req = if fr {
            format!("Aperçu · Cœur Palier {} requis", tier_short_code(tier))
        } else {
            format!("Preview · Core Tier {} required", tier_short_code(tier))
        };
        draw_fitted_text(draw, &req, [cx + 16.5, y + 5.0], card_w - 22.0, 0.70, mul_a(era_bright, alpha), true, false);
        let diam = island_diameter_for_tier(tier);
        let unlocks = if fr {
            format!("Débloque : île {diam}×{diam} · {} mach.", tier_machine_cap(tier))
        } else {
            format!("Unlocks: {diam}×{diam} island · {} mach.", tier_machine_cap(tier))
        };
        draw_fitted_text(draw, &unlocks, [cx + 7.0, y + 16.5], card_w - 14.0, 0.64, mul_a(0xFFC4_CEE2, alpha), false, false);
    }
    y += hdr_h + 4.0;

    // Desaturated locked preview cards (titles + icons + reward chips, zero objective spoiler!)
    for q in quests {
        let def = find_quest(&q.id);
        let icon_id = quest_icon_item(def);
        let reward_item = def.map(|d| d.reward_item).unwrap_or("");
        let reward_count = def.map(|d| d.reward_count).unwrap_or(1);
        let q_title = if fr && !q.title_fr.is_empty() { q.title_fr.as_str() } else { q.title.as_str() };
        let title_lines = wrap_scaled(draw, q_title, (card_w - 44.0).max(50.0), 0.72);
        let shown = title_lines.len().clamp(1, 2);
        let card_h = ((shown as f32) * 8.0 + 11.5).max(25.0);

        if y + card_h >= clip[1] && y <= clip[1] + clip[3] {
            let cr = [cx, y, card_w, card_h];
            let rail = if q.is_side { 0xFF4A_7B8C } else { 0xFF6B_7280 };
            draw_stone_card_alpha(draw, cr, 0xFFBA_BABA, Some(0xFF78_7878), Some(rail), alpha);

            // Desaturated item slot + dark veil + mini padlock corner badge
            let slot_r = [cx + 6.0, y + 3.5, 18.0, 18.0];
            draw_item_slot_box(host, draw, slot_r, icon_id, 0xFF70_7070, None, alpha);
            draw.fill([slot_r[0] + 1.0, slot_r[1] + 1.0, 16.0, 16.0], mul_a(0x8814_1824, alpha));
            draw_padlock_small(
                draw,
                slot_r[0] + 11.5,
                slot_r[1] + 10.5,
                mul_a(0xFFD0_D6E2, alpha),
                mul_a(0xFF94_9CA8, alpha),
            );

            let mut ty = y + 3.5;
            for line in title_lines.iter().take(shown) {
                draw_scaled_text(draw, line, [cx + 27.5, ty], 0.72, mul_a(0xFF4F_4F4F, alpha), false, false);
                ty += 8.0;
            }

            let sub = if q.is_side {
                if fr {
                    format!("Annexe · Palier {}", tier_short_code(tier))
                } else {
                    format!("Side · Tier {}", tier_short_code(tier))
                }
            } else if fr {
                format!("Verrouillée · Cœur {}", tier_short_code(tier))
            } else {
                format!("Locked · Core {}", tier_short_code(tier))
            };
            draw_scaled_text(draw, &sub, [cx + 27.5, ty + 0.5], 0.62, mul_a(0xFF68_6868, alpha), false, false);

            // Visible reward chip to tease progression
            if !reward_item.is_empty() {
                let cnt = format!("×{reward_count}");
                let cw = scaled_text_width(draw, &cnt, 0.64, false);
                let rx = cx + card_w - 4.0 - cw;
                let ix = rx - 11.0;
                draw_item_id(host, draw, reward_item, [ix, y + card_h - 12.5], 10.0);
                draw_scaled_text(draw, &cnt, [rx, y + card_h - 10.5], 0.64, mul_a(0xFF7A_5B24, alpha), false, false);
                if interactive
                    && point_in(mouse, [ix - 1.0, y + card_h - 13.0, cw + 13.0, 11.0])
                    && point_in(mouse, clip)
                {
                    tooltip = Some(item_tooltip(
                        host,
                        fr,
                        reward_item,
                        Some(&format!(
                            "{}: ×{}",
                            crate::i18n::tr(fr, "Récompense à débloquer", "Reward to unlock"),
                            reward_count
                        )),
                    ));
                }
            }
        }
        y += card_h + 3.0;
    }

    tooltip
}

// =========================================================================
// CASE C: DISTANT CLASSIFIED TIERS (`N+2..A5` — ZERO-SPOILER DARK MONITOR)
// =========================================================================

#[allow(clippy::too_many_arguments)]
fn render_classified_tier_monitor(
    draw: &mut dyn DrawContext,
    list: [f32; 4],
    tier: u32,
    era: u8,
    core_tier: u32,
    quests: &[QuestProgress],
    fr: bool,
    alpha: f32,
    interactive: bool,
    buttons: Option<&mut Vec<HitButton>>,
    mouse: [f32; 2],
) {
    let mon = [list[0] + 3.0, list[1] + 3.0, list[2] - 6.0, list[3] - 6.0];
    let (era_bright, _, era_fr, era_en) = era_palette(era);
    draw_monitor_alpha(draw, mon, alpha, None);

    // Subtle Era top & bottom accent borders inside the classified monitor
    draw.fill([mon[0] + 1.0, mon[1] + 1.0, mon[2] - 2.0, 2.0], mul_a(era_bright, alpha * 0.85));
    draw.fill([mon[0] + 1.0, mon[1] + mon[3] - 3.0, mon[2] - 2.0, 2.0], mul_a(era_bright, alpha * 0.35));

    let main_cnt = quests.iter().filter(|q| !q.is_side).count();
    let side_cnt = quests.iter().filter(|q| q.is_side).count();
    let diam = island_diameter_for_tier(tier);
    let perk = localized_gear_perk(tier, fr);

    let cx = mon[0] + mon[2] * 0.5;
    let content_h = 98.0 + if perk.is_empty() { 0.0 } else { 11.0 } + if interactive { 18.0 } else { 0.0 };
    let mut y = (mon[1] + (mon[3] - content_h) * 0.45).max(mon[1] + 8.0);

    // Centered crisp pixel padlock
    draw_padlock_large(
        draw,
        (cx - 7.0).floor(),
        y,
        mul_a(era_bright, alpha),
        mul_a(0xFFB4_C0D4, alpha),
    );
    y += 20.0;

    // Classified badge
    let badge = crate::i18n::tr(fr, "PALIER CLASSIFIÉ", "CLASSIFIED TIER");
    let bw = scaled_text_width(draw, badge, 0.68, true);
    draw_scaled_text(draw, badge, [cx - bw * 0.5, y], 0.68, mul_a(era_bright, alpha), true, false);
    y += 10.5;

    // Era + Tier title
    let title = format!(
        "{} · {}",
        crate::i18n::tr(fr, era_fr, era_en),
        tier_display_name_i18n(tier, fr)
    );
    let title_fit = fit_scaled_str(draw, &title, mon[2] - 12.0, 0.74);
    let tw = scaled_text_width(draw, &title_fit, 0.74, false);
    draw_scaled_text(draw, &title_fit, [cx - tw * 0.5, y], 0.74, mul_a(BX_TEXT_WHITE, alpha), false, true);
    y += 11.0;

    // Unlock condition
    let req = if fr {
        format!("Atteignez le Cœur Palier {} pour révéler", tier_short_code(tier.saturating_sub(1)))
    } else {
        format!("Reach Core Tier {} to reveal", tier_short_code(tier.saturating_sub(1)))
    };
    let req_fit = fit_scaled_str(draw, &req, mon[2] - 12.0, 0.64);
    let rw = scaled_text_width(draw, &req_fit, 0.64, false);
    draw_scaled_text(draw, &req_fit, [cx - rw * 0.5, y], 0.64, mul_a(BX_TEXT_MUTED, alpha), false, false);
    y += 12.0;

    // Non-spoiler milestone intel box
    let box_h = 34.0 + if perk.is_empty() { 0.0 } else { 11.0 };
    let ib = [mon[0] + 8.0, y, mon[2] - 16.0, box_h];
    draw.fill(ib, mul_a(MC_MONITOR_CARD, alpha));
    draw_rect_outline(draw, ib, 0.8, mul_a(0xFF2F_3B56, alpha));

    let missions_line = if fr {
        format!("Missions : {main_cnt} princ. · {side_cnt} annexes")
    } else {
        format!("Missions: {main_cnt} main · {side_cnt} side")
    };
    let island_line = if fr {
        format!("Île : {diam}×{diam} · {} machines", tier_machine_cap(tier))
    } else {
        format!("Island: {diam}×{diam} · {} machines", tier_machine_cap(tier))
    };
    let belts_line = if fr {
        format!("Convoyeurs : {}", tier_belt_cap(tier))
    } else {
        format!("Conveyor cap: {}", tier_belt_cap(tier))
    };

    draw_fitted_text(draw, &missions_line, [ib[0] + 5.0, ib[1] + 4.5], ib[2] - 10.0, 0.66, mul_a(0xFFD8_E2F4, alpha), false, false);
    draw_fitted_text(draw, &island_line, [ib[0] + 5.0, ib[1] + 14.0], ib[2] - 10.0, 0.66, mul_a(0xFFC4_D0E6, alpha), false, false);
    draw_fitted_text(draw, &belts_line, [ib[0] + 5.0, ib[1] + 23.5], ib[2] - 10.0, 0.66, mul_a(0xFF9E_ACC8, alpha), false, false);
    if !perk.is_empty() {
        let perk_lbl = if fr { format!("Bonus : {perk}") } else { format!("Perk: {perk}") };
        draw_fitted_text(draw, &perk_lbl, [ib[0] + 5.0, ib[1] + 33.0], ib[2] - 10.0, 0.64, mul_a(BX_VIOLET, alpha), false, false);
    }
    y += box_h + 7.0;

    if interactive
        && let Some(btns) = buttons
        && y + 15.0 <= mon[1] + mon[3] - 4.0
    {
        let btn_w = (mon[2] - 28.0).min(136.0);
        let br = [(cx - btn_w * 0.5).floor(), y, btn_w, 15.0];
        draw_bx_button(
            draw,
            btns,
            mouse,
            br,
            crate::i18n::tr(fr, "Revenir à mon palier", "Back to my tier"),
            BxButtonStyle::PrimaryGold,
            false,
            Some(ButtonAction::SelectQuestTier(core_tier)),
        );
    }
}

// =========================================================================
// SMALL ALPHA-AWARE HELPERS
// =========================================================================

fn draw_mc_divider_alpha(draw: &mut dyn DrawContext, x: f32, y: f32, w: f32, alpha: f32) {
    draw.fill([x, y, w, 1.0], mul_a(MC_BEVEL_LO, alpha));
    draw.fill([x, y + 1.0, w, 1.0], mul_a(MC_BEVEL_HI, alpha));
}

fn draw_scrollbar_alpha(
    draw: &mut dyn DrawContext,
    track: [f32; 4],
    scroll: f32,
    max_scroll: f32,
    alpha: f32,
) {
    if max_scroll <= 1.0 {
        return;
    }
    let w = track[2].max(5.0);
    let tr = [track[0], track[1], w, track[3]];
    let tint = mul_a(0xFFFF_FFFF, alpha);
    draw.gui_nine_slice(SPR_SCROLLER_BG, tr, tint);
    let ratio = (tr[3] / (tr[3] + max_scroll)).clamp(0.18, 0.85);
    let thumb_h = (tr[3] * ratio).max(14.0);
    let pos_frac = (scroll / max_scroll).clamp(0.0, 1.0);
    let ty = tr[1] + (tr[3] - thumb_h) * pos_frac;
    draw.gui_nine_slice(SPR_SCROLLER, [tr[0], ty, w, thumb_h], tint);
}

fn draw_bar_alpha(draw: &mut dyn DrawContext, rect: [f32; 4], ratio: f32, fill_col: u32, alpha: f32) {
    if (alpha - 1.0).abs() < 0.01 {
        draw_bx_bar(draw, rect, ratio, fill_col);
        return;
    }
    let [x, y, w, h] = rect;
    draw.fill(rect, mul_a(MC_MONITOR_BG, alpha));
    let r = ratio.clamp(0.0, 1.0);
    if r > 0.0 {
        draw.fill([x + 1.0, y + 1.0, (w - 2.0) * r, (h - 2.0).max(1.0)], mul_a(fill_col, alpha));
    }
    draw.fill([x, y, w, 1.0], mul_a(MC_SLOT_LO, alpha));
    draw.fill([x, y, 1.0, h], mul_a(MC_SLOT_LO, alpha));
    draw.fill([x, y + h - 1.0, w, 1.0], mul_a(0xAAFF_FFFF, alpha));
    draw.fill([x + w - 1.0, y, 1.0, h], mul_a(0xAAFF_FFFF, alpha));
}

/// Fits `text` inside `max_w` at `scale`, then draws it cleanly without conflicting borrows on `draw`.
#[allow(clippy::too_many_arguments)]
fn draw_fitted_text(
    draw: &mut dyn DrawContext,
    text: &str,
    at: [f32; 2],
    max_w: f32,
    scale: f32,
    argb: u32,
    bold: bool,
    shadow: bool,
) {
    let fitted = fit_scaled_str(draw, text, max_w, scale);
    draw_scaled_text(draw, &fitted, at, scale, argb, bold, shadow);
}

/// Truncates `text` with `…` until its measured width at `scale` fits `max_w`.
fn fit_scaled_str(draw: &dyn DrawContext, text: &str, max_w: f32, scale: f32) -> String {
    if scaled_text_width(draw, text, scale, false) <= max_w {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    while !out.is_empty() && scaled_text_width(draw, &format!("{}…", out.trim_end()), scale, false) > max_w {
        out.pop();
    }
    if out.is_empty() {
        truncate_str(text, 2)
    } else {
        format!("{}…", out.trim_end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_geometry_clears_crosshair_at_720p_and_caps_at_1080p() {
        // 1280x720 at guiScale=3 => sw=427, sh=240 (crosshair at x=213.5)
        let r720 = sidebar_rect(427.0, 240.0);
        assert_eq!(r720[1], 0.0);
        assert_eq!(r720[3], 240.0);
        assert!(r720[2] >= 188.0 && r720[2] <= 196.0, "720p width {}", r720[2]);
        assert!(r720[0] > 213.5 + 16.0, "sidebar left {} must stay clear of crosshair", r720[0]);
        assert!((r720[0] + r720[2] - 427.0).abs() < 0.5);

        // 1920x1080 at guiScale=3 => sw=640, sh=360
        let r1080 = sidebar_rect(640.0, 360.0);
        assert_eq!(r1080[2], 224.0);
        assert_eq!(r1080[3], 360.0);
        assert_eq!(r1080[0], 416.0);
    }

    #[test]
    fn sidebar_clears_hotbar_on_narrow_portrait_viewports() {
        // 947x1346 portrait viewport (guiScale=3 => sw=316, sh=449; guiScale=2 => sw=473.5, sh=673)
        for (sw, sh) in [(316.0_f32, 449.0_f32), (473.5_f32, 673.0_f32)] {
            let r = sidebar_rect(sw, sh);
            assert!(r[0] < sw * 0.5 + 93.0, "expected hotbar horizontal overlap for {sw}x{sh}");
            assert!(
                r[1] + r[3] <= sh - 44.0 + 0.5,
                "sidebar bottom {} must stay above hotbar on {sw}x{sh}",
                r[1] + r[3]
            );
        }
    }

    #[test]
    fn graduated_tier_lock_classification_matches_spec() {
        assert_eq!(tier_lock_state(1, 1), TierLockState::Open);
        assert_eq!(tier_lock_state(2, 1), TierLockState::NextTeaser);
        assert_eq!(tier_lock_state(3, 1), TierLockState::Classified);
        assert_eq!(tier_lock_state(15, 1), TierLockState::Classified);

        assert_eq!(tier_lock_state(5, 5), TierLockState::Open);
        assert_eq!(tier_lock_state(6, 5), TierLockState::NextTeaser);
        assert_eq!(tier_lock_state(7, 5), TierLockState::Classified);

        assert_eq!(tier_lock_state(15, 15), TierLockState::Open);
    }

    #[test]
    fn era_navigation_maps_3x5_tiers_cleanly() {
        for t in 1..=5 {
            assert_eq!(era_for_tier(t), 0);
        }
        for t in 6..=10 {
            assert_eq!(era_for_tier(t), 1);
        }
        for t in 11..=15 {
            assert_eq!(era_for_tier(t), 2);
        }
        assert_eq!(tier_for_era_click(0, 3), 3);
        assert_eq!(tier_for_era_click(1, 3), 6);
        assert_eq!(tier_for_era_click(2, 3), 11);
        assert_eq!(tier_for_era_click(2, 13), 13);
    }

    #[test]
    fn pin_handoff_preserves_tier_and_scroll_while_unpinned_resets_to_core_tier() {
        let mut sb = QuestSidebarState::default();
        let mut tab = 4;
        let mut scroll = 72.0;
        sb.on_open_interactive(2, &mut tab, &mut scroll);
        assert_eq!(tab, 2);
        assert_eq!(scroll, 0.0);
        assert_eq!(sb.slide, 0.0);

        sb.pinned = true;
        tab = 3;
        scroll = 48.0;
        sb.on_open_interactive(2, &mut tab, &mut scroll);
        assert_eq!(tab, 3);
        assert_eq!(scroll, 48.0);
        assert_eq!(sb.slide, 1.0);
    }

    #[test]
    fn core_quest_role_distinguishes_atomic_gates_and_tier_upgrades() {
        assert_eq!(
            core_quest_role("s5_uranium_line", find_quest("s5_uranium_line")),
            CoreQuestRole::CoreGate
        );
        assert_eq!(
            core_quest_role("a4_more_lasers", find_quest("a4_more_lasers")),
            CoreQuestRole::CoreGate
        );
        assert_eq!(
            core_quest_role("t1_core_t2", find_quest("t1_core_t2")),
            CoreQuestRole::CoreTierUpgrade
        );
        assert_eq!(
            core_quest_role("t1_drills", find_quest("t1_drills")),
            CoreQuestRole::None
        );
    }

    #[test]
    fn observe_sync_auto_follows_tier_up_only_when_on_active_tier_and_tracks_banner_flash() {
        let mut sb = QuestSidebarState::default();
        let mut tab = 1u32;
        let mut scroll = 30.0f32;
        sb.last_core_tier = 1;

        let mut hud = HudSync {
            core_tier: 2,
            ..HudSync::default()
        };
        sb.observe_sync(&hud, &mut tab, &mut scroll);
        assert_eq!(tab, 2);
        assert_eq!(scroll, 0.0);

        tab = 1;
        scroll = 42.0;
        hud.core_tier = 3;
        hud.quest_banner = Some(horizon_baf2_proto::QuestBanner {
            seq: 7,
            quest_id: "t2_core_t3".into(),
            ..Default::default()
        });
        sb.observe_sync(&hud, &mut tab, &mut scroll);
        assert_eq!(tab, 1);
        assert_eq!(scroll, 42.0);
        assert_eq!(sb.just_completed.as_ref().map(|(id, _)| id.as_str()), Some("t2_core_t3"));
    }

    #[test]
    fn hand_craft_detector_and_tv_overscan_respect_contracts() {
        let by_hand = horizon_baf2_proto::QuestStep::new(StepVerb::Craft, "baf2:machine_bench")
            .hint("by_hand");
        assert!(step_offers_hand_craft(&by_hand));

        let at_machine_bench = horizon_baf2_proto::QuestStep::new(StepVerb::Craft, "baf2:burner_drill")
            .at("baf2:machine_bench");
        assert!(!step_offers_hand_craft(&at_machine_bench));

        let place_step = horizon_baf2_proto::QuestStep::new(StepVerb::Place, "baf2:machine_bench");
        assert!(!step_offers_hand_craft(&place_step));

        horizon_os::set_tv_mode(true, 5);
        let tv_r = sidebar_rect(640.0, 360.0);
        assert!(tv_r[1] >= 18.0, "TV top {}", tv_r[1]);
        assert!(tv_r[0] + tv_r[2] <= 608.0 + 0.5, "TV right {}", tv_r[0] + tv_r[2]);
        assert!(tv_r[1] + tv_r[3] <= 342.0 + 0.5, "TV bottom {}", tv_r[1] + tv_r[3]);
        horizon_os::set_tv_mode(false, 0);
    }

    #[test]
    fn pinned_sidebar_is_suppressed_on_touch_input_mode() {
        let mut sb = QuestSidebarState {
            pinned: true,
            ..Default::default()
        };
        horizon_os::set_active_input_mode(horizon_os::INPUT_MODE_TOUCH);
        assert!(!sb.is_hud_visible());
        horizon_os::set_active_input_mode(horizon_os::INPUT_MODE_KBM);
        assert!(sb.is_hud_visible());
        sb.pinned = false;
        assert!(!sb.is_hud_visible());
    }
}
