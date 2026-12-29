//! `Baf2Engine` block break, placement and right-click interaction hooks.

use super::*;

impl Baf2Engine {
    pub(crate) fn hook_break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        let pos = event.pos;
        let block_id = event.state.block().id(&*host);
        let Some(player) = host.players().acting_player() else {
            return Flow::Continue;
        };
        let Some(level) = EntityRef::from(player)
            .level(&*host)
            .or_else(|| host.level(DIM_ISLANDS))
        else {
            return Flow::Continue;
        };
        let uuid = player.uuid();
        let dim_id = level_dim_id(&*host, level);
        let crouching = player.is_secondary_use_active(&*host).unwrap_or(false);
        let held_id = held_main_hand(&*host, player)
            .map(|(id, _)| id)
            .unwrap_or_default();
        // 0a. Nothing is ever broken in the Wild (docs/WORLDS.md, D-10): a finished dig harvests
        // the block when it is a resource, and the block stays for everyone.
        if is_wilds_dimension(&dim_id) {
            let harvested = {
                let mut rt = self.runtime.lock().unwrap();
                if block_id == "baf2:drop_pad" {
                    set_toast(&mut rt, uuid, "Le Portail des Wilds est protégé.");
                    push_hud_sync(host, level, &mut rt, player);
                    false
                } else {
                    harvest_wilds_dig(host, level, &mut rt, player, pos, &block_id, &held_id, crouching)
                }
            };
            if harvested {
                gear::wear_tool(host, player, event.state);
            }
            event.cancelled = true;
            return Flow::Cancel;
        }
        // 0b. Strict Multiplayer Anti-Grief Protection (Hub + Transit + Visitors read-only + 192x192 flush cells)
        if !self.enforce_edit_permission(host, level, player, pos) {
            event.cancelled = true;
            return Flow::Cancel;
        }

        // Mark StaffInspection dirty when an Admin edits with Edit Override on an inspected island
        if dim_id == DIM_ISLANDS {
            let mut rt = self.runtime.lock().unwrap();
            if let Some((isl_id, _)) = rt.slots.island_at_world_pos(pos)
                && rt.slots.is_slot_inspecting(isl_id)
            {
                let isl_owned = isl_id.to_owned();
                rt.slots.mark_inspection_dirty(&isl_owned);
            }
        }

        // 1. Protect Homestead Core & its dedicated monument blocks on survival islands (Admin Lab allows breaking test cores)
        if horizon_baf2_proto::is_core_monument_block(&block_id)
            && dim_id != horizon_baf2_proto::DIM_ADMIN_LAB
        {
            let mut rt = self.runtime.lock().unwrap();
            set_toast(&mut rt, uuid, "Le monument du Cœur d'Île est indestructible.");
            push_hud_sync(host, level, &mut rt, player);
            return Flow::Cancel;
        }

        // 2. Infinite Deposit Mining vs Crouch-Mine for Deposit Seed (forbidden in The Wilds `P0-19`!)
        if let Some(raw_ore) = recipes::deposit_to_raw_ore(&block_id) {
            if crouching && !is_wilds_dimension(&dim_id) {
                if let Some(seed) = recipes::deposit_to_seed(&block_id) {
                    give_item(host, player, seed, 1);
                }
                if let Some(air) = host.block_state_id("minecraft:air") {
                    let _ = level.set_block(
                        host,
                        pos,
                        air,
                        BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                    );
                }
            } else {
                if crouching && is_wilds_dimension(&dim_id) {
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(
                        &mut rt,
                        uuid,
                        "Les gisements des Wilds ne peuvent pas être déracinés en graine.",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                }
                let bonus = if held_id == "baf2:nova_multitool" {
                    4
                } else if held_id == "baf2:starbore_drill" {
                    3
                } else if held_id == "baf2:vein_breaker" || held_id == "baf2:iron_hammer" {
                    2
                } else {
                    1
                };
                give_item(host, player, raw_ore, bonus);
            }
            gear::wear_tool(host, player, event.state);
            return Flow::Cancel;
        }

        // 3. Special Wilds blocks
        match block_id.as_str() {
            "baf2:dusk_moss_stone" => {
                give_item(host, player, "baf2:dusk_moss", 2);
            }
            "baf2:isotope_comet_block" => {
                give_item(host, player, "baf2:isotope_shard", 2);
                give_item(host, player, "baf2:comet_shard", 1);
            }
            "baf2:voltite_ore" => {
                give_item(host, player, "baf2:raw_voltite", 2);
                if self.runtime.lock().unwrap().tick.is_multiple_of(5) {
                    give_item(host, player, "baf2:deposit_seed_voltite", 1);
                }
            }
            "baf2:uranium_ore" => {
                give_item(host, player, "baf2:raw_uranium", 2);
                if self.runtime.lock().unwrap().tick.is_multiple_of(5) {
                    give_item(host, player, "baf2:deposit_seed_uranium", 1);
                }
            }
            "baf2:comet_ore" => {
                give_item(host, player, "baf2:comet_shard", 2);
            }
            _ => {}
        }

        // 3b. A tree log: its leaves fall once it is gone, and the tree's last log replants it.
        if trees::is_tree_log(&block_id) {
            let mut rt = self.runtime.lock().unwrap();
            let tick = rt.tick;
            trees::on_log_broken(&mut rt.trees, &*host, level, &dim_id, pos, tick);
        }

        // 4. Clean up belts, holograms, silos & machine slots on break
        if block_id.starts_with("baf2:") {
            let mut rt = self.runtime.lock().unwrap();
            if block_id == "baf2:isotope_comet_heart" {
                record_quest_event_by(&mut rt, player, QuestEvent::CometHeartBroken);
            }
            rt.machines.remove(&pos);
            rt.slot_stats_tick = 0;
            if reactor::is_nuclear_block(&block_id) {
                rt.reactor_detect_cache.clear();
            }
            rt.holograms.remove(host, pos);
            rt.machine_anim.remove(host, pos);
            let recovered_belt = if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
                self.admin_lab.clear_lab_belt_tile(host, pos)
            } else {
                rt.belts.clear_tile(host, pos)
            };
            for rid in recovered_belt {
                give_item(host, player, &rid, 1);
            }
            if let Some(silo) = rt.persisted.silos.remove(&pos)
                && silo.count > 0
                && !silo.item.is_empty()
            {
                give_item(host, player, &silo.item, silo.count);
            }
            rt.live.draw_per_s.remove(&pos);
            rt.live.visuals.remove(&pos);
            rt.live.forge_deliveries.remove(&pos);
            rt.last_silo_visual.remove(&pos);
            rt.last_pipe_visual.remove(&pos);
            rt.last_tank_visual.remove(&pos);
            rt.persisted.fluid_tank_stored.remove(&pos);
            if let Some(m) = rt.persisted.machine_slots.remove(&pos) {
                if let Some(id) = m.input_item && m.input_count > 0 {
                    give_item(host, player, &id, m.input_count);
                }
                if let Some(id) = m.fuel_item && m.fuel_count > 0 {
                    give_item(host, player, &id, m.fuel_count);
                }
                if let Some(id) = m.output_item && m.output_count > 0 {
                    give_item(host, player, &id, m.output_count);
                }
            }
            let old_lvl = rt.persisted.coupler_levels.remove(&pos).unwrap_or(0);
            let was_elec = rt.persisted.electrified.remove(&pos);
            let refund_lvl = if old_lvl > 0 { old_lvl } else if was_elec { 1 } else { 0 };
            if refund_lvl > 0 {
                let c_item = match refund_lvl {
                    3 => "baf2:nova_coupler",
                    2 => "baf2:advanced_coupler",
                    _ => "baf2:power_coupler",
                };
                give_item(host, player, c_item, 1);
            }
            rt.persisted.sorting_filters.remove(&pos);
            rt.persisted.assembler_targets.remove(&pos);
            rt.persisted.splitter_modes.remove(&pos);
            rt.persisted.reactor_port_modes.remove(&pos);
            rt.persisted.reactor_plans.remove(&pos);
            rt.persisted.battery_plans.remove(&pos);
            refund_collider_contents(host, player, &mut rt, pos);
            rt.persisted.mob_farm_mobs.remove(&pos);
            rt.persisted.mob_farm_void.remove(&pos);
            rt.persisted.synth_plants.remove(&pos);
            close_block_viewers_at(host, &mut rt, pos);
            rt.dirty = true;
            if matches!(
                block_id.as_str(),
                "baf2:water_pump"
                    | "baf2:condenser"
                    | "baf2:fluid_pipe"
                    | "baf2:fluid_tank"
                    | "baf2:coolant_mixer"
                    | "baf2:centrifuge"
                    | "baf2:synthesizer"
                    | "baf2:reactor_port"
            ) {
                // Defer recompute to next tick AFTER Horizon removes the broken block from `level`!
                rt.dirty_fluid_recompute = true;
            }
            // Straighten neighboring L-corner belts if a feeding belt/machine was just broken!
            sync_belt_and_neighbors(host, level, pos, Some(pos));
        } else if recipes::is_chest_block(&block_id) {
            sync_belt_and_neighbors(host, level, pos, Some(pos));
        } else if block_id == "minecraft:water" {
            let mut rt = self.runtime.lock().unwrap();
            recompute_fluid_networks(host, level, &mut rt, 0.0);
        }

        // 5. Iron Hammer (3x3), Vein Breaker (BFS ore vein), Starbore Drill & Nova Multitool (3x3 + Vein)
        // Strictly clamped to the same `192×192` island slot, legal build Y, and non-protected blocks (`P0-16`).
        let origin_slot = SlotCoord::from_world_xz(pos[0], pos[2]);
        if matches!(
            held_id.as_str(),
            "baf2:iron_hammer"
                | "baf2:vein_breaker"
                | "baf2:starbore_drill"
                | "baf2:nova_multitool"
        ) && let Some(air) = host.block_state_id("minecraft:air")
        {
            if matches!(
                held_id.as_str(),
                "baf2:vein_breaker" | "baf2:starbore_drill" | "baf2:nova_multitool"
            ) {
                let mut q = VecDeque::new();
                let mut seen = HashSet::new();
                q.push_back(pos);
                seen.insert(pos);
                let mut mined = 0u32;
                while let Some(c) = q.pop_front() {
                    if mined >= 24 {
                        break;
                    }
                    for d in [
                        [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1],
                    ] {
                        let n = [c[0] + d[0], c[1] + d[1], c[2] + d[2]];
                        if !seen.insert(n) {
                            continue;
                        }
                        if dim_id == DIM_ISLANDS
                            && !border_guard::pos_within_slot_and_y(origin_slot, n)
                        {
                            continue;
                        }
                        if let Some(k) = level.block(&*host, n) {
                            let nid = k.id(&*host);
                            if !border_guard::is_protected_world_block(&nid)
                                && nid == block_id
                                && (nid.ends_with("_ore") || nid == "baf2:dusk_moss_stone")
                            {
                                let _ = level.set_block(
                                    host,
                                    n,
                                    air,
                                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                                );
                                let drop = match nid.as_str() {
                                    "baf2:voltite_ore" => "baf2:raw_voltite",
                                    "baf2:uranium_ore" => "baf2:raw_uranium",
                                    "baf2:comet_ore" => "baf2:comet_shard",
                                    "baf2:dusk_moss_stone" => "baf2:dusk_moss",
                                    "minecraft:iron_ore" => "minecraft:raw_iron",
                                    "minecraft:copper_ore" => "minecraft:raw_copper",
                                    "minecraft:gold_ore" => "minecraft:raw_gold",
                                    "minecraft:coal_ore" => "minecraft:coal",
                                    _ => &nid,
                                };
                                give_item(host, player, drop, 1);
                                mined += 1;
                                q.push_back(n);
                            }
                        }
                    }
                }
            }
            if matches!(
                held_id.as_str(),
                "baf2:iron_hammer" | "baf2:starbore_drill" | "baf2:nova_multitool"
            ) {
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        if dx == 0 && dz == 0 {
                            continue;
                        }
                        let n = [pos[0] + dx, pos[1], pos[2] + dz];
                        if dim_id == DIM_ISLANDS
                            && !border_guard::pos_within_slot_and_y(origin_slot, n)
                        {
                            continue;
                        }
                        if let Some(k) = level.block(&*host, n) {
                            let nid = k.id(&*host);
                            if !border_guard::is_protected_world_block(&nid)
                                && matches!(
                                    nid.as_str(),
                                    "minecraft:stone"
                                        | "minecraft:cobblestone"
                                        | "minecraft:deepslate"
                                        | "minecraft:sandstone"
                                        | "minecraft:andesite"
                                )
                            {
                                let _ = level.set_block(
                                    host,
                                    n,
                                    air,
                                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                                );
                                give_item(host, player, "minecraft:cobblestone", 1);
                            }
                        }
                    }
                }
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_entity_place(&self, host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
        let block_id = event.state.block().id(&*host);
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let acting_player = host.players().acting_player();
        let Some(level) = acting_player
            .and_then(|p| EntityRef::from(p).level(&*host))
            .or_else(|| host.level(DIM_ISLANDS))
        else {
            return Flow::Continue;
        };
        let dim_id = level_dim_id(&*host, level);
        // Strict Multiplayer Anti-Grief Protection before any block placement
        if let Some(p) = acting_player
            && !self.enforce_edit_permission(host, level, p, pos)
        {
            return Flow::Cancel;
        }
        // Nothing is placed in the Wild, by anyone or anything (docs/WORLDS.md, D-10). A player
        // was refused just above, with the reason on screen.
        if is_wilds_dimension(&dim_id) {
            return Flow::Cancel;
        }
        // Admin Lab (`DIM_ADMIN_LAB`): allow full BAF2 machine/belt/silo/bench placement & orientation
        // without enforcing survival 192×192 slot borders, machine caps, or survival achievements!
        if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
            if block_id.starts_with("baf2:") {
                let mut rt = self.runtime.lock().unwrap();
                rt.pending_placed_blocks.push((
                    dim_id,
                    pos,
                    block_id,
                    is_forward_placed_logistics(&event.state.block().id(&*host)),
                ));
            }
            return Flow::Continue;
        }
        if dim_id != DIM_ISLANDS {
            return Flow::Continue;
        }
        {
            let mut rt = self.runtime.lock().unwrap();
            if let Some((isl_id, _)) = rt.slots.island_at_world_pos(pos)
                && rt.slots.is_slot_inspecting(isl_id)
            {
                let isl_owned = isl_id.to_owned();
                rt.slots.mark_inspection_dirty(&isl_owned);
            }
        }
        // P0-16: Prevent multi-block beds/doors and directional hoppers/dispensers/pistons from
        // extending or pointing across the `192×192` slot cell border or above `Y = 255`.
        let bs = host.block_states();
        let placed_facing = event
            .state
            .property(&bs, "facing")
            .ok()
            .flatten()
            .map(str::to_owned);
        if border_guard::placement_crosses_slot_or_height(
            &block_id,
            pos,
            placed_facing.as_deref(),
        ) {
            if let Some(p) = acting_player {
                let mut rt = self.runtime.lock().unwrap();
                set_toast(
                    &mut rt,
                    p.uuid(),
                    "Ce bloc ne peut pas dépasser la bordure ou la hauteur max de ton île.",
                );
                push_hud_sync(host, level, &mut rt, p);
            }
            return Flow::Cancel;
        }
        // Pouring a minecraft:water bucket beside an existing Water Pump immediately fills the pipes blue!
        if block_id == "minecraft:water" {
            let mut rt = self.runtime.lock().unwrap();
            recompute_fluid_networks(host, level, &mut rt, 0.0);
            return Flow::Continue;
        }
        // A sapling planted on an island grows on the island's clock (`trees.rs`).
        if trees::is_sapling(&block_id) {
            let mut rt = self.runtime.lock().unwrap();
            let tick = rt.tick;
            rt.trees.track_sapling(pos, tick);
            return Flow::Continue;
        }
        if !block_id.starts_with("baf2:") {
            return Flow::Continue;
        }
        let mut rt = self.runtime.lock().unwrap();
        // P0-19: Enforce per-tier `max_belts`, `max_storage`, and `max_machines` caps on `DIM_ISLANDS`!
        if let Some(cap_kind) = security::block_cap_kind(&block_id)
            && !(self.allow_sandbox && acting_player.is_some_and(|p| is_player_on_sandbox(&rt, p.uuid())))
        {
            let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
            let tier = rt.slot_progress(slot).core_tier.max(1);
            let spec = current_tier_spec(tier);
            let (cur_machines, cur_belts) = count_machines_and_belts_for_slot(&rt, slot);
            let cur_storage = count_storage_for_slot(&rt, slot);
            let over_cap = match cap_kind {
                security::IslandBlockCapKind::Belt if cur_belts >= spec.max_belts as u32 => Some(format!(
                    "Limite de convoyeurs atteinte ({cur_belts}/{}) — améliore le Cœur d'Île !",
                    spec.max_belts
                )),
                security::IslandBlockCapKind::Storage if cur_storage >= spec.max_storage as u32 => Some(format!(
                    "Limite de stockage/logistique atteinte ({cur_storage}/{}) — améliore le Cœur d'Île !",
                    spec.max_storage
                )),
                security::IslandBlockCapKind::Machine if cur_machines >= spec.max_machines as u32 => Some(format!(
                    "Limite de machines atteinte ({cur_machines}/{}) — améliore le Cœur d'Île !",
                    spec.max_machines
                )),
                _ => None,
            };
            if let Some(msg) = over_cap {
                if let Some(p) = acting_player {
                    set_toast(&mut rt, p.uuid(), msg);
                    push_hud_sync(host, level, &mut rt, p);
                }
                return Flow::Cancel;
            }
        }
        // Queue post-placement finalization for exact-same-tick `ServerTickEnd` (AFTER Horizon writes `event.state`!):
        // Registers in `rt.machines` ONLY once the block is genuinely committed (prevents phantom pipe respawns!),
        // and handles 180-deg forward flip for belts/loaders, exhaustive L-corner joining, BlockEntities, fluids & silos!
        rt.pending_placed_blocks.push((
            DIM_ISLANDS.to_owned(),
            pos,
            block_id.clone(),
            is_forward_placed_logistics(&block_id),
        ));
        // Modded BAF2 placement achievements (`ADR-0012`)
        if let Some(p) = acting_player {
            if block_id == "baf2:conveyor_belt" || block_id == "baf2:express_belt" {
                grant_modded_achievement(host, level, &mut rt, p, "baf2:first_belt");
            } else if matches!(block_id.as_str(), "baf2:generator" | "baf2:solar_panel" | "baf2:cable" | "baf2:power_coupler") {
                grant_modded_achievement(host, level, &mut rt, p, "baf2:first_power");
            } else if block_id == "baf2:collider" {
                grant_modded_achievement(host, level, &mut rt, p, "baf2:build_collider");
            } else if block_id == "baf2:charge_vault" || block_id == "baf2:battery_core" {
                grant_modded_achievement(host, level, &mut rt, p, "baf2:build_battery");
            } else if is_tracked_machine(&block_id) {
                grant_modded_achievement(host, level, &mut rt, p, "baf2:first_machine");
            }
        }
        // Interactive 6-step block-by-block Nuclear Construction Tutorial!
        if reactor::is_nuclear_block(&block_id)
            && let Some(p) = acting_player {
                let uuid = p.uuid();
                if !rt.persisted.tutorial_dismissed.contains(&uuid) {
                    let first_trigger = !rt.reactor_tutorial_anchor.contains_key(&uuid);
                    rt.reactor_tutorial_anchor.insert(uuid, pos);
                    let det_opt = {
                        let reader = reactor::WorldBlockReader {
                            host: &*host,
                            level,
                            port_modes: &rt.persisted.reactor_port_modes,
                        };
                        reactor::detect_multiblock(&reader, pos)
                    };
                    if let Some(det) = det_opt {
                        if det.valid {
                            grant_modded_achievement(host, level, &mut rt, p, "baf2:build_reactor");
                            set_toast(
                                &mut rt,
                                uuid,
                                format!(
                                    "Reacteur {}x{}x{} complet ! Clic droit sur le chassis pour demarrer !",
                                    det.dims[0], det.dims[1], det.dims[2]
                                ),
                            );
                            // Light: the quest this completes plays "mission accomplished" a second later.
                            play_quest_cue(host, level, &mut rt, p, "baf2:quest_side_complete");
                        } else if first_trigger {
                            set_toast(
                                &mut rt,
                                uuid,
                                "Tutoriel Centrale Nucleaire active (Etape 1/6) !",
                            );
                            play_oneshot(host, level, &mut rt, p, "baf2:craft_chime", 0.72, 1.05);
                        }
                    }
                }
            }
        if let Some(p) = acting_player {
            push_hud_sync(host, level, &mut rt, p);
        }
        Flow::Continue
    }

    pub(crate) fn hook_right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let Some(player) = host.player(event.click.player) else {
            return Flow::Continue;
        };
        let Some(level) = EntityRef::from(player)
            .level(&*host)
            .or_else(|| host.level(DIM_ISLANDS))
        else {
            return Flow::Continue;
        };
        let pos = event.click.pos;
        let Some(block_key) = level.block(&*host, pos) else {
            return Flow::Continue;
        };
        let block_id = block_key.id(&*host);
        let dim_id = level_dim_id(&*host, level);
        // P0-12 & P0-13: Check edit permission BEFORE `Hand::Off` early return so off-hand clicks can
        // NEVER open containers/machines or place blocks/fluids on Hub or visited islands!
        // `is_hub_public_ui_block` is strictly scoped to `DIM_HUB` (plus Wilds return Drop Pad).
        let is_public_ui_only = security::is_hub_public_ui_block(&dim_id, &block_id)
            || (is_wilds_dimension(&dim_id) && block_id == "baf2:drop_pad");
        let held_id = event
            .click
            .stack
            .map(|s| s.item().id(&*host))
            .unwrap_or_default();
        // In the Wild a click never changes a block (docs/WORLDS.md, D-10), with either hand: the
        // block's own use and the item's use on it are skipped. `Pass` still lets the item be used by itself
        // (eating, a beacon, the Arc Caster); a bucket would pour, so it ends the click. This comes
        // before the edit check: nobody edits the Wild, so that check would end every click there
        // with a refusal on screen.
        if !is_public_ui_only && is_wilds_dimension(&dim_id) {
            // What a click does in the Wild, whatever the player holds: a chest opens its
            // window, a tablet speaks, a lever opens its gate.
            let uuid = event.click.player;
            let chest_rank = horizon_baf2_proto::wilds_chest_rank(&block_id);
            let handled = event.click.hand == Hand::Main
                && (chest_rank.is_some() || block_id == horizon_baf2_proto::WILDS_TABLET_BLOCK || block_id == "minecraft:lever");
            let mut window = None;
            if handled {
                let mut rt = self.runtime.lock().unwrap();
                let fresh = rt.last_click_tick.get(&uuid) != Some(&rt.tick);
                let tick = rt.tick;
                rt.last_click_tick.insert(uuid, tick);
                if fresh {
                    if let Some(rank) = chest_rank {
                        window = wilds_chest_window(host, level, &mut rt, player, pos, rank).map(|(biome, stacks)| (rank, biome, stacks));
                    } else if block_id == "minecraft:lever" {
                        wilds_pull_lever(host, level, &mut rt, player, pos);
                    } else {
                        let seed = rt.wilds_seed();
                        let plan = wilds_plan::Plan::get(seed);
                        let (text, target) = wilds_places::tablet_hint(&plan, pos);
                        let pill_target = target.map(|(site_id, kind, tpos)| {
                            if kind.is_wonder() {
                                let entry = rt
                                    .player_wilds_wonders_seen
                                    .entry(uuid)
                                    .or_insert_with(|| (seed, HashSet::new()));
                                if entry.0 != seed {
                                    entry.0 = seed;
                                    entry.1.clear();
                                }
                                entry.1.insert(site_id);
                            }
                            (kind.short(), tpos, kind.is_wonder())
                        });
                        let _ = player.tell(host, chat_text::wilds_tablet_line(&text, pill_target));
                        play_oneshot(host, level, &mut rt, player, "minecraft:block.amethyst_block.chime", 0.6, 0.8);
                    }
                    push_hud_sync(host, level, &mut rt, player);
                }
            }
            // The window opens once the runtime is free: opening a menu closes the one before,
            // and that tells this mod.
            if let Some((rank, biome, stacks)) = window
                && let Ok(Some(id)) =
                    host.open_menu(uuid, 3, Text::literal(wilds_expedition::chest_name(rank)), stacks, MenuReplace::CloseFirst)
            {
                self.runtime
                    .lock()
                    .unwrap()
                    .wilds_open_chests
                    .insert(uuid, wilds_places::OpenChest { window: id, pos, rank, biome });
            }
            // A block in hand would have been placed: say why it is not.
            if !handled && host.block_state_id(&held_id).is_some() {
                let mut rt = self.runtime.lock().unwrap();
                set_toast(&mut rt, player.uuid(), multiplayer::WILDS_NO_EDIT_REASON);
                push_hud_sync(host, level, &mut rt, player);
            }
            *event.cancellation_result = if held_id.ends_with("bucket") {
                InteractionResult::Fail
            } else {
                InteractionResult::Pass
            };
            event.cancelled = true;
            return Flow::Cancel;
        }
        if !is_public_ui_only && !self.enforce_edit_permission(host, level, player, pos) {
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Fail;
            event.cancelled = true;
            return Flow::Cancel;
        }
        if event.click.hand != Hand::Main {
            // Never let off-hand clicks trigger public Hub blocks either (UI opens on Main hand only)
            if is_public_ui_only {
                *event.use_block = TriState::False;
                *event.use_item = TriState::False;
                *event.cancellation_result = InteractionResult::Fail;
                event.cancelled = true;
                return Flow::Cancel;
            }
            return Flow::Continue;
        }
        // P0-13: On Hub public blocks (or Wilds return Drop Pad), ONLY open the read-only UI — NEVER
        // allow Deposit Seed planting, Wrench crouch-pickup, rotation, or in-place upgrades!
        if is_public_ui_only {
            let mut rt = self.runtime.lock().unwrap();
            if rt.last_click_tick.get(&event.click.player) != Some(&rt.tick) {
                let cur_tick = rt.tick;
                rt.last_click_tick.insert(event.click.player, cur_tick);
                open_block_ui(host, level, &mut rt, player, pos, &block_id);
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // 0. DEPOSIT SEED PLANTING (on own `DIM_ISLANDS` slot or `DIM_ADMIN_LAB`, never overwriting machines/Core `P0-13`!)
        // A direct click on a Recycler goes through its native input handler below.
        // Sneaking preserves intentional placement on top, including the spacing checks.
        if let Some(deposit_block) = recipes::seed_to_deposit(&held_id)
            && (block_id != "baf2:recycler" || player.is_secondary_use_active(&*host).unwrap_or(false))
        {
            if dim_id != DIM_ISLANDS && dim_id != horizon_baf2_proto::DIM_ADMIN_LAB {
                let mut rt = self.runtime.lock().unwrap();
                set_toast(&mut rt, event.click.player, "Plante tes graines de gisement sur ton île !");
                push_hud_sync(host, level, &mut rt, player);
                *event.use_block = TriState::False;
                *event.use_item = TriState::False;
                *event.cancellation_result = InteractionResult::Fail;
                return Flow::Cancel;
            }
            let replaceable_floor = matches!(
                block_id.as_str(),
                "minecraft:grass_block"
                    | "minecraft:dirt"
                    | "minecraft:smooth_stone"
                    | "minecraft:stone"
                    | "minecraft:cobblestone"
                    | "minecraft:polished_andesite"
                    | "minecraft:polished_deepslate"
                    | "minecraft:quartz_block"
                    | "minecraft:mossy_cobblestone"
            );
            let target_pos = if replaceable_floor {
                pos
            } else {
                [pos[0], pos[1] + 1, pos[2]]
            };
            if !self.enforce_edit_permission(host, level, player, target_pos) {
                *event.use_block = TriState::False;
                *event.use_item = TriState::False;
                *event.cancellation_result = InteractionResult::Fail;
                return Flow::Cancel;
            }
            let target_bid = level
                .block(&*host, target_pos)
                .map(|k| k.id(&*host))
                .unwrap_or_default();
            let target_ok = if target_pos == pos {
                replaceable_floor && !border_guard::is_protected_world_block(&target_bid)
            } else {
                matches!(
                    target_bid.as_str(),
                    "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                )
            };
            let mut rt = self.runtime.lock().unwrap();
            if rt.last_click_tick.get(&event.click.player) == Some(&rt.tick) {
                return Flow::Cancel;
            }
            let cur_tick = rt.tick;
            rt.last_click_tick.insert(event.click.player, cur_tick);
            if !target_ok {
                set_toast(
                    &mut rt,
                    event.click.player,
                    "Impossible de planter ici : cible occupée ou protégée !",
                );
                push_hud_sync(host, level, &mut rt, player);
                *event.use_block = TriState::False;
                *event.use_item = TriState::False;
                *event.cancellation_result = InteractionResult::Fail;
                return Flow::Cancel;
            }

            // Check >= 3 block spacing from other deposits
            let mut too_close = false;
            for dx in -2i32..=2 {
                for dz in -2i32..=2 {
                    for dy in -1i32..=1 {
                        if dx == 0 && dy == 0 && dz == 0 {
                            continue;
                        }
                        if level
                            .block(&*host, [target_pos[0] + dx, target_pos[1] + dy, target_pos[2] + dz])
                            .is_some_and(|k| recipes::is_deposit_block(&k.id(&*host)))
                        {
                            too_close = true;
                        }
                    }
                }
            }
            if too_close {
                set_toast(
                    &mut rt,
                    event.click.player,
                    "Trop proche d'un autre gisement (3 blocs minimum) !",
                );
            } else if let Some(st) = host.block_state_id(deposit_block) {
                let _ = level.set_block(
                    host,
                    target_pos,
                    st,
                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                );
                consume_one_from_selected_slot(host, player);
                play_oneshot(host, level, &mut rt, player, "baf2:island_expand", 0.78, 1.12);
                spawn_particle(
                    host,
                    level,
                    |pal| pal.happy_villager,
                    [
                        target_pos[0] as f64 + 0.5,
                        target_pos[1] as f64 + 1.1,
                        target_pos[2] as f64 + 0.5,
                    ],
                    [0.4, 0.3, 0.4],
                    0.05,
                    12,
                );
                set_toast(
                    &mut rt,
                    event.click.player,
                    format!("Gisement plante : {} !", short_name(deposit_block)),
                );
                if dim_id == DIM_ISLANDS {
                    record_quest_event_by(&mut rt, player, QuestEvent::DepositSeedPlanted);
                    if held_id == "baf2:deposit_seed_voltite" {
                        record_quest_event_by(&mut rt, player, QuestEvent::VoltiteSeedPlanted);
                    }
                }
            }
            push_hud_sync(host, level, &mut rt, player);
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // Decorations use the ordinary placement/break path, after the island permission check.
        if block_id.starts_with("baf2:workshop_")
            || (!block_id.starts_with("baf2:") && block_id != "minecraft:crafting_table")
        {
            return Flow::Continue;
        }

        {
            let mut rt = self.runtime.lock().unwrap();
            if rt.last_click_tick.get(&event.click.player) == Some(&rt.tick) {
                *event.use_block = TriState::False;
                *event.use_item = TriState::False;
                *event.cancellation_result = InteractionResult::Success;
                return Flow::Cancel;
            }
            let cur_tick = rt.tick;
            rt.last_click_tick.insert(event.click.player, cur_tick);
        }

        // DIRECT CRAFTING TABLE: bypass traditional 3x3 grid + green book -> open clean ModScreen Hand Crafting Bench!
        if block_id == "minecraft:crafting_table" {
            let mut rt = self.runtime.lock().unwrap();
            open_block_ui(host, level, &mut rt, player, pos, &block_id);
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        let crouching = player.is_secondary_use_active(&*host).unwrap_or(false);

        if crouching
            && !held_id.is_empty()
            && held_id != "baf2:wrench"
            && held_id != "baf2:nova_wrench"
            && recipes::coupler_spec_for_item(&held_id).is_none()
        {
            return Flow::Continue;
        }

        // 1. WRENCH / NOVA WRENCH:
        if held_id == "baf2:wrench" || held_id == "baf2:nova_wrench" {
            let mut rt = self.runtime.lock().unwrap();
            if block_id == "baf2:reactor_port" {
                if crouching {
                    let cur_facing = level
                        .block_property(&*host, pos, "facing")
                        .unwrap_or_else(|| "north".to_owned());
                    let next = next_facing(&cur_facing);
                    let mode = rt.persisted.reactor_port_modes.get(&pos).copied().unwrap_or(0) % 4;
                    reactor::apply_port_visual_state(host, level, pos, next, mode);
                    play_oneshot(host, level, &mut rt, player, "baf2:wrench_click", 0.75, 1.05);
                    set_toast(&mut rt, event.click.player, format!("Reactor Port -> {next}"));
                    push_hud_sync(host, level, &mut rt, player);
                } else {
                    self.handle_ui_action(
                        host,
                        level,
                        &mut rt,
                        event.click.player,
                        UiAction::CycleReactorPortMode { pos },
                    );
                }
            } else if crouching
                && !horizon_baf2_proto::is_core_monument_block(&block_id)
                && !recipes::is_deposit_block(&block_id)
                && !reactor::is_shell_block(&block_id)
            {
                if let Some(air) = host.block_state_id("minecraft:air") {
                    // Debit every native slot and credit the player before removing the
                    // block. World writes are not journaled, so removal must be last.
                    let removed = host.transaction(|host, _| {
                        if let Some(lay) = native_slots::slot_layout(&block_id) {
                            native_slots::refund_slots(host, level, player, pos, 0..lay.total)?;
                        }
                        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
                        level.set_block(host, pos, air, flags).map_err(|_| ())?.then_some(()).ok_or(())
                    });
                    if removed.is_err() {
                        *event.use_block = TriState::False;
                        *event.use_item = TriState::False;
                        *event.cancellation_result = InteractionResult::Success;
                        return Flow::Cancel;
                    }
                    rt.machines.remove(&pos);
                    rt.slot_stats_tick = 0;
                    if reactor::is_nuclear_block(&block_id) {
                        rt.reactor_detect_cache.clear();
                    }
                    rt.holograms.remove(host, pos);
                    rt.machine_anim.remove(host, pos);
                    rt.last_pipe_visual.remove(&pos);
                    rt.last_tank_visual.remove(&pos);
                    rt.live.draw_per_s.remove(&pos);
                    rt.live.visuals.remove(&pos);
                    rt.live.forge_deliveries.remove(&pos);
                    rt.last_silo_visual.remove(&pos);
                    rt.persisted.fluid_tank_stored.remove(&pos);
                    let recovered_belt = if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
                        self.admin_lab.clear_lab_belt_tile(host, pos)
                    } else {
                        rt.belts.clear_tile(host, pos)
                    };
                    for rid in recovered_belt {
                        give_item(host, player, &rid, 1);
                    }
                    if let Some(silo) = rt.persisted.silos.remove(&pos)
                        && silo.count > 0
                        && !silo.item.is_empty()
                    {
                        give_item(host, player, &silo.item, silo.count);
                    }
                    if let Some(m) = rt.persisted.machine_slots.remove(&pos) {
                        if let Some(id) = m.input_item && m.input_count > 0 {
                            give_item(host, player, &id, m.input_count);
                        }
                        if let Some(id) = m.fuel_item && m.fuel_count > 0 {
                            give_item(host, player, &id, m.fuel_count);
                        }
                        if let Some(id) = m.output_item && m.output_count > 0 {
                            give_item(host, player, &id, m.output_count);
                        }
                    }
                    let old_lvl = rt.persisted.coupler_levels.remove(&pos).unwrap_or(0);
                    let was_elec = rt.persisted.electrified.remove(&pos);
                    let refund_lvl = if old_lvl > 0 { old_lvl } else if was_elec { 1 } else { 0 };
                    if refund_lvl > 0 {
                        let c_item = match refund_lvl {
                            3 => "baf2:nova_coupler",
                            2 => "baf2:advanced_coupler",
                            _ => "baf2:power_coupler",
                        };
                        give_item(host, player, c_item, 1);
                    }
                    rt.persisted.sorting_filters.remove(&pos);
                    rt.persisted.assembler_targets.remove(&pos);
                    rt.persisted.splitter_modes.remove(&pos);
                    rt.persisted.reactor_plans.remove(&pos);
                    rt.persisted.battery_plans.remove(&pos);
                    refund_collider_contents(host, player, &mut rt, pos);
                    rt.persisted.mob_farm_mobs.remove(&pos);
                    rt.persisted.mob_farm_void.remove(&pos);
                    rt.persisted.synth_plants.remove(&pos);
                    close_block_viewers_at(host, &mut rt, pos);
                    give_item(host, player, &block_id, 1);
                    rt.dirty = true;
                    if matches!(
                        block_id.as_str(),
                        "baf2:water_pump"
                            | "baf2:condenser"
                            | "baf2:fluid_pipe"
                            | "baf2:fluid_tank"
                            | "baf2:coolant_mixer"
                            | "baf2:centrifuge"
                            | "baf2:synthesizer"
                            | "baf2:reactor_port"
                    ) {
                        recompute_fluid_networks(host, level, &mut rt, 0.0);
                    }
                    play_oneshot(host, level, &mut rt, player, "baf2:wrench_click", 0.78, 0.92);
                    set_toast(
                        &mut rt,
                        event.click.player,
                        format!("Recupere : {}", short_name(&block_id)),
                    );
                    push_hud_sync(host, level, &mut rt, player);
                }
            } else {
                self.handle_ui_action(
                    host,
                    level,
                    &mut rt,
                    event.click.player,
                    UiAction::RotateBlock { pos },
                );
                if dim_id == DIM_ISLANDS
                    && (block_id == "baf2:coolant_mixer" || block_id == "baf2:water_pump")
                {
                    recompute_fluid_networks(host, level, &mut rt, 0.0);
                }
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // 2. POWER / ADVANCED / NOVA COUPLER: install exact coupler level (Lv1 2x, Lv2 4x, Lv3 8x)!
        if let Some((new_lvl, speed_mult, _)) = recipes::coupler_spec_for_item(&held_id)
            && recipes::is_electrifiable_machine(&block_id)
        {
            let mut rt = self.runtime.lock().unwrap();
            if machine_ops::coupler_level_at(&rt, pos) != new_lvl {
                if consume_one_from_selected_slot(host, player) {
                    fit_coupler(host, level, &mut rt, player, pos, &block_id, &held_id);
                }
            } else {
                set_toast(
                    &mut rt,
                    event.click.player,
                    format!("Deja equipe: {} ({speed_mult}x).", short_name(&held_id)),
                );
            }
            push_hud_sync(host, level, &mut rt, player);
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // 3. IN-PLACE LOGISTICS UPGRADES (Belt -> Fast/Express Belt, Loader -> Fast/Express Loader, Silo -> Dense Silo)!
        let in_place_upgrade: Option<(&str, &str)> = match (held_id.as_str(), block_id.as_str()) {
            ("baf2:fast_belt", "baf2:conveyor_belt") => Some(("baf2:fast_belt", "Fast Belt (2x)")),
            ("baf2:express_belt", "baf2:conveyor_belt" | "baf2:fast_belt") => {
                Some(("baf2:express_belt", "Express Belt (3x)"))
            }
            ("baf2:fast_loader", "baf2:belt_loader") => Some(("baf2:fast_loader", "Fast Belt Loader (12/s)")),
            ("baf2:express_loader", "baf2:belt_loader" | "baf2:fast_loader") => {
                Some(("baf2:express_loader", "Express Belt Loader (24/s)"))
            }
            ("baf2:dense_silo", "baf2:storage_silo") => Some(("baf2:dense_silo", "Dense Silo (131k)")),
            _ => None,
        };
        if let Some((new_bid, label)) = in_place_upgrade {
            let facing = level
                .block_property(&*host, pos, "facing")
                .unwrap_or_else(|| "east".to_owned());
            let state_str = if new_bid == "baf2:dense_silo" {
                format!("{new_bid}[fill=0]")
            } else if is_corner_belt_block(new_bid) {
                let turn = level
                    .block_property(&*host, pos, "turn")
                    .unwrap_or_else(|| "straight".to_owned());
                format!("{new_bid}[facing={facing},turn={turn}]")
            } else {
                format!("{new_bid}[facing={facing}]")
            };
            if let Some(st) = host.block_state_id(&state_str).or_else(|| host.block_state_id(new_bid)) {
                let _ = level.set_block(
                    host,
                    pos,
                    st,
                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                );
                if is_corner_belt_block(new_bid) {
                    sync_belt_and_neighbors(host, level, pos, None);
                }
                consume_one_from_selected_slot(host, player);
                give_item(host, player, &block_id, 1);
                let mut rt = self.runtime.lock().unwrap();
                rt.machines.insert(pos, new_bid.into());
                rt.slot_stats_tick = 0;
                if new_bid == "baf2:dense_silo" {
                    sync_silo_visual(host, level, &mut rt, pos);
                }
                let effect = if new_bid == "baf2:dense_silo" { "baf2:silo_latch" } else { "baf2:belt_upgrade" };
                play_oneshot(host, level, &mut rt, player, effect, 0.75, 1.12);
                set_toast(
                    &mut rt,
                    event.click.player,
                    format!("Ameliore -> {label}!"),
                );
                push_hud_sync(host, level, &mut rt, player);
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // 4. CONVEYOR BELT & LOGISTICS CONDUITS (no window): a click empties the tile onto the ground,
        // an item in hand goes on an empty belt/lift/drop/tunnel tile (routed to AdminLabSim in Lab!).
        if matches!(
            block_id.as_str(),
            "baf2:conveyor_belt"
                | "baf2:fast_belt"
                | "baf2:express_belt"
                | "baf2:belt_lift"
                | "baf2:belt_drop"
                | "baf2:belt_tunnel"
                | "baf2:belt_loader"
                | "baf2:fast_loader"
                | "baf2:express_loader"
        ) {
            let facing = level
                .block_property(&*host, pos, "facing")
                .unwrap_or_else(|| "east".to_owned());
            let in_lab = dim_id == horizon_baf2_proto::DIM_ADMIN_LAB;
            let mut rt = self.runtime.lock().unwrap();
            let off = if in_lab {
                self.admin_lab.collect_lab_belt_tile(host, level, player, pos)
            } else {
                rt.belts.collect_tile(host, level, player, pos)
            };
            let allows_hand_insert = !recipes::is_loader_block(&block_id);
            if let Some(count) = off {
                if count > 0 {
                    play_oneshot(host, level, &mut rt, player, "minecraft:entity.item.pickup", 0.5, 0.7);
                    if !in_lab {
                        rt.dirty = true;
                    }
                }
            } else if allows_hand_insert
                && !held_id.is_empty()
                && event.click.stack.is_some_and(belts::can_transport)
                && !recipes::is_belt_block(&held_id)
                && native_slots::item_max_stack_size(&*host, &held_id) > 1
                && (if in_lab {
                    self.admin_lab.try_insert_lab_belt_item(host, pos, &held_id, &facing)
                } else {
                    rt.belts.try_insert(host, pos, &held_id, &facing)
                })
            {
                // This was an empty tile. Roll back the reservation on a failed hand debit.
                if !consume_one_from_selected_slot(host, player) {
                    if in_lab {
                        self.admin_lab.clear_lab_belt_tile(host, pos);
                    } else {
                        rt.belts.clear_tile(host, pos);
                    }
                } else if !in_lab {
                    rt.dirty = true;
                }
                push_hud_sync(host, level, &mut rt, player);
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // 5. DIRECT IN-WORLD INTERACTIONS WITHOUT POPUP + TAP-TO-TEACH SHORTCUTS!
        if !crouching && block_id == "baf2:assembler" && ASSEMBLER_TARGETS.contains(&held_id.as_str()) {
            let mut rt = self.runtime.lock().unwrap();
            // P0-19: Enforce tier unlock on Tap-to-Teach just like `UiAction::SetAssemblerTarget`!
            if assembler_target_min_tier(&held_id) > effective_tier_for_player(&rt, event.click.player) {
                set_toast(
                    &mut rt,
                    event.click.player,
                    "Verrouille : cible d'Assembleur pas encore debloquee",
                );
            } else {
                rt.persisted.assembler_targets.insert(pos, held_id.clone());
                rt.dirty = true;
                play_oneshot(host, level, &mut rt, player, "baf2:craft_chime", 0.72, 1.15);
                set_toast(&mut rt, event.click.player, format!("Assembler taught: {}", short_name(&held_id)));
            }
            push_hud_sync(host, level, &mut rt, player);
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }
        if !crouching && block_id == "baf2:mob_farm" && recipes::mob_name_for_cage_item(&held_id).is_some()
            && let Some(mname) = recipes::mob_name_for_cage_item(&held_id) {
                let inserted = native_slots::push_into_range(host, level, pos, 0..1, &held_id, 1);
                if inserted > 0 {
                    consume_one_from_selected_slot(host, player);
                    let mut rt = self.runtime.lock().unwrap();
                    rt.persisted.mob_farm_mobs.insert(pos, mname.to_owned());
                    rt.dirty = true;
                    play_oneshot(host, level, &mut rt, player, "baf2:craft_chime", 0.72, 1.1);
                    set_toast(&mut rt, event.click.player, format!("Mob Farm loaded: {mname}"));
                    push_hud_sync(host, level, &mut rt, player);
                    *event.use_block = TriState::False;
                    *event.use_item = TriState::False;
                    *event.cancellation_result = InteractionResult::Success;
                    return Flow::Cancel;
                }
            }
        if !crouching && block_id == "baf2:recycler" && recipes::recycler_seed_output(&held_id).is_some() {
            let inserted = native_slots::push_into_range(host, level, pos, 0..1, &held_id, 1);
            if inserted > 0 {
                consume_one_from_selected_slot(host, player);
                let mut rt = self.runtime.lock().unwrap();
                play_oneshot(host, level, &mut rt, player, "baf2:craft_chime", 0.65, 1.1);
                set_toast(&mut rt, event.click.player, format!("Loaded {} into Recycler", short_name(&held_id)));
                push_hud_sync(host, level, &mut rt, player);
                *event.use_block = TriState::False;
                *event.use_item = TriState::False;
                *event.cancellation_result = InteractionResult::Success;
                return Flow::Cancel;
            }
        }

        if !block_has_ui(&block_id) {
            let mut rt = self.runtime.lock().unwrap();
            match block_id.as_str() {
                "baf2:splitter" => {
                    self.handle_ui_action(
                        host,
                        level,
                        &mut rt,
                        event.click.player,
                        UiAction::CycleSplitterMode { pos },
                    );
                    play_oneshot(host, level, &mut rt, player, "baf2:wrench_click", 0.7, 1.1);
                }
                _ => {
                    return Flow::Continue;
                }
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // Charging Pad: recharge Sky Pack immediately AND open the shared Island power overview!
        if block_id == "baf2:charging_pad" {
            let mut rt = self.runtime.lock().unwrap();
            if rt.sky_charges.get(&event.click.player).copied().unwrap_or(20) < 20 {
                self.handle_ui_action(
                    host,
                    level,
                    &mut rt,
                    event.click.player,
                    UiAction::RechargeSkyPack { pos },
                );
            }
            open_block_ui(host, level, &mut rt, player, pos, &block_id);
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }

        // 5b. REACTOR CHASSIS CONSTRUCTION ERGONOMICS:
        // While holding a nuclear/logistics construction block (Frame, Glass, Port, Uranium, Graphite,
        // Fluid Pipe, Water Bucket, Belts), allow normal block placement against chassis so players can
        // build & expand reactors infinitely! Bare-hand or any tool/item opens the full Reactor UI!
        if reactor::is_shell_block(&block_id)
            && matches!(
                held_id.as_str(),
                "baf2:reactor_frame"
                    | "baf2:reactor_glass"
                    | "baf2:reactor_port"
                    | "baf2:reactor_blueprint"
                    | "baf2:fuel_rod"
                    | "baf2:coolant_channel"
                    | "baf2:uranium_block"
                    | "baf2:graphite_block"
                    | "baf2:fluid_pipe"
                    | "baf2:fluid_tank"
                    | "baf2:conveyor_belt"
                    | "baf2:fast_belt"
                    | "baf2:express_belt"
                    | "minecraft:water_bucket"
            )
        {
            return Flow::Continue;
        }

        // 5c. BATTERY MULTIBLOCK CONSTRUCTION ERGONOMICS:
        // Note: Right-clicking `baf2:fluid_pipe` NEVER auto-spawns/places new pipes (only Crouch+Right-Click
        // or normal ground/wall placement with owned pipes in inventory places pipes!).
        if block_id == "baf2:battery_cell" && held_id == "baf2:battery_cell" {
            return Flow::Continue;
        }

        // 6. INTERACTIVE BLOCKS (`machine_menu_for_block` -> native BlockEntity container; `modal_kind_for_block` -> pure ModScreen!)
        let pending_menu = {
            let mut rt = self.runtime.lock().unwrap();
            open_block_ui(host, level, &mut rt, player, pos, &block_id)
        };
        if let Some(pending) = pending_menu {
            self.finish_open_native_menu(host, pending);
        }
        *event.use_block = TriState::False;
        *event.use_item = TriState::False;
        *event.cancellation_result = InteractionResult::Success;
        Flow::Cancel
    }

    pub(crate) fn hook_right_click_item(&self, host: HostSide, event: &mut RightClickItemEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        if event.click.hand != Hand::Main {
            return Flow::Continue;
        }
        let Some(player) = host.player(event.click.player) else {
            return Flow::Continue;
        };
        let Some(level) = EntityRef::from(player)
            .level(&*host)
            .or_else(|| host.level(DIM_ISLANDS))
        else {
            return Flow::Continue;
        };
        let dim_id = level_dim_id(&*host, level);
        let held_id = event.click.stack.item().id(&*host);
        if !held_id.starts_with("baf2:") {
            return Flow::Continue;
        }
        let entity = EntityRef::from(player);
        let mut rt = self.runtime.lock().unwrap();

        if matches!(held_id.as_str(), "baf2:recall_beacon" | "baf2:homing_beacon") {
            let tick = rt.tick;
            if !press_beacon(&mut rt.beacon_held_until, event.click.player, tick) {
                *event.cancellation_result = InteractionResult::Success;
                return Flow::Cancel;
            }
        }
        match held_id.as_str() {
            "baf2:recall_beacon" => {
                self.request_return_home(host, level, &mut rt, player);
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:homing_beacon" => {
                if check_pvp_combat_locked(host, level, &mut rt, player) {
                    *event.cancellation_result = InteractionResult::Success;
                    return Flow::Cancel;
                }
                if let Some(bm) = rt.homing_return.remove(&event.click.player) {
                    let cur_pos = entity.position(&*host).unwrap_or(HOME_POS);
                    let cur_bp = [
                        cur_pos[0].floor() as i32,
                        cur_pos[1].floor() as i32,
                        cur_pos[2].floor() as i32,
                    ];
                    if multiplayer::is_pvp_allowed_in(&dim_id, cur_bp, rt.wilds_seed()) {
                        let tick = rt.tick;
                        rt.extraction_channels.insert(
                            event.click.player,
                            ExtractionChannel {
                                dest: ExtractionDest::HomingReturn(bm),
                                started_tick: tick,
                                duration_ticks: PVP_EXTRACTION_TICKS,
                                start_pos: cur_pos,
                                label: "Extraction PvP -> Balise Aller-Retour (ne bouge pas)".to_owned(),
                            },
                        );
                        set_toast(
                            &mut rt,
                            event.click.player,
                            "Balise Aller-Retour : extraction PvP (3 s) — ne bouge pas !",
                        );
                        push_hud_sync(host, level, &mut rt, player);
                    } else {
                        self.execute_homing_return_now(host, level, &mut rt, player, bm);
                    }
                } else if dim_id == DIM_WILDS_TRANSIT {
                    // P0-25: Never bookmark inside `wilds_transit` (kills permanent void trap)!
                    set_toast(
                        &mut rt,
                        event.click.player,
                        "Homing Beacon impossible en zone de transit.",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                } else if let Some(cur_pos) = entity.position(&*host) {
                    let tick = rt.tick;
                    let island_id = if dim_id == DIM_ISLANDS {
                        let slot = SlotCoord::from_world_xz(
                            cur_pos[0].floor() as i32,
                            cur_pos[2].floor() as i32,
                        );
                        let Some(isl) = rt.slots.island_at_slot(slot).map(str::to_owned) else {
                            set_toast(
                                &mut rt,
                                event.click.player,
                                "Homing Beacon: aucune île active ici.",
                            );
                            push_hud_sync(host, level, &mut rt, player);
                            *event.cancellation_result = InteractionResult::Success;
                            return Flow::Cancel;
                        };
                        let is_member = shared_world_db().is_some_and(|db| {
                            db.get_member_role(&isl, &format_uuid_dashed(event.click.player))
                                .ok()
                                .flatten()
                                .is_some()
                        });
                        if !is_member {
                            set_toast(
                                &mut rt,
                                event.click.player,
                                "Homing Beacon: impossible de mémoriser une île étrangère.",
                            );
                            push_hud_sync(host, level, &mut rt, player);
                            *event.cancellation_result = InteractionResult::Success;
                            return Flow::Cancel;
                        }
                        Some(isl)
                    } else {
                        None
                    };
                    let wilds_seed = is_wilds_dimension(&dim_id).then(|| rt.wilds_seed());
                    rt.homing_return.insert(
                        event.click.player,
                        HomingBookmark {
                            dim: dim_id.clone(),
                            pos: cur_pos,
                            island_id,
                            wilds_seed,
                            saved_tick: tick,
                        },
                    );
                    self.request_return_home(host, level, &mut rt, player);
                }
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:sky_pack" | "baf2:jetpack" | "baf2:nova_jetpack" => {
                let is_nova = held_id == "baf2:jetpack" || held_id == "baf2:nova_jetpack";
                let charges = rt.sky_charges.entry(event.click.player).or_insert(20);
                if *charges > 0 || is_nova {
                    if !is_nova {
                        *charges = charges.saturating_sub(1);
                    }
                    // Scaled proportionally (~1.20x) for 0.115 gravity so vertical thrust matches target height
                    let boost_y = if held_id == "baf2:nova_jetpack" {
                        1.58
                    } else if is_nova {
                        1.38
                    } else {
                        1.06
                    };
                    player.set_velocity(host, [0.0, boost_y, 0.0]);
                    let rem = *charges;
                    if is_nova {
                        // A second in the air, however fast the pack is pressed.
                        let tick = rt.tick;
                        let last = rt.jetpack_counted.insert(event.click.player, tick);
                        if last.is_some_and(|last| tick.saturating_sub(last) < 20) {
                            rt.jetpack_counted.insert(event.click.player, last.unwrap_or(tick));
                        } else {
                            record_quest_event_by(&mut rt, player, QuestEvent::JetpackSecond);
                        }
                    }
                    let effect = match held_id.as_str() {
                        "baf2:nova_jetpack" => "baf2:nova_thrust",
                        "baf2:jetpack" => "baf2:jet_thrust",
                        _ => "baf2:sky_thrust",
                    };
                    play_oneshot(host, level, &mut rt, player, effect, 0.55, 1.0);
                    set_toast(
                        &mut rt,
                        event.click.player,
                        if held_id == "baf2:nova_jetpack" {
                            "Nova Jetpack: orbital thrust!".into()
                        } else if is_nova {
                            "Jetpack: atomic lift!".into()
                        } else {
                            format!("Sky Pack: boost ({rem}/20)")
                        },
                    );
                } else {
                    set_toast(&mut rt, event.click.player, "Sky Pack empty — use a Charging Pad!");
                }
                push_hud_sync(host, level, &mut rt, player);
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:pocket_terminal" => {
                self.handle_ui_action(host, level, &mut rt, event.click.player, UiAction::OpenPocketTerminal);
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:comet_beacon" => {
                // P0-17: Check PvP Combat Tag & active Wilds level BEFORE consuming the beacon,
                // and spawn the Isotope Comet inside the real active Wilds dimension at its true
                // seed anchor (NEVER inside the player's current Hub or Island dimension!).
                if check_pvp_combat_locked(host, level, &mut rt, player)
                    || check_wilds_entry_cooldown(host, level, &mut rt, player)
                {
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                }
                let wilds_target = rt.wilds.as_ref().and_then(|w| {
                    matches!(w.phase, wilds_lifecycle::WildsPhase::Running)
                        .then_some((w.active_dim().to_owned(), w.active_seed))
                });
                let Some((wilds_dim, wilds_seed)) = wilds_target else {
                    set_toast(
                        &mut rt,
                        event.click.player,
                        "Les Wilds se régénèrent — réessaie dans quelques secondes.",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                };
                // The engine evicts idle levels from memory after 300 ticks. An open
                // Wild is reloaded on entry, just like a Drop Pad destination.
                // Keep the lifecycle and entry guards, including the debit after entry.
                if !host.runtime_levels().is_open(&wilds_dim) {
                    set_toast(
                        &mut rt,
                        event.click.player,
                        "Les Wilds sont indisponibles pour le moment.",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                }
                // Consume Comet Beacon ONLY after TeleportWilds ran (and refund if TP left player elsewhere).
                let [lx, ly, lz] = wilds_plan::Plan::get(wilds_seed).comet_landing();
                let (cx, cz) = (lx, lz + 8);
                let cy = wilds_world::wilds_surface_height(cx, cz, wilds_seed);
                rt.wilds_entry_target
                    .insert(event.click.player, [f64::from(lx) + 0.5, f64::from(ly), f64::from(lz) + 0.5]);
                self.handle_ui_action(host, level, &mut rt, event.click.player, UiAction::TeleportWilds { biome: 6 });
                rt.wilds_entry_target.remove(&event.click.player);
                let landed_in_wilds = is_wilds_dimension(&player_dim_id(&*host, player))
                    || rt
                        .wilds
                        .as_ref()
                        .is_some_and(|w| {
                            w.has_sky_drop_immunity(event.click.player, rt.tick)
                                || w.has_pending_drop(event.click.player)
                        });
                if landed_in_wilds {
                    consume_one_from_selected_slot(host, player);
                    let caller_wuid = islands_hub::wilds_profile_uid(&rt, event.click.player);
                    rt.falling_comets.push(FallingComet {
                        seed: wilds_seed,
                        heart: [cx, cy + 2, cz],
                        caller: caller_wuid,
                    });
                    let beam_exp = rt.tick + 2400;
                    rt.comet_beams.push((wilds_dim, [cx as f64 + 0.5, cy as f64 + 3.0, cz as f64 + 0.5], beam_exp));
                    set_toast(&mut rt, event.click.player, "Balise de Comète : une comète isotopique est tombée devant toi.");
                    record_quest_event_by(&mut rt, player, QuestEvent::CometCalled);
                }
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:mob_cage" => {
                // D-BETA-06: Require capturing a REAL nearby living creature entity (never empty air!),
                // and block capturing mobs in Hub or on read-only visited islands (`anti-grief`)!
                if dim_id == DIM_HUB || dim_id == DIM_WILDS_TRANSIT {
                    set_toast(&mut rt, event.click.player, "Cage à Créature : désactivée au Hub.");
                    push_hud_sync(host, level, &mut rt, player);
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                }
                let Some(ppos) = entity.position(&*host) else {
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                };
                if dim_id == DIM_ISLANDS {
                    let p_bp = [ppos[0].floor() as i32, ppos[1].floor() as i32, ppos[2].floor() as i32];
                    if self.can_edit_pos_with_rt(&*host, level, &rt, player, p_bp).is_err() {
                        set_toast(
                            &mut rt,
                            event.click.player,
                            "Cage à Créature : capture interdite sur une île en visite (lecture seule).",
                        );
                        push_hud_sync(host, level, &mut rt, player);
                        *event.cancellation_result = InteractionResult::Fail;
                        return Flow::Cancel;
                    }
                }
                let min = [ppos[0] - 5.0, ppos[1] - 2.5, ppos[2] - 5.0];
                let max = [ppos[0] + 5.0, ppos[1] + 3.5, ppos[2] + 5.0];
                let mut best: Option<(EntityRef, &'static str, f64, bool)> = None;
                if let Some(ents) = level.entities_in(&*host, min, max) {
                    for e in ents {
                        if e.id() == entity.id() {
                            continue;
                        }
                        if host.living(e).is_none() {
                            continue;
                        }
                        let Some(kind) = e.kind(&*host).map(|k| k.id(&*host)) else {
                            continue;
                        };
                        if kind == "minecraft:player" {
                            continue;
                        }
                        let is_tended_animal = rt.wilds_mobs.animal(e.id()).is_some();
                        let caged_id = match kind.as_str() {
                            "minecraft:cow" | "minecraft:mooshroom" => Some("baf2:caged_cow"),
                            "minecraft:pig" => Some("baf2:caged_pig"),
                            "minecraft:sheep" | "minecraft:chicken" => Some("baf2:caged_sheep"),
                            "minecraft:zombie" | "minecraft:husk" | "minecraft:drowned" => {
                                Some("baf2:caged_draugr_zombie")
                            }
                            "minecraft:skeleton" | "minecraft:stray" | "minecraft:pillager" | "minecraft:witch" => {
                                Some("baf2:caged_draugr_skeleton")
                            }
                            "minecraft:cave_spider" | "minecraft:spider" | "minecraft:vindicator" | "minecraft:slime" => {
                                Some("baf2:caged_cave_golem")
                            }
                            "minecraft:magma_cube" | "minecraft:wither_skeleton" | "minecraft:blaze" => {
                                Some("baf2:caged_magma_golem")
                            }
                            _ => None,
                        };
                        if let Some(cid) = caged_id
                            && let Some(ep) = e.position(&*host)
                        {
                            let dsq = (ep[0] - ppos[0]).powi(2)
                                + (ep[1] - ppos[1]).powi(2)
                                + (ep[2] - ppos[2]).powi(2);
                            if best.is_none_or(|(_, _, bdsq, _)| dsq < bdsq) {
                                best = Some((e, cid, dsq, is_tended_animal));
                            }
                        }
                    }
                }
                let Some((target_ent, caged_id, _, is_tended_animal)) = best else {
                    set_toast(
                        &mut rt,
                        event.click.player,
                        "Cage à Créature : approche-toi d'une vraie créature (< 5 blocs) pour la capturer !",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                };
                // No chicken cage exists. Preserve the selected animal and the empty cage.
                if target_ent.kind(&*host).is_some_and(|k| k.id(&*host) == "minecraft:chicken") {
                    set_toast(&mut rt, event.click.player, "Poule non prise en charge. Cage conservée.");
                    push_hud_sync(host, level, &mut rt, player);
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                }
                if !is_tended_animal {
                    let _ = target_ent.discard(host);
                }
                consume_one_from_selected_slot(host, player);
                give_item(host, player, caged_id, 1);
                play_oneshot(host, level, &mut rt, player, "baf2:craft_chime", 0.78, 1.18);
                set_toast(&mut rt, event.click.player, format!("Captured {}!", short_name(caged_id)));
                push_hud_sync(host, level, &mut rt, player);
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:ore_lens" => {
                if let Some(ppos) = entity.position(&*host) {
                    let cx = ppos[0].floor() as i32;
                    let cy = ppos[1].floor() as i32;
                    let cz = ppos[2].floor() as i32;
                    let mut found: BTreeMap<String, u32> = BTreeMap::new();
                    let mut highlights: Vec<([i32; 3], u32)> = Vec::new();
                    let lens_in_wilds = is_wilds_dimension(&dim_id);
                    if lens_in_wilds {
                        let seed = rt.wilds_seed();
                        rt.wilds_harvest.begin_cycle(seed);
                    }
                    let origin_slot = SlotCoord::from_world_xz(cx, cz);
                    for dx in -12..=12 {
                        for dy in -5..=5 {
                            for dz in -12..=12 {
                                let p = [cx + dx, cy + dy, cz + dz];
                                if dim_id == DIM_ISLANDS && !origin_slot.contains_xz(p) {
                                    continue;
                                }
                                if let Some(k) = level.block(&*host, p) {
                                    let bid = k.id(&*host);
                                    if (bid.ends_with("_ore")
                                        || bid.ends_with("_deposit")
                                        || bid == "baf2:dusk_moss_stone"
                                        || bid == "baf2:isotope_comet_block"
                                        || bid == "baf2:isotope_comet_heart")
                                        && (!lens_in_wilds || wilds_block_has_harvest_left(&rt, event.click.player, p, &bid))
                                    {
                                        *found.entry(short_name(&bid)).or_default() += 1;
                                        if highlights.len() < 48 {
                                            let col = if bid.contains("uranium") || bid.contains("isotope") {
                                                0xFF7BFF55
                                            } else if bid.contains("voltite") {
                                                0xFF45E3FF
                                            } else if bid.contains("gold") || bid.contains("comet") {
                                                0xFFFFD447
                                            } else {
                                                0xFF7FB3FF
                                            };
                                            highlights.push((p, col));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let exp = rt.tick + 200;
                    rt.ore_scans.insert(event.click.player, (dim_id.clone(), exp, highlights));
                    let summary = if found.is_empty() {
                        "Ore Lens: no ores within 12 blocks.".into()
                    } else {
                        let list: Vec<String> = found
                            .into_iter()
                            .take(4)
                            .map(|(k, v)| format!("{k} ({v})"))
                            .collect();
                        format!("Ore Lens (3D scan): {}", list.join(" · "))
                    };
                    play_oneshot(host, level, &mut rt, player, "baf2:power_pulse", 0.65, 1.35);
                    set_toast(&mut rt, event.click.player, summary);
                    push_hud_sync(host, level, &mut rt, player);
                }
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:arc_caster" => {
                // P0-14 & D-BETA-06: Rate-limit, require >= 10 E island power upfront, enforce <=14
                // block reach, enforce Wilds D-24 tool ladder, and cap island deposit harvesting!
                let cur_tick = rt.tick;
                if !rt.security.allow_arc_caster(event.click.player, cur_tick) {
                    *event.cancellation_result = InteractionResult::Success;
                    return Flow::Cancel;
                }
                let home_slot = rt.try_slot_for_player(event.click.player);
                let has_arc_power = home_slot.is_some_and(|s| slot_power_get(&rt, s) >= 10.0);
                if !has_arc_power {
                    set_toast(
                        &mut rt,
                        event.click.player,
                        "Lanceur d'Arc : énergie d'île insuffisante (10 E requis).",
                    );
                    push_hud_sync(host, level, &mut rt, player);
                    *event.cancellation_result = InteractionResult::Fail;
                    return Flow::Cancel;
                }
                // A creature in the way takes the shot; without one, it harvests the block aimed at.
                let shot = {
                    let prog = rt.player_progress(event.click.player);
                    arc_caster::shot(prog.core_tier, forge::rank(&prog))
                };
                let mut targets = Vec::new();
                if dim_id != DIM_HUB && dim_id != DIM_WILDS_TRANSIT {
                    // An animal of a farm of the Wild is tended, never hurt (docs/WORLDS.md, D-26).
                    let tended = |target: EntityRef| rt.wilds_mobs.animal(target.id()).is_some();
                    targets = arc_caster::targets(&*host, level, player, shot, tended);
                }
                if dim_id == DIM_ISLANDS {
                    // As for a blow (`attack_entity`): a visitor hurts nothing on someone's island.
                    targets.retain(|target| {
                        target.position(&*host).is_some_and(|at| {
                            let at = at.map(|c| c.floor() as i32);
                            self.can_edit_pos_with_rt(&*host, level, &rt, player, at).is_ok()
                        })
                    });
                }
                if !targets.is_empty() {
                    if let Some(hslot) = home_slot {
                        let power = slot_power_get(&rt, hslot);
                        slot_power_set(&mut rt, hslot, (power - 10.0).max(0.0));
                    }
                    // The hooks a wound and a death call take the runtime: it must be free.
                    drop(rt);
                    let mut hurt = false;
                    for target in targets {
                        let at = target.position(&*host);
                        let wounded = target
                            .hurt(host, "minecraft:player_attack", shot.damage, Some(entity), Some(entity))
                            .unwrap_or(false);
                        if let Some(at) = at.filter(|_| wounded) {
                            spawn_particle(
                                host,
                                level,
                                |pal| pal.electric_spark,
                                [at[0], at[1] + 0.9, at[2]],
                                [0.35, 0.5, 0.35],
                                0.08,
                                14,
                            );
                        }
                        hurt |= wounded;
                    }
                    let mut rt = self.runtime.lock().unwrap();
                    if hurt {
                        record_quest_event_by(&mut rt, player, QuestEvent::ArcCasterHit);
                    }
                    play_oneshot(host, level, &mut rt, player, "baf2:power_pulse", 0.55, 1.5);
                    push_hud_sync(host, level, &mut rt, player);
                    *event.cancellation_result = InteractionResult::Success;
                    return Flow::Cancel;
                }
                if let Some(Some(tpos)) = rt.hover_pos.get(&event.click.player).copied()
                    && let Some(ppos) = entity.position(&*host)
                {
                    if !security::pos_within_dist(ppos, tpos, security::ARC_CASTER_MAX_DIST_SQ) {
                        set_toast(&mut rt, event.click.player, "Lanceur d'Arc : cible hors de portée (max 14 blocs).");
                        push_hud_sync(host, level, &mut rt, player);
                        *event.cancellation_result = InteractionResult::Fail;
                        return Flow::Cancel;
                    }
                    // The Wild is never edited (docs/WORLDS.md, D-10): there the Arc Caster harvests
                    // from afar, so the edit check, which refuses the whole Wild, is not asked.
                    let in_wilds = is_wilds_dimension(&dim_id);
                    if !in_wilds
                        && let Err(reason) = self.can_edit_pos_with_rt(&*host, level, &rt, player, tpos)
                    {
                        set_toast(&mut rt, event.click.player, reason);
                        push_hud_sync(host, level, &mut rt, player);
                        *event.cancellation_result = InteractionResult::Fail;
                        return Flow::Cancel;
                    }
                    if let Some(k) = level.block(&*host, tpos) {
                        let bid = k.id(&*host);
                        let mut acted = false;
                        if in_wilds {
                            // D-BETA-06: Enforce D-24 Wilds tool ladder based on best tool carried!
                            let best_tool = best_wilds_harvest_tool(&*host, player);
                            if let Some(need) = wilds_harvest::tool_missing(&bid, &best_tool) {
                                set_toast(&mut rt, event.click.player, wilds_harvest::tool_missing_message(need));
                                push_hud_sync(host, level, &mut rt, player);
                                *event.cancellation_result = InteractionResult::Fail;
                                return Flow::Cancel;
                            }
                            let mut tally = WildsHarvestTally::default();
                            harvest_wilds_block(host, level, &mut rt, player, tpos, &bid, 2, &mut tally, true);
                            if tally.blocks > 0 {
                                play_oneshot(host, level, &mut rt, player, "baf2:power_pulse", 0.55, 1.5);
                                acted = true;
                            }
                            if let Some(msg) = tally.message() {
                                set_toast(&mut rt, event.click.player, format!("Lanceur d'Arc : {msg}"));
                            }
                        } else if let Some(ore) = recipes::deposit_to_raw_ore(&bid) {
                            // D-BETA-06: Cap island deposit harvest via Arc Caster to <= 30 shots / 60s
                            // (prevents 400 Raw Uranium/min bypass over Deep Drill!).
                            let hits = rt.arc_island_deposit_hits.entry(event.click.player).or_default();
                            while hits.front().is_some_and(|&t| cur_tick.saturating_sub(t) >= 1200) {
                                hits.pop_front();
                            }
                            if hits.len() >= 30 {
                                set_toast(
                                    &mut rt,
                                    event.click.player,
                                    "Lanceur d'Arc : gisement en surchauffe — pose une Foreuse pour un débit continu !",
                                );
                            } else {
                                hits.push_back(cur_tick);
                                give_item(host, player, ore, 2);
                                set_toast(&mut rt, event.click.player, format!("Lanceur d'Arc -> +2x {}", short_name(ore)));
                                play_oneshot(host, level, &mut rt, player, "baf2:power_pulse", 0.55, 1.5);
                                acted = true;
                            }
                        } else if bid.ends_with("_ore")
                            || bid == "baf2:dusk_moss_stone"
                            || bid == "baf2:isotope_comet_block"
                        {
                            if let Some(air) = host.block_state_id("minecraft:air") {
                                let _ = level.set_block(
                                    host,
                                    tpos,
                                    air,
                                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                                );
                            }
                            let drop = match bid.as_str() {
                                "baf2:voltite_ore" => "baf2:raw_voltite",
                                "baf2:uranium_ore" => "baf2:raw_uranium",
                                "baf2:comet_ore" => "baf2:comet_shard",
                                "baf2:dusk_moss_stone" => "baf2:dusk_moss",
                                "baf2:isotope_comet_block" => "baf2:isotope_shard",
                                "minecraft:gold_ore" => "minecraft:raw_gold",
                                "minecraft:copper_ore" => "minecraft:raw_copper",
                                "minecraft:iron_ore" => "minecraft:raw_iron",
                                _ => "minecraft:coal",
                            };
                            give_item(host, player, drop, 2);
                            set_toast(&mut rt, event.click.player, format!("Lanceur d'Arc -> +2x {}", short_name(drop)));
                            acted = true;
                        }
                        if acted && let Some(hslot) = home_slot {
                            let cur_p = slot_power_get(&rt, hslot);
                            slot_power_set(&mut rt, hslot, (cur_p - 10.0).max(0.0));
                        }
                        push_hud_sync(host, level, &mut rt, player);
                    }
                }
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:pull_charm" => {
                if let Some(ppos) = entity.position(&*host) {
                    let min = [ppos[0] - 12.0, ppos[1] - 6.0, ppos[2] - 12.0];
                    let max = [ppos[0] + 12.0, ppos[1] + 6.0, ppos[2] + 12.0];
                    let player_slot = SlotCoord::from_world_xz(
                        ppos[0].floor() as i32,
                        ppos[2].floor() as i32,
                    );
                    let mut pulled = 0u32;
                    if dim_id != DIM_HUB
                        && dim_id != DIM_WILDS_TRANSIT
                        && let Some(ents) = level.entities_in(&*host, min, max)
                    {
                        for e in ents {
                            if let Some(item_ent) = host.item_entity(e)
                                && let Some(epos) = e.position(&*host)
                                && let Some(stack) = item_ent.stack(&*host)
                            {
                                // P0-16: On `DIM_ISLANDS`, NEVER pull items across slot border or from visited islands!
                                if dim_id == DIM_ISLANDS {
                                    let bp = [
                                        epos[0].floor() as i32,
                                        epos[1].floor() as i32,
                                        epos[2].floor() as i32,
                                    ];
                                    if !border_guard::same_slot_f64(player_slot, epos)
                                        || self.can_edit_pos_with_rt(&*host, level, &rt, player, bp).is_err()
                                    {
                                        continue;
                                    }
                                }
                                let cnt = stack.count();
                                // Preserve exact stack durability (`give_stack`) so Pull Charm can never free-repair worn tools!
                                if player.give_stack(host, stack).is_ok() {
                                    let _ = e.discard(host);
                                    pulled += cnt;
                                }
                            }
                        }
                    }
                    if pulled > 0 {
                        play_oneshot(host, level, &mut rt, player, "baf2:craft_chime", 0.65, 1.35);
                        set_toast(&mut rt, event.click.player, format!("Pull Charm : +{pulled} items attires !"));
                    } else {
                        set_toast(&mut rt, event.click.player, "Pull Charm actif (aimant automatique 10 blocs).");
                    }
                    push_hud_sync(host, level, &mut rt, player);
                }
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:atomic_bomb" => {
                if let Some(ppos) = entity.position(&*host) {
                    let cx = ppos[0].floor() as i32;
                    let cy = ppos[1].floor() as i32;
                    let cz = ppos[2].floor() as i32;
                    if !is_wilds_dimension(&dim_id) {
                        set_toast(&mut rt, event.click.player, "Bombe Atomique : utilisable uniquement dans les Wilds (îles protégées) !");
                    } else {
                        // D-BETA-06: Enforce D-24 Wilds tool ladder based on best tool carried!
                        let best_tool = best_wilds_harvest_tool(&*host, player);
                        consume_one_from_selected_slot(host, player);
                        let mut tally = WildsHarvestTally::default();
                        for dx in -2..=2 {
                            for dy in -1..=2 {
                                for dz in -2..=2 {
                                    let p = [cx + dx, cy + dy, cz + dz];
                                    if let Some(k) = level.block(&*host, p) {
                                        let bid = k.id(&*host);
                                        if wilds_harvest::tool_missing(&bid, &best_tool).is_some() {
                                            continue;
                                        }
                                        harvest_wilds_block(host, level, &mut rt, player, p, &bid, 3, &mut tally, false);
                                    }
                                }
                            }
                        }
                        let harvested = tally.blocks;
                        play_oneshot(host, level, &mut rt, player, "baf2:charge_burst", 0.80, 1.0);
                        set_toast(&mut rt, event.click.player, format!("Atomic Bomb: {harvested} filons extraits x3!"));
                    }
                    push_hud_sync(host, level, &mut rt, player);
                }
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            "baf2:nova_bomb" => {
                // D-BETA-02: Endgame Nova Bomb (Tier 15) — Wilds-only shockwave extracting a
                // 9x5x9 area at x4 (respecting D-10 non-destructive Wilds) + blasting hostile Wilds mobs!
                if let Some(ppos) = entity.position(&*host) {
                    let cx = ppos[0].floor() as i32;
                    let cy = ppos[1].floor() as i32;
                    let cz = ppos[2].floor() as i32;
                    if !is_wilds_dimension(&dim_id) {
                        set_toast(&mut rt, event.click.player, "Bombe Nova : utilisable uniquement dans les Wilds (îles protégées) !");
                        push_hud_sync(host, level, &mut rt, player);
                    } else {
                        consume_one_from_selected_slot(host, player);
                        let mut tally = WildsHarvestTally::default();
                        for dx in -4..=4 {
                            for dy in -2..=2 {
                                for dz in -4..=4 {
                                    let p = [cx + dx, cy + dy, cz + dz];
                                    if let Some(k) = level.block(&*host, p) {
                                        let bid = k.id(&*host);
                                        harvest_wilds_block(host, level, &mut rt, player, p, &bid, 4, &mut tally, false);
                                    }
                                }
                            }
                        }
                        // Collect hostile non-player, non-farm-animal mobs within 8 blocks for Nova blast
                        let min = [ppos[0] - 8.0, ppos[1] - 4.0, ppos[2] - 8.0];
                        let max = [ppos[0] + 8.0, ppos[1] + 5.0, ppos[2] + 8.0];
                        let blast_targets: Vec<EntityRef> = level
                            .entities_in(&*host, min, max)
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|&e| {
                                e.id() != entity.id()
                                    && host.living(e).is_some()
                                    && e.kind(&*host).is_none_or(|k| k.id(&*host) != "minecraft:player")
                                    && rt.wilds_mobs.animal(e.id()).is_none()
                            })
                            .collect();
                        let harvested = tally.blocks;
                        spawn_particle(host, level, |p| p.flame, ppos, [2.5, 1.5, 2.5], 0.12, 48);
                        spawn_particle(host, level, |p| p.electric_spark, ppos, [3.0, 1.5, 3.0], 0.15, 40);
                        play_oneshot(host, level, &mut rt, player, "minecraft:entity.generic.explode", 1.0, 0.85);
                        set_toast(
                            &mut rt,
                            event.click.player,
                            format!(
                                "Nova Bomb : {harvested} filons extraits x4 + {} ennemis soufflés !",
                                blast_targets.len()
                            ),
                        );
                        push_hud_sync(host, level, &mut rt, player);
                        drop(rt);
                        for target in blast_targets {
                            let _ = target.hurt(
                                host,
                                "minecraft:player_attack",
                                60.0,
                                Some(entity),
                                Some(entity),
                            );
                        }
                    }
                }
                *event.cancellation_result = InteractionResult::Success;
                Flow::Cancel
            }
            _ => Flow::Continue,
        }
    }

}
