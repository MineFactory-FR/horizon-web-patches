//! Exact, fail-closed player last-location capture & safe restoration engine (`ADR-0010` / `ADR-0018`).
//!
//! Guarantees players return right where they were before a server restart, rolling deploy,
//! WASM update reload, crash recovery, or disconnect across all Minefactory dimensions:
//! - **Map Îles (`minecraft:overworld`)**: stores `(island_id, rel_x, y, rel_z, yaw, pitch)` relative
//!   to `slot.anchor()` so dynamic `184×184` slot relocation (`SlotManager`) restores exact spots
//!   on the island's new slot. Prioritizes the target 3×3 chunks during `IslandLoadJob` so players
//!   on outer factory wings or bridges never fall into unloaded void.
//! - **Visited islands (`island_id != home_island_id`)**: restores onto the visited island ONLY when
//!   that island is strictly `Active`, not quarantined, and still allows visitors; otherwise cleanly
//!   falls back to the player's own island without force-loading another player's offline island.
//! - **Map Hub (`baf2_engine:hub`)**: validates bounds and live footing (`HOME_POS` fallback).
//! - **The Wilds (`wilds_a` / `wilds_b` & `wilds_transit`)**: restores exact `(x, safe_y, z, rot)`
//!   when the active `wilds_seed` still matches; falls back to the previous biome's safe landing
//!   anchor across recent 3h rotations (`<= 10 min`), or to the player's own island when stale.
//! - **Admin Lab (`baf2_engine:admin_lab`) & `/staff` mode**: fail-closed RBAC + freshness gate
//!   (`<= 15 min`), preserving survival inventory quarantine and preventing non-staff/revoked users
//!   or temporary Lab guests from re-entering Lab.
//! - **Anti-suffocation / Anti-void / Anti-hazard**: validates live feet/head/floor blocks (preserving
//!   exact sub-block position when clear, stepping onto floor if mid-jump, scanning upward if enclosed,
//!   or spiraling locally if a bridge block was removed while offline).

use crate::island_store::SlotCoord;
use crate::wilds_world;
use crate::world_db::PlayerLastLocation;
use horizon_baf2_proto::{
    AdminLabZone, ISLAND_BUILD_MAX_Y, ISLAND_BUILD_MIN_Y, ISLAND_CELL_MAX_OFFSET,
    ISLAND_CELL_MIN_OFFSET, StaffRole,
};
use mod_api::{LevelRef, ServerHost};

/// Maximum age (seconds) to land in the previous Wilds biome after a 3-hour seed rotation.
pub const WILDS_ROTATED_BIOME_FALLBACK_MAX_AGE_SECS: i64 = 600;
/// Maximum age (seconds) to automatically resume a quarantined `/staff` or `Admin Lab` session.
pub const STAFF_SESSION_RESUME_MAX_AGE_SECS: i64 = 900;
/// Maximum server ticks (15 s @ 20 TPS) to hold a deferred restore before falling back safely.
pub const PENDING_RESTORE_TIMEOUT_TICKS: u64 = 300;
/// Safe Hub restoration bounds (`±160` XZ, `Y ∈ 40..=220`).
pub const HUB_MAX_ABS_XZ: f64 = 160.0;
pub const HUB_MIN_Y: f64 = 40.0;
pub const HUB_MAX_Y: f64 = 220.0;
/// Safe Admin Lab restoration bounds (`±2048` XZ, `Y ∈ 10..=250`).
pub const ADMIN_LAB_MAX_ABS_XZ: f64 = 2048.0;
pub const ADMIN_LAB_MIN_Y: f64 = 10.0;
pub const ADMIN_LAB_MAX_Y: f64 = 250.0;
/// Soft Wilds restoration border (inside the `±(WILDS_HALF_SIZE - 2)` soft nudge barrier).
pub const WILDS_SOFT_RESTORE_BORDER: f64 = (horizon_baf2_proto::WILDS_HALF_SIZE - 6) as f64;
/// Minimum positional delta squared (`0.5^2`) before a periodic checkpoint writes to SQLite.
const CHECKPOINT_MIN_DIST_SQ: f64 = 0.25;
/// Minimum rotation delta (degrees) before a periodic checkpoint writes to SQLite.
const CHECKPOINT_MIN_ROT_DEG: f32 = 5.0;

/// Deferred login restore queued when the target island or Wilds dimension is still opening/loading.
#[derive(Clone, Debug)]
pub enum PendingPlayerRestore {
    ActiveHome {
        island_id: String,
        slot: SlotCoord,
        target: [f64; 3],
        rot: [f32; 2],
        queued_tick: u64,
    },
    HomeIsland {
        island_id: String,
        rel_x: f64,
        y: f64,
        rel_z: f64,
        rot: [f32; 2],
        /// True when the island load job was already running without our target chunks prioritized,
        /// so we wait until `LoadJobPhase::Done` before placing the player on outer coordinates.
        wait_full_load: bool,
        was_staff_mode: bool,
    },
    Wilds {
        pos: [f64; 3],
        rot: [f32; 2],
        saved_seed: Option<i64>,
        biome: u8,
        updated_at: i64,
        was_staff_mode: bool,
        queued_tick: u64,
    },
}

/// Outcome of validating & adjusting a candidate spawn/restore position against live blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafePosResolution {
    pub pos: [f64; 3],
    pub adjusted: bool,
    pub fell_back: bool,
}

/// Sanitizes `[yaw, pitch]`, rejecting non-finite floats and clamping pitch to `[-90, 90]`.
pub fn sanitize_rot(rot: [f32; 2]) -> [f32; 2] {
    let yaw = if rot[0].is_finite() {
        rot[0].rem_euclid(360.0)
    } else {
        180.0
    };
    let pitch = if rot[1].is_finite() {
        rot[1].clamp(-90.0, 90.0)
    } else {
        10.0
    };
    [yaw, pitch]
}

/// Returns whether all three coordinates are finite numbers.
pub fn pos_is_finite(pos: [f64; 3]) -> bool {
    pos[0].is_finite() && pos[1].is_finite() && pos[2].is_finite()
}

/// Clamps anchor-relative `(dx, dz)` strictly inside a `184×184` island cell with a `0.5`-block
/// safety margin so a restored player never clips across an adjacent slot boundary.
pub fn clamp_island_rel_xz(rel_x: f64, rel_z: f64) -> [f64; 2] {
    let min_off = f64::from(ISLAND_CELL_MIN_OFFSET) + 0.5;
    let max_off = f64::from(ISLAND_CELL_MAX_OFFSET) - 0.5;
    let rx = if rel_x.is_finite() {
        rel_x.clamp(min_off, max_off)
    } else {
        0.5
    };
    let rz = if rel_z.is_finite() {
        rel_z.clamp(min_off, max_off)
    } else {
        4.5
    };
    [rx, rz]
}

/// Translates anchor-relative `(rel_x, y, rel_z)` onto `slot`'s current world coordinates.
pub fn island_world_pos_from_rel(slot: SlotCoord, rel_x: f64, y: f64, rel_z: f64) -> [f64; 3] {
    let [ax, _, az] = slot.anchor();
    let [rx, rz] = clamp_island_rel_xz(rel_x, rel_z);
    let sy = if y.is_finite() {
        y.clamp(f64::from(ISLAND_BUILD_MIN_Y), f64::from(ISLAND_BUILD_MAX_Y))
    } else {
        slot.spawn_pos()[1]
    };
    [f64::from(ax) + rx, sy, f64::from(az) + rz]
}

/// Returns whether a relative local `(dx, dz)` lies within the default central 3×3 spawn chunks
/// loaded before `spawn_ready = true` on `slot`.
pub fn rel_xz_in_center_spawn_chunks(slot: SlotCoord, rel_x: f64, rel_z: f64) -> bool {
    let [ax, _, az] = slot.anchor();
    let [rx, rz] = clamp_island_rel_xz(rel_x, rel_z);
    let center_cx = ax.div_euclid(16);
    let center_cz = az.div_euclid(16);
    let target_cx = (f64::from(ax) + rx).floor() as i32;
    let target_cz = (f64::from(az) + rz).floor() as i32;
    (target_cx.div_euclid(16) - center_cx).abs() <= 1
        && (target_cz.div_euclid(16) - center_cz).abs() <= 1
}

/// Clamps a Wilds coordinate within soft playable borders and safely above the deterministic surface.
pub fn clamp_wilds_pos(pos: [f64; 3], seed: i64) -> [f64; 3] {
    let x = if pos[0].is_finite() {
        pos[0].clamp(-WILDS_SOFT_RESTORE_BORDER, WILDS_SOFT_RESTORE_BORDER)
    } else {
        0.5
    };
    let z = if pos[2].is_finite() {
        pos[2].clamp(-WILDS_SOFT_RESTORE_BORDER, WILDS_SOFT_RESTORE_BORDER)
    } else {
        0.5
    };
    let surf = wilds_world::wilds_surface_height(x.floor() as i32, z.floor() as i32, seed);
    let min_y = f64::from(surf + 1);
    let y = if pos[1].is_finite() {
        pos[1].clamp(min_y, 240.0)
    } else {
        min_y
    };
    [x, y, z]
}

/// Clamps a Hub position within safe plaza bounds, returning `None` if wildly out of bounds.
pub fn sanitize_hub_pos(pos: [f64; 3]) -> Option<[f64; 3]> {
    if !pos_is_finite(pos) {
        return None;
    }
    if pos[0].abs() > HUB_MAX_ABS_XZ
        || pos[2].abs() > HUB_MAX_ABS_XZ
        || pos[1] < HUB_MIN_Y
        || pos[1] > HUB_MAX_Y
    {
        return None;
    }
    Some(pos)
}

/// Clamps an Admin Lab position inside valid Lab bounds, falling back to `zone.spawn_pos()`.
pub fn sanitize_admin_lab_pos(pos: [f64; 3], zone: AdminLabZone) -> [f64; 3] {
    if !pos_is_finite(pos)
        || pos[0].abs() > ADMIN_LAB_MAX_ABS_XZ
        || pos[2].abs() > ADMIN_LAB_MAX_ABS_XZ
        || pos[1] < ADMIN_LAB_MIN_Y
        || pos[1] > ADMIN_LAB_MAX_Y
    {
        return zone.spawn_pos();
    }
    pos
}

/// Exact fail-closed RBAC parity with `admin_handlers::handle_admin_lab_subcommand`:
/// - `Admin` may enter any Admin Lab zone.
/// - `Moderator` may only enter `Hub` and `QaShowroom`.
/// - `Player` may never auto-enter Admin Lab.
pub fn can_role_enter_lab_zone(role: StaffRole, zone: AdminLabZone) -> bool {
    if role.is_admin() {
        true
    } else if role.is_staff() {
        matches!(zone, AdminLabZone::Hub | AdminLabZone::QaShowroom)
    } else {
        false
    }
}

/// Returns whether a periodic checkpoint should be written to SQLite (skips idle players).
pub fn location_changed_meaningfully(prev: &PlayerLastLocation, next: &PlayerLastLocation) -> bool {
    if prev.dim_id != next.dim_id
        || prev.island_id != next.island_id
        || prev.was_staff_mode != next.was_staff_mode
        || prev.lab_zone != next.lab_zone
        || prev.wilds_seed != next.wilds_seed
    {
        return true;
    }
    let dx = next.pos[0] - prev.pos[0];
    let dy = next.pos[1] - prev.pos[1];
    let dz = next.pos[2] - prev.pos[2];
    if dx * dx + dy * dy + dz * dz >= CHECKPOINT_MIN_DIST_SQ {
        return true;
    }
    let dyaw = (next.rot[0] - prev.rot[0]).abs();
    let dpitch = (next.rot[1] - prev.rot[1]).abs();
    dyaw >= CHECKPOINT_MIN_ROT_DEG || dpitch >= CHECKPOINT_MIN_ROT_DEG
}

/// Do not move a player who has already walked away from the fallback spawn.
pub fn still_at_home_spawn(pos: [f64; 3], spawn: [f64; 3]) -> bool {
    pos.iter().zip(spawn).all(|(&x, y)| (x - y).abs() <= 0.25)
}

#[test]
fn active_home_restore_stops_after_player_movement() {
    let origin = [0.5, 65.0, 4.5];
    assert!(still_at_home_spawn(origin, origin));
    assert!(still_at_home_spawn([0.49, 65.0, 4.5], origin));
    assert!(!still_at_home_spawn([0.5, 65.0, 4.8], origin));
    assert!(!still_at_home_spawn([0.5, 66.0, 4.5], origin));
    assert!(!still_at_home_spawn([f64::NAN, 65.0, 4.5], origin));
}

/// Returns whether `block_id` can harm or trap a player if spawned inside or directly atop it.
pub fn is_hazardous_block(block_id: &str) -> bool {
    let name = block_id
        .split_once(':')
        .map_or(block_id, |(_, n)| n)
        .split('[')
        .next()
        .unwrap_or(block_id);
    matches!(
        name,
        "lava"
            | "flowing_lava"
            | "fire"
            | "soul_fire"
            | "campfire"
            | "soul_campfire"
            | "magma_block"
            | "cactus"
            | "wither_rose"
            | "sweet_berry_bush"
            | "powder_snow"
    )
}

/// Returns whether `block_id` has no full-body suffocation hitbox (player feet/head can occupy it).
/// Note: Minefactory conveyor belts (`baf2:*_belt`) are solid floor blocks, NOT passable air.
pub fn is_passable_block(block_id: &str) -> bool {
    if is_hazardous_block(block_id) {
        return false;
    }
    let (ns, raw) = block_id.split_once(':').unwrap_or(("minecraft", block_id));
    let name = raw.split('[').next().unwrap_or(raw);
    if ns != "minecraft" {
        return false;
    }
    if matches!(
        name,
        "air"
            | "cave_air"
            | "void_air"
            | "water"
            | "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "vine"
            | "glow_lichen"
            | "snow"
            | "lever"
            | "redstone_wire"
            | "repeater"
            | "comparator"
            | "torch"
            | "wall_torch"
            | "soul_torch"
            | "soul_wall_torch"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "rail"
            | "powered_rail"
            | "detector_rail"
            | "activator_rail"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "sugar_cane"
            | "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "sunflower"
            | "lilac"
            | "rose_bush"
            | "peony"
            | "brown_mushroom"
            | "red_mushroom"
            | "crimson_fungus"
            | "warped_fungus"
            | "ladder"
            | "scaffolding"
            | "tripwire"
            | "tripwire_hook"
            | "string"
    ) {
        return true;
    }
    name.ends_with("_tulip")
        || name.ends_with("_sapling")
        || name.ends_with("_carpet")
        || name.ends_with("_button")
        || name.ends_with("_pressure_plate")
        || name.ends_with("_sign")
        || name.ends_with("_banner")
}

/// Returns whether `block_id` provides safe, non-hazardous solid footing to stand on.
pub fn is_safe_floor_block(block_id: &str) -> bool {
    !is_passable_block(block_id) && !is_hazardous_block(block_id)
}

/// Validates and adjusts `target` against block data from `block_at` to prevent suffocation,
/// void drops, and hazardous spawns while preserving exact fractional coordinates when safe.
#[allow(clippy::too_many_arguments)]
pub fn find_safe_standing_pos_with<F>(
    target: [f64; 3],
    fallback: [f64; 3],
    min_y: i32,
    max_y: i32,
    xz_bounds: Option<(i32, i32, i32, i32)>,
    allow_midair: bool,
    allow_unloaded_passthrough: bool,
    mut block_at: F,
) -> SafePosResolution
where
    F: FnMut([i32; 3]) -> Option<String>,
{
    if !pos_is_finite(target) {
        return SafePosResolution {
            pos: fallback,
            adjusted: true,
            fell_back: true,
        };
    }

    let in_xz = |x: i32, z: i32| -> bool {
        match xz_bounds {
            Some((min_x, max_x, min_z, max_z)) => {
                x >= min_x && x <= max_x && z >= min_z && z <= max_z
            }
            None => true,
        }
    };

    let bx = target[0].floor() as i32;
    let by = (target[1].floor() as i32).clamp(min_y, max_y.saturating_sub(1));
    let bz = target[2].floor() as i32;

    // If the target chunk is not loaded in memory: pass through untouched for deterministic worlds
    // (like The Wilds) or fall back safely for dynamic island slots.
    let Some(feet_id) = block_at([bx, by, bz]) else {
        return if allow_unloaded_passthrough {
            SafePosResolution {
                pos: target,
                adjusted: false,
                fell_back: false,
            }
        } else {
            SafePosResolution {
                pos: fallback,
                adjusted: true,
                fell_back: true,
            }
        };
    };
    let head_id = block_at([bx, by + 1, bz]).unwrap_or_else(|| "minecraft:air".to_owned());

    let column_clear = |b_at: &mut F, x: i32, y: i32, z: i32| -> bool {
        if y < min_y || y >= max_y || !in_xz(x, z) {
            return false;
        }
        let f = b_at([x, y, z]);
        let h = b_at([x, y + 1, z]);
        matches!((f.as_deref(), h.as_deref()), (Some(fid), Some(hid)) if is_passable_block(fid) && is_passable_block(hid))
    };

    let floor_safe = |b_at: &mut F, x: i32, y: i32, z: i32| -> bool {
        b_at([x, y - 1, z])
            .as_deref()
            .is_some_and(is_safe_floor_block)
    };

    // 1. Mid-air flying restore (e.g. active `/staff` or `Admin Lab` flight): only ensure feet+head are clear.
    if allow_midair {
        if is_passable_block(&feet_id) && is_passable_block(&head_id) {
            return SafePosResolution {
                pos: target,
                adjusted: false,
                fell_back: false,
            };
        }
        for dy in 1..=6 {
            let cy = by + dy;
            if column_clear(&mut block_at, bx, cy, bz) {
                return SafePosResolution {
                    pos: [f64::from(bx) + 0.5, f64::from(cy), f64::from(bz) + 0.5],
                    adjusted: true,
                    fell_back: false,
                };
            }
        }
        return SafePosResolution {
            pos: fallback,
            adjusted: true,
            fell_back: true,
        };
    }

    // 2. Fast path: exact spot is clear AND directly atop solid safe floor (zero sub-block jitter!).
    if is_passable_block(&feet_id) && is_passable_block(&head_id) {
        if floor_safe(&mut block_at, bx, by, bz) {
            return SafePosResolution {
                pos: target,
                adjusted: false,
                fell_back: false,
            };
        }
        // 2b. Disconnected mid-jump or atop a stair/slab: gently snap onto safe floor up to 4 blocks below.
        for drop_dy in 1..=4 {
            let cy = by - drop_dy;
            if cy < min_y {
                break;
            }
            if !block_at([bx, cy, bz])
                .as_deref()
                .is_some_and(is_passable_block)
            {
                break;
            }
            if floor_safe(&mut block_at, bx, cy, bz) {
                return SafePosResolution {
                    pos: [target[0], f64::from(cy), target[2]],
                    adjusted: true,
                    fell_back: false,
                };
            }
        }
    }

    // 3. Anti-suffocation: block/machine was placed where player stood -> scan upward `1..=6` blocks.
    for up_dy in 1..=6 {
        let cy = by + up_dy;
        if column_clear(&mut block_at, bx, cy, bz) && floor_safe(&mut block_at, bx, cy, bz) {
            return SafePosResolution {
                pos: [f64::from(bx) + 0.5, f64::from(cy), f64::from(bz) + 0.5],
                adjusted: true,
                fell_back: false,
            };
        }
    }

    // 4. Anti-void / broken bridge: search nearby spiral `r = 1..=3` strictly within bounds.
    let dy_order = [0, 1, -1, 2, -2, 3, 4];
    for radius in 1..=3_i32 {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx.abs() != radius && dz.abs() != radius {
                    continue;
                }
                let cx = bx + dx;
                let cz = bz + dz;
                if !in_xz(cx, cz) {
                    continue;
                }
                for &dy in &dy_order {
                    let cy = by + dy;
                    if column_clear(&mut block_at, cx, cy, cz)
                        && floor_safe(&mut block_at, cx, cy, cz)
                    {
                        return SafePosResolution {
                            pos: [f64::from(cx) + 0.5, f64::from(cy), f64::from(cz) + 0.5],
                            adjusted: true,
                            fell_back: false,
                        };
                    }
                }
            }
        }
    }

    // 5. Nothing safe nearby (e.g. entire bridge demolished while offline) -> guaranteed safe fallback.
    SafePosResolution {
        pos: fallback,
        adjusted: true,
        fell_back: true,
    }
}

/// Returns whether `pos` currently has a solid, non-hazardous floor block directly beneath the
/// player's feet (`y - 1`), returning `true` if the chunk isn't loaded yet (fail-safe).
pub fn has_safe_floor_below(host: &dyn ServerHost, level: LevelRef, pos: [f64; 3]) -> bool {
    let bx = pos[0].floor() as i32;
    let by = pos[1].floor() as i32;
    let bz = pos[2].floor() as i32;
    match level.block(host, [bx, by - 1, bz]) {
        Some(k) => is_safe_floor_block(&k.id(host)),
        None => true,
    }
}

/// Live-world wrapper around [`find_safe_standing_pos_with`] querying `level.block(host, pos)`.
pub fn find_safe_standing_pos(
    host: &dyn ServerHost,
    level: LevelRef,
    target: [f64; 3],
    fallback: [f64; 3],
    min_y: i32,
    max_y: i32,
    xz_bounds: Option<(i32, i32, i32, i32)>,
    allow_midair: bool,
    allow_unloaded_passthrough: bool,
) -> SafePosResolution {
    find_safe_standing_pos_with(
        target,
        fallback,
        min_y,
        max_y,
        xz_bounds,
        allow_midair,
        allow_unloaded_passthrough,
        |p| level.block(host, p).map(|k| k.id(host)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn map_lookup<'a>(
        blocks: &'a HashMap<[i32; 3], &'static str>,
        default_block: Option<&'static str>,
    ) -> impl FnMut([i32; 3]) -> Option<String> + 'a {
        move |p| {
            blocks
                .get(&p)
                .copied()
                .or(default_block)
                .map(str::to_owned)
        }
    }

    #[test]
    fn exact_safe_position_preserves_subblock_coords() {
        let mut world = HashMap::new();
        world.insert([10, 64, -5], "minecraft:stone");
        let target = [10.37, 65.0, -4.18];
        let res = find_safe_standing_pos_with(
            target,
            [0.5, 65.5, 4.5],
            36,
            255,
            None,
            false,
            false,
            map_lookup(&world, Some("minecraft:air")),
        );
        assert_eq!(res.pos, target);
        assert!(!res.adjusted);
        assert!(!res.fell_back);
    }

    #[test]
    fn mid_jump_snaps_cleanly_to_floor_below() {
        let mut world = HashMap::new();
        world.insert([10, 64, -5], "baf2:conveyor_belt");
        let target = [10.4, 67.2, -4.6];
        let res = find_safe_standing_pos_with(
            target,
            [0.5, 65.5, 4.5],
            36,
            255,
            None,
            false,
            false,
            map_lookup(&world, Some("minecraft:air")),
        );
        assert_eq!(res.pos, [10.4, 65.0, -4.6]);
        assert!(res.adjusted);
        assert!(!res.fell_back);
    }

    #[test]
    fn suffocation_block_placed_offline_steps_upward() {
        let mut world = HashMap::new();
        world.insert([10, 64, -5], "minecraft:stone");
        world.insert([10, 65, -5], "baf2:smelter");
        world.insert([10, 66, -5], "baf2:storage_silo");
        let res = find_safe_standing_pos_with(
            [10.5, 65.0, -4.5],
            [0.5, 65.5, 4.5],
            36,
            255,
            None,
            false,
            false,
            map_lookup(&world, Some("minecraft:air")),
        );
        assert_eq!(res.pos, [10.5, 67.0, -4.5]);
        assert!(res.adjusted);
        assert!(!res.fell_back);
    }

    #[test]
    fn broken_bridge_finds_adjacent_safe_block_inside_slot_bounds() {
        let mut world = HashMap::new();
        // Original spot (90, 64, 0) was demolished; adjacent (89, 64, 0) still stands;
        // (92, 64, 0) is across neighbor slot boundary and must be ignored!
        world.insert([89, 64, 0], "minecraft:oak_planks");
        world.insert([92, 64, 0], "minecraft:stone");
        let slot = SlotCoord::new(0, 0);
        let res = find_safe_standing_pos_with(
            [90.5, 65.0, 0.5],
            slot.spawn_pos(),
            36,
            255,
            Some(slot.bounds_xz()),
            false,
            false,
            map_lookup(&world, Some("minecraft:air")),
        );
        assert_eq!(res.pos, [89.5, 65.0, 0.5]);
        assert!(res.adjusted);
        assert!(!res.fell_back);
    }

    #[test]
    fn pure_void_or_lava_falls_back_to_safe_spawn() {
        let mut world = HashMap::new();
        world.insert([10, 64, 10], "minecraft:lava");
        let fallback = [0.5, 65.5, 4.5];
        let res = find_safe_standing_pos_with(
            [10.5, 65.0, 10.5],
            fallback,
            36,
            255,
            None,
            false,
            false,
            map_lookup(&world, Some("minecraft:air")),
        );
        assert_eq!(res.pos, fallback);
        assert!(res.adjusted);
        assert!(res.fell_back);
    }

    #[test]
    fn flying_staff_restores_midair_without_dropping_to_floor() {
        let world = HashMap::new();
        let target = [20.2, 115.5, -18.8];
        let res = find_safe_standing_pos_with(
            target,
            [0.5, 65.5, 4.5],
            36,
            255,
            None,
            true,
            false,
            map_lookup(&world, Some("minecraft:air")),
        );
        assert_eq!(res.pos, target);
        assert!(!res.adjusted);
        assert!(!res.fell_back);
    }

    #[test]
    fn unloaded_chunk_passes_through_only_when_allowed() {
        let world = HashMap::new();
        let target = [300.5, 78.0, -400.5];
        let fallback = [0.5, 65.5, 4.5];
        let wilds_res = find_safe_standing_pos_with(
            target,
            fallback,
            1,
            255,
            None,
            false,
            true,
            map_lookup(&world, None),
        );
        assert_eq!(wilds_res.pos, target);
        assert!(!wilds_res.fell_back);

        let island_res = find_safe_standing_pos_with(
            target,
            fallback,
            36,
            255,
            None,
            false,
            false,
            map_lookup(&world, None),
        );
        assert_eq!(island_res.pos, fallback);
        assert!(island_res.fell_back);
    }

    #[test]
    fn dynamic_slot_relocation_translates_relative_offset_and_clamps_bounds() {
        let old_slot = SlotCoord::new(2, -1);
        let new_slot = SlotCoord::new(0, 0);
        let [old_ax, _, old_az] = old_slot.anchor();
        let rel_x = (f64::from(old_ax) + 42.75) - f64::from(old_ax);
        let rel_z = (f64::from(old_az) - 63.25) - f64::from(old_az);
        let restored = island_world_pos_from_rel(new_slot, rel_x, 71.5, rel_z);
        assert_eq!(restored, [42.75, 71.5, -63.25]);

        // Out-of-bounds offset clamps strictly inside the 184x184 cell
        let clamped = island_world_pos_from_rel(new_slot, 150.0, 20.0, -150.0);
        assert!(clamped[0] <= f64::from(ISLAND_CELL_MAX_OFFSET));
        assert!(clamped[2] >= f64::from(ISLAND_CELL_MIN_OFFSET));
        assert!(clamped[1] >= f64::from(ISLAND_BUILD_MIN_Y));
    }

    #[test]
    fn rbac_lab_zone_enforces_moderator_and_player_limits() {
        assert!(!can_role_enter_lab_zone(StaffRole::Player, AdminLabZone::Hub));
        assert!(can_role_enter_lab_zone(StaffRole::Moderator, AdminLabZone::Hub));
        assert!(can_role_enter_lab_zone(StaffRole::Moderator, AdminLabZone::QaShowroom));
        assert!(!can_role_enter_lab_zone(StaffRole::Moderator, AdminLabZone::Sandbox));
        assert!(!can_role_enter_lab_zone(StaffRole::Moderator, AdminLabZone::BugClone));
        assert!(can_role_enter_lab_zone(StaffRole::Admin, AdminLabZone::Sandbox));
        assert!(can_role_enter_lab_zone(StaffRole::Admin, AdminLabZone::BugClone));
    }

    #[test]
    fn sanitize_rot_handles_nan_and_pitch_bounds() {
        assert_eq!(sanitize_rot([f32::NAN, f32::INFINITY]), [180.0, 10.0]);
        assert_eq!(sanitize_rot([-90.0, 120.0]), [270.0, 90.0]);
        assert_eq!(sanitize_rot([45.0, -120.0]), [45.0, -90.0]);
    }

    #[test]
    fn wilds_clamp_stays_above_surface_and_inside_soft_border() {
        let seed = 42_i64;
        let clamped = clamp_wilds_pos([999.0, 5.0, -999.0], seed);
        assert_eq!(clamped[0], WILDS_SOFT_RESTORE_BORDER);
        assert_eq!(clamped[2], -WILDS_SOFT_RESTORE_BORDER);
        let surf = wilds_world::wilds_surface_height(
            clamped[0].floor() as i32,
            clamped[2].floor() as i32,
            seed,
        );
        assert!(clamped[1] >= f64::from(surf + 1));
    }
}
