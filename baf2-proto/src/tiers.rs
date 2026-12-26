//! Core tiers, island sizing, battery/reactor snapshots and formatting helpers.

use serde::{Deserialize, Serialize};

/// Sustained Charge Rate & Hold requirement for Homestead Core S1..A5.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CoreChargeItem {
    pub item_id: String,
    pub label: String,
    pub cur_per_min: u32,
    pub req_per_min: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CoreChargeSnapshot {
    pub active: bool,
    pub done: bool,
    pub elapsed_s: u32,
    pub required_s: u32,
    pub power_cur: u32,
    pub power_req: u32,
    pub items: Vec<CoreChargeItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReactorPortInfo {
    pub pos: [i32; 3],
    pub facing: String,
    /// 0=Input(Orange), 1=Output(Purple), 2=Coolant(Cyan), 3=Power(Lime)
    pub mode: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReactorSnapshot {
    pub origin_pos: [i32; 3],
    pub min_pos: [i32; 3],
    pub dims: [u32; 3],
    pub valid: bool,
    pub diagnostic: String,
    pub running: bool,
    pub overheating: bool,
    pub control_rods: u8,
    pub temp_c: u32,
    pub max_safe_temp_c: u32,
    pub scram_temp_c: u32,
    pub coolant_pct: u32,
    pub power_mw: i32,
    pub efficiency_pct: u32,
    pub uranium_blocks: u32,
    pub graphite_blocks: u32,
    pub water_blocks: u32,
    pub fuel_boost_ticks: u32,
    pub waste_stored: u32,
    pub ports: Vec<ReactorPortInfo>,
    /// Interior slice window `[w, h, d]` for the interactive 2D layer viewer (up to 9x9x9; physics always evaluates 100% of arbitrary size).
    pub interior_dims: [u32; 3],
    /// Flattened `[y * depth * width + z * width + x]`:
    /// 0=Air, 1=Uranium(warm/uncooled #DBFE7B), 2=Graphite(#56585D), 3=Water(#6DCDEC),
    /// 4=Invalid, 5=Uranium(medium-cooled #B6DE5A), 6=Uranium(well-cooled #98C248).
    pub interior_cells: Vec<u8>,
    pub tutorial_step: u8,
    pub tutorial_checks: [bool; 6],
    /// Power level `0..=100` (100 = full power; complements legacy `control_rods`).
    #[serde(default = "default_power_pct")]
    pub power_pct: u8,
    /// Highest safe power level `0..=100` keeping `heat_pct < 90`.
    #[serde(default = "default_power_pct")]
    pub safe_power_pct: u8,
    #[serde(default)]
    pub overdrive: bool,
    /// Vertical thermometer scale `0..=120` (0 / 50 / 90 / 100 / 120 thresholds).
    #[serde(default)]
    pub heat_pct: u32,
    #[serde(default)]
    pub fuel_pellets: u32,
    #[serde(default)]
    pub fuel_cap: u32,
    #[serde(default)]
    pub fuel_minutes_left: u32,
    #[serde(default)]
    pub pellets_per_min: f32,
    #[serde(default)]
    pub water_rate_per_s: u32,
    #[serde(default)]
    pub water_supply_per_s: u32,
    #[serde(default)]
    pub water_stored: u32,
    #[serde(default)]
    pub water_cap: u32,
    #[serde(default)]
    pub water_enough: bool,
    /// `0=None, 1=Water, 2=Cryo`.
    #[serde(default)]
    pub coolant_kind: u8,
    /// Maximum power the current reactor geometry can produce ("Most it can make").
    #[serde(default)]
    pub max_power_mw: i32,
    /// True when power storage is full ("store full: lower Power to save fuel").
    #[serde(default)]
    pub power_store_full: bool,
    /// Rod utilization `0..=100`.
    #[serde(default)]
    pub rods_pct: u8,
    /// Cooling utilization `0..=100`.
    #[serde(default)]
    pub cooling_pct: u8,
    /// Interior size utilization `0..=100`.
    #[serde(default)]
    pub size_pct: u8,
    #[serde(default)]
    pub effective_rods: u32,
    /// `"rods" | "cooling" | "size" | "fuel" | "none"`.
    #[serde(default)]
    pub bottleneck: String,
    /// Full-width diagnostic sentence explaining the bottleneck.
    #[serde(default)]
    pub bottleneck_hint: String,
    /// Energy output per pellet (e.g. `176_000` -> `"176k per Pellet"`).
    #[serde(default)]
    pub energy_per_pellet: u32,
    #[serde(default)]
    pub waste_cap: u32,
    #[serde(default)]
    pub waste_minutes_to_full: u32,
    /// Plan Mode fields (`reactor-plan-mode.png`).
    #[serde(default)]
    pub plan_mode: bool,
    #[serde(default)]
    pub plan_dims: [u32; 3],
    #[serde(default)]
    pub guide_on: bool,
    #[serde(default)]
    pub use_glass: bool,
    #[serde(default)]
    pub frame_need: u32,
    #[serde(default)]
    pub frame_have: u32,
    #[serde(default)]
    pub glass_need: u32,
    #[serde(default)]
    pub glass_have: u32,
    #[serde(default)]
    pub wrong_count: u32,
}

fn default_power_pct() -> u8 {
    100
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReactorTutorialHud {
    pub active: bool,
    pub step: u8,
    pub total_steps: u8,
    pub title: String,
    pub instruction: String,
    pub progress: String,
}

pub fn reactor_port_mode_key(mode: u8) -> &'static str {
    match mode % 4 {
        0 => "input",
        1 => "output",
        2 => "coolant",
        _ => "power",
    }
}

pub fn reactor_port_mode_label(mode: u8) -> &'static str {
    match mode % 4 {
        0 => "Fuel (Pellets)",
        1 => "Waste (Spent)",
        2 => "Water / Cryo",
        _ => "Power Output",
    }
}

pub fn reactor_port_mode_short(mode: u8) -> &'static str {
    match mode % 4 {
        0 => "FUEL",
        1 => "WASTE",
        2 => "WATER/CRYO",
        _ => "PWR",
    }
}

/// Stable protocol key for a fluid kind (`0 = empty, 1 = water, 2 = cryo`).
pub fn fluid_kind_key(kind: u8) -> &'static str {
    match kind {
        0 => "empty",
        1 => "water",
        _ => "cryo",
    }
}

/// Verbatim English display label for a fluid kind (`0 = empty, 1 = water, 2 = cryo`).
pub fn fluid_kind_label(kind: u8) -> &'static str {
    match kind {
        0 => "Empty",
        1 => "Water",
        _ => "Cryo Coolant",
    }
}

fn format_trimmed_float(val: f64, decimals: usize) -> String {
    let s = format!("{val:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// Compact numeric rate formatter (e.g. `705`, `58.2k`, `421k`, `1.25M`).
pub fn format_compact_rate(val: u32) -> String {
    if val >= 999_500_000 {
        format!("{}B", format_trimmed_float(val as f64 / 1_000_000_000.0, 2))
    } else if val >= 999_500 {
        let m = val as f64 / 1_000_000.0;
        let decimals = if m >= 100.0 {
            0
        } else if m >= 10.0 {
            1
        } else {
            2
        };
        format!("{}M", format_trimmed_float(m, decimals))
    } else if val >= 99_950 {
        format!("{}k", (val as f64 / 1_000.0).round() as u32)
    } else if val >= 1_000 {
        format!("{}k", format_trimmed_float(val as f64 / 1_000.0, 1))
    } else {
        val.to_string()
    }
}

/// Qualitative heat band for the reactor thermometer (`0..=120`).
pub fn reactor_heat_label(heat_pct: u32) -> &'static str {
    match heat_pct {
        0..=49 => "cold",
        50..=89 => "warm",
        90..=99 => "hot",
        _ => "critical",
    }
}

/// Maximum progression tier (`1..=15`: T1–T5, S1–S5, A1–A5).
pub const MAX_CORE_TIER: u32 = 15;

pub fn island_radius_for_tier(tier: u32) -> i32 {
    match tier.clamp(1, MAX_CORE_TIER) {
        1 => 11,
        2 => 17,
        3 => 24,
        4 => 32,
        5 => 42,
        6 => 46,
        7 => 50,
        8 => 54,
        9 => 58,
        10 => 62,
        11 => 66,
        12 => 70,
        13 => 74,
        14 => 78,
        _ => 80,
    }
}

pub fn island_diameter_for_tier(tier: u32) -> u32 {
    (island_radius_for_tier(tier) as u32) * 2 + 1
}

pub fn tier_short_code(tier: u32) -> &'static str {
    match tier.clamp(1, MAX_CORE_TIER) {
        1 => "1",
        2 => "2",
        3 => "3",
        4 => "4",
        5 => "5",
        6 => "S1",
        7 => "S2",
        8 => "S3",
        9 => "S4",
        10 => "S5",
        11 => "A1",
        12 => "A2",
        13 => "A3",
        14 => "A4",
        _ => "A5",
    }
}

pub fn tier_display_name(tier: u32) -> &'static str {
    tier_display_name_i18n(tier, false)
}

pub fn tier_display_name_i18n(tier: u32, fr: bool) -> &'static str {
    match (tier.clamp(1, MAX_CORE_TIER), fr) {
        (1, true) => "Palier 1 : Brûleur",
        (2, true) => "Palier 2 : Courant",
        (3, true) => "Palier 3 : Précision",
        (4, true) => "Palier 4 : Voltaïque",
        (5, true) => "Palier 5 : Stellaire",
        (6, true) => "Étape 1 : Première Lueur",
        (7, true) => "Étape 2 : Cristal",
        (8, true) => "Étape 3 : Doré",
        (9, true) => "Étape 4 : Chargé",
        (10, true) => "Étape 5 : Cœur Stellaire",
        (11, true) => "Atomique 1 : Isotope",
        (12, true) => "Atomique 2 : Fission",
        (13, true) => "Atomique 3 : Critique",
        (14, true) => "Atomique 4 : Collisionneur",
        (_, true) => "Atomique 5 : Cœur Nova",
        (1, false) => "Tier 1: Burner",
        (2, false) => "Tier 2: Current",
        (3, false) => "Tier 3: Precision",
        (4, false) => "Tier 4: Voltaic",
        (5, false) => "Tier 5: Starwright",
        (6, false) => "Stage 1: First Light",
        (7, false) => "Stage 2: Crystal",
        (8, false) => "Stage 3: Gilded",
        (9, false) => "Stage 4: Charged",
        (10, false) => "Stage 5: Star Core",
        (11, false) => "Atomic 1: Isotope",
        (12, false) => "Atomic 2: Fission",
        (13, false) => "Atomic 3: Critical",
        (14, false) => "Atomic 4: Collider",
        (_, false) => "Atomic 5: Nova Core",
    }
}

pub fn tier_machine_cap(tier: u32) -> u32 {
    match tier.clamp(1, MAX_CORE_TIER) {
        1 => 16,
        2 => 40,
        3 => 80,
        4 => 140,
        5 => 220,
        6 => 248,
        7 => 280,
        8 => 316,
        9 => 356,
        10 => 400,
        11 => 448,
        12 => 500,
        13 => 556,
        14 => 616,
        _ => 680,
    }
}

pub fn tier_belt_cap(tier: u32) -> u32 {
    match tier.clamp(1, MAX_CORE_TIER) {
        1 => 64,
        2 => 256,
        3 => 384,
        4 => 512,
        5 => 768,
        6 => 912,
        7 => 1072,
        8 => 1248,
        9 => 1440,
        10 => 1648,
        11 => 1872,
        12 => 2112,
        13 => 2368,
        14 => 2640,
        _ => 2928,
    }
}

/// Island Storage Cap formula (`xM(t) = max(48 + 16*t, machineAllowance)`).
pub fn tier_storage_cap(tier: u32) -> u32 {
    let t = tier.clamp(1, MAX_CORE_TIER);
    (48 + 16 * t).max(tier_machine_cap(t))
}

/// Gear Perk unlocked at Stages S1..A5.
pub fn tier_gear_perk(tier: u32) -> &'static str {
    match tier {
        6 => "Barrier holds 60",
        7 => "Arc Caster pierces 2 creatures",
        8 => "Arc Caster does 45 damage",
        9 => "Barrier holds 80 & refills 2x faster",
        10 => "Arc Caster chains to a 2nd creature",
        11 => "Arc Caster does 50 damage",
        12 => "Barrier holds 90",
        13 => "Arc Caster does 55 damage",
        14 => "Barrier holds 100",
        15 => "Barrier refills faster (20/s)",
        _ => "",
    }
}

/// Battery Multiblock capacity (`2x2x2`..`12x12x12` of `Battery Cell`).
pub fn battery_multiblock_capacity(w: u32, h: u32, d: u32) -> u64 {
    let min_dim = w.min(h).min(d);
    if min_dim < 2 {
        return 0;
    }
    let vol = (w as f64) * (h as f64) * (d as f64);
    (vol * 25_000.0 * (1.0 + 0.25 * (min_dim - 2) as f64)).round() as u64
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CoreReqProgress {
    pub item_id: String,
    pub label: String,
    pub delivered: u32,
    pub required: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IslandSummary {
    pub index: u8,
    pub name: String,
    pub core_tier: u32,
    pub machines: u32,
    pub belts: u32,
    pub active: bool,
    #[serde(default)]
    pub is_sandbox: bool,
}

