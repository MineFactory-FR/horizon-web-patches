//! Minefactory — Infinitely Expandable Nuclear Reactor Engine.
//!
//! 100% faithful multiblock mechanics (ZERO `reactor_core` block):
//! - Outer shell: `baf2:reactor_frame` (required on all 12 edges), `baf2:reactor_glass` (faces),
//!   `baf2:reactor_port` (faces, >= 1 required, 4 real visual modes: `input`, `output`, `coolant`, `power`).
//! - Interior chamber (`W >= 3, H >= 3, D >= 3`, arbitrarily expandable to any cuboid size!):
//!   - `baf2:uranium_block`: fission fuel cell (`>= 1` required), rendered with 3-tone cooling shade
//!     (`6` well-cooled `#98C248`, `5` medium `#B6DE5A`, `1` warm `#DBFE7B`).
//!   - `baf2:graphite_block`: neutron moderator (orthogonal adjacency boosts efficiency & energy/pellet)
//!   - `minecraft:water`: chamber coolant (orthogonal adjacency & volume cool the reactor)
//!   - `minecraft:air`: empty chamber space
//! - Triple-Bottleneck Physics (`Rods`, `Cooling`, `Size`), `200 ⚡ / water` invariant,
//!   `1:1` Waste per pellet consumed, `Power 0..=100%` + `safe_power_pct`, `Overdrive (+35%)`,
//!   `Heat 0..=120%` with Auto-SCRAM safety interlock (`>= 118%`), interactive 6-step tutorial,
//!   and 2D layer-slice snapshot (`MAX_SLICE_DIM = 12`).

use horizon_baf2_proto::{
    ReactorPortInfo, ReactorSnapshot, ReactorTutorialHud, reactor_port_mode_key,
};
use mod_api::{BlockUpdateFlags, Host, LevelRef, ServerHost};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

pub const MAX_SAFE_TEMP_C: u32 = 1100;
pub const SCRAM_TEMP_C: u32 = 1750;
pub const AMBIENT_TEMP_C: u32 = 25;
/// Online destructive Meltdown threshold (`D-BETA-04`: melts interior into `baf2:reactor_slag` at 120% heat; NEVER offline!).
pub const HEAT_MELTDOWN_PCT: u32 = 120;
pub const HEAT_HOT_PCT: u32 = 90;
/// Nuclear Reactor physical constants.
pub const ROD_BASE_HEAT: f64 = 600.0;
pub const ROD_ADJ_BONUS: f64 = 0.5;
pub const ROD_ADJ_CAP: u32 = 4;
pub const COOLANT_CHANNEL_COOLING: f64 = 1200.0;
pub const SIZE_SURFACE_FACTOR: f64 = 140.0;
pub const PELLET_ENERGY_SCALE: f64 = 100.0;
pub const WATER_PER_POWER: f64 = 0.005;
pub const CRYO_PER_POWER: f64 = 0.001;
pub const OVERDRIVE_MULT: f64 = 1.5;
/// Hard anti-DoS ceiling matching Plan Mode (`12x12x12 = 1728` blocks, `D-BETA-04`).
pub const MAX_REACTOR_DIM: u32 = 12;
const MAX_SCAN_SHELL: usize = 1728;
const MAX_SLICE_DIM: u32 = 12;

fn default_power_pct() -> u8 {
    100
}

/// Summary of the fluid coolant network attached to a reactor's `coolant` port(s).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReactorCoolantInfo {
    /// `0 = None, 1 = Water, 2 = Cryo`.
    pub coolant_kind: u8,
    /// Total piped fluid supply rate in `units/s` (e.g. `180/s` per pump, `220/s` per Cryo mixer).
    pub supply_per_sec: u32,
    /// Total networked fluid tank storage currently buffered.
    pub network_stored: u32,
    /// Total networked fluid tank storage capacity.
    pub network_cap: u32,
}

/// Persisted Reactor Plan Mode configuration (`reactor-plan-mode.png`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReactorPlan {
    pub dims: [u32; 3],
    pub guide_on: bool,
    pub use_glass: bool,
    pub plan_mode: bool,
}

impl ReactorPlan {
    pub fn from_bounds(dims: [u32; 3]) -> Self {
        Self { dims: dims.map(|n| n.clamp(4, 12)), ..Self::default() }
    }
}

#[test]
fn incomplete_shell_retains_its_detected_size() {
    assert_eq!(ReactorPlan::from_bounds([5, 6, 5]).dims, [5, 6, 5]);
    assert_eq!(ReactorPlan::from_bounds([1, 24, 3]).dims, [4, 12, 4]);
}

impl Default for ReactorPlan {
    fn default() -> Self {
        Self {
            dims: [4, 4, 4],
            guide_on: true,
            use_glass: true,
            plan_mode: true,
        }
    }
}

/// Live spatial evaluation of a planned reactor shell (`wide x tall x deep`).
#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct ReactorPlanEval {
    pub min_pos: [i32; 3],
    pub dims: [u32; 3],
    pub frame_missing: Vec<[i32; 3]>,
    pub glass_missing: Vec<[i32; 3]>,
    pub wrong_blocks: Vec<[i32; 3]>,
    pub frame_total: u32,
    pub glass_total: u32,
}

// Only edges and corners are constrained by the detector. A glazed floor is valid.
fn shell_accepts(axes: u8, id: &str) -> bool {
    matches!(id, "baf2:reactor_frame" | "baf2:reactor_blueprint")
        || (axes == 1 && matches!(id, "baf2:reactor_glass" | "baf2:reactor_port"))
}

#[test]
fn glass_and_ports_are_valid_on_every_face_but_never_on_edges() {
    for axes in 1..=3 {
        for id in ["baf2:reactor_port", "baf2:reactor_glass"] {
            assert_eq!(shell_accepts(axes, id), axes == 1);
        }
        assert!(shell_accepts(axes, "baf2:reactor_frame"));
        assert!(!shell_accepts(axes, "minecraft:stone"));
    }
}

/// Evaluates a planned `W x H x D` reactor anchored so the blueprint/frame sits at `min_pos`.
pub fn eval_reactor_plan(
    host: &dyn Host,
    level: LevelRef,
    anchor: [i32; 3],
    plan: &ReactorPlan,
) -> ReactorPlanEval {
    let w = plan.dims[0].clamp(4, 12) as i32;
    let h = plan.dims[1].clamp(4, 12) as i32;
    let d = plan.dims[2].clamp(4, 12) as i32;
    let mut out = ReactorPlanEval {
        min_pos: anchor,
        dims: [w as u32, h as u32, d as u32],
        ..Default::default()
    };
    let anchor_slot = crate::island_store::SlotCoord::from_world_xz(anchor[0], anchor[2]);
    for dy in 0..h {
        for dz in 0..d {
            for dx in 0..w {
                let p = [anchor[0] + dx, anchor[1] + dy, anchor[2] + dz];
                if !crate::border_guard::pos_within_slot_and_y(anchor_slot, p) {
                    out.wrong_blocks.push(p);
                    continue;
                }
                let on_x = dx == 0 || dx == w - 1;
                let on_y = dy == 0 || dy == h - 1;
                let on_z = dz == 0 || dz == d - 1;
                let axes = (on_x as u8) + (on_y as u8) + (on_z as u8);
                let bid = level
                    .block(host, p)
                    .map(|k| k.id(host))
                    .unwrap_or_else(|| "minecraft:air".into());
                let is_air = matches!(bid.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air");
                if axes == 0 {
                    // Interior: allow air, fuel_rod, uranium_block, graphite_block, coolant_channel, water
                    let valid_interior = is_air
                        || matches!(
                            bid.as_str(),
                            "baf2:fuel_rod"
                                | "baf2:uranium_block"
                                | "baf2:graphite_block"
                                | "baf2:coolant_channel"
                                | "minecraft:water"
                        );
                    if !valid_interior {
                        out.wrong_blocks.push(p);
                    }
                    continue;
                }
                // Keep suggesting frames for empty floor cells.
                let want_glass = axes == 1 && dy != 0 && plan.use_glass;
                if want_glass {
                    out.glass_total += 1;
                } else {
                    out.frame_total += 1;
                }
                if p == anchor {
                    continue;
                }
                if !shell_accepts(axes, &bid) {
                    if !is_air {
                        out.wrong_blocks.push(p);
                    } else if want_glass {
                        out.glass_missing.push(p);
                    } else {
                        out.frame_missing.push(p);
                    }
                }
            }
        }
    }
    out
}

/// Builds a `ReactorSnapshot` in Plan Mode (`reactor-plan-mode.png`) when unformed or editing dimensions.
pub fn build_plan_snapshot(
    host: &dyn Host,
    level: LevelRef,
    anchor: [i32; 3],
    plan: &ReactorPlan,
    frame_have: u32,
    glass_have: u32,
) -> ReactorSnapshot {
    let ev = eval_reactor_plan(host, level, anchor, plan);
    let iw = ev.dims[0].saturating_sub(2).max(1);
    let ih = ev.dims[1].saturating_sub(2).max(1);
    let id = ev.dims[2].saturating_sub(2).max(1);
    let mut cells = Vec::with_capacity((iw * ih * id) as usize);
    for ly in 1..=(ih as i32) {
        for lz in 1..=(id as i32) {
            for lx in 1..=(iw as i32) {
                let p = [anchor[0] + lx, anchor[1] + ly, anchor[2] + lz];
                let bid = level.block(host, p).map(|k| k.id(host)).unwrap_or_default();
                let cell = match bid.as_str() {
                    "baf2:fuel_rod" | "baf2:uranium_block" => 1,
                    "baf2:graphite_block" => 2,
                    "baf2:coolant_channel" | "minecraft:water" => 3,
                    "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "" => 0,
                    _ => 4,
                };
                cells.push(cell);
            }
        }
    }
    let diag = if ev.wrong_blocks.len() == 1 {
        "1 block is in the wrong place: break the red one.".to_owned()
    } else if ev.wrong_blocks.len() > 1 {
        format!(
            "{} blocks are in the wrong place: break the red ones.",
            ev.wrong_blocks.len()
        )
    } else if !ev.frame_missing.is_empty() || !ev.glass_missing.is_empty() {
        format!(
            "{} blocks left: place what the ghosts show, or press Fill Shell.",
            ev.frame_missing.len() + ev.glass_missing.len()
        )
    } else {
        "Shell complete! Add Fuel Rods, Coolant Channels & Ports inside.".to_owned()
    };
    ReactorSnapshot {
        origin_pos: anchor,
        min_pos: anchor,
        dims: ev.dims,
        valid: false,
        diagnostic: diag,
        interior_dims: [iw, ih, id],
        interior_cells: cells,
        plan_mode: true,
        plan_dims: ev.dims,
        guide_on: plan.guide_on,
        use_glass: plan.use_glass,
        frame_need: ev.frame_missing.len() as u32,
        frame_have,
        glass_need: ev.glass_missing.len() as u32,
        glass_have,
        wrong_count: ev.wrong_blocks.len() as u32,
        ..Default::default()
    }
}

/// Persisted runtime state of a Nuclear Reactor anchored by its outer bounding box `min_pos`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReactorState {
    pub running: bool,
    /// Legacy complement of `power_pct`: `0%` = full power, `100%` = 0% fission.
    pub control_rods: u8,
    pub temp_c: u32,
    pub coolant_pct: u32,
    pub fuel_boost_ticks: u32,
    pub waste_progress: u32,
    pub waste_stored: u32,
    #[serde(default)]
    pub last_alarm_tick: u64,
    #[serde(default)]
    pub last_visual_active: bool,
    #[serde(default)]
    pub last_visual_danger: bool,
    /// Reactor Power slider `0..=100` (synced with `control_rods = 100 - power_pct`).
    #[serde(default = "default_power_pct")]
    pub power_pct: u8,
    /// Reactor Overdrive toggle (`+50%` power & higher thermal load).
    #[serde(default)]
    pub overdrive: bool,
    /// Vertical thermometer scale `0..=120` (`<50` cold, `50..89` warm, `90..99` hot, `>=100` critical).
    #[serde(default)]
    pub heat_pct: u32,
    /// Whether the structure was complete (closed shell, a port, fuel inside) the last time the
    /// server looked at it, twice a second.
    #[serde(default)]
    pub complete: bool,
    /// Loaded Uranium Pellets stock (`1` pellet consumed -> `1` nuclear waste).
    #[serde(default)]
    pub fuel_pellets: u32,
    /// Fractional pellet accumulator for smooth consumption across 2 Hz server ticks.
    #[serde(default)]
    pub fuel_frac: f64,
    /// Internal + networked coolant reserve buffer.
    #[serde(default)]
    pub water_stored: u32,
}

impl Default for ReactorState {
    fn default() -> Self {
        Self {
            running: false,
            control_rods: 0,
            temp_c: AMBIENT_TEMP_C,
            coolant_pct: 100,
            fuel_boost_ticks: 0,
            waste_progress: 0,
            waste_stored: 0,
            last_alarm_tick: 0,
            last_visual_active: false,
            last_visual_danger: false,
            power_pct: 100,
            overdrive: false,
            heat_pct: 0,
            complete: false,
            fuel_pellets: 0,
            fuel_frac: 0.0,
            water_stored: 0,
        }
    }
}

impl ReactorState {
    /// Syncs `power_pct` and legacy `control_rods` after loading or mutating `power_pct`.
    pub fn set_power_pct(&mut self, pct: u8) {
        let clamped = pct.min(100);
        self.power_pct = clamped;
        self.control_rods = 100 - clamped;
    }

    /// Syncs `control_rods` and `power_pct` after mutating legacy `control_rods`.
    pub fn set_control_rods(&mut self, rods: u8) {
        let clamped = rods.min(100);
        self.control_rods = clamped;
        self.power_pct = 100 - clamped;
    }
}

/// Pure geometry + material breakdown of a scanned nuclear structure.
#[derive(Clone, Debug)]
pub struct DetectedReactor {
    pub min_pos: [i32; 3],
    pub max_pos: [i32; 3],
    pub dims: [u32; 3],
    pub valid: bool,
    pub diagnostic: String,
    pub shell_frames: Vec<[i32; 3]>,
    pub ports: Vec<ReactorPortInfo>,
    pub uranium_blocks: u32,
    pub graphite_blocks: u32,
    pub water_blocks: u32,
    pub uranium_uranium_adj: u32,
    pub uranium_graphite_adj: u32,
    pub uranium_water_adj: u32,
    /// Summed rod heat (`Σ 600 * (1 + 0.5 * min(4, adj_rod_or_graphite))`).
    pub exact_fuel_heat: f64,
    /// Exact count of Coolant Channels / Water blocks touching >= 1 Fuel Rod (`× 1200/s`).
    pub active_coolant_channels: u32,
    pub has_coolant_port: bool,
    pub edges_ok: bool,
    pub faces_sealed: bool,
    pub interior_dims: [u32; 3],
    pub interior_cells: Vec<u8>,
}

impl DetectedReactor {
    /// Interior chamber volume `(W - 2) * (H - 2) * (D - 2)`.
    pub fn interior_volume(&self) -> u32 {
        self.dims[0]
            .saturating_sub(2)
            .saturating_mul(self.dims[1].saturating_sub(2))
            .saturating_mul(self.dims[2].saturating_sub(2))
    }

    /// Outer surface area of interior cavity (`2 * (iw*ih + ih*id + id*iw)`).
    #[allow(dead_code)]
    pub fn interior_surface_area(&self) -> u32 {
        let iw = self.dims[0].saturating_sub(2);
        let ih = self.dims[1].saturating_sub(2);
        let id = self.dims[2].saturating_sub(2);
        2 * (iw * ih + ih * id + id * iw)
    }

    /// Fuel buffer capacity `max(32, ceil(60 * vol / 100))` (`10x11x10 vol=576 -> 346`).
    pub fn fuel_cap(&self) -> u32 {
        let scaled = ((60.0 * self.interior_volume() as f64) / PELLET_ENERGY_SCALE).ceil() as u32;
        scaled.max(32)
    }

    /// Waste buffer capacity `max(16, ceil(60 * vol / 100))` (`10x11x10 vol=576 -> 346`).
    pub fn waste_cap(&self) -> u32 {
        let scaled = ((60.0 * self.interior_volume() as f64) / PELLET_ENERGY_SCALE).ceil() as u32;
        scaled.max(16)
    }

    /// Internal reactor coolant tank capacity (scales with chamber volume; `>= 32_000`).
    pub fn internal_water_cap(&self) -> u32 {
        32_000 + self.interior_volume().saturating_mul(500)
    }
}

/// Complete deterministic Nuclear Reactor physics output.
#[derive(Clone, Debug, PartialEq)]
pub struct ReactorPhysics {
    /// Active electrical output (`⚡/s`), accounting for `running`, `fuel_pellets > 0`, `power_pct`, `overdrive`.
    pub power_mw: i32,
    /// Maximum nominal output (`Most it can make = min(cap_rods, cap_cooling, cap_size)`).
    pub max_power_mw: i32,
    /// Graphite moderation efficiency percentage (`100..=240`).
    pub efficiency_pct: u32,
    /// Energy produced per Uranium Pellet (`90_000 * efficiency_pct / 100`).
    pub energy_per_pellet: u32,
    /// Fuel Rods capacity ceiling (`⚡/s`).
    pub cap_rods: f64,
    /// Cooling capacity ceiling (`⚡/s`).
    pub cap_cooling: f64,
    /// Interior Size capacity ceiling (`⚡/s`).
    pub cap_size: f64,
    /// Normalized utilization bars (`0..=100`) relative to `max(cap_rods, cap_cooling, cap_size)`.
    pub rods_pct: u8,
    pub cooling_pct: u8,
    pub size_pct: u8,
    /// Number of Fuel Rods effectively utilized under the current bottleneck.
    pub effective_rods: u32,
    /// Bottleneck key: `"fuel" | "rods" | "cooling" | "size" | "none"`.
    pub bottleneck: String,
    /// Crisp diagnostic sentence explaining the bottleneck.
    pub bottleneck_hint: String,
    /// Water consumption (`ceil(active_power / 200)` — `200 ⚡ / water` invariant).
    pub water_rate_per_s: u32,
    /// Total coolant supply rate (`units/s`) from piped networks + internal water circulation.
    pub water_supply_per_s: u32,
    /// Whether available coolant supply/buffer satisfies `water_rate_per_s`.
    pub water_enough: bool,
    /// Active pellet consumption rate (`pellets/min`).
    pub pellets_per_min: f32,
    /// Remaining runtime in minutes at current burn rate (`999` if idle).
    pub fuel_minutes_left: u32,
    /// Minutes until waste buffer is full (`999` if idle).
    pub waste_minutes_to_full: u32,
    /// Waste storage cap (`64 + interior_volume / 2`).
    pub waste_cap: u32,
    /// Fuel storage cap (`64 + interior_volume`).
    pub fuel_cap: u32,
    /// Target vertical thermometer value (`0..=120`).
    pub target_heat_pct: u32,
    /// Highest `power_pct` (`0..=100`) keeping predicted `target_heat_pct < 90` (for current overdrive state).
    pub safe_power_pct: u8,
    /// Target Celsius readout mapped cleanly from `target_heat_pct`.
    pub target_temp_c: u32,
    /// Target coolant bar percentage (`0..=100`).
    pub target_coolant_pct: u32,
    /// True if `target_heat_pct >= 90` or `target_temp_c > MAX_SAFE_TEMP_C`.
    pub overheating: bool,
}

/// Parameters for deterministic `compute_reactor_physics`.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct PhysicsInput {
    pub dims: [u32; 3],
    pub interior_volume: u32,
    pub uranium_blocks: u32,
    pub graphite_blocks: u32,
    pub water_blocks: u32,
    pub uranium_uranium_adj: u32,
    pub uranium_graphite_adj: u32,
    pub uranium_water_adj: u32,
    /// Optional pre-summed exact rod heat (`0.0` falls back to adjacency estimate).
    pub exact_fuel_heat: f64,
    /// Count of Coolant Channels touching >= 1 Fuel Rod (`0` falls back to `water_blocks`).
    pub active_coolant_channels: u32,
    pub coolant_kind: u8,
    pub water_supply_per_s: u32,
    pub water_stored: u32,
    pub fuel_pellets: u32,
    pub waste_stored: u32,
    pub running: bool,
    pub power_pct: u8,
    pub overdrive: bool,
    pub fuel_boost_ticks: u32,
}

pub fn is_shell_block(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:reactor_frame"
            | "baf2:reactor_glass"
            | "baf2:reactor_port"
            | "baf2:reactor_blueprint"
    )
}

pub fn is_nuclear_block(block_id: &str) -> bool {
    is_shell_block(block_id)
        || matches!(
            block_id,
            "baf2:fuel_rod"
                | "baf2:uranium_block"
                | "baf2:graphite_block"
                | "baf2:coolant_channel"
                | "baf2:reactor_slag"
        )
}

/// Maps `heat_pct` (`0..=120`) smoothly to legacy Celsius readout (`25..=1850 °C`).
pub fn heat_pct_to_temp_c(heat_pct: u32) -> u32 {
    let h = heat_pct.min(120) as f64;
    if h <= 0.5 {
        return AMBIENT_TEMP_C;
    }
    // 0 -> 25 C, 50 -> 560 C, 72 -> 800 C, 90 -> 1100 C, 118 -> 1750 C, 120 -> 1820 C
    let temp = if h <= 90.0 {
        AMBIENT_TEMP_C as f64 + (MAX_SAFE_TEMP_C - AMBIENT_TEMP_C) as f64 * (h / 90.0)
    } else {
        MAX_SAFE_TEMP_C as f64 + (SCRAM_TEMP_C - MAX_SAFE_TEMP_C) as f64 * ((h - 90.0) / 28.0)
    };
    (temp.round() as u32).clamp(AMBIENT_TEMP_C, 2000)
}

/// Nuclear Reactor surface-area Size limit (`Dt(w, h, d) = 2*(iw*ih + ih*id + id*iw) * 140`).
pub fn exact_size_cap(dims: [u32; 3], fallback_vol: u32) -> f64 {
    let iw = dims[0].saturating_sub(2);
    let ih = dims[1].saturating_sub(2);
    let id = dims[2].saturating_sub(2);
    if iw > 0 && ih > 0 && id > 0 {
        (2 * (iw * ih + ih * id + id * iw)) as f64 * SIZE_SURFACE_FACTOR
    } else {
        let side = (fallback_vol.max(1) as f64).cbrt();
        6.0 * side * side * SIZE_SURFACE_FACTOR
    }
}

/// Equilibrium heat (`rt(gen, cooling, coolant_pct) = clamp(100 * gen / (cooling * (1 - shortfall)), 0, 120)`).
/// At 100% water shortfall (0 coolant supply and 0 reserve), effective cooling drops to 0 (`120%` Meltdown!).
fn predict_heat_pct(active_power: f64, cooling_eff: f64, water_shortfall_ratio: f64) -> u32 {
    if active_power <= 0.5 {
        return 0;
    }
    let shortfall = water_shortfall_ratio.clamp(0.0, 1.0);
    if shortfall >= 0.999 {
        return HEAT_MELTDOWN_PCT;
    }
    let eff = (cooling_eff * (1.0 - shortfall)).max(1.0);
    let load = (100.0 * active_power / eff).clamp(0.0, HEAT_MELTDOWN_PCT as f64);
    load.round() as u32
}

/// Pure deterministic Nuclear Reactor physics.
/// Verified against Nova 5 `10x11x10` (`58.2k/s`, `291/s`, `176k/pellet`, `1/346`).
pub fn compute_reactor_physics(input: PhysicsInput) -> ReactorPhysics {
    let kt_scaled = ((60.0 * input.interior_volume as f64) / PELLET_ENERGY_SCALE).ceil() as u32;
    let fuel_cap = kt_scaled.max(32);
    let waste_cap = kt_scaled.max(16);

    if input.uranium_blocks == 0 {
        return ReactorPhysics {
            power_mw: 0,
            max_power_mw: 0,
            efficiency_pct: 100,
            energy_per_pellet: 60_000,
            cap_rods: 0.0,
            cap_cooling: 0.0,
            cap_size: exact_size_cap(input.dims, input.interior_volume),
            rods_pct: 0,
            cooling_pct: if input.water_blocks > 0 || input.water_supply_per_s > 0 {
                100
            } else {
                0
            },
            size_pct: if input.interior_volume > 0 { 100 } else { 0 },
            effective_rods: 0,
            bottleneck: "rods".into(),
            bottleneck_hint:
                "Fuel Rods are the limit (0): add Fuel Rods & Graphite Blocks inside.".into(),
            water_rate_per_s: 0,
            water_supply_per_s: input.water_supply_per_s,
            water_enough: true,
            pellets_per_min: 0.0,
            fuel_minutes_left: 999,
            waste_minutes_to_full: 999,
            waste_cap,
            fuel_cap,
            target_heat_pct: 0,
            safe_power_pct: 100,
            target_temp_c: AMBIENT_TEMP_C,
            target_coolant_pct: if input.water_blocks > 0 || input.water_supply_per_s > 0 {
                100
            } else {
                0
            },
            overheating: false,
        };
    }

    // 1. Exact Fuel Rod heat (`vt`): Σ_rod 600 * (1 + 0.5 * min(4, adj_rod_or_graphite))
    let cap_rods = if input.exact_fuel_heat > 0.0 {
        input.exact_fuel_heat
    } else {
        let total_adj = (input.uranium_uranium_adj * 2 + input.uranium_graphite_adj) as f64;
        let avg_adj = (total_adj / input.uranium_blocks as f64).min(ROD_ADJ_CAP as f64);
        (input.uranium_blocks as f64) * ROD_BASE_HEAT * (1.0 + ROD_ADJ_BONUS * avg_adj)
    };
    let rod_unit_mw = (cap_rods / input.uranium_blocks as f64).max(ROD_BASE_HEAT);
    let efficiency_pct = ((rod_unit_mw / ROD_BASE_HEAT) * 100.0).round() as u32;
    // `powerPerUnit = fuelHeat * 100 / rods` (`60k .. 180k per Pellet`, e.g. `176k`)
    let energy_per_pellet = (rod_unit_mw * PELLET_ENERGY_SCALE).round() as u32;

    // 2. Exact Cooling (`vt`): each Coolant Channel touching >=1 Fuel Rod = 1200/s (Cryo doubles up to 2x!)
    let is_cryo = input.coolant_kind >= 2;
    let fluid_per_power = if is_cryo { CRYO_PER_POWER } else { WATER_PER_POWER };
    let active_channels = if input.active_coolant_channels > 0 {
        input.active_coolant_channels
    } else {
        input.water_blocks
    };
    let cryo_cooling_mult = if is_cryo { 2.0 } else { 1.0 };
    // Base channel cooling + piped emergency fallback so pure-piped legacy builds still cool smoothly
    let channel_cooling = (active_channels as f64) * COOLANT_CHANNEL_COOLING * cryo_cooling_mult;
    let cap_cooling = if channel_cooling > 0.0 {
        channel_cooling
    } else {
        (input.water_supply_per_s as f64 / fluid_per_power).min(cap_rods * 0.5)
    };

    // 3. Exact Surface-Area Size Limit (`Dt(w, h, d) = 2*(iw*ih + ih*id + id*iw) * 140`)
    let cap_size = exact_size_cap(input.dims, input.interior_volume);

    let overdrive_active = input.overdrive || input.fuel_boost_ticks > 0;
    let overdrive_mult = if overdrive_active { OVERDRIVE_MULT } else { 1.0 };

    // Max output = min(fuelHeat * od, cooling, size * od)
    let max_power_f = (cap_rods * overdrive_mult)
        .min(cap_cooling)
        .min(cap_size * overdrive_mult)
        .max(0.0);
    let max_power_mw = max_power_f.round() as i32;

    let max_cap = (cap_rods * overdrive_mult)
        .max(cap_cooling)
        .max(cap_size * overdrive_mult)
        .max(1.0);
    let rods_pct = (((cap_rods * overdrive_mult) / max_cap) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8;
    let cooling_pct = ((cap_cooling / max_cap) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8;
    let size_pct = (((cap_size * overdrive_mult) / max_cap) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8;

    let effective_rods = (max_power_f / (rod_unit_mw * overdrive_mult).max(1.0))
        .round()
        .clamp(0.0, input.uranium_blocks as f64) as u32;

    // 4. Exact Bottleneck classification (`Tt`)
    let (bottleneck, bottleneck_hint) = if input.fuel_pellets == 0 {
        (
            "fuel".to_owned(),
            "Out of Fuel: insert Uranium Pellets via Fuel Port or Fuel card.".to_owned(),
        )
    } else if cap_size * overdrive_mult <= cap_rods * overdrive_mult
        && cap_size * overdrive_mult <= cap_cooling
    {
        (
            "size".to_owned(),
            format!(
                "Size holds it to about {effective_rods} of its {} Fuel Rods: make the reactor bigger.",
                input.uranium_blocks
            ),
        )
    } else if cap_cooling <= cap_rods * overdrive_mult && cap_cooling <= cap_size * overdrive_mult {
        (
            "cooling".to_owned(),
            format!(
                "Cooling limits output ({} channels): add Coolant Channels next to Fuel Rods or switch to Cryo.",
                active_channels
            ),
        )
    } else {
        (
            "rods".to_owned(),
            format!(
                "Fuel Rods are the limit ({}): add Fuel Rods & Graphite Blocks inside.",
                input.uranium_blocks
            ),
        )
    };

    // 5. Active power (`PR`: min(fuelHeat * od * throttle, size * od)), exact Water (`0.005/W`) / Cryo (`0.001/W`)
    let power_frac = (input.power_pct.min(100) as f64) / 100.0;
    let active_power = if input.running && input.fuel_pellets > 0 {
        (cap_rods * overdrive_mult * power_frac).min(cap_size * overdrive_mult)
    } else {
        0.0
    };
    let power_mw = active_power.round() as i32;

    let water_rate_per_s = if active_power > 0.0 {
        (active_power * fluid_per_power).round() as u32
    } else {
        0
    };
    // D-BETA-04: Zero phantom free water from internal channels — real piped supply or stored reserve only!
    let effective_supply = input.water_supply_per_s;
    let water_enough = water_rate_per_s == 0
        || effective_supply >= water_rate_per_s
        || input.water_stored >= water_rate_per_s.saturating_mul(10);

    let pellets_per_min_f = if active_power > 0.0 {
        (active_power * 60.0) / (energy_per_pellet.max(1) as f64)
    } else {
        0.0
    };
    let pellets_per_min = (pellets_per_min_f * 100.0).round() as f32 / 100.0;

    let fuel_minutes_left = if pellets_per_min_f > 0.05 {
        ((input.fuel_pellets as f64) / pellets_per_min_f).round() as u32
    } else {
        999
    };

    let waste_remaining = waste_cap.saturating_sub(input.waste_stored);
    let waste_minutes_to_full = if pellets_per_min_f > 0.05 {
        ((waste_remaining as f64) / pellets_per_min_f).round() as u32
    } else {
        999
    };

    // 6. Heat Load (`100 * gen / cooling_eff`) & `safe_power_pct` (`< 90%`)
    let shortfall_for_power = |pwr: f64| -> f64 {
        let req = pwr * fluid_per_power;
        if req <= 0.0 || (effective_supply as f64) >= req {
            0.0
        } else if input.water_stored > 0 {
            ((req - effective_supply as f64) / req) * 0.2
        } else {
            (req - effective_supply as f64) / req
        }
    };

    let target_heat_pct = if active_power <= 0.5 {
        0
    } else {
        let sf = shortfall_for_power(active_power);
        predict_heat_pct(active_power, cap_cooling, sf)
    };

    let mut safe_power_pct = 0u8;
    for pct in (0u8..=100).rev() {
        let test_power =
            (cap_rods * overdrive_mult * (pct as f64 / 100.0)).min(cap_size * overdrive_mult);
        let sf = shortfall_for_power(test_power);
        let h = predict_heat_pct(test_power, cap_cooling, sf);
        if h < HEAT_HOT_PCT {
            safe_power_pct = pct;
            break;
        }
    }

    let target_temp_c = heat_pct_to_temp_c(target_heat_pct);
    let target_coolant_pct = if active_channels == 0
        && input.water_supply_per_s == 0
        && input.water_stored == 0
    {
        0
    } else if !input.running || active_power <= 0.5 {
        100
    } else {
        let load = (active_power / cap_cooling.max(1.0)).clamp(0.0, 1.5);
        (100.0 - load * 40.0).round().clamp(5.0, 100.0) as u32
    };

    ReactorPhysics {
        power_mw,
        max_power_mw,
        efficiency_pct,
        energy_per_pellet,
        cap_rods,
        cap_cooling,
        cap_size,
        rods_pct,
        cooling_pct,
        size_pct,
        effective_rods,
        bottleneck,
        bottleneck_hint,
        water_rate_per_s,
        water_supply_per_s: input.water_supply_per_s,
        water_enough,
        pellets_per_min,
        fuel_minutes_left,
        waste_minutes_to_full,
        waste_cap,
        fuel_cap,
        target_heat_pct,
        safe_power_pct,
        target_temp_c,
        target_coolant_pct,
        overheating: target_heat_pct >= HEAT_HOT_PCT || target_temp_c > MAX_SAFE_TEMP_C,
    }
}

/// Abstract read-only block lookup so the arbitrary-size multiblock validator can be
/// exhaustively unit-tested without needing a full Minecraft server runtime!
pub trait BlockReader {
    fn block_id(&self, pos: [i32; 3]) -> Option<String>;
    fn block_facing(&self, pos: [i32; 3]) -> String;
    fn port_mode(&self, pos: [i32; 3]) -> u8;
}

pub struct WorldBlockReader<'a> {
    pub host: &'a dyn Host,
    pub level: LevelRef,
    pub port_modes: &'a HashMap<[i32; 3], u8>,
}

impl<'a> BlockReader for WorldBlockReader<'a> {
    fn block_id(&self, pos: [i32; 3]) -> Option<String> {
        self.level.block(self.host, pos).map(|k| k.id(self.host))
    }

    fn block_facing(&self, pos: [i32; 3]) -> String {
        self.level
            .block_property(self.host, pos, "facing")
            .unwrap_or_else(|| "north".to_owned())
    }

    fn port_mode(&self, pos: [i32; 3]) -> u8 {
        if let Some(&m) = self.port_modes.get(&pos) {
            return m % 4;
        }
        match self.level.block_property(self.host, pos, "mode").as_deref() {
            Some("output") => 1,
            Some("coolant") => 2,
            Some("power") => 3,
            _ => 0,
        }
    }
}

/// Scans any connected Nuclear Reactor structure starting from `seed_pos` (frame, glass, port,
/// uranium_block, or graphite_block) and validates arbitrary cuboid dimensions (`>= 3x3x3`, unbounded!).
pub fn detect_multiblock(reader: &dyn BlockReader, seed_pos: [i32; 3]) -> Option<DetectedReactor> {
    let seed_id = reader.block_id(seed_pos)?;
    if !is_nuclear_block(&seed_id) {
        return None;
    }

    // BFS across all connected nuclear blocks (6-neighborhood) STRICTLY within `seed_pos`'s
    // `192×192` slot cell so two neighboring reactors touching `+95 | +96` never fuse (`P0-16`).
    let seed_slot = crate::island_store::SlotCoord::from_world_xz(seed_pos[0], seed_pos[2]);
    let mut visited: HashSet<[i32; 3]> = HashSet::new();
    let mut queue: VecDeque<[i32; 3]> = VecDeque::new();
    visited.insert(seed_pos);
    queue.push_back(seed_pos);

    let mut min_p = seed_pos;
    let mut max_p = seed_pos;

    while let Some(cur) = queue.pop_front() {
        if visited.len() >= MAX_SCAN_SHELL {
            break;
        }
        for i in 0..3 {
            min_p[i] = min_p[i].min(cur[i]);
            max_p[i] = max_p[i].max(cur[i]);
        }
        for d in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let n = [cur[0] + d[0], cur[1] + d[1], cur[2] + d[2]];
            if !seed_slot.contains_xz(n) || visited.contains(&n) {
                continue;
            }
            if let Some(nid) = reader.block_id(n)
                && is_nuclear_block(&nid)
            {
                visited.insert(n);
                queue.push_back(n);
            }
        }
    }

    let w = (max_p[0] - min_p[0] + 1) as u32;
    let h = (max_p[1] - min_p[1] + 1) as u32;
    let d = (max_p[2] - min_p[2] + 1) as u32;

    let mut shell_frames = Vec::new();
    let mut ports = Vec::new();
    let mut edges_ok = true;
    let mut faces_sealed = true;
    let mut first_error: Option<String> = None;

    if w < 3 || h < 3 || d < 3 {
        edges_ok = false;
        faces_sealed = false;
        first_error = Some(format!(
            "Dimensions {}x{}x{} trop petites (min. 3x3x3 requis, extensible a l'infini).",
            w, h, d
        ));
    }

    // Validate shell & collect ports + frames (bounded to `MAX_REACTOR_DIM = 12` against 2 Hz BFS DoS!)
    if w > MAX_REACTOR_DIM || h > MAX_REACTOR_DIM || d > MAX_REACTOR_DIM {
        return Some(DetectedReactor {
            min_pos: min_p,
            max_pos: max_p,
            dims: [w, h, d],
            valid: false,
            diagnostic: format!(
                "Dimensions {}x{}x{} depassent la limite maximale {}x{}x{}.",
                w, h, d, MAX_REACTOR_DIM, MAX_REACTOR_DIM, MAX_REACTOR_DIM
            ),
            shell_frames,
            ports,
            uranium_blocks: 0,
            graphite_blocks: 0,
            water_blocks: 0,
            uranium_uranium_adj: 0,
            uranium_graphite_adj: 0,
            uranium_water_adj: 0,
            exact_fuel_heat: 0.0,
            active_coolant_channels: 0,
            has_coolant_port: false,
            edges_ok: false,
            faces_sealed: false,
            interior_dims: [0, 0, 0],
            interior_cells: Vec::new(),
        });
    }

    let mut has_coolant_port = false;

    for y in min_p[1]..=max_p[1] {
        let on_y = y == min_p[1] || y == max_p[1];
        for z in min_p[2]..=max_p[2] {
            let on_z = z == min_p[2] || z == max_p[2];
            for x in min_p[0]..=max_p[0] {
                let on_x = x == min_p[0] || x == max_p[0];
                let boundary_axes = (on_x as u8) + (on_y as u8) + (on_z as u8);
                if boundary_axes == 0 {
                    continue;
                }
                let p = [x, y, z];
                let bid = reader
                    .block_id(p)
                    .unwrap_or_else(|| "minecraft:air".to_owned());
                if boundary_axes >= 2 {
                    // 12 outer edges & 8 corners MUST be Reactor Frame (or Reactor Blueprint controller)
                    if bid == "baf2:reactor_frame" || bid == "baf2:reactor_blueprint" {
                        if bid == "baf2:reactor_frame" {
                            shell_frames.push(p);
                        }
                    } else {
                        edges_ok = false;
                        if first_error.is_none() {
                            first_error = Some(format!(
                                "Arete manquante en [{}, {}, {}] : placez un Reactor Frame.",
                                x, y, z
                            ));
                        }
                    }
                } else {
                    // 6 outer faces: Frame, Glass, Port, or Blueprint
                    match bid.as_str() {
                        "baf2:reactor_frame" => shell_frames.push(p),
                        "baf2:reactor_glass" | "baf2:reactor_blueprint" => {}
                        "baf2:reactor_port" => {
                            let mode = reader.port_mode(p);
                            let facing = reader.block_facing(p);
                            if mode % 4 == 2 {
                                has_coolant_port = true;
                            }
                            ports.push(ReactorPortInfo {
                                pos: p,
                                facing,
                                mode: mode % 4,
                            });
                        }
                        _ => {
                            faces_sealed = false;
                            if first_error.is_none() {
                                first_error = Some(format!(
                                    "Face ouverte en [{}, {}, {}] : fermez avec Frame, Glass ou Port.",
                                    x, y, z
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    // Scan 100% of interior chamber (even if outer shell is still incomplete, so tutorial updates live!)
    let iw = w.saturating_sub(2);
    let ih = h.saturating_sub(2);
    let id = d.saturating_sub(2);

    let mut uranium_blocks = 0u32;
    let mut graphite_blocks = 0u32;
    let mut water_blocks = 0u32;
    let mut interior_invalid: Option<String> = None;

    // Store compact grid of raw interior cell codes for exact orthogonal adjacency counting
    let total_int = (iw as usize) * (ih as usize) * (id as usize);
    let mut grid = vec![0u8; total_int];

    if iw > 0 && ih > 0 && id > 0 {
        for ly in 0..ih {
            for lz in 0..id {
                for lx in 0..iw {
                    let wp = [
                        min_p[0] + 1 + lx as i32,
                        min_p[1] + 1 + ly as i32,
                        min_p[2] + 1 + lz as i32,
                    ];
                    let bid = reader
                        .block_id(wp)
                        .unwrap_or_else(|| "minecraft:air".to_owned());
                    let code = match bid.as_str() {
                        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" => 0,
                        "baf2:fuel_rod" | "baf2:uranium_block" => {
                            uranium_blocks += 1;
                            1
                        }
                        "baf2:graphite_block" => {
                            graphite_blocks += 1;
                            2
                        }
                        "baf2:coolant_channel" | "minecraft:water" => {
                            water_blocks += 1;
                            3
                        }
                        other => {
                            if interior_invalid.is_none() {
                                interior_invalid = Some(format!(
                                    "Bloc interdit dans la chambre [{}, {}, {}] : {}.",
                                    wp[0], wp[1], wp[2], other
                                ));
                            }
                            4
                        }
                    };
                    let idx = (ly as usize) * (id as usize) * (iw as usize)
                        + (lz as usize) * (iw as usize)
                        + (lx as usize);
                    grid[idx] = code;
                }
            }
        }
    }

    // Count exact orthogonal adjacencies across 100% of the chamber AND compute 3-tone Uranium shading:
    // - `6` (`#98C248` well-cooled): `w_adj >= 3`
    // - `5` (`#B6DE5A` medium-cooled): `w_adj == 1 || w_adj == 2 || g_adj >= 2`
    // - `1` (`#DBFE7B` warm/uncooled): otherwise
    let mut uranium_uranium_adj = 0u32;
    let mut uranium_graphite_adj = 0u32;
    let mut uranium_water_adj = 0u32;
    let mut exact_fuel_heat = 0.0f64;
    let mut active_coolant_channels = 0u32;
    let mut shaded_grid = grid.clone();

    if iw > 0 && ih > 0 && id > 0 {
        let cell_at = |x: i32, y: i32, z: i32| -> u8 {
            if x < 0 || y < 0 || z < 0 || x >= iw as i32 || y >= ih as i32 || z >= id as i32 {
                return 0;
            }
            let idx = (y as usize) * (id as usize) * (iw as usize)
                + (z as usize) * (iw as usize)
                + (x as usize);
            grid[idx]
        };
        for y in 0..(ih as i32) {
            for z in 0..(id as i32) {
                for x in 0..(iw as i32) {
                    let c = cell_at(x, y, z);
                    if c == 1 {
                        let mut w_adj = 0u32;
                        let mut g_adj = 0u32;
                        let mut u_adj = 0u32;
                        for [dx, dy, dz] in [
                            [1, 0, 0],
                            [-1, 0, 0],
                            [0, 1, 0],
                            [0, -1, 0],
                            [0, 0, 1],
                            [0, 0, -1],
                        ] {
                            match cell_at(x + dx, y + dy, z + dz) {
                                1 => {
                                    uranium_uranium_adj += 1;
                                    u_adj += 1;
                                }
                                2 => {
                                    uranium_graphite_adj += 1;
                                    g_adj += 1;
                                }
                                3 => {
                                    uranium_water_adj += 1;
                                    w_adj += 1;
                                }
                                _ => {}
                            }
                        }
                        // Rod heat: 600 * (1 + 0.5 * min(4, u_adj + g_adj))
                        let bonus_adj = (u_adj + g_adj).min(ROD_ADJ_CAP) as f64;
                        exact_fuel_heat += ROD_BASE_HEAT * (1.0 + ROD_ADJ_BONUS * bonus_adj);
                        let idx = (y as usize) * (id as usize) * (iw as usize)
                            + (z as usize) * (iw as usize)
                            + (x as usize);
                        shaded_grid[idx] = if w_adj >= 3 {
                            6
                        } else if w_adj == 1 || w_adj == 2 || g_adj >= 2 {
                            5
                        } else {
                            1
                        };
                    } else if c == 3 {
                        // Coolant Channel counts if touching >= 1 Fuel Rod
                        let touches_rod = [
                            [1, 0, 0],
                            [-1, 0, 0],
                            [0, 1, 0],
                            [0, -1, 0],
                            [0, 0, 1],
                            [0, 0, -1],
                        ]
                        .iter()
                        .any(|&[dx, dy, dz]| cell_at(x + dx, y + dy, z + dz) == 1);
                        if touches_rod {
                            active_coolant_channels += 1;
                        }
                    }
                }
            }
        }
        // Each U-U pair was counted twice (A->B and B->A)
        uranium_uranium_adj /= 2;
    }

    // Also count isolated fuel rods / graphite blocks inside `visited` even if dimensions < 3x3x3
    if iw == 0 || ih == 0 || id == 0 {
        for &p in &visited {
            if let Some(bid) = reader.block_id(p) {
                match bid.as_str() {
                    "baf2:fuel_rod" | "baf2:uranium_block" => uranium_blocks += 1,
                    "baf2:graphite_block" => graphite_blocks += 1,
                    "baf2:coolant_channel" => water_blocks += 1,
                    _ => {}
                }
            }
        }
    }

    // Build capped 2D slice preview window (up to 12x12x12) using 3-tone Uranium shading!
    let sw = iw.min(MAX_SLICE_DIM);
    let sh = ih.min(MAX_SLICE_DIM);
    let sd = id.min(MAX_SLICE_DIM);
    let ox = (iw.saturating_sub(sw)) / 2;
    let oy = (ih.saturating_sub(sh)) / 2;
    let oz = (id.saturating_sub(sd)) / 2;
    let mut interior_cells = Vec::with_capacity((sw * sh * sd) as usize);
    for ly in 0..sh {
        for lz in 0..sd {
            for lx in 0..sw {
                let idx = ((oy + ly) as usize) * (id as usize) * (iw as usize)
                    + ((oz + lz) as usize) * (iw as usize)
                    + ((ox + lx) as usize);
                interior_cells.push(shaded_grid[idx]);
            }
        }
    }

    if first_error.is_none() {
        if ports.is_empty() {
            first_error = Some("Ajoutez au moins 1 Reactor Port sur une face du chassis.".into());
        } else if let Some(inv) = interior_invalid {
            first_error = Some(inv);
        } else if uranium_blocks == 0 {
            first_error = Some(
                "Placez au moins 1 Uranium Block a l'interieur (+ Graphite & Eau recommandees)."
                    .into(),
            );
        }
    }

    let valid = first_error.is_none();
    let diagnostic = first_error.unwrap_or_else(|| {
        format!(
            "Reacteur {}x{}x{} valide ({}U · {}G · {} H2O · {} Ports)",
            w,
            h,
            d,
            uranium_blocks,
            graphite_blocks,
            water_blocks,
            ports.len()
        )
    });

    Some(DetectedReactor {
        min_pos: min_p,
        max_pos: max_p,
        dims: [w, h, d],
        valid,
        diagnostic,
        shell_frames,
        ports,
        uranium_blocks,
        graphite_blocks,
        water_blocks,
        uranium_uranium_adj,
        uranium_graphite_adj,
        uranium_water_adj,
        exact_fuel_heat,
        active_coolant_channels,
        has_coolant_port,
        edges_ok,
        faces_sealed,
        interior_dims: [sw, sh, sd],
        interior_cells,
    })
}

/// Computes the 6-step interactive block-by-block nuclear tutorial state.
pub fn compute_tutorial_checks(det: &DetectedReactor, running: bool) -> ([bool; 6], u8) {
    let checks = [
        det.edges_ok && det.dims[0] >= 3 && det.dims[1] >= 3 && det.dims[2] >= 3,
        det.uranium_blocks > 0,
        det.graphite_blocks > 0,
        det.water_blocks > 0 || det.has_coolant_port,
        det.faces_sealed && !det.ports.is_empty(),
        det.valid && running,
    ];
    let step = checks.iter().position(|&ok| !ok).unwrap_or(6) as u8;
    (checks, step)
}

/// Builds the compact HUD tutorial card shown while a player is constructing a reactor.
pub fn build_tutorial_hud(det: &DetectedReactor, running: bool) -> ReactorTutorialHud {
    let (checks, step) = compute_tutorial_checks(det, running);
    let done = checks.iter().filter(|&&c| c).count();
    let (title, instruction, progress) = match step {
        0 => (
            "1/6 · Cadre Chassis (Reactor Frame)",
            "Posez les 12 aretes en Reactor Frame (min. 3x3x3, taille libre).",
            format!(
                "Structure actuelle : {}x{}x{}",
                det.dims[0], det.dims[1], det.dims[2]
            ),
        ),
        1 => (
            "2/6 · Cellules Uranium (Uranium Block)",
            "Placez des Uranium Block dans la chambre interieure.",
            format!("Uranium : {} bloc(s) (min. 1)", det.uranium_blocks),
        ),
        2 => (
            "3/6 · Moderateur Graphite (Graphite Block)",
            "Placez des Graphite Block a cote de l'Uranium (+efficacite).",
            format!("Graphite : {} bloc(s)", det.graphite_blocks),
        ),
        3 => (
            "4/6 · Refroidissement Eau (Water)",
            "Ajoutez des blocs d'Eau dans la chambre ou un Port H2O.",
            format!("Eau : {} bloc(s)", det.water_blocks),
        ),
        4 => (
            "5/6 · Fermer Faces & Reactor Port",
            "Fermez avec Reactor Glass/Frame + 1 Reactor Port (Wrench = Mode).",
            format!(
                "Ports : {} · Faces fermees : {}",
                det.ports.len(),
                if det.faces_sealed { "OUI" } else { "NON" }
            ),
        ),
        5 => (
            "6/6 · Demarrer la Centrale !",
            "Clic droit sur n'importe quel bloc du chassis -> DEMARRER.",
            "Structure 100% valide — prete au demarrage !".into(),
        ),
        _ => (
            "Centrale Nucleaire Operationnelle !",
            "Agrandissez librement le chassis pour augmenter la puissance MW.",
            format!("Etapes completees : {done}/6"),
        ),
    };
    ReactorTutorialHud {
        active: step < 6,
        step: (step + 1).min(6),
        total_steps: 6,
        title: title.into(),
        instruction: instruction.into(),
        progress,
    }
}

/// Builds the authoritative `ReactorSnapshot` sent to `horizon-baf2-ui`.
#[allow(clippy::too_many_arguments)]
pub fn build_snapshot(
    host: &dyn Host,
    level: LevelRef,
    port_modes: &HashMap<[i32; 3], u8>,
    reactors: &HashMap<[i32; 3], ReactorState>,
    clicked_pos: [i32; 3],
    coolant_resolver: impl FnOnce(&DetectedReactor) -> ReactorCoolantInfo,
    power_store_full: bool,
) -> Option<ReactorSnapshot> {
    let reader = WorldBlockReader {
        host,
        level,
        port_modes,
    };
    let det = detect_multiblock(&reader, clicked_pos)?;
    let state = reactors.get(&det.min_pos).cloned().unwrap_or_default();
    let coolant = coolant_resolver(&det);
    let running = det.valid && state.running;

    let water_cap = det.internal_water_cap().saturating_add(coolant.network_cap);
    let water_stored = state
        .water_stored
        .saturating_add(coolant.network_stored)
        .min(water_cap);

    let phys = compute_reactor_physics(PhysicsInput {
        dims: det.dims,
        interior_volume: det.interior_volume(),
        uranium_blocks: det.uranium_blocks,
        graphite_blocks: det.graphite_blocks,
        water_blocks: det.water_blocks,
        uranium_uranium_adj: det.uranium_uranium_adj,
        uranium_graphite_adj: det.uranium_graphite_adj,
        uranium_water_adj: det.uranium_water_adj,
        exact_fuel_heat: det.exact_fuel_heat,
        active_coolant_channels: det.active_coolant_channels,
        coolant_kind: coolant.coolant_kind,
        water_supply_per_s: coolant.supply_per_sec,
        water_stored,
        fuel_pellets: state.fuel_pellets,
        waste_stored: state.waste_stored,
        running,
        power_pct: state.power_pct,
        overdrive: state.overdrive,
        fuel_boost_ticks: state.fuel_boost_ticks,
    });
    let (tutorial_checks, tutorial_step) = compute_tutorial_checks(&det, running);

    Some(ReactorSnapshot {
        origin_pos: clicked_pos,
        min_pos: det.min_pos,
        dims: det.dims,
        valid: det.valid,
        diagnostic: det.diagnostic,
        running,
        overheating: running && (state.heat_pct >= HEAT_HOT_PCT || state.temp_c > MAX_SAFE_TEMP_C),
        control_rods: state.control_rods,
        temp_c: state.temp_c,
        max_safe_temp_c: MAX_SAFE_TEMP_C,
        scram_temp_c: SCRAM_TEMP_C,
        coolant_pct: state.coolant_pct,
        power_mw: if running { phys.power_mw } else { 0 },
        efficiency_pct: phys.efficiency_pct,
        uranium_blocks: det.uranium_blocks,
        graphite_blocks: det.graphite_blocks,
        water_blocks: det.water_blocks,
        fuel_boost_ticks: state.fuel_boost_ticks,
        waste_stored: state.waste_stored,
        ports: det.ports,
        interior_dims: det.interior_dims,
        interior_cells: det.interior_cells,
        tutorial_step,
        tutorial_checks,
        power_pct: state.power_pct,
        safe_power_pct: phys.safe_power_pct,
        overdrive: state.overdrive,
        heat_pct: state.heat_pct,
        fuel_pellets: state.fuel_pellets,
        fuel_cap: phys.fuel_cap,
        fuel_minutes_left: phys.fuel_minutes_left,
        pellets_per_min: phys.pellets_per_min,
        water_rate_per_s: phys.water_rate_per_s,
        water_supply_per_s: phys.water_supply_per_s,
        water_stored,
        water_cap,
        water_enough: phys.water_enough,
        coolant_kind: coolant.coolant_kind,
        max_power_mw: phys.max_power_mw,
        power_store_full,
        rods_pct: phys.rods_pct,
        cooling_pct: phys.cooling_pct,
        size_pct: phys.size_pct,
        effective_rods: phys.effective_rods,
        bottleneck: phys.bottleneck,
        bottleneck_hint: phys.bottleneck_hint,
        energy_per_pellet: phys.energy_per_pellet,
        waste_cap: phys.waste_cap,
        waste_minutes_to_full: phys.waste_minutes_to_full,
        plan_mode: false,
        plan_dims: det.dims,
        guide_on: false,
        use_glass: true,
        frame_need: 0,
        frame_have: 0,
        glass_need: 0,
        glass_have: 0,
        wrong_count: 0,
    })
}

/// Applies real 3D visual blockstate (`baf2:reactor_frame[active=true|false]`) to all shell frame blocks.
pub fn sync_frame_active_visual(
    host: &mut dyn ServerHost,
    level: LevelRef,
    frames: &[[i32; 3]],
    active: bool,
    danger: bool,
) {
    let state_str = match (active, danger) {
        (true, true) => "baf2:reactor_frame[active=true,danger=true]",
        (true, false) => "baf2:reactor_frame[active=true,danger=false]",
        (false, true) => "baf2:reactor_frame[active=false,danger=true]",
        (false, false) => "baf2:reactor_frame[active=false,danger=false]",
    };
    let Some(state_id) = host.block_state_id(state_str) else {
        return;
    };
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    for &p in frames {
        let _ = level.set_block(host, p, state_id, flags);
    }
}

/// Applies real 3D visual blockstate (`baf2:reactor_port[facing=...,mode=input|output|coolant|power]`)
/// so changing a port mode immediately transforms its color, icon, and 3D texture in the world!
pub fn apply_port_visual_state(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    facing: &str,
    mode: u8,
) -> bool {
    let mode_key = reactor_port_mode_key(mode);
    let state_str = format!("baf2:reactor_port[facing={facing},mode={mode_key}]");
    let Some(state_id) = host.block_state_id(&state_str) else {
        return false;
    };
    level
        .set_block(
            host,
            pos,
            state_id,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
        )
        .is_ok()
}

pub(crate) fn pellets_per_item(id: &str) -> u32 {
    match id {
        "baf2:uranium_fuel_rod" => 4,
        "baf2:uranium_pellet" => 1,
        _ => 0,
    }
}

/// A rod is indivisible, even when the remaining capacity is not a multiple of four.
pub(crate) fn fitting_fuel(room: u32, available: u32, id: &str) -> u32 {
    available.min(room.checked_div(pellets_per_item(id)).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reactor_only_debits_whole_units() {
        for room in 0..=346 {
            for available in 0..=16 {
                for (id, value) in [("baf2:uranium_fuel_rod", 4), ("baf2:uranium_pellet", 1)] {
                    let debit = super::fitting_fuel(room, available, id);
                    assert_eq!(super::pellets_per_item(id), value);
                    assert!(debit <= available && debit * value <= room);
                    assert!(debit == available || room - debit * value < value);
                }
            }
        }
        assert_eq!(super::fitting_fuel(100, 1, "other"), 0);
    }

    use super::*;

    #[derive(Default)]
    struct MockWorld {
        blocks: HashMap<[i32; 3], String>,
        ports: HashMap<[i32; 3], u8>,
    }

    impl MockWorld {
        fn build_cuboid(&mut self, w: i32, h: i32, d: i32) {
            for y in 0..h {
                for z in 0..d {
                    for x in 0..w {
                        let on_x = x == 0 || x == w - 1;
                        let on_y = y == 0 || y == h - 1;
                        let on_z = z == 0 || z == d - 1;
                        let axes = (on_x as u8) + (on_y as u8) + (on_z as u8);
                        if axes >= 2 {
                            self.blocks.insert([x, y, z], "baf2:reactor_frame".into());
                        } else if axes == 1 {
                            self.blocks.insert([x, y, z], "baf2:reactor_glass".into());
                        } else {
                            self.blocks.insert([x, y, z], "minecraft:air".into());
                        }
                    }
                }
            }
            // Add default power + coolant ports
            self.blocks.insert([w / 2, 1, 0], "baf2:reactor_port".into());
            self.ports.insert([w / 2, 1, 0], 2); // coolant
            self.blocks
                .insert([w - 1, 1, d / 2], "baf2:reactor_port".into());
            self.ports.insert([w - 1, 1, d / 2], 3); // power
        }
    }

    impl BlockReader for MockWorld {
        fn block_id(&self, pos: [i32; 3]) -> Option<String> {
            self.blocks.get(&pos).cloned()
        }
        fn block_facing(&self, _: [i32; 3]) -> String {
            "north".into()
        }
        fn port_mode(&self, pos: [i32; 3]) -> u8 {
            self.ports.get(&pos).copied().unwrap_or(0)
        }
    }

    #[test]
    fn validates_3x3x3_5x5x5_and_arbitrary_9x7x11_expansion() {
        // 1. Minimal 3x3x3 with Uranium (ZERO reactor_core!)
        let mut w3 = MockWorld::default();
        w3.build_cuboid(3, 3, 3);
        w3.blocks.insert([1, 1, 1], "baf2:uranium_block".into());
        let d3 = detect_multiblock(&w3, [0, 0, 0]).unwrap();
        assert!(d3.valid, "3x3x3 should be valid: {}", d3.diagnostic);
        assert_eq!(d3.dims, [3, 3, 3]);
        assert_eq!(d3.uranium_blocks, 1);
        assert_eq!(d3.ports.len(), 2);

        // 2. Faithful 5x5x5 Uranium + Graphite + Water checkerboard
        let mut w5 = MockWorld::default();
        w5.build_cuboid(5, 5, 5);
        for y in 1..4 {
            for z in 1..4 {
                for x in 1..4 {
                    let b = match (x + y + z) % 3 {
                        0 => "baf2:uranium_block",
                        1 => "baf2:graphite_block",
                        _ => "minecraft:water",
                    };
                    w5.blocks.insert([x, y, z], b.into());
                }
            }
        }
        let d5 = detect_multiblock(&w5, [4, 2, 2]).unwrap();
        assert!(d5.valid, "5x5x5 should be valid: {}", d5.diagnostic);
        assert_eq!(d5.dims, [5, 5, 5]);
        assert!(d5.uranium_blocks >= 8);
        assert!(d5.graphite_blocks >= 8);
        assert!(d5.water_blocks >= 8);
        assert!(d5.uranium_graphite_adj > 0);
        assert!(d5.uranium_water_adj > 0);

        let p5 = compute_reactor_physics(PhysicsInput {
            dims: d5.dims,
            interior_volume: d5.interior_volume(),
            uranium_blocks: d5.uranium_blocks,
            graphite_blocks: d5.graphite_blocks,
            water_blocks: d5.water_blocks,
            uranium_uranium_adj: d5.uranium_uranium_adj,
            uranium_graphite_adj: d5.uranium_graphite_adj,
            uranium_water_adj: d5.uranium_water_adj,
            exact_fuel_heat: d5.exact_fuel_heat,
            active_coolant_channels: d5.active_coolant_channels,
            coolant_kind: 1,
            water_supply_per_s: 180,
            water_stored: 128_000,
            fuel_pellets: 345,
            waste_stored: 0,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        // 5x5x5: inner 3x3x3 -> surface area 54 -> size cap = 54 * 140 = 7560
        assert_eq!(p5.cap_size as u32, 7_560);
        assert!(p5.power_mw == 7_560, "5x5x5 MW={}", p5.power_mw);
        assert_eq!(p5.water_rate_per_s, (p5.power_mw as f64 * WATER_PER_POWER).round() as u32);
        assert_eq!(p5.waste_cap, 17); // ceil(60*27/100) = 17!

        // 3. Large Reactor reference (`10x11x10` -> `58.2k/s`, `291/s`, `346` cap, `72% warm`)
        let p_large = compute_reactor_physics(PhysicsInput {
            dims: [10, 11, 10],
            interior_volume: 576,
            uranium_blocks: 496,
            graphite_blocks: 12,
            water_blocks: 67,
            uranium_uranium_adj: 950,
            uranium_graphite_adj: 24,
            uranium_water_adj: 180,
            exact_fuel_heat: 496.0 * 1_760.0,
            active_coolant_channels: 67,
            coolant_kind: 1,
            water_supply_per_s: 400,
            water_stored: 421_000,
            fuel_pellets: 345,
            waste_stored: 1,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        assert_eq!(p_large.max_power_mw, 58_240);
        assert_eq!(p_large.power_mw, 58_240);
        assert_eq!(p_large.water_rate_per_s, 291);
        assert_eq!(p_large.waste_cap, 346);
        assert_eq!(p_large.fuel_cap, 346);
        assert_eq!(p_large.energy_per_pellet, 176_000);
        assert_eq!(p_large.target_heat_pct, 72);
        assert_eq!(p_large.bottleneck, "size");

        // 4. Large arbitrary 9x7x11 reactor with real `baf2:fuel_rod` & `baf2:coolant_channel`!
        let mut w_big = MockWorld::default();
        w_big.build_cuboid(9, 7, 11);
        for y in 1..6 {
            for z in 1..10 {
                for x in 1..8 {
                    let b = match (x + y + z) % 3 {
                        0 => "baf2:fuel_rod",
                        1 => "baf2:graphite_block",
                        _ => "baf2:coolant_channel",
                    };
                    w_big.blocks.insert([x, y, z], b.into());
                }
            }
        }
        let d_big = detect_multiblock(&w_big, [0, 6, 10]).unwrap();
        assert!(d_big.valid, "9x7x11 should be valid: {}", d_big.diagnostic);
        assert_eq!(d_big.dims, [9, 7, 11]);
        assert!(d_big.uranium_blocks > 90);
        assert_eq!(d_big.interior_dims, [7, 5, 9]);
        let p_big = compute_reactor_physics(PhysicsInput {
            dims: d_big.dims,
            interior_volume: d_big.interior_volume(),
            uranium_blocks: d_big.uranium_blocks,
            graphite_blocks: d_big.graphite_blocks,
            water_blocks: d_big.water_blocks,
            uranium_uranium_adj: d_big.uranium_uranium_adj,
            uranium_graphite_adj: d_big.uranium_graphite_adj,
            uranium_water_adj: d_big.uranium_water_adj,
            exact_fuel_heat: d_big.exact_fuel_heat,
            active_coolant_channels: d_big.active_coolant_channels,
            coolant_kind: 2,
            water_supply_per_s: 360,
            water_stored: 421_000,
            fuel_pellets: 345,
            waste_stored: 10,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        assert!(p_big.power_mw > p5.power_mw * 5, "9x7x11 MW={} vs 5x5x5 {}", p_big.power_mw, p5.power_mw);
        // Cryo consumes 5x less fluid (0.001/W)!
        assert_eq!(p_big.water_rate_per_s, (p_big.power_mw as f64 * CRYO_PER_POWER).round() as u32);
    }

    #[test]
    fn triple_bottlenecks_rods_cooling_size_and_fuel() {
        // 1. Size bottleneck: tightly packed Fuel Rods in a 5x5x5 (size cap = 7560) with plenty of cooling
        let size_limited = compute_reactor_physics(PhysicsInput {
            dims: [5, 5, 5],
            interior_volume: 27,
            uranium_blocks: 16,
            graphite_blocks: 3,
            water_blocks: 8,
            uranium_uranium_adj: 18,
            uranium_graphite_adj: 6,
            uranium_water_adj: 12,
            exact_fuel_heat: 0.0,
            active_coolant_channels: 8,
            coolant_kind: 2,
            water_supply_per_s: 440,
            water_stored: 128_000,
            fuel_pellets: 100,
            waste_stored: 0,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        assert_eq!(size_limited.bottleneck, "size");
        assert!(size_limited.bottleneck_hint.contains("make the reactor bigger"));
        assert!(size_limited.effective_rods < 16);

        // 2. Cooling bottleneck: large 10x11x10 chamber with many rods but only 2 coolant channels
        let cool_limited = compute_reactor_physics(PhysicsInput {
            dims: [10, 11, 10],
            interior_volume: 576,
            uranium_blocks: 120,
            graphite_blocks: 80,
            water_blocks: 2,
            uranium_uranium_adj: 40,
            uranium_graphite_adj: 80,
            uranium_water_adj: 4,
            exact_fuel_heat: 0.0,
            active_coolant_channels: 2,
            coolant_kind: 1,
            water_supply_per_s: 100,
            water_stored: 1000,
            fuel_pellets: 200,
            waste_stored: 0,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        assert_eq!(cool_limited.bottleneck, "cooling");
        assert!(cool_limited.bottleneck_hint.contains("Cooling limits output"));

        // 3. Rods bottleneck: huge chamber + abundant cooling, only 2 Fuel Rods
        let rods_limited = compute_reactor_physics(PhysicsInput {
            dims: [10, 11, 10],
            interior_volume: 576,
            uranium_blocks: 2,
            graphite_blocks: 2,
            water_blocks: 40,
            uranium_uranium_adj: 0,
            uranium_graphite_adj: 2,
            uranium_water_adj: 6,
            exact_fuel_heat: 0.0,
            active_coolant_channels: 6,
            coolant_kind: 2,
            water_supply_per_s: 220,
            water_stored: 128_000,
            fuel_pellets: 100,
            waste_stored: 0,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        assert_eq!(rods_limited.bottleneck, "rods");
        assert!(rods_limited.bottleneck_hint.contains("Fuel Rods are the limit"));

        // 4. Fuel bottleneck: 0 pellets -> 0 active power & "fuel" bottleneck
        let no_fuel = compute_reactor_physics(PhysicsInput {
            dims: [10, 11, 10],
            interior_volume: 576,
            uranium_blocks: 40,
            graphite_blocks: 40,
            water_blocks: 40,
            uranium_uranium_adj: 0,
            uranium_graphite_adj: 40,
            uranium_water_adj: 40,
            exact_fuel_heat: 0.0,
            active_coolant_channels: 40,
            coolant_kind: 1,
            water_supply_per_s: 180,
            water_stored: 128_000,
            fuel_pellets: 0,
            waste_stored: 0,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        assert_eq!(no_fuel.bottleneck, "fuel");
        assert_eq!(no_fuel.power_mw, 0);
        assert_eq!(no_fuel.water_rate_per_s, 0);
    }

    #[test]
    fn overdrive_150pct_exact_water_waste_ratio_and_safe_power_pct() {
        let base_in = PhysicsInput {
            dims: [10, 11, 10],
            interior_volume: 576,
            uranium_blocks: 60,
            graphite_blocks: 90,
            water_blocks: 65,
            uranium_uranium_adj: 10,
            uranium_graphite_adj: 90,
            uranium_water_adj: 80,
            exact_fuel_heat: 0.0,
            active_coolant_channels: 65,
            coolant_kind: 1,
            water_supply_per_s: 500,
            water_stored: 200_000,
            fuel_pellets: 345,
            waste_stored: 0,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        };
        let norm = compute_reactor_physics(base_in);
        let od = compute_reactor_physics(PhysicsInput {
            overdrive: true,
            ..base_in
        });
        // 10x11x10 exact kt(576) = 346
        assert_eq!(norm.waste_cap, 346);
        // Exact 0.005 water/W invariant
        assert_eq!(norm.water_rate_per_s, (norm.power_mw as f64 * WATER_PER_POWER).round() as u32);
        assert_eq!(od.water_rate_per_s, (od.power_mw as f64 * WATER_PER_POWER).round() as u32);
        // 1.5x Overdrive multiplier
        assert!((od.power_mw as f64 / norm.power_mw as f64 - OVERDRIVE_MULT).abs() < 0.02);
        assert!(od.target_heat_pct > norm.target_heat_pct);
        // Lowering power_pct to safe_power_pct guarantees target_heat_pct < 90
        let safe_check = compute_reactor_physics(PhysicsInput {
            overdrive: true,
            power_pct: od.safe_power_pct,
            ..base_in
        });
        assert!(
            safe_check.target_heat_pct < HEAT_HOT_PCT,
            "safe_power_pct={} still yielded heat={}",
            od.safe_power_pct,
            safe_check.target_heat_pct
        );
    }

    #[test]
    fn detects_3_tone_uranium_cooling_cells_and_missing_face() {
        let mut w = MockWorld::default();
        w.build_cuboid(5, 5, 5);
        // Cell [1, 1, 1]: 0 water, 0 graphite -> code 1 (warm lime)
        w.blocks.insert([1, 1, 1], "baf2:uranium_block".into());
        // Cell [3, 1, 1]: 1 water neighbor -> code 5 (medium-cooled)
        w.blocks.insert([3, 1, 1], "baf2:uranium_block".into());
        w.blocks.insert([3, 1, 2], "minecraft:water".into());
        // Cell [2, 2, 2]: 3 water neighbors -> code 6 (well-cooled)
        w.blocks.insert([2, 2, 2], "baf2:uranium_block".into());
        w.blocks.insert([1, 2, 2], "minecraft:water".into());
        w.blocks.insert([3, 2, 2], "minecraft:water".into());
        w.blocks.insert([2, 3, 2], "minecraft:water".into());

        let det = detect_multiblock(&w, [0, 0, 0]).unwrap();
        assert!(det.valid);
        let idx = |lx: usize, ly: usize, lz: usize| ly * 9 + lz * 3 + lx;
        assert_eq!(det.interior_cells[idx(0, 0, 0)], 1, "uncooled U must be code 1");
        assert_eq!(det.interior_cells[idx(2, 0, 0)], 5, "1-water U must be code 5");
        assert_eq!(det.interior_cells[idx(1, 1, 1)], 6, "3-water U must be code 6");

        // Punch a hole in the top face -> invalid
        w.blocks.remove(&[2, 4, 2]);
        let broken = detect_multiblock(&w, [0, 0, 0]).unwrap();
        assert!(!broken.valid);
        assert!(!broken.faces_sealed);
        assert!(broken.diagnostic.contains("Face ouverte"));
    }

    #[test]
    fn zero_water_hits_120_meltdown_and_oversize_reactor_is_capped_at_12() {
        let dry = compute_reactor_physics(PhysicsInput {
            dims: [5, 5, 5],
            interior_volume: 27,
            uranium_blocks: 8,
            graphite_blocks: 4,
            water_blocks: 6,
            uranium_uranium_adj: 4,
            uranium_graphite_adj: 4,
            uranium_water_adj: 6,
            exact_fuel_heat: 0.0,
            active_coolant_channels: 6,
            coolant_kind: 1,
            water_supply_per_s: 0,
            water_stored: 0,
            fuel_pellets: 20,
            waste_stored: 0,
            running: true,
            power_pct: 100,
            overdrive: false,
            fuel_boost_ticks: 0,
        });
        assert!(!dry.water_enough);
        assert_eq!(dry.target_heat_pct, HEAT_MELTDOWN_PCT);

        let mut huge = MockWorld::default();
        huge.build_cuboid(14, 4, 4);
        let det = detect_multiblock(&huge, [0, 0, 0]).unwrap();
        assert!(!det.valid);
        assert!(det.diagnostic.contains("12x12x12"));
    }
}
