//! `Baf2Engine` player login/logout, respawn, combat, menus and chat hooks.

use super::*;

impl Baf2Engine {
    /// Synchronizes per-map Dynamic Render Distance (`6` Hub / `8` Islands / `12` Wilds / `4` Transit),
    /// Minefactory physics/fall-damage guard, and Wilds biome banner whenever a player changes dimension.
    pub(crate) fn hook_player_changed_dimension(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerChangedDimensionEvent<'_>,
    ) {
        let Some(player) = host.player(event.player) else {
            return;
        };
        let mut rt = self.runtime.lock().unwrap();
        rt.player_dims.insert(event.player, event.to.to_owned());
        let ent_id = EntityRef::from(player).id();
        rt.player_entity_ids.insert(ent_id, event.player);
        self.staff.register_player_entity(ent_id, event.player);
        rt.extraction_channels.remove(&event.player);
        rt.last_pvp_zone.remove(&event.player);
        apply_dynamic_view_distance(host, &rt, player, event.to);

        let pos = EntityRef::from(player)
            .position(&*host)
            .unwrap_or([0.5, 66.0, 4.5]);
        apply_minefactory_physics_and_fall_guard(
            host,
            &mut rt,
            player,
            event.player,
            event.to,
            pos,
            true,
            true,
        );

        if is_wilds_dimension(event.to) {
            // Apply deferred Wilds sky-drop velocity AFTER Horizon's `Respawn` + `PlayerPosition`
            // settle so `g.new_body(true)` never wipes our seamless downward plunge velocity!
            if let Some(vy) = rt
                .wilds
                .as_mut()
                .and_then(|w| w.take_pending_entry_velocity(event.player))
            {
                let _ = player.set_velocity(host, [0.0, vy, 0.0]);
            }
            let bpos = [
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            ];
            let seed = rt.wilds_seed();
            let bidx = wilds_world::wilds_biome_at(bpos[0], bpos[2], seed);
            if let Some(w) = rt.wilds.as_mut()
                && !w.player_biomes.contains_key(&event.player)
            {
                w.force_set_player_biome(event.player, bidx);
            }
        } else if event.to != DIM_WILDS_TRANSIT
            && let Some(w) = rt.wilds.as_mut()
        {
            // Release all pending 5×5 skyfall preload tickets cleanly (`P0-03`: fixes 25-ticket leak!)
            w.clear_player(host, event.player);
        }

        // Keep Staff/Admin Lab abilities (flight, god, speed) intact after dimension switches!
        if event.to == horizon_baf2_proto::DIM_ADMIN_LAB || self.staff.is_quarantined_staff(event.player) {
            self.staff.enforce_staff_abilities(host, player);
        }

        if let Some(overworld) = host.level(DIM_ISLANDS) {
            rt.last_hud_sent.remove(&event.player);
            push_hud_sync(host, overworld, &mut rt, player);
        }
        // Immediately checkpoint dimension switches so sudden disconnects/crashes remember the new map.
        if let Some(loc) = self.capture_player_last_location(&*host, &rt, player) {
            rt.last_location_checkpoints.insert(event.player, loc.clone());
            drop(rt);
            if let Some(db) = shared_world_db() {
                let _ = db.save_player_last_location(&loc);
            }
        }
    }

    pub(crate) fn hook_player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        self.ensure_initialized(host);
        let Some(player) = host.player(event.player) else {
            return;
        };
        let Some(level) = host.level(DIM_ISLANDS) else {
            return;
        };
        let uuid_dashed = format_uuid_dashed(event.player);
        let player_name = player
            .name(&*host)
            .unwrap_or_else(|| format!("Engineer_{}", event.player & 0xFFFF));
        let now_unix = world_db::unix_now();

        // 0. Crash-safe /staff & Admin Lab inventory recovery FIRST (fail-closed anti-dupe):
        //    if the server crashed while this player was quarantined, wipe leftover Lab/Creative items
        //    and restore their saved survival inventory & gamemode BEFORE deciding login placement.
        let recovered_staff_state = shared_world_db()
            .and_then(|db| self.staff.recover_survival_inventory_on_login(host, db, player));
        let host_perm = player.permission_level(&*host).unwrap_or(0);
        let effective_role = self.staff.effective_role(event.player, host_perm);

        // 1. Read authoritative security & continuity records from SQLite / StaffRuntime.
        let combat_log_penalty = shared_world_db()
            .and_then(|db| db.take_combat_log_penalty(&uuid_dashed).ok())
            .unwrap_or(false);
        let promo_restore = self.staff.take_pending_promo_restore(event.player);
        let persisted_death_restore = shared_world_db()
            .and_then(|db| db.take_pending_death_restore(&uuid_dashed).ok())
            .flatten();
        // 1b. Optional 1-click Co-op deep-link (`?coop=<CODE>` -> HMAC play ticket -> `mf_coop_code`):
        //     redeem atomically BEFORE resolving the player's home island so a new Guest or returning
        //     friend lands straight on the invited Co-op island on frame 1 (enforcing `P0-23` rate limit).
        let mut coop_link_joined_name: Option<String> = None;
        let mut coop_link_feedback: Option<String> = None;
        if let Some(code) = self.staff.take_pending_coop_code(event.player) {
            let (tick_now, retry_secs) = {
                let mut rt = self.runtime.lock().unwrap();
                let t = rt.tick;
                let retry = rt.social.coop_join_retry_after_secs(event.player, t);
                (t, retry)
            };
            if let Some(secs) = retry_secs {
                coop_link_feedback = Some(format!(
                    "[Co-op] Trop de tentatives invalides — réessaie dans {secs} s."
                ));
            } else if let Some(db) = shared_world_db() {
                let is_guest = self.staff.is_guest(event.player);
                match db.join_coop_by_code_with_quota(&code, &uuid_dashed, &player_name, is_guest) {
                    Ok(isl) => {
                        let _ = db.clear_player_last_location(&uuid_dashed);
                        coop_link_joined_name = Some(isl.name.clone());
                    }
                    Err(e) => {
                        if !e.contains("déjà membre") {
                            let mut rt = self.runtime.lock().unwrap();
                            rt.social.record_coop_join_failure(event.player, tick_now);
                        }
                        coop_link_feedback = Some(format!("[Co-op] {e}"));
                    }
                }
            }
        }
        let saved_loc = if combat_log_penalty
            || persisted_death_restore.is_some()
            || coop_link_joined_name.is_some()
        {
            if let Some(db) = shared_world_db() {
                let _ = db.clear_player_last_location(&uuid_dashed);
            }
            None
        } else {
            shared_world_db()
                .and_then(|db| db.load_player_last_location(&uuid_dashed).ok())
                .flatten()
        };

        // 2. Ensure the player's home/active island exists in SQLite (`ADR-0010`).
        let mut toast_msg = "Mon Île — /hub · /wilds · /coop · /visit · /trade".to_owned();
        let mut home_island_id = String::new();
        let mut home_island_name = "Mon Île".to_owned();
        let mut home_island_row: Option<world_db::WorldIslandRow> = None;
        let mut has_unclaimed_recovery = false;
        if let Some(db) = shared_world_db()
            && let Ok((isl, _created)) = db.ensure_player_island(&uuid_dashed, &player_name)
        {
            home_island_id = isl.island_id.clone();
            home_island_name = isl.name.clone();
            home_island_row = Some(isl);
            has_unclaimed_recovery = db.count_unclaimed_recovery_batches(&uuid_dashed).unwrap_or(0) > 0;
        }

        // 3. Classify the exact target destination BEFORE acquiring the home island slot so:
        //    - When landing in Hub / Wilds / Admin Lab / a visited island, we pass `None` to
        //      `acquire_for_member` so the background home-island load NEVER yanks the player away.
        //    - When landing on an off-center spot on the player's own island, we pass
        //      `priority_local_xz` to `IslandLoadJob` so their exact 3×3 chunks load FIRST (~150ms)!
        #[derive(Clone, Debug)]
        enum LoginPlan {
            CombatLogHub,
            PromoDirect {
                dim: String,
                pos: [f64; 3],
                rot: [f32; 2],
            },
            HomeIslandExact {
                rel_x: f64,
                y: f64,
                rel_z: f64,
                rot: [f32; 2],
                resume_staff: bool,
            },
            VisitedIsland {
                island_name: String,
                slot: SlotCoord,
                rel_x: f64,
                y: f64,
                rel_z: f64,
                rot: [f32; 2],
                resume_staff: bool,
            },
            HubExact {
                pos: [f64; 3],
                rot: [f32; 2],
                resume_staff: bool,
            },
            WildsExact {
                pos: [f64; 3],
                rot: [f32; 2],
                saved_seed: Option<i64>,
                biome: u8,
                updated_at: i64,
                resume_staff: bool,
            },
            AdminLabResume {
                zone: horizon_baf2_proto::AdminLabZone,
                pos: [f64; 3],
                rot: [f32; 2],
            },
            HomeIslandDefault {
                fallback_toast: Option<String>,
            },
        }

        let login_plan = if combat_log_penalty && host.level(DIM_HUB).is_some() {
            LoginPlan::CombatLogHub
        } else if let Some(restore) = promo_restore
            && restore.dimension != horizon_baf2_proto::DIM_ADMIN_LAB
            && restore.dimension != horizon_baf2_proto::DIM_WILDS_TRANSIT
            && host.level(&restore.dimension).is_some()
        {
            LoginPlan::PromoDirect {
                dim: restore.dimension,
                pos: restore.pos,
                rot: player_location::sanitize_rot(restore.rot),
            }
        } else if let Some(loc) = saved_loc {
            let age_secs = now_unix.saturating_sub(loc.updated_at).max(0);
            let rot = player_location::sanitize_rot(loc.rot);
            let resume_staff = loc.was_staff_mode
                && age_secs <= player_location::STAFF_SESSION_RESUME_MAX_AGE_SECS
                && effective_role.is_staff();

            if loc.dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
                let mut zone = loc
                    .lab_zone
                    .as_deref()
                    .and_then(horizon_baf2_proto::AdminLabZone::parse_str)
                    .unwrap_or(horizon_baf2_proto::AdminLabZone::Hub);
                if zone == horizon_baf2_proto::AdminLabZone::Hub
                    && admin_lab_qa::is_in_qa_zone(loc.pos)
                {
                    zone = horizon_baf2_proto::AdminLabZone::QaShowroom;
                }
                if age_secs <= player_location::STAFF_SESSION_RESUME_MAX_AGE_SECS
                    && player_location::can_role_enter_lab_zone(effective_role, zone)
                {
                    LoginPlan::AdminLabResume {
                        zone,
                        pos: player_location::sanitize_admin_lab_pos(loc.pos, zone),
                        rot,
                    }
                } else {
                    LoginPlan::HomeIslandDefault {
                        fallback_toast: if recovered_staff_state.is_some() {
                            Some("Reprise après redémarrage : inventaire survie restauré.".into())
                        } else {
                            None
                        },
                    }
                }
            } else if loc.dim_id == DIM_HUB && host.level(DIM_HUB).is_some() {
                let hub_pos = player_location::sanitize_hub_pos(loc.pos).unwrap_or(HOME_POS);
                LoginPlan::HubExact {
                    pos: hub_pos,
                    rot,
                    resume_staff,
                }
            } else if is_wilds_dimension(&loc.dim_id) {
                let biome = loc.wilds_biome.unwrap_or(0).min(6);
                let (wilds_seed_matches, wilds_in_transit_or_opening) = {
                    let rt = self.runtime.lock().unwrap();
                    match rt.wilds.as_ref() {
                        Some(w) => (
                            loc.wilds_seed == Some(w.active_seed),
                            !matches!(w.phase, wilds_lifecycle::WildsPhase::Running),
                        ),
                        None => (false, false),
                    }
                };
                if wilds_seed_matches
                    || wilds_in_transit_or_opening
                    || age_secs <= player_location::WILDS_ROTATED_BIOME_FALLBACK_MAX_AGE_SECS
                {
                    LoginPlan::WildsExact {
                        pos: loc.pos,
                        rot,
                        saved_seed: loc.wilds_seed,
                        biome,
                        updated_at: loc.updated_at,
                        resume_staff,
                    }
                } else {
                    LoginPlan::HomeIslandDefault {
                        fallback_toast: Some(
                            "Les Wilds se sont régénérés pendant ton absence — retour sur ton île."
                                .to_owned(),
                        ),
                    }
                }
            } else if loc.dim_id == DIM_ISLANDS {
                let saved_isl = loc.island_id.as_deref();
                let rel = loc.rel_xz.map(|[rx, rz]| player_location::clamp_island_rel_xz(rx, rz));
                if saved_isl == Some(home_island_id.as_str()) && !home_island_id.is_empty() {
                    if let Some([rel_x, rel_z]) = rel {
                        LoginPlan::HomeIslandExact {
                            rel_x,
                            y: loc.pos[1],
                            rel_z,
                            rot,
                            resume_staff,
                        }
                    } else {
                        LoginPlan::HomeIslandDefault { fallback_toast: None }
                    }
                } else if let Some(other_id) = saved_isl
                    && !other_id.is_empty()
                    && let Some([rel_x, rel_z]) = rel
                {
                    // Visited island: ONLY restore onto it if strictly Active, not quarantined,
                    // and the player is a member or visitors are allowed (never force-load!).
                    let active_other_slot = {
                        let rt = self.runtime.lock().unwrap();
                        rt.slots
                            .slot_for_island(other_id)
                            .filter(|&s| rt.slots.is_slot_strictly_active(s))
                    };
                    let can_visit = active_other_slot.is_some()
                        && self.staff.is_island_quarantined(other_id).is_none()
                        && shared_world_db().is_some_and(|db| {
                            let is_member = db
                                .get_member_role(other_id, &uuid_dashed)
                                .ok()
                                .flatten()
                                .is_some();
                            if is_member {
                                true
                            } else {
                                db.find_island_by_id(other_id)
                                    .ok()
                                    .flatten()
                                    .is_some_and(|row| row.allow_visitors)
                            }
                        });
                    if let (true, Some(other_slot)) = (can_visit, active_other_slot) {
                        let other_name = shared_world_db()
                            .and_then(|db| db.find_island_by_id(other_id).ok().flatten())
                            .map(|r| r.name)
                            .unwrap_or_else(|| "Île visitée".to_owned());
                        LoginPlan::VisitedIsland {
                            island_name: other_name,
                            slot: other_slot,
                            rel_x,
                            y: loc.pos[1],
                            rel_z,
                            rot,
                            resume_staff,
                        }
                    } else {
                        LoginPlan::HomeIslandDefault {
                            fallback_toast: Some(
                                "L'île visitée n'est plus ouverte — retour sur ton île."
                                    .to_owned(),
                            ),
                        }
                    }
                } else {
                    LoginPlan::HomeIslandDefault { fallback_toast: None }
                }
            } else {
                LoginPlan::HomeIslandDefault { fallback_toast: None }
            }
        } else {
            LoginPlan::HomeIslandDefault { fallback_toast: None }
        };

        let landing_on_home_island = matches!(
            login_plan,
            LoginPlan::HomeIslandExact { .. } | LoginPlan::HomeIslandDefault { .. }
        );
        let home_priority_local_xz = match &login_plan {
            LoginPlan::HomeIslandExact { rel_x, rel_z, .. } => {
                Some([rel_x.floor() as i32, rel_z.floor() as i32])
            }
            _ => None,
        };

        // 4. Acquire the player's home island slot (always kept loaded while a member is online
        //    per ADR-0010; only enroll in `pending_spawn_players` if landing on own island!).
        let mut home_slot = SlotCoord::new(0, 0);
        let mut spawn_pos = HOME_POS;
        let mut spawn_ready_now = true;
        let mut home_slot_needs_load_with_focus = false;
        let mut offline_catchup_toast: Option<String> = None;

        if let (Some(db), Some(isl)) = (shared_world_db(), home_island_row.as_ref()) {
            let mut rt = self.runtime.lock().unwrap();
            rt.player_home_island
                .insert(event.player, isl.island_id.clone());
            let ent_id = EntityRef::from(player).id();
            rt.player_entity_ids.insert(ent_id, event.player);
            self.staff.register_player_entity(ent_id, event.player);

            let pending_uid = landing_on_home_island.then_some(event.player);
            let (slot, catchup) = match rt
                .slots
                .acquire_for_member(&isl.island_id, &uuid_dashed, pending_uid)
            {
                slot_manager::AcquireOutcome::AlreadyLoaded { slot, ready } => {
                    spawn_ready_now = ready;
                    (slot, None)
                }
                slot_manager::AcquireOutcome::NeedsLoad { slot } => {
                    spawn_ready_now = false;
                    home_slot_needs_load_with_focus = true;
                    let c = self.enqueue_island_load_with_focus(
                        host,
                        &mut rt,
                        &isl.island_id,
                        slot,
                        db,
                        Some(isl),
                        home_priority_local_xz,
                    );
                    (slot, c)
                }
                slot_manager::AcquireOutcome::WaitForUnload { slot } => {
                    spawn_ready_now = false;
                    (slot, None)
                }
            };
            home_slot = slot;
            spawn_pos = slot.spawn_pos();

            if let Some(c) = catchup
                && c.energy_gained >= 1.0
            {
                offline_catchup_toast = Some(format!(
                    "{} · Rattrapage offline ({} min) : +{:.0} E (réacteur sécurisé)",
                    isl.name,
                    c.effective_secs / 60,
                    c.energy_gained
                ));
            }
            toast_msg = offline_catchup_toast.clone().unwrap_or_else(|| {
                format!(
                    "{} (slot {},{}) — /hub · /wilds · /coop · /visit",
                    isl.name, slot.x, slot.z
                )
            });
            if has_unclaimed_recovery {
                toast_msg = "Coffre de secours prêt ! Tape /claim_recovery".into();
            }
        }

        if let Ok(mut map) = self.online_players.lock() {
            map.insert(event.player, (player_name, home_island_id.clone()));
        }
        self.refresh_online_counters();

        // 5. Compute survival return anchor if re-entering `/staff` or `Admin Lab` quarantine.
        let survival_return_override = match recovered_staff_state.as_ref() {
            Some(st)
                if st.dim_id != horizon_baf2_proto::DIM_ADMIN_LAB
                    && st.dim_id != DIM_WILDS_TRANSIT
                    && st.dim_id != DIM_ISLANDS =>
            {
                Some((st.dim_id.clone(), st.pos))
            }
            _ => Some((DIM_ISLANDS.to_owned(), spawn_pos)),
        };

        // 6. Execute the resolved login plan cleanly, safely, and atomically.
        let mut entered_admin_lab_directly = false;
        let mut should_resume_staff_non_lab = false;
        let (spawn_dim, target, spawn_rot) = match login_plan {
            LoginPlan::CombatLogHub => {
                toast_msg =
                    "[PvP] Déconnexion en combat : retour au Hub + verrouillage The Wilds / /back (60s), aucun item perdu."
                        .to_owned();
                (DIM_HUB.to_owned(), HOME_POS, [180.0f32, 10.0f32])
            }
            LoginPlan::PromoDirect { dim, pos, rot } => {
                toast_msg = "Compte synchronisé — session reprise sur place.".to_owned();
                (dim, pos, rot)
            }
            LoginPlan::AdminLabResume { zone, pos, rot } => {
                if let Some(db) = shared_world_db() {
                    let was_open = host.runtime_levels().is_open(horizon_baf2_proto::DIM_ADMIN_LAB);
                    if self
                        .admin_lab
                        .request_enter_at(
                            host,
                            db,
                            &self.staff,
                            player,
                            zone,
                            Some((pos, rot)),
                            survival_return_override.clone(),
                            true,
                        )
                        .is_ok()
                    {
                        entered_admin_lab_directly = was_open;
                        toast_msg = format!(
                            "[Admin Lab] Session reprise dans {} (/admin lab leave pour revenir en survie).",
                            zone.label_fr()
                        );
                        if was_open {
                            (horizon_baf2_proto::DIM_ADMIN_LAB.to_owned(), pos, rot)
                        } else if host.level(DIM_HUB).is_some() {
                            (DIM_HUB.to_owned(), HOME_POS, [180.0f32, 10.0f32])
                        } else {
                            (
                                DIM_ISLANDS.to_owned(),
                                if spawn_ready_now {
                                    spawn_pos
                                } else {
                                    [spawn_pos[0], spawn_pos[1] + 2.0, spawn_pos[2]]
                                },
                                [180.0f32, 10.0f32],
                            )
                        }
                    } else {
                        (
                            DIM_ISLANDS.to_owned(),
                            if spawn_ready_now {
                                spawn_pos
                            } else {
                                [spawn_pos[0], spawn_pos[1] + 2.0, spawn_pos[2]]
                            },
                            [180.0f32, 10.0f32],
                        )
                    }
                } else {
                    (DIM_ISLANDS.to_owned(), spawn_pos, [180.0f32, 10.0f32])
                }
            }
            LoginPlan::HubExact {
                pos,
                rot,
                resume_staff,
            } => {
                should_resume_staff_non_lab = resume_staff;
                let safe = host.level(DIM_HUB).map_or(
                    player_location::SafePosResolution {
                        pos: HOME_POS,
                        adjusted: true,
                        fell_back: true,
                    },
                    |hub_lvl| {
                        player_location::find_safe_standing_pos(
                            &*host,
                            hub_lvl,
                            pos,
                            HOME_POS,
                            40,
                            220,
                            Some((-160, 160, -160, 160)),
                            resume_staff,
                            false,
                        )
                    },
                );
                if !has_unclaimed_recovery {
                    toast_msg = if resume_staff {
                        "[Staff] Session Staff reprise au Hub (/staff off pour revenir en survie)."
                            .to_owned()
                    } else if safe.fell_back {
                        "Map Hub — position précédente ajustée vers la place centrale.".to_owned()
                    } else {
                        "Hub — reprise sur place (/home pour ton île)".to_owned()
                    };
                }
                (DIM_HUB.to_owned(), safe.pos, rot)
            }
            LoginPlan::VisitedIsland {
                island_name,
                slot: other_slot,
                rel_x,
                y,
                rel_z,
                rot,
                resume_staff,
            } => {
                should_resume_staff_non_lab = resume_staff;
                let raw_target =
                    player_location::island_world_pos_from_rel(other_slot, rel_x, y, rel_z);
                let safe = player_location::find_safe_standing_pos(
                    &*host,
                    level,
                    raw_target,
                    other_slot.spawn_pos(),
                    horizon_baf2_proto::ISLAND_BUILD_MIN_Y,
                    horizon_baf2_proto::ISLAND_BUILD_MAX_Y,
                    Some(other_slot.bounds_xz()),
                    resume_staff,
                    false,
                );
                if !has_unclaimed_recovery {
                    toast_msg = if resume_staff {
                        format!("[Staff] Session Staff reprise sur {island_name}.")
                    } else {
                        format!("Visite reprise : {island_name} (lecture seule)")
                    };
                }
                (DIM_ISLANDS.to_owned(), safe.pos, rot)
            }
            LoginPlan::WildsExact {
                pos,
                rot,
                saved_seed,
                biome,
                updated_at,
                resume_staff,
            } => {
                should_resume_staff_non_lab = resume_staff;
                let mut rt = self.runtime.lock().unwrap();
                let tick_now = rt.tick;
                let resolved_now = rt.wilds.as_mut().and_then(|w| {
                    if !matches!(w.phase, wilds_lifecycle::WildsPhase::Running) {
                        return None;
                    }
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
                            resume_staff,
                            true,
                        );
                        let landed_biome = wilds_world::wilds_biome_at(
                            safe.pos[0].floor() as i32,
                            safe.pos[2].floor() as i32,
                            cur_seed,
                        );
                        w.force_set_player_biome(event.player, landed_biome);
                        w.grant_sky_drop_immunity(event.player, tick_now);
                        Some((dim, safe.pos, landed_biome, false))
                    } else {
                        let (landing, _) = wilds_world::wilds_anchor_landing_pos(biome, cur_seed);
                        let landed_biome = wilds_world::wilds_biome_at(
                            landing[0].floor() as i32,
                            landing[2].floor() as i32,
                            cur_seed,
                        );
                        w.force_set_player_biome(event.player, landed_biome);
                        w.grant_sky_drop_immunity(event.player, tick_now);
                        Some((dim, landing, landed_biome, true))
                    }
                });

                if let Some((wdim, wpos, wbiome, rotated)) = resolved_now {
                    drop(rt);
                    let bname = wilds_world::wilds_biome_def(wbiome).name;
                    if !has_unclaimed_recovery {
                        toast_msg = if rotated {
                            format!("The Wilds s'est régénéré — redéposé dans {bname} !")
                        } else if resume_staff {
                            format!("[Staff] Session Staff reprise dans The Wilds ({bname}).")
                        } else {
                            format!("The Wilds ({bname}) — position reprise sur place (/home pour rentrer)")
                        };
                    }
                    (wdim, wpos, rot)
                } else {
                    // Wilds is still `OpeningInitial` or `Transiting` (3.5s rotation): hold safely
                    // at Hub (or home island) and finish restoring automatically in `server_tick`!
                    rt.pending_location_restores.insert(
                        event.player,
                        player_location::PendingPlayerRestore::Wilds {
                            pos,
                            rot,
                            saved_seed,
                            biome,
                            updated_at,
                            was_staff_mode: resume_staff,
                            queued_tick: tick_now,
                        },
                    );
                    drop(rt);
                    if !has_unclaimed_recovery {
                        toast_msg = "Ouverture des Wilds en cours — retour à ta position…"
                            .to_owned();
                    }
                    if host.level(DIM_HUB).is_some() {
                        (DIM_HUB.to_owned(), HOME_POS, [180.0f32, 10.0f32])
                    } else {
                        (
                            DIM_ISLANDS.to_owned(),
                            if spawn_ready_now {
                                spawn_pos
                            } else {
                                [spawn_pos[0], spawn_pos[1] + 2.0, spawn_pos[2]]
                            },
                            [180.0f32, 10.0f32],
                        )
                    }
                }
            }
            LoginPlan::HomeIslandExact {
                rel_x,
                y,
                rel_z,
                rot,
                resume_staff,
            } => {
                should_resume_staff_non_lab = resume_staff;
                let raw_target =
                    player_location::island_world_pos_from_rel(home_slot, rel_x, y, rel_z);
                if spawn_ready_now {
                    let safe = player_location::find_safe_standing_pos(
                        &*host,
                        level,
                        raw_target,
                        spawn_pos,
                        horizon_baf2_proto::ISLAND_BUILD_MIN_Y,
                        horizon_baf2_proto::ISLAND_BUILD_MAX_Y,
                        Some(home_slot.bounds_xz()),
                        resume_staff,
                        false,
                    );
                    let mut deferred = false;
                    if safe.fell_back
                        && !resume_staff
                        && !self.staff.is_quarantined_staff(event.player)
                        && level.block(&*host, raw_target.map(|n| n.floor() as i32)).is_none()
                    {
                        let mut rt = self.runtime.lock().unwrap();
                        let queued_tick = rt.tick;
                        if rt.slots.is_slot_strictly_active(home_slot) {
                            rt.pending_location_restores.insert(
                                event.player,
                                player_location::PendingPlayerRestore::ActiveHome {
                                    island_id: home_island_id.clone(),
                                    slot: home_slot,
                                    target: raw_target,
                                    rot,
                                    queued_tick,
                                },
                            );
                            deferred = true;
                        }
                    }
                    if !has_unclaimed_recovery && offline_catchup_toast.is_none() {
                        toast_msg = if deferred {
                            format!("{home_island_name} — reprise de ta position…")
                        } else if safe.fell_back {
                            "Position précédente inaccessible — retour au point d'apparition de l'île."
                                .to_owned()
                        } else if resume_staff {
                            format!("[Staff] Session Staff reprise sur {home_island_name}.")
                        } else {
                            format!("{home_island_name} — position reprise sur place")
                        };
                    }
                    (DIM_ISLANDS.to_owned(), safe.pos, rot)
                } else {
                    // Defer exact footing validation until the target chunks are stamped by `IslandLoadJob`!
                    let target_prioritized = home_slot_needs_load_with_focus
                        || player_location::rel_xz_in_center_spawn_chunks(home_slot, rel_x, rel_z);
                    {
                        let mut rt = self.runtime.lock().unwrap();
                        rt.pending_location_restores.insert(
                            event.player,
                            player_location::PendingPlayerRestore::HomeIsland {
                                island_id: home_island_id.clone(),
                                rel_x,
                                y,
                                rel_z,
                                rot,
                                wait_full_load: !target_prioritized,
                                was_staff_mode: resume_staff,
                            },
                        );
                    }
                    if !has_unclaimed_recovery && offline_catchup_toast.is_none() {
                        toast_msg = format!("{home_island_name} — reprise de ta position…");
                    }
                    let hover = if target_prioritized {
                        [raw_target[0], raw_target[1] + 1.5, raw_target[2]]
                    } else {
                        [spawn_pos[0], spawn_pos[1] + 2.0, spawn_pos[2]]
                    };
                    (DIM_ISLANDS.to_owned(), hover, rot)
                }
            }
            LoginPlan::HomeIslandDefault { fallback_toast } => {
                if !has_unclaimed_recovery && offline_catchup_toast.is_none()
                    && let Some(msg) = fallback_toast
                {
                    toast_msg = msg;
                }
                let pos = if spawn_ready_now {
                    spawn_pos
                } else {
                    [spawn_pos[0], spawn_pos[1] + 2.0, spawn_pos[2]]
                };
                (DIM_ISLANDS.to_owned(), pos, [180.0f32, 10.0f32])
            }
        };

        if should_resume_staff_non_lab
            && let Some(db) = shared_world_db()
        {
            let _ = self.staff.enter_staff_mode_with_return(
                host,
                db,
                player,
                survival_return_override,
                false,
            );
        }

        if !entered_admin_lab_directly {
            let _ = EntityRef::from(player).teleport_to_level(
                host,
                &spawn_dim,
                target,
                Some(spawn_rot),
            );
            let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
        }
        if should_resume_staff_non_lab {
            let midair = host
                .level(&spawn_dim)
                .is_some_and(|lvl| !player_location::has_safe_floor_below(&*host, lvl, target));
            if midair {
                self.staff.rescue_staff_flight(host, player);
            } else {
                self.staff.enforce_staff_abilities(host, player);
            }
        }
        maintain_full_food(host, player);

        let uuid_str = format!("{:032x}", event.player);
        let db_prefs = shared_world_db()
            .and_then(|db| db.load_player_prefs(&uuid_dashed).ok())
            .unwrap_or_default();
        let db_achievements: HashSet<String> = shared_world_db()
            .and_then(|db| db.load_player_achievements(&uuid_dashed).ok())
            .unwrap_or_default()
            .into_iter()
            .collect();
        let db_ignores: Vec<u128> = shared_world_db()
            .and_then(|db| db.list_player_ignores(&uuid_dashed).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|s| parse_uuid_dashed(&s))
            .collect();
        let (first_time, needs_pref_backfill) = {
            let mut rt = self.runtime.lock().unwrap();
            rt.player_dims.insert(event.player, spawn_dim.to_owned());
            rt.social.load_ignored(event.player, db_ignores);
            if combat_log_penalty {
                let until = rt.tick.saturating_add(PVP_COMBAT_LOG_LOCK_TICKS);
                rt.wilds_entry_cooldown_until.insert(event.player, until);
                rt.back_pvp_lock_until.insert(event.player, until);
            }
            rt.player_achievements.insert(event.player, db_achievements);
            rt.sky_charges.entry(event.player).or_insert(20);
            rt.player_island.entry(event.player).or_insert(0);
            rt.player_dynamic_view
                .insert(event.player, db_prefs.dynamic_render_distance);
            rt.player_auto_step.insert(event.player, db_prefs.auto_step);
            rt.player_wilds_minimap_mode
                .insert(event.player, db_prefs.wilds_minimap_mode.min(2));

            // Reconcile durable SQLite `player_prefs` <-> legacy `PersistedState` sets seamlessly
            let tut_mem = rt.persisted.tutorial_dismissed.contains(&event.player);
            let tut_final = db_prefs.tutorial_dismissed || tut_mem;
            if tut_final {
                rt.persisted.tutorial_dismissed.insert(event.player);
            }
            let qg_mem = rt.persisted.quest_guide_disabled.contains(&event.player);
            let qg_final = db_prefs.quest_guide_disabled || qg_mem;
            if qg_final {
                rt.persisted.quest_guide_disabled.insert(event.player);
            }

            let tick_now = rt.tick;
            if let Some(w) = rt.wilds.as_mut() {
                w.grant_sky_drop_immunity(event.player, tick_now);
            }
            let welcomed_before =
                db_prefs.welcomed || !rt.persisted.welcomed_players.insert(uuid_str);
            if !welcomed_before {
                rt.dirty = true;
            }
            let backfill = !db_prefs.welcomed
                || (tut_final && !db_prefs.tutorial_dismissed)
                || (qg_final && !db_prefs.quest_guide_disabled);
            (
                !welcomed_before,
                backfill.then_some(world_db::PlayerPrefsPatch {
                    tutorial_dismissed: tut_final.then_some(true),
                    quest_guide_disabled: qg_final.then_some(true),
                    welcomed: Some(true),
                    ..Default::default()
                }),
            )
        };
        if let Some(patch) = needs_pref_backfill
            && let Some(db) = shared_world_db()
        {
            let pname = player.name(&*host).unwrap_or_default();
            let _ = db.update_player_prefs(&uuid_dashed, &pname, patch);
        }
        if first_time {
            grant_starter_kit(host, player);
        }
        // ADR-0021: Keep isolated per-profile inventory consistent across v14 upgrades, hard
        // restarts, and offline Co-op kicks/ownership shifts.
        if !self.staff.is_quarantined_staff(event.player)
            && spawn_dim != horizon_baf2_proto::DIM_ADMIN_LAB
            && let Some(ref isl) = home_island_row
            && let Some(db) = shared_world_db()
        {
            let dat_key = format!("dat_island:{uuid_dashed}");
            let dat_isl = db
                .get_meta(&dat_key)
                .ok()
                .flatten()
                .or_else(|| db.latest_inventory_island_for_player(&uuid_dashed).ok().flatten());
            if dat_isl
                .as_deref()
                .is_some_and(|last| last != isl.island_id)
            {
                // Player's `.dat` carries a different profile's inventory (e.g. Guest adopted into
                // a new slot, offline Co-op kick, or offline Admin island reset): restore the
                // active island's isolated profile inventory cleanly without clobbering SQLite!
                match db.load_profile_inventory(&uuid_dashed, &isl.island_id) {
                    Ok(Some(saved)) => {
                        islands_hub::restore_player_profile_inventory(host, player, &saved.slots);
                        if !saved.starter_kit_granted {
                            islands_hub::grant_profile_starter_kit(host, player);
                        }
                        let live = islands_hub::capture_player_profile_inventory(&*host, player);
                        let _ = db.save_profile_inventory(&uuid_dashed, &isl.island_id, &live, true);
                    }
                    Ok(None) => {
                        islands_hub::restore_player_profile_inventory(host, player, &[]);
                        islands_hub::grant_profile_starter_kit(host, player);
                        let live = islands_hub::capture_player_profile_inventory(&*host, player);
                        let _ = db.save_profile_inventory(&uuid_dashed, &isl.island_id, &live, true);
                    }
                    Err(_) => {}
                }
            } else {
                // `.dat` already belongs to the active island — seed/refresh the SQLite profile snapshot.
                let live = islands_hub::capture_player_profile_inventory(&*host, player);
                let _ = db.save_profile_inventory(&uuid_dashed, &isl.island_id, &live, true);
            }
            let _ = db.set_meta(&dat_key, &isl.island_id);
        }
        // Admin Anti-Reset Vault (`/data/admin-vault`): fetch live summary for the in-game `Moi`
        // tab on every Admin login, and trigger one-time post-reset auto-restore when saved island
        // or inventory exists and has not yet been restored in the current world lifecycle.
        if effective_role.is_admin() {
            let bridge = crate::gateway_bridge::shared_gateway_bridge();
            let _ = bridge.enqueue_vault_status_fetch(event.player);
            let (preset_id_opt, vault_flags) = self.staff.admin_vault_login_hints(event.player);
            let want_island = (vault_flags & (1 << 1)) != 0;
            let want_inventory = (vault_flags & (1 << 2)) != 0;
            if (want_island || want_inventory)
                && let Some(db) = shared_world_db()
            {
                let pid = preset_id_opt.unwrap_or_else(|| uuid_dashed.clone());
                let marker_key = format!("admin_vault_restored:{pid}");
                let already_restored = db.get_meta(&marker_key).ok().flatten().is_some();
                let island_pristine = home_island_row
                    .as_ref()
                    .is_none_or(|isl| !isl.has_relevant_data && isl.core_tier <= 1);
                if !already_restored && island_pristine {
                    let _ = bridge.enqueue_vault_world_fetch(
                        event.player,
                        pid,
                        want_island,
                        want_inventory,
                        false,
                    );
                }
            }
        }
        // P0-26: Restore any death-saved items persisted across a crash/restart!
        if let Some((_, items)) = persisted_death_restore {
            for it in items {
                give_carried_item(host, player, &it);
            }
            let _ = player.tell(
                host,
                Text::literal("[Sécurité] Objets sauvegardés avant redémarrage rendus dans ton inventaire !"),
            );
        }
        load_chat_look(host, player);
        if let Some(uname) = player.name(&*host) {
            chat_text::set_founder_badge_for_name(
                &uname,
                self.staff.has_founder_badge_visible(event.player),
            );
        }
        let mut rt = self.runtime.lock().unwrap();
        apply_dynamic_view_distance(host, &rt, player, &spawn_dim);
        rt.last_pvp_zone.remove(&event.player);
        rt.physics_applied.remove(&event.player);
        apply_minefactory_physics_and_fall_guard(
            host,
            &mut rt,
            player,
            event.player,
            &spawn_dim,
            target,
            true,
            true,
        );
        rt.last_hud_sent.remove(&event.player);
        grant_modded_achievement(host, level, &mut rt, player, "baf2:first_island");
        if let Some(ref coop_name) = coop_link_joined_name {
            grant_modded_achievement(host, level, &mut rt, player, "baf2:first_coop");
            toast_msg = format!("Bienvenue sur l'île Co-op {coop_name} !");
            let _ = player.tell(
                host,
                Text::literal(format!(
                    "[Co-op] Tu as rejoint l'île {coop_name} en 1 clic ! Appuie sur [B] pour gérer tes îles."
                )),
            );
        } else if let Some(ref err_msg) = coop_link_feedback {
            toast_msg = err_msg.clone();
            let _ = player.tell(host, Text::literal(err_msg.clone()));
        }
        set_toast(&mut rt, event.player, toast_msg);
        // Once per player per new patch note (persisted in SQLite `player_prefs` so restarts
        // never re-spam returning players), localized in the player's own client language.
        if let Some(note) = community::patch_note_to_announce(latest_patch_note(), world_db::unix_now()) {
            let unseen_in_db = shared_world_db()
                .and_then(|db| db.get_last_seen_patch_note_id(&uuid_dashed).ok())
                .map(|seen| seen != note.id)
                .unwrap_or(true);
            if unseen_in_db && rt.patch_note_hinted.insert(event.player) {
                let is_fr = rt.player_is_french.get(&event.player).copied().unwrap_or(true);
                if let Some(db) = shared_world_db() {
                    let _ = db.set_last_seen_patch_note_id(&uuid_dashed, note.id);
                }
                let _ = player.tell(host, chat_text::patch_note_card(note, is_fr));
            }
        }
        // Deliver any durable post-reset/restore notice once to returning players who were offline!
        let now_unix = world_db::unix_now();
        if let Some(notice) = staff::load_persisted_reset_notice(&resolved_world_dir(), now_unix)
            && let Some(db) = shared_world_db()
            && db
                .get_last_seen_notice_id(&uuid_dashed)
                .map(|seen| seen != notice.id)
                .unwrap_or(true)
        {
            let _ = db.set_last_seen_notice_id(&uuid_dashed, &notice.id);
            self.staff.set_player_returning_alert(
                event.player,
                staff::ActiveAlertBanner {
                    id: notice.id.clone(),
                    title: notice.title.clone(),
                    body: notice.body.clone(),
                    urgent: false,
                    expires_at_unix: now_unix + 14,
                    countdown_target_unix: None,
                },
            );
            let _ = player.tell(
                host,
                Text::literal(format!("[Minefactory · Info Reset] {} — {}", notice.title, notice.body)),
            );
            let _ = player.play_sound(
                host,
                "minecraft:block.note_block.bell",
                SoundSource::Players,
                0.7,
                1.0,
            );
        }
        push_hud_sync(host, level, &mut rt, player);
        drop(rt);
        // Lot D: Keep Staff inventory cache & RBAC command tree refreshed immediately on login!
        self.staff.cache_player_inventory(&*host, player);
        if effective_role.is_staff() {
            let _ = host.player_resend_command_tree(player);
        }
    }

    pub(crate) fn hook_food_level_changed(
        &self,
        _host: &mut dyn ServerHost,
        event: &mut FoodLevelChangedEvent<'_>,
    ) -> Flow {
        // ADR-0012 (`feed=always`): players never lose hunger and never depend on food!
        if event.to < 20 {
            event.to = 20;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    /// A player's death drops no item, wherever it happens and whatever killed them: on an
    /// island, at the Hub and everywhere in the Wild, PvP biomes included (`ADR-0015`, D-04).
    /// What they carried is given back when they respawn.
    pub(crate) fn hook_living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        let Some(player_uuid) = event.player else {
            return Flow::Continue;
        };
        // P0-14: Never save Creative / Admin Lab items into survival death-restore!
        let in_admin_lab = host
            .player(player_uuid)
            .is_some_and(|p| player_dim_id(&*host, p) == horizon_baf2_proto::DIM_ADMIN_LAB);
        if self.staff.is_quarantined_staff(player_uuid) || in_admin_lab {
            event.drops.clear();
            return Flow::Cancel;
        }
        let saved: Vec<ItemStack> = event
            .drops
            .drain(..)
            .filter(|d| d.stack.count() > 0)
            .map(|d| d.stack)
            .collect();
        // Clear any saved last-location on death so a restart before clicking Respawn
        // returns the player cleanly to their island with their restored inventory (`ADR-0015`).
        if let Some(db) = shared_world_db() {
            let _ = db.clear_player_last_location(&format_uuid_dashed(player_uuid));
        }
        if let Ok(mut rt) = self.runtime.lock() {
            rt.pending_location_restores.remove(&player_uuid);
            rt.last_location_checkpoints.remove(&player_uuid);
            if !saved.is_empty() {
                persist_death_restore_to_db(&*host, player_uuid, false, &saved);
                rt.pending_death_restore.insert(player_uuid, saved);
            }
        }
        Flow::Cancel
    }

    pub(crate) fn hook_player_respawned(&self, host: &mut dyn ServerHost, event: &mut PlayerRespawnedEvent<'_>) {
        if let Some(player) = host.player(event.player) {
            maintain_full_food(host, player);
            let mut rt = self.runtime.lock().unwrap();
            rt.pending_location_restores.remove(&event.player);
            rt.last_location_checkpoints.remove(&event.player);
            rt.pvp_combat_tag_until.remove(&event.player);
            rt.extraction_channels.remove(&event.player);
            let ent_id = EntityRef::from(player).id();
            rt.player_entity_ids.insert(ent_id, event.player);
            self.staff.register_player_entity(ent_id, event.player);
            let slot = rt.slot_for_player(event.player);
            let spawn = slot.spawn_pos();
            let _ = EntityRef::from(player).teleport_to_level(host, DIM_ISLANDS, spawn, Some([180.0, 10.0]));
            let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
            rt.player_dims.insert(event.player, DIM_ISLANDS.to_owned());
            apply_dynamic_view_distance(host, &rt, player, DIM_ISLANDS);
            rt.last_pvp_zone.remove(&event.player);
            rt.physics_applied.remove(&event.player);
            apply_minefactory_physics_and_fall_guard(
                host,
                &mut rt,
                player,
                event.player,
                DIM_ISLANDS,
                spawn,
                true,
                true,
            );
            let uuid_dashed = format_uuid_dashed(event.player);
            if let Some(stacks) = rt.pending_death_restore.remove(&event.player) {
                if let Some(db) = shared_world_db() {
                    let _ = db.clear_pending_death_restore(&uuid_dashed);
                }
                for stack in stacks {
                    let _ = player.give_stack(host, stack);
                }
                let msg = multiplayer::DEATH_KEEPS_ALL_MSG;
                let _ = player.tell(host, Text::literal(msg));
                set_toast(&mut rt, event.player, msg);
            } else if let Some(db) = shared_world_db()
                && let Ok(Some((was_pvp, items))) = db.take_pending_death_restore(&uuid_dashed)
            {
                for it in items {
                    give_carried_item(host, player, &it);
                }
                let msg = if was_pvp {
                    "[PvP] Outils moddés restaurés après redémarrage."
                } else {
                    "[Sécurité] Inventaire 100 % restauré après redémarrage."
                };
                let _ = player.tell(host, Text::literal(msg));
                set_toast(&mut rt, event.player, msg);
            }
            if let Some(level) = host.level(DIM_ISLANDS) {
                push_hud_sync(host, level, &mut rt, player);
            }
        }
        // Lot D: Crash-safe /staff recovery + inventory cache + Velocity RBAC command tree refresh
        if let Some(player) = host.player(event.player) {
            if let Some(db) = shared_world_db() {
                self.staff.recover_on_login_if_needed(host, db, player);
            }
            self.staff.cache_player_inventory(&*host, player);
            let hp = player.permission_level(&*host).unwrap_or(0);
            if self.staff.effective_role(event.player, hp).is_staff() {
                let _ = host.player_resend_command_tree(player);
            }
        }
    }

    pub(crate) fn hook_server_stopping(&self, host: &mut dyn ServerHost, _: &mut ServerStoppingEvent) {
        // Persist every online player's exact last safe location BEFORE graceful shutdown tears down slots!
        self.flush_all_online_player_locations(&*host, false);
        // Purge transient Admin Lab belt displays before Horizon writes region files on shutdown.
        self.admin_lab.purge_displays_on_shutdown(host);
        // ADR-0012 durability guard: synchronously ACID-commit every loaded active island on clean shutdown!
        let committed = self.flush_all_active_islands(host);
        if let Some(hist) = shared_history() {
            hist.flush_pending();
        }
        save_wilds_harvest(&mut self.runtime.lock().unwrap());
        log::info!(
            "baf2_engine: graceful shutdown flushed {committed} active island(s) to baf2-world.sqlite."
        );
    }

    pub(crate) fn hook_living_incoming_damage(
        &self,
        _level: &mut dyn LevelRandomHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        // Lot E: Track hits on the Zone 3 DPS Dummy inside `baf2_engine:admin_lab` (never dies!)
        if event.kind != "minecraft:player" {
            if self
                .admin_lab
                .record_dummy_hit(event.entity as u32, event.container.new_damage())
            {
                return Flow::Cancel;
            }
            // D-BETA-06: Track recent player contributors (`<= 30s`) on Wilds Bosses for shared loot!
            if let Ok(mut rt) = self.runtime.try_lock()
                && rt.wilds_mobs.is_boss(event.entity as u32)
            {
                let attacker = [event.source.causing, event.source.direct]
                    .into_iter()
                    .filter(|&id| id > 0)
                    .find_map(|id| rt.player_entity_ids.get(&(id as u32)).copied());
                if let Some(a_uuid) = attacker {
                    let tick = rt.tick;
                    rt.wilds_boss_contributors
                        .entry(event.entity as u32)
                        .or_default()
                        .insert(a_uuid, tick);
                }
            }
            return Flow::Continue;
        }
        let Ok(mut rt) = self.runtime.lock() else {
            return Flow::Continue;
        };
        let victim_uuid = rt.player_entity_ids.get(&(event.entity as u32)).copied();
        if victim_uuid.is_some_and(|u| self.staff.is_god_mode(u)) {
            return Flow::Cancel;
        }
        let dim_id = victim_uuid
            .and_then(|u| rt.player_dims.get(&u))
            .cloned()
            .unwrap_or_else(|| DIM_ISLANDS.to_owned());

        // Never take damage inside the cosmic transit scene or Hub
        if dim_id == DIM_WILDS_TRANSIT || dim_id == DIM_HUB {
            return Flow::Cancel;
        }

        // ADR-0012: Never take void damage during the deep abyssal sky-fall off Map Îles!
        if dim_id == DIM_ISLANDS
            && matches!(
                event.source.damage_type,
                "minecraft:out_of_world" | "minecraft:generic_kill"
            )
        {
            return Flow::Cancel;
        }

        if matches!(
            event.source.damage_type,
            "minecraft:fall" | "minecraft:stalagmite"
        ) {
            let has_sky_immunity = victim_uuid.is_some_and(|u| {
                rt.wilds
                    .as_ref()
                    .is_some_and(|w| w.has_sky_drop_immunity(u, rt.tick))
            });
            let pos = [
                event.victim.position[0].floor() as i32,
                event.victim.position[1].floor() as i32,
                event.victim.position[2].floor() as i32,
            ];
            if has_sky_immunity
                || !multiplayer::is_fall_damage_enabled_in(&dim_id, pos, rt.wilds_seed())
            {
                return Flow::Cancel;
            }
        }

        // ADR-0012: Player-vs-Player hit inside PvP Wilds applies a 15 s combat tag to BOTH players
        // (blocks `/home`, `/hub`, `/visit`, `/tpa`, Recall Beacon, etc. until combat ends!).
        let attacker_uuid = (event.source.causing > 0)
            .then(|| rt.player_entity_ids.get(&(event.source.causing as u32)).copied())
            .flatten()
            .or_else(|| {
                (event.source.direct > 0)
                    .then(|| rt.player_entity_ids.get(&(event.source.direct as u32)).copied())
                    .flatten()
            });
        if let (Some(v_uuid), Some(a_uuid)) = (victim_uuid, attacker_uuid)
            && v_uuid != a_uuid
        {
            let pos = [
                event.victim.position[0].floor() as i32,
                event.victim.position[1].floor() as i32,
                event.victim.position[2].floor() as i32,
            ];
            let pvp_ok = multiplayer::is_pvp_allowed_in(&dim_id, pos, rt.wilds_seed())
                || (dim_id == horizon_baf2_proto::DIM_ADMIN_LAB
                    && self.admin_lab.is_arena_pvp_enabled()
                    && admin_lab::is_pos_in_arena(pos));
            if pvp_ok {
                let until = rt.tick.saturating_add(PVP_COMBAT_TAG_TICKS);
                rt.pvp_combat_tag_until.insert(v_uuid, until);
                rt.pvp_combat_tag_until.insert(a_uuid, until);
            } else {
                // P0-22: Strictly block ranged/indirect PvP (bows, tridents, fireworks, potions)
                // outside PvP-enabled Wilds biomes (Map Îles, Hub, Transit, Safe Wilds)!
                return Flow::Cancel;
            }
        }

        // Cancel any active 3s PvP extraction channel when taking real damage!
        if let Some(u) = victim_uuid
            && rt.extraction_channels.remove(&u).is_some()
        {
            set_toast(&mut rt, u, "Extraction annulée (dégâts subis) !");
        }

        // D-BETA-02 (`P0-07`): Real Barrier combat absorption!
        if let Some(u) = victim_uuid {
            let incoming = event.container.new_damage();
            if incoming > 0.0 {
                let bmax = barrier_max_for_player(&rt, u) as f32;
                let cur = *rt.player_barrier_cur.entry(u).or_insert(bmax);
                let tick = rt.tick;
                rt.player_barrier_last_hit_tick.insert(u, tick);
                let (next_cur, rem_dmg) = absorb_barrier_damage(cur, incoming);
                rt.player_barrier_cur.insert(u, next_cur);
                if rem_dmg <= 0.001 {
                    return Flow::Cancel;
                }
                event.container.set_new_damage(rem_dmg);
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        let mut rt = self.runtime.lock().unwrap();
        // A death in the Wild costs the expedition streak and nothing else (docs/WORLDS.md, Q-12).
        if event.kind == "minecraft:player" {
            if let Some(uuid) = rt.player_entity_ids.get(&event.entity).copied()
                && let Some(player) = host.player(uuid)
            {
                // Save death position for `/back` and enforce 90s anti-revenge lock on PvP deaths!
                self.record_back_location(&*host, &mut rt, player, true);
                let killer_is_player = [event.source.causing, event.source.direct]
                    .into_iter()
                    .filter(|&id| id > 0)
                    .any(|id| {
                        rt.player_entity_ids
                            .get(&(id as u32))
                            .is_some_and(|&ku| ku != uuid)
                    });
                let was_combat_tagged = rt.pvp_combat_remaining_secs(uuid) > 0;
                if killer_is_player || was_combat_tagged {
                    let until = rt.tick.saturating_add(PVP_BACK_REVENGE_LOCK_TICKS);
                    rt.back_pvp_lock_until.insert(uuid, until);
                }

                let dim = player_dim_id(&*host, player);
                if is_wilds_dimension(&dim) {
                    let wuid = islands_hub::wilds_profile_uid(&rt, uuid);
                    let lost = rt.wilds_expedition.died(wuid);
                    if lost > 0 {
                        let _ = player.tell(host, Text::literal(wilds_expedition::streak_lost_message(lost)));
                    }
                    if let Some(pos) = EntityRef::from(player).position(&*host) {
                        let bpos = [
                            pos[0].floor() as i32,
                            pos[1].floor() as i32,
                            pos[2].floor() as i32,
                        ];
                        let seed = rt.wilds_seed();
                        rt.player_wilds_death_pos.insert(uuid, (seed, bpos));
                        rt.player_wilds_waypoint.insert(
                            uuid,
                            (
                                seed,
                                WildsWaypointSync {
                                    kind: WildsWaypointKind::Death,
                                    target: [
                                        f64::from(bpos[0]) + 0.5,
                                        f64::from(bpos[1]) + 0.5,
                                        f64::from(bpos[2]) + 0.5,
                                    ],
                                    label: "Dernière mort".to_owned(),
                                    accent_argb: 0xFFEF4444,
                                },
                            ),
                        );
                        let _ = player.tell(host, chat_text::wilds_death_waypoint_line(bpos));
                    }
                }
            }
            return Flow::Continue;
        }
        // A creature of the Wild pays its killer — and Wilds Bosses share loot with ALL recent
        // contributors (`<= 30 s` = 600 ticks) exempt from the 60-kill cap (`D-BETA-06`)!
        let tick = rt.tick;
        let contributors_map = rt.wilds_boss_contributors.remove(&event.entity);
        if let Some(fallen) = rt.wilds_mobs.on_death(host, event.entity, tick) {
            let killer = [event.source.causing, event.source.direct]
                .into_iter()
                .filter(|id| *id > 0)
                .find_map(|id| rt.player_entity_ids.get(&(id as u32)).copied());
            let seed = rt.wilds_seed();
            rt.wilds_expedition.begin_cycle(seed);

            if let wilds_mobs::Role::Boss { wonder } = fallen.role {
                let mut recipients: Vec<u128> = contributors_map
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|&(_, last_t)| tick.saturating_sub(last_t) <= 600)
                    .map(|(u, _)| u)
                    .collect();
                if let Some(k) = killer
                    && !recipients.contains(&k)
                {
                    recipients.push(k);
                }
                for uuid in recipients {
                    let Some(player) = host.player(uuid) else {
                        continue;
                    };
                    let roll = wilds_harvest::kill_roll(event.entity ^ (uuid as u32), tick, seed);
                    let mut gained: Vec<String> = Vec::new();
                    for loot in wilds_expedition::boss_loot(fallen.biome, wonder, roll) {
                        give_item(host, player, loot.item, loot.count);
                        gained.push(format!("+{} {}", loot.count, short_name(loot.item)));
                    }
                    if !gained.is_empty() {
                        set_toast(&mut rt, uuid, format!("{} : {}", fallen.name, gained.join(", ")));
                    }
                }
            } else if let Some(uuid) = killer
                && let Some(player) = host.player(uuid)
            {
                let wuid = islands_hub::wilds_profile_uid(&rt, uuid);
                if rt.wilds_expedition.pay_kill(wuid) {
                    let roll = wilds_harvest::kill_roll(event.entity, tick, seed);
                    let mut gained: Vec<String> = Vec::new();
                    let loot = match fallen.role {
                        wilds_mobs::Role::Animal { .. } => Vec::new(),
                        role => wilds_expedition::creature_loot(fallen.biome, role == wilds_mobs::Role::Elite, roll),
                    };
                    for loot in loot {
                        give_item(host, player, loot.item, loot.count);
                        gained.push(format!("+{} {}", loot.count, short_name(loot.item)));
                    }
                    if !gained.is_empty() {
                        set_toast(&mut rt, uuid, format!("{} : {}", fallen.name, gained.join(", ")));
                    }
                }
            }
        }
        Flow::Continue
    }

    /// Runs BEFORE Horizon removes the network player and saves `<uuid>.dat`, while
    /// `host.player(event.player)` is STILL `Some` (`P0-13` + `P0-15`).
    pub(crate) fn hook_player_leaving(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerLeavingEvent<'_>) {
        // 1. Capture exact live position/dimension right before logout when an in-place promotion
        //    or username rename reconnect is in flight (`PromotedInPlace` seamless resume).
        if self.staff.is_promo_reconnect_pending(event.player) {
            self.staff.capture_promo_position(&*host, event.player);
        }
        // 2. Close open menus & return any mouse-cursor `carried` stack back to inventory BEFORE
        //    checkpointing profile inventory or exiting `/staff` mode (`P0-15`).
        host.close_menu(event.player);
        // 3. Persist exact last safe location + active profile inventory BEFORE exiting `/staff` / Lab!
        let Some(player) = host.player(event.player) else {
            return;
        };
        let logout_location = self.runtime.lock().ok().and_then(|rt| {
            let _ = self.checkpoint_player_profile_inventory(&*host, &rt, player);
            self.capture_player_last_location(&*host, &rt, player)
        });
        if let Some(loc) = logout_location
            && let Some(db) = shared_world_db()
            && db.save_player_last_location(&loc).is_err()
        {
            log::warn!("baf2_engine: last position checkpoint failed on leave");
        }
        // 4. Clear founder badge display entry while username is still live
        if let Some(uname) = player.name(&*host) {
            chat_text::set_founder_badge_for_name(&uname, false);
        }
        // 5. Evict any Admin Lab guests hosted by this Admin & cleanly restore survival inventory
        //    from `staff_saved_state` BEFORE Horizon writes `<uuid>.dat`!
        if let Some(db) = shared_world_db() {
            self.admin_lab
                .evict_guests_of_admin(host, db, &self.staff, event.player);
            if self.staff.is_in_staff_mode(event.player) {
                let _ = self.staff.exit_staff_mode(host, db, player, false);
            }
        }
    }

    pub(crate) fn hook_player_logged_out(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        // Fallback for synthetic tests that invoke `player_logged_out` without `player_leaving`:
        // no-op in live sessions because `host.player(event.player)` is already `None` here.
        if let Some(player) = host.player(event.player) {
            if self.staff.is_promo_reconnect_pending(event.player) {
                self.staff.capture_promo_position(&*host, event.player);
            }
            host.close_menu(event.player);
            let logout_location = self.runtime.lock().ok().and_then(|rt| {
                let _ = self.checkpoint_player_profile_inventory(&*host, &rt, player);
                self.capture_player_last_location(&*host, &rt, player)
            });
            if let Some(loc) = logout_location
                && let Some(db) = shared_world_db()
            {
                let _ = db.save_player_last_location(&loc);
            }
            if let Some(uname) = player.name(&*host) {
                chat_text::set_founder_badge_for_name(&uname, false);
            }
        }
        if let Some(db) = shared_world_db() {
            self.admin_lab
                .evict_guests_of_admin(host, db, &self.staff, event.player);
        }
        self.staff
            .clear_player_on_logout(host, shared_world_db(), event.player);
        // 1. Cancel any active P2P trade cleanly (zero item duplication!)
        if let Some(sess) = self.trades.lock().unwrap().cancel_for_player(event.player) {
            let other = if sess.player_a == event.player {
                sess.player_b
            } else {
                sess.player_a
            };
            if let Some(op) = host.player(other) {
                let _ = op.tell(
                    host,
                    Text::literal("[Trade] Annulé automatiquement suite à la déconnexion de l'autre joueur."),
                );
            }
        }
        // 2. Update online tracking & mark island last_active_at
        let removed_isl = self
            .online_players
            .lock()
            .ok()
            .and_then(|mut m| m.remove(&event.player))
            .map(|(_, iid)| iid);
        self.refresh_online_counters();

        if let Some(isl_id) = removed_isl
            && !isl_id.is_empty()
            && let Some(db) = shared_world_db()
        {
            let _ = db.touch_island_last_active(&isl_id, world_db::unix_now());
        }

        // 3. Start 30s grace timer (or abort Loading cleanly!) if this was the last online member
        let uuid_dashed = format_uuid_dashed(event.player);
        let mut logged_out_in_combat = false;
        let entered_grace = if let Ok(mut rt) = self.runtime.lock() {
            // P0-26: Detect PvP combat-log BEFORE clearing `pvp_combat_tag_until`!
            logged_out_in_combat = rt.pvp_combat_remaining_secs(event.player) > 0;
            rt.physics_applied.remove(&event.player);
            rt.nova_sight.remove(&event.player);
            rt.last_pvp_zone.remove(&event.player);
            rt.player_dims.remove(&event.player);
            // A disconnect does not necessarily send a menu-close event. Never replay
            // a block window or use its position in a new session.
            rt.open_modals.remove(&event.player);
            rt.open_machine_pos.remove(&event.player);
            rt.wilds_open_chests.remove(&event.player);
            rt.player_home_island.remove(&event.player);
            rt.pending_location_restores.remove(&event.player);
            rt.last_location_checkpoints.remove(&event.player);
            rt.player_dynamic_view.remove(&event.player);
            rt.player_auto_step.remove(&event.player);
            rt.extraction_channels.remove(&event.player);
            rt.pvp_combat_tag_until.remove(&event.player);
            rt.player_skyfall_reveal.remove(&event.player);
            rt.player_achievements.remove(&event.player);
            rt.player_achievement_toast.remove(&event.player);
            rt.player_is_french.remove(&event.player);
            rt.player_wilds_biomes_seen.remove(&event.player);
            rt.player_wilds_wonders_seen.remove(&event.player);
            rt.player_wilds_death_pos.remove(&event.player);
            rt.player_wilds_waypoint.remove(&event.player);
            rt.player_wilds_minimap_mode.remove(&event.player);
            rt.back_locations.remove(&event.player);
            rt.back_pvp_lock_until.remove(&event.player);
            rt.social.clear_player(event.player);
            rt.security.clear_player(event.player);
            rt.ore_scans.remove(&event.player);
            rt.hover_pos.remove(&event.player);
            rt.hover_entity.remove(&event.player);
            // P1-9: Prune ALL remaining per-player RAM caches on logout so 24/7 uptime never leaks memory.
            rt.player_island.remove(&event.player);
            rt.toast.remove(&event.player);
            rt.sky_charges.remove(&event.player);
            rt.jetpack_counted.remove(&event.player);
            rt.homing_return.remove(&event.player);
            rt.beacon_held_until.remove(&event.player);
            rt.last_click_tick.remove(&event.player);
            rt.last_sound_tick.retain(|(u, _), _| *u != event.player);
            rt.quest_new_due.remove(&event.player);
            rt.quest_sounds_muted.remove(&event.player);
            rt.quest_banners.remove(&event.player);
            rt.quest_banner_seen.remove(&event.player);
            rt.last_hud_sent.remove(&event.player);
            rt.reactor_tutorial_anchor.remove(&event.player);
            rt.drop_pad_stand.remove(&event.player);
            rt.patch_note_hinted.remove(&event.player);
            rt.wilds_entry_cooldown_until.remove(&event.player);
            rt.pending_death_restore.remove(&event.player);
            rt.wilds_entry_target.remove(&event.player);
            rt.player_barrier_cur.remove(&event.player);
            rt.player_barrier_last_hit_tick.remove(&event.player);
            rt.arc_island_deposit_hits.remove(&event.player);
            rt.recovery_count_cache.remove(&event.player);
            rt.quest_guide_cache.remove(&event.player);
            rt.wilds_ore_cache.remove(&event.player);
            rt.staff_hud_cache.remove(&event.player);
            rt.player_last_quest_hash.remove(&event.player);
            for contributors in rt.wilds_boss_contributors.values_mut() {
                contributors.remove(&event.player);
            }
            rt.wilds_boss_contributors.retain(|_, m| !m.is_empty());
            rt.player_entity_ids.retain(|_, &mut u| u != event.player);
            if let Some(w) = rt.wilds.as_mut() {
                w.clear_player(host, event.player);
            }
            let staff_unloads = rt.slots.remove_staff_inspector(event.player);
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
            Self::detach_member_from_slots(host, &mut rt, &uuid_dashed)
        } else {
            Vec::new()
        };
        if logged_out_in_combat && let Some(db) = shared_world_db() {
            let _ = db.record_combat_log_penalty(&uuid_dashed, world_db::unix_now() + 3600);
        }

        if !entered_grace.is_empty()
            && let Some(overworld) = host.level(DIM_ISLANDS)
        {
            let online = host.players().server_players();
            let mut rt = self.runtime.lock().unwrap();
            for (isl_id, slot) in entered_grace {
                for p in &online {
                    let pu = p.uuid();
                    if pu == event.player {
                        continue;
                    }
                    let in_islands = player_dim_id(&*host, *p) == DIM_ISLANDS;
                    if !in_islands {
                        continue;
                    }
                    if let Some(pos) = EntityRef::from(*p).position(&*host) {
                        let bp = [
                            pos[0].floor() as i32,
                            pos[1].floor() as i32,
                            pos[2].floor() as i32,
                        ];
                        if slot.contains_xz(bp) && rt.slots.mark_visitor_warned(&isl_id, pu) {
                            let _ = p.tell(
                                host,
                                Text::literal(slot_manager::VISITOR_OWNER_LEFT_MSG),
                            );
                            set_toast(&mut rt, pu, slot_manager::VISITOR_OWNER_LEFT_MSG);
                            push_hud_sync(host, overworld, &mut rt, *p);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn hook_attack_entity(&self, host: &mut dyn ServerHost, event: &mut AttackEntityEvent<'_>) -> Flow {
        let pos = [
            event.pos[0].floor() as i32,
            event.pos[1].floor() as i32,
            event.pos[2].floor() as i32,
        ];
        let attacker_opt = host.players().acting_player();
        let dim_id = if !event.dimension.is_empty() {
            event.dimension.to_owned()
        } else {
            attacker_opt
                .map(|a| player_dim_id(&*host, a))
                .unwrap_or_else(|| DIM_ISLANDS.to_owned())
        };
        // An animal of a farm of the Wild is tended, not hurt (docs/WORLDS.md, D-26).
        if event.kind != "minecraft:player" && is_wilds_dimension(&dim_id) {
            let mut rt = self.runtime.lock().unwrap();
            if let Some((kind, post)) = rt.wilds_mobs.animal(event.entity as u32) {
                if let Some(attacker) = attacker_opt
                    && let Some(level) = EntityRef::from(attacker).level(&*host)
                {
                    tend_wilds_animal(host, level, &mut rt, attacker, kind, post);
                }
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        if event.kind == "minecraft:player" {
            let wilds_seed = self.runtime.lock().unwrap().wilds_seed();
            if !multiplayer::is_pvp_allowed_in(&dim_id, pos, wilds_seed) {
                event.cancelled = true;
                if let Some(attacker) = attacker_opt
                    && let Some(level) = host.level(DIM_ISLANDS)
                {
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(
                        &mut rt,
                        attacker.uuid(),
                        "PvP désactivé ici (actif seulement dans les biomes lointains des Wilds)",
                    );
                    push_hud_sync(host, level, &mut rt, attacker);
                }
                return Flow::Cancel;
            }
        } else if dim_id == DIM_HUB || dim_id == DIM_WILDS_TRANSIT {
            // P0-15: Protect all Hub / Transit entities (armor stands, frames, carts, NPCs, pets)
            event.cancelled = true;
            return Flow::Cancel;
        } else if dim_id == DIM_ISLANDS
            && let Some(attacker) = attacker_opt
            && let Some(level) = host.level(DIM_ISLANDS)
            && !self.enforce_edit_permission(host, level, attacker, pos)
        {
            // P0-15: Visitors cannot attack mobs, item frames, armor stands, boats or carts on visited islands!
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_menu_closed(&self, _: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        if let Ok(mut rt) = self.runtime.try_lock() {
            rt.open_machine_pos.remove(&event.uuid);
            if rt.wilds_open_chests.get(&event.uuid).is_some_and(|open| open.window == event.window) {
                rt.wilds_open_chests.remove(&event.uuid);
            }
        }
    }

    /// A click in the window of a chest of the Wild: the stack clicked goes to the player, and
    /// the chest remembers it is taken. No click moves anything by itself in such a window.
    pub(crate) fn hook_menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        let mut rt = self.runtime.lock().unwrap();
        let Some(open) = rt.wilds_open_chests.get(&event.uuid).filter(|open| open.window == event.window).cloned() else {
            return;
        };
        let Ok(slot) = usize::try_from(event.slot) else {
            return;
        };
        let Some(player) = host.player(event.uuid) else {
            return;
        };
        let seed = rt.wilds_seed();
        let wuid = islands_hub::wilds_profile_uid(&rt, event.uuid);
        rt.wilds_chests.begin_cycle(seed);
        let Some(state) = rt.wilds_chests.state(wuid, open.pos) else {
            return;
        };
        let lines = wilds_places::chest_lines(seed, open.pos, wuid, open.rank, open.biome, state.streak);
        let Some((index, line)) = lines.iter().enumerate().find(|(_, line)| line.slot == slot) else {
            return;
        };
        if !rt.wilds_chests.take(wuid, open.pos, index) {
            return;
        }
        give_item(host, player, line.item, line.count);
        let state = rt.wilds_chests.state(wuid, open.pos).unwrap_or(state);
        let _ = host.menu_set_items(event.uuid, open.window, wilds_chest_stacks(&*host, &lines, state));
        if let Some(level) = EntityRef::from(player).level(&*host) {
            play_oneshot(host, level, &mut rt, player, "minecraft:entity.item.pickup", 0.6, 1.2);
        }
    }

    pub(crate) fn hook_player_container_close(
        &self,
        _: &mut dyn ServerHost,
        event: &mut PlayerContainerCloseEvent<'_>,
    ) {
        if let Ok(mut rt) = self.runtime.try_lock()
            && let Some(cur) = rt.open_machine_pos.get(&event.player).copied()
                && event.pos == Some(cur)
            {
                rt.open_machine_pos.remove(&event.player);
            }
    }

    pub(crate) fn hook_item_picked_up(&self, host: &mut dyn ServerHost, event: &mut ItemPickedUpEvent<'_>) {
        let Some(player) = host.player(event.player) else {
            return;
        };
        let dim_id = player_dim_id(&*host, player);
        if dim_id != DIM_ISLANDS {
            return;
        }
        let Some(level) = host.level(DIM_ISLANDS) else {
            return;
        };
        let Some(epos) = event.item.entity().position(&*host) else {
            return;
        };
        let bp = [
            epos[0].floor() as i32,
            epos[1].floor() as i32,
            epos[2].floor() as i32,
        ];
        // What lies on an island belongs to its members, whoever dropped it. When the runtime is busy
        // the answer is no as well: the game asks again on the next tick the player stands there.
        let allowed = self
            .runtime
            .try_lock()
            .is_ok_and(|rt| self.can_edit_pos_with_rt(&*host, level, &rt, player, bp).is_ok());
        if !allowed {
            *event.can_pickup = TriState::False;
        }
    }

    pub(crate) fn hook_client_information_updated(
        &self,
        host: &mut dyn ServerHost,
        event: &mut ClientInformationUpdatedEvent<'_>,
    ) {
        let is_fr = event.new.language.to_ascii_lowercase().starts_with("fr");
        if let Ok(mut rt) = self.runtime.try_lock() {
            rt.player_is_french.insert(event.player, is_fr);
            if let Some(player) = host.player(event.player)
                && rt.is_dynamic_view_enabled(event.player)
            {
                let dim_id = player_dim_id(&*host, player);
                apply_dynamic_view_distance(host, &rt, player, &dim_id);
            }
        }
    }

    pub(crate) fn hook_player_fish(&self, host: &mut dyn ServerHost, event: &mut PlayerFishEvent<'_>) -> Flow {
        let Some(player) = host.player(event.player) else {
            return Flow::Continue;
        };
        let dim_id = player_dim_id(&*host, player);
        if dim_id == DIM_HUB || dim_id == DIM_WILDS_TRANSIT {
            // P0-22: Block fishing-rod hooking/dragging players at Hub and Transit!
            event.cancelled = true;
            return Flow::Cancel;
        }
        if dim_id == DIM_ISLANDS
            && let Some(level) = host.level(DIM_ISLANDS)
            && let Some(ppos) = EntityRef::from(player).position(&*host)
        {
            let bp = [
                ppos[0].floor() as i32,
                ppos[1].floor() as i32,
                ppos[2].floor() as i32,
            ];
            if let Ok(rt) = self.runtime.try_lock()
                && self.can_edit_pos_with_rt(&*host, level, &rt, player, bp).is_err()
            {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_mob_effect_applicable(
        &self,
        host: &mut dyn ServerHost,
        event: &mut MobEffectApplicableEvent,
    ) -> Option<EffectApplicable> {
        // P0-22: Deny harmful mob effects (splash/lingering potions, tipped arrows, etc.)
        // on players inside Hub, Transit, and Map Îles sanctuaries!
        if event.effect.category(&*host) != Some(EffectCategory::Harmful) {
            return None;
        }
        let Ok(rt) = self.runtime.try_lock() else {
            return None;
        };
        let &player_uuid = rt.player_entity_ids.get(&event.entity.id())?;
        let dim_id = rt
            .player_dims
            .get(&player_uuid)
            .map(String::as_str)
            .unwrap_or(DIM_ISLANDS);
        if matches!(dim_id, DIM_HUB | DIM_WILDS_TRANSIT | DIM_ISLANDS) {
            return Some(EffectApplicable::Deny);
        }
        None
    }

    pub(crate) fn hook_chat_recipient(&self, _host: &mut dyn ServerHost, event: &mut ChatRecipientEvent<'_>) -> Flow {
        // P0-26: Honor persistent `/ignore` across public chat, `/say`, and `/me` too!
        if event.sender != event.recipient
            && let Ok(rt) = self.runtime.try_lock()
            && rt.social.is_ignoring(event.recipient, event.sender)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_player_login_profile(&self, event: &mut mod_api::PlayerLoginProfileEvent<'_>) {
        self.staff.on_login_profile(event.player, event.properties);
    }

    /// The name in chat lines, join, leave and death messages, clickable for `/profile <name>`
    /// (Shift+click `@<name> `) and painted in the colour its player picked.
    pub(crate) fn hook_player_name_format(
        &self,
        _: &dyn mod_api::LoopContext,
        event: &mut mod_api::PlayerNameFormatEvent<'_>,
    ) {
        let uname = event.username.plain();
        chat_text::apply_player_profile_click(&uname, event.displayname);
        chat_text::restyle_display_name(&uname, event.displayname);
    }

    pub(crate) fn hook_server_chat(&self, host: &mut dyn ServerHost, event: &mut mod_api::ServerChatEvent<'_>) -> Flow {
        let host_perm = host
            .player(event.player)
            .and_then(|p| p.permission_level(&*host))
            .unwrap_or(0);
        let role = self.staff.effective_role(event.player, host_perm);
        let now = world_db::unix_now();
        // Moderation reads the words the chat will show, without their colour codes.
        let said = chat_text::strip_codes(event.raw_text);
        if said.trim().is_empty() {
            event.cancelled = true;
            return Flow::Cancel;
        }
        let decision = {
            let Ok(mut g) = self.staff.inner.lock() else {
                return Flow::Continue;
            };
            let muted = g.muted_until.get(&event.player).copied();
            let slowmode = g.runtime_config.chat_slowmode_secs;
            g.chat_mod.evaluate_message(
                event.player,
                event.username,
                role,
                muted,
                slowmode,
                &said,
                now,
            )
        };
        if let crate::chat_mod::ChatDecision::Block { reason, .. } = decision {
            event.replies.push(Text::literal(reason));
            event.cancelled = true;
            return Flow::Cancel;
        }
        let visible_online: Vec<(PlayerRef, String)> = host
            .players()
            .server_players()
            .into_iter()
            .filter_map(|p| {
                if !role.is_staff() && self.staff.is_vanished(p.uuid()) {
                    return None;
                }
                let pname = p.name(&*host)?;
                Some((p, pname))
            })
            .collect();
        let online_names: Vec<String> = visible_online.iter().map(|(_, n)| n.clone()).collect();
        let color = chat_text::look_of(event.username).text;
        let (styled, mentioned) = chat_text::style_player_message_with_mentions(
            event.raw_text,
            color,
            role.is_staff(),
            &online_names,
        );
        if let Some(text) = styled {
            *event.message = text;
        }
        if !mentioned.is_empty() {
            let rt_opt = self.runtime.try_lock().ok();
            for mname in &mentioned {
                if let Some((tp, _)) = visible_online
                    .iter()
                    .find(|(p, n)| p.uuid() != event.player && n.eq_ignore_ascii_case(mname))
                {
                    let ignored = rt_opt
                        .as_ref()
                        .is_some_and(|rt| rt.social.is_ignoring(tp.uuid(), event.player));
                    if !ignored {
                        let _ = tp.play_sound(
                            host,
                            "minecraft:entity.experience_orb.pickup",
                            SoundSource::Players,
                            0.35,
                            1.4,
                        );
                    }
                }
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_item_toss(&self, _host: &mut dyn ServerHost, event: &mut mod_api::ItemTossEvent) -> Flow {
        if self.staff.is_quarantined_staff(event.player) {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

}
