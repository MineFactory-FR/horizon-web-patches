//! `Baf2Engine` lifecycle, island persistence, teleportation and runtime helpers.

use super::*;

impl Baf2Engine {
    pub(crate) fn refresh_online_counters(&self) {
        if let Ok(map) = self.online_players.lock() {
            self.online_players_count.store(map.len(), Ordering::Relaxed);
            let active: HashSet<&str> = map.values().map(|(_, isl)| isl.as_str()).collect();
            self.active_islands_count.store(active.len(), Ordering::Relaxed);
        }
    }

    pub(crate) fn start_internal_rpc_once(&self) {
        if self.rpc_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(db) = shared_world_db().cloned() else {
            return;
        };
        let bind_addr = std::env::var("BAF2_RPC_BIND")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "127.0.0.1:25566".into());
        let world_dir = std::env::var("HORIZON_WORLD_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                world_db_path()
                    .parent()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
            });
        let rpc_secret = std::env::var("INTERNAL_RPC_SECRET")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        self.staff.hydrate_from_db(&db);
        let history = shared_history().cloned();
        rpc::spawn_rpc_server(
            bind_addr,
            rpc::RpcContext {
                db,
                world_dir,
                rpc_secret,
                allow_sandbox: self.allow_sandbox,
                started_at_unix: world_db::unix_now(),
                started_at: self.boot_started_at,
                ready: self.server_ready.clone(),
                phase: self.server_phase.clone(),
                boot_duration_ms: self.boot_duration_ms.clone(),
                online_players: self.online_players.clone(),
                online_players_count: self.online_players_count.clone(),
                active_islands_count: self.active_islands_count.clone(),
                tick_metrics: self.tick_metrics.clone(),
                pending_announcements: self.pending_announcements.clone(),
                staff: self.staff.clone(),
                admin_lab: self.admin_lab.clone(),
                history,
            },
        );
    }

    /// Completes a deferred native BlockEntity menu open strictly OUTSIDE `self.runtime.lock()`
    /// so Horizon's synchronous `Hooks::container_opened` callback can acquire `self.runtime` safely.
    pub(crate) fn finish_open_native_menu(&self, host: &mut dyn ServerHost, pending: PendingNativeMenuOpen) {
        let PendingNativeMenuOpen {
            player,
            level,
            pos,
            block_id,
            be,
        } = pending;
        let opened = match player.open_menu(host, be) {
            Ok(true) => {
                log::info!("baf2_engine: opened native BlockEntity menu for {block_id} at {pos:?}");
                true
            }
            Ok(false) | Err(_) => {
                log::warn!("baf2_engine: player.open_menu failed for {block_id} at {pos:?}");
                false
            }
        };
        let mut rt = self.runtime.lock().unwrap();
        if !opened {
            rt.open_machine_pos.remove(&player.uuid());
        }
        push_hud_sync(host, level, &mut rt, player);
    }

    /// Keeps `minecraft:overworld` (`DIM_ISLANDS`) ticking while any island load, unload, voxel
    /// checkpoint, or expansion job is pending — even when 0 players are currently in `DIM_ISLANDS`
    /// (`P0-02`: prevents Hub login Core/Terminal deadlock and stalled unloads!).
    pub(crate) fn ensure_overworld_ticking(
        &self,
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
    ) {
        let has_work = !rt.load_jobs.is_empty()
            || !rt.unload_jobs.is_empty()
            || !rt.checkpoint_jobs.is_empty()
            || !rt.expansion_jobs.is_empty();
        if has_work {
            if rt.overworld_wake_ticket.is_none()
                && let Some(&ctrl) = TICKET_CONTROLLER.get()
                && let Some(overworld) = host.level(DIM_ISLANDS)
            {
                rt.overworld_wake_ticket = overworld.request_chunk(host, [0, 0], ctrl, false);
            }
        } else if let Some(ticket) = rt.overworld_wake_ticket.take() {
            let _ = ticket.release(host);
        }
    }

    /// Synchronously ACID-commits every currently loaded active island into `baf2-world.sqlite`.
    /// NEVER overwrites `island_voxel_blobs` when ANY chunk of the cell is unloaded (`P0-02` truncation guard!).
    pub(crate) fn flush_all_active_islands(&self, host: &mut dyn ServerHost) -> usize {
        let Some(overworld) = host.level(DIM_ISLANDS) else {
            return 0;
        };
        let Some(db) = shared_world_db() else {
            return 0;
        };
        let active_slots: Vec<(String, SlotCoord)> = {
            let rt = self.runtime.lock().unwrap();
            rt.slots
                .active_islands_snapshot()
                .into_iter()
                .filter(|(isl_id, _)| {
                    // Never overwrite SQLite from an island whose unload job is wipe-only
                    // (aborted load/reset/rollback) or already committed & mid-wipe!
                    !rt.unload_jobs.iter().any(|u| {
                        u.island_id == *isl_id
                            && (u.wipe_only
                                || matches!(
                                    u.phase,
                                    island_store::UnloadJobPhase::WipingBlocks
                                        | island_store::UnloadJobPhase::Done
                                ))
                    })
                })
                .collect()
        };
        let mut committed = 0usize;
        for (isl_id, slot) in active_slots {
            let cap = island_store::capture_slot_snapshot_full(&*host, overworld, slot);
            let block_count = cap.snapshot.block_count();
            let blob_opt = if cap.missing_chunks == 0 && block_count > 0 {
                island_store::encode_voxel_snapshot_gzip(&cap.snapshot).ok()
            } else {
                if cap.missing_chunks > 0 {
                    log::warn!(
                        "baf2 island_store: flush skipped voxel overwrite for {} ({}/{} chunks unloaded) — saving logic state only",
                        isl_id,
                        cap.missing_chunks,
                        cap.total_chunks
                    );
                }
                None
            };
            let mut rt = self.runtime.lock().unwrap();
            let logic_snap = extract_slot_logic_snapshot(host, &mut rt, &isl_id, slot, false);
            let state_json = serde_json::to_string(&logic_snap).unwrap_or_default();
            let has_data = block_count > 0
                || logic_snap.progress.core_tier > 1
                || !logic_snap.silos.is_empty();
            if db
                .save_island_snapshot_atomic(
                    &isl_id,
                    blob_opt.as_deref(),
                    if blob_opt.is_some() { block_count } else { 0 },
                    &state_json,
                    logic_snap.progress.core_tier,
                    logic_snap.progress.starwright_stage,
                    logic_snap.progress.starwright_done,
                    logic_snap.progress.star_forge_deliveries,
                    logic_snap.progress.power,
                    logic_snap.progress.expanded_tier,
                    has_data,
                )
                .is_ok()
            {
                if let (Some(hist), Some(blob)) = (shared_history(), blob_opt) {
                    let _ = hist.enqueue_rolling_snapshot(
                        isl_id.clone(),
                        blob,
                        state_json,
                        block_count,
                        world_db::unix_now(),
                    );
                }
                committed += 1;
            }
        }
        committed
    }

    pub(crate) fn enforce_edit_permission(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player: PlayerRef,
        pos: [i32; 3],
    ) -> bool {
        // Fail-closed: if `baf2-world.sqlite` is unavailable, NEVER allow edits (`P0-15`)!
        let Some(db) = shared_world_db() else {
            return false;
        };
        let dim_id = level_dim_id(&*host, level);
        let puuid = player.uuid();
        let host_perm = player.permission_level(&*host).unwrap_or(0);
        let role = self.staff.effective_role(puuid, host_perm);
        let has_override = role.is_admin() && self.staff.has_active_edit_override(puuid, world_db::unix_now());
        if let Some(reason) = self.staff.is_player_frozen(puuid) {
            let mut rt = self.runtime.lock().unwrap();
            set_toast(&mut rt, puuid, format!("Gelé par le Staff : {reason}"));
            push_hud_sync(host, level, &mut rt, player);
            return false;
        }
        if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
            return role.is_staff() || self.admin_lab.is_invited_guest(puuid);
        }
        if self.staff.is_in_staff_mode(puuid) && !has_override && dim_id != horizon_baf2_proto::DIM_ADMIN_LAB {
            let mut rt = self.runtime.lock().unwrap();
            set_toast(&mut rt, puuid, "Mode /staff actif : édition survie bloquée (utilisez /admin edit_override).");
            push_hud_sync(host, level, &mut rt, player);
            return false;
        }
        let uuid_str = format_uuid_dashed(puuid);
        let mut rt = self.runtime.lock().unwrap();
        if dim_id == DIM_ISLANDS
            && let Some((isl_id, _)) = rt.slots.island_at_world_pos(pos)
            && self.staff.is_island_quarantined(isl_id).is_some()
            && !has_override
        {
            set_toast(&mut rt, puuid, "Île en quarantaine administrative (lecture seule).");
            push_hud_sync(host, level, &mut rt, player);
            return false;
        }
        if has_override && dim_id == DIM_ISLANDS {
            return true;
        }
        match multiplayer::can_player_edit_in_dimension(db, &rt.slots, &dim_id, &uuid_str, pos) {
            Ok(()) => {
                if dim_id == DIM_ISLANDS
                    && let Some(isl_id) = rt.slots.island_at_world_pos(pos).map(|(id, _)| id.to_owned())
                    && rt.relevant_data_marked.insert(isl_id.clone())
                {
                    let _ = db.mark_island_relevant_data(&isl_id);
                }
                true
            }
            Err(reason) => {
                set_toast(&mut rt, player.uuid(), reason);
                push_hud_sync(host, level, &mut rt, player);
                false
            }
        }
    }

    /// Snapshots a player's current safe location into a durable [`world_db::PlayerLastLocation`].
    /// Returns `None` when the player is in a transient/unsafe state (dead, mid-void fall,
    /// waiting on a pending restore, temporary non-staff Lab guest, or standing inside a
    /// `Loading`/`Unloading` island slot) so we NEVER overwrite their last valid position.
    pub(crate) fn capture_player_last_location(
        &self,
        host: &dyn ServerHost,
        rt: &FactoryRuntime,
        player: PlayerRef,
    ) -> Option<world_db::PlayerLastLocation> {
        let uuid = player.uuid();
        if rt.pending_death_restore.contains_key(&uuid)
            || rt.pending_location_restores.contains_key(&uuid)
            || self.admin_lab.has_pending_arrival(uuid)
        {
            return None;
        }
        let dim_id = player_dim_id(host, player);
        let pos = EntityRef::from(player).position(host)?;
        if !player_location::pos_is_finite(pos) {
            return None;
        }
        let rot = player_location::sanitize_rot(
            EntityRef::from(player).rotation(host).unwrap_or([180.0, 10.0]),
        );
        let uuid_dashed = format_uuid_dashed(uuid);
        let now = world_db::unix_now();
        let in_staff_mode = self.staff.is_in_staff_mode(uuid);
        let is_flying = player.abilities(host).is_some_and(|ab| ab.flying);

        if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
            // Never persist Admin Lab for temporary non-staff guests!
            if self.admin_lab.is_invited_guest(uuid) {
                return None;
            }
            let mut zone = self
                .staff
                .current_lab_zone(uuid)
                .unwrap_or(horizon_baf2_proto::AdminLabZone::Hub);
            if zone == horizon_baf2_proto::AdminLabZone::Hub && admin_lab_qa::is_in_qa_zone(pos) {
                zone = horizon_baf2_proto::AdminLabZone::QaShowroom;
            }
            let safe_pos = player_location::sanitize_admin_lab_pos(pos, zone);
            return Some(world_db::PlayerLastLocation {
                player_uuid: uuid_dashed,
                dim_id,
                pos: safe_pos,
                rot,
                island_id: None,
                rel_xz: None,
                wilds_seed: None,
                wilds_biome: None,
                was_staff_mode: true,
                lab_zone: Some(zone.key().to_owned()),
                updated_at: now,
            });
        }

        if dim_id == DIM_WILDS_TRANSIT {
            // Never save raw `wilds_transit` void coordinates: resolve the player's target Wilds biome!
            let w = rt.wilds.as_ref()?;
            let (target_dim, target_seed, biome) = match &w.phase {
                wilds_lifecycle::WildsPhase::Transiting {
                    new_dim,
                    new_seed,
                    players,
                    ..
                } => {
                    let b = players
                        .iter()
                        .find_map(|&(u, b)| (u == uuid).then_some(b))
                        .or_else(|| w.player_biomes.get(&uuid).map(|t| t.current_biome))
                        .unwrap_or(0)
                        .min(6);
                    ((*new_dim).to_owned(), *new_seed, b)
                }
                _ => {
                    let b = w
                        .player_biomes
                        .get(&uuid)
                        .map(|t| t.current_biome)
                        .unwrap_or(0)
                        .min(6);
                    (w.active_dim().to_owned(), w.active_seed, b)
                }
            };
            let (landing, _) = wilds_world::wilds_anchor_landing_pos(biome, target_seed);
            return Some(world_db::PlayerLastLocation {
                player_uuid: uuid_dashed,
                dim_id: target_dim,
                pos: landing,
                rot,
                island_id: None,
                rel_xz: None,
                wilds_seed: Some(target_seed),
                wilds_biome: Some(biome),
                was_staff_mode: in_staff_mode,
                lab_zone: None,
                updated_at: now,
            });
        }

        if is_wilds_dimension(&dim_id) {
            let seed = rt.wilds_seed();
            let clamped = player_location::clamp_wilds_pos(pos, seed);
            let biome = wilds_world::wilds_biome_at(
                clamped[0].floor() as i32,
                clamped[2].floor() as i32,
                seed,
            );
            return Some(world_db::PlayerLastLocation {
                player_uuid: uuid_dashed,
                dim_id,
                pos: clamped,
                rot,
                island_id: None,
                rel_xz: None,
                wilds_seed: Some(seed),
                wilds_biome: Some(biome),
                was_staff_mode: in_staff_mode,
                lab_zone: None,
                updated_at: now,
            });
        }

        if dim_id == DIM_HUB {
            let safe_pos = player_location::sanitize_hub_pos(pos)?;
            return Some(world_db::PlayerLastLocation {
                player_uuid: uuid_dashed,
                dim_id,
                pos: safe_pos,
                rot,
                island_id: None,
                rel_xz: None,
                wilds_seed: None,
                wilds_biome: None,
                was_staff_mode: in_staff_mode,
                lab_zone: None,
                updated_at: now,
            });
        }

        if dim_id == DIM_ISLANDS {
            // Never save a survival player plunging off their island into the void!
            if !is_flying && !in_staff_mode && pos[1] < ISLAND_VOID_DARKEN_START_Y {
                return None;
            }
            if pos[1] < f64::from(horizon_baf2_proto::ISLAND_BUILD_MIN_Y)
                || pos[1] > f64::from(horizon_baf2_proto::ISLAND_BUILD_MAX_Y)
            {
                return None;
            }
            let bp = [
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            ];
            let (isl_id, slot) = rt.slots.island_at_world_pos(bp)?;
            // Do not overwrite saved location while standing in a `Loading` or `Unloading` slot.
            if !rt.slots.is_slot_strictly_active(slot) {
                return None;
            }
            let [ax, _, az] = slot.anchor();
            let rel_xz =
                player_location::clamp_island_rel_xz(pos[0] - f64::from(ax), pos[2] - f64::from(az));
            return Some(world_db::PlayerLastLocation {
                player_uuid: uuid_dashed,
                dim_id,
                pos,
                rot,
                island_id: Some(isl_id.to_owned()),
                rel_xz: Some(rel_xz),
                wilds_seed: None,
                wilds_biome: None,
                was_staff_mode: in_staff_mode,
                lab_zone: None,
                updated_at: now,
            });
        }

        None
    }

    /// Batch-persists online players' last safe locations into `baf2-world.sqlite` inside a single
    /// transaction. When `only_changed == true`, skips idle players who haven't moved meaningfully.
    pub(crate) fn flush_all_online_player_locations(&self, host: &dyn ServerHost, only_changed: bool) {
        let Some(db) = shared_world_db() else {
            return;
        };
        let players = host.players().server_players();
        if players.is_empty() {
            return;
        }
        let mut to_write: Vec<world_db::PlayerLastLocation> = Vec::new();
        {
            let Ok(mut rt) = self.runtime.lock() else {
                return;
            };
            for p in players {
                let Some(loc) = self.capture_player_last_location(host, &rt, p) else {
                    continue;
                };
                let uuid = p.uuid();
                let should_save = if !only_changed {
                    true
                } else {
                    rt.last_location_checkpoints
                        .get(&uuid)
                        .is_none_or(|prev| player_location::location_changed_meaningfully(prev, &loc))
                };
                if should_save {
                    rt.last_location_checkpoints.insert(uuid, loc.clone());
                    to_write.push(loc);
                }
            }
        }
        if !to_write.is_empty() {
            let _ = db.save_player_last_locations_batch(&to_write);
        }
    }

    /// Loads (or provisions fresh) `island_id` on `slot`, injecting its logical state and
    /// queuing its budgeted `IslandLoadJob` onto `minecraft:overworld` (`level_tick_post`).
    pub(crate) fn enqueue_island_load(
        &self,
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
        island_id: &str,
        slot: SlotCoord,
        db: &world_db::WorldDb,
        db_row: Option<&world_db::WorldIslandRow>,
    ) -> Option<multiplayer::OfflineCatchupResult> {
        self.enqueue_island_load_with_focus(host, rt, island_id, slot, db, db_row, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enqueue_island_load_for_inspection(
        &self,
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
        island_id: &str,
        slot: SlotCoord,
        db: &world_db::WorldDb,
        db_row: Option<&world_db::WorldIslandRow>,
    ) {
        let _ = self.enqueue_island_load_inner(host, rt, island_id, slot, db, db_row, None, true);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enqueue_island_load_with_focus(
        &self,
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
        island_id: &str,
        slot: SlotCoord,
        db: &world_db::WorldDb,
        db_row: Option<&world_db::WorldIslandRow>,
        priority_local_xz: Option<[i32; 2]>,
    ) -> Option<multiplayer::OfflineCatchupResult> {
        self.enqueue_island_load_inner(
            host,
            rt,
            island_id,
            slot,
            db,
            db_row,
            priority_local_xz,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue_island_load_inner(
        &self,
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
        island_id: &str,
        slot: SlotCoord,
        db: &world_db::WorldDb,
        db_row: Option<&world_db::WorldIslandRow>,
        priority_local_xz: Option<[i32; 2]>,
        skip_offline_catchup: bool,
    ) -> Option<multiplayer::OfflineCatchupResult> {
        let voxel_snap = db
            .load_island_voxel_blob(island_id)
            .ok()
            .flatten()
            .and_then(|blob| island_store::decode_voxel_snapshot_gzip(&blob).ok())
            .unwrap_or_else(island_store::build_fresh_starter_snapshot);

        let logic_snap = db
            .load_island_state_blob(island_id)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<IslandLogicSnapshot>(&json).ok())
            .unwrap_or_else(|| {
                let mut s = IslandLogicSnapshot::default();
                if let Some(row) = db_row {
                    s.progress.core_tier = row.core_tier.clamp(1, MAX_CORE_TIER);
                    s.progress.starwright_stage = row.starwright_stage.max(1);
                    s.progress.starwright_done = row.starwright_done;
                    s.progress.star_forge_deliveries = row.star_forge_deliveries;
                    s.progress.power = row.power;
                    s.progress.expanded_tier = row.expanded_tier.clamp(1, MAX_CORE_TIER);
                    s.progress.last_saved_unix = row.last_active_at;
                }
                s
            });

        // Keep `island_progress` immediately available for HUD/tier queries, while deferring
        // `machines`, `reactors`, `belts`, and `silos` injection until `IslandLoadJob` finishes writing
        // every block & BlockEntity (`P0-04`: prevents `server_tick` from reading air and deleting reactors/pipes/belts!).
        let voxel_machines = collect_machines_from_voxel_snapshot(slot, &voxel_snap);
        let mut preview_progress = logic_snap.progress.clone();
        preview_progress.core_tier = preview_progress.core_tier.clamp(1, MAX_CORE_TIER);
        preview_progress.starwright_stage = preview_progress.starwright_stage.max(1);
        preview_progress.expanded_tier = preview_progress.expanded_tier.clamp(1, MAX_CORE_TIER);
        rt.island_progress
            .insert(island_id.to_owned(), preview_progress);

        let now = world_db::unix_now();
        let catchup = if !skip_offline_catchup
            && logic_snap.progress.last_saved_unix > 0
            && now > logic_snap.progress.last_saved_unix + 60
        {
            let offline_secs = (now - logic_snap.progress.last_saved_unix) as u64;
            let mut est_cap = 4_000.0_f64;
            let mut solar_count = 0u32;
            for (_, bid) in &voxel_machines {
                match bid.as_str() {
                    "baf2:charge_vault" => est_cap += 8_000.0,
                    "baf2:battery_cell" => est_cap += 50_000.0,
                    "baf2:solar_panel" => solar_count += 1,
                    _ => {}
                }
            }
            let cap = est_cap.max(logic_snap.progress.power);
            let max_heat = logic_snap
                .reactors
                .iter()
                .map(|(_, r)| r.heat_pct)
                .max()
                .unwrap_or(0);
            let stored_fuel_e = estimate_offline_stored_fuel_energy(&logic_snap, solar_count, offline_secs);
            Some(multiplayer::compute_safe_offline_catchup_bounded(
                offline_secs,
                logic_snap.progress.power,
                cap,
                logic_snap.progress.power_net_per_sec.max(0.0),
                max_heat,
                Some(stored_fuel_e),
            ))
        } else {
            None
        };

        rt.load_jobs.push(IslandLoadJob::with_deferred_logic_and_focus(
            island_id.to_owned(),
            slot,
            voxel_snap,
            Some(logic_snap),
            voxel_machines,
            priority_local_xz,
        ));
        self.ensure_overworld_ticking(host, rt);
        self.active_islands_count
            .store(rt.slots.active_count(), Ordering::Relaxed);
        catchup
    }

    /// Immediately teleports `player` to their home island (loading it if needed), OR starts a
    /// 3-second extraction channel if they are currently inside a PvP-enabled Wilds biome!
    pub(crate) fn request_return_home(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        if let Some(db) = shared_world_db()
            && self
                .admin_lab
                .ensure_clean_exit_if_leaving_lab(host, db, &self.staff, player)
        {
            set_toast(rt, uuid, "Sortie Admin Lab — inventaire survie restauré.");
        }
        let cur_dim = player_dim_id(&*host, player);
        let cur_pos = EntityRef::from(player)
            .position(&*host)
            .unwrap_or([0.5, 65.5, 4.5]);
        let bpos = [
            cur_pos[0].floor() as i32,
            cur_pos[1].floor() as i32,
            cur_pos[2].floor() as i32,
        ];

        // ADR-0012: 15s PvP combat tag blocks ALL teleports (even `/home` and Recall Beacon)!
        if check_pvp_combat_locked(host, overworld, rt, player) {
            return;
        }

        // PvP Wilds biomes require a 3-second (`60` tick) uninterrupted extraction channel!
        if multiplayer::is_pvp_allowed_in(&cur_dim, bpos, rt.wilds_seed()) {
            rt.extraction_channels.insert(
                uuid,
                ExtractionChannel {
                    dest: ExtractionDest::Home,
                    started_tick: rt.tick,
                    duration_ticks: PVP_EXTRACTION_TICKS,
                    start_pos: cur_pos,
                    label: "Extraction PvP -> Mon Île (ne bougez pas)".to_owned(),
                },
            );
            set_toast(rt, uuid, "Extraction en cours (3 s) — ne bougez pas et évitez tout combat !");
            play_oneshot(host, overworld, rt, player, "baf2:power_pulse", 0.65, 0.9);
            push_hud_sync(host, overworld, rt, player);
            return;
        }
        self.execute_teleport_home_now(host, overworld, rt, player);
    }

    /// Immediately teleports `player` to `baf2_engine:hub` (with 3s channel if in PvP Wilds).
    pub(crate) fn request_teleport_hub(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        if let Some(db) = shared_world_db()
            && self
                .admin_lab
                .ensure_clean_exit_if_leaving_lab(host, db, &self.staff, player)
        {
            set_toast(rt, uuid, "Sortie Admin Lab — inventaire survie restauré.");
        }
        let cur_dim = player_dim_id(&*host, player);
        let cur_pos = EntityRef::from(player)
            .position(&*host)
            .unwrap_or([0.5, 65.5, 4.5]);
        let bpos = [
            cur_pos[0].floor() as i32,
            cur_pos[1].floor() as i32,
            cur_pos[2].floor() as i32,
        ];
        if check_pvp_combat_locked(host, overworld, rt, player) {
            return;
        }
        if multiplayer::is_pvp_allowed_in(&cur_dim, bpos, rt.wilds_seed()) {
            rt.extraction_channels.insert(
                uuid,
                ExtractionChannel {
                    dest: ExtractionDest::Hub,
                    started_tick: rt.tick,
                    duration_ticks: PVP_EXTRACTION_TICKS,
                    start_pos: cur_pos,
                    label: "Extraction PvP -> Hub (ne bougez pas)".to_owned(),
                },
            );
            set_toast(rt, uuid, "Extraction vers le Hub (3 s) — ne bougez pas !");
            push_hud_sync(host, overworld, rt, player);
            return;
        }
        self.execute_teleport_hub_now(host, overworld, rt, player);
    }

    /// Captures a player's current safe position as their 1-use `/back` bookmark before a teleport
    /// or death. Skips transient/isolated dimensions (`wilds_transit`, `admin_lab`) and void heights.
    pub(crate) fn record_back_location(
        &self,
        host: &dyn ServerHost,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        from_death: bool,
    ) {
        let dim = player_dim_id(host, player);
        if dim == DIM_WILDS_TRANSIT || dim == horizon_baf2_proto::DIM_ADMIN_LAB {
            return;
        }
        let Some(pos) = EntityRef::from(player).position(host) else {
            return;
        };
        if pos[1] < 1.0 {
            return;
        }
        let rot = EntityRef::from(player).rotation(host).unwrap_or([180.0, 8.0]);
        let bpos = [
            pos[0].floor() as i32,
            pos[1].floor() as i32,
            pos[2].floor() as i32,
        ];
        let island_id = if dim == DIM_ISLANDS {
            rt.slots
                .island_at_world_pos(bpos)
                .map(|(isl, _)| isl.to_owned())
        } else {
            None
        };
        let wilds_seed = is_wilds_dimension(&dim).then(|| rt.wilds_seed());
        let was_pvp_zone = multiplayer::is_pvp_allowed_in(&dim, bpos, rt.wilds_seed());
        rt.back_locations.insert(
            player.uuid(),
            BackLocation {
                dim,
                pos,
                rot: player_location::sanitize_rot(rot),
                island_id,
                wilds_seed,
                was_pvp_zone,
                from_death,
                saved_tick: rt.tick,
            },
        );
    }

    /// Requests `/back` teleport with full PvP anti-abuse:
    /// - Blocked during 15s active PvP combat tag
    /// - Blocked during 60s combat-log lock & 90s post-PvP-death revenge lock
    /// - 3s uninterrupted extraction channel if standing inside a PvP Wilds biome
    /// - Validates Wilds cycle seed and active island slot before returning
    pub(crate) fn request_back_teleport(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        is_admin: bool,
    ) {
        let uuid = player.uuid();
        if let Some(db) = shared_world_db()
            && self
                .admin_lab
                .ensure_clean_exit_if_leaving_lab(host, db, &self.staff, player)
        {
            set_toast(rt, uuid, "Sortie Admin Lab — inventaire survie restauré.");
        }
        if check_pvp_combat_locked(host, overworld, rt, player)
            || check_back_pvp_lockout(host, overworld, rt, player)
        {
            return;
        }
        let Some(bm) = rt.back_locations.get(&uuid).cloned() else {
            let msg = "[Back] Aucune position précédente enregistrée.";
            let _ = player.tell(host, Text::literal(msg));
            set_toast(rt, uuid, msg);
            push_hud_sync(host, overworld, rt, player);
            return;
        };
        if is_wilds_dimension(&bm.dim) && check_wilds_entry_cooldown(host, overworld, rt, player) {
            return;
        }
        let cur_dim = player_dim_id(&*host, player);
        let cur_pos = EntityRef::from(player)
            .position(&*host)
            .unwrap_or([0.5, 65.5, 4.5]);
        let bpos = [
            cur_pos[0].floor() as i32,
            cur_pos[1].floor() as i32,
            cur_pos[2].floor() as i32,
        ];
        if multiplayer::is_pvp_allowed_in(&cur_dim, bpos, rt.wilds_seed()) {
            rt.extraction_channels.insert(
                uuid,
                ExtractionChannel {
                    dest: ExtractionDest::Back(bm),
                    started_tick: rt.tick,
                    duration_ticks: PVP_EXTRACTION_TICKS,
                    start_pos: cur_pos,
                    label: "Extraction PvP -> /back (ne bougez pas)".to_owned(),
                },
            );
            set_toast(rt, uuid, "Extraction /back (3 s) — ne bougez pas !");
            play_oneshot(host, overworld, rt, player, "baf2:power_pulse", 0.65, 0.9);
            push_hud_sync(host, overworld, rt, player);
            return;
        }
        self.execute_back_teleport_now(host, overworld, rt, player, bm, is_admin);
    }

    /// Executes a validated 1-use `/back` teleport (with 5×5 chunk preload when returning to Wilds).
    pub(crate) fn execute_back_teleport_now(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        bm: BackLocation,
        is_admin: bool,
    ) {
        let uuid = player.uuid();
        rt.pending_location_restores.remove(&uuid);
        rt.extraction_channels.remove(&uuid);
        if check_pvp_combat_locked(host, overworld, rt, player)
            || check_back_pvp_lockout(host, overworld, rt, player)
        {
            return;
        }
        if bm.dim == DIM_WILDS_TRANSIT || bm.dim == horizon_baf2_proto::DIM_ADMIN_LAB {
            rt.back_locations.remove(&uuid);
            set_toast(rt, uuid, "[Back] Position précédente expirée.");
            push_hud_sync(host, overworld, rt, player);
            return;
        }
        if is_wilds_dimension(&bm.dim) {
            if check_wilds_entry_cooldown(host, overworld, rt, player) {
                return;
            }
            let cur_seed = rt.wilds.as_ref().and_then(|w| {
                (matches!(w.phase, wilds_lifecycle::WildsPhase::Running)
                    && w.active_dim() == bm.dim
                    && bm.wilds_seed == Some(w.active_seed))
                .then_some(w.active_seed)
            });
            let Some(seed) = cur_seed else {
                rt.back_locations.remove(&uuid);
                let msg = "[Back] Position expirée : The Wilds s'est régénéré.";
                let _ = player.tell(host, Text::literal(msg));
                set_toast(rt, uuid, msg);
                push_hud_sync(host, overworld, rt, player);
                return;
            };
            // Consume 1-use bookmark before preloading so spam-clicking `/back` cannot re-trigger.
            rt.back_locations.remove(&uuid);
            host.close_menu(uuid);
            rt.open_modals.remove(&uuid);
            rt.open_machine_pos.remove(&uuid);
            let clamped = player_location::clamp_wilds_pos(bm.pos, seed);
            let surf = wilds_world::wilds_surface_height(
                clamped[0].floor() as i32,
                clamped[2].floor() as i32,
                seed,
            ) as f64
                + 1.0;
            let safe_y = clamped[1].max(surf).min(242.0);
            let target = [clamped[0], safe_y, clamped[2]];
            let cur_tick = rt.tick;
            let ctrl = TICKET_CONTROLLER.get().copied();
            let res = rt.wilds.as_mut().map(|w| {
                w.queue_sky_drop_preload(
                    host,
                    player,
                    uuid,
                    Some(target),
                    cur_tick,
                    0.5,
                    0.0,
                    Some(bm.rot),
                    ctrl,
                    true,
                )
            });
            match res {
                Some(Ok(Some(_))) => {
                    play_oneshot(host, overworld, rt, player, "baf2:teleport_whoosh", 0.78, 1.05);
                    set_toast(rt, uuid, "[Back] Retour à votre position dans The Wilds.");
                }
                Some(Ok(None)) => {
                    set_toast(rt, uuid, "[Back] Préparation de la zone dans The Wilds...");
                }
                Some(Err(err)) => {
                    set_toast(rt, uuid, format!("[Back] {err}"));
                }
                None => {
                    set_toast(rt, uuid, "[Back] The Wilds est indisponible.");
                }
            }
            push_hud_sync(host, overworld, rt, player);
            return;
        }

        if bm.dim == DIM_ISLANDS {
            let bp = [
                bm.pos[0].floor() as i32,
                bm.pos[1].floor() as i32,
                bm.pos[2].floor() as i32,
            ];
            let slot = SlotCoord::from_world_xz(bp[0], bp[2]);
            let current_isl = rt.slots.island_at_slot(slot).map(str::to_owned);
            if !rt.slots.is_slot_strictly_active(slot)
                || bm.island_id.is_none()
                || current_isl != bm.island_id
            {
                rt.back_locations.remove(&uuid);
                let msg = "[Back] L'île précédente n'est plus chargée sur ce slot.";
                let _ = player.tell(host, Text::literal(msg));
                set_toast(rt, uuid, msg);
                push_hud_sync(host, overworld, rt, player);
                return;
            }
            if !is_admin
                && let (Some(isl_id), Some(db)) = (bm.island_id.as_deref(), shared_world_db())
            {
                let uuid_str = format_uuid_dashed(uuid);
                let is_member = db
                    .get_member_role(isl_id, &uuid_str)
                    .ok()
                    .flatten()
                    .is_some();
                let is_public = db
                    .find_island_by_id(isl_id)
                    .ok()
                    .flatten()
                    .is_some_and(|r| r.allow_visitors);
                if !is_member && !is_public {
                    rt.back_locations.remove(&uuid);
                    let msg = "[Back] Cette île est désormais privée.";
                    let _ = player.tell(host, Text::literal(msg));
                    set_toast(rt, uuid, msg);
                    push_hud_sync(host, overworld, rt, player);
                    return;
                }
            }
            rt.back_locations.remove(&uuid);
            host.close_menu(uuid);
            rt.open_modals.remove(&uuid);
            rt.open_machine_pos.remove(&uuid);
            let safe = player_location::find_safe_standing_pos(
                &*host,
                overworld,
                bm.pos,
                slot.spawn_pos(),
                horizon_baf2_proto::ISLAND_BUILD_MIN_Y,
                horizon_baf2_proto::ISLAND_BUILD_MAX_Y,
                Some(slot.bounds_xz()),
                self.staff.is_quarantined_staff(uuid),
                false,
            );
            if let Some(w) = rt.wilds.as_mut() {
                w.remove_transit_player(uuid);
                w.grant_sky_drop_immunity(uuid, rt.tick);
            }
            let _ = EntityRef::from(player).teleport_to_level(
                host,
                DIM_ISLANDS,
                safe.pos,
                Some(bm.rot),
            );
            let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
            apply_dynamic_view_distance(host, rt, player, DIM_ISLANDS);
            play_oneshot(host, overworld, rt, player, "baf2:teleport_whoosh", 0.78, 1.05);
            set_toast(rt, uuid, "[Back] Retour à votre position précédente.");
            push_hud_sync(host, overworld, rt, player);
            return;
        }

        // Hub return
        rt.back_locations.remove(&uuid);
        host.close_menu(uuid);
        rt.open_modals.remove(&uuid);
        rt.open_machine_pos.remove(&uuid);
        let safe_pos = host
            .level(DIM_HUB)
            .map(|hub_lvl| {
                player_location::find_safe_standing_pos(
                    &*host,
                    hub_lvl,
                    bm.pos,
                    HOME_POS,
                    40,
                    220,
                    Some((-160, 160, -160, 160)),
                    self.staff.is_quarantined_staff(uuid),
                    false,
                )
                .pos
            })
            .unwrap_or(HOME_POS);
        if let Some(w) = rt.wilds.as_mut() {
            w.remove_transit_player(uuid);
        }
        let _ = EntityRef::from(player).teleport_to_level(host, DIM_HUB, safe_pos, Some(bm.rot));
        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
        apply_dynamic_view_distance(host, rt, player, DIM_HUB);
        play_oneshot(host, overworld, rt, player, "baf2:teleport_whoosh", 0.78, 1.05);
        set_toast(rt, uuid, "[Back] Retour au Hub.");
        push_hud_sync(host, overworld, rt, player);
    }

    pub(crate) fn execute_teleport_home_now(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        self.record_back_location(&*host, rt, player, false);
        rt.pending_location_restores.remove(&uuid);
        rt.extraction_channels.remove(&uuid);
        rt.open_modals.remove(&uuid);
        rt.open_machine_pos.remove(&uuid);
        if let Some(w) = rt.wilds.as_mut() {
            w.remove_transit_player(uuid);
        }
        host.close_menu(uuid);
        let uuid_str = format_uuid_dashed(uuid);
        let pname = player
            .name(&*host)
            .unwrap_or_else(|| format!("Engineer_{}", uuid & 0xFFFF));

        let (island_id, island_name, slot, ready) = if let Some(db) = shared_world_db()
            && let Ok((isl, _)) = db.ensure_player_island(&uuid_str, &pname)
        {
            rt.player_home_island.insert(uuid, isl.island_id.clone());
            match rt.slots.acquire_for_member(&isl.island_id, &uuid_str, Some(uuid)) {
                slot_manager::AcquireOutcome::AlreadyLoaded { slot, ready } => {
                    (isl.island_id, isl.name, slot, ready)
                }
                slot_manager::AcquireOutcome::NeedsLoad { slot } => {
                    self.enqueue_island_load(host, rt, &isl.island_id, slot, db, Some(&isl));
                    (isl.island_id, isl.name, slot, false)
                }
                slot_manager::AcquireOutcome::WaitForUnload { slot } => {
                    (isl.island_id, isl.name, slot, false)
                }
            }
        } else {
            let slot = rt.slot_for_player(uuid);
            (String::new(), "Votre Île".to_owned(), slot, true)
        };

        let _ = island_id;
        let spawn = slot.spawn_pos();
        let target = if ready {
            spawn
        } else {
            [spawn[0], spawn[1] + 2.0, spawn[2]]
        };
        if let Some(w) = rt.wilds.as_mut() {
            w.grant_sky_drop_immunity(uuid, rt.tick);
        }
        let _ = EntityRef::from(player).teleport_to_level(host, DIM_ISLANDS, target, Some([180.0, 8.0]));
        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
        apply_dynamic_view_distance(host, rt, player, DIM_ISLANDS);
        rt.drop_pad_stand.insert(
            uuid,
            DropPadStand {
                ticks: 0,
                pos: [0, -999, 0],
                triggered: true,
            },
        );
        play_oneshot(host, overworld, rt, player, "baf2:teleport_whoosh", 0.78, 1.08);
        set_toast(rt, uuid, format!("Retour sur {island_name}"));
        push_hud_sync(host, overworld, rt, player);
    }

    pub(crate) fn execute_teleport_hub_now(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        self.record_back_location(&*host, rt, player, false);
        rt.pending_location_restores.remove(&uuid);
        rt.extraction_channels.remove(&uuid);
        rt.open_modals.remove(&uuid);
        rt.open_machine_pos.remove(&uuid);
        if let Some(w) = rt.wilds.as_mut() {
            w.remove_transit_player(uuid);
        }
        host.close_menu(uuid);
        let _ = EntityRef::from(player).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
        apply_dynamic_view_distance(host, rt, player, DIM_HUB);
        rt.drop_pad_stand.insert(
            uuid,
            DropPadStand {
                ticks: 0,
                pos: [0, -999, 0],
                triggered: true,
            },
        );
        play_oneshot(host, overworld, rt, player, "baf2:teleport_whoosh", 0.78, 1.05);
        grant_modded_achievement(host, overworld, rt, player, "baf2:first_hub");
        set_toast(
            rt,
            uuid,
            "Hub Communautaire — /home · /wilds · /leaderboard · /trade",
        );
        push_hud_sync(host, overworld, rt, player);
    }

    /// Ejects an unwanted visitor standing on the caller's island back to their own `/home`.
    pub(crate) fn kick_visitor_from_island(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        actor: PlayerRef,
        target_name: &str,
    ) {
        let mut rt = self.runtime.lock().unwrap();
        self.kick_visitor_from_island_with_rt(host, overworld, &mut rt, actor, target_name);
    }

    /// Same as [`Self::kick_visitor_from_island`] when `self.runtime` is already locked.
    pub(crate) fn kick_visitor_from_island_with_rt(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        actor: PlayerRef,
        target_name: &str,
    ) {
        let clean = target_name.trim();
        if clean.is_empty() {
            let _ = actor.tell(host, Text::literal("[Île] Usage : /visit kick <joueur>"));
            return;
        }
        let target_opt = host.players().server_players().into_iter().find(|&p| {
            p.name(&*host)
                .is_some_and(|n| n.eq_ignore_ascii_case(clean))
        });
        let Some(visitor) = target_opt else {
            let _ = actor.tell(
                host,
                Text::literal(format!("[Île] Joueur '{clean}' hors ligne.")),
            );
            return;
        };
        if visitor.uuid() == actor.uuid() {
            let _ = actor.tell(host, Text::literal("[Île] Vous ne pouvez pas vous expulser vous-même."));
            return;
        }
        let my_slot = rt.slot_for_player(actor.uuid());
        let my_isl = rt.player_home_island.get(&actor.uuid()).cloned();
        let vis_isl = rt.player_home_island.get(&visitor.uuid()).cloned();
        if my_isl.is_some() && my_isl == vis_isl {
            let _ = actor.tell(
                host,
                Text::literal("[Île] Utilisez /coop_kick pour retirer un membre co-op."),
            );
            return;
        }
        let vis_dim = player_dim_id(&*host, visitor);
        let on_my_island = vis_dim == DIM_ISLANDS
            && EntityRef::from(visitor).position(&*host).is_some_and(|p| {
                my_slot.contains_xz([p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32])
            });
        if !on_my_island {
            let _ = actor.tell(
                host,
                Text::literal(format!("[Île] {clean} ne se trouve pas actuellement sur votre île.")),
            );
            return;
        }
        let vname = visitor.name(&*host).unwrap_or_else(|| clean.to_owned());
        self.execute_teleport_home_now(host, overworld, rt, visitor);
        let _ = visitor.tell(
            host,
            Text::literal("[Visite] Vous avez été renvoyé sur votre île par le propriétaire."),
        );
        let _ = actor.tell(
            host,
            Text::literal(format!("[Île] {vname} a été renvoyé sur son île.")),
        );
        set_toast(rt, actor.uuid(), format!("{vname} expulsé de l'île."));
    }

    /// Detaches `member_uuid_dashed` from any resident island slot, aborting incomplete loads and
    /// queuing clean wipe-only unloads when they were the last online member (`P0-23`).
    pub(crate) fn detach_member_from_slots(
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
        member_uuid_dashed: &str,
    ) -> Vec<(String, SlotCoord)> {
        let tick = rt.tick;
        let (grace, aborted_loading) = rt.slots.member_disconnected_with_aborts(member_uuid_dashed, tick);
        for (isl_id, slot) in aborted_loading {
            let mut kept = Vec::with_capacity(rt.load_jobs.len());
            for mut job in rt.load_jobs.drain(..) {
                if job.island_id == isl_id {
                    job.release_tickets(host);
                } else {
                    kept.push(job);
                }
            }
            rt.load_jobs = kept;
            if !rt.unload_jobs.iter().any(|u| u.island_id == isl_id) {
                rt.unload_jobs
                    .push(island_store::IslandUnloadJob::new_wipe_only(isl_id, slot));
            }
        }
        grace
    }

    /// Executes an approved `/visit` teleport AFTER re-validating island privacy and active slot state (`P0-25`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn execute_visit_island_now(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        visitor: PlayerRef,
        island_id: &str,
        island_name: &str,
        host_name: &str,
    ) -> bool {
        let vis_uuid = visitor.uuid();
        self.record_back_location(&*host, rt, visitor, false);
        rt.pending_location_restores.remove(&vis_uuid);
        rt.extraction_channels.remove(&vis_uuid);
        let Some(slot) = rt.slots.slot_for_island(island_id) else {
            set_toast(rt, vis_uuid, "[Visite] L'île n'est plus chargée.");
            push_hud_sync(host, overworld, rt, visitor);
            return false;
        };
        if !rt.slots.is_slot_strictly_active(slot) {
            set_toast(rt, vis_uuid, "[Visite] L'île est en cours de chargement ou de fermeture.");
            push_hud_sync(host, overworld, rt, visitor);
            return false;
        }
        if let Some(db) = shared_world_db()
            && !db
                .find_island_by_id(island_id)
                .ok()
                .flatten()
                .is_some_and(|isl| isl.allow_visitors)
        {
            set_toast(rt, vis_uuid, "[Visite] Cette île est désormais privée.");
            push_hud_sync(host, overworld, rt, visitor);
            return false;
        }
        host.close_menu(vis_uuid);
        rt.open_modals.remove(&vis_uuid);
        rt.open_machine_pos.remove(&vis_uuid);
        let tick = rt.tick;
        if let Some(w) = rt.wilds.as_mut() {
            w.remove_transit_player(vis_uuid);
            w.grant_sky_drop_immunity(vis_uuid, tick);
        }
        let spawn = slot.spawn_pos();
        let _ = EntityRef::from(visitor).teleport_to_level(
            host,
            DIM_ISLANDS,
            spawn,
            Some([180.0, 10.0]),
        );
        let _ = visitor.set_velocity(host, [0.0, 0.0, 0.0]);
        apply_dynamic_view_distance(host, rt, visitor, DIM_ISLANDS);
        play_oneshot(host, overworld, rt, visitor, "baf2:teleport_whoosh", 0.78, 1.08);
        grant_modded_achievement(host, overworld, rt, visitor, "baf2:first_visit");
        set_toast(
            rt,
            vis_uuid,
            format!("Visite acceptée : {island_name} (lecture seule)"),
        );
        let _ = visitor.tell(
            host,
            Text::literal(format!(
                "[Visite] {host_name} a accepté votre demande ! Bienvenue sur {island_name} (lecture seule anti-grief)."
            )),
        );
        push_hud_sync(host, overworld, rt, visitor);
        true
    }

    /// Executes a validated `Homing Beacon` return teleport (`P0-25`).
    pub(crate) fn execute_homing_return_now(
        &self,
        host: &mut dyn ServerHost,
        overworld: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        bm: HomingBookmark,
    ) {
        let uuid = player.uuid();
        self.record_back_location(&*host, rt, player, false);
        rt.pending_location_restores.remove(&uuid);
        rt.extraction_channels.remove(&uuid);
        if bm.dim == DIM_WILDS_TRANSIT {
            set_toast(rt, uuid, "Homing Beacon: position de transit expirée.");
            push_hud_sync(host, overworld, rt, player);
            return;
        }
        if is_wilds_dimension(&bm.dim) {
            if check_wilds_entry_cooldown(host, overworld, rt, player) {
                return;
            }
            let valid_wilds = rt.wilds.as_ref().is_some_and(|w| {
                matches!(w.phase, wilds_lifecycle::WildsPhase::Running)
                    && w.active_dim() == bm.dim
                    && bm.wilds_seed == Some(w.active_seed)
            });
            if !valid_wilds || host.level(&bm.dim).is_none() {
                set_toast(rt, uuid, "Homing Beacon: ancienne instance The Wilds réinitialisée.");
                push_hud_sync(host, overworld, rt, player);
                return;
            }
        } else if bm.dim == DIM_ISLANDS {
            let bp = [
                bm.pos[0].floor() as i32,
                bm.pos[1].floor() as i32,
                bm.pos[2].floor() as i32,
            ];
            let slot = SlotCoord::from_world_xz(bp[0], bp[2]);
            let current_isl = rt.slots.island_at_slot(slot).map(str::to_owned);
            if !rt.slots.is_slot_strictly_active(slot)
                || bm.island_id.is_none()
                || current_isl != bm.island_id
            {
                set_toast(rt, uuid, "Homing Beacon: l'île sauvegardée n'est plus active sur ce slot.");
                push_hud_sync(host, overworld, rt, player);
                return;
            }
            if let (Some(isl_id), Some(db)) = (current_isl.as_deref(), shared_world_db()) {
                let uuid_str = format_uuid_dashed(uuid);
                let is_member = db.get_member_role(isl_id, &uuid_str).ok().flatten().is_some();
                if !is_member {
                    set_toast(rt, uuid, "Homing Beacon: accès réservé aux membres de cette île.");
                    push_hud_sync(host, overworld, rt, player);
                    return;
                }
            }
        } else if host.level(&bm.dim).is_none() {
            set_toast(rt, uuid, "Homing Beacon: destination introuvable.");
            push_hud_sync(host, overworld, rt, player);
            return;
        }
        host.close_menu(uuid);
        rt.open_modals.remove(&uuid);
        rt.open_machine_pos.remove(&uuid);
        let tick = rt.tick;
        if let Some(w) = rt.wilds.as_mut() {
            w.remove_transit_player(uuid);
            w.grant_sky_drop_immunity(uuid, tick);
        }
        let _ = EntityRef::from(player).teleport_to_level(host, &bm.dim, bm.pos, None);
        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
        apply_dynamic_view_distance(host, rt, player, &bm.dim);
        if is_wilds_dimension(&bm.dim) {
            record_quest_event_by(rt, player, QuestEvent::HomingReturn);
        }
        play_oneshot(host, overworld, rt, player, "baf2:teleport_whoosh", 0.78, 1.1);
        set_toast(rt, uuid, "Homing Beacon: retour position sauvegardée !");
        push_hud_sync(host, overworld, rt, player);
    }
}

#[allow(dead_code)]
fn seed_all_sandbox_showcase(host: &mut dyn ServerHost, level: LevelRef, rt: &mut FactoryRuntime) {
    if rt.all_island_seeded {
        return;
    }
    let [ox, oy, oz] = world_gen::island_origin(world_gen::ALL_SANDBOX_ISLAND_INDEX);
    rt.all_island_seeded = true;

    // 1. Live 60 FPS Iron Refinery Line (`z = -6`)
    rt.belts.try_insert(host, [ox - 5, oy + 1, oz - 6], "minecraft:raw_iron", "east");
    rt.belts.try_insert(host, [ox - 4, oy + 1, oz - 6], "minecraft:raw_iron", "east");
    rt.belts.try_insert(host, [ox - 2, oy + 1, oz - 6], "baf2:iron_grit", "east");
    rt.belts.try_insert(host, [ox - 1, oy + 1, oz - 6], "baf2:iron_grit", "east");
    rt.belts.try_insert(host, [ox + 1, oy + 1, oz - 6], "minecraft:iron_ingot", "east");
    rt.belts.try_insert(host, [ox + 2, oy + 1, oz - 6], "minecraft:iron_ingot", "east");

    // 2. Live 60 FPS Copper Wire + Sorting Gate + Splitter Line (`x = +7`)
    rt.belts.try_insert(host, [ox + 7, oy + 1, oz - 3], "minecraft:raw_copper", "south");
    rt.belts.try_insert(host, [ox + 7, oy + 1, oz - 1], "baf2:copper_wire", "south");
    rt.belts.try_insert(host, [ox + 8, oy + 1, oz], "baf2:copper_wire", "east");
    rt.belts.try_insert(host, [ox + 7, oy + 1, oz + 2], "baf2:copper_wire", "south");

    // 3. Live 60 FPS Gold / Alloy / Press / Assembler Line (`z = -10`)
    rt.belts.try_insert(host, [ox - 5, oy + 1, oz - 10], "minecraft:raw_gold", "east");
    rt.belts.try_insert(host, [ox - 1, oy + 1, oz - 10], "baf2:gold_plate", "east");
    rt.belts.try_insert(host, [ox + 3, oy + 1, oz - 10], "baf2:motor", "east");

    // 3b. Live Vertical Lift -> Fixed Downhill Belt Drop -> Connected 4-Corner Loop + Express 2x2 Loop!
    rt.belts.try_insert(host, [ox + 10, oy + 1, oz - 7], "baf2:star_alloy", "south");
    rt.belts.try_insert(host, [ox + 10, oy + 1, oz - 5], "baf2:voltite_cell", "south");
    rt.belts.try_insert(host, [ox + 12, oy + 1, oz - 6], "minecraft:gold_ingot", "north");
    rt.belts.try_insert(host, [ox + 14, oy + 1, oz - 7], "baf2:nova_matter", "east");
    rt.belts.try_insert(host, [ox + 15, oy + 1, oz - 6], "baf2:moonstone_crystal", "west");

    // 4. Pre-allocate ALL 21 showcase BlockEntity containers & seed real native slots!
    let showcase_machines: &[([i32; 3], &str)] = &[
        ([ox - 6, oy + 1, oz - 6], "baf2:burner_drill"),
        ([ox - 3, oy + 1, oz - 6], "baf2:crusher"),
        ([ox, oy + 1, oz - 6], "baf2:smelter"),
        ([ox + 7, oy + 1, oz - 4], "baf2:electric_drill"),
        ([ox + 7, oy + 1, oz - 2], "baf2:wire_mill"),
        ([ox - 6, oy + 1, oz - 10], "baf2:deep_drill"),
        ([ox - 4, oy + 1, oz - 10], "baf2:shatter_mill"),
        ([ox - 3, oy + 1, oz - 10], "baf2:alloy_kiln"),
        ([ox - 2, oy + 1, oz - 10], "baf2:press"),
        ([ox, oy + 1, oz - 10], "baf2:assembler"),
        ([ox - 8, oy + 1, oz], "baf2:generator"),
        ([ox - 6, oy + 1, oz], "baf2:volt_engine"),
        ([ox - 6, oy + 1, oz + 4], "baf2:coolant_mixer"),
        ([ox - 8, oy + 1, oz + 7], "baf2:centrifuge"),
        ([ox - 8, oy + 1, oz + 8], "baf2:synthesizer"),
        ([ox - 10, oy + 1, oz + 1], "baf2:tree_cutter"),
        ([ox - 10, oy + 1, oz + 5], "baf2:crop_harvester"),
        ([ox - 10, oy + 1, oz - 2], "baf2:mob_farm"),
        ([ox - 10, oy + 1, oz - 4], "baf2:recycler"),
        ([ox + 1, oy + 1, oz + 6], "baf2:sky_tap"),
        ([ox + 1, oy + 1, oz + 8], "baf2:crystal_vat"),
    ];
    for &(mpos, mbid) in showcase_machines {
        let _ = native_slots::ensure_machine_block_entity_ready(host, level, mpos, mbid);
    }
    let _ = native_slots::write_slot(host, level, [ox - 6, oy + 1, oz - 6], 0, Some(("minecraft:coal", 64)));
    let _ = native_slots::write_slot(host, level, [ox - 8, oy + 1, oz], 0, Some(("minecraft:coal", 64)));
    let _ = native_slots::write_slot(host, level, [ox - 6, oy + 1, oz], 0, Some(("baf2:voltite_cell", 32)));
    let _ = native_slots::write_slot(host, level, [ox - 10, oy + 1, oz + 1], 0, Some(("minecraft:coal", 32)));
    let _ = native_slots::write_slot(host, level, [ox - 10, oy + 1, oz + 5], 0, Some(("baf2:fertiliser", 32)));
    let _ = native_slots::write_slot(host, level, [ox - 10, oy + 1, oz - 2], 0, Some(("baf2:caged_cave_golem", 1)));
    let _ = native_slots::write_slot(host, level, [ox - 10, oy + 1, oz - 4], 0, Some(("baf2:machine_parts", 16)));
    let _ = native_slots::write_slot(host, level, [ox - 3, oy + 1, oz - 6], 0, Some(("minecraft:raw_iron", 16)));
    let _ = native_slots::write_slot(host, level, [ox, oy + 1, oz - 6], 0, Some(("baf2:iron_grit", 16)));
    let _ = native_slots::write_slot(host, level, [ox - 6, oy + 1, oz + 4], 0, Some(("baf2:biomass", 32)));
    let _ = native_slots::write_slot(host, level, [ox, oy + 1, oz - 10], 0, Some(("baf2:iron_plate", 16)));
    let _ = native_slots::write_slot(host, level, [ox, oy + 1, oz - 10], 1, Some(("baf2:copper_wire", 16)));
    let _ = native_slots::write_slot(host, level, [ox + 7, oy + 1, oz - 2], 0, Some(("minecraft:copper_ingot", 16)));
    let _ = native_slots::write_slot(host, level, [ox - 2, oy + 1, oz - 10], 0, Some(("minecraft:iron_ingot", 16)));
    let _ = native_slots::write_slot(host, level, [ox - 8, oy + 1, oz + 7], 0, Some(("baf2:uranium_grit", 48)));
    let _ = native_slots::write_slot(host, level, [ox - 8, oy + 1, oz + 8], 0, Some(("baf2:biomass", 8)));
    let _ = native_slots::write_slot(host, level, [ox + 1, oy + 1, oz + 8], 0, Some(("baf2:voltite_dust", 48)));

    rt.persisted.machine_slots.entry([ox - 6, oy + 1, oz - 6]).or_default().burn_ticks = 400;
    rt.persisted.machine_slots.entry([ox - 8, oy + 1, oz]).or_default().burn_ticks = 400;
    rt.persisted.machine_slots.entry([ox - 6, oy + 1, oz]).or_default().burn_ticks = 800;

    // 4b. Seed 10x11x10 Running Nuclear Reactor (`reactor-running-mode.png`: 58.2k/s, 72% warm!)
    let [rmin_x, rmin_y, rmin_z] = world_gen::all_sandbox_reactor_anchor();
    rt.persisted.reactor_port_modes.insert([rmin_x + 5, rmin_y + 1, rmin_z], 2); // North: Coolant (Cyan)
    rt.persisted.reactor_port_modes.insert([rmin_x + 9, rmin_y + 1, rmin_z + 4], 3); // East: Power (Lime)
    rt.persisted.reactor_port_modes.insert([rmin_x, rmin_y + 1, rmin_z + 4], 0); // West: Input (Orange)
    rt.persisted.reactor_port_modes.insert([rmin_x + 4, rmin_y + 1, rmin_z + 9], 1); // South: Output (Purple)
    let rstate = rt.persisted.reactors.entry([rmin_x, rmin_y, rmin_z]).or_default();
    rstate.running = true;
    rstate.set_power_pct(100);
    rstate.overdrive = false;
    rstate.heat_pct = 72;
    rstate.temp_c = reactor::heat_pct_to_temp_c(72);
    rstate.coolant_pct = 96;
    if rstate.fuel_pellets < 345 {
        rstate.fuel_pellets = 345;
    }
    if rstate.water_stored < 421_000 {
        rstate.water_stored = 421_000;
    }
    rstate.last_visual_active = true;

    // 4c. Register 4x4x4 Reactor Plan demo (with 1 red misplaced cobblestone) & 2x2x2 Battery Plan demo!
    let rplan_anchor = world_gen::all_sandbox_reactor_plan_anchor();
    rt.persisted.reactor_plans.entry(rplan_anchor).or_insert(reactor::ReactorPlan {
        dims: [4, 4, 4],
        guide_on: true,
        use_glass: true,
        plan_mode: true,
    });
    let bplan_anchor = world_gen::all_sandbox_battery_plan_anchor();
    rt.persisted.battery_plans.entry(bplan_anchor).or_insert(v5_systems::BatteryPlan {
        dims: [2, 2, 2],
        guide_on: true,
        plan_mode: true,
    });

    // Pre-fill Water & Cryo Fluid Tanks on ALL Island so 3-state pipes & tanks shine immediately!
    rt.persisted
        .fluid_tank_stored
        .entry([ox - 7, oy + 1, oz + 5])
        .or_insert((1, 56_000));
    rt.persisted
        .fluid_tank_stored
        .entry([ox - 4, oy + 1, oz + 3])
        .or_insert((2, 48_000));
    rt.persisted
        .fluid_tank_stored
        .entry([rmin_x + 5, oy + 1, rmin_z - 2])
        .or_insert((1, 421_000));

    // 5. Electrify Crusher & Smelter with Couplers + Seed Collider, Mob Farm, Synthesizer & Dense Silo!
    rt.persisted.electrified.insert([ox - 3, oy + 1, oz - 6]);
    rt.persisted.coupler_levels.insert([ox - 3, oy + 1, oz - 6], 2); // Advanced Coupler 4x
    rt.persisted.electrified.insert([ox, oy + 1, oz - 6]);
    rt.persisted.coupler_levels.insert([ox, oy + 1, oz - 6], 3); // Nova Coupler 8x
    rt.persisted.coupler_levels.insert([ox - 9, oy + 1, oz + 5], 2); // Condenser 4x
    rt.persisted.sorting_filters.insert([ox + 7, oy + 1, oz], "baf2:copper_wire".into());
    rt.persisted.assembler_targets.insert([ox, oy + 1, oz - 10], "baf2:motor".into());
    rt.persisted.mob_farm_mobs.insert([ox - 10, oy + 1, oz - 2], "Cave Golem".into());
    rt.persisted.synth_plants.insert([ox - 8, oy + 1, oz + 8], "baf2:dusk_moss".into());
    rt.persisted.colliders.insert(
        [ox + 5, oy + 1, oz + 6],
        ColliderState {
            focus: 240_000,
            star_alloy: 64,
            glow_dust: 16,
            nova_out: 4,
            hold: false,
        },
    );

    // 6. Pre-stock Showcase Silos + Dense Silo so 3D Holograms & Wireless Terminal shine immediately!
    let showcase_silos: &[([i32; 3], &str, u32)] = &[
        ([ox + 3, oy + 1, oz - 6], "minecraft:iron_ingot", 256),
        ([ox + 9, oy + 1, oz], "baf2:copper_wire", 256),
        ([ox + 7, oy + 1, oz + 3], "baf2:iron_plate", 192),
        ([ox + 1, oy + 1, oz - 10], "baf2:motor", 128),
        ([ox + 4, oy + 1, oz - 10], "baf2:logic_board", 128),
        ([ox + 8, oy + 1, oz + 5], "baf2:steel_bar", 256),
        ([ox + 8, oy + 1, oz + 6], "baf2:voltite_cell", 128),
        ([ox + 8, oy + 1, oz + 7], "baf2:star_alloy", 64),
        ([ox + 8, oy + 1, oz + 8], "baf2:uranium_pellet", 64),
        ([ox + 9, oy + 1, oz + 2], "baf2:iron_plate", 128),
        ([ox + 9, oy + 1, oz + 3], "baf2:copper_wire", 128),
        ([ox + 9, oy + 1, oz + 4], "baf2:nova_matter", 32),
    ];
    for &(spos, item, cnt) in showcase_silos {
        let entry = rt.persisted.silos.entry(spos).or_default();
        if entry.count == 0 {
            entry.item = item.to_owned();
            entry.count = cnt;
        }
    }
    rt.dirty = true;
}

