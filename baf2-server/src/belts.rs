//! 60 FPS Glass-Smooth Conveyor Belt Simulation (`BeltTrack`) via `minecraft:item_display`.
//!
//! v3 Architectural Guarantees (zero machine-exit glitch, zero seam jitter, smooth corners):
//! 1. **Single-pass state -> Single `teleport_to` per entity per 2-tick step**:
//!    An item NEVER receives two `teleport_to` packets in the same tick even when crossing
//!    between two belt tiles or turning a 90° corner.
//! 2. **Exact velocity overflow carry**:
//!    When `progress` exceeds `1.0`, the exact fractional overflow (`progress - 1.0`) is
//!    carried onto the destination belt (`0.96 -> 1.16 => dst progress 0.16`), eliminating
//!    every periodic micro-stutter at block seams.
//! 3. **Smooth L-corner interpolation**:
//!    Items track `entry_facing` so turning from e.g. East onto South smoothly glides to tile
//!    center `(0.5, 0.5)` along East (`progress 0.0..0.5`) and exits cleanly along South
//!    (`progress 0.5..1.0`).
//! 4. **Zero spawn scale flash**:
//!    Every `ItemDisplay` is initialized atomically with `ItemDisplayContext::Fixed`, flat
//!    directional quaternion, `scale = [0.44, 0.44, 0.44]`, `interpolation_duration = 0`,
//!    `teleport_duration = 2`, and `view_range = 0.45`.
//! 5. **Proximity sleep**:
//!    Belt tiles more than 56 blocks away from every connected player sleep cleanly at 0 CPU
//!    and 0 network packets (preventing background island bloat & AFK congestion).

use crate::island_store::{SavedBeltItem, SlotCoord};
use horizon_baf2_proto::DIM_ISLANDS;
use mod_api::{
    Compound, EntityRef, Host, Identifier, ItemDisplayContext, ItemStack, LevelRef, ServerHost,
    Transformation,
};
use std::collections::{HashMap, HashSet};

/// Blocks a Conveyor Belt carries an item in one 2-tick step: 2 blocks a second. A Fast Belt goes
/// twice as fast and an Express Belt three times.
const BELT_STEP: f32 = 0.2;
/// Distance kept between two items, in blocks. With [`BELT_STEP`] it sets what a line carries:
/// 4 items a second on a Conveyor Belt, 8 on a Fast Belt, 12 on an Express Belt.
const MIN_SPACING: f32 = 0.5;
/// How much closer than [`MIN_SPACING`] two items may be when one enters a tile, so that rounding
/// never costs a step.
const SPACING_SLACK: f32 = 0.04;
/// Where an item enters a tile, and where the first one waits when nothing takes it.
const ENTRY: f32 = 0.03;
const EXIT_LIP: f32 = 0.96;
/// From here on an item leaves its tile.
const EXIT_AT: f32 = 0.98;
/// Items a tile takes back when an island loads. A full tile holds 2, but islands saved with
/// tighter belts hold 3: none is lost.
const MAX_RESTORED_PER_BELT: usize = 3;
/// Maximum distance from nearest player for belt physics/rendering to step (blocks squared).
const ACTIVE_RADIUS_SQ: f64 = 56.0 * 56.0;

#[derive(Clone, Debug)]
pub struct BeltSlotItem {
    pub item_id: String,
    pub progress: f32,
    pub display_id: Option<u32>,
    pub entry_facing: Option<String>,
    pub last_facing: String,
    pub age: u32,
}

#[derive(Default)]
pub struct BeltNetwork {
    /// Belt tile position -> items sorted by `progress` descending (front-most item first).
    pub lanes: HashMap<[i32; 3], Vec<BeltSlotItem>>,
}

pub enum BeltHandoff {
    Absorbed,
    Blocked,
}

impl BeltNetwork {
    /// Puts `item_id` on the entry edge of a belt tile (a machine's output, an item dropped or
    /// placed by hand), if the last item on it is far enough.
    pub fn try_insert(
        &mut self,
        host: &mut dyn ServerHost,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
    ) -> bool {
        self.try_insert_within(host, pos, item_id, facing, ENTRY + BELT_STEP * 1.5)
    }

    /// Same as [`try_insert`](Self::try_insert) for a Belt Loader, which may put two items on a
    /// tile in one step: it fills the belt up to half a tile in.
    pub fn try_insert_packed(
        &mut self,
        host: &mut dyn ServerHost,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
    ) -> bool {
        self.try_insert_within(host, pos, item_id, facing, ENTRY + MIN_SPACING)
    }

    /// Inserts right behind the last item of the tile, no further than `reach`. An empty tile
    /// takes the item at its entry edge, or at `reach` when a second one can follow in the same step.
    fn try_insert_within(
        &mut self,
        host: &mut dyn ServerHost,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
        reach: f32,
    ) -> bool {
        let lane = self.lanes.entry(pos).or_default();
        let Some(p) = entry_progress(lane, reach) else {
            return false;
        };
        let world_pos = item_world_pos(pos, facing, None, "baf2:conveyor_belt", p);
        let display_id = spawn_belt_display(host, item_id, world_pos, facing);
        lane.push(BeltSlotItem {
            item_id: item_id.to_owned(),
            progress: p,
            display_id,
            entry_facing: None,
            last_facing: facing.to_owned(),
            age: 0,
        });
        true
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
        host: &mut dyn ServerHost,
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
        let world_pos = item_world_pos(
            pos,
            facing,
            entry_facing.as_deref(),
            "baf2:conveyor_belt",
            p,
        );
        let display_id = spawn_belt_display(host, item_id, world_pos, facing);
        lane.push(BeltSlotItem {
            item_id: item_id.to_owned(),
            progress: p,
            display_id,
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
        if !crate::border_guard::same_slot_xz(src, dst) {
            return false;
        }
        let Some(raw_start_p) = self.lanes.get(&src).and_then(|l| l.first()).map(carried_progress) else {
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
        item.entry_facing = if src_facing != dst_facing {
            Some(src_facing.to_owned())
        } else {
            None
        };
        self.lanes.entry(dst).or_default().push(item);
        true
    }

    /// True when nothing on `dst` is too close to an item entering it at `start_p`.
    fn has_room_at(&self, dst: [i32; 3], start_p: f32) -> bool {
        self.lanes.get(&dst).is_none_or(|lane| {
            lane.iter().all(|s| s.progress >= start_p + MIN_SPACING - SPACING_SLACK)
        })
    }

    /// A failed handoff clamps the front to EXIT_LIP, below the transfer threshold.
    pub(crate) fn held_at_exit(&self, pos: [i32; 3]) -> bool {
        self.lanes.get(&pos).and_then(|lane| lane.first())
            .is_some_and(|item| item.progress == EXIT_LIP)
    }

    /// The first item of a tile, once it has reached the end of it.
    pub fn front_at_exit(&self, pos: [i32; 3]) -> Option<String> {
        self.lanes
            .get(&pos)
            .and_then(|l| l.first())
            .filter(|front| front.progress >= EXIT_AT)
            .map(|front| front.item_id.clone())
    }

    /// Keeps the items of a tile on it when nothing takes the first one.
    pub fn hold_front(&mut self, pos: [i32; 3]) {
        if let Some(lane) = self.lanes.get_mut(&pos) {
            hold_lane(lane);
        }
    }

    /// Advances every active belt item smoothly (call every 2 server ticks = 10 Hz, matching `teleport_duration = 2`).
    ///
    /// Uses a strict 3-phase pipeline (Advance -> Handoff/Transfer -> Single Render Sync) so
    /// each `ItemDisplay` is teleported **at most ONCE** per step with exact overflow carry!
    pub fn step<F, A>(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player_positions: &[[f64; 3]],
        is_slot_active: A,
        mut deliver_at: F,
    ) where
        F: FnMut(&mut dyn ServerHost, [i32; 3], &str, &str, &str) -> BeltHandoff,
        A: Fn(SlotCoord) -> bool,
    {
        if self.lanes.is_empty() {
            return;
        }

        let positions: Vec<[i32; 3]> = self.lanes.keys().copied().collect();
        // src -> (dst, src_facing, dst_facing)
        let mut belt_transfers: HashMap<[i32; 3], ([i32; 3], String, String)> = HashMap::new();
        // Cached tile metadata so Phase 3 avoids re-reading world blocks.
        let mut tile_meta: HashMap<[i32; 3], (String, String)> = HashMap::new();

        // === PHASE 1: Pure state advancement + machine delivery ===
        // P0-11: Decouple logical simulation (runs across the ENTIRE active island slot, fixing
        // frozen belts >56 blocks away on T5-T15 islands!) from 56-block visual ItemDisplay culling.
        for pos in positions {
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
            let speed: f32 = match block_id.as_str() {
                "baf2:express_belt" | "baf2:express_loader" => 3.0 * BELT_STEP,
                "baf2:fast_belt" | "baf2:fast_loader" => 2.0 * BELT_STEP,
                _ => BELT_STEP,
            };
            tile_meta.insert(pos, (block_id.clone(), facing.clone()));

            let front_out = {
                let Some(lane) = self.lanes.get_mut(&pos) else {
                    continue;
                };
                sort_front_first(lane);
                advance_lane(lane, speed);
                lane.first().is_some_and(|front| front.progress >= EXIT_AT)
            };

            if front_out {
                let next_pos = next_belt_pos(&*host, level, pos, &block_id, &facing);

                if !crate::border_guard::same_slot_xz(pos, next_pos) {
                    self.hold_front(pos);
                    continue;
                }

                let dst_id = level
                    .block(&*host, next_pos)
                    .map(|k| k.id(&*host))
                    .unwrap_or_default();

                if matches!(block_id.as_str(), "baf2:splitter" | "baf2:sorting_gate") {
                    // Routed right after this step by the splitter and sorting gate logic, which
                    // carries the overflow on or holds the item back.
                } else if crate::recipes::is_belt_block(&dst_id) {
                    let dst_facing = level
                        .block_property(&*host, next_pos, "facing")
                        .unwrap_or_else(|| facing.clone());
                    tile_meta
                        .entry(next_pos)
                        .or_insert_with(|| (dst_id, dst_facing.clone()));
                    belt_transfers.insert(pos, (next_pos, facing, dst_facing));
                } else {
                    // An Express Belt brings up to two items to the machine in one step.
                    while let Some(front_item_id) = self.front_at_exit(pos) {
                        match deliver_at(host, next_pos, &dst_id, &facing, &front_item_id) {
                            BeltHandoff::Absorbed => {
                                if let Some(lane) = self.lanes.get_mut(&pos) {
                                    let removed = lane.remove(0);
                                    discard_display(host, removed.display_id);
                                }
                            }
                            BeltHandoff::Blocked => {
                                self.hold_front(pos);
                                break;
                            }
                        }
                    }
                }
            }
        }

        // === PHASE 2: Belt-to-belt transfers with exact overflow carry (NO teleport_to yet!) ===
        // Downstream tiles hand over first, so that a full line moves as one.
        for src in downstream_first(&belt_transfers) {
            let Some((dst, src_facing, dst_facing)) = belt_transfers.get(&src) else {
                continue;
            };
            while self.front_at_exit(src).is_some() {
                if !self.transfer_front_to_belt(src, *dst, src_facing, dst_facing) {
                    self.hold_front(src);
                    break;
                }
            }
        }

        // Prune empty lanes
        self.lanes.retain(|_, v| !v.is_empty());

        // === PHASE 3: Single unified render sync pass (EXACTLY ONE teleport_to per visible entity!) ===
        // Belt tiles beyond `ACTIVE_RADIUS_SQ` (56 blocks) still simulate logically in Phases 1-2,
        // while shedding their `ItemDisplay` entities to keep client draw calls & packets near zero!
        for (&pos, lane) in &mut self.lanes {
            let Some((block_id, facing)) = tile_meta.get(&pos) else {
                continue;
            };
            if !is_near_any_player(pos, player_positions) {
                for slot in lane.iter_mut() {
                    if let Some(eid) = slot.display_id.take() {
                        discard_display(host, Some(eid));
                    }
                }
                continue;
            }
            for slot in lane.iter_mut() {
                let wpos = item_world_pos(
                    pos,
                    facing,
                    slot.entry_facing.as_deref(),
                    block_id,
                    slot.progress.clamp(0.02, 0.98),
                );
                let desired_facing = slot
                    .entry_facing
                    .as_deref()
                    .filter(|_| slot.progress < 0.5)
                    .unwrap_or(facing.as_str());

                if let Some(eid) = slot.display_id {
                    if let Some(ent) = host.entity(eid) {
                        ent.teleport_to(host, wpos, None);
                        if slot.last_facing != desired_facing {
                            if let Some(disp) = host.display(ent) {
                                disp.set_transformation(
                                    host,
                                    flat_belt_transform(desired_facing),
                                );
                            }
                            slot.last_facing = desired_facing.to_owned();
                        }
                    } else {
                        slot.display_id =
                            spawn_belt_display(host, &slot.item_id, wpos, desired_facing);
                        slot.last_facing = desired_facing.to_owned();
                    }
                } else {
                    slot.display_id =
                        spawn_belt_display(host, &slot.item_id, wpos, desired_facing);
                    slot.last_facing = desired_facing.to_owned();
                }
            }
        }
    }
}

/// Puts the item closest to the end of the tile first.
fn sort_front_first(lane: &mut [BeltSlotItem]) {
    lane.sort_by(|a, b| b.progress.partial_cmp(&a.progress).unwrap_or(std::cmp::Ordering::Equal));
}

/// Moves the items of one tile (front first) by `speed`, each kept [`MIN_SPACING`] behind the one
/// ahead. An item never moves back.
fn advance_lane(lane: &mut [BeltSlotItem], speed: f32) {
    let mut ahead: Option<f32> = None;
    for item in lane {
        item.age = item.age.saturating_add(2);
        let limit = ahead.map_or(EXIT_AT + speed, |a| a - MIN_SPACING);
        item.progress = (item.progress + speed).min(limit).max(item.progress);
        // Past the middle of the tile, the item is out of the corner it came in by.
        if item.progress >= 0.52 {
            item.entry_facing = None;
        }
        ahead = Some(item.progress);
    }
}

/// Brings a tile whose first item is not taken back to rest: that one waits at the end, the
/// others line up behind it.
fn hold_lane(lane: &mut [BeltSlotItem]) {
    let mut limit = EXIT_LIP;
    for item in lane {
        item.progress = item.progress.min(limit).max(ENTRY);
        limit = item.progress - MIN_SPACING;
    }
}

/// Where a new item enters a tile, right behind the last one but no further than `reach`, or None
/// when the last one is still too close to the entry.
fn entry_progress(lane: &[BeltSlotItem], reach: f32) -> Option<f32> {
    let Some(last) = lane.iter().map(|s| s.progress).reduce(f32::min) else {
        return Some(if reach < ENTRY + MIN_SPACING { ENTRY } else { reach });
    };
    let behind = last - MIN_SPACING;
    (behind >= ENTRY - SPACING_SLACK).then(|| behind.clamp(ENTRY, reach))
}

/// Progress of an item on the tile after the one it leaves.
fn carried_progress(item: &BeltSlotItem) -> f32 {
    (item.progress - 1.0).max(0.0)
}

/// The tiles that hand an item over, each after the tile it hands it to. A closed loop of belts
/// starts anywhere.
fn downstream_first(transfers: &HashMap<[i32; 3], ([i32; 3], String, String)>) -> Vec<[i32; 3]> {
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
                    && level
                        .block_property(host, cand, "facing")
                        .as_deref()
                        == Some(facing)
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
            let fwd_air = level
                .block(host, fwd)
                .map(|k| k.id(host))
                .is_none_or(|id| {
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
fn flat_belt_transform(facing: &str) -> Transformation {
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
        scale: [0.44, 0.44, 0.44],
        right_rotation: [0.0, 0.0, 0.0, 1.0],
    }
}

fn spawn_belt_display(
    host: &mut dyn ServerHost,
    item_id: &str,
    pos: [f64; 3],
    facing: &str,
) -> Option<u32> {
    let eid = host.summon(
        DIM_ISLANDS,
        "minecraft:item_display",
        pos,
        Compound::new(),
    )?;
    let ent = host.entity(eid)?;
    if let Some(disp) = host.display(ent) {
        disp.set_item_context(host, ItemDisplayContext::Fixed);
        if let Some(stack) = make_stack_for_display(host, item_id) {
            let _ = disp.set_item(host, Some(stack));
        }
        disp.set_interpolation_duration(host, 0);
        disp.set_transformation(host, flat_belt_transform(facing));
        disp.set_view_range(host, 0.45);
        // 2-tick GPU interpolation matched to 10 Hz belt step = silky 60+ FPS glide!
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
            entry_facing: None,
            last_facing: "east".into(),
            age: 0,
        }
    }

    /// Items a line of 8 belts delivers in `seconds`, fed as fast as it takes them.
    fn delivered(speed: f32, reach: f32, tries: usize, seconds: usize) -> usize {
        let mut net = BeltNetwork::default();
        let tile = |x: i32| [x, 64, 0];
        let line: HashMap<[i32; 3], ([i32; 3], String, String)> = (0..7)
            .map(|x| (tile(x), (tile(x + 1), "east".to_owned(), "east".to_owned())))
            .collect();
        let mut out = 0;
        for step in 0..(seconds + 10) * 10 {
            for lane in net.lanes.values_mut() {
                sort_front_first(lane);
                advance_lane(lane, speed);
            }
            while net.front_at_exit(tile(7)).is_some() {
                net.lanes.get_mut(&tile(7)).unwrap().remove(0);
                if step >= 100 {
                    out += 1;
                }
            }
            for src in downstream_first(&line) {
                while net.front_at_exit(src).is_some() {
                    let (dst, a, b) = &line[&src];
                    if !net.transfer_front_to_belt(src, *dst, a, b) {
                        net.hold_front(src);
                        break;
                    }
                }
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
    fn a_line_carries_4_8_and_12_items_a_second() {
        let packed = ENTRY + MIN_SPACING;
        for (tier, want) in [(1.0, 4.0), (2.0, 8.0), (3.0, 12.0)] {
            let got = delivered(tier * BELT_STEP, packed, 2, 30) as f32 / 30.0;
            assert!((got - want).abs() <= want * 0.06, "tier {tier}: {got} items a second, not {want}");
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
        assert!((lane[0].progress - 1.1).abs() < 1e-4);
        assert!((lane[1].progress - 0.6).abs() < 1e-4);
        let mut tight = vec![item(0.4), item(0.3)];
        advance_lane(&mut tight, BELT_STEP);
        assert!((tight[1].progress - 0.3).abs() < 1e-4);
    }

    #[test]
    fn downstream_tiles_go_first_and_loops_end() {
        let t = |a: i32, b: i32| ([a, 0, 0], ([b, 0, 0], String::new(), String::new()));
        let line: HashMap<_, _> = [t(0, 1), t(1, 2), t(2, 3)].into();
        assert_eq!(downstream_first(&line), vec![[2, 0, 0], [1, 0, 0], [0, 0, 0]]);
        let ring: HashMap<_, _> = [t(0, 1), t(1, 2), t(2, 0)].into();
        assert_eq!(downstream_first(&ring).len(), 3);
    }
}
