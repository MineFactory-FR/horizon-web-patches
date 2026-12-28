//! `Baf2Engine` `UiAction` modal and panel action handlers.

use super::*;

impl Baf2Engine {
    pub(crate) fn ensure_initialized(&self, host: &mut dyn ServerHost) {
        if self.runtime.lock().unwrap().initialized {
            return;
        }
        if host.level(DIM_ISLANDS).is_none() {
            return;
        }

        // Configure global gamerules cleanly — ZERO Hub, ZERO Wilds, ZERO Sandbox blocks written
        // onto `minecraft:overworld` (pure void dynamic island grid, ADR-0010!).
        world_gen::configure_global_gamerules(host);
        host.commands().run_command("kill @e[type=minecraft:text_display]");
        host.commands().run_command("kill @e[type=minecraft:item_display]");
        host.commands().run_command("kill @e[type=minecraft:block_display]");

        // Open permanent runtime dimensions: Map Hub (`baf2_engine:hub`, procedural HubChunkGenerator)
        // and Cosmic Transit (`baf2_engine:wilds_transit`).
        let _ = self.server_phase.compare_exchange(
            rpc::PHASE_STARTING_RESOURCES,
            rpc::PHASE_LOADING_WORLDS,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        wilds_world::open_static_runtime_dimensions(host);

        let wilds_iv = multiplayer::wilds_regen_interval_secs_from_env();
        let mut wilds_lc = shared_world_db().map(|db| {
            let mut lc = wilds_lifecycle::WildsLifecycle::load_or_init(db, wilds_iv);
            lc.ensure_initial_open(host);
            lc
        });
        if wilds_lc.is_none() {
            log::warn!("baf2_engine: shared_world_db unavailable during init");
        }

        let mut rt = self.runtime.lock().unwrap();
        rt.initialized = true;
        rt.hub_provisioned = false;
        rt.wilds = wilds_lc.take();
        // The harvest counts of the running Wild cycle come back with the world: a restart
        // gives no node back.
        let wilds_seed = rt.wilds_seed();
        rt.wilds_harvest = shared_world_db()
            .and_then(|db| db.get_meta(WILDS_HARVEST_META_KEY).ok().flatten())
            .map(|text| wilds_harvest::HarvestBook::from_text(&text, wilds_seed))
            .unwrap_or_default();
        rt.wilds_harvest.begin_cycle(wilds_seed);
        rt.wilds_expedition = shared_world_db()
            .and_then(|db| db.get_meta(WILDS_EXPEDITION_META_KEY).ok().flatten())
            .map(|text| wilds_expedition::ExpeditionBook::from_text(&text))
            .unwrap_or_default();
        rt.wilds_expedition.begin_cycle(wilds_seed);
        rt.wilds_chests = shared_world_db()
            .and_then(|db| db.get_meta(WILDS_CHESTS_META_KEY).ok().flatten())
            .map(|text| wilds_places::ChestBook::from_text(&text, wilds_seed))
            .unwrap_or_default();
        rt.wilds_chests.begin_cycle(wilds_seed);
        rt.persisted.state_version = 10;

        log::info!(
            "Minefactory engine ready (ADR-0010/0011/0012): Map Îles ({DIM_ISLANDS}, 192x192 pure void, zero structures) · Map Hub ({DIM_HUB}) · Unified The Wilds (1536x1536, reset every {wilds_iv}s) · Modded Achievements (25) · feed=always · Role-Filtered Commands."
        );
    }

    pub(crate) fn craft_recipe_for_player(
        &self,
        host: &mut dyn ServerHost,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        bench_id: &str,
        recipe_id: &str,
        times: u32,
    ) {
        let bench_id = bench_id_for_block(bench_id);
        let Some(recipe) = find_recipe(bench_id, recipe_id) else {
            set_toast(rt, player.uuid(), format!("Unknown recipe: {recipe_id}"));
            return;
        };
        let eff_tier = effective_tier_for_player(rt, player.uuid());
        if recipe.min_tier > eff_tier {
            set_toast(
                rt,
                player.uuid(),
                format!("Verrouille : debloque en Phase {}", recipe.min_tier),
            );
            return;
        }
        // Tool Bench simple repair recipes (`repair_*`): repair ONE damaged copy of `recipe.output_item`
        // in-place for 1 tier ingot/alloy (never wasting materials on already-mint tools!).
        if recipe.id.starts_with("repair_") {
            let damaged_slot = player
                .inventory_slots(&*host)
                .unwrap_or_default()
                .into_iter()
                .find(|(_, st)| {
                    st.count() > 0 && st.item().id(&*host) == recipe.output_item && gear::is_worn(st)
                });
            let Some((slot_idx, mut worn_stack)) = damaged_slot else {
                set_toast(
                    rt,
                    player.uuid(),
                    format!("Aucun {} endommagé dans votre inventaire.", short_name(recipe.output_item)),
                );
                return;
            };
            let mat = recipe
                .ingredients
                .iter()
                .copied()
                .find(|&(id, _)| id != recipe.output_item);
            if let Some((mat_id, mat_need)) = mat {
                let have = count_item_in_inventory(&*host, player, mat_id);
                if have < mat_need {
                    set_toast(
                        rt,
                        player.uuid(),
                        format!("Manque : {} {have}/{mat_need}", short_name(mat_id)),
                    );
                    return;
                }
                consume_items_from_inventory(host, player, mat_id, mat_need);
            }
            worn_stack.set_damage(0);
            let _ = player.set_inventory_slot(host, slot_idx, Some(worn_stack));
            set_toast(
                rt,
                player.uuid(),
                format!("Réparé : {} (100 %)", short_name(recipe.output_item)),
            );
            return;
        }
        let allowed = recipe
            .ingredients
            .iter()
            .map(|&(id, need)| count_item_in_inventory(&*host, player, id) / need.max(1))
            .min()
            .unwrap_or(0);
        let mut left = times.clamp(1, horizon_baf2_proto::MAX_CRAFT_TIMES).min(allowed);
        // A stack at a time, for as long as there is room: only what the first stack leaves over
        // may end up on the ground, however many were asked for.
        let max_stack = native_slots::item_max_stack_size(&*host, recipe.output_item);
        let per_round = (max_stack / recipe.output_count.max(1)).max(1);
        let mut crafted = 0u32;
        while left > 0 {
            let round = left.min(per_round);
            let made = round * recipe.output_count;
            if crafted > 0 && room_in_inventory(&*host, player, recipe.output_item) < made {
                break;
            }
            for &(id, need) in recipe.ingredients {
                consume_items_from_inventory(host, player, id, need * round);
            }
            give_item(host, player, recipe.output_item, made);
            crafted += round;
            left -= round;
        }
        // No sound of its own: the button already clicks.
        if crafted > 0 {
            set_toast(
                rt,
                player.uuid(),
                format!("+{}x {}", crafted * recipe.output_count, recipe.label),
            );
        } else {
            let missing: Vec<String> = recipe
                .ingredients
                .iter()
                .filter_map(|&(id, need)| {
                    let have = count_item_in_inventory(&*host, player, id);
                    (have < need).then(|| format!("{} {have}/{need}", short_name(id)))
                })
                .collect();
            set_toast(rt, player.uuid(), format!("Manque: {}", missing.join(", ")));
        }
    }

    /// Checks edit permission using an already-locked `FactoryRuntime` without relocking (`P0-11`).
    pub(crate) fn can_edit_pos_with_rt(
        &self,
        host: &dyn Host,
        level: LevelRef,
        rt: &FactoryRuntime,
        player: PlayerRef,
        pos: [i32; 3],
    ) -> Result<(), &'static str> {
        let Some(db) = shared_world_db() else {
            return Err("Base de données monde indisponible.");
        };
        let dim_id = level_dim_id(host, level);
        let puuid = player.uuid();
        let host_perm = player.permission_level(host).unwrap_or(0);
        let role = self.staff.effective_role(puuid, host_perm);
        let has_override = role.is_admin() && self.staff.has_active_edit_override(puuid, world_db::unix_now());
        if self.staff.is_player_frozen(puuid).is_some() {
            return Err("Gelé par le Staff");
        }
        if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
            return if role.is_staff() || self.admin_lab.is_invited_guest(puuid) {
                Ok(())
            } else {
                Err("Accès Admin Lab refusé.")
            };
        }
        if self.staff.is_in_staff_mode(puuid) && !has_override && dim_id != horizon_baf2_proto::DIM_ADMIN_LAB {
            return Err("Mode /staff actif : édition survie bloquée.");
        }
        if dim_id == DIM_ISLANDS
            && let Some((isl_id, _)) = rt.slots.island_at_world_pos(pos)
            && self.staff.is_island_quarantined(isl_id).is_some()
            && !has_override
        {
            return Err("Île en quarantaine administrative (lecture seule).");
        }
        if has_override && dim_id == DIM_ISLANDS {
            return Ok(());
        }
        let uuid_str = format_uuid_dashed(puuid);
        multiplayer::can_player_edit_in_dimension(db, &rt.slots, &dim_id, &uuid_str, pos)
    }

    /// Authorizes a world-position `UiAction` on `DIM_ISLANDS` or `DIM_ADMIN_LAB`: checks player is
    /// in an editable dimension, within `max_dist_sq` of `pos`, holds edit permission, and returns
    /// the real block ID standing at `pos` on the player's actual level (`P0-11`, `ADR-0021`).
    pub(crate) fn authorize_world_pos(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        pos: [i32; 3],
        max_dist_sq: f64,
    ) -> Option<String> {
        let uuid = player.uuid();
        let p_level = EntityRef::from(player).level(&*host).unwrap_or(level);
        let dim_id = level_dim_id(&*host, p_level);
        if dim_id != DIM_ISLANDS && dim_id != horizon_baf2_proto::DIM_ADMIN_LAB {
            set_toast(rt, uuid, "Action impossible hors de votre île.");
            push_hud_sync(host, level, rt, player);
            return None;
        }
        let ppos = EntityRef::from(player).position(&*host)?;
        if !security::pos_within_dist(ppos, pos, max_dist_sq) {
            set_toast(rt, uuid, "Trop loin du bloc ciblé.");
            push_hud_sync(host, level, rt, player);
            return None;
        }
        if let Err(reason) = self.can_edit_pos_with_rt(&*host, p_level, rt, player, pos) {
            set_toast(rt, uuid, reason);
            push_hud_sync(host, level, rt, player);
            return None;
        }
        if dim_id == DIM_ISLANDS
            && let Some((isl_id, _)) = rt.slots.island_at_world_pos(pos)
            && rt.slots.is_slot_inspecting(isl_id)
        {
            let isl_owned = isl_id.to_owned();
            rt.slots.mark_inspection_dirty(&isl_owned);
        }
        let bid = p_level.block(&*host, pos).map(|k| k.id(&*host)).unwrap_or_default();
        if bid.is_empty() {
            return None;
        }
        Some(bid)
    }

    /// Authorizes Homestead Core actions (`CoreDeliverAll`, `CoreDeliver`, `CoreFeedDuskMoss`, `CoreToggleCharge`):
    /// allowed either near the player's own island's `baf2:homestead_core` (on an `Active` editable slot)
    /// OR near the Hub's public `baf2:homestead_core` while the player's home island slot is `Active`.
    pub(crate) fn authorize_core_access(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        pos: [i32; 3],
    ) -> Option<SlotCoord> {
        let uuid = player.uuid();
        let p_level = EntityRef::from(player).level(&*host)?;
        let dim_id = level_dim_id(&*host, p_level);
        if self.staff.is_quarantined_staff(uuid) || dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
            set_toast(
                rt,
                uuid,
                "[Staff] Interaction Homestead Core bloquée en mode /staff ou Admin Lab.",
            );
            push_hud_sync(host, level, rt, player);
            return None;
        }
        let ppos = EntityRef::from(player).position(&*host)?;
        let home_slot = rt.try_slot_for_player(uuid)?;
        if !rt.slots.is_slot_strictly_active(home_slot) {
            set_toast(rt, uuid, "Votre île doit être active pour modifier le Homestead Core.");
            push_hud_sync(host, level, rt, player);
            return None;
        }
        if dim_id == DIM_HUB {
            let is_core = p_level
                .block(&*host, pos)
                .is_some_and(|k| horizon_baf2_proto::is_core_monument_block(&k.id(&*host)));
            if is_core && security::pos_within_dist(ppos, pos, 100.0) {
                return Some(home_slot);
            }
            set_toast(rt, uuid, "Approchez-vous du Homestead Core.");
            push_hud_sync(host, level, rt, player);
            return None;
        }
        if let Some(bid) = self.authorize_world_pos(host, level, rt, player, pos, 100.0)
            && horizon_baf2_proto::is_core_monument_block(&bid)
        {
            return Some(SlotCoord::from_world_xz(pos[0], pos[2]));
        }
        None
    }

    /// Tells the player what the Core took. A tier it completes, a mission or a charge it waits for
    /// is said by the Core itself, and must not be covered.
    fn core_answer(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        (slot, tier): (SlotCoord, u32),
        given: u32,
    ) {
        let uuid = player.uuid();
        if given == 0 {
            set_toast(rt, uuid, "Vous ne portez rien que le Cœur demande encore.");
        } else {
            let prog = rt.slot_progress(slot);
            let complete = next_tier_spec(prog.core_tier).is_none_or(|next| {
                next.requirements
                    .iter()
                    .all(|&(id, need)| prog.core_delivered.get(id).copied().unwrap_or(0) >= need)
            });
            if prog.core_tier == tier && !complete {
                let noun = if given > 1 { "objets livrés" } else { "objet livré" };
                set_toast(rt, uuid, format!("Cœur : {given} {noun}."));
            }
            // The final deposit already has a tier (or charge) cue. Only reveal the
            // transformation to the person who just completed it at their own core.
            if prog.core_tier > tier {
                if player_dim_id(&*host, player) == DIM_ISLANDS
                    && rt.open_modals.get(&uuid).is_some_and(|m| {
                        m.kind == ModalKind::HomesteadCore && slot.contains_xz(m.pos)
                    })
                {
                    host.close_menu(uuid);
                    rt.open_modals.remove(&uuid);
                }
            } else if !prog.core_charge_active {
                core_cue(host, rt, player, "baf2:core_deliver", 0.42);
            }
        }
        push_hud_sync(host, level, rt, player);
    }

    /// Authorizes Wireless / Pocket Terminal actions (`OpenPocketTerminal`, `TerminalTake`, `TerminalStore`):
    /// requires carrying `baf2:pocket_terminal` OR standing within 8.5 blocks of an authorized `baf2:wireless_terminal`
    /// (on `DIM_HUB` or an editable `DIM_ISLANDS` slot), AND requires the player's home island slot to be `Active`.
    pub(crate) fn authorize_terminal_access(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        allow_in_combat: bool,
    ) -> Option<SlotCoord> {
        let uuid = player.uuid();
        if self.staff.is_quarantined_staff(uuid)
            || player_dim_id(&*host, player) == horizon_baf2_proto::DIM_ADMIN_LAB
        {
            set_toast(
                rt,
                uuid,
                "[Staff] Terminal bloqué en mode /staff ou Admin Lab.",
            );
            push_hud_sync(host, level, rt, player);
            return None;
        }
        if !allow_in_combat && check_pvp_combat_locked(host, level, rt, player) {
            return None;
        }
        let home_slot = rt.try_slot_for_player(uuid)?;
        if !rt.slots.is_slot_strictly_active(home_slot) {
            set_toast(rt, uuid, "Terminal indisponible tant que votre île n'est pas chargée.");
            push_hud_sync(host, level, rt, player);
            return None;
        }
        if count_item_in_inventory(&*host, player, "baf2:pocket_terminal") > 0 {
            return Some(home_slot);
        }
        if let Some(m) = rt.open_modals.get(&uuid)
            && m.kind == ModalKind::WirelessTerminal
            && let Some(p_level) = EntityRef::from(player).level(&*host)
            && let Some(ppos) = EntityRef::from(player).position(&*host)
            && security::pos_within_dist(ppos, m.pos, security::UI_INTERACT_MAX_DIST_SQ)
            && p_level
                .block(&*host, m.pos)
                .is_some_and(|k| k.id(&*host) == "baf2:wireless_terminal")
        {
            let dim_id = level_dim_id(&*host, p_level);
            if dim_id == DIM_HUB
                || self
                    .can_edit_pos_with_rt(&*host, p_level, rt, player, m.pos)
                    .is_ok()
            {
                return Some(home_slot);
            }
        }
        set_toast(
            rt,
            uuid,
            "Requiert un Pocket Terminal ou un Wireless Terminal à proximité.",
        );
        push_hud_sync(host, level, rt, player);
        None
    }

    /// Authorizes `OpenBench` / `BenchCraft`: `minecraft:crafting_table` is always accessible
    /// (Hand Crafting `[K]`), while advanced benches (`machine_bench`, `star_forge`, `atomic_bench`)
    /// require an already-authorized open Bench modal OR proximity to that bench on an editable island (`P0-11`).
    pub(crate) fn authorize_bench_access(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        bench_id: &str,
    ) -> bool {
        let bid = bench_id_for_block(bench_id);
        if bid == "minecraft:crafting_table" {
            return true;
        }
        let uuid = player.uuid();
        let p_level = EntityRef::from(player).level(&*host).unwrap_or(level);
        let p_dim = level_dim_id(&*host, p_level);
        let in_editable_dim = p_dim == DIM_ISLANDS || p_dim == horizon_baf2_proto::DIM_ADMIN_LAB;
        if let Some(m) = rt.open_modals.get(&uuid)
            && m.kind == ModalKind::Bench
            && bench_id_for_block(&m.bench_id) == bid
            && let Some(ppos) = EntityRef::from(player).position(&*host)
            && in_editable_dim
            && security::pos_within_dist(ppos, m.pos, security::UI_INTERACT_MAX_DIST_SQ)
            && self.can_edit_pos_with_rt(&*host, p_level, rt, player, m.pos).is_ok()
            && p_level
                .block(&*host, m.pos)
                .is_some_and(|k| bench_id_for_block(&k.id(&*host)) == bid)
        {
            return true;
        }
        // Fallback: scan player's nearby machines within 8.5 blocks on an editable slot (or Admin Lab)
        if p_dim == DIM_ISLANDS
            && let Some(ppos) = EntityRef::from(player).position(&*host)
        {
            let nearby_ok = rt.machines.iter().any(|(&mpos, mbid)| {
                bench_id_for_block(mbid) == bid
                    && security::pos_within_dist(ppos, mpos, security::UI_INTERACT_MAX_DIST_SQ)
                    && self.can_edit_pos_with_rt(&*host, p_level, rt, player, mpos).is_ok()
            });
            if nearby_ok {
                return true;
            }
        } else if p_dim == horizon_baf2_proto::DIM_ADMIN_LAB
            && let Some(ppos) = EntityRef::from(player).position(&*host)
            && self
                .can_edit_pos_with_rt(
                    &*host,
                    p_level,
                    rt,
                    player,
                    [ppos[0].floor() as i32, ppos[1].floor() as i32, ppos[2].floor() as i32],
                )
                .is_ok()
        {
            let cx = ppos[0].floor() as i32;
            let cy = ppos[1].floor() as i32;
            let cz = ppos[2].floor() as i32;
            for dx in -6..=6 {
                for dy in -3..=3 {
                    for dz in -6..=6 {
                        let bp = [cx + dx, cy + dy, cz + dz];
                        if p_level
                            .block(&*host, bp)
                            .is_some_and(|k| bench_id_for_block(&k.id(&*host)) == bid)
                        {
                            return true;
                        }
                    }
                }
            }
        }
        set_toast(rt, uuid, format!("Approchez-vous d'un {} sur votre île.", short_name(bid)));
        push_hud_sync(host, level, rt, player);
        false
    }

    pub(crate) fn handle_ui_action(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        uuid: u128,
        action: UiAction,
    ) {
        let Some(player) = host.player(uuid) else {
            return;
        };
        let overworld = level;
        let p_level = EntityRef::from(player).level(&*host).unwrap_or(level);
        let in_admin_lab = level_dim_id(&*host, p_level) == horizon_baf2_proto::DIM_ADMIN_LAB;
        // Inside `DIM_ADMIN_LAB`, block-targeted actions (`RotateBlock`, `CycleReactorPortMode`,
        // `InstallCoupler`, `Reactor*`, `Battery*`, `Silo*`, etc.) operate directly on `p_level`
        // while world-management actions (`Teleport*`, `Admin`, `SwitchIsland*`) receive `overworld`.
        let level = if in_admin_lab { p_level } else { overworld };
        match action {
            UiAction::HoverPos { pos } => {
                rt.hover_pos.insert(uuid, pos);
                if pos.is_some() {
                    rt.hover_entity.insert(uuid, None);
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::HoverEntity { entity_id } => {
                rt.hover_entity.insert(uuid, entity_id);
                if entity_id.is_some() {
                    rt.hover_pos.insert(uuid, None);
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::InteractBlock { pos } => {
                let Some(p_level) = EntityRef::from(player).level(&*host) else {
                    return;
                };
                let Some(ppos) = EntityRef::from(player).position(&*host) else {
                    return;
                };
                if !security::pos_within_dist(ppos, pos, security::UI_INTERACT_MAX_DIST_SQ) {
                    return;
                }
                let dim_id = level_dim_id(&*host, p_level);
                if let Some(key) = p_level.block(&*host, pos) {
                    let block_id = key.id(&*host);
                    let hub_or_wilds_pad = security::is_hub_public_ui_block(&dim_id, &block_id)
                        || (is_wilds_dimension(&dim_id) && block_id == "baf2:drop_pad");
                    if !hub_or_wilds_pad
                        && self.can_edit_pos_with_rt(&*host, p_level, rt, player, pos).is_err()
                    {
                        return;
                    }
                    if block_has_ui(&block_id)
                        && let Some(pending) = open_block_ui(host, p_level, rt, player, pos, &block_id)
                    {
                        rt.pending_native_menus.push(pending);
                    }
                }
            }
            UiAction::RequestSync => {
                push_hud_sync(host, level, rt, player);
            }
            UiAction::BenchCraft {
                bench_id,
                recipe_id,
                times,
                ..
            } => {
                if !self.authorize_bench_access(host, level, rt, player, &bench_id) {
                    return;
                }
                self.craft_recipe_for_player(host, rt, player, &bench_id, &recipe_id, times);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::RotateBlock { pos } => {
                let Some(block_id) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if !block_id.starts_with("baf2:")
                    || horizon_baf2_proto::is_core_monument_block(&block_id)
                    || recipes::is_deposit_block(&block_id)
                    || reactor::is_shell_block(&block_id)
                {
                    return;
                }
                if block_id == "baf2:star_forge" {
                    let fr = rt.player_is_french.get(&uuid).copied().unwrap_or(true);
                    set_toast(
                        rt,
                        uuid,
                        if fr {
                            "Forge fixe · Alimentez-la de n’importe quel côté."
                        } else {
                            "Fixed forge · Feed it from any side."
                        },
                    );
                } else if let Some(cur) = level.block_property(&*host, pos, "facing") {
                    let next = next_facing(&cur);
                    if turn_block(host, level, pos, &block_id, next) {
                        if level_dim_id(&*host, level) == horizon_baf2_proto::DIM_ADMIN_LAB {
                            self.admin_lab.clear_lab_belt_entry_facing(pos);
                        } else {
                            rt.belts.clear_tile_entry_facing(pos);
                        }
                        play_oneshot(host, level, rt, player, "baf2:wrench_click", 0.75, 1.05);
                        set_toast(rt, uuid, format!("{} -> {next}", short_name(&block_id)));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::CoreDeliverAll { pos } => {
                let Some(slot) = self.authorize_core_access(host, level, rt, player, pos) else {
                    return;
                };
                let tier = rt.slot_progress(slot).core_tier;
                let mut total = 0u32;
                if let Some(next) = next_tier_spec(tier) {
                    for &(req_id, _) in next.requirements {
                        // The Core grew: what it asks for from now on is another question.
                        if rt.slot_progress(slot).core_tier != tier {
                            break;
                        }
                        total += deliver_carried_to_core(host, level, rt, slot, player, req_id, u32::MAX);
                    }
                }
                self.core_answer(host, level, rt, player, (slot, tier), total);
            }
            UiAction::CoreDeliver { pos, item_id, amount } => {
                let Some(slot) = self.authorize_core_access(host, level, rt, player, pos) else {
                    return;
                };
                let tier = rt.slot_progress(slot).core_tier;
                let given = deliver_carried_to_core(host, level, rt, slot, player, &item_id, amount);
                self.core_answer(host, level, rt, player, (slot, tier), given);
            }
            UiAction::CoreFeedDuskMoss { pos } => {
                let Some(slot) = self.authorize_core_access(host, level, rt, player, pos) else {
                    return;
                };
                let have = count_item_in_inventory(&*host, player, "baf2:dusk_moss");
                if have > 0 {
                    let cap = power_capacity_for_slot(rt, slot);
                    let cur_p = slot_power_get(rt, slot);
                    if cur_p >= cap - 0.5 {
                        set_toast(rt, uuid, "Batterie de l'île déjà pleine.");
                    } else {
                        let used = consume_items_from_inventory(host, player, "baf2:dusk_moss", 1);
                        if used > 0 {
                            // P0-19: Grant ONLY `+500 E` matching the UI button ("Feed Dusk Moss (+500 E)")
                            // — NEVER print free endgame Core upgrade items!
                            let next_p = (cur_p + 500.0).min(cap);
                            slot_power_set(rt, slot, next_p);
                            rt.dirty = true;
                            set_toast(rt, uuid, "Dusk Moss absorbé : +500 E !");
                            core_cue(host, rt, player, "baf2:core_deliver", 0.42);
                        }
                    }
                } else {
                    set_toast(rt, uuid, "Récoltez la Dusk Moss dans le Marais des Forges, dans le Wild !");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::CoreDismissMoves { pos } => {
                let Some(slot) = self.authorize_core_access(host, level, rt, player, pos) else {
                    return;
                };
                if let Some(prog) = rt.slot_progress_mut(slot)
                    && prog.core_moves.is_some()
                {
                    prog.core_moves = None;
                    rt.dirty = true;
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::StarForgeDeliver { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, 100.0)
                else {
                    return;
                };
                if !matches!(bid.as_str(), "baf2:star_forge" | "baf2:forge_hopper") {
                    return;
                }
                let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
                let prog = rt.slot_progress(slot);
                let order = forge::current_order(&prog);
                let mut given: Vec<String> = Vec::new();
                for (item, _) in &order.parts {
                    let take =
                        count_item_in_inventory(&*host, player, item).min(forge::missing(&prog, item));
                    if take == 0 {
                        continue;
                    }
                    let removed = consume_items_from_inventory(host, player, item, take);
                    let taken = forge::deliver(host, level, rt, slot, item, removed, true);
                    if taken > 0 {
                        given.push(format!("+{taken}x {}", short_name(item)));
                    }
                }
                if given.is_empty() {
                    let (parts_in, parts) = forge::parts_in(&prog);
                    set_toast(
                        rt,
                        uuid,
                        format!("You carry nothing {} still needs ({parts_in}/{parts}).", order.title()),
                    );
                } else {
                    grant_modded_achievement(host, level, rt, player, "baf2:star_forge");
                    // A filled order says so itself, to every member.
                    if forge::current_order(&rt.slot_progress(slot)) == order {
                        set_toast(rt, uuid, format!("Star Forge: {}", given.join(", ")));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SiloDeposit { pos, all } => {
                let Some(silo_bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(silo_bid.as_str(), "baf2:storage_silo" | "baf2:dense_silo") {
                    return;
                }
                let held_id = held_main_hand(&*host, player).map(|(id, _)| id);
                let target_id = {
                    let entry = rt.persisted.silos.get(&pos);
                    if let Some(s) = entry
                        && !s.item.is_empty()
                    {
                        Some(s.item.clone())
                    } else {
                        held_id
                    }
                };
                if let Some(tid) = target_id {
                    let silo_cap = silo_cap_for_id(&silo_bid);
                    let have = count_unworn_in_inventory(&*host, player, &tid);
                    if have == 0 && count_item_in_inventory(&*host, player, &tid) > 0 {
                        set_toast(rt, uuid, gear::WORN_REFUSED);
                    }
                    let space = silo_cap.saturating_sub(
                        rt.persisted.silos.get(&pos).map(|s| s.count).unwrap_or(0),
                    );
                    let want = if all { have } else { have.min(64) }.min(space);
                    if want > 0 {
                        let taken = consume_unworn_from_inventory(host, player, &tid, want);
                        let new_count = {
                            let entry = rt.persisted.silos.entry(pos).or_default();
                            entry.item = tid.clone();
                            entry.count += taken;
                            entry.count
                        };
                        rt.dirty = true;
                        sync_silo_visual(host, level, rt, pos);
                        play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.62, 1.18);
                        set_toast(
                            rt,
                            uuid,
                            format!(
                                "Silo: +{taken}x {} ({new_count}/{silo_cap})",
                                short_name(&tid)
                            ),
                        );
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SiloWithdraw { pos, amount } => {
                let Some(silo_bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(silo_bid.as_str(), "baf2:storage_silo" | "baf2:dense_silo") {
                    return;
                }
                let mut withdrew = false;
                if let Some(entry) = rt.persisted.silos.get_mut(&pos)
                    && entry.count > 0
                    && !entry.item.is_empty()
                {
                    let take = amount.clamp(1, 256).min(entry.count);
                    let item = entry.item.clone();
                    if give_item(host, player, &item, take) {
                        entry.count -= take;
                        if entry.count == 0 && !entry.locked {
                            entry.item.clear();
                        }
                        rt.dirty = true;
                        withdrew = true;
                        set_toast(rt, uuid, format!("Withdrew {take}x {}", short_name(&item)));
                    }
                }
                if withdrew {
                    sync_silo_visual(host, level, rt, pos);
                    play_oneshot(host, level, rt, player, "baf2:wrench_click", 0.62, 1.12);
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SiloToggleLock { pos } => {
                let Some(silo_bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(silo_bid.as_str(), "baf2:storage_silo" | "baf2:dense_silo") {
                    return;
                }
                let locked = {
                    let entry = rt.persisted.silos.entry(pos).or_default();
                    entry.locked = !entry.locked;
                    entry.locked
                };
                rt.dirty = true;
                set_toast(
                    rt,
                    uuid,
                    if locked {
                        "Silo verrouille sur son item."
                    } else {
                        "Silo deverrouille."
                    },
                );
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SetAssemblerTarget { pos, target_id } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:assembler" || !ASSEMBLER_TARGETS.contains(&target_id.as_str()) {
                    return;
                }
                // The picker greys out targets above the player's tier: refuse them here too.
                if assembler_target_min_tier(&target_id) > effective_tier_for_player(rt, uuid) {
                    set_toast(rt, uuid, "Verrouille : cible d'Assembleur pas encore debloquee".to_owned());
                } else {
                    rt.persisted.assembler_targets.insert(pos, target_id.clone());
                    rt.dirty = true;
                    set_toast(rt, uuid, format!("Assembler -> {}", short_name(&target_id)));
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SetSortingFilter { pos, item_id } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:sorting_gate" {
                    return;
                }
                match item_id {
                    Some(id) => {
                        rt.persisted.sorting_filters.insert(pos, id.clone());
                        set_toast(rt, uuid, format!("Filtre Gauche -> {}", short_name(&id)));
                    }
                    None => {
                        rt.persisted.sorting_filters.remove(&pos);
                        set_toast(rt, uuid, "Filtre reinitialise.");
                    }
                }
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::CycleSplitterMode { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:splitter" {
                    return;
                }
                let mode = rt.persisted.splitter_modes.entry(pos).or_insert(0);
                *mode = (*mode + 1) % 3;
                let label = match *mode {
                    0 => "Alterne (Gauche/Centre/Droite)",
                    1 => "Priorite Gauche",
                    _ => "Priorite Droite",
                };
                rt.dirty = true;
                set_toast(rt, uuid, format!("Splitter: {label}"));
                push_hud_sync(host, level, rt, player);
            }
            UiAction::CycleReactorPortMode { pos } | UiAction::ReactorCyclePort { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid == "baf2:reactor_port" {
                    let cur = rt
                        .persisted
                        .reactor_port_modes
                        .get(&pos)
                        .copied()
                        .unwrap_or_else(|| {
                            match level.block_property(&*host, pos, "mode").as_deref() {
                                Some("output") => 1,
                                Some("coolant") => 2,
                                Some("power") => 3,
                                _ => 0,
                            }
                        });
                    let next_mode = (cur + 1) % 4;
                    rt.persisted.reactor_port_modes.insert(pos, next_mode);
                    rt.reactor_detect_cache.clear();
                    let facing = level
                        .block_property(&*host, pos, "facing")
                        .unwrap_or_else(|| "north".to_owned());
                    reactor::apply_port_visual_state(host, level, pos, &facing, next_mode);
                    refresh_belt_shapes(host, level, pos, None);
                    if !in_admin_lab {
                        recompute_fluid_networks(host, level, rt, 0.0);
                        rt.dirty = true;
                    }
                    play_oneshot(host, level, rt, player, "baf2:wrench_click", 0.78, 1.08);
                    spawn_particle(
                        host,
                        level,
                        |pal| pal.electric_spark,
                        [pos[0] as f64 + 0.5, pos[1] as f64 + 0.6, pos[2] as f64 + 0.5],
                        [0.35, 0.35, 0.35],
                        0.05,
                        8,
                    );
                    set_toast(
                        rt,
                        uuid,
                        format!("Port Reacteur -> {}", reactor_port_mode_label(next_mode)),
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorTogglePower { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    if !det.valid {
                        set_toast(rt, uuid, det.diagnostic);
                    } else {
                        let (new_running, producing, danger) = {
                            let st = rt.persisted.reactors.entry(det.min_pos).or_default();
                            st.running = !st.running;
                            if st.running && st.power_pct == 0 {
                                st.set_power_pct(100);
                            }
                            st.last_visual_active = st.running && st.fuel_pellets > 0 && st.waste_stored < det.waste_cap();
                            st.last_visual_danger = st.running && st.heat_pct >= reactor::HEAT_HOT_PCT;
                            (st.running, st.last_visual_active, st.last_visual_danger)
                        };
                        reactor::sync_frame_active_visual(
                            host,
                            level,
                            &det.shell_frames,
                            producing,
                            danger,
                        );
                        rt.dirty = true;
                        if new_running {
                            play_oneshot(host, level, rt, player, "baf2:reactor_hum", 0.85, 1.0);
                            set_toast(
                                rt,
                                uuid,
                                format!(
                                    "Centrale {}x{}x{} DEMARREE !",
                                    det.dims[0], det.dims[1], det.dims[2]
                                ),
                            );
                        } else {
                            play_oneshot(host, level, rt, player, "baf2:wrench_click", 0.78, 0.85);
                            set_toast(rt, uuid, "Centrale Nucleaire ARRETEE.");
                        }
                    }
                } else {
                    set_toast(rt, uuid, "Aucun chassis nucleaire detecte ici.");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorScram { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    {
                        let st = rt.persisted.reactors.entry(det.min_pos).or_default();
                        st.running = false;
                        st.set_power_pct(0);
                        st.overdrive = false;
                        st.last_visual_active = false;
                        st.last_visual_danger = false;
                    }
                    reactor::sync_frame_active_visual(host, level, &det.shell_frames, false, false);
                    rt.dirty = true;
                    play_oneshot(host, level, rt, player, "baf2:reactor_alarm", 0.85, 0.95);
                    set_toast(rt, uuid, "SCRAM ! Arret d'urgence — puissance a 0% !");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorSetRods { pos, rods } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    let clamped = rods.min(100);
                    rt.persisted
                        .reactors
                        .entry(det.min_pos)
                        .or_default()
                        .set_control_rods(clamped);
                    rt.dirty = true;
                    play_oneshot(host, level, rt, player, "baf2:wrench_click", 0.65, 1.15);
                    set_toast(rt, uuid, format!("Puissance : {}% (Barres {clamped}%)", 100 - clamped));
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorSetPowerPct { pos, power_pct } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    let clamped = power_pct.min(100);
                    rt.persisted
                        .reactors
                        .entry(det.min_pos)
                        .or_default()
                        .set_power_pct(clamped);
                    rt.dirty = true;
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorToggleOverdrive { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    // D-BETA-04: Overdrive unlocks at Atomic 3 (Tier 13) and grants +50% output.
                    let tier = machine_ops::tier_at(rt, det.min_pos);
                    let currently_on = rt
                        .persisted
                        .reactors
                        .get(&det.min_pos)
                        .is_some_and(|st| st.overdrive);
                    if !currently_on && tier < 13 {
                        set_toast(rt, uuid, "Overdrive se débloque au palier Atomique 3 (T13).");
                        push_hud_sync(host, level, rt, player);
                        return;
                    }
                    let new_od = {
                        let st = rt.persisted.reactors.entry(det.min_pos).or_default();
                        st.overdrive = !st.overdrive;
                        st.overdrive
                    };
                    rt.dirty = true;
                    play_oneshot(
                        host,
                        level,
                        rt,
                        player,
                        "baf2:power_pulse",
                        0.82,
                        if new_od { 1.25 } else { 0.85 },
                    );
                    set_toast(
                        rt,
                        uuid,
                        if new_od {
                            "Overdrive ON (+50%)"
                        } else {
                            "Overdrive OFF"
                        },
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorTakeApart { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    let saved = rt.persisted.reactors.remove(&det.min_pos).unwrap_or_default();
                    rt.persisted.reactor_plans.remove(&det.min_pos);
                    rt.persisted.reactor_plans.remove(&pos);
                    let air = host.block_state_id("minecraft:air");
                    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
                    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
                    let mut total_blocks = 0u32;

                    for y in det.min_pos[1]..=det.max_pos[1] {
                        for z in det.min_pos[2]..=det.max_pos[2] {
                            for x in det.min_pos[0]..=det.max_pos[0] {
                                let p = [x, y, z];
                                let Some(k) = level.block(&*host, p) else {
                                    continue;
                                };
                                let bid = k.id(&*host);
                                // P1-20 & D-BETA-04: Include fuel_rod, coolant_channel, reactor_blueprint & reactor_slag!
                                if matches!(
                                    bid.as_str(),
                                    "baf2:reactor_frame"
                                        | "baf2:reactor_glass"
                                        | "baf2:reactor_port"
                                        | "baf2:reactor_blueprint"
                                        | "baf2:fuel_rod"
                                        | "baf2:coolant_channel"
                                        | "baf2:uranium_block"
                                        | "baf2:graphite_block"
                                        | "baf2:reactor_slag"
                                        | "minecraft:water"
                                ) {
                                    if let Some(air_id) = air {
                                        let _ = level.set_block(host, p, air_id, flags);
                                    }
                                    rt.machines.remove(&p);
                                    rt.persisted.reactor_port_modes.remove(&p);
                                    rt.persisted.reactor_plans.remove(&p);
                                    rt.holograms.remove(host, p);
                                    if bid != "minecraft:water" && bid != "baf2:reactor_slag" {
                                        *counts.entry(bid).or_default() += 1;
                                        total_blocks += 1;
                                    }
                                }
                            }
                        }
                    }

                    // Also remove roof hologram anchored above reactor center
                    let cx = det.min_pos[0] + (det.dims[0] as i32) / 2;
                    let top_y = det.min_pos[1] + (det.dims[1] as i32) - 1;
                    let cz = det.min_pos[2] + (det.dims[2] as i32) / 2;
                    rt.holograms.remove(host, [cx, top_y, cz]);

                    // Return 100% of solid blocks + remaining fuel pellets + real `spent_pellet` (`P1-20`)!
                    for (item_id, qty) in counts {
                        give_item(host, player, &item_id, qty);
                    }
                    if saved.fuel_pellets > 0 {
                        give_item(host, player, "baf2:uranium_pellet", saved.fuel_pellets);
                    }
                    if saved.waste_stored > 0 {
                        give_item(host, player, "baf2:spent_pellet", saved.waste_stored);
                    }

                    close_block_viewers_in_box(host, rt, det.min_pos, det.max_pos);
                    host.close_menu(uuid);
                    rt.open_modals.remove(&uuid);
                    rt.open_machine_pos.remove(&uuid);
                    rt.dirty = true;
                    recompute_fluid_networks(host, level, rt, 0.0);

                    play_oneshot(host, level, rt, player, "baf2:take_apart", 0.88, 1.0);
                    let mid_x = (det.min_pos[0] + det.max_pos[0]) as f64 * 0.5 + 0.5;
                    let mid_y = (det.min_pos[1] + det.max_pos[1]) as f64 * 0.5 + 0.5;
                    let mid_z = (det.min_pos[2] + det.max_pos[2]) as f64 * 0.5 + 0.5;
                    spawn_particle(
                        host,
                        level,
                        |pal| pal.electric_spark,
                        [mid_x, mid_y, mid_z],
                        [
                            (det.dims[0] as f64) * 0.35,
                            (det.dims[1] as f64) * 0.35,
                            (det.dims[2] as f64) * 0.35,
                        ],
                        0.08,
                        24,
                    );
                    spawn_particle(
                        host,
                        level,
                        |pal| pal.steam,
                        [mid_x, mid_y + 0.5, mid_z],
                        [1.2, 0.8, 1.2],
                        0.04,
                        16,
                    );
                    set_toast(
                        rt,
                        uuid,
                        format!("Reacteur demonte : {total_blocks} blocs recuperes !"),
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorFeedFuel { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    let fuel_cap = det.fuel_cap();
                    let cur_fuel = rt
                        .persisted
                        .reactors
                        .get(&det.min_pos)
                        .map(|s| s.fuel_pellets)
                        .unwrap_or(0);
                    let room = fuel_cap.saturating_sub(cur_fuel);
                    let fr = rt.player_is_french.get(&uuid).copied().unwrap_or(true);
                    if room == 0 {
                        let label = if fr { "Combustible au maximum" } else { "Fuel full" };
                        set_toast(rt, uuid, format!("{label} ({cur_fuel}/{fuel_cap})."));
                    } else {
                        let pellets = "baf2:uranium_pellet";
                        let rods = "baf2:uranium_fuel_rod";
                        let have = count_item_in_inventory(&*host, player, pellets);
                        let (id, available) = if have > 0 {
                            (pellets, have.min(16))
                        } else {
                            (rods, count_item_in_inventory(&*host, player, rods).min(4))
                        };
                        let want = reactor::fitting_fuel(room, available, id);
                        if available == 0 {
                            set_toast(
                                rt,
                                uuid,
                                if fr {
                                    "Il vous faut des pastilles ou des barres de combustible."
                                } else {
                                    "You need uranium pellets or fuel rods."
                                },
                            );
                        } else if want == 0 {
                            set_toast(
                                rt,
                                uuid,
                                if fr {
                                    "Une barre nécessite 4 places libres. Utilisez des pastilles."
                                } else {
                                    "A rod needs 4 free spaces. Use pellets instead."
                                },
                            );
                        } else {
                            let used = consume_items_from_inventory(host, player, id, want);
                            if used > 0 {
                                let added = used * reactor::pellets_per_item(id);
                                let st = rt.persisted.reactors.entry(det.min_pos).or_default();
                                st.fuel_pellets += added;
                                rt.dirty = true;
                                play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.78, 1.12);
                                let label = if fr { "Combustible" } else { "Fuel" };
                                set_toast(rt, uuid, format!("{label} +{added} ({}/{fuel_cap})", cur_fuel + added));
                            }
                        }
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorTakeWaste { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_opt = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                };
                if let Some(det) = det_opt {
                    let take = {
                        let st = rt.persisted.reactors.entry(det.min_pos).or_default();
                        let n = st.waste_stored.min(64);
                        st.waste_stored -= n;
                        n
                    };
                    if take > 0 {
                        give_item(host, player, "baf2:spent_pellet", take);
                        rt.dirty = true;
                        play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.7, 1.0);
                        set_toast(rt, uuid, format!("+{take}x Spent Pellet retrieved!"));
                    } else {
                        set_toast(rt, uuid, "No Spent Pellets stored.");
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorDismissTutorial => {
                let cur_tick = rt.tick;
                if !rt.security.allow_pref_write(uuid, cur_tick) {
                    return;
                }
                rt.persisted.tutorial_dismissed.insert(uuid);
                rt.reactor_tutorial_anchor.remove(&uuid);
                rt.dirty = true;
                if let Some(db) = shared_world_db() {
                    let pname = player.name(&*host).unwrap_or_default();
                    let _ = db.update_player_prefs(
                        &format_uuid_dashed(uuid),
                        &pname,
                        world_db::PlayerPrefsPatch {
                            tutorial_dismissed: Some(true),
                            ..Default::default()
                        },
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::CloseMenu => {
                host.close_menu(uuid);
                rt.open_modals.remove(&uuid);
                rt.open_machine_pos.remove(&uuid);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::RechargeSkyPack { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, 100.0)
                else {
                    return;
                };
                if bid != "baf2:charging_pad" {
                    return;
                }
                let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
                let cur_p = slot_power_get(rt, slot);
                if cur_p >= 30.0 {
                    slot_power_set(rt, slot, cur_p - 30.0);
                    rt.sky_charges.insert(uuid, 20);
                    rt.dirty = true;
                    set_toast(rt, uuid, "Sky Pack / Jetpack recharge a 20/20!");
                    play_oneshot(host, level, rt, player, "baf2:power_pulse", 0.75, 1.15);
                } else {
                    set_toast(rt, uuid, "Energie d'ile insuffisante (30 E requis).");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::TeleportWilds { biome } => {
                if let Some(db) = shared_world_db() {
                    self.admin_lab
                        .ensure_clean_exit_if_leaving_lab(host, db, &self.staff, player);
                }
                if check_pvp_combat_locked(host, level, rt, player)
                    || check_wilds_entry_cooldown(host, level, rt, player)
                {
                    return;
                }
                // One way into the Wild (docs/WORLDS.md, D-23): a landing drawn for this entry, in
                // a quiet biome and away from every place. The index the client sends is not read.
                let _ = biome;
                self.record_back_location(&*host, rt, player, false);
                host.close_menu(uuid);
                rt.open_modals.remove(&uuid);
                rt.open_machine_pos.remove(&uuid);
                let cur_tick = rt.tick;
                let target = rt.wilds_entry_target.remove(&uuid);
                let ctrl = TICKET_CONTROLLER.get().copied();
                let res = rt.wilds.as_mut().map(|w| {
                    w.queue_sky_drop_preload(
                        host,
                        player,
                        uuid,
                        target,
                        cur_tick,
                        WILDS_DROP_PAD_ENTRY_HEIGHT,
                        -0.35,
                        Some([0.0, 15.0]),
                        ctrl,
                        false,
                    )
                });
                match res {
                    Some(Ok(Some(landed))) => {
                        let b = wilds_world::wilds_biome_def(landed);
                        rt.drop_pad_stand.insert(
                            uuid,
                            DropPadStand {
                                ticks: 0,
                                pos: [0, -999, 0],
                                triggered: true,
                            },
                        );
                        play_oneshot(host, level, rt, player, "baf2:teleport_whoosh", 0.78, 1.0);
                        set_toast(rt, uuid, format!("Descente vers {}", b.name));
                    }
                    Some(Ok(None)) => {
                        rt.drop_pad_stand.insert(
                            uuid,
                            DropPadStand {
                                ticks: 0,
                                pos: [0, -999, 0],
                                triggered: true,
                            },
                        );
                        set_toast(rt, uuid, "Préparation de l'atterrissage...");
                    }
                    Some(Err(err)) => {
                        set_toast(rt, uuid, err);
                    }
                    None => {
                        set_toast(rt, uuid, "Le Wild est en cours de génération : réessayez dans 2 s.");
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::TeleportHome => {
                rt.open_modals.remove(&uuid);
                rt.open_machine_pos.remove(&uuid);
                self.request_return_home(host, overworld, rt, player);
            }
            UiAction::TeleportHub => {
                rt.open_modals.remove(&uuid);
                rt.open_machine_pos.remove(&uuid);
                self.request_teleport_hub(host, overworld, rt, player);
            }
            UiAction::SwitchIsland { .. } | UiAction::CreateIsland => {
                rt.open_modals.remove(&uuid);
                self.request_return_home(host, overworld, rt, player);
            }
            UiAction::SetDynamicRenderDistance { enabled } => {
                let cur_tick = rt.tick;
                if !rt.security.allow_pref_write(uuid, cur_tick) {
                    return;
                }
                let changed = rt.player_dynamic_view.insert(uuid, enabled) != Some(enabled);
                let cur_dim = player_dim_id(&*host, player);
                apply_dynamic_view_distance(host, rt, player, &cur_dim);
                if let Some(db) = shared_world_db() {
                    let pname = player.name(&*host).unwrap_or_default();
                    let _ = db.update_player_prefs(
                        &format_uuid_dashed(uuid),
                        &pname,
                        world_db::PlayerPrefsPatch {
                            dynamic_render_distance: Some(enabled),
                            ..Default::default()
                        },
                    );
                }
                if changed {
                    if enabled {
                        set_toast(rt, uuid, "Render Distance Dynamique : ON (Hub 6 · Îles 8 · Wilds 12)");
                    } else {
                        set_toast(rt, uuid, "Render Distance Dynamique : OFF (mode manuel)");
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SetAutoStep { enabled } => {
                let cur_tick = rt.tick;
                if !rt.security.allow_pref_write(uuid, cur_tick) {
                    return;
                }
                let changed = rt.player_auto_step.insert(uuid, enabled) != Some(enabled);
                if let Some(living) = host.living(EntityRef::from(player)) {
                    let h = if enabled {
                        MF_STEP_HEIGHT
                    } else {
                        VANILLA_STEP_HEIGHT
                    };
                    let _ = living.set_attribute_base(host, "minecraft:step_height", h);
                }
                if let Some(db) = shared_world_db() {
                    let pname = player.name(&*host).unwrap_or_default();
                    let _ = db.update_player_prefs(
                        &format_uuid_dashed(uuid),
                        &pname,
                        world_db::PlayerPrefsPatch {
                            auto_step: Some(enabled),
                            ..Default::default()
                        },
                    );
                }
                if changed {
                    set_toast(
                        rt,
                        uuid,
                        if enabled {
                            "Montée auto 1 bloc : ON"
                        } else {
                            "Montée auto 1 bloc : OFF (Vanilla 0.6)"
                        },
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::GiveSandboxKit { kit_index } => {
                if !self.allow_sandbox {
                    set_toast(
                        rt,
                        uuid,
                        "Kits Sandbox désactivés en production (play.minefactory.fr)",
                    );
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                if is_player_on_sandbox(rt, uuid) {
                    let msg = grant_sandbox_kit(host, player, kit_index);
                    play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.8, 1.15);
                    set_toast(rt, uuid, msg);
                } else {
                    set_toast(rt, uuid, "Kits Sandbox disponibles sur l'Ile ALL [B]!");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::OpenDirectCraft => {
                let [ox, oy, oz] = rt.slot_for_player(uuid).anchor();
                open_modal_for_player(
                    host,
                    level,
                    rt,
                    player,
                    ModalKind::Bench,
                    [ox, oy + 1, oz],
                    "minecraft:crafting_table",
                    "minecraft:crafting_table",
                    false,
                );
            }
            UiAction::OpenAchievements => {
                let [ox, oy, oz] = rt.slot_for_player(uuid).anchor();
                open_modal_for_player(
                    host,
                    level,
                    rt,
                    player,
                    ModalKind::Achievements,
                    [ox, oy + 1, oz],
                    "",
                    "",
                    false,
                );
            }
            UiAction::RequestPatchNotes => {
                let cur_tick = rt.tick;
                if !rt.security.allow_patch_notes(uuid, cur_tick) {
                    return;
                }
                if let Some(note) = latest_patch_note() {
                    rt.patch_note_hinted.insert(uuid);
                    if let Some(db) = shared_world_db() {
                        let _ = db.set_last_seen_patch_note_id(&format_uuid_dashed(uuid), note.id);
                    }
                }
                // Answer once with the authoritative manifest; periodic 2 Hz HUD sync stays lightweight.
                send_patch_notes_once(host, level, rt, player);
            }
            UiAction::Admin(admin_action) => {
                self.handle_admin_ui_action(host, overworld, rt, player, admin_action);
            }
            UiAction::QuickTakeOutput { pos } => {
                let Some(block_id) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if native_slots::slot_layout(&block_id).is_some() {
                    let mut total = 0u32;
                    let mut last_id = String::new();
                    while let Some(oid) = native_slots::try_pull_one_output(host, level, pos, &block_id) {
                        if give_item(host, player, &oid, 1) {
                            total += 1;
                            last_id = oid;
                        } else {
                            let _ = native_slots::try_push_output(host, level, pos, &block_id, &oid, 1);
                            break;
                        }
                        if total >= 64 {
                            break;
                        }
                    }
                    if total > 0 {
                        set_toast(rt, uuid, format!("Collected {total}x {}", short_name(&last_id)));
                    }
                } else if let Some(m) = rt.persisted.machine_slots.get_mut(&pos)
                    && let Some(oid) = m.output_item.clone()
                    && m.output_count > 0
                {
                    let qty = m.output_count;
                    if give_item(host, player, &oid, qty) {
                        m.output_count = 0;
                        m.output_item = None;
                        rt.dirty = true;
                        set_toast(rt, uuid, format!("Collected {qty}x {}", short_name(&oid)));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::QuickInsertHand { pos, fuel } => {
                let Some(block_id) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if native_slots::slot_layout(&block_id).is_none()
                    && !rt.persisted.machine_slots.contains_key(&pos)
                {
                    return;
                }
                if let Some((hid, hcnt)) = held_main_hand(&*host, player) {
                    let qty = hcnt.min(16);
                    let is_elec = rt.persisted.electrified.contains(&pos)
                        || rt.persisted.coupler_levels.get(&pos).copied().unwrap_or(0) > 0;
                    let valid_fuel = !is_elec && recipes::machine_fuel_ticks(&block_id, &hid).is_some();
                    let accepted_input = if block_id == "baf2:mob_farm" {
                        recipes::mob_name_for_cage_item(&hid).is_some()
                    } else if block_id == "baf2:crop_harvester" {
                        hid == "baf2:fertiliser"
                    } else if block_id == "baf2:assembler" {
                        let eff_target = machine_target(rt, pos, &block_id)
                            .unwrap_or(horizon_baf2_proto::ASSEMBLER_TARGETS[0]);
                        native_slots::assembler_reserved_slot_range(eff_target, &hid, 0..4).is_some()
                    } else {
                        recipes::processor_recipe(
                            &block_id,
                            &hid,
                            machine_target(rt, pos, &block_id),
                            rt.watered.contains(&pos),
                            machine_ops::tier_at(rt, pos),
                        )
                        .is_some()
                    };
                    if let Some(lay) = native_slots::slot_layout(&block_id) {
                        let range = if fuel {
                            if !valid_fuel {
                                set_toast(rt, uuid, "Incompatible fuel or electrified slot.");
                                push_hud_sync(host, level, rt, player);
                                return;
                            }
                            lay.fuel.map(|f| f..(f + 1)).unwrap_or(0..0)
                        } else {
                            if !accepted_input {
                                set_toast(rt, uuid, "Incompatible item for this machine.");
                                push_hud_sync(host, level, rt, player);
                                return;
                            }
                            if block_id == "baf2:assembler" {
                                let eff_target = machine_target(rt, pos, &block_id)
                                    .unwrap_or(horizon_baf2_proto::ASSEMBLER_TARGETS[0]);
                                native_slots::assembler_reserved_slot_range(
                                    eff_target,
                                    &hid,
                                    lay.inputs.clone(),
                                )
                                .unwrap_or(0..0)
                            } else {
                                lay.inputs.clone()
                            }
                        };
                        let inserted = native_slots::push_into_range(host, level, pos, range, &hid, qty);
                        if inserted > 0 {
                            consume_items_from_inventory(host, player, &hid, inserted);
                            play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.62, 1.15);
                            set_toast(rt, uuid, format!("Inserted {inserted}x {}", short_name(&hid)));
                        } else {
                            set_toast(rt, uuid, "Incompatible or full slot.");
                        }
                    } else {
                        let ok = {
                            let slots = rt.persisted.machine_slots.entry(pos).or_default();
                            if fuel {
                                valid_fuel
                                    && (slots.fuel_item.as_deref() == Some(hid.as_str())
                                        || slots.fuel_item.is_none())
                                    && slots.fuel_count + qty <= 64
                            } else {
                                accepted_input
                                    && (slots.input_item.as_deref() == Some(hid.as_str())
                                        || slots.input_item.is_none())
                                    && slots.input_count + qty <= 64
                            }
                        };
                        if ok {
                            let taken = consume_items_from_inventory(host, player, &hid, qty);
                            let slots = rt.persisted.machine_slots.entry(pos).or_default();
                            if fuel {
                                slots.fuel_item = Some(hid.clone());
                                slots.fuel_count += taken;
                            } else {
                                slots.input_item = Some(hid.clone());
                                slots.input_count += taken;
                            }
                            rt.dirty = true;
                            play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.62, 1.15);
                            set_toast(rt, uuid, format!("Inserted {taken}x {}", short_name(&hid)));
                        } else {
                            set_toast(rt, uuid, "Incompatible item for this slot.");
                        }
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::InstallCoupler { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if !recipes::is_electrifiable_machine(&bid) {
                    set_toast(rt, uuid, "This machine does not take a Power Coupler.");
                } else {
                    // The one the player holds on the cursor is the one they chose.
                    let fitted = machine_ops::coupler_level_at(rt, pos);
                    let on_cursor = cursor_item(&*host, player)
                        .filter(|id| recipes::coupler_spec_for_item(id).is_some());
                    let coupler = on_cursor.clone().or_else(|| {
                        ["baf2:nova_coupler", "baf2:advanced_coupler", "baf2:power_coupler"]
                            .into_iter()
                            .find(|id| count_item_in_inventory(&*host, player, id) > 0)
                            .map(str::to_owned)
                    });
                    match coupler {
                        None => set_toast(rt, uuid, "Craft a Power / Advanced / Nova Coupler first!"),
                        Some(id) if recipes::coupler_spec_for_item(&id).is_some_and(|c| c.0 == fitted) => {
                            set_toast(rt, uuid, format!("Deja equipe: {}.", short_name(&id)));
                        }
                        Some(id) => {
                            let taken = if on_cursor.is_some() {
                                take_one_from_cursor(host, player)
                            } else {
                                consume_items_from_inventory(host, player, &id, 1) > 0
                            };
                            if taken {
                                fit_coupler(host, level, rt, player, pos, &bid, &id);
                            }
                        }
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::RemoveCoupler { pos } => {
                if self
                    .authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                    .is_none()
                {
                    return;
                }
                // Whatever the machine: a Coupler fitted before the machine stopped taking them
                // still comes back to its owner.
                let old_lvl = machine_ops::coupler_level_at(rt, pos);
                rt.persisted.coupler_levels.remove(&pos);
                rt.persisted.electrified.remove(&pos);
                if let Some(cid) = recipes::coupler_item_for_level(old_lvl) {
                    give_item(host, player, cid, 1);
                    rt.dirty = true;
                    set_toast(rt, uuid, format!("Removed {}.", short_name(cid)));
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::CoreToggleCharge { pos } => {
                let Some(slot) = self.authorize_core_access(host, level, rt, player, pos) else {
                    return;
                };
                let Some(isl_id) = rt.slots.island_at_slot(slot).map(str::to_owned) else {
                    return;
                };
                let is_now_active = {
                    let prog = rt.island_progress.entry(isl_id.clone()).or_default();
                    prog.core_charge_active = !prog.core_charge_active;
                    if !prog.core_charge_active {
                        prog.core_charge_elapsed = 0;
                    }
                    prog.core_charge_active
                };
                if !is_now_active {
                    rt.core_charge_frac.retain(|(id, _), _| id != &isl_id);
                }
                rt.dirty = true;
                set_toast(
                    rt,
                    uuid,
                    if is_now_active {
                        "Core Charge Hold started!"
                    } else {
                        "Core Charge Hold paused."
                    },
                );
                push_hud_sync(host, level, rt, player);
            }
            UiAction::BatteryTakeApart { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(bid.as_str(), "baf2:battery_cell" | "baf2:battery_core") {
                    return;
                }
                if let Some((min_p, dims, _, _, blocks)) = detect_battery_multiblock(&*host, level, pos)
                    && let Some(air) = host.block_state_id("minecraft:air")
                {
                    let max_p = [
                        min_p[0] + dims[0] as i32 - 1,
                        min_p[1] + dims[1] as i32 - 1,
                        min_p[2] + dims[2] as i32 - 1,
                    ];
                    let count = blocks.len() as u32;
                    for p in blocks {
                        let _ = level.set_block(
                            host,
                            p,
                            air,
                            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                        );
                        rt.machines.remove(&p);
                        rt.persisted.battery_plans.remove(&p);
                    }
                    rt.persisted.battery_plans.remove(&min_p);
                    rt.persisted.battery_plans.remove(&pos);
                    give_item(host, player, "baf2:battery_cell", count);
                    close_block_viewers_in_box(host, rt, min_p, max_p);
                    host.close_menu(uuid);
                    rt.open_modals.remove(&uuid);
                    rt.open_machine_pos.remove(&uuid);
                    rt.dirty = true;
                    set_toast(rt, uuid, format!("Battery {}x{}x{} disassembled (+{count} Battery Cells).", dims[0], dims[1], dims[2]));
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ColliderToggleHold { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:collider" {
                    return;
                }
                let held = {
                    let st = rt.persisted.colliders.entry(pos).or_default();
                    st.hold = !st.hold;
                    st.hold
                };
                rt.dirty = true;
                set_toast(rt, uuid, if held { "Collider placed on Hold." } else { "Collider resumed." });
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ColliderTakeOutput { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:collider" {
                    return;
                }
                let take = {
                    let st = rt.persisted.colliders.entry(pos).or_default();
                    let n = st.nova_out;
                    st.nova_out = 0;
                    n
                };
                if take > 0 {
                    give_item(host, player, "baf2:nova_matter", take);
                    rt.dirty = true;
                    play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.8, 1.2);
                    set_toast(rt, uuid, format!("+{take}x Nova Matter collected!"));
                } else {
                    set_toast(rt, uuid, "No Nova Matter ready yet.");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ColliderInsertInputs { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:collider" {
                    return;
                }
                let mut added = 0u32;
                let sa_need = 128u32.saturating_sub(rt.persisted.colliders.get(&pos).map(|c| c.star_alloy).unwrap_or(0));
                if sa_need > 0 {
                    let have = count_item_in_inventory(&*host, player, "baf2:star_alloy").min(sa_need);
                    if have > 0 {
                        consume_items_from_inventory(host, player, "baf2:star_alloy", have);
                        rt.persisted.colliders.entry(pos).or_default().star_alloy += have;
                        added += have;
                    }
                }
                let gd_need = 32u32.saturating_sub(rt.persisted.colliders.get(&pos).map(|c| c.glow_dust).unwrap_or(0));
                if gd_need > 0 {
                    let have = count_item_in_inventory(&*host, player, "baf2:glow_dust").min(gd_need);
                    if have > 0 {
                        consume_items_from_inventory(host, player, "baf2:glow_dust", have);
                        rt.persisted.colliders.entry(pos).or_default().glow_dust += have;
                        added += have;
                    }
                }
                if added > 0 {
                    rt.dirty = true;
                    set_toast(rt, uuid, format!("Loaded {added} items into Particle Collider!"));
                } else {
                    set_toast(rt, uuid, "Need Star Alloy (16) and Glow Dust (4) in inventory.");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::MobFarmToggleVoid { pos, drop_idx } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:mob_farm" {
                    return;
                }
                let mask = rt.persisted.mob_farm_void.entry(pos).or_insert(0);
                *mask ^= 1u32 << (drop_idx.min(15));
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::MobFarmLoadCage { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:mob_farm" {
                    return;
                }
                // P0-19: NEVER print free cages! Consume a REAL `baf2:caged_*` item from player's
                // hand or inventory, refunding any previous cage currently installed in slot 0.
                let cages = [
                    "baf2:caged_cow",
                    "baf2:caged_pig",
                    "baf2:caged_sheep",
                    "baf2:caged_draugr_zombie",
                    "baf2:caged_draugr_skeleton",
                    "baf2:caged_cave_golem",
                    "baf2:caged_magma_golem",
                ];
                let existing = native_slots::read_slot(&*host, level, pos, 0);
                let held_cage = held_main_hand(&*host, player)
                    .map(|(id, _)| id)
                    .filter(|id| recipes::mob_name_for_cage_item(id).is_some());
                let chosen_cage = held_cage.or_else(|| {
                    cages
                        .iter()
                        .copied()
                        .find(|&cid| {
                            existing.as_ref().map(|(e, _)| e.as_str()) != Some(cid)
                                && count_item_in_inventory(&*host, player, cid) > 0
                        })
                        .or_else(|| {
                            cages
                                .iter()
                                .copied()
                                .find(|&cid| count_item_in_inventory(&*host, player, cid) > 0)
                        })
                        .map(str::to_owned)
                });
                if let Some(citem) = chosen_cage
                    && let Some(mname) = recipes::mob_name_for_cage_item(&citem)
                {
                    // Swap actual stacks. Neither the old cage nor its replacement is
                    // credited twice if the machine refuses the write.
                    let swapped = host.transaction(|host, _| {
                        let be = native_slots::be_at(&*host, level, pos).ok_or(())?;
                        let old = be.item_slot(&*host, 0).map_err(|_| ())?;
                        let (slot, stack) = player
                            .inventory_slots(&*host)
                            .ok_or(())?
                            .into_iter()
                            .find(|(_, stack)| stack.item().id(&*host) == citem)
                            .ok_or(())?;
                        let split = stack.split(1);
                        player.set_inventory_slot(host, slot, split.remainder).map_err(|_| ())?;
                        if !native_slots::write_stack(host, be, 0, split.taken) {
                            return Err(());
                        }
                        if let Some(previous) = old {
                            player.give_stack(host, previous).map_err(|_| ())?;
                        }
                        Ok(())
                    });
                    if swapped.is_ok() {
                        rt.persisted.mob_farm_mobs.insert(pos, mname.to_owned());
                        rt.dirty = true;
                        play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.72, 1.1);
                        set_toast(rt, uuid, format!("Mob Farm chargé : {mname}."));
                    } else {
                        set_toast(rt, uuid, "Impossible de charger la Mob Cage.");
                    }
                } else {
                    set_toast(
                        rt,
                        uuid,
                        "Capturez d'abord une créature avec une Mob Cage dans votre inventaire !",
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SynthSetPlant { pos, item_id } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::UI_INTERACT_MAX_DIST_SQ)
                else {
                    return;
                };
                if bid != "baf2:synthesizer" || !security::is_valid_synth_plant(&item_id) {
                    return;
                }
                rt.persisted.synth_plants.insert(pos, item_id.clone());
                rt.dirty = true;
                set_toast(rt, uuid, format!("Synthesizer taught: {}.", short_name(&item_id)));
                push_hud_sync(host, level, rt, player);
            }
            UiAction::TerminalTake { item_id, amount } => {
                let Some(slot) = self.authorize_terminal_access(host, level, rt, player, false) else {
                    return;
                };
                let mut left = amount.clamp(1, security::MAX_TERMINAL_TAKE_AMOUNT);
                let mut taken_total = 0u32;
                let silo_coords: Vec<[i32; 3]> = rt
                    .machines
                    .iter()
                    .filter(|&(p, id)| {
                        matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo")
                            && slot.contains_xz(*p)
                    })
                    .map(|(&p, _)| p)
                    .collect();
                for sp in silo_coords {
                    if left == 0 {
                        break;
                    }
                    if let Some(s) = rt.persisted.silos.get_mut(&sp)
                        && s.item == item_id
                        && s.count > 0
                    {
                        let pull = s.count.min(left);
                        s.count -= pull;
                        if s.count == 0 && !s.locked {
                            s.item.clear();
                        }
                        left -= pull;
                        taken_total += pull;
                        sync_silo_visual(host, level, rt, sp);
                    }
                }
                if taken_total > 0 {
                    give_item(host, player, &item_id, taken_total);
                    rt.dirty = true;
                    let at_a_block = rt.open_modals.get(&uuid).is_some_and(|open| {
                        open.kind == ModalKind::WirelessTerminal && open.block_id == "baf2:wireless_terminal"
                    });
                    if at_a_block {
                        record_quest_event_by(rt, player, QuestEvent::TerminalTake);
                    } else {
                        record_quest_event_by(rt, player, QuestEvent::PocketTerminalTake);
                    }
                    set_toast(rt, uuid, format!("Terminal: took {taken_total}x {}", short_name(&item_id)));
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::TerminalStore { item_id, all } => {
                let Some(slot) = self.authorize_terminal_access(host, level, rt, player, false) else {
                    return;
                };
                let have = count_unworn_in_inventory(&*host, player, &item_id);
                if have == 0 && count_item_in_inventory(&*host, player, &item_id) > 0 {
                    set_toast(rt, uuid, gear::WORN_REFUSED);
                }
                let want = if all { have } else { have.min(64) };
                if want > 0 {
                    let mut left = want;
                    let mut stored_total = 0u32;
                    let silo_coords: Vec<([i32; 3], u32)> = rt
                        .machines
                        .iter()
                        .filter(|&(p, id)| {
                            matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo")
                                && slot.contains_xz(*p)
                        })
                        .map(|(&p, id)| (p, silo_cap_for_id(id)))
                        .collect();
                    for (sp, cap) in silo_coords {
                        if left == 0 {
                            break;
                        }
                        let entry = rt.persisted.silos.entry(sp).or_default();
                        if entry.item == item_id || (entry.item.is_empty() && !entry.locked) {
                            let room = cap.saturating_sub(entry.count);
                            let put = room.min(left);
                            if put > 0 {
                                entry.item = item_id.clone();
                                entry.count += put;
                                left -= put;
                                stored_total += put;
                                sync_silo_visual(host, level, rt, sp);
                            }
                        }
                    }
                    if stored_total > 0 {
                        consume_unworn_from_inventory(host, player, &item_id, stored_total);
                        rt.dirty = true;
                        set_toast(rt, uuid, format!("Terminal: stored {stored_total}x {}", short_name(&item_id)));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::OpenPocketTerminal => {
                let Some(slot) = self.authorize_terminal_access(host, level, rt, player, true) else {
                    return;
                };
                let [ox, oy, oz] = slot.anchor();
                open_modal_for_player(
                    host,
                    level,
                    rt,
                    player,
                    ModalKind::WirelessTerminal,
                    [ox, oy + 1, oz],
                    "baf2:pocket_terminal",
                    "",
                    false,
                );
            }
            UiAction::OpenIslandPower => {
                let [ox, oy, oz] = rt.slot_for_player(uuid).anchor();
                open_modal_for_player(
                    host,
                    level,
                    rt,
                    player,
                    ModalKind::IslandPower,
                    [ox, oy + 1, oz],
                    "baf2:charge_vault",
                    "",
                    false,
                );
            }
            UiAction::OpenWaterDetails { pos, cryo } => {
                if self
                    .authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                    .is_none()
                {
                    return;
                }
                open_modal_for_player(
                    host,
                    level,
                    rt,
                    player,
                    ModalKind::WaterNetwork,
                    pos,
                    "baf2:fluid_pipe",
                    "",
                    cryo,
                );
            }
            UiAction::OpenBench { bench_id } => {
                if !self.authorize_bench_access(host, level, rt, player, &bench_id) {
                    return;
                }
                let [ox, oy, oz] = rt.slot_for_player(uuid).anchor();
                let bid = bench_id_for_block(&bench_id);
                open_modal_for_player(
                    host,
                    level,
                    rt,
                    player,
                    ModalKind::Bench,
                    [ox, oy + 1, oz],
                    bid,
                    bid,
                    false,
                );
            }
            UiAction::OpenQuests => {
                let [ox, oy, oz] = rt.slot_for_player(uuid).anchor();
                open_modal_for_player(
                    host,
                    level,
                    rt,
                    player,
                    ModalKind::Quests,
                    [ox, oy + 1, oz],
                    "baf2:homestead_core",
                    "",
                    false,
                );
            }
            UiAction::ToggleQuestGuide => {
                let cur_tick = rt.tick;
                if !rt.security.allow_pref_write(uuid, cur_tick) {
                    return;
                }
                let disabled = if rt.persisted.quest_guide_disabled.contains(&uuid) {
                    rt.persisted.quest_guide_disabled.remove(&uuid);
                    set_toast(rt, uuid, "3D Quest Guide: ON");
                    false
                } else {
                    rt.persisted.quest_guide_disabled.insert(uuid);
                    set_toast(rt, uuid, "3D Quest Guide: OFF");
                    true
                };
                if let Some(db) = shared_world_db() {
                    let pname = player.name(&*host).unwrap_or_default();
                    let _ = db.update_player_prefs(
                        &format_uuid_dashed(uuid),
                        &pname,
                        world_db::PlayerPrefsPatch {
                            quest_guide_disabled: Some(disabled),
                            ..Default::default()
                        },
                    );
                }
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SetQuestGuide { enabled } => {
                let cur_tick = rt.tick;
                if !rt.security.allow_pref_write(uuid, cur_tick) {
                    return;
                }
                let disabled = !enabled;
                let was_disabled = rt.persisted.quest_guide_disabled.contains(&uuid);
                if was_disabled == disabled {
                    return;
                }
                if disabled {
                    rt.persisted.quest_guide_disabled.insert(uuid);
                } else {
                    rt.persisted.quest_guide_disabled.remove(&uuid);
                }
                if let Some(db) = shared_world_db() {
                    let pname = player.name(&*host).unwrap_or_default();
                    let _ = db.update_player_prefs(
                        &format_uuid_dashed(uuid),
                        &pname,
                        world_db::PlayerPrefsPatch {
                            quest_guide_disabled: Some(disabled),
                            ..Default::default()
                        },
                    );
                }
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SetQuestSounds { enabled } => {
                if enabled {
                    rt.quest_sounds_muted.remove(&uuid);
                } else {
                    rt.quest_sounds_muted.insert(uuid);
                }
            }
            UiAction::SetWildsMinimapMode { mode } => {
                let cur_tick = rt.tick;
                if !rt.security.allow_pref_write(uuid, cur_tick) {
                    return;
                }
                let clamped = mode.min(2);
                rt.player_wilds_minimap_mode.insert(uuid, clamped);
                if let Some(db) = shared_world_db() {
                    let pname = player.name(&*host).unwrap_or_default();
                    let _ = db.update_player_prefs(
                        &format_uuid_dashed(uuid),
                        &pname,
                        world_db::PlayerPrefsPatch {
                            wilds_minimap_mode: Some(clamped),
                            ..Default::default()
                        },
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorPlanResize { pos, axis, delta } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let (anchor, observed) = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                        .map(|d| (d.min_pos, d.dims))
                        .unwrap_or((pos, [4; 3]))
                };
                let ax = (axis as usize).min(2);
                let plan = rt.persisted.reactor_plans.entry(anchor).or_insert_with(|| reactor::ReactorPlan::from_bounds(observed));
                let next = (plan.dims[ax] as i32 + delta as i32).clamp(4, 12) as u32;
                plan.dims[ax] = next;
                plan.plan_mode = true;
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorToggleGuide { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let (anchor, observed) = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                        .map(|d| (d.min_pos, d.dims))
                        .unwrap_or((pos, [4; 3]))
                };
                let plan = rt.persisted.reactor_plans.entry(anchor).or_insert_with(|| reactor::ReactorPlan::from_bounds(observed));
                plan.guide_on = !plan.guide_on;
                let on = plan.guide_on;
                rt.dirty = true;
                set_toast(rt, uuid, if on { "Reactor 3D Guide: ON" } else { "Reactor 3D Guide: OFF" });
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorToggleGlass { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let (anchor, observed) = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                        .map(|d| (d.min_pos, d.dims))
                        .unwrap_or((pos, [4; 3]))
                };
                let plan = rt.persisted.reactor_plans.entry(anchor).or_insert_with(|| reactor::ReactorPlan::from_bounds(observed));
                plan.use_glass = !plan.use_glass;
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorFillShell { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let (anchor, observed) = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos)
                        .map(|d| (d.min_pos, d.dims))
                        .unwrap_or((pos, [4; 3]))
                };
                rt.persisted.reactor_plans.entry(anchor).or_insert_with(|| reactor::ReactorPlan::from_bounds(observed));
                let (pf, pg) = v5_systems::fill_reactor_shell(host, level, rt, player, anchor);
                if pf + pg > 0 {
                    play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.85, 1.15);
                    set_toast(rt, uuid, format!("Fill Shell: placed {pf} Frame + {pg} Glass!"));
                    // If the shell is now completely formed, exit Plan Mode automatically!
                    let det_valid = {
                        let reader = reactor::WorldBlockReader {
                            host: &*host,
                            level,
                            port_modes: &rt.persisted.reactor_port_modes,
                        };
                        reactor::detect_multiblock(&reader, anchor).is_some_and(|d| d.valid)
                    };
                    if det_valid
                        && let Some(p) = rt.persisted.reactor_plans.get_mut(&anchor)
                    {
                        p.plan_mode = false;
                        p.guide_on = false;
                    }
                    recompute_fluid_networks(host, level, rt, 0.0);
                } else {
                    set_toast(rt, uuid, "Need Reactor Frame / Glass in inventory or Silos.");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::ReactorEnterPlan { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !reactor::is_nuclear_block(&bid) {
                    return;
                }
                let det_dims = {
                    let reader = reactor::WorldBlockReader {
                        host: &*host,
                        level,
                        port_modes: &rt.persisted.reactor_port_modes,
                    };
                    reactor::detect_multiblock(&reader, pos).map(|d| (d.min_pos, d.dims))
                };
                let (anchor, dims) = det_dims.unwrap_or((pos, [4, 4, 4]));
                let plan = rt.persisted.reactor_plans.entry(anchor).or_default();
                plan.dims = [dims[0].clamp(4, 12), dims[1].clamp(4, 12), dims[2].clamp(4, 12)];
                plan.plan_mode = !plan.plan_mode;
                if plan.plan_mode {
                    plan.guide_on = true;
                }
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::BatteryPlanResize { pos, axis, delta } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(bid.as_str(), "baf2:battery_cell" | "baf2:battery_core") {
                    return;
                }
                let anchor = detect_battery_multiblock(&*host, level, pos)
                    .map(|(min_p, _, _, _, _)| min_p)
                    .unwrap_or(pos);
                let ax = (axis as usize).min(2);
                let plan = rt.persisted.battery_plans.entry(anchor).or_default();
                let next = (plan.dims[ax] as i32 + delta as i32).clamp(2, 12) as u32;
                plan.dims[ax] = next;
                plan.plan_mode = true;
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::BatteryToggleGuide { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(bid.as_str(), "baf2:battery_cell" | "baf2:battery_core") {
                    return;
                }
                let anchor = detect_battery_multiblock(&*host, level, pos)
                    .map(|(min_p, _, _, _, _)| min_p)
                    .unwrap_or(pos);
                let plan = rt.persisted.battery_plans.entry(anchor).or_default();
                plan.guide_on = !plan.guide_on;
                let on = plan.guide_on;
                rt.dirty = true;
                set_toast(rt, uuid, if on { "Battery 3D Guide: ON" } else { "Battery 3D Guide: OFF" });
                push_hud_sync(host, level, rt, player);
            }
            UiAction::BatteryFillShell { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(bid.as_str(), "baf2:battery_cell" | "baf2:battery_core") {
                    return;
                }
                let anchor = detect_battery_multiblock(&*host, level, pos)
                    .map(|(min_p, _, _, _, _)| min_p)
                    .unwrap_or(pos);
                let placed = v5_systems::fill_battery_shell(host, level, rt, player, anchor);
                if placed > 0 {
                    play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.85, 1.15);
                    set_toast(rt, uuid, format!("Fill Shell: placed {placed} Battery Cells!"));
                } else {
                    set_toast(rt, uuid, "Need Battery Cells in inventory or Silos.");
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::BatteryEnterPlan { pos } => {
                let Some(bid) =
                    self.authorize_world_pos(host, level, rt, player, pos, security::MULTIBLOCK_UI_MAX_DIST_SQ)
                else {
                    return;
                };
                if !matches!(bid.as_str(), "baf2:battery_cell" | "baf2:battery_core") {
                    return;
                }
                let (anchor, dims) = detect_battery_multiblock(&*host, level, pos)
                    .map(|(min_p, d, _, _, _)| (min_p, d))
                    .unwrap_or((pos, [2, 2, 2]));
                let plan = rt.persisted.battery_plans.entry(anchor).or_default();
                plan.dims = [dims[0].clamp(2, 12), dims[1].clamp(2, 12), dims[2].clamp(2, 12)];
                plan.plan_mode = !plan.plan_mode;
                if plan.plan_mode {
                    plan.guide_on = true;
                }
                rt.dirty = true;
                push_hud_sync(host, level, rt, player);
            }
            UiAction::TerminalTakeFill { item_id } => {
                // Fill up to 8 stacks (512 items) from island Silos via authorized TerminalTake!
                self.handle_ui_action(
                    host,
                    level,
                    rt,
                    uuid,
                    UiAction::TerminalTake {
                        item_id,
                        amount: 512,
                    },
                );
            }
            UiAction::OpenPlayerProfile { target } => {
                self.open_player_profile_modal(host, level, rt, player, &target);
            }
            UiAction::SocialVisitPlayer { target } => {
                self.social_request_visit(host, level, rt, player, &target);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SocialTpaPlayer { target, here } => {
                self.social_send_tpa(host, level, rt, player, &target, here);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SocialTradePlayer { target } => {
                self.social_request_trade(host, level, rt, player, &target);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SocialCoopInvite => {
                self.social_create_coop_invite(host, level, rt, player);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SocialCoopKick { target } => {
                self.social_kick_coop_member(host, level, rt, player, &target);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SocialToggleIgnore { target } => {
                self.social_toggle_ignore(host, rt, player, &target);
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SocialReportPlayer { target, reason } => {
                match self.social_submit_report(host, player, &target, &reason) {
                    Ok(rid) => set_toast(rt, uuid, format!("Signalement #{rid} envoyé au Staff.")),
                    Err(e) => set_toast(rt, uuid, e),
                }
                push_hud_sync(host, level, rt, player);
            }
            UiAction::SocialSetIslandPrivacy { public } => {
                self.social_set_island_privacy(host, overworld, rt, player, public);
                push_hud_sync(host, overworld, rt, player);
            }
            UiAction::RequestIslandHub => {
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::SwitchIslandById { island_id } => {
                self.switch_player_active_island(host, overworld, rt, player, &island_id, true);
            }
            UiAction::CreateNewIsland {
                name,
                access_mode,
                icon_item,
                tagline,
            } => {
                self.create_new_player_island(
                    host,
                    overworld,
                    rt,
                    player,
                    &name,
                    access_mode,
                    &icon_item,
                    &tagline,
                );
            }
            UiAction::UpdateIslandMeta {
                island_id,
                name,
                icon_item,
                tagline,
            } => {
                let uuid_str = format_uuid_dashed(uuid);
                if let Some(db) = shared_world_db() {
                    match db.update_island_meta(&island_id, &uuid_str, &name, &icon_item, &tagline) {
                        Ok(true) => set_toast(rt, uuid, "Identité de l'île mise à jour !"),
                        Ok(false) => set_toast(rt, uuid, "Seul le propriétaire peut modifier cette île."),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::SetIslandAccessMode {
                island_id,
                access_mode,
            } => {
                let uuid_str = format_uuid_dashed(uuid);
                if let Some(db) = shared_world_db() {
                    match db.set_island_access_mode(&island_id, &uuid_str, access_mode) {
                        Ok(true) => {
                            if !access_mode.allows_visitors() {
                                let cancelled = rt.social.cancel_visits_for_island(&island_id);
                                for req in cancelled {
                                    if let Some(rp) = host.player(req.requester) {
                                        let _ = rp.tell(
                                            host,
                                            Text::literal(format!(
                                                "[Visite] {} est passée en mode Privé : demande annulée.",
                                                req.island_name
                                            )),
                                        );
                                    }
                                }
                            }
                            set_toast(
                                rt,
                                uuid,
                                format!("Accès île : {}.", access_mode.label(true)),
                            );
                        }
                        Ok(false) => {
                            set_toast(rt, uuid, "Seul le propriétaire peut modifier l'accès.");
                        }
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::DeleteIsland { island_id } => {
                self.delete_player_island(host, overworld, rt, player, &island_id);
            }
            UiAction::ResetIsland { island_id } => {
                self.reset_player_island(host, overworld, rt, player, &island_id);
            }
            UiAction::TransferIslandOwnership {
                island_id,
                target_name,
            } => {
                let uuid_str = format_uuid_dashed(uuid);
                if let Some(db) = shared_world_db() {
                    match db.transfer_island_ownership(&island_id, &uuid_str, &target_name) {
                        Ok((new_owner_uuid, new_owner_name)) => {
                            set_toast(
                                rt,
                                uuid,
                                format!("Propriété transférée à {new_owner_name}."),
                            );
                            if let Some(nu) = parse_uuid_dashed(&new_owner_uuid)
                                && let Some(np) = host.player(nu)
                            {
                                let _ = np.tell(
                                    host,
                                    Text::literal("[Île] Vous êtes désormais propriétaire de l'île Co-op !"),
                                );
                            }
                        }
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::JoinCoopCode { code } => {
                if let Err(msg) = self.check_profile_switch_allowed(host, overworld, rt, player) {
                    set_toast(rt, uuid, msg);
                    self.push_island_hub_sync(host, overworld, rt, player);
                    return;
                }
                let tick = rt.tick;
                if let Some(retry_secs) = rt.social.coop_join_retry_after_secs(uuid, tick) {
                    set_toast(
                        rt,
                        uuid,
                        format!("Trop de tentatives invalides — réessayez dans {retry_secs}s."),
                    );
                    self.push_island_hub_sync(host, overworld, rt, player);
                    return;
                }
                let uuid_str = format_uuid_dashed(uuid);
                let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                let is_guest = self.staff.is_guest(uuid);
                if let Some(db) = shared_world_db() {
                    host.close_menu(uuid);
                    if let Err(e) = self.checkpoint_player_profile_inventory(&*host, rt, player) {
                        set_toast(rt, uuid, format!("Erreur sauvegarde inventaire : {e}"));
                        self.push_island_hub_sync(host, overworld, rt, player);
                        return;
                    }
                    match db.join_coop_by_code_with_quota(&code, &uuid_str, &pname, is_guest) {
                        Ok(isl) => {
                            grant_modded_achievement(host, overworld, rt, player, "baf2:first_coop");
                            self.switch_player_active_island(
                                host,
                                overworld,
                                rt,
                                player,
                                &isl.island_id,
                                true,
                            );
                            return;
                        }
                        Err(e) => {
                            rt.social.record_coop_join_failure(uuid, tick);
                            set_toast(rt, uuid, e);
                        }
                    }
                }
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::LeaveCoopIsland { island_id } => {
                if let Err(msg) = self.check_profile_switch_allowed(host, overworld, rt, player) {
                    set_toast(rt, uuid, msg);
                    self.push_island_hub_sync(host, overworld, rt, player);
                    return;
                }
                let uuid_str = format_uuid_dashed(uuid);
                let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
                let was_active =
                    rt.player_home_island.get(&uuid).map(String::as_str) == Some(island_id.as_str());
                if was_active {
                    host.close_menu(uuid);
                    let _ = self.checkpoint_player_profile_inventory(&*host, rt, player);
                }
                if let Some(db) = shared_world_db() {
                    match db.leave_coop_island(&island_id, &uuid_str) {
                        Ok(true) => {
                            set_toast(rt, uuid, "Vous avez quitté cette île Co-op.");
                            if was_active
                                && let Ok((fb, _)) = db.ensure_player_island(&uuid_str, &pname)
                            {
                                self.switch_player_active_island(
                                    host,
                                    overworld,
                                    rt,
                                    player,
                                    &fb.island_id,
                                    false,
                                );
                                self.push_island_hub_sync(host, overworld, rt, player);
                                return;
                            }
                        }
                        Ok(false) => {
                            set_toast(
                                rt,
                                uuid,
                                "Vous êtes propriétaire : transférez d'abord la propriété.",
                            );
                        }
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::RevokeCoopInvite { code } => {
                let uuid_str = format_uuid_dashed(uuid);
                if let Some(db) = shared_world_db()
                    && let Some(active_id) = rt.player_home_island.get(&uuid).cloned()
                {
                    match db.revoke_coop_invite(&active_id, &uuid_str, &code) {
                        Ok(true) => set_toast(rt, uuid, format!("Code {code} révoqué.")),
                        Ok(false) => set_toast(rt, uuid, "Code introuvable."),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::RespondSocialRequest {
                kind,
                requester_name,
                accept,
            } => {
                self.respond_social_request_from_ui(
                    host,
                    overworld,
                    rt,
                    player,
                    &kind,
                    &requester_name,
                    accept,
                );
            }
            UiAction::KickIslandVisitor { target_name } => {
                // Drop lock safety: kick_visitor_from_island locks runtime itself; use helper with rt!
                self.kick_visitor_from_island_with_rt(host, overworld, rt, player, &target_name);
                self.push_island_hub_sync(host, overworld, rt, player);
            }
            UiAction::ClaimRecoveryChest => {
                self.claim_recovery_chest_from_ui(host, overworld, rt, player);
            }
            UiAction::VisitIslandById { island_id } => {
                self.visit_island_by_id(host, overworld, rt, player, &island_id);
            }
        }
    }
}

