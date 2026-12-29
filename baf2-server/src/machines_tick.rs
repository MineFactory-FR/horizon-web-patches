//! `Baf2Engine` server & level tick loop (islands, machines, belts, fluids, Wilds).

use super::*;
use horizon_baf2_proto::MachineActivity as Activity;

impl Baf2Engine {
    /// A resident island can still have an unloaded column when the last player
    /// rejoins. Retry only from the same spawn, without bypassing the floor test.
    fn finish_active_home_restores(&self, host: &mut dyn ServerHost, level: LevelRef) {
        use player_location::PendingPlayerRestore::ActiveHome;
        let mut rt = self.runtime.lock().unwrap();
        let pending: Vec<_> = rt
            .pending_location_restores
            .iter()
            .filter_map(|(&uid, entry)| matches!(entry, ActiveHome { .. }).then_some(uid))
            .collect();
        for uid in pending {
            let Some(entry @ ActiveHome { .. }) = rt.pending_location_restores.remove(&uid) else {
                continue;
            };
            let ActiveHome {
                ref island_id,
                slot,
                target,
                rot,
                queued_tick,
            } = entry
            else {
                unreachable!()
            };
            let Some(player) = host.player(uid) else {
                continue;
            };
            if rt.player_home_island.get(&uid) != Some(island_id)
                || rt.try_slot_for_player(uid) != Some(slot)
                || !rt.slots.is_slot_strictly_active(slot)
                || player_dim_id(&*host, player) != DIM_ISLANDS
                || self.staff.is_quarantined_staff(uid)
            {
                continue;
            }
            let origin = slot.spawn_pos();
            let Some(current) = EntityRef::from(player).position(&*host) else {
                continue;
            };
            if !player_location::still_at_home_spawn(current, origin) {
                continue;
            }
            if rt.tick.saturating_sub(queued_tick) >= 60 {
                set_toast(
                    &mut rt,
                    uid,
                    "Position indisponible — retour au point d’apparition de l’île.",
                );
                continue;
            }
            let [x, y, z] = target.map(|n| n.floor() as i32);
            if [y - 1, y, y + 1]
                .iter()
                .any(|&h| level.block(&*host, [x, h, z]).is_none())
            {
                rt.pending_location_restores.insert(uid, entry);
                continue;
            }
            let safe = player_location::find_safe_standing_pos(
                &*host,
                level,
                target,
                origin,
                horizon_baf2_proto::ISLAND_BUILD_MIN_Y,
                horizon_baf2_proto::ISLAND_BUILD_MAX_Y,
                Some(slot.bounds_xz()),
                false,
                false,
            );
            if !safe.fell_back
                && EntityRef::from(player).teleport_to_level(host, DIM_ISLANDS, safe.pos, Some(rot))
            {
                let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
                set_toast(&mut rt, uid, "Position reprise sur ton île.");
            } else {
                set_toast(
                    &mut rt,
                    uid,
                    "Position indisponible — retour au point d’apparition de l’île.",
                );
            }
        }
    }

    /// Drives budgeted dynamic island loading (`IslandLoadJob`) and zero-residue unloading
    /// (`IslandUnloadJob`) strictly while `minecraft:overworld` (`DIM_ISLANDS`) is the active level
    /// in place — required by Horizon's `chunk_sections` and `edit_blocks` (`ADR-0010`).
    pub(crate) fn hook_level_tick_post(&self, host: HostSide, event: &mut LevelTickPostEvent) {
        let HostSide::Server(host) = host else {
            return;
        };
        // Keep the sky clear across all dimensions (Islands, Hub, Wilds, Transit): zero rain/thunder.
        if event.level.is_raining(&*host) == Some(true)
            || event.level.weather(&*host).is_some_and(|(r, t)| r > 0.0 || t > 0.0)
        {
            let _ = event.level.set_weather(host, 1_000_000, 0, false, false);
            let _ = event.level.set_weather_levels(host, 0.0, 0.0);
        }
        let dim = level_dim_id(&*host, event.level);
        if is_wilds_dimension(&dim) {
            let mut rt = self.runtime.lock().unwrap();
            let tick = rt.tick;
            land_comets(host, event.level, &dim, &mut rt);
            // P0-13: Run Wilds block-mutating places (gates), events (falling stars, supply drops)
            // and the creatures strictly while the Wilds dimension is the ticking level!
            tick_wilds_level_world(host, &dim, &mut rt, tick);
            return;
        }
        if dim == DIM_HUB {
            // Hub v1: `host.summon(DIM_HUB, ...)` & `host.entity(eid)` ONLY operate while `DIM_HUB`
            // is the active ticking level in place (same Horizon invariant as `P0-13` Wilds).
            let any_in_hub = host
                .players()
                .server_players()
                .iter()
                .any(|&p| player_dim_id(&*host, p) == DIM_HUB);
            let mut rt = self.runtime.lock().unwrap();
            let tick = rt.tick;
            let need_sync = if any_in_hub {
                tick.is_multiple_of(20) || !rt.hub_holograms.all_spawned()
            } else {
                !rt.hub_holograms.is_empty()
            };
            if need_sync {
                if any_in_hub {
                    if rt.hub_leaderboard_cached_tick == 0
                        || tick.saturating_sub(rt.hub_leaderboard_cached_tick) >= 600
                    {
                        if let Some(db) = shared_world_db()
                            && let Ok(rows) = db.leaderboard(10)
                        {
                            rt.hub_leaderboard_cache = rows;
                        }
                        rt.hub_leaderboard_cached_tick = tick.max(1);
                    }
                    let wilds_rem = rt
                        .wilds
                        .as_ref()
                        .map(|w| w.reset_in_secs(world_db::unix_now()))
                        .unwrap_or(10_800);
                    let desired = build_hub_holograms(&rt.hub_leaderboard_cache, wilds_rem);
                    let mut hub_holograms = std::mem::take(&mut rt.hub_holograms);
                    hub_holograms.sync(host, true, desired);
                    rt.hub_holograms = hub_holograms;
                } else {
                    let mut hub_holograms = std::mem::take(&mut rt.hub_holograms);
                    hub_holograms.sync(host, false, Vec::new());
                    rt.hub_holograms = hub_holograms;
                }
            }
            return;
        }
        if dim == horizon_baf2_proto::DIM_ADMIN_LAB {
            self.admin_lab.tick_lab_level(host, event.level, &self.staff);
            return;
        }
        if dim != DIM_ISLANDS {
            return;
        }
        let Some(&ctrl) = TICKET_CONTROLLER.get() else {
            return;
        };
        let level = event.level;
        self.finish_active_home_restores(host, level);

        // 0a. Step the chunk-row island expansions. Here and not in `server_tick`: the engine refuses
        // every block of a level it is not ticking, and the islands are not ticked while everyone
        // is in the Wild. Their ground then waits for somebody to come home.
        let next_job = {
            let mut rt = self.runtime.lock().unwrap();
            if rt.expansion_jobs.is_empty() {
                owed_expansion(&rt)
            } else {
                Some(rt.expansion_jobs.remove(0))
            }
        };
        if let Some(mut job) = next_job {
            let done = world_gen::step_expansion_job(host, level, ctrl, &mut job);
            let mut rt = self.runtime.lock().unwrap();
            if !done {
                rt.expansion_jobs.insert(0, job);
            } else {
                if let Some(p) = rt.island_progress.get_mut(&job.island_id) {
                    p.expanded_tier = p.expanded_tier.max(job.target_tier);
                }
                // A slow terrain job must never replace a newer tier or another island.
                if rt.slots.island_at_slot(job.slot) == Some(job.island_id.as_str())
                    && let Some(tier) = rt.island_progress.get(&job.island_id).map(|p| p.core_tier)
                {
                    evolve_homestead_core_with_relocation(
                        host,
                        level,
                        &mut rt,
                        job.slot.anchor(),
                        tier.max(1),
                    );
                }
                rt.dirty = true;
            }
        }

        // 0. Continuously evacuate any non-member visitor standing inside a Loading or Unloading slot (`P0-04`)!
        {
            let transitioning: Vec<(String, SlotCoord)> = {
                let rt = self.runtime.lock().unwrap();
                rt.load_jobs
                    .iter()
                    .map(|j| (j.island_id.clone(), j.slot))
                    .chain(rt.unload_jobs.iter().map(|j| (j.island_id.clone(), j.slot)))
                    .collect()
            };
            if !transitioning.is_empty() {
                let online = host.players().server_players();
                for p in online {
                    if player_dim_id(&*host, p) != DIM_ISLANDS {
                        continue;
                    }
                    let Some(pos) = EntityRef::from(p).position(&*host) else {
                        continue;
                    };
                    let bp = [
                        pos[0].floor() as i32,
                        pos[1].floor() as i32,
                        pos[2].floor() as i32,
                    ];
                    let uid = p.uuid();
                    let rt = self.runtime.lock().unwrap();
                    let my_isl = rt.player_home_island.get(&uid).cloned();
                    for (t_isl, t_slot) in &transitioning {
                        if t_slot.contains_xz(bp) && my_isl.as_deref() != Some(t_isl.as_str()) {
                            let dest = rt
                                .try_slot_for_player(uid)
                                .filter(|&s| rt.slots.is_slot_strictly_active(s))
                                .map(|s| (DIM_ISLANDS, s.spawn_pos()))
                                .unwrap_or((DIM_HUB, HOME_POS));
                            drop(rt);
                            let _ = p.tell(
                                host,
                                Text::literal(slot_manager::VISITOR_RETURNED_HOME_MSG),
                            );
                            let _ = EntityRef::from(p).teleport_to_level(
                                host,
                                dest.0,
                                dest.1,
                                Some([180.0, 10.0]),
                            );
                            let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                            break;
                        }
                    }
                }
            }
        }

        // 1. Step active budgeted island load jobs (3×3 spawn chunks + spawn BEs first, then <= 5 ms/tick)
        let mut load_jobs = {
            let mut rt = self.runtime.lock().unwrap();
            if rt.load_jobs.is_empty() && rt.unload_jobs.is_empty() && rt.checkpoint_jobs.is_empty() {
                self.ensure_overworld_ticking(host, &mut rt);
                return;
            }
            std::mem::take(&mut rt.load_jobs)
        };
        let mut remaining_loads = Vec::new();
        let mut finished_loads: Vec<(
            String,
            SlotCoord,
            Option<IslandLogicSnapshot>,
            Vec<([i32; 3], String)>,
        )> = Vec::new();
        let mut spawn_ready_islands: Vec<(String, SlotCoord)> = Vec::new();
        for mut job in load_jobs.drain(..) {
            let was_spawn_ready = job.spawn_ready;
            let done = job.step(host, level, ctrl);
            if job.spawn_ready && !was_spawn_ready {
                spawn_ready_islands.push((job.island_id.clone(), job.slot));
            }
            if done {
                let (logic, machines) = job.take_deferred_logic();
                finished_loads.push((job.island_id.clone(), job.slot, logic, machines));
            } else {
                remaining_loads.push(job);
            }
        }
        if !remaining_loads.is_empty()
            || !spawn_ready_islands.is_empty()
            || !finished_loads.is_empty()
        {
            let mut rt = self.runtime.lock().unwrap();
            rt.load_jobs.extend(remaining_loads);

            for (isl_id, slot) in spawn_ready_islands {
                let waiting = rt.slots.drain_pending_spawns(&isl_id);
                let spawn = slot.spawn_pos();
                for uid in waiting {
                    if let Some(p) = host.player(uid) {
                        let (dest_pos, dest_rot, fell_back, keep_for_full_load) =
                            match rt.pending_location_restores.get(&uid) {
                                Some(player_location::PendingPlayerRestore::HomeIsland {
                                    island_id,
                                    wait_full_load: true,
                                    ..
                                }) if island_id == &isl_id => {
                                    // Outer chunks weren't prioritized on this already-running load job:
                                    // stand safely on center spawn for the extra ~200ms until `finished_loads`.
                                    (spawn, [180.0f32, 10.0f32], false, true)
                                }
                                Some(player_location::PendingPlayerRestore::HomeIsland {
                                    island_id,
                                    rel_x,
                                    y,
                                    rel_z,
                                    rot,
                                    wait_full_load: false,
                                    was_staff_mode,
                                }) if island_id == &isl_id => {
                                    let raw_target = player_location::island_world_pos_from_rel(
                                        slot, *rel_x, *y, *rel_z,
                                    );
                                    let safe = player_location::find_safe_standing_pos(
                                        &*host,
                                        level,
                                        raw_target,
                                        spawn,
                                        horizon_baf2_proto::ISLAND_BUILD_MIN_Y,
                                        horizon_baf2_proto::ISLAND_BUILD_MAX_Y,
                                        Some(slot.bounds_xz()),
                                        *was_staff_mode,
                                        false,
                                    );
                                    (safe.pos, *rot, safe.fell_back, false)
                                }
                                _ => (spawn, [180.0f32, 10.0f32], false, false),
                            };
                        if !keep_for_full_load {
                            rt.pending_location_restores.remove(&uid);
                        }
                        let tick_now = rt.tick;
                        if let Some(w) = rt.wilds.as_mut() {
                            w.grant_sky_drop_immunity(uid, tick_now);
                        }
                        let _ = EntityRef::from(p).teleport_to_level(
                            host,
                            DIM_ISLANDS,
                            dest_pos,
                            Some(dest_rot),
                        );
                        let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                        rt.player_dims.insert(uid, DIM_ISLANDS.to_owned());
                        apply_dynamic_view_distance(host, &rt, p, DIM_ISLANDS);
                        apply_minefactory_physics_and_fall_guard(
                            host, &mut rt, p, uid, DIM_ISLANDS, dest_pos, true, true,
                        );
                        if self.staff.is_quarantined_staff(uid) {
                            if !player_location::has_safe_floor_below(&*host, level, dest_pos) {
                                self.staff.rescue_staff_flight(host, p);
                            } else {
                                self.staff.enforce_staff_abilities(host, p);
                            }
                        }
                        if fell_back {
                            set_toast(
                                &mut rt,
                                uid,
                                "Position précédente inaccessible — retour au point d'apparition de l'île.",
                            );
                        }
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
            }

            for (isl_id, slot, deferred_logic, voxel_machines) in finished_loads {
                // Inject logical state + tracked machines ONLY NOW that all blocks & BEs are written (`P0-04`)!
                // Register machines first so `power_capacity_for_slot` inside offline catchup sees real Charge Vaults & Batteries!
                if let Some(logic_snap) = deferred_logic {
                    let _ = clear_slot_logic_state(host, &mut rt, &isl_id, slot, false);
                    register_collected_machines(&mut rt, voxel_machines);
                    // P1-10: Force fresh slot power capacity calculation before offline catch-up!
                    rt.slot_stats_tick = 0;
                    let _ = inject_slot_logic_snapshot_without_clear(host, &mut rt, &isl_id, slot, logic_snap);
                } else {
                    register_collected_machines(&mut rt, voxel_machines);
                    rt.slot_stats_tick = 0;
                }

                let waiting = rt.slots.mark_active(&isl_id);
                let deferred_outer_uids: Vec<u128> = rt
                    .pending_location_restores
                    .iter()
                    .filter_map(|(&uid, pend)| match pend {
                        player_location::PendingPlayerRestore::HomeIsland {
                            island_id, ..
                        } if island_id == &isl_id => Some(uid),
                        _ => None,
                    })
                    .collect();
                let mut to_place = waiting;
                for uid in deferred_outer_uids {
                    if !to_place.contains(&uid) {
                        to_place.push(uid);
                    }
                }
                let spawn = slot.spawn_pos();
                for uid in to_place {
                    let pending = rt.pending_location_restores.remove(&uid);
                    if let Some(p) = host.player(uid) {
                        // If the player explicitly left `DIM_ISLANDS` (e.g. typed `/hub`) during the
                        // brief load, do NOT yank them back!
                        let cur_dim = player_dim_id(&*host, p);
                        if cur_dim != DIM_ISLANDS {
                            continue;
                        }
                        let (dest_pos, dest_rot, fell_back) = match pending {
                            Some(player_location::PendingPlayerRestore::HomeIsland {
                                island_id,
                                rel_x,
                                y,
                                rel_z,
                                rot,
                                was_staff_mode,
                                ..
                            }) if island_id == isl_id => {
                                let raw_target = player_location::island_world_pos_from_rel(
                                    slot, rel_x, y, rel_z,
                                );
                                let safe = player_location::find_safe_standing_pos(
                                    &*host,
                                    level,
                                    raw_target,
                                    spawn,
                                    horizon_baf2_proto::ISLAND_BUILD_MIN_Y,
                                    horizon_baf2_proto::ISLAND_BUILD_MAX_Y,
                                    Some(slot.bounds_xz()),
                                    was_staff_mode,
                                    false,
                                );
                                (safe.pos, rot, safe.fell_back)
                            }
                            _ => (spawn, [180.0f32, 10.0f32], false),
                        };
                        let tick_now = rt.tick;
                        if let Some(w) = rt.wilds.as_mut() {
                            w.grant_sky_drop_immunity(uid, tick_now);
                        }
                        let _ = EntityRef::from(p).teleport_to_level(
                            host,
                            DIM_ISLANDS,
                            dest_pos,
                            Some(dest_rot),
                        );
                        let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                        apply_dynamic_view_distance(host, &rt, p, DIM_ISLANDS);
                        apply_minefactory_physics_and_fall_guard(
                            host, &mut rt, p, uid, DIM_ISLANDS, dest_pos, true, true,
                        );
                        if self.staff.is_quarantined_staff(uid) {
                            if !player_location::has_safe_floor_below(&*host, level, dest_pos) {
                                self.staff.rescue_staff_flight(host, p);
                            } else {
                                self.staff.enforce_staff_abilities(host, p);
                            }
                        }
                        if fell_back {
                            set_toast(
                                &mut rt,
                                uid,
                                "Position précédente inaccessible — retour au point d'apparition de l'île.",
                            );
                        }
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
                // Ensure every restored slot-bearing machine in this slot has its live BlockEntity ready
                let slot_machines: Vec<([i32; 3], String)> = rt
                    .machines
                    .iter()
                    .filter(|&(p, bid)| slot.contains_xz(*p) && machine_menu_for_block(bid).is_some())
                    .map(|(&p, bid)| (p, bid.clone()))
                    .collect();
                for (mpos, mbid) in slot_machines {
                    let _ = native_slots::ensure_machine_block_entity_ready(host, level, mpos, &mbid);
                }
                for (&p, bid) in &rt.machines {
                    if slot.contains_xz(p) && is_corner_belt_block(bid) {
                        sync_belt_shape(host, level, p, None);
                    }
                }
                // Apply Homestead Core monument layout on slot load (upgrades legacy vanilla totems & T1 floors)
                let tier = rt.slot_progress(slot).core_tier.max(1);
                evolve_homestead_core_with_relocation(host, level, &mut rt, slot.anchor(), tier);
                recompute_fluid_networks(host, level, &mut rt, 0.0);
                sync_all_silo_visuals(host, level, &mut rt);
                log::info!(
                    "baf2 island_store: island {} restored cleanly onto slot ({},{})",
                    isl_id,
                    slot.x,
                    slot.z
                );
            }
        }

        // 2. Step active zero-residue unload jobs (PrepareChunks -> ACID SQLite Commit BEFORE RAM drain -> Wipe Air + Entities!)
        let mut unload_jobs = {
            let mut rt = self.runtime.lock().unwrap();
            std::mem::take(&mut rt.unload_jobs)
        };
        let mut remaining_unloads = Vec::new();
        let mut finished_unloads: Vec<String> = Vec::new();
        for mut job in unload_jobs.drain(..) {
            job.step_prepare_chunks(host, level, ctrl);
            if job.phase == UnloadJobPhase::ReadyToCaptureAndCommit {
                let cap = island_store::capture_slot_snapshot_full(&*host, level, job.slot);
                if job.wipe_only {
                    // Aborted `Loading` slot: NEVER overwrite SQLite — just drain RAM & wipe blocks/entities!
                    let mut rt = self.runtime.lock().unwrap();
                    let _ = clear_slot_logic_state(host, &mut rt, &job.island_id, job.slot, true);
                    job.begin_wipe(cap.full_wipe_runs);
                } else {
                    let block_count = cap.snapshot.block_count();
                    let gzip_res = island_store::encode_voxel_snapshot_gzip(&cap.snapshot);
                    let commit_ok = {
                        // P0-05: Extract with `drain = false` BEFORE SQLite commit so RAM is NEVER lost on DB failure!
                        let (state_json, progress, has_data) = {
                            let mut rt = self.runtime.lock().unwrap();
                            let logic_snap = extract_slot_logic_snapshot(
                                host,
                                &mut rt,
                                &job.island_id,
                                job.slot,
                                false,
                            );
                            let has_data = block_count > 0
                                || logic_snap.progress.core_tier > 1
                                || logic_snap.progress.star_forge_deliveries > 0
                                || !logic_snap.silos.is_empty()
                                || !logic_snap.machine_slots.is_empty();
                            let json = serde_json::to_string(&logic_snap).unwrap_or_default();
                            (json, logic_snap.progress, has_data)
                        };
                        match (shared_world_db(), gzip_res) {
                            (Some(db), Ok(blob)) => {
                                let still_exists = db
                                    .find_island_by_id(&job.island_id)
                                    .ok()
                                    .flatten()
                                    .is_some();
                                if !still_exists {
                                    log::info!(
                                        "baf2 island_store: island {} already removed via Guest merge/purge -> wiping slot ({},{}) cleanly",
                                        job.island_id,
                                        job.slot.x,
                                        job.slot.z
                                    );
                                    true
                                } else {
                                    match db.save_island_snapshot_atomic(
                                        &job.island_id,
                                        Some(&blob),
                                        block_count,
                                        &state_json,
                                        progress.core_tier,
                                        progress.starwright_stage,
                                        progress.starwright_done,
                                        progress.star_forge_deliveries,
                                        progress.power,
                                        progress.expanded_tier,
                                        has_data,
                                    ) {
                                        Ok(()) => {
                                            if let Some(hist) = shared_history() {
                                                let _ = hist.enqueue_rolling_snapshot(
                                                    job.island_id.clone(),
                                                    blob.clone(),
                                                    state_json.clone(),
                                                    block_count,
                                                    world_db::unix_now(),
                                                );
                                            }
                                            log::info!(
                                                "baf2 island_store: ACID committed island {} ({} blocks, {} B gzip, {} BEs) before drain+wipe",
                                                job.island_id,
                                                block_count,
                                                blob.len(),
                                                cap.snapshot.block_entities.len()
                                            );
                                            true
                                        }
                                        Err(err) => {
                                            log::error!(
                                                "baf2 island_store: ACID commit FAILED for {} ({err}) — preserving RAM & retrying in grace!",
                                                job.island_id
                                            );
                                            false
                                        }
                                    }
                                }
                            }
                            (_, Err(err)) => {
                                log::error!(
                                    "baf2 island_store: gzip encode failed for {} ({err}) — preserving RAM & retrying!",
                                    job.island_id
                                );
                                false
                            }
                            (None, _) => false,
                        }
                    };
                    if commit_ok {
                        let mut rt = self.runtime.lock().unwrap();
                        let _ = clear_slot_logic_state(host, &mut rt, &job.island_id, job.slot, true);
                        job.begin_wipe(cap.full_wipe_runs);
                    } else {
                        job.release_tickets(host);
                        let mut rt = self.runtime.lock().unwrap();
                        let tick = rt.tick;
                        rt.slots.retry_failed_unload_in_grace(&job.island_id, tick);
                        continue;
                    }
                }
            }

            if job.phase == UnloadJobPhase::WipingBlocks {
                if job.step_wipe(host, level) {
                    finished_unloads.push(job.island_id.clone());
                } else {
                    remaining_unloads.push(job);
                }
            } else {
                remaining_unloads.push(job);
            }
        }
        if !remaining_unloads.is_empty() || !finished_unloads.is_empty() {
            let mut rt = self.runtime.lock().unwrap();
            rt.unload_jobs.extend(remaining_unloads);
            for isl_id in finished_unloads {
                let (_, requeue) = rt.slots.finish_unload(&isl_id);
                self.active_islands_count
                    .store(rt.slots.active_count(), Ordering::Relaxed);
                for (member_uuid, uids) in requeue {
                    rt.pending_reacquire.push((isl_id.clone(), member_uuid, uids));
                }
            }
            // Process any members who reconnected while their island was mid-unload
            let reacquire = std::mem::take(&mut rt.pending_reacquire);
            if let Some(db) = shared_world_db() {
                for (isl_id, member_uuid, uids) in reacquire {
                    let first_uid = uids.first().copied();
                    if let slot_manager::AcquireOutcome::NeedsLoad { slot } =
                        rt.slots.acquire_for_member(&isl_id, &member_uuid, first_uid)
                    {
                        for uid in uids.into_iter().skip(1) {
                            if let Some(entry) = rt.slots.entry_mut(&isl_id)
                                && !entry.pending_spawn_players.contains(&uid)
                            {
                                entry.pending_spawn_players.push(uid);
                            }
                        }
                        let row = db.find_island_by_id(&isl_id).ok().flatten();
                        self.enqueue_island_load(host, &mut rt, &isl_id, slot, db, row.as_ref());
                    }
                }
            }
        }

        // 3. Step non-destructive ticketed 144-chunk voxel checkpoints (`P0-01`: pre-restart + 5-min staggered saves)
        let mut checkpoint_jobs = {
            let mut rt = self.runtime.lock().unwrap();
            std::mem::take(&mut rt.checkpoint_jobs)
        };
        if !checkpoint_jobs.is_empty() {
            let mut remaining_checkpoints = Vec::new();
            for mut job in checkpoint_jobs.drain(..) {
                // Skip if the island is now unloading/unloaded or replaced on that slot
                let still_active = {
                    let rt = self.runtime.lock().unwrap();
                    rt.slots.island_at_slot(job.slot) == Some(job.island_id.as_str())
                        && !rt.unload_jobs.iter().any(|u| u.island_id == job.island_id)
                };
                if !still_active {
                    job.release_tickets(host);
                    continue;
                }
                job.step_prepare_chunks(host, level, ctrl);
                if job.phase == island_store::VoxelCheckpointPhase::ReadyToCapture {
                    let cap = island_store::capture_slot_snapshot_full(&*host, level, job.slot);
                    let block_count = cap.snapshot.block_count();
                    let can_encode_voxels = cap.missing_chunks == 0 && block_count > 0;
                    if !can_encode_voxels && cap.missing_chunks > 0 {
                        log::warn!(
                            "baf2 island_store: voxel checkpoint for {} still had {}/{} unloaded chunks — saving logic only",
                            job.island_id,
                            cap.missing_chunks,
                            cap.total_chunks
                        );
                    }
                    let (logic_snap, has_data) = {
                        let mut rt = self.runtime.lock().unwrap();
                        let logic_snap = extract_slot_logic_snapshot(
                            host,
                            &mut rt,
                            &job.island_id,
                            job.slot,
                            false,
                        );
                        let has_data = block_count > 0
                            || logic_snap.progress.core_tier > 1
                            || logic_snap.progress.star_forge_deliveries > 0
                            || !logic_snap.silos.is_empty()
                            || !logic_snap.machine_slots.is_empty();
                        (logic_snap, has_data)
                    };
                    job.release_tickets(host);
                    // Offload gzip compression + JSON serialization + SQLite WAL commit off the
                    // main 20 TPS tick thread so 5-min checkpoints NEVER cause tick stalls on 2 vCPUs!
                    let island_id_bg = job.island_id.clone();
                    let snapshot_bg = cap.snapshot;
                    let _ = std::thread::Builder::new()
                        .name("baf2-voxel-save".into())
                        .spawn(move || {
                            let blob_opt = if can_encode_voxels {
                                island_store::encode_voxel_snapshot_gzip(&snapshot_bg).ok()
                            } else {
                                None
                            };
                            let progress = logic_snap.progress.clone();
                            let state_json = serde_json::to_string(&logic_snap).unwrap_or_default();
                            if let Some(db) = shared_world_db()
                                && db
                                    .save_island_snapshot_atomic(
                                        &island_id_bg,
                                        blob_opt.as_deref(),
                                        if blob_opt.is_some() { block_count } else { 0 },
                                        &state_json,
                                        progress.core_tier,
                                        progress.starwright_stage,
                                        progress.starwright_done,
                                        progress.star_forge_deliveries,
                                        progress.power,
                                        progress.expanded_tier,
                                        has_data,
                                    )
                                    .is_ok()
                                && let (Some(hist), Some(blob)) = (shared_history(), blob_opt)
                            {
                                let _ = hist.enqueue_rolling_snapshot(
                                    island_id_bg,
                                    blob,
                                    state_json,
                                    block_count,
                                    world_db::unix_now(),
                                );
                            }
                        });
                } else {
                    remaining_checkpoints.push(job);
                }
            }
            if !remaining_checkpoints.is_empty() {
                let mut rt = self.runtime.lock().unwrap();
                rt.checkpoint_jobs.extend(remaining_checkpoints);
            }
        }

        {
            let mut rt = self.runtime.lock().unwrap();
            self.ensure_overworld_ticking(host, &mut rt);
        }
    }

    pub(crate) fn hook_server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            return;
        }
        let _tick_guard = TickMetricsGuard {
            metrics: &self.tick_metrics,
            started: std::time::Instant::now(),
        };
        self.ensure_initialized(host);
        let Some(level) = host.level("minecraft:overworld") else {
            return;
        };

        // 0. Drain incoming client `UiAction`s immediately (<50ms latency)
        let pending_actions: Vec<(u128, UiAction)> = {
            let mut q = self.action_queue.lock().unwrap();
            q.drain(..).collect()
        };
        if !pending_actions.is_empty() {
            let deferred_menus = {
                let mut rt = self.runtime.lock().unwrap();
                for (uuid, action) in pending_actions {
                    self.handle_ui_action(host, level, &mut rt, uuid, action);
                }
                std::mem::take(&mut rt.pending_native_menus)
            };
            for pending in deferred_menus {
                self.finish_open_native_menu(host, pending);
            }
        }

        // 0a-bis. Drain maintenance / restart countdown announcements from internal RPC (<50ms latency)
        let pending_ann: Vec<rpc::MaintenanceAnnouncement> = {
            if let Ok(mut q) = self.pending_announcements.lock() {
                q.drain(..).collect()
            } else {
                Vec::new()
            }
        };
        if !pending_ann.is_empty() {
            let mut need_flush = false;
            for ann in pending_ann {
                let announcement = chat_text::Announcement::read(&ann.message, ann.urgent);
                if announcement.shows_in_chat() {
                    broadcast_server_chat(host, announcement.card());
                }
                let players = host.players().server_players();
                let pitch = if ann.urgent { 1.35 } else { 0.95 };
                let mut rt = self.runtime.lock().unwrap();
                for p in players {
                    set_toast(&mut rt, p.uuid(), &ann.message);
                    let _ = p.play_sound(
                        host,
                        "minecraft:block.note_block.bell",
                        SoundSource::Players,
                        0.9,
                        pitch,
                    );
                    push_hud_sync(host, level, &mut rt, p);
                }
                if ann.flush_now {
                    need_flush = true;
                }
            }
            if need_flush {
                self.server_phase
                    .store(rpc::PHASE_STOPPING, Ordering::Release);
                self.server_ready.store(false, Ordering::Release);
                self.flush_all_online_player_locations(&*host, false);
                let committed = self.flush_all_active_islands(host);
                // P0-01: Queue ticketed 144-chunk voxel checkpoints for every active/grace island
                // AND wake Overworld so even unloaded border chunks or Hub/Wilds players' islands
                // capture 100% of voxels & vanilla chests before SIGTERM!
                let queued_voxels = {
                    let mut rt = self.runtime.lock().unwrap();
                    let active = rt.slots.active_islands_snapshot();
                    let mut q = 0usize;
                    for (isl_id, slot) in active {
                        if !rt.unload_jobs.iter().any(|u| u.island_id == isl_id)
                            && !rt.checkpoint_jobs.iter().any(|c| c.island_id == isl_id)
                        {
                            rt.checkpoint_jobs
                                .push(island_store::VoxelCheckpointJob::new(isl_id, slot));
                            q += 1;
                        }
                    }
                    self.ensure_overworld_ticking(host, &mut rt);
                    q
                };
                log::info!(
                    "baf2_engine: pre-restart maintenance flush committed {committed} active island(s) + queued {queued_voxels} full-chunk voxel checkpoint(s)."
                );
            }
        }

        // 0a-ter. Drain live Staff/Moderation/Island Admin RPC actions, freeze anchors, async gateway feedback & step lazy Admin Lab (<50ms latency)
        self.drain_staff_rpc_actions(host, level);
        let cur_tick = {
            let mut rt = self.runtime.lock().unwrap();
            let desired_iv = self.staff.wilds_regen_secs();
            if let Some(w) = rt.wilds.as_mut()
                && w.interval_secs != desired_iv
            {
                w.interval_secs = desired_iv;
            }
            rt.tick
        };
        if cur_tick.is_multiple_of(2) {
            self.staff.enforce_frozen_players(host);
        }
        for fb in gateway_bridge::shared_gateway_bridge().drain_feedback() {
            if let Some(p) = host.player(fb.actor_uuid) {
                let _ = p.tell(host, Text::literal(fb.message.clone()));
                let mut rt = self.runtime.lock().unwrap();
                set_toast(&mut rt, fb.actor_uuid, fb.message);
                push_hud_sync(host, level, &mut rt, p);
            }
        }
        self.admin_lab.tick(
            host,
            shared_world_db(),
            shared_history(),
            &self.staff,
            cur_tick,
            self.tick_metrics.snapshot().tps,
        );
        if cur_tick.is_multiple_of(20)
            && self.staff.has_live_alert_banner(world_db::unix_now())
        {
            let players = host.players().server_players();
            let mut rt = self.runtime.lock().unwrap();
            for p in players {
                push_hud_sync(host, level, &mut rt, p);
            }
        }
        if cur_tick.is_multiple_of(100) {
            for p in host.players().server_players() {
                self.staff.cache_player_inventory(&*host, p);
            }
        }

        // 0a. Process newly placed blocks AFTER Horizon has committed `event.state` into `level`!
        let (placed_batch, deferred_fluid) = {
            let mut rt = self.runtime.lock().unwrap();
            let batch = std::mem::take(&mut rt.pending_placed_blocks);
            let df = std::mem::take(&mut rt.dirty_fluid_recompute);
            (batch, df)
        };
        if !placed_batch.is_empty() || deferred_fluid {
            let mut rt = self.runtime.lock().unwrap();
            let mut need_fluid_recompute = deferred_fluid;
            for (target_dim, pos, block_id, flip_facing) in placed_batch {
                let is_lab = target_dim == horizon_baf2_proto::DIM_ADMIN_LAB;
                let Some(target_level) = (if is_lab {
                    host.level(horizon_baf2_proto::DIM_ADMIN_LAB)
                } else {
                    Some(level)
                }) else {
                    continue;
                };
                // Only register & apply if the block was genuinely written into the world (not canceled/rejected)
                if !target_level
                    .block(&*host, pos)
                    .is_some_and(|k| k.id(&*host) == block_id)
                {
                    continue;
                }
                if !is_lab && is_tracked_machine(&block_id) {
                    rt.live.draw_per_s.remove(&pos);
                    rt.live.visuals.remove(&pos);
                    rt.machines.insert(pos, block_id.clone());
                    rt.slot_stats_tick = 0;
                    if reactor::is_nuclear_block(&block_id) {
                        rt.reactor_detect_cache.clear();
                    }
                }
                if !is_lab && block_id == "baf2:reactor_port" {
                    rt.persisted.reactor_port_modes.entry(pos).or_insert(0);
                }
                if flip_facing
                    && let Some(raw_f) = target_level.block_property(&*host, pos, "facing")
                {
                    let fwd_f = opposite_facing(&raw_f);
                    let flipped_state = if is_corner_belt_block(&block_id) {
                        format!("{block_id}[facing={fwd_f},turn=straight]")
                    } else {
                        format!("{block_id}[facing={fwd_f}]")
                    };
                    if let Some(st) = host.block_state_id(&flipped_state) {
                        let _ = target_level.set_block(
                            host,
                            pos,
                            st,
                            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                        );
                    }
                }
                if machine_menu_for_block(&block_id).is_some() {
                    let _ = native_slots::ensure_machine_block_entity_ready(
                        host,
                        target_level,
                        pos,
                        &block_id,
                    );
                }
                if !is_lab && matches!(block_id.as_str(), "baf2:storage_silo" | "baf2:dense_silo") {
                    sync_silo_visual(host, target_level, &mut rt, pos);
                }
                if !is_lab
                    && matches!(
                        block_id.as_str(),
                        "baf2:water_pump"
                            | "baf2:condenser"
                            | "baf2:fluid_pipe"
                            | "baf2:fluid_tank"
                            | "baf2:coolant_mixer"
                            | "baf2:centrifuge"
                            | "baf2:synthesizer"
                            | "baf2:reactor_port"
                    )
                {
                    need_fluid_recompute = true;
                }
                sync_belt_and_neighbors(host, target_level, pos, None);
            }
            if need_fluid_recompute {
                recompute_fluid_networks(host, level, &mut rt, 0.0);
            }
        }

        // 0a2. Server-side defense-in-depth: prevent Shift-Click / hopper fuel items from covering
        // an electrified machine's GREEN/RED lightning-bolt FUEL slot!
        {
            let open_elec: Vec<(u128, [i32; 3], String)> = {
                let rt = self.runtime.lock().unwrap();
                rt.open_machine_pos
                    .iter()
                    .filter_map(|(&uuid, &pos)| {
                        let is_elec = rt.persisted.electrified.contains(&pos)
                            || rt.persisted.coupler_levels.get(&pos).copied().unwrap_or(0) > 0;
                        let bid = level.block(&*host, pos)?.id(&*host);
                        if bid == "baf2:coolant_mixer" {
                            return Some((uuid, pos, bid));
                        }
                        if !is_elec {
                            return None;
                        }
                        matches!(
                            bid.as_str(),
                            "baf2:smelter"
                                | "baf2:crusher"
                                | "baf2:alloy_kiln"
                                | "baf2:burner_drill"
                                | "baf2:tree_cutter"
                        )
                        .then_some((uuid, pos, bid))
                    })
                    .collect()
            };
            *OPEN_COUPLED.lock().unwrap_or_else(|e| e.into_inner()) =
                open_elec.iter().map(|(_, pos, bid)| (*pos, bid.clone())).collect();
            for (uuid, pos, bid) in open_elec {
                // A mixer's single input must never participate in fuel refunds.
                if bid == "baf2:coolant_mixer" {
                    continue;
                }
                let fuel_si: u32 = match bid.as_str() {
                    "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln" => 1,
                    _ => 0,
                };
                if let Some((fid, fcnt)) = native_slots::read_slot(&*host, level, pos, fuel_si)
                    && let Some(player) = host.player(uuid)
                {
                    let _ = native_slots::write_slot(host, level, pos, fuel_si, None);
                    if fcnt > 0 {
                        give_item(host, player, &fid, fcnt);
                    }
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(&mut rt, uuid, "Case FUEL electrifiee par Coupler (charbon rendu)!");
                    push_hud_sync(host, level, &mut rt, player);
                }
            }
        }

        let tick = {
            let mut rt = self.runtime.lock().unwrap();
            rt.tick += 1;
            advance_core_pulses(host, level, &mut rt);
            rt.tick
        };

        // 0a'. Trees: leaves of felled trunks fall, stumps replant, saplings grow (paused when server is empty `P1-08` and paused per inactive/grace slot `P1-21`).
        if !host.players().server_players().is_empty() {
            let mut rt = self.runtime.lock().unwrap();
            let sim_slots: HashSet<SlotCoord> = rt
                .slots
                .all_simulating_slots()
                .into_iter()
                .map(|(_, s)| s)
                .collect();
            trees::tick(&mut rt.trees, host, tick, |slot| sim_slots.contains(&slot));
        }

        // 0a''. The Wild as each player sees it: emptied nodes, and the saved harvest counts.
        {
            let mut rt = self.runtime.lock().unwrap();
            tick_wilds_harvest(host, &mut rt, tick);
            if tick.is_multiple_of(wilds_mobs::DIRECTOR_TICKS) {
                rt.wilds_mobs.hide_bars_from_absent(host);
            }
        }

        // 0b. Tick unified 3-hour ping-pong `The Wilds` lifecycle (runs even if 0 players on Islands!)
        {
            let enchant_pk = PARTICLES.get().map(|p| p.enchant);
            let mut reset_survivors: Vec<u128> = Vec::new();
            if let Some(db) = shared_world_db() {
                let mut wilds_opt = { self.runtime.lock().unwrap().wilds.take() };
                if let Some(mut wilds) = wilds_opt.take() {
                    reset_survivors = wilds.tick(host, db, tick, enchant_pk);
                    self.runtime.lock().unwrap().wilds = Some(wilds);
                }
            }
            if !reset_survivors.is_empty() {
                let mut rt = self.runtime.lock().unwrap();
                for uid in reset_survivors {
                    if let Some(p) = host.player(uid) {
                        grant_modded_achievement(host, level, &mut rt, p, "baf2:survive_wilds_reset");
                    }
                }
            }
        }

        // 0b2. Confirm Map Hub (`baf2_engine:hub`) & Transit (`baf2_engine:wilds_transit`) are OPEN
        // (Community Hub Plaza is generated directly by `HubChunkGenerator` — 0 tickets, 0 /forceload!)
        if !self.runtime.lock().unwrap().hub_provisioned
            && host.runtime_levels().is_open(DIM_HUB)
            && host.runtime_levels().is_open(DIM_WILDS_TRANSIT)
        {
            self.runtime.lock().unwrap().hub_provisioned = true;
            log::info!(
                "baf2_engine: Map Hub '{DIM_HUB}' (procedural plaza) & Transit '{DIM_WILDS_TRANSIT}' are now OPEN!"
            );
        }

        // 0b3. Publish true game-server readiness ONLY once Hub + Transit + Wilds are open and the
        // server tick loop is actively stepping (never prematurely at T+0.08s RPC bind!).
        // A 12-second safety cap guarantees startup never blocks indefinitely if Wilds is slow.
        if !self.server_ready.load(Ordering::Acquire)
            && self.server_phase.load(Ordering::Acquire) != rpc::PHASE_STOPPING
            && tick >= 1
        {
            let boot_elapsed_ms = self
                .boot_started_at
                .elapsed()
                .as_millis()
                .min(u64::MAX as u128) as u64;
            let is_ready_now = {
                let rt = self.runtime.lock().unwrap();
                let wilds_ready = rt.wilds.as_ref().is_none_or(|w| {
                    matches!(w.phase, wilds_lifecycle::WildsPhase::Running)
                        && host.runtime_levels().is_open(w.active_dim())
                });
                rt.initialized && rt.hub_provisioned && (wilds_ready || boot_elapsed_ms >= 12_000)
            };
            if is_ready_now {
                self.boot_duration_ms
                    .store(boot_elapsed_ms.max(1), Ordering::Release);
                self.server_phase.store(rpc::PHASE_READY, Ordering::Release);
                self.server_ready.store(true, Ordering::Release);
                log::info!(
                    "baf2_engine: server READY for players (boot={}ms, hub=open, transit=open, wilds=ready)",
                    boot_elapsed_ms
                );
            }
        }

        // 0b4. Complete any deferred Wilds last-location restores once `WildsPhase::Running` opens!
        {
            let mut rt = self.runtime.lock().unwrap();
            let wilds_running = rt.wilds.as_ref().is_some_and(|w| {
                matches!(w.phase, wilds_lifecycle::WildsPhase::Running)
                    && host.level(w.active_dim()).is_some()
            });
            let ready_wilds: Vec<(u128, bool)> = rt
                .pending_location_restores
                .iter()
                .filter_map(|(&uid, pend)| match pend {
                    player_location::PendingPlayerRestore::Wilds { queued_tick, .. } => {
                        let timed_out = tick.saturating_sub(*queued_tick)
                            >= player_location::PENDING_RESTORE_TIMEOUT_TICKS;
                        if wilds_running || timed_out {
                            Some((uid, timed_out))
                        } else {
                            None
                        }
                    }
                    _ => None,
                })
                .collect();
            for (uid, timed_out) in ready_wilds {
                let Some(player_location::PendingPlayerRestore::Wilds {
                    pos,
                    rot,
                    saved_seed,
                    biome,
                    updated_at,
                    was_staff_mode,
                    ..
                }) = rt.pending_location_restores.remove(&uid)
                else {
                    continue;
                };
                let Some(p) = host.player(uid) else {
                    continue;
                };
                if timed_out && !wilds_running {
                    set_toast(
                        &mut rt,
                        uid,
                        "Les Wilds mettent plus de temps à s'ouvrir — utilise /wilds pour y retourner.",
                    );
                    push_hud_sync(host, level, &mut rt, p);
                    continue;
                }
                let now_unix = world_db::unix_now();
                let seed_changed_and_stale = rt.wilds.as_ref().is_some_and(|w| {
                    saved_seed != Some(w.active_seed)
                        && now_unix.saturating_sub(updated_at)
                            > player_location::WILDS_ROTATED_BIOME_FALLBACK_MAX_AGE_SECS
                });
                if seed_changed_and_stale {
                    set_toast(
                        &mut rt,
                        uid,
                        "Les Wilds se sont régénérés pendant ton absence — retour sur ton île.",
                    );
                    let spawn = rt.slot_for_player(uid).spawn_pos();
                    let _ = EntityRef::from(p).teleport_to_level(
                        host,
                        DIM_ISLANDS,
                        spawn,
                        Some([180.0, 10.0]),
                    );
                    let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                    rt.player_dims.insert(uid, DIM_ISLANDS.to_owned());
                    apply_dynamic_view_distance(host, &rt, p, DIM_ISLANDS);
                    push_hud_sync(host, level, &mut rt, p);
                    continue;
                }
                let resolved = rt.wilds.as_mut().and_then(|w| {
                    let dim = w.active_dim().to_owned();
                    let wlvl = host.level(&dim)?;
                    let cur_seed = w.active_seed;
                    if saved_seed == Some(cur_seed) {
                        let clamped = player_location::clamp_wilds_pos(pos, cur_seed);
                        let cur_biome = wilds_world::wilds_biome_at(
                            clamped[0].floor() as i32,
                            clamped[2].floor() as i32,
                            cur_seed,
                        );
                        let (anchor, _) = wilds_world::wilds_anchor_landing_pos(cur_biome, cur_seed);
                        let border = horizon_baf2_proto::WILDS_HALF_SIZE - 6;
                        let safe = player_location::find_safe_standing_pos(
                            &*host,
                            wlvl,
                            clamped,
                            anchor,
                            1,
                            245,
                            Some((-border, border, -border, border)),
                            was_staff_mode,
                            true,
                        );
                        let landed_biome = wilds_world::wilds_biome_at(
                            safe.pos[0].floor() as i32,
                            safe.pos[2].floor() as i32,
                            cur_seed,
                        );
                        w.force_set_player_biome(uid, landed_biome);
                        w.grant_sky_drop_immunity(uid, tick);
                        Some((dim, safe.pos, landed_biome, false))
                    } else {
                        let (landing, _) = wilds_world::wilds_anchor_landing_pos(biome, cur_seed);
                        let landed_biome = wilds_world::wilds_biome_at(
                            landing[0].floor() as i32,
                            landing[2].floor() as i32,
                            cur_seed,
                        );
                        w.force_set_player_biome(uid, landed_biome);
                        w.grant_sky_drop_immunity(uid, tick);
                        Some((dim, landing, landed_biome, true))
                    }
                });
                if let Some((wdim, wpos, wbiome, rotated)) = resolved {
                    let _ = EntityRef::from(p).teleport_to_level(host, &wdim, wpos, Some(rot));
                    let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                    rt.player_dims.insert(uid, wdim.clone());
                    apply_dynamic_view_distance(host, &rt, p, &wdim);
                    apply_minefactory_physics_and_fall_guard(
                        host, &mut rt, p, uid, &wdim, wpos, true, true,
                    );
                    if self.staff.is_quarantined_staff(uid) {
                        let midair = host.level(&wdim).is_some_and(|wlvl| {
                            !player_location::has_safe_floor_below(&*host, wlvl, wpos)
                        });
                        if midair {
                            self.staff.rescue_staff_flight(host, p);
                        } else {
                            self.staff.enforce_staff_abilities(host, p);
                        }
                    }
                    let bname = wilds_world::wilds_biome_def(wbiome).name;
                    set_toast(
                        &mut rt,
                        uid,
                        if rotated {
                            format!("Les Wilds se sont régénérés — nouvel atterrissage dans {bname} !")
                        } else {
                            format!("Les Wilds ({bname}) — position reprise sur place.")
                        },
                    );
                    push_hud_sync(host, level, &mut rt, p);
                }
            }
        }

        // 0b5. Periodic 10-second crash-safety location checkpoint (only writes moved players!).
        if tick.is_multiple_of(200) {
            self.flush_all_online_player_locations(&*host, true);
        }

        // 0c2. Check 30s island unload grace timers: evacuate remaining visitors cleanly, then queue
        // zero-residue snapshot + wipe (`IslandUnloadJob`) inside `level_tick_post`!
        let active_players = host.players().server_players();
        self.online_players_count
            .store(active_players.len(), Ordering::Relaxed);
        {
            let (grace_slots, due_unloads) = {
                let mut rt = self.runtime.lock().unwrap();
                (
                    rt.slots.grace_slots(),
                    rt.slots.take_expired_grace_islands(tick),
                )
            };

            // Warn any visitor who walks across a neighbor bridge onto an island in its 30s grace window
            if !grace_slots.is_empty() {
                let mut rt = self.runtime.lock().unwrap();
                for (isl_id, slot, _) in grace_slots {
                    for &p in &active_players {
                        let pu = p.uuid();
                        if rt.player_home_island.get(&pu).map(String::as_str) == Some(isl_id.as_str()) {
                            continue;
                        }
                        let in_islands = player_dim_id(&*host, p) == DIM_ISLANDS;
                        if !in_islands {
                            continue;
                        }
                        if let Some(pos) = EntityRef::from(p).position(&*host) {
                            let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                            if slot.contains_xz(bp) && rt.slots.mark_visitor_warned(&isl_id, pu) {
                                let _ = p.tell(host, Text::literal(slot_manager::VISITOR_OWNER_LEFT_MSG));
                                set_toast(&mut rt, pu, slot_manager::VISITOR_OWNER_LEFT_MSG);
                                push_hud_sync(host, level, &mut rt, p);
                            }
                        }
                    }
                }
            }

            // Evacuate visitors right before starting snapshot & zero-residue wipe
            if !due_unloads.is_empty() {
                let mut rt = self.runtime.lock().unwrap();
                for (isl_id, slot) in due_unloads {
                    for &p in &active_players {
                        let pu = p.uuid();
                        let in_islands = player_dim_id(&*host, p) == DIM_ISLANDS;
                        if !in_islands {
                            continue;
                        }
                        if let Some(pos) = EntityRef::from(p).position(&*host) {
                            let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                            if slot.contains_xz(bp) {
                                let _ = p.tell(host, Text::literal(slot_manager::VISITOR_RETURNED_HOME_MSG));
                                if let Some(home_id) = rt.player_home_island.get(&pu).cloned()
                                    && home_id != isl_id
                                    && let Some(home_slot) = rt.slots.slot_for_island(&home_id)
                                {
                                    let _ = EntityRef::from(p).teleport_to_level(
                                        host,
                                        DIM_ISLANDS,
                                        home_slot.spawn_pos(),
                                        Some([180.0, 8.0]),
                                    );
                                } else {
                                    let _ = EntityRef::from(p).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                                }
                                let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                                set_toast(&mut rt, pu, slot_manager::VISITOR_RETURNED_HOME_MSG);
                                push_hud_sync(host, level, &mut rt, p);
                            }
                        }
                    }
                    rt.unload_jobs.push(IslandUnloadJob::new(isl_id, slot));
                }
                self.ensure_overworld_ticking(host, &mut rt);
            }
        }

            // Reconcile StaffInspection slots every 1 s: unload offline-inspected islands cleanly
            // as soon as the last Admin leaves them (wipe-only if untouched, save if Edit Override used).
            if tick.is_multiple_of(20) {
                let mut present_by_island: HashMap<String, HashSet<u128>> = HashMap::new();
                {
                    let rt = self.runtime.lock().unwrap();
                    for &p in &active_players {
                        let pu = p.uuid();
                        if !self.staff.is_in_staff_mode(pu) {
                            continue;
                        }
                        if player_dim_id(&*host, p) != DIM_ISLANDS {
                            continue;
                        }
                        if let Some(pos) = EntityRef::from(p).position(&*host) {
                            let bp = [
                                pos[0].floor() as i32,
                                pos[1].floor() as i32,
                                pos[2].floor() as i32,
                            ];
                            if let Some((isl_id, _)) = rt.slots.island_at_world_pos(bp) {
                                present_by_island
                                    .entry(isl_id.to_owned())
                                    .or_default()
                                    .insert(pu);
                            }
                        }
                    }
                }
                let mut rt = self.runtime.lock().unwrap();
                let staff_unloads = rt.slots.sync_staff_inspectors(&present_by_island);
                if !staff_unloads.is_empty() {
                    for (isl_id, slot, wipe_only) in staff_unloads {
                        if wipe_only {
                            let mut kept = Vec::with_capacity(rt.load_jobs.len());
                            for mut job in rt.load_jobs.drain(..) {
                                if job.island_id == isl_id {
                                    job.release_tickets(host);
                                } else {
                                    kept.push(job);
                                }
                            }
                            rt.load_jobs = kept;
                            let _ = clear_slot_logic_state(host, &mut rt, &isl_id, slot, true);
                            rt.unload_jobs.push(IslandUnloadJob::new_wipe_only(isl_id, slot));
                        } else {
                            rt.unload_jobs.push(IslandUnloadJob::new(isl_id, slot));
                        }
                    }
                    self.ensure_overworld_ticking(host, &mut rt);
                }
            }

            // P0-02: Always ensure `DIM_ISLANDS` ticks whenever load/unload/checkpoint/expansion jobs exist,
        // even when 0 players are currently in `DIM_ISLANDS` (e.g. direct Hub login or empty server unload).
        {
            let mut rt = self.runtime.lock().unwrap();
            self.ensure_overworld_ticking(host, &mut rt);
        }

        // Active-Only Simulation (ADR-0003 + ADR-0010): cleanly pause heavy factory simulation when 0 players are online!
        if active_players.is_empty() {
            return;
        }

        // Positions ONLY of players currently inside `DIM_ISLANDS` (proximity culling for belts & holograms!)
        let player_positions: Vec<[f64; 3]> = active_players
            .iter()
            .filter(|&&p| player_dim_id(&*host, p) == DIM_ISLANDS)
            .filter_map(|&p| EntityRef::from(p).position(&*host))
            .collect();

        // 0c3. Step active 3-second PvP extraction channels (cancel on >1.5 block movement!)
        {
            let mut completed_channels: Vec<(PlayerRef, ExtractionDest)> = Vec::new();
            let mut cancelled_uuids: Vec<u128> = Vec::new();
            {
                let mut rt = self.runtime.lock().unwrap();
                let ch_uuids: Vec<u128> = rt.extraction_channels.keys().copied().collect();
                for uid in ch_uuids {
                    let Some(p) = host.player(uid) else {
                        rt.extraction_channels.remove(&uid);
                        continue;
                    };
                    let Some(ch) = rt.extraction_channels.get(&uid).cloned() else {
                        continue;
                    };
                    let moved = EntityRef::from(p).position(&*host).is_some_and(|cur| {
                        let dx = cur[0] - ch.start_pos[0];
                        let dy = cur[1] - ch.start_pos[1];
                        let dz = cur[2] - ch.start_pos[2];
                        dx * dx + dy * dy + dz * dz > 2.25
                    });
                    if moved {
                        rt.extraction_channels.remove(&uid);
                        cancelled_uuids.push(uid);
                    } else if tick.saturating_sub(ch.started_tick) >= ch.duration_ticks {
                        rt.extraction_channels.remove(&uid);
                        completed_channels.push((p, ch.dest));
                    } else if tick % 2 == 0 {
                        push_hud_sync_if_changed(host, level, &mut rt, p);
                    }
                }
                for uid in cancelled_uuids {
                    set_toast(&mut rt, uid, "Extraction annulée (mouvement détecté) !");
                    if let Some(p) = host.player(uid) {
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
            }
            if !completed_channels.is_empty() {
                let mut rt = self.runtime.lock().unwrap();
                for (p, dest) in completed_channels {
                    match dest {
                        ExtractionDest::Home => self.execute_teleport_home_now(host, level, &mut rt, p),
                        ExtractionDest::Hub => self.execute_teleport_hub_now(host, level, &mut rt, p),
                        ExtractionDest::VisitIsland {
                            island_id,
                            island_name,
                            host_name,
                        } => {
                            let _ = self.execute_visit_island_now(
                                host,
                                level,
                                &mut rt,
                                p,
                                &island_id,
                                &island_name,
                                &host_name,
                            );
                        }
                        ExtractionDest::HomingReturn(bm) => {
                            self.execute_homing_return_now(host, level, &mut rt, p, bm);
                        }
                        ExtractionDest::Back(bm) => {
                            let hp = p.permission_level(&*host).unwrap_or(0);
                            let is_admin = self.staff.effective_role(p.uuid(), hp).is_admin();
                            self.execute_back_teleport_now(host, level, &mut rt, p, bm, is_admin);
                        }
                    }
                }
            }
        }

        // 0c4. Maintain Minefactory physics, dimension cache, dynamic Wilds PvP fall-damage guard,
        // and 5 Hz Void-Fall -> Random Safe Wilds Sky-Drop (`ADR-0010`)!
        {
            let check_abilities = tick.is_multiple_of(40);
            let check_void = tick % 4 == 0;
            let mut rt = self.runtime.lock().unwrap();
            for &p in &active_players {
                let uuid = p.uuid();
                let dim_id = player_dim_id(&*host, p);
                rt.player_dims.insert(uuid, dim_id.clone());
                let ent_id = EntityRef::from(p).id();
                rt.player_entity_ids.insert(ent_id, uuid);
                self.staff.register_player_entity(ent_id, uuid);

                if let Some(ppos) = EntityRef::from(p).position(&*host) {
                    // Anti-Void-Drop Guard: hold players gently hovering while their own dynamic
                    // island's target chunks are still loading (never yanking visitors standing on
                    // another already-active island!).
                    let hover_opt: Option<[f64; 3]> = if dim_id == DIM_ISLANDS {
                        let bp = [
                            ppos[0].floor() as i32,
                            ppos[1].floor() as i32,
                            ppos[2].floor() as i32,
                        ];
                        let standing_on_other_active = rt
                            .slots
                            .island_at_world_pos(bp)
                            .is_some_and(|(isl, s)| {
                                rt.player_home_island.get(&uuid).map(String::as_str) != Some(isl)
                                    && rt.slots.is_slot_strictly_active(s)
                            });
                        if standing_on_other_active {
                            None
                        } else {
                            let home_not_ready = rt
                                .player_home_island
                                .get(&uuid)
                                .is_some_and(|iid| !rt.slots.is_spawn_ready(iid));
                            if home_not_ready {
                                let hold = match rt.pending_location_restores.get(&uuid) {
                                    Some(player_location::PendingPlayerRestore::HomeIsland {
                                        rel_x,
                                        y,
                                        rel_z,
                                        wait_full_load: false,
                                        ..
                                    }) => {
                                        let slot = rt.slot_for_player(uuid);
                                        let t = player_location::island_world_pos_from_rel(
                                            slot, *rel_x, *y, *rel_z,
                                        );
                                        [t[0], t[1] + 1.5, t[2]]
                                    }
                                    _ => {
                                        let s = rt.slot_for_player(uuid).spawn_pos();
                                        [s[0], s[1] + 2.0, s[2]]
                                    }
                                };
                                Some(hold)
                            } else {
                                None
                            }
                        }
                    } else {
                        None
                    };
                    if let Some(hover) = hover_opt {
                        if (ppos[1] - hover[1]).abs() > 0.35
                            || (ppos[0] - hover[0]).abs() > 1.5
                            || (ppos[2] - hover[2]).abs() > 1.5
                        {
                            EntityRef::from(p).teleport_to(host, hover, None);
                        }
                        let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                        continue;
                    }

                    apply_minefactory_physics_and_fall_guard(
                        host,
                        &mut rt,
                        p,
                        uuid,
                        &dim_id,
                        ppos,
                        false,
                        check_abilities,
                    );
                    if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB || self.staff.is_quarantined_staff(uuid) {
                        self.staff.enforce_staff_abilities(host, p);
                    }

                    // Seamless Abyssal Void-Fall Router (`ADR-0012`):
                    // - Map Îles (`y < 54.0`) -> pre-load ALL 25 (`5×5`) target Wilds landing chunks
                    //   while sky smoothly darkens to pitch black!
                    // - Map Îles (`y < -28.0`): if the 5×5 grid is still finishing its last chunks,
                    //   gently suspend the player in pitch black (`y >= -29.5`) instead of letting them
                    //   plummet out of sync; the instant all 25 chunks are Ready, execute the seamless
                    //   swap at `surface + 65` with deferred post-Respawn downward velocity (`0` rollback!).
                    if dim_id == DIM_ISLANDS && ppos[1] < ISLAND_VOID_DARKEN_START_Y {
                        if let (Some(w), Some(&ctrl)) = (rt.wilds.as_mut(), TICKET_CONTROLLER.get()) {
                            w.ensure_skyfall_preload(host, uuid, tick, ctrl);
                        }
                        let ready = rt
                            .wilds
                            .as_ref()
                            .is_some_and(|w| w.is_skyfall_preload_ready(&*host, uuid, tick));
                        if ppos[1] < ISLAND_VOID_WARP_Y && !ready {
                            if ppos[1] < ISLAND_VOID_WARP_Y - 1.5 {
                                EntityRef::from(p).teleport_to(
                                    host,
                                    [ppos[0], ISLAND_VOID_WARP_Y - 0.5, ppos[2]],
                                    None,
                                );
                            }
                            let _ = p.set_velocity(host, [0.0, -0.05, 0.0]);
                        } else if ppos[1] < ISLAND_VOID_WARP_Y && ready {
                            let cooldown_locked =
                                check_wilds_entry_cooldown(host, level, &mut rt, p);
                            let drop_res = if cooldown_locked {
                                None
                            } else {
                                rt.wilds
                                    .as_mut()
                                    .and_then(|w| w.execute_abyss_skyfall_drop(host, p, uuid, tick))
                            };
                            if let Some((safe_biome, surf_y)) = drop_res {
                                rt.skyfall_seq = rt.skyfall_seq.wrapping_add(1).max(1);
                                let seq = rt.skyfall_seq;
                                let active_wilds_dim = rt
                                    .wilds
                                    .as_ref()
                                    .map(|w| w.active_dim().to_owned())
                                    .unwrap_or_else(|| DIM_ISLANDS.to_owned());
                                rt.player_skyfall_reveal.insert(uuid, (seq, surf_y));
                                rt.player_dims.insert(uuid, active_wilds_dim.clone());
                                apply_dynamic_view_distance(host, &rt, p, &active_wilds_dim);
                                rt.player_wilds_biomes_seen
                                    .entry(uuid)
                                    .or_default()
                                    .insert(safe_biome);
                                grant_modded_achievement(
                                    host,
                                    level,
                                    &mut rt,
                                    p,
                                    "baf2:first_abyss_drop",
                                );
                            } else {
                                // Wilds still booting (< 2s after cold start) -> safe return to island
                                let spawn = rt.slot_for_player(uuid).spawn_pos();
                                let _ = EntityRef::from(p).teleport_to_level(
                                    host,
                                    DIM_ISLANDS,
                                    spawn,
                                    Some([180.0, 8.0]),
                                );
                                let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                            }
                            push_hud_sync(host, level, &mut rt, p);
                        }
                    } else if check_void {
                        if dim_id == DIM_HUB && ppos[1] < 40.0 {
                            let _ = EntityRef::from(p).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                            let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                        } else if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB && ppos[1] < 10.0 {
                            // Safety net preventing permanent void-fall inside `baf2_engine:admin_lab`!
                            let zone_spawn = self
                                .staff
                                .current_lab_zone(uuid)
                                .unwrap_or(horizon_baf2_proto::AdminLabZone::Hub)
                                .spawn_pos();
                            EntityRef::from(p).teleport_to(host, zone_spawn, Some([180.0, 0.0]));
                            let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                            self.staff.rescue_staff_flight(host, p);
                        } else if dim_id == DIM_WILDS_TRANSIT && ppos[1] < 40.0 {
                            // P0-26: Safety net preventing permanent void-fall inside `wilds_transit`!
                            let in_active_transit = rt.wilds.as_ref().is_some_and(|w| {
                                matches!(w.phase, wilds_lifecycle::WildsPhase::Transiting { .. })
                            });
                            if in_active_transit {
                                EntityRef::from(p).teleport_to(host, [0.5, 100.0, 0.5], None);
                            } else {
                                let _ = EntityRef::from(p).teleport_to_level(
                                    host,
                                    DIM_HUB,
                                    HOME_POS,
                                    Some([180.0, 8.0]),
                                );
                            }
                            let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                        } else if is_wilds_dimension(&dim_id) {
                            let seed = rt.wilds_seed();
                            wilds_lifecycle::enforce_wilds_soft_border(host, p, &dim_id, seed);
                            if ppos[1] < 1.0 {
                                // Under the world: back on the ground, at the landing of the biome
                                // they fell in.
                                let biome = wilds_world::wilds_biome_at(ppos[0].floor() as i32, ppos[2].floor() as i32, seed);
                                let (landing, _) = wilds_world::wilds_anchor_landing_pos(biome, seed);
                                EntityRef::from(p).teleport_to(host, landing, None);
                                let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
                            }
                        }
                    }
                }
            }
            // Complete any preloaded Drop Pad / `/wilds` / Comet Beacon / `/back` Wilds drops the
            // exact tick all 25 (`5×5`) landing chunks finish loading (ZERO rollback!).
            let completed_drops = rt
                .wilds
                .as_mut()
                .map(|w| w.tick_pending_drops(host, tick))
                .unwrap_or_default();
            if !completed_drops.is_empty() {
                let active_wilds_dim = rt
                    .wilds
                    .as_ref()
                    .map(|w| w.active_dim().to_owned())
                    .unwrap_or_else(|| DIM_ISLANDS.to_owned());
                for drop in completed_drops {
                    if let Some(p) = host.player(drop.player_uuid) {
                        rt.player_dims
                            .insert(drop.player_uuid, active_wilds_dim.clone());
                        apply_dynamic_view_distance(host, &rt, p, &active_wilds_dim);
                        rt.drop_pad_stand.insert(
                            drop.player_uuid,
                            DropPadStand {
                                ticks: 0,
                                pos: [0, -999, 0],
                                triggered: true,
                            },
                        );
                        play_oneshot(host, level, &mut rt, p, "baf2:teleport_whoosh", 0.78, 1.0);
                        let msg = if drop.is_back_tp {
                            "[Back] Retour à ta position dans les Wilds.".to_owned()
                        } else {
                            let b = wilds_world::wilds_biome_def(drop.biome_index);
                            format!("Descente vers {}", b.name)
                        };
                        set_toast(&mut rt, drop.player_uuid, msg);
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
            }
        }

        // 0d. 10 Hz Debounced Wilds Biome Transition Tracker + Drop Pad 0.6s Auto-Open (`>= 12` ticks!)
        if tick % 2 == 0 && !active_players.is_empty() {
            let mut rt = self.runtime.lock().unwrap();
            for &p in &active_players {
                let uuid = p.uuid();
                let Some(p_level) = EntityRef::from(p).level(&*host) else {
                    continue;
                };
                let dim_id = level_dim_id(&*host, p_level);
                let Some(ppos) = EntityRef::from(p).position(&*host) else {
                    continue;
                };
                let px = ppos[0].floor() as i32;
                let py = ppos[1].floor() as i32;
                let pz = ppos[2].floor() as i32;

                // Debounced Wilds walking biome transition + Wonder discovery + Waypoint arrival clear!
                if is_wilds_dimension(&dim_id) {
                    let seed = rt.wilds_seed();
                    let plan = wilds_plan::Plan::get(seed);
                    for site in plan.sites.iter().filter(|s| s.kind.is_wonder()) {
                        let d = ((px - site.x) as f64).hypot((pz - site.z) as f64);
                        if d <= 96.0 {
                            let entry = rt
                                .player_wilds_wonders_seen
                                .entry(uuid)
                                .or_insert_with(|| (seed, HashSet::new()));
                            if entry.0 != seed {
                                entry.0 = seed;
                                entry.1.clear();
                            }
                            entry.1.insert(site.id);
                        }
                    }
                    let arrived = rt
                        .player_wilds_waypoint
                        .get(&uuid)
                        .is_some_and(|(wseed, wp)| {
                            *wseed == seed
                                && (ppos[0] - wp.target[0]).hypot(ppos[2] - wp.target[2]) <= 8.0
                        });
                    if arrived {
                        rt.player_wilds_waypoint.remove(&uuid);
                        let _ = p.play_sound(
                            host,
                            "minecraft:entity.experience_orb.pickup",
                            SoundSource::Players,
                            0.55,
                            1.35,
                        );
                        set_toast(&mut rt, uuid, "📍 Destination atteinte !");
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
                if is_wilds_dimension(&dim_id)
                    && let Some(new_biome) = rt
                        .wilds
                        .as_mut()
                        .and_then(|w| w.tick_player_biome(uuid, [px, py, pz]))
                {
                    let def = wilds_world::wilds_biome_def(new_biome);
                    let _ = p.play_sound(
                        host,
                        "minecraft:block.amethyst_block.chime",
                        SoundSource::Players,
                        0.65,
                        if def.pvp_enabled { 0.85 } else { 1.2 },
                    );
                    apply_minefactory_physics_and_fall_guard(
                        host, &mut rt, p, uuid, &dim_id, ppos, false, false,
                    );
                    if def.pvp_enabled {
                        grant_modded_achievement(host, level, &mut rt, p, "baf2:enter_pvp_wilds");
                    }
                    let seen_count = {
                        let set = rt.player_wilds_biomes_seen.entry(uuid).or_default();
                        set.insert(new_biome);
                        set.len()
                    };
                    if seen_count >= 4 {
                        grant_modded_achievement(host, level, &mut rt, p, "baf2:wilds_explorer");
                    }
                    push_hud_sync(host, level, &mut rt, p);
                }

                // Drop Pad 0.6s Auto-Open (works on Map Îles, Hub AND The Wilds Return Pads!)
                let on_pad = [
                    [px, py, pz],
                    [px, (ppos[1] - 0.25).floor() as i32, pz],
                ]
                .into_iter()
                .find(|&cand| {
                    p_level
                        .block(&*host, cand)
                        .is_some_and(|k| k.id(&*host) == "baf2:drop_pad")
                });
                if let Some(pad_pos) = on_pad {
                    let has_open_ui = rt.open_modals.contains_key(&uuid)
                        || rt.open_machine_pos.contains_key(&uuid);
                    let mut should_open = false;
                    {
                        let entry = rt.drop_pad_stand.entry(uuid).or_insert(DropPadStand {
                            ticks: 0,
                            pos: pad_pos,
                            triggered: false,
                        });
                        if entry.pos == [0, -999, 0] {
                            entry.pos = pad_pos;
                            entry.triggered = true;
                            entry.ticks = 0;
                        } else if entry.pos != pad_pos {
                            entry.pos = pad_pos;
                            entry.ticks = 2;
                            entry.triggered = false;
                        } else if !entry.triggered {
                            if has_open_ui {
                                entry.ticks = 0;
                            } else {
                                entry.ticks = entry.ticks.saturating_add(2);
                                if entry.ticks >= 12 {
                                    entry.triggered = true;
                                    should_open = true;
                                }
                            }
                        }
                    }
                    if should_open {
                        open_block_ui(host, p_level, &mut rt, p, pad_pos, "baf2:drop_pad");
                    }
                } else {
                    rt.drop_pad_stand.remove(&uuid);
                }
            }
        }

        // 1. 1 Hz Multi-Fluid Network, 3D Machine Data Holograms, feed=always, Social Expiry & Preload GC
        if tick % 20 == 0 {
            // 1 Hz Multi-Fluid Connected-Component Network & 3D Pipe/Tank Visual Sync
            {
                let mut rt = self.runtime.lock().unwrap();
                recompute_fluid_networks(host, level, &mut rt, 1.0);
                if let Some(w) = rt.wilds.as_mut() {
                    w.tick_skyfall_preloads(host, tick);
                }
                let (exp_v, exp_t) = rt.social.gc_expired(tick);
                for req in exp_v {
                    if let Some(rp) = host.player(req.requester) {
                        let _ = rp.tell(
                            host,
                            Text::literal(format!("[Visite] Ta demande à {} a expiré (60 s).", req.host_name)),
                        );
                    }
                }
                for req in exp_t {
                    if let Some(sp) = host.player(req.sender) {
                        let _ = sp.tell(
                            host,
                            Text::literal(format!("[TPA] Ta demande à {} a expiré (60 s).", req.target_name)),
                        );
                    }
                }
                // P0-24: 1 Hz GC of expired pending/idle `/trade` sessions (anti-trade-lock DoS!)
                let exp_trades = self.trades.lock().unwrap().gc_expired(world_db::unix_now());
                for sess in exp_trades {
                    let msg = "[Trade] Échange expiré automatiquement.";
                    if let Some(pa) = host.player(sess.player_a) {
                        let _ = pa.tell(host, Text::literal(msg));
                    }
                    if let Some(pb) = host.player(sess.player_b) {
                        let _ = pb.tell(host, Text::literal(msg));
                    }
                }
                // Maintain `feed=always` and check 100k power achievement & live combat-tag HUD refresh
                for &p in &active_players {
                    maintain_full_food(host, p);
                    let u = p.uuid();
                    let slot = rt.slot_for_player(u);
                    if slot_power_get(&rt, slot) >= 100_000.0 {
                        grant_modded_achievement(host, level, &mut rt, p, "baf2:power_100k");
                    }
                    if rt.pvp_combat_remaining_secs(u) > 0 {
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
            }

            // Build & diff-sync floating 3D machine data holograms (`ItemDisplay` + `TextDisplay`)
            if !player_positions.is_empty() {
                let mut rt = self.runtime.lock().unwrap();
                let desired = build_machine_holograms(&*host, level, &rt, &player_positions);
                let mut holograms = std::mem::take(&mut rt.holograms);
                holograms.sync(host, &player_positions, desired);
                rt.holograms = holograms;
            }
        }

        // 2. 20 Hz RIGID-BODY CONTINUOUS CONVEYOR BELT STEP (matched 1:1 with teleport_duration = 1!)
        if !player_positions.is_empty() {
            let mut rt = self.runtime.lock().unwrap();
            let sim_slots: HashSet<SlotCoord> = rt
                .slots
                .all_simulating_slots()
                .into_iter()
                .map(|(_, s)| s)
                .collect();
            // Catch edits outside the placement hooks (commands, vanilla storage, scripts).
            // Amortize checks across 32 pairs of ticks, only for tracked belts on active islands.
            if tick % 2 == 0 {
                let offset = ((tick / 2) % 32) as i32;
                for (&pos, id) in &rt.machines {
                    if (pos[0].wrapping_add(pos[2].wrapping_mul(13)) & 31) == offset
                        && is_corner_belt_block(id)
                        && sim_slots.contains(&SlotCoord::from_world_xz(pos[0], pos[2]))
                    {
                        sync_belt_shape(host, level, pos, None);
                    }
                }
            }
            let mut belts = std::mem::take(&mut rt.belts);
            let mut tiles = belts::BeltTiles::new();
            struct IslandBeltOps<'a> {
                level: LevelRef,
                rt: &'a mut FactoryRuntime,
            }
            impl belts::BeltStepOps for IslandBeltOps<'_> {
                fn deliver(
                    &mut self,
                    host: &mut dyn ServerHost,
                    pos: [i32; 3],
                    dst_id: &str,
                    _facing: &str,
                    item_id: &str,
                ) -> BeltHandoff {
                    if matches!(dst_id, "baf2:splitter" | "baf2:sorting_gate") {
                        return BeltHandoff::Blocked;
                    }
                    if emit_from_machine(host, self.level, self.rt, pos, item_id) {
                        if dst_id == "baf2:burner_drill" {
                            record_quest_event_at(self.rt, pos, QuestEvent::BurnerFedByBelt);
                        }
                        // Zero-lag visual wake-up: if an idle/NoInput processor just received a valid
                        // ingredient off a belt, wake its running state immediately on this 20 Hz tick!
                        if matches!(
                            self.rt.live.visuals.get(&pos).copied(),
                            None | Some(Activity::Idle | Activity::NoInput)
                        ) && matches!(
                            classify_block(dst_id),
                            BlockCategory::Processor | BlockCategory::Assembler
                        ) && native_slots::slot_layout(dst_id).is_some()
                        {
                            let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
                            let has_power = slot_power_get(self.rt, slot) >= 1.0
                                || matches!(dst_id, "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln");
                            if has_power {
                                machine_visuals::sync(host, self.level, self.rt, pos, Activity::Running);
                            }
                        }
                        BeltHandoff::Absorbed
                    } else {
                        BeltHandoff::Blocked
                    }
                }

                fn gate_dirs(
                    &self,
                    pos: [i32; 3],
                    block_id: &str,
                    facing: &str,
                    item_id: &str,
                ) -> Vec<&'static str> {
                    let fwd = match facing {
                        "north" => "north",
                        "south" => "south",
                        "west" => "west",
                        _ => "east",
                    };
                    if block_id == "baf2:sorting_gate" {
                        let filter = self.rt.persisted.sorting_filters.get(&pos).map(String::as_str);
                        if filter == Some(item_id) {
                            // Strict backpressure: filtered item ONLY routes left (never leaks straight!)
                            vec![left_facing(fwd)]
                        } else {
                            vec![fwd, right_facing(fwd)]
                        }
                    } else {
                        let mode = self.rt.persisted.splitter_modes.get(&pos).copied().unwrap_or(0);
                        let rr_val = self.rt.splitter_rr.get(&pos).copied().unwrap_or(0);
                        match mode {
                            1 => vec![left_facing(fwd), fwd, right_facing(fwd)],
                            2 => vec![right_facing(fwd), fwd, left_facing(fwd)],
                            _ => match rr_val % 3 {
                                0 => vec![left_facing(fwd), fwd, right_facing(fwd)],
                                1 => vec![fwd, right_facing(fwd), left_facing(fwd)],
                                _ => vec![right_facing(fwd), left_facing(fwd), fwd],
                            },
                        }
                    }
                }

                fn on_splitter_routed(&mut self, pos: [i32; 3]) {
                    let rr = self.rt.splitter_rr.entry(pos).or_insert(0);
                    *rr = rr.wrapping_add(1);
                }
            }
            belts.step(
                host,
                level,
                &mut tiles,
                |slot| sim_slots.contains(&slot),
                IslandBeltOps { level, rt: &mut rt },
            );

            // Belt Loader extraction (strictly paused on inactive/grace slots & same-slot guarded!)
            let loader_positions: Vec<([i32; 3], String)> = rt
                .machines
                .iter()
                .filter(|(p, id)| {
                    sim_slots.contains(&SlotCoord::from_world_xz(p[0], p[2]))
                        && recipes::is_loader_block(id)
                })
                .map(|(&p, id)| (p, id.clone()))
                .collect();

            for (gpos, gid) in loader_positions {
                let facing = level
                    .block_property(&*host, gpos, "facing")
                    .unwrap_or_else(|| "east".to_owned());
                if tick % 20 == 0 {
                    machine_ops::settle_loader(host, level, gpos, &gid);
                }
                let back_d = facing_delta(opposite_facing(&facing));
                let back = [gpos[0] + back_d[0], gpos[1], gpos[2] + back_d[2]];
                let fwd_d = facing_delta(&facing);
                let fwd = [gpos[0] + fwd_d[0], gpos[1], gpos[2] + fwd_d[2]];
                // P0-16: NEVER pull from or push into a neighboring island across `+95 | +96`!
                if !border_guard::same_slot_xz(gpos, back) || !border_guard::same_slot_xz(gpos, fwd) {
                    continue;
                }
                // Items it may move in this tick (1/20 s), carrying the fraction to the next tick.
                let per_step = recipes::loader_items_per_s(&gid) / 20.0;
                let mut credit = rt.live.loader_credit.get(&gpos).copied().unwrap_or(0.0);
                credit = (credit + per_step).min(1.0 + per_step);
                while credit >= 1.0 {
                    // Peek candidate item WITHOUT decrementing source so ZERO items are ever lost!
                    enum LoaderSource {
                        Silo,
                        NativeMachineOutput(String),
                        MachineOutput,
                        ReactorWaste([i32; 3]),
                        ColliderOutput,
                        VanillaChest(usize, mod_api::ItemResource),
                    }
                    let mut candidate: Option<(String, LoaderSource)> = None;
                    if let Some(silo) = rt.persisted.silos.get(&back)
                        && silo.count > 0
                        && !silo.item.is_empty()
                    {
                        candidate = Some((silo.item.clone(), LoaderSource::Silo));
                    } else if let Some(bk) = level.block(&*host, back) {
                        let back_id = bk.id(&*host);
                        if back_id == "baf2:collider"
                            && rt
                                .persisted
                                .colliders
                                .get(&back)
                                .is_some_and(|st| st.nova_out > 0)
                        {
                            // D-BETA-06: Belt Loader extracts Nova Matter automatically from Particle Collider!
                            candidate = Some((
                                "baf2:nova_matter".to_owned(),
                                LoaderSource::ColliderOutput,
                            ));
                        } else if native_slots::slot_layout(&back_id).is_some()
                            && let Some((oid, _)) =
                                native_slots::peek_first_output(&*host, level, back, &back_id)
                        {
                            candidate = Some((oid, LoaderSource::NativeMachineOutput(back_id)));
                        } else if let Some(m) = rt.persisted.machine_slots.get(&back)
                            && m.output_count > 0
                            && let Some(oid) = m.output_item.clone()
                        {
                            candidate = Some((oid, LoaderSource::MachineOutput));
                        } else if back_id == "baf2:reactor_port"
                            && rt.persisted.reactor_port_modes.get(&back).copied().unwrap_or(0) % 4 == 1
                        {
                            let det_opt = if let Some((cached_tick, cached_det)) =
                                rt.reactor_detect_cache.get(&back)
                                && tick.saturating_sub(*cached_tick) < 40
                            {
                                cached_det.clone()
                            } else {
                                let reader = reactor::WorldBlockReader {
                                    host: &*host,
                                    level,
                                    port_modes: &rt.persisted.reactor_port_modes,
                                };
                                let d = reactor::detect_multiblock(&reader, back);
                                rt.reactor_detect_cache.insert(back, (tick, d.clone()));
                                d
                            };
                            if let Some(det) = det_opt
                                && rt
                                    .persisted
                                    .reactors
                                    .get(&det.min_pos)
                                    .is_some_and(|st| st.waste_stored > 0)
                            {
                                candidate = Some((
                                    "baf2:spent_pellet".to_owned(),
                                    LoaderSource::ReactorWaste(det.min_pos),
                                ));
                            }
                        } else if recipes::is_chest_block(&back_id)
                            && let Some(cap) = level.capability(host, &ITEMS, back, None)
                        {
                            let sz = cap.size(host);
                            for idx in 0..sz {
                                // A worn tool stays in its chest: a belt would forget its wear.
                                if cap.amount(host, idx) > 0
                                    && let Some(res) = cap.resource(host, idx)
                                    && belts::can_transport(res.as_stack())
                                {
                                    let iid = res.item().id(&*host);
                                    candidate = Some((iid, LoaderSource::VanillaChest(idx, res)));
                                    break;
                                }
                            }
                        }
                    }

                    if let Some((item_id, src)) = candidate {
                        let fwd_is_belt = level
                            .block(&*host, fwd)
                            .is_some_and(|k| recipes::is_belt_block(&k.id(&*host)));
                        // Journal fallible sources first. Refusal by the destination restores
                        // the original slot, including any component data, in the same tick.
                        let moved = host.transaction(|host, tx| {
                            match &src {
                                LoaderSource::NativeMachineOutput(bid) => {
                                    if native_slots::try_pull_one_output(host, level, back, bid).as_deref() != Some(item_id.as_str()) {
                                        return Err(());
                                    }
                                }
                                LoaderSource::VanillaChest(idx, res) => {
                                    let cap = level.capability(host, &ITEMS, back, None).ok_or(())?;
                                    if cap.extract(host, tx, *idx, res, 1) != 1 {
                                        return Err(());
                                    }
                                }
                                _ => {}
                            }
                            let direct = !fwd_is_belt && !belts.lanes.contains_key(&gpos)
                                && emit_from_machine(host, level, &mut rt, fwd, &item_id);
                            (direct || belts.try_insert_packed(host, gpos, &item_id, &facing))
                                .then_some(()).ok_or(())
                        });
                        if moved.is_err() { break; }
                        credit -= 1.0;
                        match src {
                            LoaderSource::Silo => {
                                if let Some(silo) = rt.persisted.silos.get_mut(&back)
                                    && silo.count > 0
                                {
                                    silo.count -= 1;
                                    if silo.count == 0 && !silo.locked {
                                        silo.item.clear();
                                    }
                                    rt.dirty = true;
                                }
                                sync_silo_visual(host, level, &mut rt, back);
                            }
                            LoaderSource::MachineOutput => {
                                if let Some(m) = rt.persisted.machine_slots.get_mut(&back)
                                    && m.output_count > 0
                                {
                                    m.output_count -= 1;
                                    if m.output_count == 0 {
                                        m.output_item = None;
                                    }
                                    rt.dirty = true;
                                }
                            }
                            LoaderSource::ReactorWaste(anchor) => {
                                if let Some(st) = rt.persisted.reactors.get_mut(&anchor)
                                    && st.waste_stored > 0
                                {
                                    st.waste_stored -= 1;
                                    rt.dirty = true;
                                    record_quest_event_at(
                                        &mut rt,
                                        back,
                                        QuestEvent::SpentPelletBelted,
                                    );
                                }
                            }
                            LoaderSource::ColliderOutput => {
                                if let Some(st) = rt.persisted.colliders.get_mut(&back)
                                    && st.nova_out > 0
                                {
                                    st.nova_out -= 1;
                                    rt.dirty = true;
                                }
                            }
                            LoaderSource::VanillaChest(..) | LoaderSource::NativeMachineOutput(_) => {}
                        }
                    } else {
                        break;
                    }
                }
                rt.live.loader_credit.insert(gpos, credit);
            }
            belts.sync_displays(host, level, &player_positions, tiles, |s| sim_slots.contains(&s));
            rt.belts = belts;
        }

        // 2b. 20 Hz output flush (O(pending_outputs), 0 work when idle) so finished machine outputs
        // slide seamlessly onto newly freed belt tiles on the exact tick!
        if tick % 10 != 0 {
            let mut rt = self.runtime.lock().unwrap();
            if !rt.live.pending_outputs.is_empty() {
                let pending: Vec<[i32; 3]> = rt.live.pending_outputs.iter().copied().collect();
                for pos in pending {
                    let Some(block_id) = rt.machines.get(&pos).cloned() else {
                        rt.live.pending_outputs.remove(&pos);
                        continue;
                    };
                    if !rt.slots.is_slot_strictly_active(SlotCoord::from_world_xz(pos[0], pos[2])) {
                        continue;
                    }
                    let facing = level
                        .block_property(&*host, pos, "facing")
                        .unwrap_or_else(|| "east".to_owned());
                    let out = machine_ops::front_of(pos, &facing);
                    machine_ops::flush_output(host, level, &mut rt, pos, &block_id, out);
                }
            }
        }

        // 2c. 20 Hz synchronized 3D machine animations & live workpieces (Press hydraulic die head,
        // Wire Mill spool draw, Crusher hopper jaws) driven directly from real recipe progress!
        {
            let mut rt = self.runtime.lock().unwrap();
            let sub_tick = (tick % 10) as u32;
            let animated_positions: Vec<([i32; 3], String, Activity)> = rt
                .machines
                .iter()
                .filter_map(|(&pos, id)| {
                    if !machine_anim::is_animated_machine(id)
                        || !rt
                            .slots
                            .is_slot_strictly_active(SlotCoord::from_world_xz(pos[0], pos[2]))
                    {
                        return None;
                    }
                    let act = rt.live.visuals.get(&pos).copied().unwrap_or(Activity::Idle);
                    matches!(act, Activity::Running | Activity::OutputFull)
                        .then(|| (pos, id.clone(), act))
                })
                .collect();
            let mut specs: Vec<([i32; 3], String, String, Activity, f32, Option<String>, Option<String>)> =
                Vec::with_capacity(animated_positions.len());
            for (pos, id, act) in animated_positions {
                let facing = level
                    .block_property(&*host, pos, "facing")
                    .unwrap_or_else(|| "east".to_owned());
                let coupler = machine_ops::coupler_level_at(&rt, pos);
                let (speed, _) = recipes::coupler_divisor_and_power(coupler);
                let step = machine_ops::STEP_TICKS * speed;
                let (prog, max_prog) = rt
                    .persisted
                    .machine_slots
                    .get(&pos)
                    .map(|m| (m.progress, m.max_progress))
                    .unwrap_or((0, 60));
                let in_item = native_slots::first_input_item(&*host, level, pos, &id).map(|(i, _)| i);
                let tier = machine_ops::tier_at(&rt, pos);
                let watered = rt.watered.contains(&pos);
                let recipe = in_item.as_deref()
                    .and_then(|inp| recipes::processor_recipe(&id, inp, None, watered, tier));
                let op_ticks = recipe.map_or(max_prog.max(20), |(_, _, ticks, _)| ticks);
                let recipe_out = machine_anim::display_product(act, recipe.map(|r| r.0), || {
                    native_slots::peek_first_output(&*host, level, pos, &id).map(|(item, _)| item)
                });
                let phase = machine_anim::cycle_phase(prog, op_ticks, step, sub_tick);
                specs.push((pos, id, facing, act, phase, in_item, recipe_out));
            }
            let inputs: Vec<machine_anim::MachineAnimInput<'_>> = specs
                .iter()
                .map(|(pos, id, facing, act, phase, in_it, out_it)| machine_anim::MachineAnimInput {
                    pos: *pos,
                    block_id: id.as_str(),
                    block_facing: facing.as_str(),
                    flow_facing: facing.as_str(),
                    activity: *act,
                    phase: *phase,
                    input_item: in_it.as_deref(),
                    output_item: out_it.as_deref(),
                })
                .collect();
            let mut anim = std::mem::take(&mut rt.machine_anim);
            anim.sync_dim(host, level, DIM_ISLANDS, &player_positions, &inputs);
            rt.machine_anim = anim;
        }

        // 3. POWER GENERATION, NUCLEAR REACTOR, DRILLS & PROCESSORS (every 10 ticks = 2 Hz, PER-ISLAND!)
        if tick % 10 == 0 {
            let mut deferred_laser_hits: Vec<(PlayerRef, f64, [f64; 3])> = Vec::new();
            {
            let mut rt = self.runtime.lock().unwrap();
            let mut delta_by_island: HashMap<SlotCoord, f64> = HashMap::new();
            // P0-08: Track live remaining per-island power budget across machines in this 0.5s step
            // so 100 Presses on 1 Generator can NEVER draw 20x phantom free energy!
            let mut avail_power_by_island: HashMap<SlotCoord, f64> = HashMap::new();
            let mut slot_sim_ns: HashMap<SlotCoord, u128> = HashMap::new();

            let machine_list: Vec<([i32; 3], String)> =
                rt.machines.iter().map(|(&p, id)| (p, id.clone())).collect();
            rt.live.night = level.clock_time(&*host).is_some_and(machine_ops::is_night);

            // Laser and battery decisions need the completed collider and island budgets.
            rt.live.draw_per_s.clear();
            let mut lasers = Vec::new();
            let mut firing = HashSet::new();
            let mut storage = Vec::new();
            for (pos, block_id) in machine_list {
                let isl_idx = SlotCoord::from_world_xz(pos[0], pos[2]);
                // P1-21: Pause simulation cleanly whenever the island has 0 online members (`GracePeriod`/`Loading`/`Unloading`)!
                if !rt.slots.is_slot_strictly_active(isl_idx) {
                    continue;
                }
                let m_t0 = std::time::Instant::now();
                let cur_isl_power = *avail_power_by_island
                    .entry(isl_idx)
                    .or_insert_with(|| slot_power_get(&rt, isl_idx));
                let facing = level
                    .block_property(&*host, pos, "facing")
                    .unwrap_or_else(|| "east".to_owned());
                // The block it hands its products to (same-slot only, `P0-16`!).
                let out = machine_ops::front_of(pos, &facing);
                let mut drawn_this_machine = 0.0f64;
                let mut activity = Activity::Idle;

                match block_id.as_str() {
                    "baf2:laser" => lasers.push(pos),
                    "baf2:battery_cell" | "baf2:charge_vault" => storage.push((pos, isl_idx)),
                    "baf2:forge_hopper" => {
                        if rt.live.forge_deliveries.remove(&pos) {
                            activity = Activity::Running;
                        }
                    }
                    "baf2:wireless_terminal" => {
                        if rt.open_modals.values().any(|m| m.pos == pos && m.kind == ModalKind::WirelessTerminal) {
                            activity = Activity::Running;
                        }
                    }
                    "baf2:solar_panel" => {
                        *delta_by_island.entry(isl_idx).or_insert(0.0) +=
                            f64::from(machine_ops::solar_power_per_s(rt.live.night)) * 0.5;
                    }
                    "baf2:generator" | "baf2:volt_engine" => {
                        let is_volt = block_id == "baf2:volt_engine";
                        let mut need_fuel = rt.persisted.machine_slots.get(&pos).is_none_or(|m| m.burn_ticks == 0);
                        if need_fuel
                            && let Some((_, ticks, _)) = native_slots::consume_one_fuel(host, level, pos, &block_id) {
                                let m = rt.persisted.machine_slots.entry(pos).or_default();
                                m.burn_ticks = ticks;
                                m.max_progress = ticks;
                                rt.dirty = true;
                                need_fuel = false;
                            }
                        activity = if need_fuel { Activity::NoInput } else { Activity::Running };
                        if !need_fuel {
                            let m = rt.persisted.machine_slots.entry(pos).or_default();
                            if m.burn_ticks > 0 {
                                m.burn_ticks = m.burn_ticks.saturating_sub(10);
                                // Generator = +20/s (+10 per 0.5s), Volt Engine = +100/s (+50 per 0.5s)
                                *delta_by_island.entry(isl_idx).or_insert(0.0) +=
                                    if is_volt { 50.0 } else { 10.0 };
                            }
                        }
                    }
                    "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill" => {
                        let always_on = self.allow_sandbox && pos == [512 - 6, 65, -6];
                        (drawn_this_machine, activity) =
                            machine_ops::run_drill(host, level, &mut rt, pos, &block_id, out, cur_isl_power, always_on);
                    }
                    "baf2:sky_tap" => {
                        (drawn_this_machine, activity) = machine_ops::run_sky_tap(host, level, &mut rt, pos, out, tick, cur_isl_power);
                    }
                    "baf2:condenser" | "baf2:water_pump" => {
                        (drawn_this_machine, activity) = machine_ops::run_water_maker(&mut rt, pos, cur_isl_power);
                    }
                    "baf2:tree_cutter" => {
                        machine_ops::flush_output(host, level, &mut rt, pos, &block_id, out);
                        if machine_ops::coupler_level_at(&rt, pos) == 0 {
                            machine_ops::pass_spare_fuel(host, level, &mut rt, pos, &block_id, out);
                        }
                        // The tree stands on the block behind the cutter; its logs leave by the front (same-slot only `P0-16`!).
                        let back = facing_delta(opposite_facing(&facing));
                        let target = [pos[0] + back[0], pos[1], pos[2] + back[2]];
                        if !border_guard::same_slot_xz(pos, target) {
                            machine_visuals::sync(host, level, &mut rt, pos, Activity::NoInput);
                            continue;
                        }
                        match trees::cutter_target(&*host, level, target) {
                            trees::CutterTarget::Tree(wood) => {
                                activity = Activity::OutputFull;
                                let log_id = trees::log_item(wood);
                                // Fuel and power pay for cuts only: a cutter waiting on its tree, or on a
                                // full output, spends nothing.
                                if native_slots::outputs_can_accept(&*host, level, pos, &block_id, &log_id, 1) {
                                    let coupler = machine_ops::coupler_level_at(&rt, pos);
                                    let (speed, coupler_power) = recipes::coupler_divisor_and_power(coupler);
                                    // Couplers no longer fit a Tree Cutter: one fitted before still runs it.
                                    let running = if coupler > 0 {
                                        let draw = coupler_power * 0.5;
                                        let powered = cur_isl_power >= draw;
                                        if powered {
                                            drawn_this_machine = draw;
                                        }
                                        powered
                                    } else {
                                        machine_ops::burn_step(host, level, &mut rt, pos, &block_id)
                                    };
                                    activity = if running {
                                        Activity::Running
                                    } else if coupler > 0 {
                                        Activity::NoPower
                                    } else {
                                        Activity::NoInput
                                    };
                                    let interval = (recipes::TREE_CUT_TICKS / speed).max(machine_ops::STEP_TICKS);
                                    if running
                                        && machine_ops::advance(&mut rt, pos, interval, machine_ops::STEP_TICKS)
                                        && let Some((cut_wood, _felled)) =
                                            trees::cutter_cut(&mut rt.trees, host, level, DIM_ISLANDS, pos, target, tick)
                                    {
                                        let cut_id = trees::log_item(cut_wood);
                                        if coupler > 0 || !machine_ops::keep_as_fuel(host, level, pos, &block_id, &cut_id) {
                                            machine_ops::give_output(host, level, &mut rt, pos, &block_id, out, (&cut_id, 1));
                                        }
                                        record_quest_event_at(&mut rt, pos, QuestEvent::TreeCutterCut);
                                    }
                                }
                            }
                            trees::CutterTarget::Growing(_) => {
                                // A sapling planted before the cutter was set down still grows.
                                rt.trees.track_sapling(target, tick);
                                if let Some(m) = rt.persisted.machine_slots.get_mut(&pos) {
                                    m.progress = 0;
                                }
                            }
                            trees::CutterTarget::Plantable => {
                                // Bare soil behind it: the cutter replants from the saplings it kept.
                                let stock = (1u32..4).find_map(|s| {
                                    native_slots::read_slot(&*host, level, pos, s).and_then(|(id, cnt)| {
                                        match trees::classify(&id, None) {
                                            trees::Cell::Sapling(w) if cnt > 0 => Some((s, id, cnt, w)),
                                            _ => None,
                                        }
                                    })
                                });
                                if let Some((s, id, cnt, wood)) = stock
                                    && trees::plant_sapling(&mut rt.trees, host, level, target, wood, tick, true)
                                {
                                    native_slots::write_slot(host, level, pos, s, (cnt > 1).then_some((id.as_str(), cnt - 1)));
                                }
                            }
                            trees::CutterTarget::Nothing => {}
                        }
                    }
                    "baf2:crop_harvester" => {
                        machine_ops::flush_output(host, level, &mut rt, pos, &block_id, out);
                        let draw = recipes::power_per_step(recipes::CROP_HARVEST_POWER_PER_OP, recipes::CROP_HARVEST_TICKS);
                        activity = if cur_isl_power < draw { Activity::NoPower } else { Activity::OutputFull };
                        if cur_isl_power >= draw
                            && native_slots::outputs_can_accept(&*host, level, pos, &block_id, "minecraft:wheat", 1)
                        {
                            drawn_this_machine = draw;
                            activity = Activity::Running;
                            let has_fert = native_slots::count_in_inputs(&*host, level, pos, &block_id, "baf2:fertiliser") > 0;
                            // The field grows a stage every second pass, every pass with Fertiliser.
                            let grows = has_fert || (tick / u64::from(recipes::CROP_HARVEST_TICKS)) % 2 == 0;
                            if machine_ops::advance(&mut rt, pos, recipes::CROP_HARVEST_TICKS, machine_ops::STEP_TICKS) {
                                // Scan 3x3 wheat field behind Crop Harvester & regrow/harvest ripe crops!
                                let back = facing_delta(opposite_facing(&facing));
                                let side = facing_delta(left_facing(&facing));
                                let mut harvested = false;
                                let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
                                for dist in 1i32..=3 {
                                    for off in -1i32..=1 {
                                        let cp = [
                                            pos[0] + back[0] * dist + side[0] * off,
                                            pos[1],
                                            pos[2] + back[2] * dist + side[2] * off,
                                        ];
                                        if !border_guard::same_slot_xz(pos, cp) {
                                            continue;
                                        }
                                        if let Some(ck) = level.block(&*host, cp)
                                            && ck.id(&*host) == "minecraft:wheat"
                                        {
                                            let age: u32 = level
                                                .block_property(&*host, cp, "age")
                                                .and_then(|s| s.parse().ok())
                                                .unwrap_or(0);
                                            if age >= 7 && !harvested {
                                                harvested = true;
                                                if let Some(st0) = host.block_state_id("minecraft:wheat[age=0]") {
                                                    let _ = level.set_block(host, cp, st0, flags);
                                                }
                                            } else if age < 7 && grows {
                                                let next_age = age + 1;
                                                if let Some(stn) = host.block_state_id(&format!("minecraft:wheat[age={next_age}]")) {
                                                    let _ = level.set_block(host, cp, stn, flags);
                                                }
                                            }
                                        }
                                    }
                                }
                                if harvested {
                                    record_quest_event_at(&mut rt, pos, QuestEvent::WheatHarvested);
                                    if has_fert {
                                        let _ = native_slots::consume_from_inputs(host, level, pos, &block_id, "baf2:fertiliser", 1);
                                    }
                                    for drop_id in ["minecraft:wheat", "minecraft:wheat_seeds"] {
                                        machine_ops::give_output(host, level, &mut rt, pos, &block_id, out, (drop_id, 1));
                                    }
                                }
                            }
                        }
                    }
                    "baf2:mob_farm" => {
                        machine_ops::flush_output(host, level, &mut rt, pos, &block_id, out);
                        // P0-19: Require an ACTUAL `baf2:caged_*` item inside slot 0! Remove stale
                        // `mob_farm_mobs` entry whenever slot 0 is emptied so cage-less farming is impossible.
                        activity = Activity::NoInput;
                        let cage_mob = native_slots::read_slot(&*host, level, pos, 0)
                            .and_then(|(id, _)| recipes::mob_name_for_cage_item(&id).map(str::to_owned));
                        match &cage_mob {
                            Some(m) => {
                                if rt.persisted.mob_farm_mobs.get(&pos).map(String::as_str) != Some(m.as_str()) {
                                    rt.persisted.mob_farm_mobs.insert(pos, m.clone());
                                }
                            }
                            None => {
                                rt.persisted.mob_farm_mobs.remove(&pos);
                            }
                        }
                        if let Some(mob) = cage_mob {
                            let (_, pwr_s, drops) = horizon_baf2_proto::mob_farm_spec(&mob);
                            let void_mask = rt.persisted.mob_farm_void.get(&pos).copied().unwrap_or(0);
                            let cost = pwr_s * 0.5;
                            activity = if cur_isl_power < cost { Activity::NoPower } else { Activity::OutputFull };
                            if cur_isl_power >= cost && !native_slots::all_outputs_full(&*host, level, pos, &block_id) {
                                activity = Activity::Running;
                                drawn_this_machine = cost;
                                if machine_ops::advance(&mut rt, pos, 240, machine_ops::STEP_TICKS) {
                                    for (di, &drop_id) in drops.iter().enumerate() {
                                        if (void_mask & (1u32 << di)) != 0 {
                                            continue;
                                        }
                                        machine_ops::give_output(host, level, &mut rt, pos, &block_id, out, (drop_id, 1));
                                    }
                                }
                            }
                        }
                    }
                    "baf2:coolant_mixer" => {
                        (drawn_this_machine, activity) = machine_ops::run_coolant_mixer(host, level, &mut rt, pos, cur_isl_power);
                    }
                    "baf2:collider" => {
                        let (slots, dists, ready) = scan_collider_lasers(&*host, level, pos);
                        let draw = (ready as f64) * COLLIDER_LASER_DRAW * 0.5;
                        let is_firing_now = {
                            let st = rt.persisted.colliders.entry(pos).or_default();
                            activity = if st.hold {
                                Activity::Paused
                            } else if st.nova_out >= 16 {
                                Activity::OutputFull
                            } else if ready == 0 || st.star_alloy < 16 || st.glow_dust < 4 {
                                Activity::NoInput
                            } else if cur_isl_power < draw {
                                Activity::NoPower
                            } else {
                                Activity::Running
                            };
                            if activity == Activity::Running {
                                drawn_this_machine = draw;
                                let gain = COLLIDER_FOCUS_BY_LASERS[(ready as usize).min(4)] / 2;
                                st.focus = st.focus.saturating_add(gain);
                                if st.focus >= COLLIDER_NOVA_FOCUS {
                                    st.focus = 0;
                                    st.star_alloy -= 16;
                                    st.glow_dust -= 4;
                                    st.nova_out += 1;
                                    rt.dirty = true;
                                }
                                true
                            } else {
                                false
                            }
                        };
                        // ACTIVE COLLIDER LASER BEAM HAZARD: walking through any firing beam deals real damage!
                        if is_firing_now {
                            let dirs: [[i32; 3]; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];
                            for (i, dir) in dirs.iter().enumerate() {
                                if slots[i] == 2 {
                                    let dist = i32::from(dists[i]);
                                    firing.insert([pos[0] + dir[0] * dist, pos[1], pos[2] + dir[2] * dist]);
                                }
                            }
                            let cx = pos[0] as f64 + 0.5;
                            let cy = pos[1] as f64 + 0.5;
                            let cz = pos[2] as f64 + 0.5;
                            for &p in &active_players {
                                // P0-17: Collider lasers ONLY hurt players inside `DIM_ISLANDS` on the same slot!
                                if player_dim_id(&*host, p) != DIM_ISLANDS {
                                    continue;
                                }
                                let ent = EntityRef::from(p);
                                let Some(pp) = ent.position(&*host) else {
                                    continue;
                                };
                                if !border_guard::same_slot_f64(isl_idx, pp) {
                                    continue;
                                }
                                // Check vertical overlap with beam center (cy) against player body [py .. py + 1.8]
                                if pp[1] > cy + 0.45 || pp[1] + 1.85 < cy - 0.35 {
                                    continue;
                                }
                                let mut hit_beam = false;
                                for (i, d) in dirs.iter().enumerate() {
                                    if slots[i] != 2 || dists[i] == 0 {
                                        continue;
                                    }
                                    let seg_len = dists[i] as f64;
                                    let bx = cx + d[0] as f64 * seg_len;
                                    let bz = cz + d[2] as f64 * seg_len;
                                    let vx = bx - cx;
                                    let vz = bz - cz;
                                    let len_sq = vx * vx + vz * vz;
                                    if len_sq < 0.01 {
                                        continue;
                                    }
                                    let t = (((pp[0] - cx) * vx + (pp[2] - cz) * vz) / len_sq)
                                        .clamp(0.05, 0.95);
                                    let proj_x = cx + t * vx;
                                    let proj_z = cz + t * vz;
                                    let dist_sq = (pp[0] - proj_x).powi(2) + (pp[2] - proj_z).powi(2);
                                    if dist_sq <= 0.56 * 0.56 {
                                        hit_beam = true;
                                        break;
                                    }
                                }
                                if hit_beam {
                                    // Defer `ent.hurt(...)` until `self.runtime` is released so
                                    // synchronous `Hooks::living_incoming_damage` cannot self-deadlock!
                                    deferred_laser_hits.push((p, cy, pp));
                                }
                            }
                        }
                    }
                    _ => {
                        let cat = classify_block(&block_id);
                        if matches!(cat, BlockCategory::Processor | BlockCategory::Assembler)
                            && native_slots::slot_layout(&block_id).is_some()
                        {
                            (drawn_this_machine, activity) =
                                machine_ops::run_processor(host, level, &mut rt, pos, &block_id, out, tick, cur_isl_power);
                        }
                    }
                }
                // Only these machines can intentionally return to idle here. Lasers and storage
                // depend on the result of the entire step and are synchronized below.
                if activity != Activity::Idle || matches!(block_id.as_str(),
                    "baf2:condenser" | "baf2:water_pump" | "baf2:tree_cutter" |
                    "baf2:wireless_terminal" | "baf2:forge_hopper")
                {
                    machine_visuals::sync(host, level, &mut rt, pos, activity);
                }
                if drawn_this_machine > 0.0 {
                    rt.live.draw_per_s.insert(pos, (drawn_this_machine * 2.0).round() as u32);
                    let avail = avail_power_by_island.entry(isl_idx).or_insert(cur_isl_power);
                    deduct_island_power_budget(
                        avail,
                        delta_by_island.entry(isl_idx).or_insert(0.0),
                        drawn_this_machine,
                    );
                }
                *slot_sim_ns.entry(isl_idx).or_insert(0) += m_t0.elapsed().as_nanos();
            }

            // 3b. TICK ALL INFINITELY EXPANDABLE NUCLEAR REACTORS (2 Hz = 0.5s step)
            let showcase_anchor = world_gen::all_sandbox_reactor_anchor();
            let reactor_anchors: Vec<[i32; 3]> = rt.persisted.reactors.keys().copied().collect();
            for anchor in reactor_anchors {
                let isl_idx = SlotCoord::from_world_xz(anchor[0], anchor[2]);
                // P1-21: Pause reactor simulation cleanly when its island is in `GracePeriod` / `Loading` / `Unloading`!
                if !rt.slots.is_slot_strictly_active(isl_idx) {
                    continue;
                }
                let r_t0 = std::time::Instant::now();
                let det_opt = if let Some((cached_tick, cached_det)) =
                    rt.reactor_detect_cache.get(&anchor)
                    && tick.saturating_sub(*cached_tick) < 40
                {
                    cached_det.clone()
                } else {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    let d = reactor::detect_multiblock(&reader, anchor);
                    rt.reactor_detect_cache.insert(anchor, (tick, d.clone()));
                    d
                };
                let Some(det) = det_opt else {
                    // P0-12: Refund stored Uranium Pellets & Spent Pellets BEFORE removing a broken
                    // reactor so mining `min_pos` NEVER silently destroys fuel/waste!
                    if let Some(removed) = rt.persisted.reactors.remove(&anchor) {
                        let refund_member = rt
                            .slots
                            .island_at_slot(isl_idx)
                            .and_then(|iid| {
                                rt.player_home_island
                                    .iter()
                                    .find(|(_, id)| id.as_str() == iid)
                                    .and_then(|(&u, _)| host.player(u))
                            });
                        for (item_id, qty) in [
                            ("baf2:uranium_pellet", removed.fuel_pellets),
                            ("baf2:spent_pellet", removed.waste_stored),
                        ] {
                            if qty == 0 {
                                continue;
                            }
                            if let Some(p) = refund_member {
                                give_item(host, p, item_id, qty);
                            } else if let Some(st) = make_stack(&*host, item_id, qty.min(64)) {
                                let _ = level.spawn_item(
                                    host,
                                    anchor[0] as f64 + 0.5,
                                    anchor[1] as f64 + 1.0,
                                    anchor[2] as f64 + 0.5,
                                    st,
                                    0,
                                );
                            }
                        }
                    }
                    continue;
                };
                if det.min_pos != anchor {
                    if let Some(moved) = rt.persisted.reactors.remove(&anchor) {
                        rt.persisted.reactors.entry(det.min_pos).or_insert(moved);
                    }
                    continue;
                }
                // Kept for the quest evaluator, which reads state and does not scan blocks.
                if let Some(st) = rt.persisted.reactors.get_mut(&anchor) {
                    st.complete = det.valid;
                }
                let isl_idx = SlotCoord::from_world_xz(anchor[0], anchor[2]);
                let is_showcase = self.allow_sandbox && anchor == showcase_anchor;
                let (coolant, coolant_net_ids) = reactor_coolant_info(&*host, level, &rt, &det);
                let internal_water_cap = det.internal_water_cap();
                let waste_cap = det.waste_cap();

                // Auto-top-up showcase reactor fuel/water on Ile ALL so showcase matches screenshot smoothly!
                if is_showcase {
                    let st = rt.persisted.reactors.entry(anchor).or_default();
                    if st.fuel_pellets < 345 {
                        st.fuel_pellets = 345;
                    }
                    if st.water_stored < internal_water_cap {
                        st.water_stored = internal_water_cap;
                    }
                }

                let (
                    was_running,
                    prev_visual,
                    power_pct,
                    overdrive,
                    fuel_boost,
                    fuel_pellets,
                    waste_stored,
                    internal_water,
                ) = {
                    let st = rt.persisted.reactors.entry(anchor).or_default();
                    (
                        st.running,
                        (st.last_visual_active, st.last_visual_danger),
                        st.power_pct,
                        st.overdrive,
                        st.fuel_boost_ticks,
                        st.fuel_pellets,
                        st.waste_stored,
                        st.water_stored,
                    )
                };

                let total_water_stored = internal_water.saturating_add(coolant.network_stored);
                // D-BETA-04: Pause fission whenever the waste buffer is full instead of voiding spent pellets!
                let waste_full = !is_showcase && waste_stored >= waste_cap;
                let active_run = det.valid && was_running && !waste_full;
                let phys = reactor::compute_reactor_physics(reactor::PhysicsInput {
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
                    water_stored: total_water_stored,
                    fuel_pellets,
                    waste_stored,
                    running: active_run,
                    power_pct,
                    overdrive,
                    fuel_boost_ticks: fuel_boost,
                });
                // A complete reactor that can make 12,000 power a second.
                if det.valid && phys.max_power_mw >= 12_000 {
                    record_quest_event_at(&mut rt, anchor, QuestEvent::ReactorPower12k);
                }

                // Water buffer update for this 0.5s step (2 Hz)
                let supply_step = (coolant.supply_per_sec as f64 * 0.5).round() as u32;
                let demand_step = (phys.water_rate_per_s as f64 * 0.5).round() as u32;
                let mut net_drain_needed = 0u32;

                let mut melted_down = false;
                let mut produced_waste: u32 = 0;
                let mut play_alarm = false;

                let (cur_heat_pct, is_now_running, producing, danger) = {
                    let st = rt.persisted.reactors.entry(anchor).or_default();
                    if !det.valid && st.running {
                        st.running = false;
                    }
                    if st.fuel_boost_ticks > 0 {
                        st.fuel_boost_ticks = st.fuel_boost_ticks.saturating_sub(10);
                    }

                    // Update internal water buffer from real piped surplus/deficit ONLY (no idle phantom fill!)
                    if supply_step >= demand_step {
                        if supply_step > 0 {
                            let surplus = supply_step - demand_step;
                            st.water_stored = st.water_stored.saturating_add(surplus).min(internal_water_cap);
                        }
                    } else {
                        let deficit = demand_step - supply_step;
                        let from_internal = deficit.min(st.water_stored);
                        st.water_stored -= from_internal;
                        net_drain_needed = deficit - from_internal;
                    }

                    // Smooth vertical thermometer convergence (`0..=120%`)
                    if st.heat_pct < phys.target_heat_pct {
                        st.heat_pct = (st.heat_pct + 4).min(phys.target_heat_pct);
                    } else if st.heat_pct > phys.target_heat_pct {
                        st.heat_pct = st.heat_pct.saturating_sub(3).max(phys.target_heat_pct);
                    }
                    st.temp_c = reactor::heat_pct_to_temp_c(st.heat_pct);
                    st.coolant_pct = phys.target_coolant_pct;

                    if st.running && !waste_full && st.fuel_pellets > 0 && phys.power_mw > 0 {
                        *delta_by_island.entry(isl_idx).or_insert(0.0) += (phys.power_mw as f64) * 0.5;

                        // Smooth 1:1 fractional Uranium Pellet consumption -> Nuclear Waste
                        let pellets_step = (phys.pellets_per_min as f64) / 120.0;
                        st.fuel_frac += pellets_step;
                        let whole = st.fuel_frac.floor() as u32;
                        if whole > 0 {
                            let consumed = whole.min(st.fuel_pellets);
                            st.fuel_frac -= consumed as f64;
                            if !is_showcase {
                                st.fuel_pellets = st.fuel_pellets.saturating_sub(consumed);
                            }
                            produced_waste = consumed;
                        }

                        // D-BETA-04: TRUE ONLINE DESTRUCTIVE MELTDOWN at 120% heat (NEVER offline!)
                        if !is_showcase && st.heat_pct >= reactor::HEAT_MELTDOWN_PCT {
                            st.running = false;
                            st.set_power_pct(0);
                            st.overdrive = false;
                            st.fuel_pellets = 0;
                            st.heat_pct = 95;
                            melted_down = true;
                            play_alarm = true;
                            st.last_alarm_tick = tick;
                        } else if st.heat_pct >= reactor::HEAT_HOT_PCT
                            && tick.saturating_sub(st.last_alarm_tick) >= 60
                        {
                            play_alarm = true;
                            st.last_alarm_tick = tick;
                        }
                    }

                    let now_run = st.running && !waste_full && st.fuel_pellets > 0;
                    st.last_visual_active = now_run && phys.power_mw > 0;
                    st.last_visual_danger = st.running && st.heat_pct >= reactor::HEAT_HOT_PCT;
                    (st.heat_pct, now_run, st.last_visual_active, st.last_visual_danger)
                };

                // Execute real destructive Meltdown inside the chamber: fuel/graphite/coolant -> `baf2:reactor_slag`!
                if melted_down {
                    if let Some(slag_st) = host.block_state_id("baf2:reactor_slag") {
                        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
                        for y in (det.min_pos[1] + 1)..det.max_pos[1] {
                            for z in (det.min_pos[2] + 1)..det.max_pos[2] {
                                for x in (det.min_pos[0] + 1)..det.max_pos[0] {
                                    let p = [x, y, z];
                                    if let Some(k) = level.block(&*host, p)
                                        && matches!(
                                            k.id(&*host).as_str(),
                                            "baf2:fuel_rod"
                                                | "baf2:uranium_block"
                                                | "baf2:graphite_block"
                                                | "baf2:coolant_channel"
                                                | "minecraft:water"
                                        )
                                    {
                                        let _ = level.set_block(host, p, slag_st, flags);
                                        rt.machines.remove(&p);
                                    }
                                }
                            }
                        }
                    }
                    rt.dirty = true;
                }

                if net_drain_needed > 0 && !coolant_net_ids.is_empty() {
                    drain_fluid_networks(&mut rt, &coolant_net_ids, net_drain_needed);
                }

                if is_now_running && coolant.coolant_kind >= 2 {
                    record_quest_event_at(&mut rt, anchor, QuestEvent::ReactorOnCryo);
                }
                if is_now_running && overdrive && tick.is_multiple_of(20) {
                    record_quest_event_at(&mut rt, anchor, QuestEvent::OverdriveSecond);
                }
                if (producing, danger) != prev_visual {
                    reactor::sync_frame_active_visual(host, level, &det.shell_frames, producing, danger);
                }

                // Auto-eject 1:1 Nuclear Waste out any `output` port onto adjacent belt/silo, else buffer up to `waste_cap`
                if produced_waste > 0 {
                    let mut remaining_waste = produced_waste;
                    for _ in 0..produced_waste {
                        let mut ejected = false;
                        for port in &det.ports {
                            if port.mode % 4 == 1 {
                                let d = facing_delta(&port.facing);
                                let dst = [port.pos[0] + d[0], port.pos[1], port.pos[2] + d[2]];
                                if border_guard::same_slot_xz(port.pos, dst)
                                    && emit_from_machine(host, level, &mut rt, dst, "baf2:spent_pellet")
                                {
                                    ejected = true;
                                    record_quest_event_at(&mut rt, port.pos, QuestEvent::SpentPelletBelted);
                                    break;
                                }
                            }
                        }
                        if ejected {
                            remaining_waste -= 1;
                        } else {
                            break;
                        }
                    }
                    if remaining_waste > 0 {
                        let st = rt.persisted.reactors.entry(anchor).or_default();
                        st.waste_stored = st.waste_stored.saturating_add(remaining_waste).min(waste_cap);
                    }
                    rt.dirty = true;
                }

                // Scale reactor steam/smoke/flame particles cleanly by `heat_pct` (`<50`, `50..89`, `90..99`, `>=100`)
                let cx = (det.min_pos[0] + det.max_pos[0]) as f64 * 0.5 + 0.5;
                let top_y = det.max_pos[1] as f64 + 1.15;
                let cz = (det.min_pos[2] + det.max_pos[2]) as f64 * 0.5 + 0.5;
                let near_reactor = player_positions.iter().any(|pp| {
                    let dx = pp[0] - cx;
                    let dz = pp[2] - cz;
                    dx * dx + dz * dz <= 36.0 * 36.0
                });
                if near_reactor && tick % 20 == 0 && (is_now_running || cur_heat_pct >= 20) {
                    let spread_x = (det.dims[0] as f64 * 0.25).clamp(0.4, 2.5);
                    let spread_z = (det.dims[2] as f64 * 0.25).clamp(0.4, 2.5);
                    match cur_heat_pct {
                        0..=49 => {
                            // Cold: minimal wispy steam
                            if tick % 40 == 0 {
                                spawn_particle(
                                    host,
                                    level,
                                    |p| p.steam,
                                    [cx, top_y, cz],
                                    [spread_x * 0.6, 0.15, spread_z * 0.6],
                                    0.02,
                                    1,
                                );
                            }
                        }
                        50..=89 => {
                            // Warm: steady white steam plume
                            spawn_particle(
                                host,
                                level,
                                |p| p.steam,
                                [cx, top_y, cz],
                                [spread_x, 0.22, spread_z],
                                0.03,
                                4,
                            );
                        }
                        90..=99 => {
                            // Hot: heavy steam + dark warning smoke
                            spawn_particle(
                                host,
                                level,
                                |p| p.steam,
                                [cx, top_y, cz],
                                [spread_x, 0.25, spread_z],
                                0.04,
                                6,
                            );
                            spawn_particle(
                                host,
                                level,
                                |p| p.large_smoke,
                                [cx, top_y + 0.25, cz],
                                [spread_x, 0.3, spread_z],
                                0.04,
                                5,
                            );
                        }
                        _ => {
                            // Critical (>= 100%): heavy dark smoke + open flames + alarm!
                            spawn_particle(
                                host,
                                level,
                                |p| p.large_smoke,
                                [cx, top_y + 0.3, cz],
                                [spread_x, 0.35, spread_z],
                                0.05,
                                8,
                            );
                            spawn_particle(
                                host,
                                level,
                                |p| p.flame,
                                [cx, top_y, cz],
                                [spread_x, 0.25, spread_z],
                                0.04,
                                6,
                            );
                        }
                    }
                }
                // Smooth cinematic low-frequency nuclear turbine hum near any running reactor (`DIM_ISLANDS` same-slot only `P0-17`!)
                if is_now_running && tick % 50 == 0 {
                    for &p in &active_players {
                        if player_dim_id(&*host, p) != DIM_ISLANDS {
                            continue;
                        }
                        if let Some(pp) = EntityRef::from(p).position(&*host) {
                            if !border_guard::same_slot_f64(isl_idx, pp) {
                                continue;
                            }
                            let dx = pp[0] - cx;
                            let dz = pp[2] - cz;
                            let dist = (dx * dx + dz * dz).sqrt();
                            if dist <= 24.0 {
                                let vol = (0.32 * (1.0 - dist / 26.0)).clamp(0.08, 0.32) as f32;
                                play_oneshot(host, level, &mut rt, p, "baf2:reactor_hum", vol, 1.0);
                            }
                        }
                    }
                }
                if play_alarm {
                    for &p in &active_players {
                        if player_dim_id(&*host, p) != DIM_ISLANDS {
                            continue;
                        }
                        if let Some(pp) = EntityRef::from(p).position(&*host) {
                            if !border_guard::same_slot_f64(isl_idx, pp) {
                                continue;
                            }
                            let dx = pp[0] - cx;
                            let dz = pp[2] - cz;
                            if dx * dx + dz * dz <= 32.0 * 32.0 {
                                play_oneshot(host, level, &mut rt, p, "baf2:reactor_alarm", 0.42, 1.0);
                                if melted_down {
                                    set_toast(
                                        &mut rt,
                                        p.uuid(),
                                        "FUSION DU RÉACTEUR (120 %) ! Cœur fondu en scories — clique sur Démonter.",
                                    );
                                } else if cur_heat_pct >= 100 {
                                    set_toast(
                                        &mut rt,
                                        p.uuid(),
                                        "SURCHAUFFE CRITIQUE (>= 100 %) — fusion imminente à 120 % ! Ajoute de l'Eau ou du Cryo !",
                                    );
                                }
                            }
                        }
                    }
                }
                *slot_sim_ns.entry(isl_idx).or_insert(0) += r_t0.elapsed().as_nanos();
            }

            // Refresh O(1) per-slot machine counts & power capacities once per second (1 Hz)
            if tick % 20 == 0 || rt.slot_stats_tick == 0 {
                rt.refresh_slot_stats_cache();
            }

            // Commit independent per-island energy pools (strictly ONLY for actively simulating islands `P1-21`!)
            let active_slots = rt.slots.all_simulating_slots();
            let mut charge_levels = HashMap::new();
            let mut active_ids = HashSet::with_capacity(active_slots.len());
            for (isl_id, slot) in &active_slots {
                active_ids.insert(isl_id.clone());
                let sim_ms = (*slot_sim_ns.get(slot).unwrap_or(&0) as f32) / 1_000_000.0;
                self.staff.record_island_tick_ms(isl_id, sim_ms);
                let d = delta_by_island.get(slot).copied().unwrap_or(0.0);
                let cap = power_capacity_for_slot(&rt, *slot);
                let next_p = (slot_power_get(&rt, *slot) + d).clamp(0.0, cap);
                charge_levels.insert(*slot, machine_visuals::charge(next_p, cap));
                if let Some(prog) = rt.island_progress.get_mut(isl_id) {
                    prog.power = next_p;
                    prog.power_net_per_sec = d * 2.0;
                }
            }
            for (pos, slot) in storage {
                if let Some(&state) = charge_levels.get(&slot) {
                    machine_visuals::sync(host, level, &mut rt, pos, state);
                }
            }
            for pos in lasers {
                let activity = if firing.contains(&pos) { Activity::Running } else { Activity::Idle };
                machine_visuals::sync(host, level, &mut rt, pos, activity);
            }
            self.staff.prune_unloaded_island_ticks(&active_ids);

            // Per-island Core Charge Rate & Hold progression (S1..A5 tiers, 1 Hz) — enforces BOTH
            // `charge_power_per_s` AND real `charge_items` consumption from island Silos (`P0-19`)!
            if tick % 20 == 0 {
                let mut completed_slots: Vec<SlotCoord> = Vec::new();
                for (isl_id, slot) in &active_slots {
                    let next_spec_opt = rt.island_progress.get(isl_id).and_then(|p| {
                        if !p.core_charge_active {
                            return None;
                        }
                        let next = next_tier_spec(p.core_tier)?;
                        (next.charge_seconds > 0).then_some(next)
                    });
                    if let Some(next) = next_spec_opt {
                        let need_w = next.charge_power_per_s as f64;
                        let req_s = next.charge_seconds;
                        // A full Charge takes nothing more while the Core waits for an item or a mission.
                        if rt.island_progress.get(isl_id).is_some_and(|p| p.core_charge_elapsed >= req_s) {
                            completed_slots.push(*slot);
                            continue;
                        }
                        let has_power = rt
                            .island_progress
                            .get(isl_id)
                            .is_some_and(|p| p.power >= need_w);
                        if !has_power {
                            continue;
                        }
                        // D-BETA-03 (`P0-11`): Check belted Core Charge items FIRST + island Silos as fallback!
                        let mut item_plan: Vec<(&'static str, u32, f64)> = Vec::new();
                        let mut items_ready = true;
                        for ci in next.charge_items {
                            let key = (isl_id.clone(), ci.item_id.to_owned());
                            let cur_frac = rt.core_charge_frac.get(&key).copied().unwrap_or(0.0);
                            let next_acc = cur_frac + (ci.per_min as f64 / 60.0);
                            let whole_need = next_acc.floor() as u32;
                            let belted = rt.core_charge_belted.get(&key).copied().unwrap_or(0);
                            let avail = belted.saturating_add(count_silo_item_for_slot(&rt, *slot, ci.item_id));
                            // Require stock >= max(1, whole_need) so an empty factory can never coast for 59s!
                            if avail < whole_need.max(1) {
                                items_ready = false;
                                break;
                            }
                            item_plan.push((ci.item_id, whole_need, next_acc - whole_need as f64));
                        }
                        if !items_ready {
                            continue;
                        }
                        for (item_id, whole_need, rem_frac) in item_plan {
                            if whole_need > 0 {
                                let key = (isl_id.clone(), item_id.to_owned());
                                let mut rem = whole_need;
                                if let Some(b) = rt.core_charge_belted.get_mut(&key) {
                                    let take = (*b).min(rem);
                                    *b -= take;
                                    rem -= take;
                                }
                                if rem > 0 {
                                    let _ = consume_silo_item_for_slot(host, level, &mut rt, *slot, item_id, rem);
                                }
                            }
                            rt.core_charge_frac
                                .insert((isl_id.clone(), item_id.to_owned()), rem_frac);
                        }
                        if let Some(prog) = rt.island_progress.get_mut(isl_id) {
                            prog.power = (prog.power - need_w).max(0.0);
                            prog.core_charge_elapsed = (prog.core_charge_elapsed + 1).min(req_s);
                            if prog.core_charge_elapsed >= req_s {
                                completed_slots.push(*slot);
                            }
                        }
                        rt.dirty = true;
                    }
                }
                for slot in completed_slots {
                    try_complete_core_tier(host, level, &mut rt, slot, None);
                }
            }

            // Keep ALL Sandbox Showcase Generators, Collider (respecting Hold!), & 10x11x10 Nuclear Reactor stocked
            if self.allow_sandbox {
                let [ax, ay, az] = world_gen::island_origin(world_gen::ALL_SANDBOX_ISLAND_INDEX);
                if let Some(cst) = rt.persisted.colliders.get_mut(&[ax + 5, ay + 1, az + 6]) {
                    if cst.star_alloy < 32 {
                        cst.star_alloy = 64;
                    }
                    if cst.glow_dust < 8 {
                        cst.glow_dust = 16;
                    }
                    if cst.nova_out >= 14 {
                        cst.nova_out = 4;
                    }
                }
                let r_anchor = world_gen::all_sandbox_reactor_anchor();
                if let Some(rstate) = rt.persisted.reactors.get_mut(&r_anchor) {
                    if rstate.water_stored < 240_000 {
                        rstate.water_stored = 421_000;
                    }
                    if rstate.fuel_pellets < 120 {
                        rstate.fuel_pellets = 345;
                    }
                }
                for (spos, fuel_id, ticks) in [
                    ([ax - 8, ay + 1, az], "minecraft:coal", 400u32),
                    ([ax - 6, ay + 1, az], "baf2:voltite_cell", 800u32),
                ] {
                    if let Some(m) = rt.persisted.machine_slots.get_mut(&spos)
                        && m.burn_ticks < 20
                    {
                        m.burn_ticks = ticks;
                    }
                    if native_slots::read_slot(&*host, level, spos, 0).is_none() {
                        let _ = native_slots::write_slot(host, level, spos, 0, Some((fuel_id, 32)));
                    }
                }
            }

            // D-BETA-02 (`P0-07`): Recharge depleted player Barriers after 5s out of combat,
            // drawing 1 E per barrier point from the player's home island energy pool!
            for &p in &active_players {
                let uid = p.uuid();
                let bmax = barrier_max_for_player(&rt, uid) as f32;
                let cur = *rt.player_barrier_cur.entry(uid).or_insert(bmax);
                if cur < bmax {
                    let last_hit = rt.player_barrier_last_hit_tick.get(&uid).copied().unwrap_or(0);
                    if tick.saturating_sub(last_hit) >= 100 {
                        let tier = rt.player_progress(uid).core_tier.max(1);
                        let rate_per_step = barrier_recharge_per_half_sec(tier);
                        let want = (bmax - cur).min(rate_per_step);
                        if let Some(hslot) = rt.try_slot_for_player(uid) {
                            let avail_e = slot_power_get(&rt, hslot);
                            let draw = f64::from(want).min(avail_e);
                            if draw > 0.05 {
                                slot_power_set(&mut rt, hslot, (avail_e - draw).max(0.0));
                                rt.player_barrier_cur.insert(uid, (cur + draw as f32).min(bmax));
                            }
                        }
                    }
                } else if cur > bmax {
                    rt.player_barrier_cur.insert(uid, bmax);
                }
            }

            // Rate-limited crisp native machine particles (every 20 ticks = 1 Hz, <= 28 blocks from player)
            if tick % 20 == 0 && !player_positions.is_empty() {
                let mut emitted_p = 0u32;
                let machine_snap: Vec<([i32; 3], String, bool, bool)> = rt
                    .machines
                    .iter()
                    .map(|(&p, id)| {
                        let active = rt.live.visuals.get(&p) == Some(&Activity::Running);
                        let elec = rt.persisted.electrified.contains(&p);
                        (p, id.clone(), active, elec)
                    })
                    .collect();
                for (mpos, bid, active, elec) in machine_snap {
                    if emitted_p >= 18 {
                        break;
                    }
                    let mx = mpos[0] as f64 + 0.5;
                    let my = mpos[1] as f64 + 1.05;
                    let mz = mpos[2] as f64 + 0.5;
                    let near = player_positions.iter().any(|pp| {
                        let dx = pp[0] - mx;
                        let dz = pp[2] - mz;
                        dx * dx + dz * dz <= 28.0 * 28.0
                    });
                    if !near {
                        continue;
                    }
                    match bid.as_str() {
                        "baf2:smelter" | "baf2:alloy_kiln" | "baf2:generator" if active => {
                            spawn_particle(host, level, |p| p.flame, [mx, my, mz], [0.22, 0.12, 0.22], 0.02, 2);
                            emitted_p += 1;
                        }
                        "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill" if active => {
                            spawn_particle(host, level, |p| p.crit, [mx, mpos[1] as f64 + 0.2, mz], [0.25, 0.1, 0.25], 0.04, 2);
                            emitted_p += 1;
                        }
                        "baf2:crusher" | "baf2:press" | "baf2:shatter_mill" if active => {
                            spawn_particle(host, level, |p| p.smoke, [mx, my, mz], [0.2, 0.12, 0.2], 0.01, 2);
                            emitted_p += 1;
                        }
                        "baf2:volt_engine" | "baf2:collider" if active => {
                            spawn_particle(host, level, |p| p.electric_spark, [mx, my + 0.2, mz], [0.35, 0.3, 0.35], 0.04, 3);
                            emitted_p += 1;
                        }
                        "baf2:water_pump" if active => {
                            spawn_particle(host, level, |p| p.splash, [mx, my, mz], [0.22, 0.12, 0.22], 0.03, 2);
                            emitted_p += 1;
                        }
                        "baf2:coolant_mixer" if active => {
                            spawn_particle(host, level, |p| p.snowflake, [mx, my, mz], [0.22, 0.18, 0.22], 0.02, 2);
                            emitted_p += 1;
                        }
                        // The core already breathes through its textures. Its particles mark a level-up.
                        "baf2:homestead_core" => {}
                        "baf2:star_forge" | "baf2:sky_tap" if bid != "baf2:sky_tap" || active => {
                            spawn_particle(host, level, |p| p.enchant, [mx, my + 0.3, mz], [0.35, 0.35, 0.35], 0.05, 2);
                            emitted_p += 1;
                        }
                        _ if elec && active => {
                            spawn_particle(host, level, |p| p.electric_spark, [mx, my, mz], [0.25, 0.15, 0.25], 0.03, 2);
                            emitted_p += 1;
                        }
                        _ => {}
                    }
                }
            }

            // Quests: once a second, every open quest whose goal is true completes (`quests.rs`).
            if tick % 20 == 0 {
                advance_quests(host, level, &mut rt, &active_players);
                for &player in &active_players {
                    gear::tick_nova_sight(host, &mut rt.nova_sight, player);
                }
                post_quest_banners(&mut rt, &active_players);
            }

            for &p in &active_players {
                let uuid = p.uuid();
                let p_dim = player_dim_id(&*host, p);
                if let Some(ppos) = EntityRef::from(p).position(&*host) {
                    let px = ppos[0].floor() as i32;
                    let py = ppos[1].floor() as i32;
                    let pz = ppos[2].floor() as i32;
                    // P0-17: Charging Pad & Belt Auto-Ingestion ONLY run when the player is in `DIM_ISLANDS`!
                    if p_dim == DIM_ISLANDS {
                        let pad_pos = if rt
                            .machines
                            .get(&[px, py, pz])
                            .is_some_and(|id| id == "baf2:charging_pad")
                        {
                            Some([px, py, pz])
                        } else if rt
                            .machines
                            .get(&[px, py - 1, pz])
                            .is_some_and(|id| id == "baf2:charging_pad")
                        {
                            Some([px, py - 1, pz])
                        } else {
                            None
                        };
                        if let Some(pp) = pad_pos
                            && self.can_edit_pos_with_rt(&*host, level, &rt, p, pp).is_ok()
                        {
                            let cur_ch = rt.sky_charges.get(&uuid).copied().unwrap_or(20);
                            let pad_slot = SlotCoord::from_world_xz(pp[0], pp[2]);
                            let mut cur_p = slot_power_get(&rt, pad_slot);
                            if cur_ch < 20 && cur_p >= 5.0 {
                                rt.sky_charges.insert(uuid, (cur_ch + 2).min(20));
                                cur_p = (cur_p - 5.0).max(0.0);
                                slot_power_set(&mut rt, pad_slot, cur_p);
                                rt.dirty = true;
                            }
                            // Charging Pad energy repair: repair 15 durability on the first worn
                            // `baf2:*` gear item in inventory for 10.0 island power (2 Hz).
                            if cur_p >= 10.0
                                && let Some((slot_idx, mut worn_st)) = p
                                    .inventory_slots(&*host)
                                    .unwrap_or_default()
                                    .into_iter()
                                    .find(|(_, st)| {
                                        st.count() > 0
                                            && st.is_damaged()
                                            && st.item().id(&*host).starts_with("baf2:")
                                    })
                            {
                                let next_dmg = worn_st.damage().saturating_sub(15);
                                worn_st.set_damage(next_dmg);
                                if p.set_inventory_slot(host, slot_idx, Some(worn_st)).is_ok() {
                                    let next_p = (cur_p - 10.0).max(0.0);
                                    slot_power_set(&mut rt, pad_slot, next_p);
                                    rt.dirty = true;
                                }
                            }
                        }

                        // Debit a dropped stack in place. Preserve pickup delay, motion and age.
                        let p_slot = SlotCoord::from_world_xz(px, pz);
                        if rt.slots.is_slot_strictly_active(p_slot) {
                            let bmin = [ppos[0] - 18.0, ppos[1] - 4.0, ppos[2] - 18.0];
                            let bmax = [ppos[0] + 18.0, ppos[1] + 4.0, ppos[2] + 18.0];
                            if let Some(ents) = level.entities_in(&*host, bmin, bmax) {
                                for e in ents {
                                    if let Some(item_ent) = host.item_entity(e)
                                        && let Some(epos) = e.position(&*host)
                                        && border_guard::same_slot_f64(p_slot, epos)
                                        && let Some(stack) = item_ent.stack(&*host)
                                        && belts::can_transport(&stack)
                                        && item_ent.target(&*host).is_none()
                                        && !e
                                            .tags(&*host)
                                            .is_some_and(|tags| tags.iter().any(|t| t == OFF_BELT_TAG))
                                    {
                                        let bx = epos[0].floor() as i32;
                                        let by = epos[1].floor() as i32;
                                        let bz = epos[2].floor() as i32;
                                        let belt_pos = [
                                            [bx, by, bz],
                                            [bx, by - 1, bz],
                                        ]
                                        .into_iter()
                                        .find(|&bp| {
                                            p_slot.contains_xz(bp)
                                                && level
                                                    .block(&*host, bp)
                                                    .is_some_and(|k| recipes::is_belt_block(&k.id(&*host)))
                                        });
                                        if let Some(bp) = belt_pos {
                                            let iid = stack.item().id(&*host);
                                            let bf = level
                                                .block_property(&*host, bp, "facing")
                                                .unwrap_or_else(|| "east".to_owned());
                                            if rt.belts.insert_after(bp, &iid, &bf, || match stack.shrink(1) {
                                                Some(remainder) => matches!(item_ent.set_stack(host, remainder), Ok(true)),
                                                None => e.discard(host),
                                            }) {
                                                rt.dirty = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Pull Charm passive item magnet (2 Hz): operates strictly inside the player's
                    // ACTUAL level (`P0-17`) and NEVER pulls items across slot borders or from visited islands (`P0-16`)!
                    if p_dim != DIM_HUB
                        && p_dim != DIM_WILDS_TRANSIT
                        && count_item_in_inventory(&*host, p, "baf2:pull_charm") > 0
                        && let Some(p_level) = EntityRef::from(p).level(&*host)
                    {
                        let p_slot = SlotCoord::from_world_xz(px, pz);
                        let min = [ppos[0] - 10.0, ppos[1] - 4.0, ppos[2] - 10.0];
                        let max = [ppos[0] + 10.0, ppos[1] + 4.0, ppos[2] + 10.0];
                        if let Some(ents) = p_level.entities_in(&*host, min, max) {
                            for e in ents {
                                if let Some(item_ent) = host.item_entity(e)
                                    && let Some(epos) = e.position(&*host)
                                    && let Some(stack) = item_ent.stack(&*host)
                                {
                                    if p_dim == DIM_ISLANDS {
                                        let bp = [
                                            epos[0].floor() as i32,
                                            epos[1].floor() as i32,
                                            epos[2].floor() as i32,
                                        ];
                                        if !border_guard::same_slot_f64(p_slot, epos)
                                            || self.can_edit_pos_with_rt(&*host, p_level, &rt, p, bp).is_err()
                                        {
                                            continue;
                                        }
                                    }
                                    // Preserve exact stack durability (`give_stack`) so Pull Charm never free-repairs tools!
                                    if p.give_stack(host, stack).is_ok() {
                                        let _ = e.discard(host);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            } // drop `rt` lock before invoking synchronous `ent.hurt(...)` hooks!
            for (p, cy, pp) in deferred_laser_hits {
                let hurt_ok = EntityRef::from(p)
                    .hurt(host, "minecraft:lightning_bolt", 4.0, None, None)
                    .unwrap_or(false);
                if hurt_ok {
                    spawn_particle(
                        host,
                        level,
                        |pal| pal.electric_spark,
                        [pp[0], cy + 0.2, pp[2]],
                        [0.35, 0.35, 0.35],
                        0.08,
                        10,
                    );
                    spawn_particle(
                        host,
                        level,
                        |pal| pal.flame,
                        [pp[0], cy + 0.1, pp[2]],
                        [0.25, 0.25, 0.25],
                        0.04,
                        6,
                    );
                    let mut rt = self.runtime.lock().unwrap();
                    play_oneshot(host, level, &mut rt, p, "baf2:power_pulse", 0.72, 1.55);
                    set_toast(&mut rt, p.uuid(), "Danger : faisceau laser actif !");
                    push_hud_sync(host, level, &mut rt, p);
                }
            }
        }

        // A delivery can cause the very machine or belt being stepped to move.
        // Finish the handoff, all source debits and the machine pass first.
        {
            let mut rt = self.runtime.lock().unwrap();
            if !rt.pending_core_deliveries.is_empty() {
                let pending = std::mem::take(&mut rt.pending_core_deliveries);
                for slot in pending {
                    try_complete_core_tier(host, level, &mut rt, slot, None);
                }
            }
        }

        // 3c. Staggered 2 Hz HUD sync spread evenly across all 10 ticks (`P0-17`):
        // each player still syncs every 10 ticks (500 ms), avoiding 2 Hz CPU spikes on 2 vCPUs!
        {
            let online_now = host.players().server_players();
            let bucket = tick % 10;
            if online_now
                .iter()
                .any(|p| ((p.uuid() as u64) % 10) == bucket)
            {
                let mut rt = self.runtime.lock().unwrap();
                for p in online_now {
                    if ((p.uuid() as u64) % 10) == bucket {
                        push_hud_sync_if_changed(host, level, &mut rt, p);
                    }
                }
            }
        }

        // 4. Periodic 60s crash-safe SQLite checkpoint for every active island's logical state
        // batched in a SINGLE SQLite transaction (zero per-island WAL fsync storms!).
        if tick % 1200 == 0
            && let Some(db) = shared_world_db()
        {
            let mut rt = self.runtime.lock().unwrap();
            let active = rt.slots.all_simulating_slots();
            let mut owned_snaps: Vec<(String, String, u32, u32, u32, u32, f64, u32, bool)> =
                Vec::with_capacity(active.len());
            for (isl_id, slot) in active {
                let snap = extract_slot_logic_snapshot(host, &mut rt, &isl_id, slot, false);
                if let Ok(json) = serde_json::to_string(&snap) {
                    let has_data = snap.progress.core_tier > 1
                        || snap.progress.star_forge_deliveries > 0
                        || !snap.silos.is_empty()
                        || !snap.machine_slots.is_empty();
                    owned_snaps.push((
                        isl_id,
                        json,
                        snap.progress.core_tier,
                        snap.progress.starwright_stage,
                        snap.progress.starwright_done,
                        snap.progress.star_forge_deliveries,
                        snap.progress.power,
                        snap.progress.expanded_tier,
                        has_data,
                    ));
                }
            }
            let batch: Vec<world_db::LogicCheckpointRow<'_>> = owned_snaps
                .iter()
                .map(|r| world_db::LogicCheckpointRow {
                    island_id: &r.0,
                    state_json: &r.1,
                    core_tier: r.2,
                    starwright_stage: r.3,
                    starwright_done: r.4,
                    star_forge_deliveries: r.5,
                    power: r.6,
                    expanded_tier: r.7,
                    has_relevant_data: r.8,
                })
                .collect();
            let _ = db.save_island_logic_states_batch(&batch);
            rt.dirty = false;
        }

        // 5. Adaptive full-chunk voxel checkpoint (`P0-01` + `P1-10`):
        // scales cadence with active island count (15s..5m) so EVERY active island gets a full
        // voxel checkpoint every <= 5–10 minutes even at 40+ concurrent islands!
        if tick > 0 {
            let active_count = {
                let rt = self.runtime.lock().unwrap();
                rt.slots.active_count()
            };
            let interval = (6000u64 / (active_count as u64).max(1)).clamp(300, 6000);
            if tick % interval == 0 {
                let mut rt = self.runtime.lock().unwrap();
                let candidates: Vec<(String, SlotCoord)> = rt
                    .slots
                    .all_simulating_slots()
                    .into_iter()
                    .filter(|(isl_id, _)| {
                        !rt.load_jobs.iter().any(|j| j.island_id == *isl_id)
                            && !rt.unload_jobs.iter().any(|j| j.island_id == *isl_id)
                            && !rt.checkpoint_jobs.iter().any(|j| j.island_id == *isl_id)
                    })
                    .collect();
                if !candidates.is_empty() {
                    let idx = rt.next_voxel_checkpoint_idx % candidates.len();
                    rt.next_voxel_checkpoint_idx = rt.next_voxel_checkpoint_idx.wrapping_add(1);
                    let (isl_id, slot) = candidates[idx].clone();
                    rt.checkpoint_jobs
                        .push(island_store::VoxelCheckpointJob::new(isl_id, slot));
                    self.ensure_overworld_ticking(host, &mut rt);
                }
            }
            // Daily RGPD 12-month retention purge for closed in-game `/report` rows (`P0-3`).
            if tick % (20 * 86_400) == 1200
                && let Some(db) = shared_world_db()
                && let Ok(removed) = db.purge_expired_in_game_reports(365)
                && removed > 0
            {
                log::info!("baf2_engine: RGPD 365d purge removed {removed} closed in-game report(s)");
            }
        }
    }

}
