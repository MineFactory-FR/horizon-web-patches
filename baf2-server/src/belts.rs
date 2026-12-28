//! Conveyor transport at twenty steps per second (20 Hz, 1:1 with `teleport_duration = 1`).
//! Simulation is independent of visibility, uses continuous downstream-first rigid-body spacing
//! across tile seams (zero jam spring-snap, zero frozen curves, zero delayed loader spawns),
//! preserves overflow during transfers, and stops emitting packets at rest.

use crate::island_store::{SavedBeltItem, SlotCoord};
use horizon_baf2_proto::DIM_ISLANDS;
use mod_api::{
    Compound, EntityRef, Host, Identifier, ItemDisplayContext, ItemStack, LevelRef, ServerHost,
    Transformation,
};
use std::collections::{HashMap, HashSet};

/// Blocks a Conveyor Belt carries an item in one 1-tick step (20 Hz): 2 blocks a second.
/// A Fast Belt goes twice as fast (0.20/tick = 4 blk/s) and an Express Belt three times
/// (0.30/tick = 6 blk/s) — strictly `< MIN_SPACING` so even jammed Express lines visibly glide
/// mid-slot instead of teleporting onto the identical item ahead in a single step.
const BELT_STEP: f32 = 0.10;
/// Distance kept between two items, in blocks. With [`BELT_STEP`] at 20 Hz it sets exact line
/// throughput: 4 items/s on Conveyor, 8 items/s on Fast, 12 items/s on Express.
const MIN_SPACING: f32 = 0.50;
/// Small rounding tolerance when admitting an item onto a tile edge.
const SPACING_SLACK: f32 = 0.04;
/// Where an item enters a tile.
const ENTRY: f32 = 0.0;
/// Flush stop position against a blocked machine/chest face (`0.80 + 0.20` item half-width = `1.00`)
/// so logical and visual rest positions match 1:1 with zero elastic compression spring.
const EXIT_LIP: f32 = 0.80;
/// Threshold where an item crosses from one belt tile onto the next belt tile.
const SEAM_CROSS: f32 = 1.0;
const EPS: f32 = 1e-4;
/// Items a tile takes back when an island loads. A full tile holds 2, but islands saved with
/// tighter belts hold 3: none is lost.
const MAX_RESTORED_PER_BELT: usize = 3;
/// Maximum distance from the nearest player for item displays (blocks squared).
const ACTIVE_RADIUS_SQ: f64 = 56.0 * 56.0;
/// Entity tag placed on every belt `minecraft:item_display` for deterministic cleanup.
pub const BELT_DISPLAY_TAG: &str = "baf2_belt_item";

#[derive(Clone, Debug)]
pub struct BeltSlotItem {
    pub item_id: String,
    pub progress: f32,
    pub display_id: Option<u32>,
    // Transient only. Keep the last target so stationary queues send no teleport packets.
    last_pose: Option<([f64; 3], f32)>,
    /// True only when halted against a genuinely blocked exit (for accurate WAILA readout).
    blocked: bool,
    pub entry_facing: Option<String>,
    pub last_facing: String,
    pub age: u32,
}

#[derive(Default)]
pub struct BeltNetwork {
    /// Belt tile position -> items sorted by `progress` descending (front-most item first).
    pub lanes: HashMap<[i32; 3], Vec<BeltSlotItem>>,
    /// Alternates tie-breaking order on 2-to-1 belt merges so neither branch starves.
    merge_phase: bool,
}

pub enum BeltHandoff {
    Absorbed,
    Blocked,
}

/// Callbacks provided by the world tick loop to handle machine deliveries and splitter/gate routing
/// inside the single downstream-first belt pass (eliminating 1-tick lag and squish behind blocked gates).
pub trait BeltStepOps {
    fn deliver(
        &mut self,
        host: &mut dyn ServerHost,
        pos: [i32; 3],
        dst_id: &str,
        facing: &str,
        item_id: &str,
    ) -> BeltHandoff;

    fn gate_dirs(
        &self,
        _pos: [i32; 3],
        _block_id: &str,
        _facing: &str,
        _item_id: &str,
    ) -> Vec<&'static str> {
        Vec::new()
    }

    fn on_splitter_routed(&mut self, _pos: [i32; 3]) {}
}

impl<F> BeltStepOps for F
where
    F: FnMut(&mut dyn ServerHost, [i32; 3], &str, &str, &str) -> BeltHandoff,
{
    fn deliver(
        &mut self,
        host: &mut dyn ServerHost,
        pos: [i32; 3],
        dst_id: &str,
        facing: &str,
        item_id: &str,
    ) -> BeltHandoff {
        (self)(host, pos, dst_id, facing, item_id)
    }
}

/// Lanes persist item IDs only, so a component-bearing stack must stay at its source.
pub(crate) fn can_transport(stack: &ItemStack) -> bool {
    !stack.is_damaged() && stack.components().is_none()
}

impl BeltNetwork {
    /// Puts `item_id` on the entry edge of a belt tile (a machine's output, an item dropped or
    /// placed by hand), if the last item on it is far enough.
    pub fn try_insert(
        &mut self,
        _host: &mut dyn ServerHost,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
    ) -> bool {
        self.insert_after(pos, item_id, facing, || true)
    }

    /// Same as [`try_insert`](Self::try_insert) for a Belt Loader, which may put two items on a
    /// tile in one step: it fills the belt up to half a tile in.
    pub fn try_insert_packed(
        &mut self,
        _host: &mut dyn ServerHost,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
    ) -> bool {
        self.try_insert_within(pos, item_id, facing, ENTRY + MIN_SPACING, || true)
    }

    /// Only charge the world entity once there is room on this lane. No display is
    /// allocated on rejection and an empty reservation never changes the topology.
    pub(crate) fn insert_after(
        &mut self,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
        debit: impl FnOnce() -> bool,
    ) -> bool {
        self.try_insert_within(pos, item_id, facing, ENTRY + BELT_STEP * 1.5, debit)
    }

    /// Inserts right behind the last item of the tile, no further than `reach`. An empty tile
    /// takes the item at its entry edge, or at `reach` when a second one can follow in the same step.
    fn try_insert_within(
        &mut self,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
        reach: f32,
        debit: impl FnOnce() -> bool,
    ) -> bool {
        let current = self.lanes.get(&pos).map_or(&[][..], Vec::as_slice);
        let Some(p) = entry_progress(current, reach) else {
            return false;
        };
        if !debit() {
            return false;
        }
        let lane = self.lanes.entry(pos).or_default();
        lane.push(BeltSlotItem {
            item_id: item_id.to_owned(),
            progress: p,
            display_id: None,
            last_pose: None,
            blocked: false,
            entry_facing: None,
            last_facing: facing.to_owned(),
            age: 0,
        });
        true
    }

    /// One lane entry is one physical item, including non-stackable equipment.
    /// None means an empty tile. Some(0) means the first item could not be dropped.
    pub fn collect_tile(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player: mod_api::PlayerRef,
        pos: [i32; 3],
    ) -> Option<usize> {
        if self.lanes.get(&pos).is_none_or(Vec::is_empty) {
            return None;
        }
        let from = pos.map(|c| f64::from(c) + 0.5);
        let to = EntityRef::from(player).position(&*host).unwrap_or(from);
        let (dx, dz) = (to[0] - from[0], to[2] - from[2]);
        let far = dx.hypot(dz).max(0.01);
        let toward = [dx / far, dz / far];
        self.release_prefix(pos, |slot| {
            let Some(stack) = crate::make_stack(&*host, &slot.item_id, 1) else {
                return false;
            };
            let dropped = level.spawn_item_with_motion(
                host,
                from[0] + toward[0] * 0.3,
                from[1] + 0.2,
                from[2] + toward[1] * 0.3,
                stack,
                [toward[0] * 0.12, 0.18, toward[1] * 0.12],
                10,
            );
            let Ok(Some(entity)) = dropped else {
                return false;
            };
            entity.add_tag(host, crate::OFF_BELT_TAG);
            discard_display(host, slot.display_id);
            true
        })
    }

    /// Leave failed deliveries, their displays and the rest of the queue intact.
    fn release_prefix(&mut self, pos: [i32; 3], mut deliver: impl FnMut(&BeltSlotItem) -> bool) -> Option<usize> {
        let lane = self.lanes.get_mut(&pos)?;
        let count = lane.iter().take_while(|slot| deliver(slot)).count();
        lane.drain(..count);
        if lane.is_empty() {
            self.lanes.remove(&pos);
        }
        Some(count)
    }

    /// Removes and discards all `ItemDisplay` entities belonging to a broken belt tile,
    /// returning the item ids to give back to the player.
    pub fn clear_tile(&mut self, host: &mut dyn ServerHost, pos: [i32; 3]) -> Vec<String> {
        let Some(items) = self.lanes.remove(&pos) else {
            return Vec::new();
        };
        let mut recovered = Vec::with_capacity(items.len());
        for slot in items {
            discard_display(host, slot.display_id);
            recovered.push(slot.item_id);
        }
        recovered
    }

    /// Snapshots all belt items inside `slot` in relative local coordinates `[dx, y, dz]`,
    /// removes them from active lanes, and discards 100% of their `ItemDisplay` entities so
    /// zero phantom displays remain after an island unloads (`ADR-0010`).
    pub fn drain_slot_for_unload(
        &mut self,
        host: &mut dyn ServerHost,
        slot: SlotCoord,
    ) -> Vec<SavedBeltItem> {
        let positions: Vec<[i32; 3]> = self
            .lanes
            .keys()
            .copied()
            .filter(|&p| slot.contains_xz(p))
            .collect();
        let mut saved = Vec::new();
        for pos in positions {
            if let Some(items) = self.lanes.remove(&pos) {
                let local_pos = slot.world_to_local(pos);
                for item in items {
                    discard_display(host, item.display_id);
                    saved.push(SavedBeltItem {
                        local_pos,
                        item_id: item.item_id,
                        progress: item.progress,
                        entry_facing: item.entry_facing,
                        last_facing: item.last_facing,
                    });
                }
            }
        }
        saved
    }

    /// Reads all belt items currently inside `slot` in relative local coordinates without removing them
    /// (used for periodic crash-safe SQLite checkpoints while the island stays loaded).
    pub fn snapshot_slot_items(&self, slot: SlotCoord) -> Vec<SavedBeltItem> {
        let mut saved = Vec::new();
        for (&pos, items) in &self.lanes {
            if !slot.contains_xz(pos) {
                continue;
            }
            let local_pos = slot.world_to_local(pos);
            for item in items {
                saved.push(SavedBeltItem {
                    local_pos,
                    item_id: item.item_id.clone(),
                    progress: item.progress,
                    entry_facing: item.entry_facing.clone(),
                    last_facing: item.last_facing.clone(),
                });
            }
        }
        saved
    }

    /// Restores a previously saved belt item at its exact progress (`0.0..=0.99`) without
    /// clamping to `0.5` or dropping items #2/#3 on a densely packed tile (`P0-04`).
    pub fn insert_restored_item(
        &mut self,
        _host: &mut dyn ServerHost,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
        entry_facing: Option<String>,
        saved_progress: f32,
    ) -> bool {
        let lane = self.lanes.entry(pos).or_default();
        if lane.len() >= MAX_RESTORED_PER_BELT {
            return false;
        }
        let p = saved_progress.clamp(0.01, 0.99);
        lane.push(BeltSlotItem {
            item_id: item_id.to_owned(),
            progress: p,
            display_id: None,
            last_pose: None,
            blocked: false,
            entry_facing,
            last_facing: facing.to_owned(),
            age: 0,
        });
        lane.sort_by(|a, b| {
            b.progress
                .partial_cmp(&a.progress)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        true
    }

    /// Restores previously saved relative belt items onto `slot` losslessly.
    pub fn restore_slot_items(
        &mut self,
        host: &mut dyn ServerHost,
        slot: SlotCoord,
        items: &[SavedBeltItem],
    ) {
        for saved in items {
            let world_pos = slot.local_to_world(saved.local_pos);
            let _ = self.insert_restored_item(
                host,
                world_pos,
                &saved.item_id,
                &saved.last_facing,
                saved.entry_facing.clone(),
                saved.progress,
            );
        }
    }

    /// Destinations are preflighted while the runtime lock is held. Keep the
    /// exact lane, including queued progress, instead of re-admitting each item.
    pub fn relocate_tile(&mut self, host: &mut dyn ServerHost, src: [i32; 3], dst: [i32; 3]) {
        self.move_lane(src, dst, |id| discard_display(host, id));
    }

    fn move_lane(&mut self, src: [i32; 3], dst: [i32; 3], mut discard: impl FnMut(Option<u32>)) {
        if self.lanes.contains_key(&dst) {
            return;
        }
        let Some(mut items) = self.lanes.remove(&src) else {
            return;
        };
        for slot in &mut items {
            discard(slot.display_id.take());
            slot.last_pose = None;
        }
        self.lanes.insert(dst, items);
    }

    /// Clears stale curve tangents on `pos` when a player rotates a belt tile with a Wrench.
    pub fn clear_tile_entry_facing(&mut self, pos: [i32; 3]) {
        if let Some(lane) = self.lanes.get_mut(&pos) {
            for slot in lane {
                slot.entry_facing = None;
            }
        }
    }

    /// Picks up the front-most item from a belt tile (e.g. player right-click grab or Splitter/Gate routing).
    pub fn take_one(&mut self, host: &mut dyn ServerHost, pos: [i32; 3]) -> Option<String> {
        let lane = self.lanes.get_mut(&pos)?;
        if lane.is_empty() {
            return None;
        }
        let slot = lane.remove(0);
        discard_display(host, slot.display_id);
        Some(slot.item_id)
    }

    /// Transfers the front-most item from `src` onto a downstream belt `dst` preserving its
    /// existing `ItemDisplay` entity cleanly (used by Splitter & Sorting Gate).
    pub fn transfer_front_to_belt(
        &mut self,
        src: [i32; 3],
        dst: [i32; 3],
        src_facing: &str,
        dst_facing: &str,
    ) -> bool {
        if src == dst
            || !crate::border_guard::same_slot_xz(src, dst)
            || (src[1] == dst[1] && crate::opposite_facing(src_facing) == dst_facing)
        {
            return false;
        }
        let Some(raw_start_p) = self
            .lanes
            .get(&src)
            .and_then(|l| l.first())
            .map(carried_progress)
        else {
            return false;
        };
        // P2: Clamp `start_p` when an Express Belt overflows onto a partially-occupied belt so
        // items pack smoothly right behind the trailing item instead of stalling unnecessarily.
        let max_room_p = self.lanes.get(&dst).and_then(|lane| {
            lane.iter()
                .map(|s| s.progress)
                .reduce(f32::min)
                .map(|min_p| min_p - MIN_SPACING + SPACING_SLACK)
        });
        let start_p = match max_room_p {
            Some(cap) => {
                if cap < ENTRY - SPACING_SLACK {
                    return false;
                }
                raw_start_p.min(cap).max(ENTRY)
            }
            None => raw_start_p.max(ENTRY),
        };
        if !self.has_room_at(dst, start_p) {
            return false;
        }
        let Some(src_lane) = self.lanes.get_mut(&src) else {
            return false;
        };
        let mut item = src_lane.remove(0);
        item.progress = start_p;
        item.blocked = false;
        item.entry_facing = if src_facing != dst_facing {
            Some(src_facing.to_owned())
        } else {
            None
        };
        let dst_lane = self.lanes.entry(dst).or_default();
        dst_lane.push(item);
        sort_front_first(dst_lane);
        true
    }

    /// True when nothing on `dst` is too close to an item entering it at `start_p`.
    fn has_room_at(&self, dst: [i32; 3], start_p: f32) -> bool {
        self.lanes.get(&dst).is_none_or(|lane| {
            lane.len() < 2
                && lane
                    .iter()
                    .all(|s| s.progress >= start_p + MIN_SPACING - SPACING_SLACK)
        })
    }

    /// True when the front item of this tile is halted against a blocked exit.
    pub(crate) fn held_at_exit(&self, pos: [i32; 3]) -> bool {
        self.lanes
            .get(&pos)
            .and_then(|lane| lane.first())
            .is_some_and(|item| item.blocked)
    }

    /// The first item of a tile once it has reached the handoff lip (`EXIT_LIP`) for a machine,
    /// splitter, or sorting gate.
    pub fn front_at_exit(&self, pos: [i32; 3]) -> Option<String> {
        self.lanes
            .get(&pos)
            .and_then(|l| l.first())
            .filter(|front| front.progress >= EXIT_LIP - EPS)
            .map(|front| front.item_id.clone())
    }

    /// Keeps the items of a tile on it when nothing takes the first one.
    #[cfg(test)]
    pub fn hold_front(&mut self, pos: [i32; 3]) {
        if let Some(lane) = self.lanes.get_mut(&pos) {
            hold_lane(lane);
        }
    }

    /// Advances every active belt item smoothly at 20 Hz (1:1 with `teleport_duration = 1`).
    ///
    /// Uses a single topological downstream-first pass covering normal belts, terminal machines,
    /// splitters and sorting gates so:
    /// - Jammed lines advance in exact lockstep at true belt speed (zero elastic spring-snap).
    /// - Fast/Express belts backed up behind slower belts glide continuously at the bottleneck speed.
    /// - Splitters and sorting gates settle before their upstream feeder belts step (zero squish).
    /// - Every `ItemDisplay` is updated at most once per tick, and 0 packets are sent at rest.
    pub fn step<O, A>(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        tile_meta: &mut BeltTiles,
        is_slot_active: A,
        mut ops: O,
    ) where
        O: BeltStepOps,
        A: Fn(SlotCoord) -> bool,
    {
        if self.lanes.is_empty() {
            return;
        }

        enum TileKind {
            BeltToBelt {
                dst: [i32; 3],
                src_facing: String,
                dst_facing: String,
            },
            Gate {
                block_id: String,
                facing: String,
            },
            Terminal {
                facing: String,
                next_pos: [i32; 3],
                dst_id: String,
            },
        }

        let mut positions: Vec<[i32; 3]> = self.lanes.keys().copied().collect();
        positions.sort_unstable();
        if self.merge_phase {
            positions.reverse();
        }
        self.merge_phase = !self.merge_phase;

        let mut speeds: HashMap<[i32; 3], f32> = HashMap::with_capacity(positions.len());
        let mut kinds: HashMap<[i32; 3], TileKind> = HashMap::with_capacity(positions.len());
        let mut dag_outs: HashMap<[i32; 3], Vec<[i32; 3]>> = HashMap::with_capacity(positions.len());

        // === PHASE 1: Validate active tiles and build downstream dependency graph ===
        for pos in &positions {
            let pos = *pos;
            if !is_slot_active(SlotCoord::from_world_xz(pos[0], pos[2])) {
                continue;
            }
            let Some(block_key) = level.block(&*host, pos) else {
                continue;
            };
            let block_id = block_key.id(&*host);
            if !crate::recipes::is_belt_block(&block_id) {
                let recovered = self.clear_tile(host, pos);
                for iid in recovered {
                    if let Some(st) = crate::make_stack(&*host, &iid, 1) {
                        let _ = level.spawn_item(
                            host,
                            pos[0] as f64 + 0.5,
                            pos[1] as f64 + 0.35,
                            pos[2] as f64 + 0.5,
                            st,
                            0,
                        );
                    }
                }
                continue;
            }
            let facing = level
                .block_property(&*host, pos, "facing")
                .unwrap_or_else(|| "east".to_owned());
            let speed = tile_step_speed(&*host, level, pos, &block_id, &facing);
            tile_meta.insert(pos, (block_id.clone(), facing.clone()));
            speeds.insert(pos, speed);

            if matches!(block_id.as_str(), "baf2:splitter" | "baf2:sorting_gate") {
                let mut outs = Vec::with_capacity(3);
                for dir in [
                    crate::left_facing(&facing),
                    facing.as_str(),
                    crate::right_facing(&facing),
                ] {
                    let d = facing_delta(dir);
                    let target = [pos[0] + d[0], pos[1], pos[2] + d[2]];
                    if !crate::border_guard::same_slot_xz(pos, target) {
                        continue;
                    }
                    if let Some(k) = level.block(&*host, target)
                        && crate::recipes::is_belt_block(&k.id(&*host))
                    {
                        let tf = level
                            .block_property(&*host, target, "facing")
                            .unwrap_or_else(|| dir.to_owned());
                        if crate::opposite_facing(dir) != tf {
                            outs.push(target);
                        }
                    }
                }
                dag_outs.insert(pos, outs);
                kinds.insert(pos, TileKind::Gate { block_id, facing });
                continue;
            }

            let next_pos = next_belt_pos(&*host, level, pos, &block_id, &facing);
            let same_slot = crate::border_guard::same_slot_xz(pos, next_pos);
            let dst_id = if same_slot {
                level
                    .block(&*host, next_pos)
                    .map(|k| k.id(&*host))
                    .unwrap_or_default()
            } else {
                String::new()
            };

            if same_slot && crate::recipes::is_belt_block(&dst_id) {
                let dst_facing = level
                    .block_property(&*host, next_pos, "facing")
                    .unwrap_or_else(|| facing.clone());
                if pos != next_pos
                    && !(pos[1] == next_pos[1] && crate::opposite_facing(&facing) == dst_facing)
                {
                    tile_meta
                        .entry(next_pos)
                        .or_insert_with(|| (dst_id, dst_facing.clone()));
                    dag_outs.insert(pos, vec![next_pos]);
                    kinds.insert(
                        pos,
                        TileKind::BeltToBelt {
                            dst: next_pos,
                            src_facing: facing,
                            dst_facing,
                        },
                    );
                    continue;
                }
            }
            dag_outs.insert(pos, Vec::new());
            kinds.insert(
                pos,
                TileKind::Terminal {
                    facing,
                    next_pos,
                    dst_id,
                },
            );
        }

        // === PHASE 2: Topological downstream-first pass across all tiles, gates & terminals ===
        let order = downstream_first_dag(&positions, &dag_outs);
        for pos in order {
            let Some(kind) = kinds.remove(&pos) else {
                continue;
            };
            let speed = speeds.get(&pos).copied().unwrap_or(BELT_STEP);
            match kind {
                TileKind::Terminal {
                    facing,
                    next_pos,
                    dst_id,
                } => {
                    let mut pre = [0.0f32; 4];
                    let mut pre_len = 0usize;
                    if let Some(lane) = self.lanes.get_mut(&pos) {
                        sort_front_first(lane);
                        pre_len = lane.len().min(pre.len());
                        for (i, s) in lane.iter().take(pre_len).enumerate() {
                            pre[i] = s.progress;
                        }
                        advance_lane_capped(lane, speed, EXIT_LIP + speed);
                    }
                    if !crate::border_guard::same_slot_xz(pos, next_pos) || dst_id.is_empty() {
                        if self.front_at_exit(pos).is_some()
                            && let Some(lane) = self.lanes.get_mut(&pos)
                        {
                            clamp_lane_behind_floor(lane, EXIT_LIP, &pre[..pre_len], true);
                        }
                        continue;
                    }
                    let mut removed = 0usize;
                    while let Some(front_item_id) = self.front_at_exit(pos) {
                        match ops.deliver(host, next_pos, &dst_id, &facing, &front_item_id) {
                            BeltHandoff::Absorbed => {
                                if let Some(lane) = self.lanes.get_mut(&pos) {
                                    let out = lane.remove(0);
                                    discard_display(host, out.display_id);
                                    removed += 1;
                                }
                            }
                            BeltHandoff::Blocked => {
                                if let Some(lane) = self.lanes.get_mut(&pos) {
                                    let floor = &pre[removed.min(pre_len)..pre_len];
                                    clamp_lane_behind_floor(lane, EXIT_LIP, floor, true);
                                }
                                break;
                            }
                        }
                    }
                }
                TileKind::Gate { block_id, facing } => {
                    let mut pre = [0.0f32; 4];
                    let mut pre_len = 0usize;
                    if let Some(lane) = self.lanes.get_mut(&pos) {
                        sort_front_first(lane);
                        pre_len = lane.len().min(pre.len());
                        for (i, s) in lane.iter().take(pre_len).enumerate() {
                            pre[i] = s.progress;
                        }
                        advance_lane_capped(lane, speed, SEAM_CROSS + speed);
                    }
                    let is_splitter = block_id == "baf2:splitter";
                    let mut removed = 0usize;
                    while let Some((front_progress, item_id)) = self
                        .lanes
                        .get(&pos)
                        .and_then(|l| l.first())
                        .map(|f| (f.progress, f.item_id.clone()))
                    {
                        if front_progress < EXIT_LIP - EPS {
                            break;
                        }
                        let dirs = ops.gate_dirs(pos, &block_id, &facing, &item_id);
                        let mut did_move = false;
                        let mut any_belt_output = false;
                        let mut belt_hold_cap = EXIT_LIP;
                        for dir in dirs {
                            let d = facing_delta(dir);
                            let target = [pos[0] + d[0], pos[1], pos[2] + d[2]];
                            if !crate::border_guard::same_slot_xz(pos, target) {
                                continue;
                            }
                            let Some(k) = level.block(&*host, target) else {
                                continue;
                            };
                            let tid = k.id(&*host);
                            if crate::recipes::is_belt_block(&tid) {
                                let tf = level
                                    .block_property(&*host, target, "facing")
                                    .unwrap_or_else(|| dir.to_owned());
                                if crate::opposite_facing(dir) == tf {
                                    continue;
                                }
                                any_belt_output = true;
                                if let Some(dl) = self.lanes.get(&target)
                                    && !dl.is_empty()
                                {
                                    let tail = dl
                                        .iter()
                                        .map(|s| s.progress)
                                        .reduce(f32::min)
                                        .unwrap_or(1.0);
                                    let cap = (SEAM_CROSS + tail - MIN_SPACING)
                                        .clamp(ENTRY, SEAM_CROSS - 0.01);
                                    belt_hold_cap = belt_hold_cap.max(cap);
                                } else {
                                    belt_hold_cap = SEAM_CROSS - 0.01;
                                }
                                // Seamless belt-to-belt seam crossing at 1.0 -> 0.0 (zero jump/rollback).
                                if front_progress >= SEAM_CROSS - EPS
                                    && self.transfer_front_to_belt(pos, target, dir, &tf)
                                {
                                    did_move = true;
                                    removed += 1;
                                    break;
                                }
                            } else if front_progress >= EXIT_LIP - EPS {
                                match ops.deliver(host, target, &tid, dir, &item_id) {
                                    BeltHandoff::Absorbed => {
                                        let _ = self.take_one(host, pos);
                                        did_move = true;
                                        removed += 1;
                                        break;
                                    }
                                    BeltHandoff::Blocked => {}
                                }
                            }
                        }
                        if is_splitter && did_move {
                            ops.on_splitter_routed(pos);
                        }
                        if !did_move {
                            // If waiting to cross onto a belt between EXIT_LIP and SEAM_CROSS, keep gliding!
                            if any_belt_output && front_progress < SEAM_CROSS - EPS {
                                if let Some(lane) = self.lanes.get_mut(&pos) {
                                    let floor = &pre[removed.min(pre_len)..pre_len];
                                    clamp_lane_behind_floor(
                                        lane,
                                        belt_hold_cap.max(front_progress.min(SEAM_CROSS - 0.01)),
                                        floor,
                                        false,
                                    );
                                }
                                break;
                            }
                            let hold_cap = if any_belt_output { belt_hold_cap } else { EXIT_LIP };
                            if let Some(lane) = self.lanes.get_mut(&pos) {
                                let floor = &pre[removed.min(pre_len)..pre_len];
                                clamp_lane_behind_floor(lane, hold_cap, floor, true);
                            }
                            break;
                        }
                    }
                }
                TileKind::BeltToBelt {
                    dst,
                    src_facing,
                    dst_facing,
                } => {
                    self.step_coupled_pair(
                        |id| discard_display(host, id),
                        pos,
                        dst,
                        speed,
                        &src_facing,
                        &dst_facing,
                    );
                }
            }
        }
    }

    /// Advances `src` continuously behind `dst` (which has already been stepped this tick),
    /// seamlessly crossing the `1.0 -> 0.0` seam whenever `dst` has space, strictly preserving
    /// forward-only progress (zero rollback) and cleanly resetting displays on tunnel jumps.
    fn step_coupled_pair(
        &mut self,
        mut discard: impl FnMut(Option<u32>),
        src: [i32; 3],
        dst: [i32; 3],
        speed: f32,
        src_facing: &str,
        dst_facing: &str,
    ) {
        let is_tunnel_jump = (dst[0] - src[0]).abs() + (dst[2] - src[2]).abs() > 1;
        let (dst_len, dst_tail, dst_blocked) = match self.lanes.get(&dst) {
            Some(l) if !l.is_empty() => {
                let tail = l
                    .iter()
                    .map(|s| s.progress)
                    .reduce(f32::min)
                    .unwrap_or(1.0);
                let blk = l.first().is_some_and(|s| s.blocked);
                (l.len(), Some(tail), blk)
            }
            _ => (0, None, false),
        };

        let front_cap = match dst_tail {
            None => SEAM_CROSS + speed,
            Some(tail) if dst_len >= 2 => {
                // `dst` already holds 2 items: glide continuously right behind `tail` up to the seam.
                (SEAM_CROSS + tail - MIN_SPACING).clamp(ENTRY, SEAM_CROSS - 0.01)
            }
            Some(tail) => {
                // `dst` holds 1 item: cross seamlessly once `1.0 + tail - MIN_SPACING >= 1.0`.
                (SEAM_CROSS + tail - MIN_SPACING).max(ENTRY)
            }
        };

        let mut pre = [0.0f32; 4];
        let pre_len: usize;
        let moved_front = if let Some(lane) = self.lanes.get_mut(&src) {
            sort_front_first(lane);
            pre_len = lane.len().min(pre.len());
            for (i, s) in lane.iter().take(pre_len).enumerate() {
                pre[i] = s.progress;
            }
            let before = lane.first().map(|s| s.progress).unwrap_or(0.0);
            advance_lane_capped(lane, speed, front_cap);
            let after = lane.first().map(|s| s.progress).unwrap_or(0.0);
            (after - before).abs() > EPS
        } else {
            return;
        };

        // Cross the tile boundary seamlessly when front reached >= 1.0 and `dst` has room.
        let mut removed = 0usize;
        loop {
            let can_cross = self
                .lanes
                .get(&src)
                .and_then(|l| l.first())
                .is_some_and(|f| f.progress >= SEAM_CROSS - EPS);
            if !can_cross {
                break;
            }
            let (cur_dst_len, cur_dst_tail) = match self.lanes.get(&dst) {
                Some(l) if !l.is_empty() => (
                    l.len(),
                    Some(l.iter().map(|s| s.progress).reduce(f32::min).unwrap_or(1.0)),
                ),
                _ => (0, None),
            };
            if cur_dst_len >= 2 {
                if let Some(lane) = self.lanes.get_mut(&src) {
                    let cap = cur_dst_tail
                        .map_or(EXIT_LIP, |t| (SEAM_CROSS + t - MIN_SPACING).clamp(ENTRY, SEAM_CROSS - 0.01));
                    let floor = &pre[removed.min(pre_len)..pre_len];
                    clamp_lane_behind_floor(lane, cap, floor, dst_blocked && !moved_front);
                }
                break;
            }
            let raw_p = self
                .lanes
                .get(&src)
                .and_then(|l| l.first())
                .map_or(ENTRY, |f| (f.progress - SEAM_CROSS).max(ENTRY));
            let start_p = match cur_dst_tail {
                Some(tail) => {
                    let max_p = tail - MIN_SPACING;
                    if max_p < ENTRY - SPACING_SLACK {
                        if let Some(lane) = self.lanes.get_mut(&src) {
                            let cap = (SEAM_CROSS + tail - MIN_SPACING).clamp(ENTRY, SEAM_CROSS - 0.01);
                            let floor = &pre[removed.min(pre_len)..pre_len];
                            clamp_lane_behind_floor(lane, cap, floor, dst_blocked && !moved_front);
                        }
                        break;
                    }
                    raw_p.min(max_p.max(ENTRY)).max(ENTRY)
                }
                None => raw_p,
            };
            let Some(mut item) = self.lanes.get_mut(&src).map(|l| l.remove(0)) else {
                break;
            };
            removed += 1;
            if is_tunnel_jump {
                // Disappear cleanly into the tunnel mouth and spawn freshly at the far exit
                // instead of visually gliding through intermediate solid walls!
                discard(item.display_id.take());
                item.last_pose = None;
            }
            item.progress = start_p;
            item.blocked = false;
            item.entry_facing = if src_facing != dst_facing {
                Some(src_facing.to_owned())
            } else {
                None
            };
            let dst_lane = self.lanes.entry(dst).or_default();
            dst_lane.push(item);
            sort_front_first(dst_lane);
        }

        if let Some(lane) = self.lanes.get_mut(&src)
            && let Some(front) = lane.first_mut()
        {
            front.blocked = dst_blocked && !moved_front && dst_len >= 2;
        }
    }

    /// Finalize once per tick *after* splitters, sorting gates and loaders. Work is bounded
    /// by occupied tiles, never by the length of an empty line or the number of item pairs.
    pub fn sync_displays(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        players: &[[f64; 3]],
        tiles: BeltTiles,
        active: impl Fn(SlotCoord) -> bool,
    ) {
        self.sync_displays_in_dim(host, level, DIM_ISLANDS, players, tiles, active);
    }

    /// Dimension-aware display sync (shared by `DIM_ISLANDS` and isolated `DIM_ADMIN_LAB` Nef QA).
    pub fn sync_displays_in_dim(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        dim: &str,
        players: &[[f64; 3]],
        mut tiles: BeltTiles,
        active: impl Fn(SlotCoord) -> bool,
    ) {
        self.lanes.retain(|_, lane| !lane.is_empty());
        // A loader or a gate may have populated a previously empty tile.
        for &pos in self.lanes.keys() {
            if let std::collections::hash_map::Entry::Vacant(e) = tiles.entry(pos)
                && active(SlotCoord::from_world_xz(pos[0], pos[2]))
                && let Some(key) = level.block(&*host, pos)
                && let Some(dir) = level.block_property(&*host, pos, "facing")
            {
                e.insert((key.id(&*host), dir));
            }
        }
        for (&pos, (id, dir)) in &tiles {
            let Some(lane) = self.lanes.get_mut(&pos) else {
                continue;
            };
            let shape = lane_shape(lane, id, dir);
            let near = is_near_any_player(pos, players);
            for (slot, (progress, size)) in lane.iter_mut().zip(shape) {
                if !near {
                    if let Some(eid) = slot.display_id.take() {
                        discard_display(host, Some(eid));
                    }
                    slot.last_pose = None;
                    continue;
                }
                let pose = item_world_pos(pos, dir, slot.entry_facing.as_deref(), id, progress);
                let facing = slot
                    .entry_facing
                    .as_deref()
                    .filter(|_| progress < 0.5)
                    .unwrap_or(dir);
                if let Some(ent) = slot.display_id.and_then(|eid| host.entity(eid)) {
                    if slot.last_pose.map(|p| p.0) != Some(pose) {
                        ent.teleport_to(host, pose, None);
                    }
                    if (slot.last_facing != facing || slot.last_pose.map(|p| p.1) != Some(size))
                        && let Some(disp) = host.display(ent)
                    {
                        disp.set_transformation(host, flat_belt_transform(facing, size));
                    }
                } else {
                    slot.display_id =
                        spawn_belt_display(host, dim, &slot.item_id, pose, facing, size);
                }
                if slot.last_facing != facing {
                    slot.last_facing = facing.to_owned();
                }
                slot.last_pose = Some((pose, size));
            }
        }
    }
}

pub type BeltTiles = HashMap<[i32; 3], (String, String)>;

/// Visual `(progress, scale)` for the items on one tile.
/// Logical coordinates already enforce exact `0.50` rigid-body spacing across seams and flush
/// `0.80` stops against blocked faces, so straight items render 1:1 with zero elastic distortion
/// and curved items glide continuously along the 90° quarter-circle arc without freezing.
fn lane_shape(lane: &[BeltSlotItem], _id: &str, dir: &str) -> [(f32, f32); 3] {
    let curve = lane
        .iter()
        .any(|s| s.entry_facing.as_deref().is_some_and(|e| e != dir));
    if lane.len() >= 3 {
        let w = if curve { 0.15 } else { 0.28 };
        return [(0.83, w), (0.5, w), (0.17, w)];
    }
    let mut result = [(0., 0.); 3];
    if curve {
        if lane.len() == 2 {
            // Exact 1:1 continuous arc motion (quarter-circle chord at Δp = 0.50 has
            // Chebyshev clearance >= 0.2706 > 0.26 at every angle from 0.00 to 0.995).
            let p0 = lane[0].progress.clamp(MIN_SPACING, 0.995);
            let p1 = lane[1].progress.clamp(0.0, (p0 - MIN_SPACING).max(0.0));
            return [(p0, 0.26), (p1, 0.26), (0., 0.)];
        }
        if let Some(first) = lane.first() {
            result[0] = (first.progress.clamp(0.0, 0.995), 0.28);
        }
        return result;
    }
    for (i, s) in lane.iter().enumerate() {
        result[i] = (s.progress.clamp(0.0, 0.995), 0.40);
    }
    result
}

/// Puts the item closest to the end of the tile first.
fn sort_front_first(lane: &mut [BeltSlotItem]) {
    lane.sort_by(|a, b| {
        b.progress
            .partial_cmp(&a.progress)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// Moves the items of one tile (front first) by `speed`, up to `front_cap`, each kept
/// [`MIN_SPACING`] behind the one ahead. An item never moves backward.
fn advance_lane_capped(lane: &mut [BeltSlotItem], speed: f32, front_cap: f32) {
    let mut ahead: Option<f32> = None;
    for item in lane {
        item.age = item.age.saturating_add(1);
        let limit = ahead.map_or(front_cap, |a| a - MIN_SPACING);
        let next = (item.progress + speed).min(limit).max(item.progress);
        if (next - item.progress).abs() > EPS {
            item.blocked = false;
        }
        item.progress = next;
        // Preserve the entry tangent for the entire arc. Transfer resets it on the next tile.
        ahead = Some(item.progress);
    }
}

#[cfg(test)]
fn advance_lane(lane: &mut [BeltSlotItem], speed: f32) {
    advance_lane_capped(lane, speed, SEAM_CROSS + speed);
}

/// Clamps a lane behind `cap`, keeping `MIN_SPACING` between items while NEVER rolling any
/// item backward below its pre-tick rendered progress (`min_progress`).
fn clamp_lane_behind_floor(
    lane: &mut [BeltSlotItem],
    cap: f32,
    min_progress: &[f32],
    mark_blocked: bool,
) {
    let mut limit = cap;
    for (i, item) in lane.iter_mut().enumerate() {
        let floor = min_progress.get(i).copied().unwrap_or(ENTRY);
        item.progress = item.progress.min(limit).max(floor).max(ENTRY);
        if i == 0 && mark_blocked {
            item.blocked = true;
        }
        limit = item.progress - MIN_SPACING;
    }
}

/// Brings a tile whose first item is not taken back to rest flush against the blocked face
/// (`EXIT_LIP`), with the trailing item queued `MIN_SPACING` behind it.
#[cfg(test)]
fn hold_lane(lane: &mut [BeltSlotItem]) {
    clamp_lane_behind_floor(lane, EXIT_LIP, &[], true);
}

/// Direct speed tier for belt & loader blocks (`None` for tier-agnostic connectors like splitters,
/// sorting gates, lifts, drops, and tunnels, which inherit the speed of their connected line).
fn direct_belt_speed(block_id: &str) -> Option<f32> {
    match block_id {
        "baf2:express_belt" | "baf2:express_loader" => Some(3.0 * BELT_STEP),
        "baf2:fast_belt" | "baf2:fast_loader" => Some(2.0 * BELT_STEP),
        "baf2:conveyor_belt" | "baf2:belt_loader" => Some(BELT_STEP),
        _ => None,
    }
}

/// Resolves the 20 Hz step speed of a belt logistics tile. Tiered belts/loaders use their exact
/// tier (`4 / 8 / 12` items/s); neutral connectors (`splitter`, `sorting_gate`, `belt_lift`,
/// `belt_drop`, `belt_tunnel`) inherit the fastest connected adjacent belt tier so they never
/// bottleneck a `Fast` or `Express` line!
fn tile_step_speed(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    facing: &str,
) -> f32 {
    if let Some(s) = direct_belt_speed(block_id) {
        return s;
    }
    let mut best = BELT_STEP;
    let speed_at = |p: [i32; 3]| -> Option<f32> {
        if !crate::border_guard::same_slot_xz(pos, p) {
            return None;
        }
        level.block(host, p).and_then(|k| direct_belt_speed(&k.id(host)))
    };
    // Check immediate horizontal neighbors (inputs + splitter/gate branches)
    for d in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
        if let Some(s) = speed_at([pos[0] + d[0], pos[1], pos[2] + d[2]]) {
            best = best.max(s);
        }
    }
    // Check vertical / tunnel destinations and up to 3 stacked/chained neutral connectors
    let mut fwd = pos;
    let mut fwd_id = block_id.to_owned();
    let mut fwd_facing = facing.to_owned();
    for _ in 0..4 {
        let next = next_belt_pos(host, level, fwd, &fwd_id, &fwd_facing);
        if next == fwd || !crate::border_guard::same_slot_xz(pos, next) {
            break;
        }
        let Some(k) = level.block(host, next) else {
            break;
        };
        let nid = k.id(host);
        if let Some(s) = direct_belt_speed(&nid) {
            best = best.max(s);
            break;
        }
        if !crate::recipes::is_belt_block(&nid) {
            break;
        }
        fwd = next;
        fwd_id = nid;
        fwd_facing = level
            .block_property(host, next, "facing")
            .unwrap_or(fwd_facing);
    }
    // Also check stacked lift below (`y-1`) or drop feeder above (`y+1` behind)
    let back_d = facing_delta(crate::opposite_facing(facing));
    if let Some(s) = speed_at([pos[0] + back_d[0], pos[1] + 1, pos[2] + back_d[2]]) {
        best = best.max(s);
    }
    if let Some(s) = speed_at([pos[0] + back_d[0], pos[1] - 1, pos[2] + back_d[2]]) {
        best = best.max(s);
    }
    for dy in 1..=3 {
        let below = [pos[0], pos[1] - dy, pos[2]];
        if let Some(k) = level.block(host, below)
            && k.id(host) == "baf2:belt_lift"
        {
            if let Some(s) = speed_at([below[0] + back_d[0], below[1], below[2] + back_d[2]]) {
                best = best.max(s);
            }
        } else {
            break;
        }
    }
    best
}

/// Where a new item enters a tile, right behind the last one but no further than `reach`, or None
/// when the last one is still too close to the entry.
fn entry_progress(lane: &[BeltSlotItem], reach: f32) -> Option<f32> {
    if lane.len() >= 2 {
        return None;
    }
    let Some(last) = lane.iter().map(|s| s.progress).reduce(f32::min) else {
        return Some(ENTRY);
    };
    let behind = last - MIN_SPACING;
    (behind >= ENTRY - SPACING_SLACK).then(|| behind.clamp(ENTRY, reach))
}

/// Progress carried onto the destination tile when transferring from a belt, splitter, or gate.
fn carried_progress(item: &BeltSlotItem) -> f32 {
    (item.progress - SEAM_CROSS).max(ENTRY)
}

/// Post-order DFS traversal placing every downstream belt/gate/terminal before any tile that
/// feeds into it. Closed loops break cleanly on back-edges without recursion depth risk.
fn downstream_first_dag(
    roots: &[[i32; 3]],
    outs: &HashMap<[i32; 3], Vec<[i32; 3]>>,
) -> Vec<[i32; 3]> {
    let mut visited: HashSet<[i32; 3]> = HashSet::with_capacity(outs.len());
    let mut order: Vec<[i32; 3]> = Vec::with_capacity(outs.len());
    let mut stack: Vec<([i32; 3], usize)> = Vec::new();
    for &root in roots {
        if !outs.contains_key(&root) || !visited.insert(root) {
            continue;
        }
        stack.push((root, 0));
        while let Some((node, idx)) = stack.last_mut() {
            let cur = *node;
            let next_child = outs.get(&cur).and_then(|children| children.get(*idx)).copied();
            if let Some(child) = next_child {
                *idx += 1;
                if outs.contains_key(&child) && visited.insert(child) {
                    stack.push((child, 0));
                }
            } else {
                stack.pop();
                order.push(cur);
            }
        }
    }
    order
}

/// The tiles that hand an item over, each after the tile it hands it to. A closed loop of belts
/// starts anywhere.
#[cfg(test)]
fn downstream_first<T>(transfers: &HashMap<[i32; 3], ([i32; 3], T, T)>) -> Vec<[i32; 3]> {
    let mut seen: HashSet<[i32; 3]> = HashSet::with_capacity(transfers.len());
    let mut order = Vec::with_capacity(transfers.len());
    for &start in transfers.keys() {
        let mut chain = Vec::new();
        let mut cur = start;
        while seen.insert(cur) {
            chain.push(cur);
            match transfers.get(&cur) {
                Some(&(dst, _, _)) if transfers.contains_key(&dst) => cur = dst,
                _ => break,
            }
        }
        order.extend(chain.into_iter().rev());
    }
    order
}

/// The tile, or the machine, a belt tile hands its items to.
pub fn next_belt_pos(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    facing: &str,
) -> [i32; 3] {
    let delta = facing_delta(facing);
    match block_id {
        "baf2:belt_lift" => {
            let up = [pos[0], pos[1] + 1, pos[2]];
            let fwd_up = [pos[0] + delta[0], pos[1] + 1, pos[2] + delta[2]];
            let fwd_same = [pos[0] + delta[0], pos[1], pos[2] + delta[2]];
            if level
                .block(host, up)
                .is_some_and(|k| crate::recipes::is_belt_block(&k.id(host)))
            {
                up
            } else if level
                .block(host, fwd_up)
                .map(|k| k.id(host))
                .is_none_or(|id| {
                    matches!(
                        id.as_str(),
                        "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                    )
                })
                && level
                    .block(host, fwd_same)
                    .is_some_and(|k| k.id(host) == "baf2:belt_drop")
            {
                fwd_same
            } else {
                fwd_up
            }
        }
        "baf2:belt_drop" => {
            // `belt_drop` mirrors `belt_lift` top-to-bottom: enters high at y+1 back,
            // descends smoothly along `facing`, and exits flush at `[pos + delta, y]`
            // (or cascades to a lower `belt_drop` at `[pos + delta, y - 1]` if stacked).
            let fwd_same = [pos[0] + delta[0], pos[1], pos[2] + delta[2]];
            let fwd_same_id = level
                .block(host, fwd_same)
                .map(|k| k.id(host))
                .unwrap_or_default();
            let fwd_same_air = matches!(
                fwd_same_id.as_str(),
                "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
            );
            if !fwd_same_air {
                fwd_same
            } else {
                let fwd_down = [pos[0] + delta[0], pos[1] - 1, pos[2] + delta[2]];
                let fwd_down_id = level
                    .block(host, fwd_down)
                    .map(|k| k.id(host))
                    .unwrap_or_default();
                if crate::recipes::is_belt_block(&fwd_down_id)
                    || (fwd_down_id.starts_with("baf2:")
                        && !crate::recipes::is_deposit_block(&fwd_down_id))
                {
                    fwd_down
                } else {
                    fwd_same
                }
            }
        }
        "baf2:belt_tunnel" => {
            let mut exit = [pos[0] + delta[0], pos[1], pos[2] + delta[2]];
            for dist in 1..=5 {
                let cand = [pos[0] + delta[0] * dist, pos[1], pos[2] + delta[2] * dist];
                if !crate::border_guard::same_slot_xz(pos, cand) {
                    break;
                }
                if level
                    .block(host, cand)
                    .is_some_and(|k| k.id(host) == "baf2:belt_tunnel")
                    && level.block_property(host, cand, "facing").as_deref() == Some(facing)
                {
                    let beyond = [cand[0] + delta[0], cand[1], cand[2] + delta[2]];
                    if crate::border_guard::same_slot_xz(pos, beyond) {
                        exit = beyond;
                    }
                    break;
                }
            }
            exit
        }
        _ => {
            let fwd = [pos[0] + delta[0], pos[1], pos[2] + delta[2]];
            let fwd_air = level.block(host, fwd).map(|k| k.id(host)).is_none_or(|id| {
                matches!(
                    id.as_str(),
                    "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                )
            });
            let fwd_down = [pos[0] + delta[0], pos[1] - 1, pos[2] + delta[2]];
            if fwd_air
                && level
                    .block(host, fwd_down)
                    .is_some_and(|k| k.id(host) == "baf2:belt_drop")
            {
                fwd_down
            } else {
                fwd
            }
        }
    }
}

fn is_near_any_player(pos: [i32; 3], players: &[[f64; 3]]) -> bool {
    let bx = pos[0] as f64 + 0.5;
    let bz = pos[2] as f64 + 0.5;
    players.iter().any(|p| {
        let dx = p[0] - bx;
        let dz = p[2] - bz;
        dx * dx + dz * dz <= ACTIVE_RADIUS_SQ
    })
}

pub fn facing_delta(facing: &str) -> [i32; 3] {
    match facing {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

/// Smooth directional world position on a belt tile — supports seamless L-corner curves
/// when `entry_facing` differs from `facing`!
fn item_world_pos(
    pos: [i32; 3],
    facing: &str,
    entry_facing: Option<&str>,
    block_id: &str,
    progress: f32,
) -> [f64; 3] {
    let p = progress.clamp(0.0, 1.0) as f64;
    let (x, z) = if let Some(entry) = entry_facing
        && entry != facing
    {
        let [ex, _, ez] = facing_delta(entry);
        let [dx, _, dz] = facing_delta(facing);
        if ex * dx + ez * dz == 0 {
            // Smooth quarter-circle L-corner arc riding the exact centerline of the curved belt strip!
            let cx = (-ex + dx) as f64 * 0.5;
            let cz = (-ez + dz) as f64 * 0.5;
            let angle = p * std::f64::consts::FRAC_PI_2;
            let (s, c) = angle.sin_cos();
            let lx = cx + 0.5 * ((-dx as f64) * c + (ex as f64) * s);
            let lz = cz + 0.5 * ((-dz as f64) * c + (ez as f64) * s);
            (pos[0] as f64 + 0.5 + lx, pos[2] as f64 + 0.5 + lz)
        } else {
            (
                pos[0] as f64 + 0.5 + (dx as f64) * (p - 0.5),
                pos[2] as f64 + 0.5 + (dz as f64) * (p - 0.5),
            )
        }
    } else {
        let [dx, _, dz] = facing_delta(facing);
        (
            pos[0] as f64 + 0.5 + (dx as f64) * (p - 0.5),
            pos[2] as f64 + 0.5 + (dz as f64) * (p - 0.5),
        )
    };
    let y = match block_id {
        "baf2:belt_lift" => pos[1] as f64 + 0.255 + p * 1.00,
        "baf2:belt_drop" => pos[1] as f64 + 1.255 - p * 1.00,
        _ => pos[1] as f64 + 0.255,
    };
    [x, y, z]
}

/// Computes a smooth flat-on-belt quaternion (+90 deg X pitch + belt-aligned Y yaw)
/// so crisp 2D items rest flush on top of every belt deck and glide cleanly around L-corners!
fn flat_belt_transform(facing: &str, size: f32) -> Transformation {
    let yaw_rad: f32 = match facing {
        "south" => 0.0,
        "west" => std::f32::consts::FRAC_PI_2,
        "north" => std::f32::consts::PI,
        _ => -std::f32::consts::FRAC_PI_2, // east
    };
    let (sy, cy) = (yaw_rad * 0.5).sin_cos();
    let (sx, cx) = (std::f32::consts::FRAC_PI_4).sin_cos();
    // Quaternion product q_y(yaw) * q_x(+90 deg)
    let left_rotation = [cy * sx, sy * cx, -sy * sx, cy * cx];
    Transformation {
        translation: [0.0, 0.0, 0.0],
        left_rotation,
        scale: [size; 3],
        right_rotation: [0.0, 0.0, 0.0, 1.0],
    }
}

fn spawn_belt_display(
    host: &mut dyn ServerHost,
    dim: &str,
    item_id: &str,
    pos: [f64; 3],
    facing: &str,
    size: f32,
) -> Option<u32> {
    let eid = host.summon(dim, "minecraft:item_display", pos, Compound::new())?;
    let ent = host.entity(eid)?;
    let _ = ent.add_tag(host, BELT_DISPLAY_TAG);
    if let Some(disp) = host.display(ent) {
        disp.set_item_context(host, ItemDisplayContext::Fixed);
        if let Some(stack) = make_stack_for_display(host, item_id) {
            let _ = disp.set_item(host, Some(stack));
        }
        disp.set_interpolation_duration(host, 0);
        disp.set_transformation(host, flat_belt_transform(facing, size));
        disp.set_view_range(host, 0.45);
        // 2-tick critical-damping interpolation over 20 Hz updates = built-in 50ms jitter buffer:
        // exact 1.00x constant velocity even across a 1-tick late packet, silky jam stop, 0 rollback!
        disp.set_teleport_duration(host, 2);
    }
    Some(eid)
}

fn make_stack_for_display(host: &dyn Host, item_id: &str) -> Option<ItemStack> {
    let ident = if let Some((ns, path)) = item_id.split_once(':') {
        Identifier::from_parts(ns, path).ok()?
    } else {
        Identifier::from_parts("minecraft", item_id).ok()?
    };
    let key = host.item_key(&ident)?;
    ItemStack::new(key, 1)
}

fn discard_display(host: &mut dyn ServerHost, display_id: Option<u32>) {
    if let Some(eid) = display_id
        && let Some(ent) = host.entity(eid)
    {
        let _: EntityRef = ent;
        let _ = ent.discard(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(progress: f32) -> BeltSlotItem {
        BeltSlotItem {
            item_id: "minecraft:iron_ingot".into(),
            progress,
            display_id: None,
            last_pose: None,
            blocked: false,
            entry_facing: None,
            last_facing: "east".into(),
            age: 0,
        }
    }

    #[test]
    fn failed_source_debit_leaves_no_queue_or_display() {
        let mut net = BeltNetwork::default();
        let pos = [0, 64, 0];
        assert!(!net.insert_after(pos, "test", "east", || false));
        assert!(net.lanes.is_empty());
        assert!(net.insert_after(pos, "test", "east", || true));
        assert!(!net.insert_after(pos, "test", "east", || panic!("full lane charged")));
        assert_eq!(net.lanes[&pos].len(), 1);
    }

    #[test]
    fn collection_preserves_each_unconfirmed_unit_even_on_legacy_lanes() {
        let pos = [0, 64, 0];
        for size in 1..=3 {
            for fail_after in 0..=size {
                let mut net = BeltNetwork::default();
                let mut delivered = Vec::new();
                for id in 0..size {
                    let mut slot = item(0.9 - id as f32 * 0.3);
                    slot.item_id = "baf2:jetpack".into();
                    slot.display_id = Some(id as u32);
                    net.lanes.entry(pos).or_default().push(slot);
                }
                assert_eq!(
                    net.release_prefix(pos, |s| {
                        if delivered.len() == fail_after {
                            return false;
                        }
                        delivered.push(s.display_id.unwrap());
                        true
                    }),
                    Some(fail_after)
                );
                if fail_after < size {
                    assert_eq!(net.lanes[&pos][0].display_id, Some(fail_after as u32));
                    assert_eq!(
                        net.release_prefix(pos, |s| {
                            delivered.push(s.display_id.unwrap());
                            true
                        }),
                        Some(size - fail_after)
                    );
                }
                assert_eq!(delivered, (0..size as u32).collect::<Vec<_>>());
                assert_eq!(net.release_prefix(pos, |_| panic!()), None);
            }
        }
    }

    /// Items a line of 8 belts delivers in `seconds` at 20 Hz, fed as fast as it takes them.
    fn delivered(speed: f32, reach: f32, tries: usize, seconds: usize) -> usize {
        let mut net = BeltNetwork::default();
        let tile = |x: i32| [x, 64, 0];
        let mut out = 0;
        for step in 0..(seconds + 10) * 20 {
            // Terminal tile 7
            if let Some(lane) = net.lanes.get_mut(&tile(7)) {
                sort_front_first(lane);
                advance_lane_capped(lane, speed, EXIT_LIP + speed);
            }
            while net.front_at_exit(tile(7)).is_some() {
                net.lanes.get_mut(&tile(7)).unwrap().remove(0);
                if step >= 200 {
                    out += 1;
                }
            }
            // Downstream-first coupled belt-to-belt steps
            for x in (0..7).rev() {
                net.step_coupled_pair(|_| {}, tile(x), tile(x + 1), speed, "east", "east");
            }
            for _ in 0..tries {
                let lane = net.lanes.entry(tile(0)).or_default();
                if let Some(p) = entry_progress(lane, reach) {
                    lane.push(item(p));
                }
            }
        }
        out
    }

    #[test]
    fn growth_moves_the_queue_without_reinsertion_or_teleporting_a_display() {
        let mut net = BeltNetwork::default();
        let (a, b) = ([1, 65, 1], [2, 65, 1]);
        let mut first = item(1.0);
        first.age = 39;
        first.display_id = Some(71);
        first.last_pose = Some(([1.0, 65.0, 1.0], 0.0));
        net.lanes.insert(a, vec![first, item(0.35)]);
        net.lanes.insert(b, vec![item(0.8)]);
        net.move_lane(a, b, |_| panic!("occupied destination"));
        assert_eq!(net.lanes[&a].len(), 2);
        net.lanes.remove(&b);
        let mut removed = vec![];
        net.move_lane(a, b, |id| removed.extend(id));
        assert_eq!(removed, [71]);
        assert!(!net.lanes.contains_key(&a));
        let q = &net.lanes[&b];
        assert_eq!(
            (q.len(), q[0].progress, q[0].age, q[1].progress),
            (2, 1.0, 39, 0.35)
        );
        assert!(
            q.iter()
                .all(|i| i.last_pose.is_none() && i.display_id.is_none())
        );
    }

    #[test]
    fn a_line_carries_4_8_and_12_items_a_second() {
        let packed = ENTRY + MIN_SPACING;
        for (tier, want) in [(1.0, 4.0), (2.0, 8.0), (3.0, 12.0)] {
            let got = delivered(tier * BELT_STEP, packed, 2, 30) as f32 / 30.0;
            assert!(
                (got - want).abs() <= want * 0.06,
                "tier {tier}: {got} items a second, not {want}"
            );
        }
    }

    #[test]
    fn a_blocked_tile_holds_two_items_and_takes_no_third() {
        let mut lane = vec![item(1.1), item(0.6)];
        hold_lane(&mut lane);
        assert_eq!(lane[0].progress, EXIT_LIP);
        assert!((lane[1].progress - (EXIT_LIP - MIN_SPACING)).abs() < 1e-4);
        assert_eq!(entry_progress(&lane, ENTRY + MIN_SPACING), None);
        // Three items saved on one tile stay three items.
        let mut old = vec![item(0.96), item(0.62), item(0.28)];
        advance_lane(&mut old, BELT_STEP);
        hold_lane(&mut old);
        assert_eq!(old.len(), 3);
        assert!(old.windows(2).all(|w| w[0].progress >= w[1].progress));
    }

    #[test]
    fn items_keep_their_distance_and_never_move_back() {
        let mut lane = vec![item(0.9), item(0.5)];
        advance_lane(&mut lane, BELT_STEP);
        assert!((lane[0].progress - 1.0).abs() < 1e-4);
        assert!((lane[1].progress - 0.5).abs() < 1e-4);
        let mut tight = vec![item(0.4), item(0.3)];
        advance_lane(&mut tight, BELT_STEP);
        assert!((tight[1].progress - 0.3).abs() < 1e-4);
    }

    #[test]
    fn downstream_tiles_go_first_and_loops_end() {
        let t = |a: i32, b: i32| ([a, 0, 0], ([b, 0, 0], String::new(), String::new()));
        let line: HashMap<_, _> = [t(0, 1), t(1, 2), t(2, 3)].into();
        assert_eq!(
            downstream_first(&line),
            vec![[2, 0, 0], [1, 0, 0], [0, 0, 0]]
        );
        let ring: HashMap<_, _> = [t(0, 1), t(1, 2), t(2, 0)].into();
        assert_eq!(downstream_first(&ring).len(), 3);
        // General multi-output DAG (splitter S at x=1 feeding B1 at x=2 and B2 at z=1, fed by A at x=0)
        let mut outs = HashMap::new();
        outs.insert([0, 0, 0], vec![[1, 0, 0]]);
        outs.insert([1, 0, 0], vec![[2, 0, 0], [1, 0, 1]]);
        outs.insert([2, 0, 0], vec![]);
        outs.insert([1, 0, 1], vec![]);
        let dag = downstream_first_dag(&[[0, 0, 0], [1, 0, 0], [2, 0, 0], [1, 0, 1]], &outs);
        let pos_of = |p: [i32; 3]| dag.iter().position(|&x| x == p).unwrap();
        assert!(pos_of([2, 0, 0]) < pos_of([1, 0, 0]));
        assert!(pos_of([1, 0, 1]) < pos_of([1, 0, 0]));
        assert!(pos_of([1, 0, 0]) < pos_of([0, 0, 0]));
    }

    #[test]
    fn mixed_speeds_preserve_fifo_and_spacing_through_jams() {
        let tile = |x| [x, 65, 0];

        for i in 0..81 {
            let v: Vec<f32> = (0..4)
                .map(|p| (1 + i / 3i32.pow(p) % 3) as f32 * BELT_STEP)
                .collect();
            let mut net = BeltNetwork::default();
            let mut sent = 0;
            let mut got = 0;
            for step in 0..900 {
                if let Some(lane) = net.lanes.get_mut(&tile(3)) {
                    sort_front_first(lane);
                    advance_lane_capped(lane, v[3], EXIT_LIP + v[3]);
                }
                while net.front_at_exit(tile(3)).is_some() {
                    if step < 600 && step % 47 < 24 {
                        net.hold_front(tile(3));
                        break;
                    }
                    let first = net.lanes.get_mut(&tile(3)).unwrap().remove(0);
                    assert_eq!(first.item_id, format!("item{got}"));
                    got += 1;
                }
                for x in (0..3).rev() {
                    net.step_coupled_pair(|_| {}, tile(x), tile(x + 1), v[x as usize], "east", "east");
                }
                if step < 600 {
                    let lane = net.lanes.entry(tile(0)).or_default();
                    for _ in 0..2 {
                        if let Some(p) = entry_progress(lane, ENTRY + MIN_SPACING) {
                            let mut token = item(p);
                            token.item_id = format!("item{sent}");
                            lane.push(token);
                            sent += 1;
                        }
                    }
                }
                let mut ahead = None;
                let mut count = 0;
                for x in (0..4).rev() {
                    let Some(lane) = net.lanes.get(&tile(x)) else {
                        continue;
                    };
                    if lane.is_empty() {
                        continue;
                    }
                    assert!(lane.len() <= 2);
                    let shape = lane_shape(lane, "baf2:conveyor_belt", "east");
                    for &(p, _) in &shape[..lane.len()] {
                        let here = x as f32 + p;
                        if let Some(prev) = ahead {
                            assert!(prev - here >= 0.4599, "collision {i}/{step} {prev} {here}");
                        }
                        ahead = Some(here);
                        count += 1;
                    }
                }
                assert_eq!(sent, got + count);
            }
            assert!(sent > 0 && sent == got);
        }
    }

    #[test]
    fn jammed_express_and_bottleneck_queues_glide_together_without_stutter() {
        let tile = |x| [x, 65, 0];
        // 1. Express (0.30/tick) jammed line: when 1 item is consumed, EVERY queued item glides
        //    in lockstep across 2 ticks (+0.30 then +0.20), never jumping a full slot in 1 tick!
        let mut net = BeltNetwork::default();
        let mut id = 0;
        for x in (0..4).rev() {
            let mut a = item(EXIT_LIP);
            a.item_id = format!("i{id}");
            id += 1;
            let mut b = item(EXIT_LIP - MIN_SPACING);
            b.item_id = format!("i{id}");
            id += 1;
            net.lanes.insert(tile(x), vec![a, b]);
        }
        let world_positions = |net: &BeltNetwork| -> HashMap<String, f32> {
            let mut m = HashMap::new();
            for x in 0..4 {
                if let Some(l) = net.lanes.get(&tile(x)) {
                    for s in l {
                        m.insert(s.item_id.clone(), x as f32 + s.progress);
                    }
                }
            }
            m
        };
        let p0 = world_positions(&net);
        // Tick 1: front item consumed
        advance_lane_capped(net.lanes.get_mut(&tile(3)).unwrap(), 3.0 * BELT_STEP, EXIT_LIP + 3.0 * BELT_STEP);
        net.lanes.get_mut(&tile(3)).unwrap().remove(0);
        for x in (0..3).rev() {
            net.step_coupled_pair(|_| {}, tile(x), tile(x + 1), 3.0 * BELT_STEP, "east", "east");
        }
        let p1 = world_positions(&net);
        for (k, &x1) in &p1 {
            let delta = x1 - p0[k];
            assert!((delta - 0.30).abs() < 1e-3, "item {k} moved {delta}, expected +0.30 lockstep");
        }
        // Tick 2: blocked again -> every remaining item glides the remaining +0.20 in lockstep!
        advance_lane_capped(net.lanes.get_mut(&tile(3)).unwrap(), 3.0 * BELT_STEP, EXIT_LIP + 3.0 * BELT_STEP);
        net.hold_front(tile(3));
        for x in (0..3).rev() {
            net.step_coupled_pair(|_| {}, tile(x), tile(x + 1), 3.0 * BELT_STEP, "east", "east");
        }
        let p2 = world_positions(&net);
        for (k, &x2) in &p2 {
            let delta = x2 - p1[k];
            assert!((delta - 0.20).abs() < 1e-3, "item {k} moved {delta}, expected +0.20 lockstep");
        }

        // 2. Express (0.30) -> Slow (0.10) bottleneck: backed-up Express items glide continuously
        //    at +0.10/tick every tick alongside Slow items (including across the tile seam) instead
        //    of freezing for 2-3 steps and snapping!
        let mut bn = BeltNetwork::default();
        let mut probe = item(0.60);
        probe.item_id = "probe".into();
        bn.lanes.insert(tile(1), vec![item(0.60), item(0.10)]);
        bn.lanes.insert(tile(0), vec![probe, item(0.10)]);
        let probe_x = |net: &BeltNetwork| -> f32 {
            for x in 0..=1 {
                if let Some(l) = net.lanes.get(&tile(x))
                    && let Some(s) = l.iter().find(|i| i.item_id == "probe")
                {
                    return x as f32 + s.progress;
                }
            }
            panic!("probe lost");
        };
        for tick in 0..8 {
            let b_before = probe_x(&bn);
            advance_lane_capped(
                bn.lanes.get_mut(&tile(1)).unwrap(),
                BELT_STEP,
                EXIT_LIP + BELT_STEP,
            );
            while bn.front_at_exit(tile(1)).is_some() {
                bn.lanes.get_mut(&tile(1)).unwrap().remove(0);
            }
            bn.step_coupled_pair(|_| {}, tile(0), tile(1), 3.0 * BELT_STEP, "east", "east");
            let b_after = probe_x(&bn);
            assert!(
                (b_after - b_before - 0.10).abs() < 1e-3,
                "tick {tick}: backed-up Express item should glide smoothly +0.10/tick behind Slow belt (got {})",
                b_after - b_before
            );
        }
    }

    #[test]
    fn strict_monotonic_forward_motion_zero_rollback_and_clean_tunnel_jump() {
        let tile = |x| [x, 65, 0];
        // 1. Sudden obstruction ahead of an item already past EXIT_LIP must NEVER roll it backward!
        let mut net = BeltNetwork::default();
        let mut front = item(0.92);
        front.item_id = "a".into();
        let mut back = item(0.42);
        back.item_id = "b".into();
        net.lanes.insert(tile(0), vec![front, back]);
        net.lanes.insert(tile(1), vec![item(0.70), item(0.20)]);
        net.step_coupled_pair(|_| {}, tile(0), tile(1), 3.0 * BELT_STEP, "east", "east");
        assert!(
            net.lanes[&tile(0)][0].progress >= 0.92 - 1e-4,
            "front item rolled back to {}",
            net.lanes[&tile(0)][0].progress
        );
        assert!(
            net.lanes[&tile(0)][1].progress >= 0.42 - 1e-4,
            "back item rolled back to {}",
            net.lanes[&tile(0)][1].progress
        );

        // 2. Across all 81 mixed-speed jam combinations, no item EVER decreases world coordinate!
        for i in 0..81 {
            let v: Vec<f32> = (0..4)
                .map(|p| (1 + i / 3i32.pow(p) % 3) as f32 * BELT_STEP)
                .collect();
            let mut m = BeltNetwork::default();
            let mut sent = 0usize;
            let mut prev_pos: HashMap<String, f32> = HashMap::new();
            for step in 0..240 {
                let mut pre = [0.0f32; 4];
                let mut pre_len = 0;
                if let Some(lane) = m.lanes.get_mut(&tile(3)) {
                    sort_front_first(lane);
                    pre_len = lane.len().min(4);
                    for (idx, s) in lane.iter().take(pre_len).enumerate() {
                        pre[idx] = s.progress;
                    }
                    advance_lane_capped(lane, v[3], EXIT_LIP + v[3]);
                }
                let mut removed = 0;
                while m.front_at_exit(tile(3)).is_some() {
                    if step % 31 < 17 {
                        if let Some(lane) = m.lanes.get_mut(&tile(3)) {
                            clamp_lane_behind_floor(lane, EXIT_LIP, &pre[removed.min(pre_len)..pre_len], true);
                        }
                        break;
                    }
                    let out = m.lanes.get_mut(&tile(3)).unwrap().remove(0);
                    prev_pos.remove(&out.item_id);
                    removed += 1;
                }
                for x in (0..3).rev() {
                    m.step_coupled_pair(|_| {}, tile(x), tile(x + 1), v[x as usize], "east", "east");
                }
                let lane = m.lanes.entry(tile(0)).or_default();
                if let Some(p) = entry_progress(lane, ENTRY + MIN_SPACING) {
                    let mut tok = item(p);
                    tok.item_id = format!("t{sent}");
                    lane.push(tok);
                    sent += 1;
                }
                for x in 0..4 {
                    if let Some(l) = m.lanes.get(&tile(x)) {
                        for s in l {
                            let wx = x as f32 + s.progress;
                            if let Some(&old) = prev_pos.get(&s.item_id) {
                                assert!(
                                    wx + 1e-4 >= old,
                                    "rollback detected on combo {i} step {step} item {}: {old} -> {wx}",
                                    s.item_id
                                );
                            }
                            prev_pos.insert(s.item_id.clone(), wx);
                        }
                    }
                }
            }
        }

        // 3. Tunnel jump (> 1 block) discards old display_id so item never glides through solid walls!
        let mut tun = BeltNetwork::default();
        let mut tok = item(0.90);
        tok.display_id = Some(999);
        tok.last_pose = Some(([0.9, 65.255, 0.5], 0.40));
        tun.lanes.insert([0, 65, 0], vec![tok]);
        let mut discarded = Vec::new();
        tun.step_coupled_pair(
            |id| discarded.extend(id),
            [0, 65, 0],
            [4, 65, 0],
            2.0 * BELT_STEP,
            "east",
            "east",
        );
        assert_eq!(discarded, vec![999]);
        let landed = &tun.lanes[&[4, 65, 0]][0];
        assert!(landed.display_id.is_none() && landed.last_pose.is_none());
    }

    #[test]
    fn keep_the_entry_tangent_and_distinct_corners_and_old_saves() {
        for (in_dir, out_dir) in [
            ("east", "north"),
            ("north", "east"),
            ("west", "north"),
            ("north", "west"),
            ("south", "east"),
            ("east", "south"),
            ("west", "south"),
            ("south", "west"),
        ] {
            for n in 2..=3 {
                let mut l = vec![item(0.6); n];
                for s in &mut l {
                    s.entry_facing = Some(in_dir.to_owned());
                }
                advance_lane(&mut l, 0.1);
                assert!(l.iter().all(|s| s.entry_facing.is_some()));
                let f = lane_shape(&l, "baf2:conveyor_belt", out_dir);
                let world = |k: usize| {
                    item_world_pos(
                        [0, 0, 0],
                        out_dir,
                        Some(in_dir),
                        "baf2:conveyor_belt",
                        f[k].0,
                    )
                };
                for k in 1..n {
                    let a = world(k - 1);
                    let b = world(k);
                    assert!((a[0] - b[0]).abs().max((a[2] - b[2]).abs()) > f[k].1 as f64);
                }
            }
        }
        // Two items on a corner actually advance along the curve (not frozen at hardcoded 0.81/0.19)
        let mut c1 = vec![item(0.60), item(0.10)];
        for s in &mut c1 {
            s.entry_facing = Some("east".into());
        }
        let s1 = lane_shape(&c1, "baf2:conveyor_belt", "south");
        let mut c2 = vec![item(0.80), item(0.30)];
        for s in &mut c2 {
            s.entry_facing = Some("east".into());
        }
        let s2 = lane_shape(&c2, "baf2:conveyor_belt", "south");
        assert!((s2[0].0 - s1[0].0 - 0.20).abs() < 1e-4);
        assert!((s2[1].0 - s1[1].0 - 0.20).abs() < 1e-4);

        let mut net = BeltNetwork::default();
        net.lanes.insert([0, 0, 0], vec![item(1.0)]);
        assert!(!net.transfer_front_to_belt([0, 0, 0], [1, 0, 0], "east", "west"));
        assert!(net.lanes[&[0, 0, 0]].len() == 1);
    }
}
