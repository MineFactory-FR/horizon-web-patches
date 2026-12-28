//! Centralized `UiAction` Authorization, Fairness Queueing, Rate-Limiting & Progression Caps (`P0-11`, `P0-14`, `P0-19`).

use horizon_baf2_proto::UiAction;
use std::collections::{HashMap, VecDeque};

/// Global cap on queued client `UiAction` packets processed per server tick.
pub const MAX_TOTAL_QUEUED_ACTIONS: usize = 512;
/// Per-player cap so a single flooding client can NEVER starve other players' `UiAction` packets (`P0-11`).
pub const MAX_QUEUED_ACTIONS_PER_PLAYER: usize = 32;

/// Maximum Euclidean squared distance (8.5 blocks) for standard single-block UI actions.
pub const UI_INTERACT_MAX_DIST_SQ: f64 = 8.5 * 8.5;
/// Maximum Euclidean squared distance (18.0 blocks) for multiblock reactor/battery anchors (`min_pos` can be up to 12 blocks away).
pub const MULTIBLOCK_UI_MAX_DIST_SQ: f64 = 18.0 * 18.0;
/// Maximum Euclidean squared distance (14.0 blocks) for `baf2:arc_caster` block harvesting (`P0-14`).
pub const ARC_CASTER_MAX_DIST_SQ: f64 = 14.0 * 14.0;
/// Maximum items withdrawable in a single `TerminalTake` request (`36 * 64` = full inventory).
pub const MAX_TERMINAL_TAKE_AMOUNT: u32 = 2304;

/// Minimum ticks between `RequestPatchNotes` JSON payload serializations per player (1.0 s).
pub const PATCH_NOTES_COOLDOWN_TICKS: u64 = 20;
/// Minimum ticks between SQLite preference writes (`SetAutoStep` / `SetDynamicRenderDistance` / `ToggleQuestGuide`).
pub const PREF_WRITE_COOLDOWN_TICKS: u64 = 10;
/// Minimum ticks between `baf2:arc_caster` casts per player (0.3 s).
pub const ARC_CASTER_COOLDOWN_TICKS: u64 = 6;

/// Enqueues a client `UiAction` with global + per-player fairness caps and `HoverPos` coalescing.
pub fn enqueue_ui_action(
    queue: &mut VecDeque<(u128, UiAction)>,
    uuid: u128,
    action: UiAction,
) -> bool {
    if matches!(action, UiAction::HoverPos { .. })
        && let Some((_, existing)) = queue
            .iter_mut()
            .rev()
            .find(|(u, a)| *u == uuid && matches!(a, UiAction::HoverPos { .. }))
    {
        *existing = action;
        return true;
    }
    if queue.len() >= MAX_TOTAL_QUEUED_ACTIONS {
        return false;
    }
    let player_count = queue.iter().filter(|(u, _)| *u == uuid).count();
    if player_count >= MAX_QUEUED_ACTIONS_PER_PLAYER {
        return false;
    }
    queue.push_back((uuid, action));
    true
}

/// Per-player server-side rate-limit state (cleaned on `player_logged_out`).
#[derive(Default)]
pub struct PlayerSecurityState {
    last_patch_notes_tick: HashMap<u128, u64>,
    last_pref_write_tick: HashMap<u128, u64>,
    last_arc_caster_tick: HashMap<u128, u64>,
}

impl PlayerSecurityState {
    pub fn allow_patch_notes(&mut self, uuid: u128, tick: u64) -> bool {
        check_cooldown(&mut self.last_patch_notes_tick, uuid, tick, PATCH_NOTES_COOLDOWN_TICKS)
    }

    pub fn allow_pref_write(&mut self, uuid: u128, tick: u64) -> bool {
        check_cooldown(&mut self.last_pref_write_tick, uuid, tick, PREF_WRITE_COOLDOWN_TICKS)
    }

    pub fn allow_arc_caster(&mut self, uuid: u128, tick: u64) -> bool {
        check_cooldown(&mut self.last_arc_caster_tick, uuid, tick, ARC_CASTER_COOLDOWN_TICKS)
    }

    pub fn clear_player(&mut self, uuid: u128) {
        self.last_patch_notes_tick.remove(&uuid);
        self.last_pref_write_tick.remove(&uuid);
        self.last_arc_caster_tick.remove(&uuid);
    }
}

fn check_cooldown(map: &mut HashMap<u128, u64>, uuid: u128, tick: u64, cooldown: u64) -> bool {
    if let Some(&prev) = map.get(&uuid)
        && tick.saturating_sub(prev) < cooldown
    {
        return false;
    }
    map.insert(uuid, tick);
    true
}

/// Returns `true` iff `player_pos` (eye/feet) is within `max_dist_sq` of block center `pos`.
#[inline]
pub fn pos_within_dist(player_pos: [f64; 3], block_pos: [i32; 3], max_dist_sq: f64) -> bool {
    let dx = player_pos[0] - (block_pos[0] as f64 + 0.5);
    let dy = (player_pos[1] + 1.0) - (block_pos[1] as f64 + 0.5);
    let dz = player_pos[2] - (block_pos[2] as f64 + 0.5);
    dx * dx + dy * dy + dz * dz <= max_dist_sq
}

/// Validates that `item_id` is a legitimate plant target for `baf2:synthesizer` (`P0-06`: SSOT).
pub fn is_valid_synth_plant(item_id: &str) -> bool {
    horizon_baf2_proto::SYNTHESIZER_PLANTS.contains(&item_id)
}

/// Cap category for `baf2:*` tracked blocks against `CoreTierSpec::{max_belts, max_storage, max_machines}` (`P0-19`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandBlockCapKind {
    Belt,
    Storage,
    Machine,
}

/// Returns `true` for tracked blocks counted under `max_storage` (matching `count_storage_for_slot`).
pub fn is_storage_cap_block(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:storage_silo"
            | "baf2:dense_silo"
            | "baf2:solar_panel"
            | "baf2:charge_vault"
            | "baf2:charging_pad"
            | "baf2:forge_hopper"
            | "baf2:fluid_tank"
            | "baf2:fluid_pipe"
            | "baf2:collider"
            | "baf2:laser"
            | "baf2:wireless_terminal"
    )
}

/// Classifies a tracked `baf2:*` block into its tier cap bucket, returning `None` for exempt structural blocks.
pub fn block_cap_kind(block_id: &str) -> Option<IslandBlockCapKind> {
    if !crate::is_tracked_machine(block_id) {
        return None;
    }
    if horizon_baf2_proto::is_core_monument_block(block_id)
        || matches!(
            block_id,
            "baf2:drop_pad"
                | "baf2:iron_trophy"
                | "baf2:gold_trophy"
                | "baf2:diamond_trophy"
                | "baf2:moonstone_trophy"
                | "baf2:nova_trophy"
        )
    {
        return None;
    }
    if crate::recipes::is_belt_block(block_id) {
        Some(IslandBlockCapKind::Belt)
    } else if is_storage_cap_block(block_id) {
        Some(IslandBlockCapKind::Storage)
    } else {
        Some(IslandBlockCapKind::Machine)
    }
}

/// Returns `true` for public Hub blocks that may open a read-only UI ONLY inside `DIM_HUB` (`P0-13`).
pub fn is_hub_public_ui_block(dim_id: &str, block_id: &str) -> bool {
    dim_id == horizon_baf2_proto::DIM_HUB
        && (horizon_baf2_proto::is_core_monument_block(block_id)
            || matches!(
                block_id,
                "baf2:drop_pad" | "baf2:wireless_terminal" | "minecraft:crafting_table"
            ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_queue_enforces_per_player_fairness_and_coalesces_hover() {
        let mut q = VecDeque::new();
        // Flooding player A caps at 32
        for i in 0..50 {
            let ok = enqueue_ui_action(&mut q, 1, UiAction::RequestSync);
            assert_eq!(ok, i < MAX_QUEUED_ACTIONS_PER_PLAYER);
        }
        assert_eq!(q.len(), MAX_QUEUED_ACTIONS_PER_PLAYER);
        // Player B is NOT starved by player A
        assert!(enqueue_ui_action(&mut q, 2, UiAction::RequestSync));
        // HoverPos coalesces in place instead of consuming extra slots
        assert!(enqueue_ui_action(&mut q, 2, UiAction::HoverPos { pos: Some([1, 2, 3]) }));
        let len_before = q.len();
        assert!(enqueue_ui_action(&mut q, 2, UiAction::HoverPos { pos: Some([4, 5, 6]) }));
        assert_eq!(q.len(), len_before);
    }

    #[test]
    fn cooldowns_and_hub_public_blocks_are_enforced() {
        let mut sec = PlayerSecurityState::default();
        assert!(sec.allow_patch_notes(1, 100));
        assert!(!sec.allow_patch_notes(1, 110));
        assert!(sec.allow_patch_notes(1, 120));
        assert!(sec.allow_arc_caster(1, 100));
        assert!(!sec.allow_arc_caster(1, 105));
        assert!(sec.allow_arc_caster(1, 106));

        assert!(is_hub_public_ui_block(
            horizon_baf2_proto::DIM_HUB,
            "baf2:homestead_core"
        ));
        assert!(!is_hub_public_ui_block(
            horizon_baf2_proto::DIM_ISLANDS,
            "baf2:homestead_core"
        ));
        assert!(!is_hub_public_ui_block(
            horizon_baf2_proto::DIM_ISLANDS,
            "baf2:wireless_terminal"
        ));
    }

    #[test]
    fn distance_check_and_cap_classification_are_exact() {
        assert!(pos_within_dist([0.5, 65.0, 0.5], [5, 65, 0], UI_INTERACT_MAX_DIST_SQ));
        assert!(!pos_within_dist([0.5, 65.0, 0.5], [20, 65, 0], UI_INTERACT_MAX_DIST_SQ));
        assert_eq!(block_cap_kind("baf2:conveyor_belt"), Some(IslandBlockCapKind::Belt));
        assert_eq!(block_cap_kind("baf2:storage_silo"), Some(IslandBlockCapKind::Storage));
        assert_eq!(block_cap_kind("baf2:smelter"), Some(IslandBlockCapKind::Machine));
        assert_eq!(block_cap_kind("baf2:homestead_core"), None);
    }

    #[test]
    fn synth_plant_validator_matches_proto_ssot_one_to_one() {
        for &plant in horizon_baf2_proto::SYNTHESIZER_PLANTS {
            assert!(
                is_valid_synth_plant(plant),
                "SYNTHESIZER_PLANTS item {plant} must be accepted by is_valid_synth_plant (P0-06)"
            );
        }
        for bogus in [
            "baf2:biomass",
            "minecraft:diamond",
            "baf2:nova_matter",
            "minecraft:bedrock",
        ] {
            assert!(
                !is_valid_synth_plant(bogus),
                "{bogus} must be rejected by is_valid_synth_plant"
            );
        }
    }
}
