//! `Baf2Engine` anti-grief, world-border and dimension protection hooks.

use super::*;

impl Baf2Engine {
    pub(crate) fn hook_portal_spawn(&self, _: &dyn LevelHost, event: &mut PortalSpawnEvent) -> Flow {
        event.cancelled = true;
        Flow::Cancel
    }

    pub(crate) fn hook_entity_travel_to_dimension(
        &self,
        _: &mut dyn ServerHost,
        event: &mut EntityTravelToDimensionEvent<'_>,
    ) -> Flow {
        if matches!(event.cause, "nether_portal" | "end_portal" | "end_gateway")
            || matches!(event.dimension, "minecraft:the_nether" | "minecraft:the_end")
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_explosion_start(
        &self,
        _: &mut dyn ServerHost,
        event: &mut ExplosionStartEvent<'_>,
    ) -> Flow {
        if matches!(
            event.explosion.dimension,
            DIM_HUB | DIM_WILDS_TRANSIT | DIM_ISLANDS
        ) || is_wilds_dimension(event.explosion.dimension)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_explosion_detonate(
        &self,
        _host: &mut dyn ServerHost,
        event: &mut ExplosionDetonateEvent<'_>,
    ) {
        if matches!(event.dimension, DIM_HUB | DIM_WILDS_TRANSIT | DIM_ISLANDS)
            || is_wilds_dimension(event.dimension)
        {
            event.blocks.clear();
            event.entities.clear();
        }
    }

    pub(crate) fn hook_tnt_primed(&self, host: &mut dyn ServerHost, event: &mut TntPrimedEvent) -> Flow {
        let dim = event
            .player
            .and_then(|u| host.player(u))
            .map(|p| player_dim_id(&*host, p))
            .unwrap_or_else(|| DIM_ISLANDS.to_owned());
        if matches!(dim.as_str(), DIM_HUB | DIM_WILDS_TRANSIT | DIM_ISLANDS)
            || is_wilds_dimension(&dim)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_piston_pre(&self, level: &dyn LevelHost, event: &mut PistonPreEvent<'_>) -> Flow {
        let dim = border_guard::level_dimension_id(&event.dimension);
        let piston_pos = [event.piston.x, event.piston.y, event.piston.z];
        let push_arr: Vec<[i32; 3]> = event.push.iter().map(|b| [b.x, b.y, b.z]).collect();
        let destroy_arr: Vec<[i32; 3]> = event.destroy.iter().map(|b| [b.x, b.y, b.z]).collect();
        let illegal = border_guard::piston_action_is_illegal(
            &dim,
            piston_pos,
            event.direction,
            &push_arr,
            &destroy_arr,
            |p| {
                level
                    .block_state(p)
                    .and_then(|st| level.state_block(st))
                    .map(str::to_owned)
            },
        );
        if illegal {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_bucket_empty(&self, host: &mut dyn ServerHost, event: &mut BucketEmptyEvent<'_>) -> Flow {
        if let Some(player) = host.player(event.player)
            && let Some(level) = EntityRef::from(player).level(&*host)
            && !self.enforce_edit_permission(host, level, player, event.pos)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_fill_bucket(&self, host: &mut dyn ServerHost, event: &mut FillBucketEvent<'_>) -> Flow {
        if let Some(player) = host.players().acting_player()
            && let Some(level) = EntityRef::from(player).level(&*host)
            && !self.enforce_edit_permission(host, level, player, event.pos)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_fluid_place_block(
        &self,
        level: &dyn LevelHost,
        event: &mut FluidPlaceBlockEvent<'_>,
    ) -> Flow {
        let dim = border_guard::level_dimension_id(&event.dimension);
        if dim == DIM_HUB || dim == DIM_WILDS_TRANSIT || is_wilds_dimension(&dim) {
            event.cancelled = true;
            return Flow::Cancel;
        }
        if dim == DIM_ISLANDS {
            let from = [event.liquid_pos.x, event.liquid_pos.y, event.liquid_pos.z];
            let to = [event.pos.x, event.pos.y, event.pos.z];
            if !border_guard::same_slot_xz(from, to)
                || !border_guard::pos_within_slot_and_y(
                    SlotCoord::from_world_xz(from[0], from[2]),
                    to,
                )
                || level
                    .state_block(event.state)
                    .is_some_and(border_guard::is_protected_world_block)
            {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_block_spread(&self, level: &dyn LevelHost, event: &mut BlockSpreadEvent<'_>) -> Flow {
        let dim = border_guard::level_dimension_id(&event.dimension);
        if dim == DIM_HUB || dim == DIM_WILDS_TRANSIT || is_wilds_dimension(&dim) {
            event.cancelled = true;
            return Flow::Cancel;
        }
        if dim == DIM_ISLANDS {
            let from = [event.from.x, event.from.y, event.from.z];
            let to = [event.to.x, event.to.y, event.to.z];
            if !border_guard::same_slot_xz(from, to)
                || !border_guard::pos_within_slot_and_y(
                    SlotCoord::from_world_xz(from[0], from[2]),
                    to,
                )
                || level
                    .block_state(to)
                    .and_then(|st| level.state_block(st))
                    .is_some_and(border_guard::is_protected_world_block)
            {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_dispenser_acts(
        &self,
        host: &mut dyn ServerHost,
        event: &mut DispenserActsEvent<'_>,
    ) -> Option<Dispensed> {
        if event.dimension == DIM_HUB || event.dimension == DIM_WILDS_TRANSIT {
            return Some((Some(event.stack.clone()), 1001));
        }
        if event.dimension == DIM_ISLANDS {
            let d = border_guard::direction_delta(event.facing);
            let target = [event.pos[0] + d[0], event.pos[1] + d[1], event.pos[2] + d[2]];
            let slot = SlotCoord::from_world_xz(event.pos[0], event.pos[2]);
            let protected = host
                .level(DIM_ISLANDS)
                .and_then(|lvl| lvl.block(&*host, target))
                .is_some_and(|k| border_guard::is_protected_world_block(&k.id(&*host)));
            if !border_guard::pos_within_slot_and_y(slot, target) || protected {
                return Some((Some(event.stack.clone()), 1001));
            }
        }
        None
    }

    pub(crate) fn hook_hopper_pickup_item(
        &self,
        _: &dyn LevelHost,
        event: &mut HopperPickupItemEvent<'_>,
    ) -> Flow {
        let dim = border_guard::level_dimension_id(&event.dimension);
        if dim == DIM_HUB || dim == DIM_WILDS_TRANSIT {
            event.cancelled = true;
            return Flow::Cancel;
        }
        if dim == DIM_ISLANDS {
            let slot = SlotCoord::from_world_xz(event.pos.x, event.pos.z);
            if let Ok(rt) = self.runtime.try_lock()
                && !rt.slots.is_slot_strictly_active(slot)
            {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_container_opened(
        &self,
        host: &mut dyn ServerHost,
        event: &mut ContainerOpenedEvent<'_>,
    ) -> Flow {
        let Some(player) = host.player(event.player) else {
            return Flow::Continue;
        };
        if event.kind.contains("ender_chest") {
            if self.staff.is_quarantined_staff(event.player) {
                event.cancelled = true;
                let _ = player.tell(
                    host,
                    Text::literal("[Staff] Ender Chest désactivé en mode /staff ou Admin Lab."),
                );
                return Flow::Cancel;
            }
            let in_combat = self
                .runtime
                .lock()
                .map(|rt| rt.pvp_combat_remaining_secs(event.player) > 0)
                .unwrap_or(false);
            if in_combat {
                event.cancelled = true;
                if let Some(level) = host.level(DIM_ISLANDS) {
                    let mut rt = self.runtime.lock().unwrap();
                    set_toast(&mut rt, event.player, "Ender Chest verrouillé en combat PvP !");
                    push_hud_sync(host, level, &mut rt, player);
                }
                return Flow::Cancel;
            }
            return Flow::Continue;
        }
        if let Some(pos) = event.pos
            && let Some(level) = EntityRef::from(player).level(&*host)
        {
            let dim_id = level_dim_id(&*host, level);
            let bid = level.block(&*host, pos).map(|k| k.id(&*host)).unwrap_or_default();
            if !security::is_hub_public_ui_block(&dim_id, &bid)
                && !self.enforce_edit_permission(host, level, player, pos)
            {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_entity_interact(
        &self,
        host: HostSide,
        event: &mut EntityInteractEvent<'_>,
    ) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return None;
        };
        if event.kind == "minecraft:player" {
            return None;
        }
        let player = host.players().acting_player()?;
        if event.dimension == DIM_HUB || event.dimension == DIM_WILDS_TRANSIT {
            return Some(InteractionResult::Consume);
        }
        // An animal of a farm of the Wild gives what it gives to a click too, and nothing else
        // is done to it (no shearing, no leash, no feeding).
        if is_wilds_dimension(event.dimension) {
            let mut rt = self.runtime.lock().unwrap();
            if let Some((kind, post)) = rt.wilds_mobs.animal(event.entity as u32) {
                if event.hand == Hand::Main
                    && let Some(level) = EntityRef::from(player).level(&*host)
                {
                    tend_wilds_animal(host, level, &mut rt, player, kind, post);
                }
                return Some(InteractionResult::Consume);
            }
        }
        if event.dimension == DIM_ISLANDS
            && let Some(level) = host.level(DIM_ISLANDS)
            && let Some(ppos) = EntityRef::from(player).position(&*host)
        {
            let bp = [
                ppos[0].floor() as i32,
                ppos[1].floor() as i32,
                ppos[2].floor() as i32,
            ];
            if !self.enforce_edit_permission(host, level, player, bp) {
                return Some(InteractionResult::Consume);
            }
        }
        None
    }

    pub(crate) fn hook_entity_interact_specific(
        &self,
        host: &mut dyn ServerHost,
        event: &mut EntityInteractSpecificEvent<'_>,
    ) -> Flow {
        if event.kind == "minecraft:player" {
            return Flow::Continue;
        }
        if let Some(player) = host.players().acting_player()
            && let Some(level) = EntityRef::from(player).level(&*host)
        {
            let dim_id = level_dim_id(&*host, level);
            if dim_id == DIM_HUB || dim_id == DIM_WILDS_TRANSIT {
                event.cancelled = true;
                return Flow::Cancel;
            }
            if dim_id == DIM_ISLANDS {
                let bp = [
                    event.location[0].floor() as i32,
                    event.location[1].floor() as i32,
                    event.location[2].floor() as i32,
                ];
                if !self.enforce_edit_permission(host, level, player, bp) {
                    event.cancelled = true;
                    return Flow::Cancel;
                }
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_armor_stand_manipulate(
        &self,
        host: &mut dyn ServerHost,
        event: &mut ArmorStandManipulateEvent<'_>,
    ) -> Flow {
        if let Some(player) = host.player(event.player)
            && let Some(level) = EntityRef::from(player).level(&*host)
            && let Some(ppos) = EntityRef::from(player).position(&*host)
        {
            let bp = [
                ppos[0].floor() as i32,
                ppos[1].floor() as i32,
                ppos[2].floor() as i32,
            ];
            if !self.enforce_edit_permission(host, level, player, bp) {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_hanging_break(
        &self,
        host: &mut dyn ServerHost,
        event: &mut HangingBreakEvent<'_>,
    ) -> Flow {
        if event.dimension == DIM_HUB || event.dimension == DIM_WILDS_TRANSIT {
            event.cancelled = true;
            return Flow::Cancel;
        }
        if let Some(puuid) = event.player
            && let Some(player) = host.player(puuid)
            && let Some(level) = host.level(event.dimension)
            && !self.enforce_edit_permission(host, level, player, event.pos)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_hanging_place(
        &self,
        host: &mut dyn ServerHost,
        event: &mut HangingPlaceEvent<'_>,
    ) -> Flow {
        if let Some(player) = host.player(event.player)
            && let Some(level) = EntityRef::from(player).level(&*host)
            && !self.enforce_edit_permission(host, level, player, event.pos)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_vehicle_damage(
        &self,
        host: &mut dyn ServerHost,
        event: &mut VehicleDamageEvent<'_>,
    ) -> Flow {
        if let Some(player) = host.players().acting_player()
            && let Some(level) = EntityRef::from(player).level(&*host)
            && let Some(ppos) = EntityRef::from(player).position(&*host)
        {
            let bp = [
                ppos[0].floor() as i32,
                ppos[1].floor() as i32,
                ppos[2].floor() as i32,
            ];
            if !self.enforce_edit_permission(host, level, player, bp) {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_block_burn(&self, _: &dyn LevelHost, event: &mut BlockBurnEvent) -> Flow {
        let dim = border_guard::level_dimension_id(&event.dimension);
        if matches!(dim.as_str(), DIM_HUB | DIM_WILDS_TRANSIT | DIM_ISLANDS)
            || is_wilds_dimension(&dim)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_block_ignite(&self, _: &dyn LevelHost, event: &mut BlockIgniteEvent<'_>) -> Flow {
        let dim = border_guard::level_dimension_id(&event.dimension);
        if matches!(dim.as_str(), DIM_HUB | DIM_WILDS_TRANSIT | DIM_ISLANDS)
            || is_wilds_dimension(&dim)
        {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn hook_farmland_trample(&self, _: &dyn LoopContext, event: &mut FarmlandTrampleEvent) -> Flow {
        // P0-16: Block ALL non-player (mob) farmland trampling everywhere (Wilds farms + islands),
        // and block player trampling in Hub, Transit, The Wilds (D-10), and non-member islands!
        let Ok(rt) = self.runtime.try_lock() else {
            event.cancelled = true;
            return Flow::Cancel;
        };
        let Some(&puuid) = rt.player_entity_ids.get(&event.entity) else {
            event.cancelled = true;
            return Flow::Cancel;
        };
        let dim = rt
            .player_dims
            .get(&puuid)
            .map(String::as_str)
            .unwrap_or(DIM_ISLANDS);
        if dim == DIM_HUB || dim == DIM_WILDS_TRANSIT || is_wilds_dimension(dim) {
            event.cancelled = true;
            return Flow::Cancel;
        }
        if dim == DIM_ISLANDS {
            let Some(db) = shared_world_db() else {
                event.cancelled = true;
                return Flow::Cancel;
            };
            if multiplayer::can_player_edit_in_dimension(
                db,
                &rt.slots,
                dim,
                &format_uuid_dashed(puuid),
                event.pos,
            )
            .is_err()
            {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    pub(crate) fn hook_bonemeal(&self, host: HostSide, event: &mut BonemealEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let dim = border_guard::level_dimension_id(&event.dimension);
        if dim == DIM_HUB || dim == DIM_WILDS_TRANSIT {
            event.cancelled = true;
            return Flow::Cancel;
        }
        if let Some(puuid) = event.player
            && let Some(player) = host.player(puuid)
            && let Some(level) = host.level(&dim)
        {
            let pos = [event.pos.x, event.pos.y, event.pos.z];
            if !self.enforce_edit_permission(host, level, player, pos) {
                event.cancelled = true;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

}
