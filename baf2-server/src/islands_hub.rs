//! Multi-Island Profiles, Isolated Profile Inventories, 3-Mode Access Visits, Wilds Profile Keys,
//! and On-Demand `(B)` Hub Snapshot Builder (`ADR-0021`).

use super::*;
use horizon_baf2_proto::{
    IslandAccessMode, IslandHubSnapshot, IslandInviteCodeView, IslandMemberView,
    IslandProfileCard, IslandVisitorView, LeaderboardIslandView, MAX_COOP_ISLANDS_ACCOUNT,
    MAX_ISLANDS_GUEST, MAX_OWNED_ISLANDS_ACCOUNT, OnlinePlayerTravelView,
    island_diameter_for_tier,
};

/// Deterministic 128-bit key for per-profile Wilds tracking `(player_uuid, island_id)` (`ADR-0021`).
///
/// Each island profile gets its own harvest counts, chests, and expedition streak within a 3h cycle
/// (zero exploit because profile inventories are strictly isolated, and Co-op sessions stay fresh!).
pub(crate) fn wilds_profile_key(player_uuid: u128, island_id: Option<&str>) -> u128 {
    let Some(isl) = island_id.filter(|s| !s.is_empty()) else {
        return player_uuid;
    };
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325 ^ (player_uuid as u64);
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4 ^ ((player_uuid >> 64) as u64);
    for &b in isl.as_bytes() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_mul(0x0100_0000_01b3) ^ u64::from(b).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    // Final avalanche mix (SplitMix64-style)
    h1 ^= h1 >> 30;
    h1 = h1.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h1 ^= h1 >> 27;
    h1 = h1.wrapping_mul(0x94d0_49bb_1331_11eb);
    h1 ^= h1 >> 31;

    h2 ^= h2 >> 30;
    h2 = h2.wrapping_mul(0x94d0_49bb_1331_11eb);
    h2 ^= h2 >> 27;
    h2 = h2.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h2 ^= h2 >> 31;

    (u128::from(h1) << 64) | u128::from(h2)
}

/// Resolves the active Wilds profile key for `player_uuid` from live runtime state.
pub(crate) fn wilds_profile_uid(rt: &FactoryRuntime, player_uuid: u128) -> u128 {
    wilds_profile_key(
        player_uuid,
        rt.player_home_island.get(&player_uuid).map(String::as_str),
    )
}

/// Captures a player's full 41-slot inventory (hotbar, bag, armor, offhand) including exact tool wear.
pub(crate) fn capture_player_profile_inventory(
    host: &dyn ServerHost,
    player: PlayerRef,
) -> Vec<world_db::SavedProfileSlot> {
    player
        .inventory_slots(host)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(slot, stack)| {
            let count = stack.count();
            if count == 0 {
                return None;
            }
            Some(world_db::SavedProfileSlot {
                slot,
                item_id: stack.item().id(host),
                count,
                damage: stack.damage(),
            })
        })
        .collect()
}

/// Clears a player's inventory cleanly and restores every saved slot + exact durability/wear.
pub(crate) fn restore_player_profile_inventory(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    slots: &[world_db::SavedProfileSlot],
) {
    crate::staff::clear_player_inventory(host, player);
    for entry in slots {
        if entry.count == 0 || entry.item_id.is_empty() {
            continue;
        }
        let Some(mut stack) = make_stack(&*host, &entry.item_id, entry.count) else {
            continue;
        };
        if entry.damage > 0 {
            stack.set_damage(entry.damage);
        }
        if entry.slot < 41 {
            if player.set_inventory_slot(host, entry.slot, Some(stack)).is_err() {
                let mut fallback = make_stack(&*host, &entry.item_id, entry.count);
                if let Some(ref mut fs) = fallback {
                    if entry.damage > 0 {
                        fs.set_damage(entry.damage);
                    }
                    let _ = player.give_stack(host, fs.clone());
                }
            }
        } else {
            let _ = player.give_stack(host, stack);
        }
    }
}

/// Grants a fresh Minefactory starter kit once for a brand-new profile (`ADR-0021`).
pub(crate) fn grant_profile_starter_kit(host: &mut dyn ServerHost, player: PlayerRef) {
    crate::staff::clear_player_inventory(host, player);
    for &(item_id, count) in STARTER_KIT {
        let _ = give_item(host, player, item_id, count);
    }
}

impl Baf2Engine {
    /// Fail-closed precondition guard before switching, creating, deleting, or resetting a profile.
    pub(crate) fn check_profile_switch_allowed(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) -> Result<(), String> {
        let uuid = player.uuid();
        if self.staff.is_quarantined_staff(uuid)
            || player_dim_id(&*host, player) == horizon_baf2_proto::DIM_ADMIN_LAB
        {
            return Err("Quittez d'abord /staff ou l'Admin Lab avant de changer de profil d'île.".into());
        }
        if check_pvp_combat_locked(host, level, rt, player) {
            return Err("Action bloquée en combat PvP.".into());
        }
        if rt.extraction_channels.contains_key(&uuid) {
            return Err("Attendez la fin de l'extraction en cours.".into());
        }
        if player_dim_id(&*host, player) == DIM_WILDS_TRANSIT {
            return Err("Attendez la fin du transit Wilds.".into());
        }
        if let Ok(trades) = self.trades.lock()
            && trades.active_session(uuid).is_some()
        {
            return Err("Terminez ou annulez votre /trade avant de changer d'île.".into());
        }
        Ok(())
    }

    /// Saves the player's current survival inventory to `player_island_inventories` for their active island.
    pub(crate) fn checkpoint_player_profile_inventory(
        &self,
        host: &dyn ServerHost,
        rt: &FactoryRuntime,
        player: PlayerRef,
    ) -> Result<(), String> {
        let uuid = player.uuid();
        if self.staff.is_quarantined_staff(uuid)
            || player_dim_id(host, player) == horizon_baf2_proto::DIM_ADMIN_LAB
        {
            return Ok(());
        }
        let Some(active_id) = rt.player_home_island.get(&uuid) else {
            return Ok(());
        };
        let Some(db) = shared_world_db() else {
            return Err("Base monde indisponible.".into());
        };
        let slots = capture_player_profile_inventory(host, player);
        db.save_profile_inventory(&format_uuid_dashed(uuid), active_id, &slots, true)
    }

    /// Builds the rich on-demand `(B)` Hub snapshot (`IslandHubSnapshot`) for `uuid`.
    pub(crate) fn build_island_hub_snapshot(
        &self,
        host: &dyn Host,
        rt: &FactoryRuntime,
        uuid: u128,
    ) -> IslandHubSnapshot {
        let uuid_str = format_uuid_dashed(uuid);
        let is_guest = self.staff.is_guest(uuid);
        let viewer_is_staff = host
            .player(uuid)
            .map(|p| {
                self.staff
                    .effective_role(uuid, p.permission_level(host).unwrap_or(0))
                    .is_staff()
            })
            .unwrap_or(false);
        let active_island_id = rt.player_home_island.get(&uuid).cloned().unwrap_or_default();
        let online_map: HashMap<u128, (String, String)> = self
            .online_players
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();
        let online_uuids: HashSet<String> =
            online_map.keys().map(|&u| format_uuid_dashed(u)).collect();
        let now = world_db::unix_now();

        let Some(db) = shared_world_db() else {
            return IslandHubSnapshot {
                active_island_id,
                owned_max: if is_guest { MAX_ISLANDS_GUEST } else { MAX_OWNED_ISLANDS_ACCOUNT },
                coop_max: if is_guest { MAX_ISLANDS_GUEST } else { MAX_COOP_ISLANDS_ACCOUNT },
                is_guest,
                ..Default::default()
            };
        };

        let all_rows = db.list_player_islands(&uuid_str).unwrap_or_default();
        let mut owned_islands = Vec::new();
        let mut coop_islands = Vec::new();
        for row in all_rows {
            let isl = row.island;
            let is_owner = row.role == world_db::MemberRole::Owner;
            let is_active = isl.island_id == active_island_id;
            let slot_opt = rt.slots.slot_for_island(&isl.island_id);
            let loaded = slot_opt.is_some();
            let (core_tier, power, power_cap, power_net, machines, belts) = if let Some(slot) = slot_opt {
                let prog = rt.slot_progress(slot);
                let (m, b) = count_machines_and_belts_for_slot(rt, slot);
                (
                    prog.core_tier.clamp(1, MAX_CORE_TIER),
                    slot_power_get(rt, slot),
                    power_capacity_for_slot(rt, slot),
                    slot_power_net(rt, slot),
                    m,
                    b,
                )
            } else {
                (
                    isl.core_tier.clamp(1, MAX_CORE_TIER),
                    isl.power,
                    4_000.0_f64.max(isl.power),
                    0.0,
                    0,
                    0,
                )
            };
            let online_members = db
                .list_island_members(&isl.island_id)
                .unwrap_or_default()
                .iter()
                .filter(|m| online_uuids.contains(&m.player_uuid))
                .count()
                .min(u8::MAX as usize) as u8;

            let card = IslandProfileCard {
                island_id: isl.island_id,
                name: isl.name,
                icon_item: isl.icon_item,
                tagline: isl.tagline,
                owner_uuid: isl.owner_uuid,
                owner_name: row.owner_name,
                is_owner,
                is_active,
                loaded,
                access_mode: isl.access_mode,
                core_tier,
                island_size: island_diameter_for_tier(core_tier),
                power,
                power_cap,
                power_net,
                machines,
                belts,
                member_count: row.member_count,
                online_members,
                last_active_at: isl.last_active_at,
            };
            if is_owner {
                owned_islands.push(card);
            } else {
                coop_islands.push(card);
            }
        }

        let active_members: Vec<IslandMemberView> = if active_island_id.is_empty() {
            Vec::new()
        } else {
            db.list_island_members(&active_island_id)
                .unwrap_or_default()
                .into_iter()
                .map(|m| IslandMemberView {
                    online: online_uuids.contains(&m.player_uuid),
                    uuid: m.player_uuid,
                    name: m.display_name,
                    is_owner: m.role == world_db::MemberRole::Owner,
                })
                .collect()
        };

        let is_active_owner = active_members
            .iter()
            .any(|m| m.is_owner && m.uuid == uuid_str);

        let active_invites: Vec<IslandInviteCodeView> = if is_active_owner && !active_island_id.is_empty() {
            db.list_active_coop_invites(&active_island_id)
                .unwrap_or_default()
                .into_iter()
                .map(|inv| IslandInviteCodeView {
                    code: inv.code,
                    uses_count: inv.uses_count,
                    max_uses: inv.max_uses,
                    expires_in_secs: inv.expires_at.saturating_sub(now).max(0) as u64,
                })
                .collect()
        } else {
            Vec::new()
        };

        // Live non-member visitors standing on the player's active island
        let mut active_visitors = Vec::new();
        if let Some(active_slot) = rt.slots.slot_for_island(&active_island_id) {
            let member_uuids: HashSet<&str> =
                active_members.iter().map(|m| m.uuid.as_str()).collect();
            for p in online_map.keys().filter_map(|&u| host.player(u)) {
                let pu = p.uuid();
                if self.staff.is_vanished(pu) && !viewer_is_staff {
                    continue;
                }
                let pu_str = format_uuid_dashed(pu);
                if member_uuids.contains(pu_str.as_str()) {
                    continue;
                }
                if player_dim_id(host, p) != DIM_ISLANDS {
                    continue;
                }
                if let Some(pos) = EntityRef::from(p).position(host) {
                    let bp = [
                        pos[0].floor() as i32,
                        pos[1].floor() as i32,
                        pos[2].floor() as i32,
                    ];
                    if active_slot.contains_xz(bp) {
                        active_visitors.push(IslandVisitorView {
                            name: p.name(host).unwrap_or_else(|| "Joueur".into()),
                            uuid: pu_str,
                        });
                    }
                }
            }
        }

        let pending_requests = rt.social.list_pending_requests_for(
            uuid,
            (!active_island_id.is_empty()).then_some(active_island_id.as_str()),
            rt.tick,
        );

        // Travel counts & online players directory (strictly anti-vanish filtered `DA-16`)
        let mut hub_players_count = 0u16;
        let mut wilds_players_count = 0u16;
        let mut online_players = Vec::new();
        for p in online_map.keys().filter_map(|&u| host.player(u)) {
            let pu = p.uuid();
            if self.staff.is_vanished(pu) && !viewer_is_staff {
                continue;
            }
            let p_dim = player_dim_id(host, p);
            if p_dim == DIM_HUB {
                hub_players_count = hub_players_count.saturating_add(1);
            } else if is_wilds_dimension(&p_dim) {
                wilds_players_count = wilds_players_count.saturating_add(1);
            }
            let map_label = if p_dim == DIM_HUB {
                "Hub"
            } else if is_wilds_dimension(&p_dim) {
                "Wilds"
            } else if p_dim == horizon_baf2_proto::DIM_ADMIN_LAB {
                "Lab"
            } else {
                "Îles"
            };
            let p_isl_id = rt
                .player_home_island
                .get(&pu)
                .cloned()
                .or_else(|| online_map.get(&pu).map(|(_, id)| id.clone()))
                .unwrap_or_default();
            let p_isl_row = (!p_isl_id.is_empty())
                .then(|| db.find_island_by_id(&p_isl_id).ok().flatten())
                .flatten();
            let p_slot = rt.slots.slot_for_island(&p_isl_id);
            let tier = p_slot
                .map(|s| rt.slot_progress(s).core_tier.clamp(1, MAX_CORE_TIER))
                .or_else(|| p_isl_row.as_ref().map(|r| r.core_tier))
                .unwrap_or(1);
            online_players.push(OnlinePlayerTravelView {
                name: p.name(host).unwrap_or_else(|| "Engineer".into()),
                map_label: map_label.to_owned(),
                island_id: p_isl_id.clone(),
                island_name: p_isl_row
                    .as_ref()
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| "Usine".into()),
                island_icon: p_isl_row
                    .as_ref()
                    .map(|r| r.icon_item.clone())
                    .unwrap_or_else(|| horizon_baf2_proto::DEFAULT_ISLAND_ICON_ITEM.to_owned()),
                island_tier: tier,
                access_mode: p_isl_row
                    .as_ref()
                    .map(|r| r.access_mode)
                    .unwrap_or(IslandAccessMode::Private),
                island_loaded: p_slot.is_some_and(|s| rt.slots.is_slot_strictly_active(s)),
                is_self: pu == uuid,
            });
        }
        online_players.sort_by(|a, b| {
            a.is_self
                .cmp(&b.is_self)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        online_players.truncate(40);

        let wilds_regen_secs = rt
            .wilds
            .as_ref()
            .map(|w| (w.next_reset_unix - now).max(0) as u64)
            .unwrap_or(0);

        let my_island_ids: HashSet<&str> = owned_islands
            .iter()
            .chain(coop_islands.iter())
            .map(|c| c.island_id.as_str())
            .collect();
        let leaderboard: Vec<LeaderboardIslandView> = db
            .leaderboard(10)
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(idx, row)| {
                let is_active_loaded = rt
                    .slots
                    .slot_for_island(&row.island_id)
                    .is_some_and(|s| rt.slots.is_slot_strictly_active(s));
                let is_own = my_island_ids.contains(row.island_id.as_str());
                let online_visitable = is_active_loaded
                    && !is_own
                    && row.access_mode.allows_visitors()
                    && self.staff.is_island_quarantined(&row.island_id).is_none();
                LeaderboardIslandView {
                    rank: (idx + 1) as u8,
                    island_id: row.island_id,
                    name: row.name,
                    icon_item: row.icon_item,
                    tagline: row.tagline,
                    owner_name: row.owner_name,
                    core_tier: row.core_tier,
                    star_forge_deliveries: row.star_forge_deliveries,
                    member_count: row.member_count.min(u8::MAX as u32) as u8,
                    access_mode: row.access_mode,
                    online_visitable,
                    is_own_island: is_own,
                }
            })
            .collect();

        let delete_cooldown_secs = db
            .get_delete_or_reset_cooldown_remaining(&uuid_str)
            .unwrap_or(0);
        let unclaimed_recovery_batches = db
            .count_unclaimed_recovery_batches(&uuid_str)
            .unwrap_or(0);

        IslandHubSnapshot {
            active_island_id,
            owned_islands,
            coop_islands,
            owned_max: if is_guest { MAX_ISLANDS_GUEST } else { MAX_OWNED_ISLANDS_ACCOUNT },
            coop_max: if is_guest { MAX_ISLANDS_GUEST } else { MAX_COOP_ISLANDS_ACCOUNT },
            is_guest,
            delete_cooldown_secs,
            unclaimed_recovery_batches,
            active_members,
            active_invites,
            active_visitors,
            pending_requests,
            hub_players_count,
            wilds_players_count,
            wilds_regen_secs,
            online_players,
            leaderboard,
        }
    }

    /// Pushes a full `HudSync` carrying the on-demand `(B)` `IslandHubSnapshot` to `player`.
    pub(crate) fn push_island_hub_sync(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        let mut sync = build_hud_sync(&*host, level, rt, uuid);
        sync.island_hub = Some(self.build_island_hub_snapshot(&*host, rt, uuid));
        if let Ok(bytes) = serde_json::to_vec(&sync) {
            rt.last_hud_sent.insert(uuid, (bytes.clone(), rt.tick));
            let _ = host.send_payload_to_players(&[player], &sync_payload_id(), PayloadBytes(bytes));
        }
    }

    /// Atomically switches `player` to another island profile they belong to (owned or Co-op),
    /// swapping their isolated per-profile inventory + durability cleanly and teleporting them on-site.
    pub(crate) fn switch_player_active_island(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        target_island_id: &str,
        close_modal: bool,
    ) {
        let uuid = player.uuid();
        if let Err(msg) = self.check_profile_switch_allowed(host, level, rt, player) {
            set_toast(rt, uuid, msg);
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let Some(db) = shared_world_db() else {
            set_toast(rt, uuid, "Base monde indisponible.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        let uuid_str = format_uuid_dashed(uuid);
        let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());

        // Already active? Simply return home!
        if rt.player_home_island.get(&uuid).map(String::as_str) == Some(target_island_id) {
            if close_modal {
                host.close_menu(uuid);
                rt.open_modals.remove(&uuid);
                rt.open_machine_pos.remove(&uuid);
            }
            self.request_return_home(host, level, rt, player);
            return;
        }

        // Verify membership BEFORE touching inventory or slots (fail-closed!)
        let Ok(Some(_)) = db.get_member_role(target_island_id, &uuid_str) else {
            set_toast(rt, uuid, "Vous n'êtes pas membre de cette île.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };

        // 1. Close any open menu FIRST so held/cursor slots return to inventory before checkpointing!
        host.close_menu(uuid);
        rt.open_modals.remove(&uuid);
        rt.open_machine_pos.remove(&uuid);
        if let Err(e) = self.checkpoint_player_profile_inventory(&*host, rt, player) {
            set_toast(rt, uuid, format!("Erreur sauvegarde inventaire : {e}"));
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }

        // 2. Update active_island_id in SQLite
        let target_row = match db.set_active_island(&uuid_str, &pname, target_island_id) {
            Ok(row) => row,
            Err(e) => {
                set_toast(rt, uuid, e);
                self.push_island_hub_sync(host, level, rt, player);
                return;
            }
        };

        // 3. Detach from old island slot (enters 30s grace if last member; stays Active if Co-op online!)
        let _ = Self::detach_member_from_slots(host, rt, &uuid_str);

        // 4. Swap player inventory to target profile (or grant starter kit 1× if brand-new profile!)
        match db.load_profile_inventory(&uuid_str, target_island_id) {
            Ok(Some(rec)) => {
                restore_player_profile_inventory(host, player, &rec.slots);
                if !rec.starter_kit_granted {
                    for &(item_id, count) in STARTER_KIT {
                        let _ = give_item(host, player, item_id, count);
                    }
                    let snap = capture_player_profile_inventory(&*host, player);
                    let _ = db.save_profile_inventory(&uuid_str, target_island_id, &snap, true);
                }
            }
            _ => {
                grant_profile_starter_kit(host, player);
                let snap = capture_player_profile_inventory(&*host, player);
                let _ = db.save_profile_inventory(&uuid_str, target_island_id, &snap, true);
            }
        }
        let _ = db.set_meta(&format!("dat_island:{uuid_str}"), target_island_id);

        // 5. Update runtime tracking & clear per-profile transient bookmarks so zero false banners fire!
        rt.player_home_island.insert(uuid, target_row.island_id.clone());
        rt.quest_banner_seen.remove(&uuid);
        rt.quest_banners.remove(&uuid);
        rt.homing_return.remove(&uuid);
        rt.extraction_channels.remove(&uuid);
        rt.player_barrier_cur.remove(&uuid);
        if close_modal {
            host.close_menu(uuid);
            rt.open_modals.remove(&uuid);
            rt.open_machine_pos.remove(&uuid);
        }
        if let Ok(mut map) = self.online_players.lock() {
            map.insert(uuid, (pname, target_row.island_id.clone()));
        }
        self.refresh_online_counters();

        // 6. Acquire target island slot & teleport cleanly onto it
        let tick_now = rt.tick;
        if let Some(w) = rt.wilds.as_mut() {
            w.remove_transit_player(uuid);
            w.grant_sky_drop_immunity(uuid, tick_now);
        }
        let (slot, ready) = match rt
            .slots
            .acquire_for_member(&target_row.island_id, &uuid_str, Some(uuid))
        {
            slot_manager::AcquireOutcome::AlreadyLoaded { slot, ready } => (slot, ready),
            slot_manager::AcquireOutcome::NeedsLoad { slot } => {
                self.enqueue_island_load(host, rt, &target_row.island_id, slot, db, Some(&target_row));
                (slot, false)
            }
            slot_manager::AcquireOutcome::WaitForUnload { slot } => (slot, false),
        };
        let spawn = slot.spawn_pos();
        let dest = if ready {
            spawn
        } else {
            [spawn[0], spawn[1] + 2.0, spawn[2]]
        };
        let _ = EntityRef::from(player).teleport_to_level(
            host,
            DIM_ISLANDS,
            dest,
            Some([180.0, 10.0]),
        );
        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
        rt.player_dims.insert(uuid, DIM_ISLANDS.to_owned());
        apply_dynamic_view_distance(host, rt, player, DIM_ISLANDS);
        play_oneshot(host, level, rt, player, "baf2:teleport_whoosh", 0.78, 1.08);
        set_toast(
            rt,
            uuid,
            format!("Profil actif : {} (T{})", target_row.name, tier_short_code(target_row.core_tier)),
        );
        if let Some(loc) = self.capture_player_last_location(&*host, rt, player) {
            rt.last_location_checkpoints.insert(uuid, loc.clone());
            let _ = db.save_player_last_location(&loc);
        }
        push_hud_sync(host, level, rt, player);
    }

    /// Creates a new owned island profile and switches cleanly onto it (`ADR-0021`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_new_player_island(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        name: &str,
        access_mode: IslandAccessMode,
        icon_item: &str,
        tagline: &str,
    ) {
        let uuid = player.uuid();
        if let Err(msg) = self.check_profile_switch_allowed(host, level, rt, player) {
            set_toast(rt, uuid, msg);
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let Some(db) = shared_world_db() else {
            set_toast(rt, uuid, "Base monde indisponible.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        // Close any open menu FIRST, then save current profile inventory BEFORE creating & switching!
        host.close_menu(uuid);
        rt.open_modals.remove(&uuid);
        rt.open_machine_pos.remove(&uuid);
        if let Err(e) = self.checkpoint_player_profile_inventory(&*host, rt, player) {
            set_toast(rt, uuid, format!("Erreur sauvegarde inventaire : {e}"));
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let uuid_str = format_uuid_dashed(uuid);
        let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        let is_guest = self.staff.is_guest(uuid);
        match db.create_player_island(
            &uuid_str,
            &pname,
            is_guest,
            name,
            access_mode,
            icon_item,
            tagline,
        ) {
            Ok(new_row) => {
                // Switch seamlessly onto the brand-new profile (old profile already saved above!)
                let _ = Self::detach_member_from_slots(host, rt, &uuid_str);
                grant_profile_starter_kit(host, player);
                let snap = capture_player_profile_inventory(&*host, player);
                let _ = db.save_profile_inventory(&uuid_str, &new_row.island_id, &snap, true);
                let _ = db.set_meta(&format!("dat_island:{uuid_str}"), &new_row.island_id);

                rt.player_home_island.insert(uuid, new_row.island_id.clone());
                rt.quest_banner_seen.remove(&uuid);
                rt.quest_banners.remove(&uuid);
                rt.homing_return.remove(&uuid);
                rt.player_barrier_cur.remove(&uuid);
                host.close_menu(uuid);
                rt.open_modals.remove(&uuid);
                rt.open_machine_pos.remove(&uuid);
                if let Ok(mut map) = self.online_players.lock() {
                    map.insert(uuid, (pname, new_row.island_id.clone()));
                }
                self.refresh_online_counters();

                let (slot, ready) = match rt.slots.acquire_for_member(
                    &new_row.island_id,
                    &uuid_str,
                    Some(uuid),
                ) {
                    slot_manager::AcquireOutcome::AlreadyLoaded { slot, ready } => (slot, ready),
                    slot_manager::AcquireOutcome::NeedsLoad { slot } => {
                        self.enqueue_island_load(host, rt, &new_row.island_id, slot, db, Some(&new_row));
                        (slot, false)
                    }
                    slot_manager::AcquireOutcome::WaitForUnload { slot } => (slot, false),
                };
                let spawn = slot.spawn_pos();
                let dest = if ready {
                    spawn
                } else {
                    [spawn[0], spawn[1] + 2.0, spawn[2]]
                };
                let _ = EntityRef::from(player).teleport_to_level(
                    host,
                    DIM_ISLANDS,
                    dest,
                    Some([180.0, 10.0]),
                );
                let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
                rt.player_dims.insert(uuid, DIM_ISLANDS.to_owned());
                apply_dynamic_view_distance(host, rt, player, DIM_ISLANDS);
                play_oneshot(host, level, rt, player, "baf2:island_expand", 0.82, 1.1);
                set_toast(rt, uuid, format!("Nouvelle île créée : {} !", new_row.name));
                push_hud_sync(host, level, rt, player);
            }
            Err(e) => {
                set_toast(rt, uuid, e);
                self.push_island_hub_sync(host, level, rt, player);
            }
        }
    }

    /// Safely deletes a solo owned island (`ADR-0021`), pinning an automatic recovery snapshot
    /// in `island_history.sqlite` first and seamlessly switching to the player's fallback island.
    pub(crate) fn delete_player_island(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        island_id: &str,
    ) {
        let uuid = player.uuid();
        if let Err(msg) = self.check_profile_switch_allowed(host, level, rt, player) {
            set_toast(rt, uuid, msg);
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let Some(db) = shared_world_db() else {
            set_toast(rt, uuid, "Base monde indisponible.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        let uuid_str = format_uuid_dashed(uuid);
        let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        let was_active = rt.player_home_island.get(&uuid).map(String::as_str) == Some(island_id);

        // Pin automatic safety snapshot BEFORE deletion so Staff can always recover an accident!
        if let Some(hist) = shared_history()
            && let Ok(Some(vblob)) = db.load_island_voxel_blob(island_id)
            && let Ok(Some(sjson)) = db.load_island_state_blob(island_id)
        {
            let _ = hist.record_pinned_snapshot(
                island_id,
                "pin_pre_delete",
                &format!("Auto-sauvegarde avant suppression par {pname}"),
                &vblob,
                &sjson,
                0,
                world_db::unix_now(),
            );
        }

        // Attempt atomic DB deletion (verifies cooldown, owner, solo-only, and >= 1 fallback island!)
        let fallback_row = match db.delete_solo_island(island_id, &uuid_str) {
            Ok(fb) => fb,
            Err(e) => {
                set_toast(rt, uuid, e);
                self.push_island_hub_sync(host, level, rt, player);
                return;
            }
        };

        // If the deleted island was resident in Overworld, wipe it cleanly (wipe-only: row is deleted!)
        if let Some((old_slot, was_loading)) = rt.slots.mark_force_unloading(island_id) {
            if was_loading {
                let mut kept = Vec::with_capacity(rt.load_jobs.len());
                for mut job in rt.load_jobs.drain(..) {
                    if job.island_id == island_id {
                        job.release_tickets(host);
                    } else {
                        kept.push(job);
                    }
                }
                rt.load_jobs = kept;
            }
            let _ = clear_slot_logic_state(host, rt, island_id, old_slot, true);
            rt.unload_jobs
                .push(IslandUnloadJob::new_wipe_only(island_id.to_owned(), old_slot));
            self.ensure_overworld_ticking(host, rt);
        }

        if was_active {
            // Switch to fallback profile & restore its saved inventory!
            match db.load_profile_inventory(&uuid_str, &fallback_row.island_id) {
                Ok(Some(rec)) => restore_player_profile_inventory(host, player, &rec.slots),
                _ => {
                    grant_profile_starter_kit(host, player);
                    let snap = capture_player_profile_inventory(&*host, player);
                    let _ = db.save_profile_inventory(&uuid_str, &fallback_row.island_id, &snap, true);
                }
            }
            rt.player_home_island.insert(uuid, fallback_row.island_id.clone());
            let _ = db.set_meta(&format!("dat_island:{uuid_str}"), &fallback_row.island_id);
            rt.player_last_quest_hash.remove(&uuid);
            rt.quest_guide_cache.remove(&uuid);
            rt.quest_banner_seen.remove(&uuid);
            rt.quest_banners.remove(&uuid);
            rt.homing_return.remove(&uuid);
            if let Ok(mut map) = self.online_players.lock() {
                map.insert(uuid, (pname, fallback_row.island_id.clone()));
            }
            self.refresh_online_counters();

            let (slot, ready) = match rt.slots.acquire_for_member(
                &fallback_row.island_id,
                &uuid_str,
                Some(uuid),
            ) {
                slot_manager::AcquireOutcome::AlreadyLoaded { slot, ready } => (slot, ready),
                slot_manager::AcquireOutcome::NeedsLoad { slot } => {
                    self.enqueue_island_load(host, rt, &fallback_row.island_id, slot, db, Some(&fallback_row));
                    (slot, false)
                }
                slot_manager::AcquireOutcome::WaitForUnload { slot } => (slot, false),
            };
            let spawn = slot.spawn_pos();
            let dest = if ready {
                spawn
            } else {
                [spawn[0], spawn[1] + 2.0, spawn[2]]
            };
            let _ = EntityRef::from(player).teleport_to_level(
                host,
                DIM_ISLANDS,
                dest,
                Some([180.0, 10.0]),
            );
            let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
            rt.player_dims.insert(uuid, DIM_ISLANDS.to_owned());
        }

        set_toast(
            rt,
            uuid,
            format!("Île supprimée. Profil actif : {}.", fallback_row.name),
        );
        self.push_island_hub_sync(host, level, rt, player);
    }

    /// Resets a solo owned island back to fresh Tier 1 starter + fresh profile inventory (`ADR-0021`).
    pub(crate) fn reset_player_island(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        island_id: &str,
    ) {
        let uuid = player.uuid();
        if let Err(msg) = self.check_profile_switch_allowed(host, level, rt, player) {
            set_toast(rt, uuid, msg);
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let Some(db) = shared_world_db() else {
            set_toast(rt, uuid, "Base monde indisponible.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        let uuid_str = format_uuid_dashed(uuid);
        let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        if let Ok(rem) = db.get_delete_or_reset_cooldown_remaining(&uuid_str)
            && rem > 0
        {
            set_toast(
                rt,
                uuid,
                format!("Cooldown reset actif : réessayez dans {} min.", rem.div_ceil(60)),
            );
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let Ok(Some(isl_row)) = db.find_island_by_id(island_id) else {
            set_toast(rt, uuid, "Île introuvable.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        if isl_row.owner_uuid != uuid_str {
            set_toast(rt, uuid, "Seul le propriétaire peut réinitialiser cette île.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let members = db.list_island_members(island_id).unwrap_or_default();
        if members.len() > 1 {
            set_toast(
                rt,
                uuid,
                "Reset bloqué : retirez d'abord les membres Co-op ou transférez la propriété.",
            );
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }

        // Pin automatic pre-reset safety snapshot in `island_history.sqlite`
        if let Some(hist) = shared_history()
            && let Ok(Some(vblob)) = db.load_island_voxel_blob(island_id)
            && let Ok(Some(sjson)) = db.load_island_state_blob(island_id)
        {
            let _ = hist.record_pinned_snapshot(
                island_id,
                "pin_pre_reset",
                &format!("Auto-sauvegarde avant reset T1 par {pname}"),
                &vblob,
                &sjson,
                0,
                world_db::unix_now(),
            );
        }

        // Write fresh starter voxel & logic blobs into SQLite
        let starter_voxel = island_store::build_fresh_starter_snapshot();
        let starter_bcount = starter_voxel.block_count();
        let Ok(vblob) = island_store::encode_voxel_snapshot_gzip(&starter_voxel) else {
            set_toast(rt, uuid, "Erreur d'encodage starter.");
            return;
        };
        let fresh_logic = IslandLogicSnapshot::default();
        let sjson = serde_json::to_string(&fresh_logic).unwrap_or_else(|_| "{}".into());
        if let Err(e) = db.overwrite_island_from_vault(
            island_id,
            &isl_row.name,
            isl_row.allow_visitors,
            &vblob,
            starter_bcount,
            &sjson,
            1,
            1,
            0,
            0,
            0.0,
            1,
            "[]",
        ) {
            set_toast(rt, uuid, format!("Erreur reset île : {e}"));
            return;
        }
        let _ = db.clear_profile_inventory_for_island(island_id);
        let _ = db.record_player_reset_cooldown(&uuid_str);

        let is_active = rt.player_home_island.get(&uuid).map(String::as_str) == Some(island_id);
        if is_active {
            let _ = db.set_meta(&format!("dat_island:{uuid_str}"), island_id);
            grant_profile_starter_kit(host, player);
            let snap = capture_player_profile_inventory(&*host, player);
            let _ = db.save_profile_inventory(&uuid_str, island_id, &snap, true);
            rt.player_last_quest_hash.remove(&uuid);
            rt.quest_guide_cache.remove(&uuid);
            rt.quest_banner_seen.remove(&uuid);
            rt.quest_banners.remove(&uuid);
            rt.homing_return.remove(&uuid);
            host.close_menu(uuid);
            rt.open_modals.remove(&uuid);
            rt.open_machine_pos.remove(&uuid);
        }

        // Force-reload slot cleanly if currently loaded
        if let Some((old_slot, was_loading)) = rt.slots.mark_force_unloading(island_id) {
            if was_loading {
                let mut kept = Vec::with_capacity(rt.load_jobs.len());
                for mut job in rt.load_jobs.drain(..) {
                    if job.island_id == island_id {
                        job.release_tickets(host);
                    } else {
                        kept.push(job);
                    }
                }
                rt.load_jobs = kept;
            }
            let _ = clear_slot_logic_state(host, rt, island_id, old_slot, true);
            rt.unload_jobs
                .push(IslandUnloadJob::new_wipe_only(island_id.to_owned(), old_slot));
            if is_active {
                // Temporarily move player to Hub safety pad while wipe finishes, then reload cleanly on requeue!
                let _ = EntityRef::from(player).teleport_to_level(
                    host,
                    DIM_HUB,
                    HOME_POS,
                    Some([180.0, 10.0]),
                );
                rt.player_dims.insert(uuid, DIM_HUB.to_owned());
                rt.pending_reacquire
                    .push((island_id.to_owned(), uuid_str.clone(), vec![uuid]));
            }
            self.ensure_overworld_ticking(host, rt);
        }

        set_toast(
            rt,
            uuid,
            format!("{} réinitialisée au Palier 1 (sauvegarde secours créée) !", isl_row.name),
        );
        self.push_island_hub_sync(host, level, rt, player);
    }

    /// Visits `island_id` from `(B) Voyages` or Top-10 (`Open` -> direct read-only TP; `Request` -> `/visit` request).
    pub(crate) fn visit_island_by_id(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        island_id: &str,
    ) {
        let uuid = player.uuid();
        if check_pvp_combat_locked(host, level, rt, player) {
            return;
        }
        let Some(db) = shared_world_db() else {
            return;
        };
        let Ok(Some(isl)) = db.find_island_by_id(island_id) else {
            set_toast(rt, uuid, "Île introuvable.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        // If player is a member of this island, switch or go home instead of visiting!
        let uuid_str = format_uuid_dashed(uuid);
        if db.get_member_role(island_id, &uuid_str).ok().flatten().is_some() {
            self.switch_player_active_island(host, level, rt, player, island_id, true);
            return;
        }
        if self.staff.is_island_quarantined(island_id).is_some() {
            set_toast(rt, uuid, "Cette île est temporairement indisponible.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        if !isl.access_mode.allows_visitors() {
            set_toast(rt, uuid, format!("{} est en mode Privé.", isl.name));
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let Some(slot) = rt.slots.slot_for_island(island_id) else {
            set_toast(rt, uuid, format!("{} est hors ligne pour le moment.", isl.name));
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        if !rt.slots.is_slot_strictly_active(slot) {
            set_toast(rt, uuid, "Île en chargement/fermeture — réessayez dans un instant.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }

        // Check if owner ignores requester (anti-harassment even in Open Doors mode!)
        if let Some(owner_u128) = parse_uuid_dashed(&isl.owner_uuid)
            && rt.social.is_ignoring(owner_u128, uuid)
        {
            set_toast(rt, uuid, "Impossible de visiter cette île.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }

        let members = db.list_island_members(island_id).unwrap_or_default();
        let owner_name = members
            .iter()
            .find(|m| m.role == world_db::MemberRole::Owner)
            .map(|m| m.display_name.clone())
            .unwrap_or_else(|| "Propriétaire".into());

        // `IslandAccessMode::Open`: instant read-only visit (respecting 3s PvP extraction!)
        if isl.access_mode.allows_direct_visit() {
            host.close_menu(uuid);
            rt.open_modals.remove(&uuid);
            rt.open_machine_pos.remove(&uuid);
            let p_dim = player_dim_id(&*host, player);
            let p_pos = EntityRef::from(player).position(&*host).unwrap_or(HOME_POS);
            let p_bp = [p_pos[0].floor() as i32, p_pos[1].floor() as i32, p_pos[2].floor() as i32];
            if p_dim == DIM_WILDS_TRANSIT {
                set_toast(rt, uuid, "Attendez la fin du transit Wilds.");
                push_hud_sync(host, level, rt, player);
                return;
            }
            if multiplayer::is_pvp_allowed_in(&p_dim, p_bp, rt.wilds_seed()) {
                let tick = rt.tick;
                rt.extraction_channels.insert(
                    uuid,
                    ExtractionChannel {
                        dest: ExtractionDest::VisitIsland {
                            island_id: isl.island_id.clone(),
                            island_name: isl.name.clone(),
                            host_name: owner_name,
                        },
                        started_tick: tick,
                        duration_ticks: PVP_EXTRACTION_TICKS,
                        start_pos: p_pos,
                        label: format!("Extraction PvP -> {}", isl.name),
                    },
                );
                set_toast(rt, uuid, format!("Portes ouvertes ({}) — extraction PvP (3 s)…", isl.name));
                push_hud_sync(host, level, rt, player);
                return;
            }
            let _ = self.execute_visit_island_now(
                host,
                level,
                rt,
                player,
                &isl.island_id,
                &isl.name,
                &owner_name,
            );
            return;
        }

        // `IslandAccessMode::Request`: send standard consent request to an online member
        let online_players = host.players().server_players();
        let host_p = online_players
            .iter()
            .copied()
            .find(|p| format_uuid_dashed(p.uuid()) == isl.owner_uuid)
            .or_else(|| {
                online_players.into_iter().find(|p| {
                    let u_str = format_uuid_dashed(p.uuid());
                    members.iter().any(|m| m.player_uuid == u_str)
                })
            });
        let Some(host_p) = host_p else {
            set_toast(rt, uuid, "Aucun membre en ligne pour accepter la visite.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        let fname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        let hname = host_p.name(&*host).unwrap_or(owner_name);
        let tick = rt.tick;
        match rt.social.create_visit_request(
            uuid,
            fname.clone(),
            host_p.uuid(),
            hname.clone(),
            isl.island_id.clone(),
            isl.name.clone(),
            tick,
        ) {
            Ok(_) => {
                let _ = player.tell(host, chat_text::visit_sent_line(&hname, &isl.name));
                let _ = host_p.tell(host, chat_text::visit_received_line(&fname, &isl.name));
                let _ = host_p.play_sound(
                    host,
                    "minecraft:block.note_block.pling",
                    SoundSource::Players,
                    0.65,
                    1.2,
                );
                set_toast(rt, uuid, format!("Demande de visite envoyée à {hname}."));
            }
            Err(e) => {
                set_toast(rt, uuid, e);
            }
        }
        self.push_island_hub_sync(host, level, rt, player);
    }

    /// Accepts or declines a pending `/visit`, `/tpa`, or `/tpahere` request directly from `(B)`.
    pub(crate) fn respond_social_request_from_ui(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        kind: &str,
        requester_name: &str,
        accept: bool,
    ) {
        let uuid = player.uuid();
        let tick = rt.tick;
        if kind == "visit" {
            let active_isl = rt.player_home_island.get(&uuid).cloned();
            let req_opt = rt
                .social
                .take_visit_for_host_or_island(uuid, active_isl.as_deref(), Some(requester_name), tick);
            let Some(req) = req_opt else {
                set_toast(rt, uuid, "Cette demande de visite a expiré.");
                self.push_island_hub_sync(host, level, rt, player);
                return;
            };
            if !accept {
                set_toast(rt, uuid, format!("Visite de {} refusée.", req.requester_name));
                if let Some(vp) = host.player(req.requester) {
                    let _ = vp.tell(
                        host,
                        Text::literal(format!("[Visite] {} a refusé votre demande de visite.", req.host_name)),
                    );
                }
                self.push_island_hub_sync(host, level, rt, player);
                return;
            }
            let Some(visitor) = host.player(req.requester) else {
                set_toast(rt, uuid, format!("{} est désormais hors ligne.", req.requester_name));
                self.push_island_hub_sync(host, level, rt, player);
                return;
            };
            if check_pvp_combat_locked(host, level, rt, visitor) {
                set_toast(rt, uuid, format!("{} est en combat PvP.", req.requester_name));
                self.push_island_hub_sync(host, level, rt, player);
                return;
            }
            let vis_dim = player_dim_id(&*host, visitor);
            let vis_pos = EntityRef::from(visitor).position(&*host).unwrap_or(HOME_POS);
            let vis_bp = [vis_pos[0].floor() as i32, vis_pos[1].floor() as i32, vis_pos[2].floor() as i32];
            if multiplayer::is_pvp_allowed_in(&vis_dim, vis_bp, rt.wilds_seed()) {
                rt.extraction_channels.insert(
                    visitor.uuid(),
                    ExtractionChannel {
                        dest: ExtractionDest::VisitIsland {
                            island_id: req.island_id.clone(),
                            island_name: req.island_name.clone(),
                            host_name: req.host_name.clone(),
                        },
                        started_tick: tick,
                        duration_ticks: PVP_EXTRACTION_TICKS,
                        start_pos: vis_pos,
                        label: format!("Extraction PvP -> Visite {}", req.island_name),
                    },
                );
                set_toast(rt, visitor.uuid(), "Visite acceptée — extraction PvP (3 s)…");
                set_toast(rt, uuid, format!("Visite acceptée pour {} (extraction 3 s).", req.requester_name));
                push_hud_sync(host, level, rt, visitor);
            } else if self.execute_visit_island_now(
                host,
                level,
                rt,
                visitor,
                &req.island_id,
                &req.island_name,
                &req.host_name,
            ) {
                let _ = player.tell(
                    host,
                    chat_text::visit_active_host_line(&req.requester_name, &req.island_name),
                );
                set_toast(rt, uuid, format!("{} visite désormais {}.", req.requester_name, req.island_name));
            } else {
                set_toast(rt, uuid, "Votre île n'est pas prête.");
            }
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }

        // TPA / TPAHERE
        let Some(req) = rt.social.take_tpa_for_target(uuid, Some(requester_name), tick) else {
            set_toast(rt, uuid, "Cette demande TPA a expiré.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        if !accept {
            set_toast(rt, uuid, format!("Demande TPA de {} refusée.", req.sender_name));
            if let Some(sp) = host.player(req.sender) {
                let _ = sp.tell(
                    host,
                    Text::literal(format!("[TPA] {} a refusé votre demande.", req.target_name)),
                );
            }
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let Some(sender_p) = host.player(req.sender) else {
            set_toast(rt, uuid, format!("{} est désormais hors ligne.", req.sender_name));
            self.push_island_hub_sync(host, level, rt, player);
            return;
        };
        let (mover, anchor) = if req.here {
            (player, sender_p)
        } else {
            (sender_p, player)
        };
        if let Err(reason) = self.execute_safe_tpa_teleport(host, level, rt, mover, anchor) {
            set_toast(rt, uuid, format!("TPA annulé : {reason}"));
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        grant_modded_achievement(host, level, rt, player, "baf2:first_tpa");
        grant_modded_achievement(host, level, rt, sender_p, "baf2:first_tpa");
        set_toast(rt, uuid, format!("TPA accepté ({}).", req.sender_name));
        self.push_island_hub_sync(host, level, rt, player);
    }

    /// Claims waiting recovery chests cleanly from `(B)` or `/claim_recovery` (2-phase anti-dupe).
    pub(crate) fn claim_recovery_chest_from_ui(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        if self.staff.is_quarantined_staff(uuid) {
            set_toast(rt, uuid, "Désactivé en mode /staff ou Admin Lab.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        if self.staff.is_eco_frozen(uuid) {
            set_toast(rt, uuid, "Vos opérations économiques sont suspendues.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        if !self.staff.inner.lock().unwrap().runtime_config.eco_recovery_claim_enabled {
            set_toast(rt, uuid, "Récupération temporairement suspendue.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let uuid_str = format_uuid_dashed(uuid);
        let Some(db) = shared_world_db() else {
            return;
        };
        let Ok(batches) = db.list_unclaimed_recovery_chests(&uuid_str) else {
            return;
        };
        if batches.is_empty() {
            set_toast(rt, uuid, "Aucun coffre de récupération en attente.");
            self.push_island_hub_sync(host, level, rt, player);
            return;
        }
        let active_island = rt.player_home_island.get(&uuid).cloned();
        let mut total_items = 0u32;
        let mut claimed_batches = 0u32;
        let mut skipped_other_profile = 0u32;
        let mut blocked_reason: Option<&'static str> = None;
        for b in batches {
            // P0-16: Batches tagged with a specific `target_island_id` (e.g. trade_overflow /
            // overflow_refund) can ONLY be claimed on that exact island profile (zero cross-profile smuggling).
            if let Some(ref req_isl) = b.target_island_id
                && !req_isl.is_empty()
                && active_island.as_deref() != Some(req_isl.as_str())
            {
                skipped_other_profile += 1;
                continue;
            }
            // P0-16: Pre-validate EVERY item (eco-block, valid item ID, AND sufficient inventory room)
            // BEFORE marking claimed or delivering a single item (eliminates partial-delivery infinite dupe!).
            let mut needed_by_item: BTreeMap<&str, u32> = BTreeMap::new();
            let mut batch_valid = true;
            for it in &b.items {
                if it.count == 0 {
                    continue;
                }
                if self.staff.is_item_eco_blocked(&it.item_id) {
                    blocked_reason = Some("Un objet de ce coffre est temporairement bloqué par l'administration.");
                    batch_valid = false;
                    break;
                }
                if make_stack(&*host, &it.item_id, 1).is_none() {
                    blocked_reason = Some("Objet invalide dans ce coffre — contactez le staff.");
                    batch_valid = false;
                    break;
                }
                let e = needed_by_item.entry(it.item_id.as_str()).or_insert(0);
                *e = e.saturating_add(it.count);
            }
            if !batch_valid {
                continue;
            }
            if !has_inventory_room_for_batch(&*host, player, &needed_by_item) {
                blocked_reason = Some("Libérez de la place dans votre inventaire pour réclamer ce coffre.");
                break;
            }
            // Atomic claim BEFORE delivery guarantees zero duplicate claim on any subsequent error.
            if !db.mark_recovery_chest_claimed(b.id, &uuid_str).unwrap_or(false) {
                continue;
            }
            claimed_batches += 1;
            for it in &b.items {
                if it.count > 0 && give_item(host, player, &it.item_id, it.count) {
                    total_items = total_items.saturating_add(it.count);
                }
            }
        }
        if claimed_batches > 0 {
            rt.recovery_count_cache.remove(&uuid);
            set_toast(
                rt,
                uuid,
                format!("Coffre de récupération réclamé (+{total_items} items) !"),
            );
        } else if let Some(msg) = blocked_reason {
            set_toast(rt, uuid, msg);
        } else if skipped_other_profile > 0 {
            set_toast(
                rt,
                uuid,
                "Ce coffre appartient à un autre profil d'île — changez d'île pour le réclamer.",
            );
        }
        self.push_island_hub_sync(host, level, rt, player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_db::{GuestMergeStrategy, SavedProfileSlot, WorldDb, unix_now};
    use horizon_baf2_proto::{IslandAccessMode, MAX_OWNED_ISLANDS_ACCOUNT};

    #[test]
    fn wilds_profile_key_is_deterministic_and_isolates_profiles() {
        let player: u128 = 0x1111_2222_3333_4444_5555_6666_7777_8888;
        let k_a1 = wilds_profile_key(player, Some("isl_alpha"));
        let k_a2 = wilds_profile_key(player, Some("isl_alpha"));
        let k_b = wilds_profile_key(player, Some("isl_beta"));
        let k_none = wilds_profile_key(player, None);
        assert_eq!(k_a1, k_a2);
        assert_ne!(k_a1, k_b);
        assert_ne!(k_a1, player);
        assert_eq!(k_none, player);
    }

    #[test]
    fn multi_island_quotas_profiles_inventories_access_modes_and_lifecycle_invariants() {
        let dir = std::env::temp_dir().join(format!("baf2-multi-isl-test-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("world.sqlite")).unwrap();

        let alice = "aaaaaaaa-0000-4000-8000-000000000001";
        let bob = "bbbbbbbb-0000-4000-8000-000000000002";
        let guest = "cccccccc-0000-4000-8000-000000000003";

        // 1. Registered account creates up to 3 owned islands; 4th is rejected
        let (isl1, _) = db.ensure_player_island(alice, "Alice").unwrap();
        let isl2 = db
            .create_player_island(
                alice,
                "Alice",
                false,
                "Fonderie Stellaire",
                IslandAccessMode::Open,
                "baf2:reactor_frame",
                "Usine nucléaire",
            )
            .unwrap();
        assert_eq!(isl2.access_mode, IslandAccessMode::Open);
        assert_eq!(isl2.icon_item, "baf2:reactor_frame");
        assert_eq!(isl2.tagline, "Usine nucléaire");
        let isl3 = db
            .create_player_island(
                alice,
                "Alice",
                false,
                "Ferme Solaires",
                IslandAccessMode::Private,
                "baf2:solar_panel",
                "",
            )
            .unwrap();
        assert_eq!(isl3.access_mode, IslandAccessMode::Private);
        assert!(!isl3.allow_visitors);

        // 4th owned island refused!
        assert!(
            db.create_player_island(
                alice,
                "Alice",
                false,
                "Overflow",
                IslandAccessMode::Request,
                "baf2:homestead_core",
                "",
            )
            .is_err()
        );
        assert_eq!(db.count_player_islands(alice).unwrap(), (MAX_OWNED_ISLANDS_ACCOUNT, 0));

        // 2. Guest limited strictly to 1 island!
        let _ = db.ensure_player_island(guest, "GuestOne").unwrap();
        assert!(
            db.create_player_island(
                guest,
                "GuestOne",
                true,
                "Second Guest",
                IslandAccessMode::Request,
                "baf2:homestead_core",
                "",
            )
            .is_err()
        );

        // 3. Per-profile inventory isolation + wear durability roundtrip
        let inv1 = vec![SavedProfileSlot {
            slot: 0,
            item_id: "baf2:vein_breaker".into(),
            count: 1,
            damage: 42,
        }];
        let inv2 = vec![SavedProfileSlot {
            slot: 1,
            item_id: "baf2:solar_panel".into(),
            count: 16,
            damage: 0,
        }];
        db.save_profile_inventory(alice, &isl1.island_id, &inv1, true).unwrap();
        db.save_profile_inventory(alice, &isl2.island_id, &inv2, true).unwrap();
        let l1 = db.load_profile_inventory(alice, &isl1.island_id).unwrap().unwrap();
        let l2 = db.load_profile_inventory(alice, &isl2.island_id).unwrap().unwrap();
        assert_eq!(l1.slots, inv1);
        assert_eq!(l2.slots, inv2);

        // 4. Leaderboard deduplicates to at most 1 best owned island per owner!
        db.update_island_metrics(&isl1.island_id, 2, 0, 100.0, true).unwrap();
        db.update_island_metrics(&isl2.island_id, 9, 5, 5000.0, true).unwrap();
        db.update_island_metrics(&isl3.island_id, 4, 1, 200.0, true).unwrap();
        let (bob_isl, _) = db.ensure_player_island(bob, "Bob").unwrap();
        db.update_island_metrics(&bob_isl.island_id, 5, 0, 1000.0, true).unwrap();
        let lb = db.leaderboard(10).unwrap();
        assert_eq!(lb.len(), 3, "5 islands across 3 owners (Alice x3, Bob x1, Guest x1) dedup to 3 rows");
        assert_eq!(lb.iter().filter(|r| r.owner_uuid == alice).count(), 1);
        assert_eq!(lb[0].island_id, isl2.island_id);
        assert_eq!(lb[1].island_id, bob_isl.island_id);

        // 5. Co-op protection on delete + ownership transfer!
        let code = db.create_coop_invite(&isl2.island_id, alice, 2, 3600).unwrap();
        assert_eq!(db.list_active_coop_invites(&isl2.island_id).unwrap().len(), 1);
        db.join_coop_by_code(&code, bob, "Bob").unwrap();
        assert!(
            db.delete_solo_island(&isl2.island_id, alice).is_err(),
            "must block deletion when Co-op members exist"
        );
        let (new_owner_u, new_owner_n) = db
            .transfer_island_ownership(&isl2.island_id, alice, "Bob")
            .unwrap();
        assert_eq!(new_owner_u, bob);
        assert_eq!(new_owner_n, "Bob");
        assert_eq!(db.count_player_islands(alice).unwrap(), (2, 1));
        assert_eq!(db.count_player_islands(bob).unwrap(), (2, 0));

        // 6. Solo delete succeeds, cascades profile inventory, sets fallback, enforces cooldown
        let fb = db.delete_solo_island(&isl3.island_id, alice).unwrap();
        assert_ne!(fb.island_id, isl3.island_id);
        assert!(db.find_island_by_id(&isl3.island_id).unwrap().is_none());
        assert!(db.get_delete_or_reset_cooldown_remaining(alice).unwrap() > 0);
        assert!(
            db.delete_solo_island(&isl1.island_id, alice).is_err(),
            "cooldown blocks immediate second delete"
        );

        // 7. Guest merge AdoptAsNewSlot preserves Guest island when target has < 3 owned!
        let g2 = "dddddddd-0000-4000-8000-000000000004";
        let (g2_isl, _) = db.ensure_player_island(g2, "GuestTwo").unwrap();
        db.update_island_metrics(&g2_isl.island_id, 3, 0, 250.0, true).unwrap();
        let out = db
            .merge_guest_into(g2, bob, "Bob", GuestMergeStrategy::AdoptAsNewSlot, &[], None)
            .unwrap();
        assert_eq!(out.active_island_id.as_deref(), Some(g2_isl.island_id.as_str()));
        assert_eq!(db.count_player_islands(bob).unwrap(), (3, 0));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
