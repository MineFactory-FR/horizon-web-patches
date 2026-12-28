//! Strict Cross-Slot Border Guard & Block Protection (`P0-15` / `P0-16`).
//!
//! Enforces that NO mechanism, conduit, belt, multiblock, AoE tool, piston, dispenser,
//! fluid flow, or item magnet can cross the flush `192×192` slot cell boundary (`+95 | +96`)
//! or mutate protected island/Hub/Wilds blocks (`homestead_core`, silos, deposits, reactors).

use crate::island_store::SlotCoord;
use crate::{native_slots, reactor, recipes};
use horizon_baf2_proto::{
    DIM_HUB, DIM_ISLANDS, DIM_WILDS_TRANSIT, ISLAND_BUILD_MAX_Y, ISLAND_BUILD_MIN_Y,
    is_wilds_dimension,
};

/// Returns `true` iff both world block positions belong to the exact same `192×192` island slot cell.
#[inline]
pub fn same_slot_xz(a: [i32; 3], b: [i32; 3]) -> bool {
    SlotCoord::from_world_xz(a[0], a[2]) == SlotCoord::from_world_xz(b[0], b[2])
}

/// Returns `true` iff a floating-point world entity position lies inside `slot`.
#[inline]
pub fn same_slot_f64(slot: SlotCoord, pos: [f64; 3]) -> bool {
    SlotCoord::from_world_xz(pos[0].floor() as i32, pos[2].floor() as i32) == slot
}

/// Returns `true` iff `pos` lies inside `slot` AND within legal island build height (`36..=255`).
#[inline]
pub fn pos_within_slot_and_y(slot: SlotCoord, pos: [i32; 3]) -> bool {
    slot.contains_xz(pos) && (ISLAND_BUILD_MIN_Y..=ISLAND_BUILD_MAX_Y).contains(&pos[1])
}

/// Returns `true` for critical blocks that MUST NEVER be pushed/destroyed by pistons,
/// blown up by explosions, overwritten by Deposit Seeds, or broken by AoE secondary hits.
pub fn is_protected_world_block(block_id: &str) -> bool {
    horizon_baf2_proto::is_core_monument_block(block_id)
        || matches!(
            block_id,
            "baf2:drop_pad"
                | "baf2:storage_silo"
                | "baf2:dense_silo"
                | "baf2:battery_cell"
                | "baf2:battery_core"
                | "baf2:collider"
                | "baf2:star_forge"
                | "baf2:forge_hopper"
                | "baf2:wireless_terminal"
                | "baf2:charge_vault"
                | "baf2:charging_pad"
                | "minecraft:bedrock"
                | "minecraft:end_portal_frame"
        )
        || recipes::is_deposit_block(block_id)
        || reactor::is_nuclear_block(block_id)
        || native_slots::slot_layout(block_id).is_some()
}

/// Evaluates whether a piston push/retract action violates Hub/Transit protection,
/// `192×192` cross-slot boundaries, build height bounds, or protected block immunity (`P0-15`).
pub fn piston_action_is_illegal<F>(
    dim_id: &str,
    piston_pos: [i32; 3],
    dir: [i32; 3],
    push: &[[i32; 3]],
    destroy: &[[i32; 3]],
    block_id_at: F,
) -> bool
where
    F: Fn([i32; 3]) -> Option<String>,
{
    if dim_id == DIM_HUB || dim_id == DIM_WILDS_TRANSIT {
        return true;
    }

    let head = [
        piston_pos[0].saturating_add(dir[0]),
        piston_pos[1].saturating_add(dir[1]),
        piston_pos[2].saturating_add(dir[2]),
    ];

    if dim_id == DIM_ISLANDS {
        let slot = SlotCoord::from_world_xz(piston_pos[0], piston_pos[2]);
        if !pos_within_slot_and_y(slot, head) {
            return true;
        }
        for &p in push {
            let dst = [
                p[0].saturating_add(dir[0]),
                p[1].saturating_add(dir[1]),
                p[2].saturating_add(dir[2]),
            ];
            if !pos_within_slot_and_y(slot, p) || !pos_within_slot_and_y(slot, dst) {
                return true;
            }
            if block_id_at(p).is_some_and(|id| is_protected_world_block(&id)) {
                return true;
            }
        }
        for &d in destroy {
            if !pos_within_slot_and_y(slot, d) {
                return true;
            }
            if block_id_at(d).is_some_and(|id| is_protected_world_block(&id)) {
                return true;
            }
        }
        return false;
    }

    if is_wilds_dimension(dim_id) {
        for &p in push.iter().chain(destroy.iter()) {
            if block_id_at(p)
                .is_some_and(|id| id == "baf2:drop_pad" || recipes::is_deposit_block(&id))
            {
                return true;
            }
        }
    }

    false
}

/// Checks if placing a multi-block or directional vanilla block (`bed`, `door`, `hopper`,
/// `dispenser`, `dropper`, `piston`, `sticky_piston`) at `pos` with optional `facing`
/// would extend or point across the `192×192` slot cell border or build height limit (`P0-16`).
pub fn placement_crosses_slot_or_height(
    block_id: &str,
    pos: [i32; 3],
    facing: Option<&str>,
) -> bool {
    let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
    if !pos_within_slot_and_y(slot, pos) {
        return true;
    }

    // Tall 2-block-high blocks (doors, tall flowers/grass, pistons with head up)
    if (block_id.ends_with("_door")
        || matches!(
            block_id,
            "minecraft:tall_grass"
                | "minecraft:large_fern"
                | "minecraft:sunflower"
                | "minecraft:lilac"
                | "minecraft:rose_bush"
                | "minecraft:peony"
                | "minecraft:pitcher_plant"
        ))
        && !pos_within_slot_and_y(slot, [pos[0], pos[1] + 1, pos[2]])
    {
        return true;
    }

    let delta = facing.map(|f| match f {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "east" => [1, 0, 0],
        "west" => [-1, 0, 0],
        "up" => [0, 1, 0],
        "down" => [0, -1, 0],
        _ => [0, 0, 0],
    });

    // Beds occupy `pos` AND `pos + facing`!
    if block_id.ends_with("_bed")
        && let Some(d) = delta
    {
        let head = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
        if !pos_within_slot_and_y(slot, head) {
            return true;
        }
    }

    // Hoppers / dispensers / droppers / pistons pointing across a slot cell boundary
    if matches!(
        block_id,
        "minecraft:hopper"
            | "minecraft:dispenser"
            | "minecraft:dropper"
            | "minecraft:piston"
            | "minecraft:sticky_piston"
    ) && let Some(d) = delta
    {
        let target = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
        if !pos_within_slot_and_y(slot, target) {
            return true;
        }
    }

    false
}

/// Converts a Horizon `Direction` into a unit `[dx, dy, dz]` block delta.
#[inline]
pub fn direction_delta(dir: mod_api::Direction) -> [i32; 3] {
    match dir {
        mod_api::Direction::Down => [0, -1, 0],
        mod_api::Direction::Up => [0, 1, 0],
        mod_api::Direction::North => [0, 0, -1],
        mod_api::Direction::South => [0, 0, 1],
        mod_api::Direction::West => [-1, 0, 0],
        mod_api::Direction::East => [1, 0, 0],
    }
}

/// Converts a Horizon `LevelDimension` enum to its canonical dimension ID string.
pub fn level_dimension_id(dim: &mod_api::LevelDimension) -> String {
    match dim {
        mod_api::LevelDimension::Overworld => "minecraft:overworld".to_owned(),
        mod_api::LevelDimension::Nether => "minecraft:the_nether".to_owned(),
        mod_api::LevelDimension::End => "minecraft:the_end".to_owned(),
        mod_api::LevelDimension::Custom(key) => key.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flush_boundary_95_96_is_strictly_separated() {
        assert!(same_slot_xz([95, 65, 0], [-96, 65, 0]));
        assert!(!same_slot_xz([95, 65, 0], [96, 65, 0]));
        assert!(!same_slot_xz([0, 65, 95], [0, 65, 96]));
        assert!(!same_slot_xz([-96, 65, 0], [-97, 65, 0]));
        let s0 = SlotCoord::new(0, 0);
        assert!(pos_within_slot_and_y(s0, [95, 255, 95]));
        assert!(!pos_within_slot_and_y(s0, [95, 256, 95]));
        assert!(!pos_within_slot_and_y(s0, [95, 35, 95]));
        assert!(!pos_within_slot_and_y(s0, [96, 65, 0]));
    }

    #[test]
    fn piston_guard_blocks_cross_border_hub_and_protected_blocks() {
        // Cross-slot push from x=95 -> x=96 blocked
        assert!(piston_action_is_illegal(
            DIM_ISLANDS,
            [94, 65, 0],
            [1, 0, 0],
            &[[95, 65, 0]],
            &[],
            |_| Some("minecraft:stone".into()),
        ));
        // Pushing Homestead Core or any of its monument blocks inside same slot blocked
        for core_blk in [
            "baf2:homestead_core",
            "baf2:core_plinth",
            "baf2:core_pylon",
            "baf2:core_spire",
        ] {
            assert!(piston_action_is_illegal(
                DIM_ISLANDS,
                [1, 65, 0],
                [-1, 0, 0],
                &[[0, 65, 0]],
                &[],
                |_| Some(core_blk.into()),
            ));
        }
        // Normal stone push inside same slot allowed
        assert!(!piston_action_is_illegal(
            DIM_ISLANDS,
            [10, 65, 10],
            [1, 0, 0],
            &[[11, 65, 10]],
            &[],
            |_| Some("minecraft:stone".into()),
        ));
        // Hub always blocked
        assert!(piston_action_is_illegal(
            DIM_HUB,
            [10, 65, 10],
            [1, 0, 0],
            &[[11, 65, 10]],
            &[],
            |_| Some("minecraft:stone".into()),
        ));
    }

    #[test]
    fn multiblock_placement_blocked_at_border_and_ceiling() {
        assert!(placement_crosses_slot_or_height(
            "minecraft:red_bed",
            [95, 65, 0],
            Some("east")
        ));
        assert!(!placement_crosses_slot_or_height(
            "minecraft:red_bed",
            [95, 65, 0],
            Some("west")
        ));
        assert!(placement_crosses_slot_or_height(
            "minecraft:hopper",
            [95, 65, 0],
            Some("east")
        ));
        assert!(placement_crosses_slot_or_height(
            "minecraft:oak_door",
            [0, 255, 0],
            Some("north")
        ));
    }
}
