//! Dynamic `184×184` Island Slot Manager (`ADR-0010`) for `minecraft:overworld` (Map Îles).
//!
//! Guarantees:
//! - Islands are loaded ONLY while at least one member (Owner or Co-op) is online on the server
//!   (whether standing on their island, in Hub, or exploring The Wilds).
//! - When the last online member disconnects, a **30-second grace timer** (`600` ticks) starts:
//!   - Reconnecting within 30 s cancels the unload instantly with zero I/O.
//!   - Non-member visitors standing on the island receive a neutral, gameplay-appropriate notice
//!     immediately and are cleanly returned to their own `/home` (or `/hub`) right before wiping.
//! - **Dense cluster packing**: Newly loaded islands are placed on the free `(slot_x, slot_z)`
//!   cell maximizing 4-neighbor cardinal adjacency to currently loaded islands (tie-break closest
//!   to `(0, 0)`), ensuring every player is always surrounded by live neighbors reachable by bridge!

use crate::island_store::SlotCoord;
use std::collections::{HashMap, HashSet};

/// 30-second unload grace period (`30 s * 20 TPS = 600 ticks`).
pub const ISLAND_UNLOAD_GRACE_TICKS: u64 = 600;

/// Natural, non-technical notice delivered to visitors when an island's owner leaves.
pub const VISITOR_OWNER_LEFT_MSG: &str =
    "Le propriétaire a quitté son île — retour sur la vôtre dans 30 s.";

/// Natural notice delivered when a visitor is teleported back as the island closes.
pub const VISITOR_RETURNED_HOME_MSG: &str =
    "L'île visitée est désormais fermée — vous avez été ramené chez vous.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotLifecycle {
    /// Snapshot or fresh starter is being written onto this slot (spawn chunks prioritized).
    Loading,
    /// Fully loaded and actively simulated.
    Active,
    /// Loaded on-demand strictly for Admin offline inspection (`ADR-0021`):
    /// simulation & 8h offline catchup are PAUSED; read-only unless Admin Edit Override is active.
    StaffInspection,
    /// Last online member disconnected; waiting `ISLAND_UNLOAD_GRACE_TICKS` before snapshotting & wiping.
    GracePeriod {
        expires_at_tick: u64,
        warned_visitors: HashSet<u128>,
    },
    /// Snapshot & zero-residue air wipe currently running inside `level_tick_post`.
    Unloading,
}

#[derive(Clone, Debug)]
pub struct ActiveSlotEntry {
    pub island_id: String,
    pub slot: SlotCoord,
    pub lifecycle: SlotLifecycle,
    pub spawn_ready: bool,
    pub online_members: HashSet<String>,
    /// Staff UUIDs currently inspecting this island (`StaffInspection` or inspecting an active slot).
    pub inspection_staff: HashSet<u128>,
    /// Set to `true` if an Admin modified blocks via `Edit Override` while in `StaffInspection`
    /// (ensures changes persist on unload while untouched inspections wipe without touching SQLite).
    pub dirty_via_override: bool,
    /// Players waiting to be teleported onto this slot as soon as spawn chunks are ready.
    pub pending_spawn_players: Vec<u128>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireOutcome {
    /// Island is already loaded on `slot` (any running grace timer was cancelled).
    AlreadyLoaded { slot: SlotCoord, ready: bool },
    /// Island was allocated a fresh cluster `slot` and needs an `IslandLoadJob`.
    NeedsLoad { slot: SlotCoord },
    /// Island is currently mid-unload; caller should re-acquire once wipe completes.
    WaitForUnload { slot: SlotCoord },
}

#[derive(Default)]
pub struct SlotManager {
    coord_to_island: HashMap<SlotCoord, String>,
    entries: HashMap<String, ActiveSlotEntry>,
}

impl SlotManager {
    pub fn active_count(&self) -> usize {
        self.entries.len()
    }

    pub fn slot_for_island(&self, island_id: &str) -> Option<SlotCoord> {
        self.entries.get(island_id).map(|e| e.slot)
    }

    #[allow(dead_code)]
    pub fn entry(&self, island_id: &str) -> Option<&ActiveSlotEntry> {
        self.entries.get(island_id)
    }

    pub fn entry_mut(&mut self, island_id: &str) -> Option<&mut ActiveSlotEntry> {
        self.entries.get_mut(island_id)
    }

    pub fn island_at_slot(&self, slot: SlotCoord) -> Option<&str> {
        self.coord_to_island.get(&slot).map(String::as_str)
    }

    pub fn island_at_world_pos(&self, pos: [i32; 3]) -> Option<(&str, SlotCoord)> {
        let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
        self.coord_to_island
            .get(&slot)
            .map(|id| (id.as_str(), slot))
    }

    /// Returns whether this island's 3×3 spawn deck is placed and safe to stand on (not unloading).
    pub fn is_spawn_ready(&self, island_id: &str) -> bool {
        self.entries
            .get(island_id)
            .is_some_and(|e| e.spawn_ready && !matches!(e.lifecycle, SlotLifecycle::Unloading))
    }

    #[allow(dead_code)]
    pub fn is_island_ready(&self, island_id: &str) -> bool {
        self.entries.get(island_id).is_some_and(|e| {
            matches!(
                e.lifecycle,
                SlotLifecycle::Active
                    | SlotLifecycle::StaffInspection
                    | SlotLifecycle::GracePeriod { .. }
            )
        })
    }

    /// Returns `true` when `island_id` currently occupies any slot in `minecraft:overworld`.
    pub fn is_slot_loaded_any(&self, island_id: &str) -> bool {
        self.entries.contains_key(island_id)
    }

    /// Returns `true` when `island_id` is loaded strictly in paused `StaffInspection` mode.
    pub fn is_slot_inspecting(&self, island_id: &str) -> bool {
        self.entries.get(island_id).is_some_and(|e| {
            e.lifecycle == SlotLifecycle::StaffInspection
                || (e.lifecycle == SlotLifecycle::Loading
                    && e.online_members.is_empty()
                    && !e.inspection_staff.is_empty())
        })
    }

    /// Marks an inspected island dirty when an Admin intentionally mutates blocks via `Edit Override`.
    pub fn mark_inspection_dirty(&mut self, island_id: &str) {
        if let Some(entry) = self.entries.get_mut(island_id) {
            entry.dirty_via_override = true;
        }
    }

    /// Returns `true` ONLY when `slot` is fully loaded AND actively inhabited (`SlotLifecycle::Active`).
    /// Returns `false` during `Loading`, `GracePeriod` (0 members online -> simulation paused!), and `Unloading`.
    pub fn is_slot_strictly_active(&self, slot: SlotCoord) -> bool {
        self.coord_to_island
            .get(&slot)
            .and_then(|id| self.entries.get(id))
            .is_some_and(|e| e.lifecycle == SlotLifecycle::Active)
    }

    /// Returns `true` when `slot` is currently `Loading` or `Unloading` (must evacuate visitors & block edits).
    #[allow(dead_code)]
    pub fn is_slot_transitioning(&self, slot: SlotCoord) -> bool {
        self.coord_to_island
            .get(&slot)
            .and_then(|id| self.entries.get(id))
            .is_some_and(|e| matches!(e.lifecycle, SlotLifecycle::Loading | SlotLifecycle::Unloading))
    }

    /// Returns all slots that are actively simulating (`SlotLifecycle::Active` ONLY — pauses during `GracePeriod`).
    pub fn all_simulating_slots(&self) -> Vec<(String, SlotCoord)> {
        self.entries
            .values()
            .filter(|e| e.lifecycle == SlotLifecycle::Active)
            .map(|e| (e.island_id.clone(), e.slot))
            .collect()
    }

    pub fn all_active_slots(&self) -> Vec<(String, SlotCoord)> {
        self.entries
            .values()
            .filter(|e| {
                matches!(
                    e.lifecycle,
                    SlotLifecycle::Active | SlotLifecycle::GracePeriod { .. }
                )
            })
            .map(|e| (e.island_id.clone(), e.slot))
            .collect()
    }

    /// Selects the free `(slot_x, slot_z)` cell maximizing 4-neighbor cardinal adjacency to
    /// currently occupied slots, breaking ties by minimal squared distance to `(0, 0)`.
    pub fn allocate_best_cluster_slot(&self) -> SlotCoord {
        if self.coord_to_island.is_empty() {
            return SlotCoord::new(0, 0);
        }

        let mut candidates: HashSet<SlotCoord> = HashSet::new();
        for &occupied in self.coord_to_island.keys() {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let c = SlotCoord::new(occupied.x + dx, occupied.z + dz);
                if !self.coord_to_island.contains_key(&c) {
                    candidates.insert(c);
                }
            }
        }

        let mut best: Option<(u8, i64, i32, i32, SlotCoord)> = None;
        for c in candidates {
            let mut adj = 0u8;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if self
                    .coord_to_island
                    .contains_key(&SlotCoord::new(c.x + dx, c.z + dz))
                {
                    adj += 1;
                }
            }
            let dist2 = i64::from(c.x) * i64::from(c.x) + i64::from(c.z) * i64::from(c.z);
            let better = match best {
                None => true,
                Some((b_adj, b_dist2, b_x, b_z, _)) => {
                    adj > b_adj
                        || (adj == b_adj
                            && (dist2 < b_dist2
                                || (dist2 == b_dist2
                                    && (c.x < b_x || (c.x == b_x && c.z < b_z)))))
                }
            };
            if better {
                best = Some((adj, dist2, c.x, c.z, c));
            }
        }

        best.map(|(_, _, _, _, c)| c)
            .unwrap_or_else(|| SlotCoord::new(0, 0))
    }

    /// Registers an online member for `island_id`, allocating a dense cluster slot if unloaded
    /// or cancelling any pending 30-second grace timer if already loaded.
    pub fn acquire_for_member(
        &mut self,
        island_id: &str,
        member_uuid: &str,
        player_uuid_u128: Option<u128>,
    ) -> AcquireOutcome {
        if let Some(entry) = self.entries.get_mut(island_id) {
            entry.online_members.insert(member_uuid.to_owned());
            match entry.lifecycle {
                SlotLifecycle::GracePeriod { .. } | SlotLifecycle::StaffInspection => {
                    let was_inspection = entry.lifecycle == SlotLifecycle::StaffInspection;
                    entry.lifecycle = SlotLifecycle::Active;
                    log::info!(
                        "baf2 slot_manager: {} -> Active for island {} on slot ({}, {})",
                        if was_inspection {
                            "promoted StaffInspection"
                        } else {
                            "cancelled 30s grace unload"
                        },
                        island_id,
                        entry.slot.x,
                        entry.slot.z
                    );
                    AcquireOutcome::AlreadyLoaded {
                        slot: entry.slot,
                        ready: true,
                    }
                }
                SlotLifecycle::Active => AcquireOutcome::AlreadyLoaded {
                    slot: entry.slot,
                    ready: true,
                },
                SlotLifecycle::Loading => {
                    if let Some(uid) = player_uuid_u128
                        && !entry.pending_spawn_players.contains(&uid)
                    {
                        entry.pending_spawn_players.push(uid);
                    }
                    AcquireOutcome::AlreadyLoaded {
                        slot: entry.slot,
                        ready: false,
                    }
                }
                SlotLifecycle::Unloading => {
                    if let Some(uid) = player_uuid_u128
                        && !entry.pending_spawn_players.contains(&uid)
                    {
                        entry.pending_spawn_players.push(uid);
                    }
                    AcquireOutcome::WaitForUnload { slot: entry.slot }
                }
            }
        } else {
            let slot = self.allocate_best_cluster_slot();
            let mut online_members = HashSet::new();
            online_members.insert(member_uuid.to_owned());
            let mut pending_spawn_players = Vec::new();
            if let Some(uid) = player_uuid_u128 {
                pending_spawn_players.push(uid);
            }
            self.coord_to_island.insert(slot, island_id.to_owned());
            self.entries.insert(
                island_id.to_owned(),
                ActiveSlotEntry {
                    island_id: island_id.to_owned(),
                    slot,
                    lifecycle: SlotLifecycle::Loading,
                    spawn_ready: false,
                    online_members,
                    inspection_staff: HashSet::new(),
                    dirty_via_override: false,
                    pending_spawn_players,
                },
            );
            log::info!(
                "baf2 slot_manager: allocated cluster slot ({}, {}) for island {} (active={})",
                slot.x,
                slot.z,
                island_id,
                self.entries.len()
            );
            AcquireOutcome::NeedsLoad { slot }
        }
    }

    /// Acquires `island_id` for an Admin teleport inspection (`ADR-0021`):
    /// - If the island is already `Active` or `GracePeriod`, leaves its live lifecycle intact and
    ///   registers `staff_uuid` as an inspector so it will not wipe under the Admin's feet.
    /// - If offline, allocates a cluster slot in `Loading` (transitioning to paused `StaffInspection`
    ///   once load completes — zero simulation, zero 8h offline catchup!).
    pub fn acquire_for_staff_inspection(
        &mut self,
        island_id: &str,
        staff_uuid: u128,
    ) -> AcquireOutcome {
        if let Some(entry) = self.entries.get_mut(island_id) {
            entry.inspection_staff.insert(staff_uuid);
            match entry.lifecycle {
                SlotLifecycle::Active
                | SlotLifecycle::StaffInspection
                | SlotLifecycle::GracePeriod { .. } => AcquireOutcome::AlreadyLoaded {
                    slot: entry.slot,
                    ready: true,
                },
                SlotLifecycle::Loading => {
                    if !entry.pending_spawn_players.contains(&staff_uuid) {
                        entry.pending_spawn_players.push(staff_uuid);
                    }
                    AcquireOutcome::AlreadyLoaded {
                        slot: entry.slot,
                        ready: false,
                    }
                }
                SlotLifecycle::Unloading => AcquireOutcome::WaitForUnload { slot: entry.slot },
            }
        } else {
            let slot = self.allocate_best_cluster_slot();
            let mut inspection_staff = HashSet::new();
            inspection_staff.insert(staff_uuid);
            self.coord_to_island.insert(slot, island_id.to_owned());
            self.entries.insert(
                island_id.to_owned(),
                ActiveSlotEntry {
                    island_id: island_id.to_owned(),
                    slot,
                    lifecycle: SlotLifecycle::Loading,
                    spawn_ready: false,
                    online_members: HashSet::new(),
                    inspection_staff,
                    dirty_via_override: false,
                    pending_spawn_players: vec![staff_uuid],
                },
            );
            log::info!(
                "baf2 slot_manager: allocated StaffInspection slot ({}, {}) for offline island {} (active={})",
                slot.x,
                slot.z,
                island_id,
                self.entries.len()
            );
            AcquireOutcome::NeedsLoad { slot }
        }
    }

    /// Reconciles active Staff inspectors standing on `DIM_ISLANDS` slots.
    /// Returns `(island_id, slot, wipe_only)` for any `StaffInspection` (or inspection-only `Loading`)
    /// island whose last Admin has left, transitioning it cleanly to `SlotLifecycle::Unloading`.
    pub fn sync_staff_inspectors(
        &mut self,
        present_by_island: &HashMap<String, HashSet<u128>>,
    ) -> Vec<(String, SlotCoord, bool)> {
        let mut to_unload = Vec::new();
        for entry in self.entries.values_mut() {
            if entry.inspection_staff.is_empty() {
                continue;
            }
            // While Loading and spawn isn't ready yet, keep waiting Admins attached!
            if entry.lifecycle == SlotLifecycle::Loading && !entry.spawn_ready {
                entry.inspection_staff.retain(|uid| {
                    present_by_island
                        .values()
                        .any(|set| set.contains(uid))
                        || entry.pending_spawn_players.contains(uid)
                });
            } else {
                let present = present_by_island.get(&entry.island_id);
                entry
                    .inspection_staff
                    .retain(|uid| present.is_some_and(|set| set.contains(uid)));
            }
            if entry.inspection_staff.is_empty() && entry.online_members.is_empty() {
                match entry.lifecycle {
                    SlotLifecycle::StaffInspection => {
                        let wipe_only = !entry.dirty_via_override;
                        entry.lifecycle = SlotLifecycle::Unloading;
                        entry.spawn_ready = false;
                        log::info!(
                            "baf2 slot_manager: last Admin left StaffInspection island {} -> unloading (wipe_only={})",
                            entry.island_id,
                            wipe_only
                        );
                        to_unload.push((entry.island_id.clone(), entry.slot, wipe_only));
                    }
                    SlotLifecycle::Loading => {
                        entry.lifecycle = SlotLifecycle::Unloading;
                        entry.spawn_ready = false;
                        to_unload.push((entry.island_id.clone(), entry.slot, true));
                    }
                    _ => {}
                }
            }
        }
        to_unload
    }

    /// Removes `staff_uuid` from any `inspection_staff` set (e.g. on logout or `/staff off`).
    pub fn remove_staff_inspector(&mut self, staff_uuid: u128) -> Vec<(String, SlotCoord, bool)> {
        let mut to_unload = Vec::new();
        for entry in self.entries.values_mut() {
            entry.pending_spawn_players.retain(|&u| u != staff_uuid);
            if entry.inspection_staff.remove(&staff_uuid)
                && entry.inspection_staff.is_empty()
                && entry.online_members.is_empty()
            {
                match entry.lifecycle {
                    SlotLifecycle::StaffInspection => {
                        let wipe_only = !entry.dirty_via_override;
                        entry.lifecycle = SlotLifecycle::Unloading;
                        entry.spawn_ready = false;
                        to_unload.push((entry.island_id.clone(), entry.slot, wipe_only));
                    }
                    SlotLifecycle::Loading => {
                        entry.lifecycle = SlotLifecycle::Unloading;
                        entry.spawn_ready = false;
                        to_unload.push((entry.island_id.clone(), entry.slot, true));
                    }
                    _ => {}
                }
            }
        }
        to_unload
    }

    /// Marks an island's load job as complete (or spawn-ready) and drains queued players waiting to land.
    /// Inspection-only loads (0 online members, >= 1 inspecting Staff) enter paused `StaffInspection`.
    pub fn mark_active(&mut self, island_id: &str) -> Vec<u128> {
        let Some(entry) = self.entries.get_mut(island_id) else {
            return Vec::new();
        };
        if entry.lifecycle == SlotLifecycle::Loading {
            if entry.online_members.is_empty() && !entry.inspection_staff.is_empty() {
                entry.lifecycle = SlotLifecycle::StaffInspection;
            } else {
                entry.lifecycle = SlotLifecycle::Active;
            }
        }
        entry.spawn_ready = true;
        std::mem::take(&mut entry.pending_spawn_players)
    }

    /// Marks the 3×3 spawn deck as ready and drains waiting players before outer chunks finish.
    pub fn drain_pending_spawns(&mut self, island_id: &str) -> Vec<u128> {
        self.entries
            .get_mut(island_id)
            .map(|e| {
                e.spawn_ready = true;
                std::mem::take(&mut e.pending_spawn_players)
            })
            .unwrap_or_default()
    }

    /// Removes `member_uuid` from every loaded island they belonged to.
    /// - Islands in `Active` enter the 30-second grace timer (`entered_grace`).
    /// - Islands still in `Loading` NEVER enter `GracePeriod` (avoiding partial snapshot overwrite of SQLite!):
    ///   they transition directly to `Unloading` (`aborted_loading`) so the caller cancels the load job & wipes cleanly.
    pub fn member_disconnected_with_aborts(
        &mut self,
        member_uuid: &str,
        current_tick: u64,
    ) -> (Vec<(String, SlotCoord)>, Vec<(String, SlotCoord)>) {
        let mut entered_grace = Vec::new();
        let mut aborted_loading = Vec::new();
        for entry in self.entries.values_mut() {
            if entry.online_members.remove(member_uuid) && entry.online_members.is_empty() {
                match entry.lifecycle {
                    SlotLifecycle::Active => {
                        entry.lifecycle = SlotLifecycle::GracePeriod {
                            expires_at_tick: current_tick.saturating_add(ISLAND_UNLOAD_GRACE_TICKS),
                            warned_visitors: HashSet::new(),
                        };
                        log::info!(
                            "baf2 slot_manager: last member left island {} on slot ({}, {}) -> 30s grace timer",
                            entry.island_id,
                            entry.slot.x,
                            entry.slot.z
                        );
                        entered_grace.push((entry.island_id.clone(), entry.slot));
                    }
                    SlotLifecycle::Loading => {
                        entry.lifecycle = SlotLifecycle::Unloading;
                        entry.spawn_ready = false;
                        log::info!(
                            "baf2 slot_manager: last member left island {} while Loading on slot ({}, {}) -> aborting load & wiping",
                            entry.island_id,
                            entry.slot.x,
                            entry.slot.z
                        );
                        aborted_loading.push((entry.island_id.clone(), entry.slot));
                    }
                    _ => {}
                }
            }
        }
        (entered_grace, aborted_loading)
    }

    #[allow(dead_code)]
    pub fn member_disconnected(
        &mut self,
        member_uuid: &str,
        current_tick: u64,
    ) -> Vec<(String, SlotCoord)> {
        self.member_disconnected_with_aborts(member_uuid, current_tick).0
    }

    /// Reverts a failed unload back to `GracePeriod` (retry in 10 s) so a transient SQLite failure
    /// NEVER deadlocks a slot permanently in `SlotLifecycle::Unloading` (`P0-05`).
    pub fn retry_failed_unload_in_grace(&mut self, island_id: &str, current_tick: u64) {
        if let Some(entry) = self.entries.get_mut(island_id)
            && entry.lifecycle == SlotLifecycle::Unloading
        {
            if entry.online_members.is_empty() {
                entry.lifecycle = SlotLifecycle::GracePeriod {
                    expires_at_tick: current_tick.saturating_add(200),
                    warned_visitors: HashSet::new(),
                };
            } else {
                entry.lifecycle = SlotLifecycle::Active;
            }
        }
    }

    /// Returns islands currently in `GracePeriod` whose timer has expired and should now snapshot & wipe.
    /// If an Admin is currently inspecting the island when the 30s grace timer expires, transitions it
    /// to `StaffInspection` with `dirty_via_override = true` so the owner's edits are preserved until
    /// the Admin finishes and leaves cleanly.
    pub fn take_expired_grace_islands(&mut self, current_tick: u64) -> Vec<(String, SlotCoord)> {
        let mut due = Vec::new();
        for entry in self.entries.values_mut() {
            if let SlotLifecycle::GracePeriod {
                expires_at_tick, ..
            } = entry.lifecycle
                && current_tick >= expires_at_tick
                && entry.online_members.is_empty()
            {
                if !entry.inspection_staff.is_empty() {
                    entry.lifecycle = SlotLifecycle::StaffInspection;
                    entry.dirty_via_override = true;
                } else {
                    entry.lifecycle = SlotLifecycle::Unloading;
                    due.push((entry.island_id.clone(), entry.slot));
                }
            }
        }
        due
    }

    /// Returns all currently active/grace/unloading slots `(island_id, SlotCoord)` for graceful
    /// shutdown flush so an island mid-unload is NEVER skipped on restart (`P0-01`).
    /// Clean read-only `StaffInspection` slots are excluded so shutting down never alters untouched
    /// offline islands; `dirty_via_override` inspections ARE included so Admin edits persist.
    pub fn active_islands_snapshot(&self) -> Vec<(String, SlotCoord)> {
        self.entries
            .values()
            .filter(|e| {
                matches!(
                    e.lifecycle,
                    SlotLifecycle::Active | SlotLifecycle::GracePeriod { .. } | SlotLifecycle::Unloading
                ) || (e.lifecycle == SlotLifecycle::StaffInspection && e.dirty_via_override)
            })
            .map(|e| (e.island_id.clone(), e.slot))
            .collect()
    }

    /// Returns all slots currently in `GracePeriod` (for warning visitors who wander onto them).
    pub fn grace_slots(&self) -> Vec<(String, SlotCoord, u64)> {
        self.entries
            .values()
            .filter_map(|e| match e.lifecycle {
                SlotLifecycle::GracePeriod {
                    expires_at_tick, ..
                } => Some((e.island_id.clone(), e.slot, expires_at_tick)),
                _ => None,
            })
            .collect()
    }

    /// Marks `visitor_uuid` as already notified for an island in `GracePeriod`; returns `true`
    /// if this is the first notification (caller should send `VISITOR_OWNER_LEFT_MSG`).
    pub fn mark_visitor_warned(&mut self, island_id: &str, visitor_uuid: u128) -> bool {
        if let Some(entry) = self.entries.get_mut(island_id)
            && let SlotLifecycle::GracePeriod {
                warned_visitors, ..
            } = &mut entry.lifecycle
        {
            return warned_visitors.insert(visitor_uuid);
        }
        false
    }

    /// Forces an active, grace, or loading island into `SlotLifecycle::Unloading` for administrative
    /// unload or rollback. Clears `online_members` and `pending_spawn_players` so `finish_unload`
    /// releases the slot cleanly instead of immediately re-loading on the same tick while players
    /// have already been evacuated to Hub. Returns `(slot, was_loading)` if transition occurred.
    pub fn mark_force_unloading(&mut self, island_id: &str) -> Option<(SlotCoord, bool)> {
        let entry = self.entries.get_mut(island_id)?;
        if entry.lifecycle == SlotLifecycle::Unloading {
            return None;
        }
        let was_loading = entry.lifecycle == SlotLifecycle::Loading;
        entry.lifecycle = SlotLifecycle::Unloading;
        entry.spawn_ready = false;
        entry.online_members.clear();
        entry.inspection_staff.clear();
        entry.pending_spawn_players.clear();
        Some((entry.slot, was_loading))
    }

    /// Releases the slot after zero-residue wipe completes.
    /// Returns any members who reconnected while unloading so the caller can immediately reload them.
    pub fn finish_unload(&mut self, island_id: &str) -> (Option<SlotCoord>, Vec<(String, Vec<u128>)>) {
        let Some(entry) = self.entries.remove(island_id) else {
            return (None, Vec::new());
        };
        self.coord_to_island.remove(&entry.slot);
        let requeue = if !entry.online_members.is_empty() {
            entry
                .online_members
                .into_iter()
                .map(|m| (m, entry.pending_spawn_players.clone()))
                .collect()
        } else {
            Vec::new()
        };
        log::info!(
            "baf2 slot_manager: freed slot ({}, {}) after unloading island {} (active={})",
            entry.slot.x,
            entry.slot.z,
            island_id,
            self.entries.len()
        );
        (Some(entry.slot), requeue)
    }

    /// Drops every loaded slot mapping immediately (used during atomic full world reset / restore
    /// after all online players have been disconnected cleanly).
    pub fn clear_all(&mut self) -> Vec<SlotCoord> {
        let slots: Vec<SlotCoord> = self.coord_to_island.keys().copied().collect();
        self.coord_to_island.clear();
        self.entries.clear();
        slots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_cluster_packing_keeps_every_new_island_adjacent_to_loaded_neighbors() {
        let mut mgr = SlotManager::default();

        // 1st island at (0, 0)
        let r1 = mgr.acquire_for_member("isl_1", "u1", None);
        assert_eq!(r1, AcquireOutcome::NeedsLoad { slot: SlotCoord::new(0, 0) });
        mgr.mark_active("isl_1");

        // 2nd island must be cardinally adjacent to (0, 0)
        let AcquireOutcome::NeedsLoad { slot: s2 } = mgr.acquire_for_member("isl_2", "u2", None) else {
            panic!("expected NeedsLoad");
        };
        assert_eq!(s2.x.abs() + s2.z.abs(), 1, "2nd island must touch 1st island");
        mgr.mark_active("isl_2");

        // 3rd island touches (0,0) or s2
        let AcquireOutcome::NeedsLoad { slot: s3 } = mgr.acquire_for_member("isl_3", "u3", None) else {
            panic!("expected NeedsLoad");
        };
        mgr.mark_active("isl_3");

        // 4th island MUST pick the corner closing a 2x2 cluster (2 cardinal neighbors!)
        let AcquireOutcome::NeedsLoad { slot: s4 } = mgr.acquire_for_member("isl_4", "u4", None) else {
            panic!("expected NeedsLoad");
        };
        let neighbors_4 = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .filter(|(dx, dz)| mgr.island_at_slot(SlotCoord::new(s4.x + dx, s4.z + dz)).is_some())
            .count();
        assert!(
            neighbors_4 >= 2 || (s3.x == -s2.x && s3.z == -s2.z),
            "4th island should maximize cluster adjacency (got slot {s4:?}, neighbors={neighbors_4})"
        );
    }

    #[test]
    fn grace_period_cancels_on_reconnect_and_frees_slot_on_expiry() {
        let mut mgr = SlotManager::default();
        let AcquireOutcome::NeedsLoad { slot } = mgr.acquire_for_member("isl_a", "owner_a", Some(7))
        else {
            panic!("expected NeedsLoad");
        };
        assert!(!mgr.is_spawn_ready("isl_a"), "must hover/guard player until 3x3 spawn chunks finish");
        assert_eq!(mgr.drain_pending_spawns("isl_a"), vec![7]);
        assert!(mgr.is_spawn_ready("isl_a"), "3x3 spawn ready releases player immediately");
        mgr.mark_active("isl_a");

        // Coop joins -> owner leaves -> island MUST stay active because coop is still online!
        let coop_acq = mgr.acquire_for_member("isl_a", "coop_b", None);
        assert_eq!(coop_acq, AcquireOutcome::AlreadyLoaded { slot, ready: true });
        assert!(mgr.member_disconnected("owner_a", 100).is_empty());

        // Coop leaves -> enters 30s grace period (600 ticks)
        let entered = mgr.member_disconnected("coop_b", 200);
        assert_eq!(entered, vec![("isl_a".to_owned(), slot)]);

        // Reconnect at tick 500 (< 800) cancels unload cleanly
        let re = mgr.acquire_for_member("isl_a", "owner_a", None);
        assert_eq!(re, AcquireOutcome::AlreadyLoaded { slot, ready: true });
        assert!(mgr.take_expired_grace_islands(900).is_empty());

        // Disconnect again at tick 1000 -> expires at tick 1600 -> unload & slot freed!
        mgr.member_disconnected("owner_a", 1000);
        assert!(mgr.take_expired_grace_islands(1599).is_empty());
        let due = mgr.take_expired_grace_islands(1600);
        assert_eq!(due, vec![("isl_a".to_owned(), slot)]);

        let (freed, requeue) = mgr.finish_unload("isl_a");
        assert_eq!(freed, Some(slot));
        assert!(requeue.is_empty());
        assert_eq!(mgr.active_count(), 0);
        assert_eq!(mgr.allocate_best_cluster_slot(), SlotCoord::new(0, 0));
    }

    #[test]
    fn disconnect_during_loading_aborts_without_grace_and_failed_unload_retries_safely() {
        let mut mgr = SlotManager::default();
        let AcquireOutcome::NeedsLoad { slot } = mgr.acquire_for_member("isl_load", "u1", Some(1))
        else {
            panic!("expected NeedsLoad");
        };
        assert!(!mgr.is_slot_strictly_active(slot));
        assert!(mgr.is_slot_transitioning(slot));
        let (grace, aborted) = mgr.member_disconnected_with_aborts("u1", 50);
        assert!(grace.is_empty(), "Loading slot must NEVER enter GracePeriod");
        assert_eq!(aborted, vec![("isl_load".to_owned(), slot)]);

        // Retry after transient SQLite commit failure breaks permanent Unloading deadlock (`P0-05`)
        mgr.retry_failed_unload_in_grace("isl_load", 60);
        assert!(!mgr.is_slot_transitioning(slot));
        assert!(mgr.take_expired_grace_islands(260).len() == 1);
    }

    #[test]
    fn force_unload_transitions_to_unloading_and_clears_online_members() {
        let mut mgr = SlotManager::default();
        let AcquireOutcome::NeedsLoad { slot } = mgr.acquire_for_member("isl_rb", "owner_1", Some(42))
        else {
            panic!("expected NeedsLoad");
        };
        mgr.mark_active("isl_rb");

        // Admin rollback / force unload must clear members & pending spawns so finish_unload never immediately reloads
        let transitioned = mgr.mark_force_unloading("isl_rb");
        assert_eq!(transitioned, Some((slot, false)));
        assert!(mgr.is_slot_transitioning(slot));
        // Second call while already Unloading is a clean no-op (prevents duplicate unload jobs!)
        assert_eq!(mgr.mark_force_unloading("isl_rb"), None);

        let (freed, requeue) = mgr.finish_unload("isl_rb");
        assert_eq!(freed, Some(slot));
        assert!(requeue.is_empty(), "force unload must not auto-requeue evacuated members");
        assert_eq!(mgr.active_count(), 0);
    }

    #[test]
    fn staff_inspection_pauses_sim_promotes_on_member_and_wipes_clean_when_untouched() {
        let mut mgr = SlotManager::default();
        let AcquireOutcome::NeedsLoad { slot } = mgr.acquire_for_staff_inspection("isl_off", 99)
        else {
            panic!("expected NeedsLoad for offline island");
        };
        assert!(mgr.is_slot_inspecting("isl_off"));
        assert!(!mgr.is_slot_strictly_active(slot));

        // Load finishes -> transitions to paused StaffInspection (0 simulation, 0 shutdown save)
        assert_eq!(mgr.mark_active("isl_off"), vec![99]);
        assert!(mgr.is_slot_inspecting("isl_off"));
        assert!(!mgr.is_slot_strictly_active(slot));
        assert!(mgr.all_simulating_slots().is_empty());
        assert!(mgr.active_islands_snapshot().is_empty());

        // Leaving untouched triggers wipe_only = true!
        let unloads = mgr.remove_staff_inspector(99);
        assert_eq!(unloads, vec![("isl_off".to_owned(), slot, true)]);
        mgr.finish_unload("isl_off");
        assert_eq!(mgr.active_count(), 0);

        // Re-inspect + mark dirty via Edit Override -> wipe_only = false (persists Admin edit)
        let AcquireOutcome::NeedsLoad { slot: s2 } = mgr.acquire_for_staff_inspection("isl_off", 77)
        else {
            panic!("expected NeedsLoad");
        };
        mgr.mark_active("isl_off");
        mgr.mark_inspection_dirty("isl_off");
        assert_eq!(mgr.active_islands_snapshot().len(), 1);
        let unloads2 = mgr.remove_staff_inspector(77);
        assert_eq!(unloads2, vec![("isl_off".to_owned(), s2, false)]);
        mgr.finish_unload("isl_off");

        // Member connecting during StaffInspection promotes cleanly to Active without reloading!
        let AcquireOutcome::NeedsLoad { slot: s3 } = mgr.acquire_for_staff_inspection("isl_off", 55)
        else {
            panic!("expected NeedsLoad");
        };
        mgr.mark_active("isl_off");
        let promoted = mgr.acquire_for_member("isl_off", "owner_u", Some(10));
        assert_eq!(promoted, AcquireOutcome::AlreadyLoaded { slot: s3, ready: true });
        assert!(mgr.is_slot_strictly_active(s3));
        assert!(!mgr.is_slot_inspecting("isl_off"));
    }
}
