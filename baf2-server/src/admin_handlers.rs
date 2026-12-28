//! Authoritative Staff Command, Admin Panel UI Action & Internal RPC Drain Handlers (`ADR-0018`, Lot D).
//!
//! Kept in a dedicated child module of `lib.rs` to keep `lib.rs` lean and minimize merge conflict surface.

use super::{
    Baf2Engine, FactoryRuntime, HOME_POS, IslandUnloadJob, SHARED_ONLINE_PLAYERS,
    SHARED_TICK_METRICS, apply_dynamic_view_distance, count_machines_and_belts_for_slot,
    format_uuid_dashed, give_item, open_modal_for_player, player_dim_id, power_capacity_for_slot,
    push_hud_sync, set_toast, shared_admin_lab, shared_history, shared_staff, shared_world_db,
    slot_power_get,
};
use crate::chat_text;
use crate::community;
use crate::slot_manager;
use crate::world_db;
use crate::gateway_bridge::{
    GatewayVaultEvent, InGameAuditRelay, InGameSanctionRelay, decode_base64_std, encode_base64_std,
    shared_gateway_bridge,
};
use crate::staff::{
    ActiveAlertBanner, StaffRpcAction, StaffRuntime, clear_player_inventory,
    complete_rpc_sync_reply, parse_uuid_u128, save_persisted_reset_notice,
};
use crate::world_db::unix_now;
use horizon_baf2_proto::{
    AdminLabZone, AdminUiAction, DIM_ADMIN_LAB, DIM_HUB, DIM_ISLANDS, MAIN_QUESTS, MAX_CORE_TIER,
    ModalKind, SIDE_QUESTS, StaffHudState, StaffIslandEntry, StaffPlayerEntry, StaffRole,
    StaffSnapshotEntry, achievement_def, island_radius_for_tier,
};
use mod_api::{
    CommandArgumentValue, EntityRef, Flow, Host, LevelRef, PlayerRef, RunModCommandEvent,
    ServerHost, SoundSource, Text,
};

/// Builds `Option<StaffHudState>` for `HudSync` (`None` for regular players -> zero info leak).
/// Caches SQLite reads in `rt.staff_hud_cache` (`P0-17`): skips heavy DB lists completely when
/// `panel_open` is false (zero sync SQLite at 2 Hz during normal play!) and caches for 2s when open.
pub(crate) fn build_staff_hud_for_player(
    host: &dyn Host,
    rt: &mut FactoryRuntime,
    uuid: u128,
    panel_open: bool,
) -> Option<StaffHudState> {
    let host_perm = host
        .player(uuid)
        .and_then(|p| p.permission_level(host))
        .unwrap_or(0);
    let staff = shared_staff();
    let role = staff.effective_role(uuid, host_perm);
    if !role.is_staff() {
        return None;
    }
    let ttl = if panel_open { 40 } else { 100 };
    if let Some((cached_tick, cached_open, cached_state)) = rt.staff_hud_cache.get(&uuid)
        && *cached_open == panel_open
        && rt.tick.saturating_sub(*cached_tick) < ttl
    {
        return Some(cached_state.clone());
    }
    let now = unix_now();
    let current_dim = rt
        .player_dims
        .get(&uuid)
        .map(String::as_str)
        .unwrap_or(DIM_ISLANDS);
    let tick_snap = SHARED_TICK_METRICS
        .get()
        .map(|m| m.snapshot())
        .unwrap_or_else(|| crate::rpc::TickMetrics::default().snapshot());

    let online_map = SHARED_ONLINE_PLAYERS
        .get()
        .and_then(|m| m.lock().ok())
        .map(|m| m.clone())
        .unwrap_or_default();
    let online_count = online_map.len();
    let mut recent_players: Vec<String> = online_map
        .iter()
        .filter(|&(&uid, _)| uid != uuid)
        .map(|(_, (n, _))| n.clone())
        .collect();
    recent_players.sort();
    recent_players.truncate(16);

    let (online_roster, tick_map, selected_island_id) = match staff.inner.lock() {
        Ok(g) => {
            let mut roster: Vec<StaffPlayerEntry> = online_map
                .iter()
                .map(|(&uid, (name, island_id))| {
                    let p_role = g.roles.get(&uid).copied().unwrap_or(StaffRole::Player);
                    let sess = g.sessions.get(&uid);
                    let p_dim = rt
                        .player_dims
                        .get(&uid)
                        .map(String::as_str)
                        .unwrap_or(DIM_ISLANDS);
                    let map_short = if p_dim == DIM_HUB {
                        "hub"
                    } else if p_dim == DIM_ADMIN_LAB {
                        "admin_lab"
                    } else if p_dim == DIM_ISLANDS {
                        "islands"
                    } else {
                        "wilds"
                    };
                    StaffPlayerEntry {
                        name: name.clone(),
                        uuid: format_uuid_dashed(uid),
                        role: p_role,
                        map: map_short.to_owned(),
                        island_id: island_id.clone(),
                        frozen: g.frozen_players.contains_key(&uid),
                        muted: g
                            .muted_until
                            .get(&uid)
                            .is_some_and(|opt| opt.is_none_or(|until| until > now)),
                        staff_mode: sess.is_some_and(|s| s.staff_mode),
                        vanished: sess.is_some_and(|s| s.vanished),
                        in_admin_lab: sess.is_some_and(|s| s.in_admin_lab),
                    }
                })
                .collect();
            roster.sort_by_key(|a| a.name.to_ascii_lowercase());
            roster.truncate(40);
            (roster, g.island_tick_ms.clone(), g.selected_island_id.get(&uuid).cloned())
        }
        Err(_) => (Vec::new(), std::collections::HashMap::new(), None),
    };

    let current_island_id = if current_dim == DIM_ISLANDS {
        host.player(uuid)
            .and_then(|p| EntityRef::from(p).position(host))
            .and_then(|pos| {
                rt.slots
                    .island_at_world_pos([
                        pos[0].floor() as i32,
                        pos[1].floor() as i32,
                        pos[2].floor() as i32,
                    ])
                    .map(|(id, _)| id.to_owned())
            })
    } else {
        None
    };

    let reports_inbox = if panel_open {
        shared_world_db()
            .and_then(|db| db.list_staff_report_entries(16).ok())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let online_uuids: std::collections::HashSet<String> = online_map
        .keys()
        .map(|&uid| format_uuid_dashed(uid))
        .collect();
    let admin_rows = if panel_open {
        shared_world_db()
            .and_then(|db| db.list_islands_for_admin(None, 32).ok())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let islands_list: Vec<StaffIslandEntry> = admin_rows
        .iter()
        .map(|r| StaffIslandEntry {
            tick_ms: tick_map.get(&r.island_id).copied(),
            loaded: rt.slots.is_slot_loaded_any(&r.island_id),
            inspecting: rt.slots.is_slot_inspecting(&r.island_id),
            island_id: r.island_id.clone(),
            name: r.name.clone(),
            icon_item: r.icon_item.clone(),
            tagline: r.tagline.clone(),
            owner_name: r.owner_name.clone().unwrap_or_else(|| "?".to_owned()),
            core_tier: r.core_tier,
            power: r.power,
            access_mode: r.access_mode,
            member_count: r.member_count,
            quarantined: r.quarantined,
        })
        .collect();

    let effective_selected = selected_island_id.or_else(|| current_island_id.clone());
    let selected_island_detail: Option<horizon_baf2_proto::StaffIslandDetail> = if panel_open
        && role.is_admin()
        && let Some(ref sel_id) = effective_selected
        && let Some(db) = shared_world_db()
        && let Ok(Some(isl_row)) = db.find_island_by_id(sel_id)
    {
        let members_db = db.list_island_members(sel_id).unwrap_or_default();
        let owner_name = members_db
            .iter()
            .find(|m| m.role == world_db::MemberRole::Owner)
            .map(|m| m.display_name.clone())
            .unwrap_or_else(|| "?".to_owned());
        let members: Vec<horizon_baf2_proto::IslandMemberView> = members_db
            .into_iter()
            .map(|m| horizon_baf2_proto::IslandMemberView {
                online: online_uuids.contains(&m.player_uuid),
                uuid: m.player_uuid,
                name: m.display_name,
                is_owner: m.role == world_db::MemberRole::Owner,
            })
            .collect();
        let slot_opt = rt.slots.slot_for_island(sel_id);
        let (machines, belts, power, power_cap, core_tier) = if let Some(slot) = slot_opt {
            let (m, b) = count_machines_and_belts_for_slot(rt, slot);
            let prog = rt.slot_progress(slot);
            (
                m,
                b,
                slot_power_get(rt, slot),
                power_capacity_for_slot(rt, slot),
                prog.core_tier.clamp(1, MAX_CORE_TIER),
            )
        } else {
            (0, 0, isl_row.power, 4_000.0_f64.max(isl_row.power), isl_row.core_tier.clamp(1, MAX_CORE_TIER))
        };
        let q_reason = staff.is_island_quarantined(sel_id);
        Some(horizon_baf2_proto::StaffIslandDetail {
            island_id: isl_row.island_id,
            name: isl_row.name,
            icon_item: isl_row.icon_item,
            tagline: isl_row.tagline,
            owner_uuid: isl_row.owner_uuid,
            owner_name,
            access_mode: isl_row.access_mode,
            core_tier,
            island_size: horizon_baf2_proto::island_diameter_for_tier(core_tier),
            power,
            power_cap,
            machines,
            belts,
            star_forge_deliveries: isl_row.star_forge_deliveries,
            loaded: slot_opt.is_some(),
            inspecting: rt.slots.is_slot_inspecting(sel_id),
            quarantined: q_reason.is_some(),
            quarantine_reason: q_reason,
            slot_xz: slot_opt.map(|s| [s.x, s.z]),
            tick_ms: tick_map.get(sel_id).copied(),
            last_active_at: isl_row.last_active_at,
            members,
        })
    } else {
        None
    };

    let selected_island_snapshots: Vec<StaffSnapshotEntry> = if panel_open
        && role.is_admin()
        && let Some(ref sel_id) = effective_selected
        && let Some(hist) = shared_history()
    {
        hist.list_snapshots(sel_id, 10)
            .unwrap_or_default()
            .into_iter()
            .map(|s| StaffSnapshotEntry {
                id: s.id,
                pin_kind: if s.bucket.starts_with("pin_") {
                    Some(s.bucket)
                } else {
                    None
                },
                note: s.note.unwrap_or_default(),
                block_count: s.block_count,
                created_at: s.created_at,
            })
            .collect()
    } else {
        Vec::new()
    };

    let lab = shared_admin_lab();
    let lab_slots = lab.snapshot_lab_slots(now);
    let lab_guests = lab.snapshot_lab_guests(&online_map, now);
    let open_reports = staff.open_reports_cached();

    let res = staff.build_hud_state(
        uuid,
        host_perm,
        current_dim,
        tick_snap.tps as f32,
        tick_snap.tick_ms_avg as f32,
        online_count,
        rt.slots.active_count(),
        open_reports,
        recent_players,
        current_island_id,
        online_roster,
        reports_inbox,
        islands_list,
        effective_selected,
        selected_island_detail,
        selected_island_snapshots,
        lab_slots,
        lab_guests,
        now,
    );
    if let Some(ref s) = res {
        rt.staff_hud_cache.insert(uuid, (rt.tick, panel_open, s.clone()));
    }
    res
}

fn relay_ingame_audit(
    actor_uuid: u128,
    actor_name: &str,
    actor_role: StaffRole,
    category: &str,
    severity: &str,
    event_type: &str,
    target_uuid: Option<u128>,
    target_name: Option<&str>,
    reason: &str,
    details_json: serde_json::Value,
) {
    shared_gateway_bridge().enqueue_audit(InGameAuditRelay {
        actor_uuid: format_uuid_dashed(actor_uuid),
        actor_name: actor_name.to_owned(),
        actor_role: actor_role.as_str().to_owned(),
        category: category.to_owned(),
        severity: severity.to_owned(),
        event_type: event_type.to_owned(),
        target_uuid: target_uuid.map(format_uuid_dashed),
        target_name: target_name.map(str::to_owned),
        reason: reason.to_owned(),
        details_json,
    });
}

fn find_online_player_by_name(host: &dyn ServerHost, raw_name: &str) -> Option<PlayerRef> {
    let needle = raw_name.trim();
    if needle.is_empty() {
        return None;
    }
    host.players().server_players().into_iter().find(|&p| {
        p.name(host)
            .is_some_and(|n| n.eq_ignore_ascii_case(needle))
    })
}

impl Baf2Engine {
    pub(crate) fn handle_staff_command(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player: PlayerRef,
        perm: u8,
        first: &str,
        event: &RunModCommandEvent<'_>,
    ) -> Flow {
        let uuid = player.uuid();
        let pname = player.name(&*host).unwrap_or_else(|| "Engineer".into());
        let role = self.staff.effective_role(uuid, perm);

        match first {
            "report" => {
                let target_name = match event.command.argument("target") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                let reason = match event.command.argument("reason") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if target_name.is_empty() || reason.len() < 4 {
                    let _ = player.tell(
                        host,
                        Text::literal("[Signalement] Usage : /report <joueur> <motif détaillé>"),
                    );
                    return Flow::Cancel;
                }
                let target_p = find_online_player_by_name(&*host, &target_name);
                let target_uuid_str = target_p.map(|p| format_uuid_dashed(p.uuid()));
                let evidence = target_p
                    .and_then(|tp| {
                        self.staff
                            .inner
                            .lock()
                            .ok()
                            .map(|g| g.chat_mod.recent_evidence(tp.uuid()))
                    })
                    .unwrap_or_default();
                let evidence_json = serde_json::to_string(&evidence).unwrap_or_else(|_| "[]".into());
                let reporter_uuid = format_uuid_dashed(uuid);
                if let Some(db) = shared_world_db() {
                    match db.insert_in_game_report(
                        &reporter_uuid,
                        &pname,
                        target_uuid_str.as_deref(),
                        &target_name,
                        &reason,
                        &evidence_json,
                    ) {
                        Ok(rid) => {
                            self.staff.bump_open_reports_cached();
                            let _ = player.tell(
                                host,
                                Text::literal(format!(
                                    "[Signalement #{rid}] Merci ! Votre signalement contre {target_name} a été transmis à l'équipe de modération."
                                )),
                            );
                            let alert = format!(
                                "[Staff · Signalement #{rid}] {pname} signale {target_name} : {reason} ({} msg chat capturés)",
                                evidence.len()
                            );
                            for p in host.players().server_players() {
                                let hp = p.permission_level(&*host).unwrap_or(0);
                                if self.staff.effective_role(p.uuid(), hp).is_staff() {
                                    let _ = p.tell(host, Text::literal(alert.clone()));
                                }
                            }
                        }
                        Err(e) => {
                            let _ = player.tell(
                                host,
                                Text::literal(format!("[Signalement] Erreur d'enregistrement : {e}")),
                            );
                        }
                    }
                }
                Flow::Cancel
            }
            "staff" => {
                let mode = event
                    .command
                    .literals
                    .get(1)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .or_else(|| match event.command.argument("mode") {
                        Some(CommandArgumentValue::String(s)) => Some(s.trim().to_ascii_lowercase()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let Some(db) = shared_world_db() else {
                    return Flow::Cancel;
                };
                let active = self.staff.is_in_staff_mode(uuid);
                let want_on = match mode.as_str() {
                    "on" | "1" | "true" => true,
                    "off" | "0" | "false" => false,
                    _ => !active,
                };
                let res = if want_on {
                    self.staff.enter_staff_mode(host, db, player)
                } else {
                    let r = self.staff.exit_staff_mode(host, db, player, true);
                    self.admin_lab.evict_guests_of_admin(host, db, &self.staff, uuid);
                    r
                };
                if let Err(e) = res {
                    let _ = player.tell(host, Text::literal(format!("[Staff] Erreur : {e}")));
                }
                let mut rt = self.runtime.lock().unwrap();
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "fly" => {
                self.staff.toggle_fly(host, player);
                let mut rt = self.runtime.lock().unwrap();
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "god" => {
                self.staff.toggle_god(host, player);
                let mut rt = self.runtime.lock().unwrap();
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "vanish" => {
                self.staff.toggle_vanish(host, player);
                let mut rt = self.runtime.lock().unwrap();
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "speed" => {
                let tier = match event.command.argument("tier") {
                    Some(CommandArgumentValue::Integer(n)) => (*n).clamp(1, 4) as u8,
                    _ => 1,
                };
                self.staff.set_speed(host, player, tier);
                let mut rt = self.runtime.lock().unwrap();
                push_hud_sync(host, level, &mut rt, player);
                Flow::Cancel
            }
            "sc" => {
                let msg = match event.command.argument("message") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if msg.is_empty() {
                    let _ = player.tell(host, Text::literal("[StaffChat] Usage : /sc <message>"));
                } else {
                    self.staff.broadcast_staff_chat(host, &pname, role, &msg);
                }
                Flow::Cancel
            }
            "invsee" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if let Some(tp) = find_online_player_by_name(&*host, &target_name) {
                    self.staff.send_invsee_report(host, player, tp);
                } else {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[InvSee] Joueur '{target_name}' introuvable en ligne.")),
                    );
                }
                Flow::Cancel
            }
            "unstuck" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if let Some(tp) = find_online_player_by_name(&*host, &target_name) {
                    let target_role = self.staff.effective_role(tp.uuid(), tp.permission_level(&*host).unwrap_or(0));
                    if target_role.is_staff() && !role.is_admin() {
                        let _ = player.tell(host, Text::literal("[Staff] Un Modérateur ne peut pas cibler un membre du Staff."));
                        return Flow::Cancel;
                    }
                    self.unstuck_target_player(host, level, player, tp);
                } else {
                    let _ = player.tell(
                        host,
                        Text::literal(format!("[Unstuck] Joueur '{target_name}' introuvable en ligne.")),
                    );
                }
                Flow::Cancel
            }
            "freeze" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                let reason = match event.command.argument("reason") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => "Vérification Staff".to_owned(),
                };
                if let Some(tp) = find_online_player_by_name(&*host, &target_name) {
                    let target_role = self.staff.effective_role(tp.uuid(), tp.permission_level(&*host).unwrap_or(0));
                    if target_role.is_staff() && !role.is_admin() {
                        let _ = player.tell(host, Text::literal("[Staff] Un Modérateur ne peut pas geler un membre du Staff."));
                        return Flow::Cancel;
                    }
                    self.staff.set_player_frozen(host, tp, true, &pname, &reason);
                    let _ = player.tell(host, Text::literal(format!("[Staff] {target_name} a été GELÉ ({reason}).")));
                    relay_ingame_audit(uuid, &pname, role, "moderation", "warn", "PLAYER_FROZEN", Some(tp.uuid()), Some(&target_name), &reason, serde_json::json!({"freeze": true}));
                    let mut rt = self.runtime.lock().unwrap();
                    rt.staff_hud_cache.clear();
                    push_hud_sync(host, level, &mut rt, tp);
                    push_hud_sync(host, level, &mut rt, player);
                } else {
                    let _ = player.tell(host, Text::literal(format!("[Freeze] Joueur '{target_name}' introuvable en ligne.")));
                }
                Flow::Cancel
            }
            "unfreeze" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if let Some(tp) = find_online_player_by_name(&*host, &target_name) {
                    let target_role = self.staff.effective_role(tp.uuid(), tp.permission_level(&*host).unwrap_or(0));
                    if target_role.is_staff() && !role.is_admin() {
                        let _ = player.tell(host, Text::literal("[Staff] Un Modérateur ne peut pas dégeler un membre du Staff."));
                        return Flow::Cancel;
                    }
                    self.staff.set_player_frozen(host, tp, false, &pname, "Fin de vérification");
                    let _ = player.tell(host, Text::literal(format!("[Staff] {target_name} a été DÉGELÉ.")));
                    relay_ingame_audit(uuid, &pname, role, "moderation", "info", "PLAYER_UNFROZEN", Some(tp.uuid()), Some(&target_name), "Fin de vérification", serde_json::json!({"freeze": false}));
                    let mut rt = self.runtime.lock().unwrap();
                    rt.staff_hud_cache.clear();
                    push_hud_sync(host, level, &mut rt, tp);
                    push_hud_sync(host, level, &mut rt, player);
                } else {
                    let _ = player.tell(host, Text::literal(format!("[Unfreeze] Joueur '{target_name}' introuvable en ligne.")));
                }
                Flow::Cancel
            }
            "summon" => {
                let target_name = match event.command.argument("player") {
                    Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
                    _ => String::new(),
                };
                if let Some(tp) = find_online_player_by_name(&*host, &target_name) {
                    let adim = player_dim_id(&*host, player);
                    if adim == DIM_ADMIN_LAB {
                        let _ = player.tell(host, Text::literal("[Staff] Utilisez /admin lab invite <joueur> pour inviter quelqu'un dans l'Admin Lab (quarantaine survie obligatoire)."));
                    } else if let Some(apos) = EntityRef::from(player).position(&*host) {
                        let _ = EntityRef::from(tp).teleport_to_level(host, &adim, [apos[0], apos[1] + 0.25, apos[2]], None);
                        let _ = tp.tell(host, Text::literal(format!("[Staff] Vous avez été téléporté auprès de {pname}.")));
                        let _ = player.tell(host, Text::literal(format!("[Staff] {target_name} a été téléporté sur votre position.")));
                        relay_ingame_audit(uuid, &pname, role, "moderation", "info", "PLAYER_SUMMONED", Some(tp.uuid()), Some(&target_name), "Summon Staff", serde_json::json!({"dim": adim}));
                    }
                } else {
                    let _ = player.tell(host, Text::literal(format!("[Summon] Joueur '{target_name}' introuvable en ligne.")));
                }
                Flow::Cancel
            }
            "admin" => self.handle_admin_subcommand(host, level, player, role, event),
            _ => Flow::Continue,
        }
    }

    fn unstuck_target_player(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        actor: PlayerRef,
        target: PlayerRef,
    ) {
        let tname = target.name(&*host).unwrap_or_else(|| "Joueur".into());
        let _ = EntityRef::from(target).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
        let _ = target.set_velocity(host, [0.0, 0.0, 0.0]);
        let _ = target.tell(
            host,
            Text::literal("[Staff] Vous avez été débloqué et ramené au Hub en sécurité."),
        );
        let _ = actor.tell(
            host,
            Text::literal(format!("[Staff] {tname} a été débloqué au Hub.")),
        );
        let mut rt = self.runtime.lock().unwrap();
        rt.extraction_channels.remove(&target.uuid());
        set_toast(&mut rt, target.uuid(), "Débloqué au Hub par le Staff.");
        push_hud_sync(host, level, &mut rt, target);
    }

    fn handle_admin_subcommand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player: PlayerRef,
        role: StaffRole,
        event: &RunModCommandEvent<'_>,
    ) -> Flow {
        let uuid = player.uuid();
        let pname = player.name(&*host).unwrap_or_else(|| "Staff".into());
        let sub = event
            .command
            .literals
            .get(1)
            .map(|s| s.trim().to_ascii_lowercase())
            .or_else(|| match event.command.argument("sub") {
                Some(CommandArgumentValue::String(s)) => Some(s.trim().to_ascii_lowercase()),
                _ => None,
            })
            .unwrap_or_else(|| "panel".to_owned());
        let arg = match event.command.argument("arg") {
            Some(CommandArgumentValue::String(s)) => s.trim().to_owned(),
            _ => String::new(),
        };

        match sub.as_str() {
            "panel" | "ui" | "menu" => {
                let mut rt = self.runtime.lock().unwrap();
                let pos = EntityRef::from(player)
                    .position(&*host)
                    .map(|p| [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32])
                    .unwrap_or([0, 64, 0]);
                open_modal_for_player(host, level, &mut rt, player, ModalKind::AdminPanel, pos, "", "", false);
            }
            "status" => {
                let tick = self.tick_metrics.snapshot();
                let (slow, trade, q_cnt, lab_open) = match self.staff.inner.lock() {
                    Ok(g) => (
                        g.runtime_config.chat_slowmode_secs,
                        g.runtime_config.eco_trade_enabled,
                        g.quarantined_islands.len(),
                        g.lab_open,
                    ),
                    Err(_) => (0, true, 0, false),
                };
                let online = host.players().server_players().len();
                let active_isl = self.runtime.lock().unwrap().slots.active_count();
                let reports = shared_world_db().map(|d| d.count_in_game_reports()).unwrap_or(0);
                let _ = player.tell(
                    host,
                    Text::literal(format!(
                        "[Admin Status] TPS {:.1} · tick {:.2}ms (max {:.2}ms) · {online} joueurs · {active_isl} îles actives · {q_cnt} quarantaine · {reports} reports · slowmode {slow}s · trade {} · Lab {}",
                        tick.tps,
                        tick.tick_ms_avg,
                        tick.tick_ms_max,
                        if trade { "ON" } else { "OFF" },
                        if lab_open { "OUVERT" } else { "FERMÉ" },
                    )),
                );
            }
            "visit" => {
                let Some(tp) = find_online_player_by_name(&*host, &arg) else {
                    let _ = player.tell(host, Text::literal(format!("[Admin] Joueur '{arg}' introuvable.")));
                    return Flow::Cancel;
                };
                let tname = tp.name(&*host).unwrap_or_default();
                let tdim = player_dim_id(&*host, tp);
                let tpos = EntityRef::from(tp).position(&*host).unwrap_or(HOME_POS);
                if tdim != DIM_ADMIN_LAB && self.staff.is_in_admin_lab(uuid) {
                    self.admin_lab.detach_lab_keeping_staff_mode(host, &self.staff, player);
                }
                let _ = EntityRef::from(player).teleport_to_level(host, &tdim, [tpos[0], tpos[1] + 0.5, tpos[2]], None);
                let _ = player.tell(
                    host,
                    Text::literal(format!("[Admin] Téléporté sur {tname} ({tdim}).")),
                );
            }
            "slowmode" => {
                let secs = arg.parse::<u64>().unwrap_or(0).min(300);
                if let Ok(mut g) = self.staff.inner.lock() {
                    g.runtime_config.chat_slowmode_secs = secs;
                }
                let _ = player.tell(
                    host,
                    Text::literal(format!("[Staff] Slowmode chat réglé sur {secs}s.")),
                );
            }
            "edit_override" | "edit" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let reason = if arg.is_empty() { "Intervention support" } else { arg.as_str() };
                // Pin a pre-edit snapshot of the island currently under the Admin's feet before activating
                let mut pinned = false;
                if !self.staff.has_active_edit_override(uuid, unix_now())
                    && let Some(isl_id) = self.island_under_player(&*host, player)
                    && let Some(db) = shared_world_db()
                {
                    let _ = self.flush_all_active_islands(host);
                    pinned = StaffRuntime::snapshot_island_to_history(
                        shared_history(),
                        db,
                        &isl_id,
                        Some("pin_pre_edit"),
                        &format!("{pname}: {reason}"),
                    )
                    .is_ok();
                }
                self.staff.toggle_edit_override(host, player, reason, pinned);
                let mut rt = self.runtime.lock().unwrap();
                push_hud_sync(host, level, &mut rt, player);
            }
            "quarantine" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let mut parts = arg.splitn(2, char::is_whitespace);
                let isl_id = parts
                    .next()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .or_else(|| self.island_under_player(&*host, player));
                let reason = parts.next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Quarantaine Admin");
                let Some(isl_id) = isl_id else {
                    let _ = player.tell(host, Text::literal("[Admin] Usage : /admin quarantine <island_id> [motif]"));
                    return Flow::Cancel;
                };
                let next_q = self.staff.is_island_quarantined(&isl_id).is_none();
                if let Some(db) = shared_world_db()
                    && db.set_island_quarantine(&isl_id, next_q, &pname, reason).is_ok()
                {
                    if let Ok(mut g) = self.staff.inner.lock() {
                        if next_q {
                            g.quarantined_islands.insert(isl_id.clone(), reason.to_owned());
                        } else {
                            g.quarantined_islands.remove(&isl_id);
                        }
                    }
                    let _ = player.tell(
                        host,
                        Text::literal(format!(
                            "[Admin] Île {isl_id} : quarantaine {}.",
                            if next_q { "ACTIVÉE" } else { "LEVÉE" }
                        )),
                    );
                }
            }
            "snapshot" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let Some(isl_id) = self.island_under_player(&*host, player) else {
                    let _ = player.tell(host, Text::literal("[Admin] Placez-vous sur une île chargée pour prendre un snapshot."));
                    return Flow::Cancel;
                };
                let _ = self.flush_all_active_islands(host);
                let note = if arg.is_empty() { format!("Manuel par {pname}") } else { format!("{pname}: {arg}") };
                if let Some(db) = shared_world_db() {
                    match StaffRuntime::snapshot_island_to_history(
                        shared_history(),
                        db,
                        &isl_id,
                        Some("pin_manual"),
                        &note,
                    ) {
                        Ok(id) => {
                            let _ = player.tell(
                                host,
                                Text::literal(format!("[Admin] Snapshot épinglé #{id} enregistré pour {isl_id}.")),
                            );
                        }
                        Err(e) => {
                            let _ = player.tell(host, Text::literal(format!("[Admin] Erreur snapshot : {e}")));
                        }
                    }
                }
            }
            "rollback" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let Some(snap_id) = arg.parse::<i64>().ok() else {
                    let _ = player.tell(host, Text::literal("[Admin] Usage : /admin rollback <snapshot_id>"));
                    return Flow::Cancel;
                };
                let Some(isl_id) = self.island_under_player(&*host, player) else {
                    let _ = player.tell(host, Text::literal("[Admin] Placez-vous sur l'île cible ou utilisez le Back-Office."));
                    return Flow::Cancel;
                };
                match self.execute_island_rollback(host, level, &isl_id, snap_id, &pname, "Commande /admin rollback") {
                    Ok(()) => {
                        let _ = player.tell(
                            host,
                            Text::literal(format!("[Admin] Rollback vers snapshot #{snap_id} lancé pour {isl_id} (pin pré-rollback sauvegardé).")),
                        );
                    }
                    Err(e) => {
                        let _ = player.tell(host, Text::literal(format!("[Admin] Erreur rollback : {e}")));
                    }
                }
            }
            "trade" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let next = match arg.to_ascii_lowercase().as_str() {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    _ => !self.staff.inner.lock().unwrap().runtime_config.eco_trade_enabled,
                };
                self.staff.inner.lock().unwrap().runtime_config.eco_trade_enabled = next;
                let _ = player.tell(
                    host,
                    Text::literal(format!("[Admin] Coupe-circuit /trade : {}.", if next { "ACTIF" } else { "SUSPENDU" })),
                );
            }
            "recovery" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let parts: Vec<&str> = arg.split_whitespace().collect();
                if parts.len() < 3 {
                    let _ = player.tell(host, Text::literal("[Admin] Usage : /admin recovery <joueur> <item_id> <qty> [motif]"));
                    return Flow::Cancel;
                }
                let target_name = parts[0];
                let item_id = parts[1];
                let qty = parts[2].parse::<u32>().unwrap_or(0).clamp(1, 640);
                let reason = if parts.len() > 3 { parts[3..].join(" ") } else { "Compensation Admin".into() };
                if let Some(tp) = find_online_player_by_name(&*host, target_name)
                    && let Some(db) = shared_world_db()
                {
                    let tuuid = format_uuid_dashed(tp.uuid());
                    let src = format!("staff_grant:{pname}:{reason}");
                    if db.insert_recovery_item(&tuuid, &src, item_id, qty, None).is_ok() {
                        let _ = tp.tell(
                            host,
                            Text::literal(format!("[Recovery] Un administrateur a déposé +{qty}x {item_id} dans votre coffre (/claim_recovery).")),
                        );
                        let _ = player.tell(
                            host,
                            Text::literal(format!("[Admin] +{qty}x {item_id} envoyé en Recovery Chest à {target_name}.")),
                        );
                    }
                } else {
                    let _ = player.tell(host, Text::literal(format!("[Admin] Joueur '{target_name}' hors ligne (utilisez le Back-Office pour un joueur hors ligne).")));
                }
            }
            "quest" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let parts: Vec<&str> = arg.split_whitespace().collect();
                if parts.len() < 2 {
                    let _ = player.tell(host, Text::literal("[Admin] Usage : /admin quest <complete|reset> <quest_id>"));
                    return Flow::Cancel;
                }
                let mut rt = self.runtime.lock().unwrap();
                if let Some((isl_id, prog)) = rt.player_progress_mut(uuid) {
                    match parts[0] {
                        "complete" => {
                            prog.quest_completed.insert(parts[1].to_owned());
                            let mut ids: Vec<String> = prog.quest_completed.iter().cloned().collect();
                            ids.sort();
                            if let Some(db) = shared_world_db() {
                                let _ = db.update_island_quest_completed(&isl_id, &ids);
                            }
                            let _ = player.tell(host, Text::literal(format!("[Admin] Quête '{}' validée sur {isl_id}.", parts[1])));
                        }
                        "reset" => {
                            prog.quest_completed.remove(parts[1]);
                            crate::quests::forget_counts(&mut prog.quest_counts, parts[1]);
                            let mut ids: Vec<String> = prog.quest_completed.iter().cloned().collect();
                            ids.sort();
                            if let Some(db) = shared_world_db() {
                                let _ = db.update_island_quest_completed(&isl_id, &ids);
                            }
                            let _ = player.tell(host, Text::literal(format!("[Admin] Quête '{}' réinitialisée sur {isl_id}.", parts[1])));
                        }
                        _ => {
                            let _ = player.tell(host, Text::literal("[Admin] Usage : /admin quest <complete|reset> <quest_id>"));
                        }
                    }
                    push_hud_sync(host, level, &mut rt, player);
                }
            }
            "ach" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                let aid = arg.trim();
                if aid.is_empty() {
                    let _ = player.tell(host, Text::literal("[Admin] Usage : /admin ach <achievement_id>"));
                    return Flow::Cancel;
                }
                let mut rt = self.runtime.lock().unwrap();
                super::grant_modded_achievement(host, level, &mut rt, player, aid);
                let _ = player.tell(host, Text::literal(format!("[Admin] Succès '{aid}' vérifié/attribué.")));
            }
            "lab" => {
                self.handle_admin_lab_subcommand(host, level, player, role, &arg);
            }
            "sim" => {
                if !role.is_admin() {
                    let _ = player.tell(host, Text::literal("[Admin] Réservé aux Administrateurs."));
                    return Flow::Cancel;
                }
                match self.admin_lab.handle_sim_control(&self.staff, &arg) {
                    Ok(msg) => {
                        let _ = player.tell(host, Text::literal(msg));
                        let mut rt = self.runtime.lock().unwrap();
                        push_hud_sync(host, level, &mut rt, player);
                    }
                    Err(e) => {
                        let _ = player.tell(host, Text::literal(format!("[Admin Sim] {e}")));
                    }
                }
            }
            _ => {
                let _ = player.tell(
                    host,
                    Text::literal("[Admin] Sous-commandes : panel · status · lab <hub|sandbox|clone|arena|showroom|eco|preset|kit|invite|leave> · sim <pause|resume|step|catchup|power> · visit · slowmode · edit_override · quarantine · snapshot · rollback · trade · recovery · quest · ach"),
                );
            }
        }
        Flow::Cancel
    }

    fn handle_admin_lab_subcommand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player: PlayerRef,
        role: StaffRole,
        raw_arg: &str,
    ) {
        let Some(db) = shared_world_db() else {
            return;
        };
        let mut parts = raw_arg.trim().splitn(2, char::is_whitespace);
        let sub = parts.next().unwrap_or("hub").to_ascii_lowercase();
        let rest = parts.next().unwrap_or("").trim();
        let pname = player.name(&*host).unwrap_or_else(|| "Admin".into());

        // Allow an invited guest or any Staff to run `/admin lab leave`
        if sub == "leave" || sub == "exit" || sub == "off" {
            match self.admin_lab.leave_lab(host, db, &self.staff, player) {
                Ok(()) => {}
                Err(e) => {
                    let _ = player.tell(host, Text::literal(format!("[Admin Lab] Erreur sortie : {e}")));
                }
            }
            let mut rt = self.runtime.lock().unwrap();
            push_hud_sync(host, level, &mut rt, player);
            return;
        }

        // Bare zone navigation (`/admin lab hub|sandbox|clone|arena|showroom|eco`) only when NO
        // sub-action arguments were passed; `/admin lab clone <id>`, `/admin lab arena pvp`,
        // `/admin lab showroom rebuild`, `/admin lab eco list` fall through to the command dispatch!
        if rest.is_empty()
            && let Some(zone) = AdminLabZone::parse_str(&sub)
        {
            if !role.is_admin() && zone != AdminLabZone::Hub && zone != AdminLabZone::QaShowroom {
                let _ = player.tell(host, Text::literal("[Admin Lab] Seuls les Administrateurs peuvent utiliser cette zone de test."));
                return;
            }
            if let Err(e) = self.admin_lab.request_enter(host, db, &self.staff, player, zone) {
                let _ = player.tell(host, Text::literal(format!("[Admin Lab] {e}")));
            }
            let mut rt = self.runtime.lock().unwrap();
            push_hud_sync(host, level, &mut rt, player);
            return;
        }

        if !role.is_admin() {
            let _ = player.tell(host, Text::literal("[Admin Lab] Action réservée aux Administrateurs."));
            return;
        }

        let res = match sub.as_str() {
            "preset" => self.admin_lab.apply_sandbox_preset(host, db, &self.staff, player, rest),
            "kit" => self.admin_lab.grant_lab_kit(host, player, rest),
            "clone" => {
                let mut cp = rest.split_whitespace();
                let isl_id = cp.next().unwrap_or("").trim();
                let snap_id = cp.next().and_then(|s| s.parse::<i64>().ok());
                if isl_id.is_empty() {
                    Err("Usage : /admin lab clone <island_id> [snapshot_id]".into())
                } else {
                    self.admin_lab
                        .request_clone_for_player(host, db, shared_history(), &self.staff, player, isl_id, snap_id, &pname)
                }
            }
            "arena" => self.admin_lab.handle_arena_action(host, db, &self.staff, player, rest),
            "showroom" => self.admin_lab.handle_showroom_action(host, db, &self.staff, player, rest),
            "eco" | "economy" => self.admin_lab.handle_eco_bench_action(&pname, rest),
            "sim" => self.admin_lab.handle_sim_control(&self.staff, rest),
            "power" => self.admin_lab.handle_sim_control(&self.staff, "power"),
            "invite" => {
                let mut ip = rest.split_whitespace();
                let target_name = ip.next().unwrap_or("");
                let mins = ip.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(15);
                if let Some(tp) = find_online_player_by_name(&*host, target_name) {
                    self.admin_lab
                        .invite_guest(host, db, &self.staff, player, tp, mins)
                        .map(|()| format!("[Admin Lab] {target_name} invité en quarantaine pour {mins} min."))
                } else {
                    Err(format!("Joueur '{target_name}' introuvable en ligne."))
                }
            }
            _ => Err("Usage : /admin lab <hub|sandbox|clone|arena|showroom|eco|preset <T1..ALL>|kit <starter|atomic|nova>|invite <joueur> [min]|leave>".into()),
        };

        match res {
            Ok(msg) => {
                let _ = player.tell(host, Text::literal(msg));
            }
            Err(e) => {
                let _ = player.tell(host, Text::literal(format!("[Admin Lab] {e}")));
            }
        }
        let mut rt = self.runtime.lock().unwrap();
        push_hud_sync(host, level, &mut rt, player);
    }

    pub(crate) fn island_under_player(&self, host: &dyn ServerHost, player: PlayerRef) -> Option<String> {
        if player_dim_id(host, player) != DIM_ISLANDS {
            return None;
        }
        let pos = EntityRef::from(player).position(host)?;
        let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
        let rt = self.runtime.lock().unwrap();
        rt.slots.island_at_world_pos(bp).map(|(id, _)| id.to_owned())
    }

    /// Executes an atomic rollback from `island_history.sqlite`: pins `pin_pre_rollback` first,
    /// writes the target snapshot into `baf2-world.sqlite`, evacuates players on the slot to Hub,
    /// and unloads the slot so the next `/home` loads the restored island cleanly.
    pub(crate) fn execute_island_rollback(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        island_id: &str,
        snapshot_id: i64,
        actor: &str,
        reason: &str,
    ) -> Result<(), String> {
        let db = shared_world_db().ok_or_else(|| "baf2-world.sqlite indisponible".to_owned())?;
        let hist = shared_history().ok_or_else(|| "island_history.sqlite indisponible".to_owned())?;

        // 1. Flush active island and pin a safety `pin_pre_rollback` before modifying anything
        let _ = self.flush_all_active_islands(host);
        let _ = StaffRuntime::snapshot_island_to_history(
            Some(hist),
            db,
            island_id,
            Some("pin_pre_rollback"),
            &format!("Auto pré-rollback #{snapshot_id} par {actor} ({reason})"),
        );

        // 2. Fetch target snapshot blobs
        let snap = hist
            .load_snapshot(snapshot_id)?
            .ok_or_else(|| format!("Snapshot #{snapshot_id} introuvable"))?;
        if snap.island_id != island_id {
            return Err(format!(
                "Snapshot #{snapshot_id} appartient à {} (et non à {island_id})",
                snap.island_id
            ));
        }

        // 3. Evacuate anyone standing on this island slot & transition slot to `Unloading` with
        //    `wipe_only = true` so the wipe job NEVER captures old RAM/chunks over the rolled-back SQLite row!
        {
            let mut rt = self.runtime.lock().unwrap();
            if let Some((slot, _was_loading)) = rt.slots.mark_force_unloading(island_id) {
                for job in rt.load_jobs.iter_mut().filter(|j| j.island_id == island_id) {
                    job.release_tickets(host);
                }
                rt.load_jobs.retain(|j| j.island_id != island_id);
                for p in host.players().server_players() {
                    if player_dim_id(&*host, p) == DIM_ISLANDS
                        && let Some(pos) = EntityRef::from(p).position(&*host)
                    {
                        let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                        if slot.contains_xz(bp) {
                            let _ = EntityRef::from(p).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                            let _ = p.tell(
                                host,
                                Text::literal("[Minefactory] Votre île est en cours de restauration administrative — retour au Hub 2 s."),
                            );
                            set_toast(&mut rt, p.uuid(), "Île en restauration — retour au Hub.");
                            push_hud_sync(host, level, &mut rt, p);
                        }
                    }
                }
                if !rt.unload_jobs.iter().any(|u| u.island_id == island_id) {
                    rt.unload_jobs.push(IslandUnloadJob::new_wipe_only(island_id.to_owned(), slot));
                }
            }
        }

        // 4. Write target snapshot atomically into `baf2-world.sqlite`
        let logic: super::IslandLogicSnapshot = serde_json::from_str(&snap.state_json).unwrap_or_default();
        db.save_island_snapshot_atomic(
            island_id,
            Some(&snap.voxel_blob),
            snap.block_count,
            &snap.state_json,
            logic.progress.core_tier,
            logic.progress.starwright_stage,
            logic.progress.starwright_done,
            logic.progress.star_forge_deliveries,
            logic.progress.power,
            logic.progress.expanded_tier,
            true,
        )?;
        let _ = db.clear_last_locations_for_island(island_id);
        log::info!(
            target: "minefactory_admin",
            "{}",
            serde_json::json!({
                "stream": "admin_audit",
                "action": "island.rollback",
                "island_id": island_id,
                "snapshot_id": snapshot_id,
                "actor": actor,
                "reason": reason,
                "ts": unix_now(),
            })
        );
        Ok(())
    }

    /// Level 1 Reset: atomically pins `pin_pre_reset` in `island_history.sqlite`, notifies island
    /// members with a red HUD alert, evacuates them to Hub, wipes the active slot (`wipe_only`),
    /// and resets the island row & blobs cleanly back to a pristine T1 starter island.
    pub(crate) fn execute_island_reset_to_starter(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        island_id: &str,
        actor: &str,
        reason: &str,
    ) -> Result<serde_json::Value, String> {
        let db = shared_world_db().ok_or_else(|| "baf2-world.sqlite indisponible".to_owned())?;

        // 1. Flush active islands & auto-pin `pin_pre_reset` for 1-click historical rollback
        let _ = self.flush_all_active_islands(host);
        let pre_reset_snapshot_id = StaffRuntime::snapshot_island_to_history(
            shared_history(),
            db,
            island_id,
            Some("pin_pre_reset"),
            &format!("Auto pré-reset île par {actor} ({reason})"),
        )
        .ok();

        // 2. Evacuate anyone on this slot with a clear red HUD alert & schedule `wipe_only`
        let now = unix_now();
        {
            let mut rt = self.runtime.lock().unwrap();
            if let Some((slot, _was_loading)) = rt.slots.mark_force_unloading(island_id) {
                for job in rt.load_jobs.iter_mut().filter(|j| j.island_id == island_id) {
                    job.release_tickets(host);
                }
                rt.load_jobs.retain(|j| j.island_id != island_id);
                for p in host.players().server_players() {
                    if player_dim_id(&*host, p) == DIM_ISLANDS
                        && let Some(pos) = EntityRef::from(p).position(&*host)
                    {
                        let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                        if slot.contains_xz(bp) {
                            self.staff.set_player_returning_alert(
                                p.uuid(),
                                ActiveAlertBanner {
                                    id: format!("island-reset-{island_id}-{now}"),
                                    title: "Réinitialisation d'île effectuée".into(),
                                    body: format!(
                                        "Votre île a été réinitialisée (T1) — retour au Hub. Tapez /home pour y retourner. Motif : {reason}"
                                    ),
                                    urgent: true,
                                    expires_at_unix: now + 12,
                                    countdown_target_unix: None,
                                },
                            );
                            let _ = EntityRef::from(p).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                            let _ = p.play_sound(
                                host,
                                "minecraft:block.note_block.bell",
                                SoundSource::Players,
                                0.9,
                                1.2,
                            );
                            let _ = p.tell(
                                host,
                                Text::literal(format!(
                                    "[Minefactory] Votre île a été réinitialisée vers T1 ({reason}). Un snapshot pré-reset a été conservé."
                                )),
                            );
                            set_toast(&mut rt, p.uuid(), "Île réinitialisée (T1) — tapez /home.");
                            push_hud_sync(host, level, &mut rt, p);
                        }
                    }
                }
                if !rt.unload_jobs.iter().any(|u| u.island_id == island_id) {
                    rt.unload_jobs.push(IslandUnloadJob::new_wipe_only(island_id.to_owned(), slot));
                }
            }
            // Purge in-memory runtime caches for this island so reload starts from clean T1 state
            rt.island_progress.remove(island_id);
        }

        // 3. Reset SQLite row & blobs cleanly to T1 starter
        let row = db.reset_single_island_to_starter(island_id)?;
        // Also clear online members' active inventory if their active profile IS the reset island!
        for p in host.players().server_players() {
            let puuid = p.uuid();
            let active_is_reset = self
                .runtime
                .lock()
                .ok()
                .and_then(|rt| rt.player_home_island.get(&puuid).cloned())
                .as_deref()
                == Some(island_id);
            if active_is_reset
                && !self.staff.is_quarantined_staff(puuid)
                && player_dim_id(&*host, p) != horizon_baf2_proto::DIM_ADMIN_LAB
            {
                host.close_menu(puuid);
                crate::islands_hub::restore_player_profile_inventory(host, p, &[]);
                crate::islands_hub::grant_profile_starter_kit(host, p);
                let live = crate::islands_hub::capture_player_profile_inventory(&*host, p);
                let uuid_str = format_uuid_dashed(puuid);
                let _ = db.save_profile_inventory(&uuid_str, island_id, &live, true);
                let _ = db.set_meta(&format!("dat_island:{uuid_str}"), island_id);
            }
        }
        log::info!(
            target: "minefactory_admin",
            "{}",
            serde_json::json!({
                "stream": "admin_audit",
                "action": "island.reset",
                "island_id": island_id,
                "pre_reset_snapshot_id": pre_reset_snapshot_id,
                "actor": actor,
                "reason": reason,
                "ts": now,
            })
        );
        Ok(serde_json::json!({
            "ok": true,
            "island_id": row.island_id,
            "name": row.name,
            "pre_reset_snapshot_id": pre_reset_snapshot_id,
        }))
    }

    /// Level 3/4 World Reset: disconnects all online players cleanly, releases all island tickets/slots/caches,
    /// wipes `baf2-world.sqlite` gameplay tables and Horizon `players/data/*.dat`, and optionally persists
    /// an out-of-DB reset notice for returning offline players.
    pub(crate) fn execute_world_reset_live(
        &self,
        host: &mut dyn ServerHost,
        actor: &str,
        reason: &str,
        disconnect_msg: &str,
        offline_notice: Option<crate::staff::PersistedResetNotice>,
    ) -> Result<serde_json::Value, String> {
        let db = shared_world_db().ok_or_else(|| "baf2-world.sqlite indisponible".to_owned())?;
        let world_dir = super::resolved_world_dir();

        // 1. Disconnect all online players cleanly BEFORE wiping world DB / playerdata
        let players = host.players().server_players();
        let disconnected = players.len();
        for p in players {
            let _ = p.disconnect(host, Text::literal(disconnect_msg.to_owned()));
        }

        // 2. Evict all in-memory slots, load/unload jobs, machine/island caches & online registry
        {
            let mut rt = self.runtime.lock().unwrap();
            for job in &mut rt.load_jobs {
                job.release_tickets(host);
            }
            rt.load_jobs.clear();
            for job in &mut rt.unload_jobs {
                job.release_tickets(host);
            }
            rt.unload_jobs.clear();
            for job in &mut rt.checkpoint_jobs {
                job.release_tickets(host);
            }
            rt.checkpoint_jobs.clear();
            if let Some(t) = rt.overworld_wake_ticket.take() {
                let _ = t.release(host);
            }
            rt.relevant_data_marked.clear();
            let _ = rt.slots.clear_all();
            rt.pending_reacquire.clear();
            rt.island_progress.clear();
            rt.machines.clear();
            rt.belts = super::BeltNetwork::default();
            rt.live = Default::default();
            rt.watered.clear();
            rt.fluid_state.clear();
            rt.fluid_networks.clear();
            rt.last_pipe_visual.clear();
            rt.last_tank_visual.clear();
            rt.live.draw_per_s.clear();
            rt.live.visuals.clear();
            rt.live.forge_deliveries.clear();
            rt.last_silo_visual.clear();
            rt.splitter_rr.clear();
            rt.player_home_island.clear();
            rt.player_dims.clear();
            rt.player_achievements.clear();
            rt.player_achievement_toast.clear();
            rt.quest_banners.clear();
            rt.quest_banner_seen.clear();
            rt.toast.clear();
            rt.last_hud_sent.clear();
            rt.extraction_channels.clear();
            rt.pvp_combat_tag_until.clear();
            rt.wilds_entry_cooldown_until.clear();
            rt.persisted = super::PersistedState::default();
            if !self.allow_sandbox {
                rt.persisted.islands.retain(|i| !i.is_sandbox);
            }
        }
        if let Ok(mut map) = self.online_players.lock() {
            map.clear();
        }
        self.refresh_online_counters();
        if let Ok(mut g) = self.staff.inner.lock() {
            g.sessions.clear();
            g.cached_inventories.clear();
            g.quarantined_islands.clear();
            g.island_tick_ms.clear();
            g.active_alert_banner = None;
            g.player_returning_alerts.clear();
        }

        // 3. Atomically wipe `baf2-world.sqlite` gameplay tables
        let wiped_tables = db.wipe_world_for_reset()?;

        // 4. Delete Horizon per-player `.dat` files (Horizon 26.3 `baf2_skyblock/players/data/` + legacy fallbacks)
        let mut playerdata_removed = 0usize;
        for sub in [
            "baf2_skyblock/players/data",
            "baf2_skyblock/playerdata",
            "players/data",
            "playerdata",
        ] {
            let dir = world_dir.join(sub);
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e == "dat" || e == "dat_old")
                        && std::fs::remove_file(&p).is_ok()
                    {
                        playerdata_removed += 1;
                    }
                }
            }
        }

        // 5. Persist durable out-of-DB reset notice so returning offline players get a one-time HUD alert
        if let Some(notice) = offline_notice {
            let _ = save_persisted_reset_notice(&world_dir, &notice);
        }

        log::info!(
            target: "minefactory_admin",
            "{}",
            serde_json::json!({
                "stream": "admin_audit",
                "action": "world.reset",
                "actor": actor,
                "reason": reason,
                "disconnected_players": disconnected,
                "playerdata_removed": playerdata_removed,
                "wiped_tables": wiped_tables,
                "ts": unix_now(),
            })
        );
        Ok(serde_json::json!({
            "ok": true,
            "disconnected_players": disconnected,
            "playerdata_removed": playerdata_removed,
            "wiped_tables": wiped_tables,
        }))
    }

    /// Online atomic restore of `baf2-world.sqlite` from a gateway-staged verified SQLite file.
    pub(crate) fn execute_world_restore_live(
        &self,
        host: &mut dyn ServerHost,
        staged_sqlite_path: &std::path::Path,
        actor: &str,
        reason: &str,
        disconnect_msg: &str,
        offline_notice: Option<crate::staff::PersistedResetNotice>,
    ) -> Result<serde_json::Value, String> {
        let db = shared_world_db().ok_or_else(|| "baf2-world.sqlite indisponible".to_owned())?;
        let world_dir = super::resolved_world_dir();

        // 1. Disconnect all online players & clear live in-memory caches/slots so restored SQLite wins cleanly
        let players = host.players().server_players();
        let disconnected = players.len();
        for p in players {
            let _ = p.disconnect(host, Text::literal(disconnect_msg.to_owned()));
        }
        {
            let mut rt = self.runtime.lock().unwrap();
            for job in &mut rt.load_jobs {
                job.release_tickets(host);
            }
            rt.load_jobs.clear();
            for job in &mut rt.unload_jobs {
                job.release_tickets(host);
            }
            rt.unload_jobs.clear();
            for job in &mut rt.checkpoint_jobs {
                job.release_tickets(host);
            }
            rt.checkpoint_jobs.clear();
            if let Some(t) = rt.overworld_wake_ticket.take() {
                let _ = t.release(host);
            }
            rt.relevant_data_marked.clear();
            let _ = rt.slots.clear_all();
            rt.pending_reacquire.clear();
            rt.island_progress.clear();
            rt.machines.clear();
            rt.belts = super::BeltNetwork::default();
            rt.live = Default::default();
            rt.watered.clear();
            rt.fluid_state.clear();
            rt.fluid_networks.clear();
            rt.last_pipe_visual.clear();
            rt.last_tank_visual.clear();
            rt.live.draw_per_s.clear();
            rt.live.visuals.clear();
            rt.live.forge_deliveries.clear();
            rt.last_silo_visual.clear();
            rt.splitter_rr.clear();
            rt.player_home_island.clear();
            rt.player_dims.clear();
            rt.player_achievements.clear();
            rt.player_achievement_toast.clear();
            rt.quest_banners.clear();
            rt.quest_banner_seen.clear();
            rt.toast.clear();
            rt.last_hud_sent.clear();
            rt.persisted = super::PersistedState::default();
            if !self.allow_sandbox {
                rt.persisted.islands.retain(|i| !i.is_sandbox);
            }
        }
        if let Ok(mut map) = self.online_players.lock() {
            map.clear();
        }
        self.refresh_online_counters();

        // 2. Restore `baf2-world.sqlite` atomically online & clean up staged file
        let restored_stats = db.restore_from_sqlite_file(staged_sqlite_path);
        let _ = std::fs::remove_file(staged_sqlite_path);
        let stats = restored_stats?;

        // 3. Re-hydrate Staff runtime (quarantines, report counts) & persist offline notice
        self.staff.hydrate_from_db(db);
        if let Ok(mut g) = self.staff.inner.lock() {
            g.sessions.clear();
            g.cached_inventories.clear();
            g.island_tick_ms.clear();
            g.active_alert_banner = None;
            g.player_returning_alerts.clear();
        }
        if let Some(notice) = offline_notice {
            let _ = save_persisted_reset_notice(&world_dir, &notice);
        }

        log::info!(
            target: "minefactory_admin",
            "{}",
            serde_json::json!({
                "stream": "admin_audit",
                "action": "world.restore",
                "actor": actor,
                "reason": reason,
                "disconnected_players": disconnected,
                "restored_islands": stats.islands_total,
                "restored_members": stats.members_total,
                "ts": unix_now(),
            })
        );
        Ok(serde_json::json!({
            "ok": true,
            "disconnected_players": disconnected,
            "restored_stats": stats,
        }))
    }

    /// Handles `UiAction::Admin(...)` inside `handle_ui_action` (with `rt` already locked!).
    /// Never re-locks `self.runtime`.
    pub(crate) fn handle_admin_ui_action(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player: PlayerRef,
        action: AdminUiAction,
    ) {
        let uuid = player.uuid();
        let host_perm = player.permission_level(&*host).unwrap_or(0);
        let role = self.staff.effective_role(uuid, host_perm);
        if !role.is_staff() {
            return;
        }

        match action {
            AdminUiAction::OpenPanel => {
                let pos = EntityRef::from(player)
                    .position(&*host)
                    .map(|p| [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32])
                    .unwrap_or([0, 64, 0]);
                open_modal_for_player(host, level, rt, player, ModalKind::AdminPanel, pos, "", "", false);
            }
            AdminUiAction::ToggleStaffMode => {
                if let Some(db) = shared_world_db() {
                    let res = if self.staff.is_in_staff_mode(uuid) {
                        let r = self.staff.exit_staff_mode(host, db, player, true);
                        self.admin_lab.evict_guests_of_admin(host, db, &self.staff, uuid);
                        r
                    } else {
                        self.staff.enter_staff_mode(host, db, player)
                    };
                    if let Err(e) = res {
                        set_toast(rt, uuid, format!("Erreur /staff : {e}"));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ToggleFly => {
                if !self.staff.is_quarantined_staff(uuid) {
                    if let Some(db) = shared_world_db() {
                        match self.staff.enter_staff_mode(host, db, player) {
                            Ok(()) => set_toast(
                                rt,
                                uuid,
                                "Mode /staff activé (quarantaine survie) + Vol Créatif ON.",
                            ),
                            Err(e) => set_toast(rt, uuid, format!("Erreur /staff : {e}")),
                        }
                    }
                } else {
                    let on = self.staff.toggle_fly(host, player);
                    set_toast(rt, uuid, if on { "Vol Créatif ON." } else { "Vol Créatif OFF." });
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ToggleGod => {
                if !self.staff.is_quarantined_staff(uuid) {
                    if let Some(db) = shared_world_db() {
                        match self.staff.enter_staff_mode(host, db, player) {
                            Ok(()) => set_toast(
                                rt,
                                uuid,
                                "Mode /staff activé (quarantaine survie) + God Mode ON.",
                            ),
                            Err(e) => set_toast(rt, uuid, format!("Erreur /staff : {e}")),
                        }
                    }
                } else {
                    let on = self.staff.toggle_god(host, player);
                    set_toast(rt, uuid, if on { "God Mode ON." } else { "God Mode OFF." });
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ToggleVanish => {
                let on = self.staff.toggle_vanish(host, player);
                set_toast(rt, uuid, if on { "Vanish ON (invisible)." } else { "Vanish OFF." });
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::SetSpeed(tier) => {
                if !self.staff.is_quarantined_staff(uuid)
                    && let Some(db) = shared_world_db()
                    && let Err(e) = self.staff.enter_staff_mode(host, db, player)
                {
                    set_toast(rt, uuid, format!("Erreur /staff : {e}"));
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                if self.staff.set_speed(host, player, tier) {
                    set_toast(rt, uuid, format!("Vitesse Staff réglée sur ×{tier}."));
                } else {
                    set_toast(rt, uuid, "Impossible de régler la vitesse.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ToggleEditOverride { reason } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                let r = if reason.trim().is_empty() { "Support Admin Panel" } else { reason.trim() };
                let mut pinned = false;
                if !self.staff.has_active_edit_override(uuid, unix_now())
                    && player_dim_id(&*host, player) == DIM_ISLANDS
                    && let Some(ppos) = EntityRef::from(player).position(&*host)
                    && let Some((isl_id, slot)) = rt.slots.island_at_world_pos([
                        ppos[0].floor() as i32,
                        ppos[1].floor() as i32,
                        ppos[2].floor() as i32,
                    ])
                {
                    let isl_id = isl_id.to_owned();
                    let pname = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    if let Some(db) = shared_world_db() {
                        // Capture current island state directly using the already-locked `rt` (no re-lock!)
                        let cap = crate::island_store::capture_slot_snapshot_full(&*host, level, slot);
                        let logic = super::extract_slot_logic_snapshot(host, rt, &isl_id, slot, false);
                        let state_json = serde_json::to_string(&logic).unwrap_or_default();
                        let voxel_opt = if cap.missing_chunks == 0 && cap.snapshot.block_count() > 0 {
                            crate::island_store::encode_voxel_snapshot_gzip(&cap.snapshot).ok()
                        } else {
                            db.load_island_voxel_blob(&isl_id).ok().flatten()
                        };
                        if let (Some(hist), Some(blob)) = (shared_history(), voxel_opt.as_deref()) {
                            let bc = cap.snapshot.block_count();
                            pinned = hist
                                .record_pinned_snapshot(
                                    &isl_id,
                                    "pin_pre_edit",
                                    &format!("{pname}: {r}"),
                                    blob,
                                    &state_json,
                                    bc,
                                    unix_now(),
                                )
                                .is_ok();
                        }
                    }
                }
                let active = self.staff.toggle_edit_override(host, player, r, pinned);
                set_toast(
                    rt,
                    uuid,
                    if active {
                        if pinned {
                            "Edit-Override ACTIF (10 min · pin pré-édition enregistré)."
                        } else {
                            "Edit-Override ACTIF (10 min)."
                        }
                    } else {
                        "Edit-Override désactivé."
                    },
                );
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::UnstuckPlayer(name) => {
                if let Some(tp) = find_online_player_by_name(&*host, &name) {
                    let _ = EntityRef::from(tp).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                    let _ = tp.set_velocity(host, [0.0, 0.0, 0.0]);
                    rt.extraction_channels.remove(&tp.uuid());
                    set_toast(rt, tp.uuid(), "Débloqué au Hub par le Staff.");
                    set_toast(rt, uuid, format!("{name} débloqué au Hub."));
                    push_hud_sync(host, level, rt, tp);
                } else {
                    set_toast(rt, uuid, format!("Joueur '{name}' introuvable."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::VisitPlayer(name) => {
                if let Some(tp) = find_online_player_by_name(&*host, &name) {
                    let tdim = player_dim_id(&*host, tp);
                    let tpos = EntityRef::from(tp).position(&*host).unwrap_or(HOME_POS);
                    if tdim != DIM_ADMIN_LAB && self.staff.is_in_admin_lab(uuid) {
                        self.admin_lab.detach_lab_keeping_staff_mode(host, &self.staff, player);
                    }
                    let _ = EntityRef::from(player).teleport_to_level(host, &tdim, [tpos[0], tpos[1] + 0.5, tpos[2]], None);
                    set_toast(rt, uuid, format!("Téléporté sur {name}."));
                } else {
                    set_toast(rt, uuid, format!("Joueur '{name}' introuvable."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::SetLocalTime(ticks) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let _ = player.set_time(host, ticks.clamp(0, 24_000), false);
                    set_toast(rt, uuid, format!("Heure locale réglée à {ticks} ticks."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ToggleDebugMask(bit) => {
                if let Ok(mut g) = self.staff.inner.lock() {
                    let sess = g.sessions.entry(uuid).or_default();
                    sess.debug_overlay_mask ^= bit;
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::TriggerWildsReset => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let tick = rt.tick;
                    let ok = shared_world_db().is_some_and(|db| {
                        rt.wilds.as_mut().is_some_and(|w| w.trigger_reset(host, db, tick))
                    });
                    set_toast(
                        rt,
                        uuid,
                        if ok {
                            "Régénération Wilds lancée !"
                        } else {
                            "Régénération Wilds déjà en cours."
                        },
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ToggleTradeEnabled => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let next = {
                        let mut g = self.staff.inner.lock().unwrap();
                        g.runtime_config.eco_trade_enabled = !g.runtime_config.eco_trade_enabled;
                        g.runtime_config.eco_trade_enabled
                    };
                    set_toast(rt, uuid, if next { "/trade réactivé." } else { "/trade suspendu !" });
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::CycleSlowmode => {
                let next = {
                    let mut g = self.staff.inner.lock().unwrap();
                    let cur = g.runtime_config.chat_slowmode_secs;
                    let n = match cur {
                        0 => 3,
                        1..=3 => 5,
                        4..=5 => 10,
                        6..=10 => 30,
                        _ => 0,
                    };
                    g.runtime_config.chat_slowmode_secs = n;
                    n
                };
                set_toast(rt, uuid, format!("Slowmode chat : {next}s."));
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::BroadcastMaintenance { message, urgent } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if !message.trim().is_empty() {
                    let msg = message.trim().to_owned();
                    let now = unix_now();
                    self.staff.set_active_alert_banner(ActiveAlertBanner {
                        id: format!("maint-{now}"),
                        title: if urgent {
                            "Intervention Serveur Urgente".into()
                        } else {
                            "Maintenance Programmée".into()
                        },
                        body: msg.clone(),
                        urgent,
                        expires_at_unix: now + 15,
                        countdown_target_unix: if !urgent && msg.contains("60 secondes") {
                            Some(now + 60)
                        } else {
                            None
                        },
                    });
                    if let Ok(mut q) = self.pending_announcements.lock() {
                        q.push_back(crate::rpc::MaintenanceAnnouncement {
                            message: msg,
                            urgent,
                            flush_now: false,
                        });
                    }
                    set_toast(rt, uuid, "Alerte HUD & annonce serveur diffusées.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::PinCurrentIslandSnapshot { reason } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                let r = if reason.trim().is_empty() { "Pin manuel Console Staff" } else { reason.trim() };
                if player_dim_id(&*host, player) != DIM_ISLANDS {
                    set_toast(rt, uuid, "Placez-vous sur une île chargée pour épingler un snapshot.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                if let Some(ppos) = EntityRef::from(player).position(&*host)
                    && let Some((isl_id, slot)) = rt.slots.island_at_world_pos([
                        ppos[0].floor() as i32,
                        ppos[1].floor() as i32,
                        ppos[2].floor() as i32,
                    ])
                {
                    let isl_id = isl_id.to_owned();
                    let pname = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    if let Some(db) = shared_world_db() {
                        let cap = crate::island_store::capture_slot_snapshot_full(&*host, level, slot);
                        let logic = super::extract_slot_logic_snapshot(host, rt, &isl_id, slot, false);
                        let state_json = serde_json::to_string(&logic).unwrap_or_default();
                        let voxel_opt = if cap.missing_chunks == 0 && cap.snapshot.block_count() > 0 {
                            crate::island_store::encode_voxel_snapshot_gzip(&cap.snapshot).ok()
                        } else {
                            db.load_island_voxel_blob(&isl_id).ok().flatten()
                        };
                        if let (Some(hist), Some(blob)) = (shared_history(), voxel_opt.as_deref()) {
                            match hist.record_pinned_snapshot(
                                &isl_id,
                                "pin_manual",
                                &format!("{pname}: {r}"),
                                blob,
                                &state_json,
                                cap.snapshot.block_count(),
                                unix_now(),
                            ) {
                                Ok(id) => set_toast(rt, uuid, format!("Snapshot #{id} épinglé pour {isl_id}.")),
                                Err(e) => set_toast(rt, uuid, format!("Erreur snapshot : {e}")),
                            }
                        } else {
                            set_toast(rt, uuid, "Historique de snapshots indisponible pour cette île.");
                        }
                    }
                } else {
                    set_toast(rt, uuid, "Aucune île active détectée sous votre position.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ResetCurrentIslandWithBackup { reason } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                if player_dim_id(&*host, player) != DIM_ISLANDS {
                    set_toast(rt, uuid, "Placez-vous sur une île chargée pour lancer un reset île.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                if let Some(ppos) = EntityRef::from(player).position(&*host)
                    && let Some((isl_id, _)) = rt.slots.island_at_world_pos([
                        ppos[0].floor() as i32,
                        ppos[1].floor() as i32,
                        ppos[2].floor() as i32,
                    ])
                {
                    let isl_id = isl_id.to_owned();
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    let r = if reason.trim().is_empty() { "Reset Île Console Staff".to_owned() } else { reason.trim().to_owned() };
                    // Queue via `pending_rpc_actions` so `execute_island_reset_to_starter` runs cleanly
                    // without double-locking `self.runtime`!
                    if let Ok(mut g) = self.staff.inner.lock() {
                        g.pending_rpc_actions.push_back(StaffRpcAction::ResetIsland {
                            island_id: isl_id.clone(),
                            actor,
                            reason: r,
                            reply: crate::staff::new_rpc_sync_reply(),
                        });
                    }
                    set_toast(rt, uuid, format!("Reset de l'île {isl_id} (+pin pré-reset) lancé !"));
                } else {
                    set_toast(rt, uuid, "Aucune île active détectée sous votre position.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::EnterAdminLab(zone) => {
                if !role.is_admin() && zone != AdminLabZone::Hub && zone != AdminLabZone::QaShowroom {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    match self.admin_lab.request_enter(host, db, &self.staff, player, zone) {
                        Ok(()) => set_toast(rt, uuid, format!("Admin Lab : {}", zone.label_fr())),
                        Err(e) => set_toast(rt, uuid, format!("Admin Lab : {e}")),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LeaveAdminLab => {
                if let Some(db) = shared_world_db() {
                    match self.admin_lab.leave_lab(host, db, &self.staff, player) {
                        Ok(()) => set_toast(rt, uuid, "Retour en survie effectué."),
                        Err(e) => set_toast(rt, uuid, format!("Erreur sortie Lab : {e}")),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ApplyLabPreset(preset) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    match self.admin_lab.apply_sandbox_preset(host, db, &self.staff, player, &preset) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::GrantLabKit(kit) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    match self.admin_lab.grant_lab_kit(host, player, &kit) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabCloneIsland { island_id } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    match self.admin_lab.request_clone_for_player(
                        host,
                        db,
                        shared_history(),
                        &self.staff,
                        player,
                        &island_id,
                        None,
                        &actor,
                    ) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabArenaAction(cmd) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    match self.admin_lab.handle_arena_action(host, db, &self.staff, player, &cmd) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabShowroomAction(cmd) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    match self.admin_lab.handle_showroom_action(host, db, &self.staff, player, &cmd) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabEcoBenchAction(cmd) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    match self.admin_lab.handle_eco_bench_action(&actor, &cmd) {
                        Ok(msg) => {
                            let _ = player.tell(host, Text::literal(msg.clone()));
                            set_toast(rt, uuid, msg);
                        }
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabSimControl(cmd) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    match self.admin_lab.handle_sim_control(&self.staff, &cmd) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::SummonPlayer(name) => {
                let actor = player.name(&*host).unwrap_or_else(|| "Staff".into());
                let adim = player_dim_id(&*host, player);
                if adim == DIM_ADMIN_LAB {
                    set_toast(rt, uuid, "Utilisez « Inviter au Lab » pour téléporter un joueur dans l'Admin Lab en quarantaine.");
                } else if let Some(tp) = find_online_player_by_name(&*host, &name)
                    && let Some(apos) = EntityRef::from(player).position(&*host)
                {
                    let _ = EntityRef::from(tp).teleport_to_level(host, &adim, [apos[0], apos[1] + 0.25, apos[2]], None);
                    let _ = tp.tell(host, Text::literal(format!("[Staff] Vous avez été téléporté auprès de {actor}.")));
                    set_toast(rt, uuid, format!("{name} téléporté auprès de vous."));
                    relay_ingame_audit(uuid, &actor, role, "moderation", "info", "PLAYER_SUMMONED", Some(tp.uuid()), Some(&name), "Summon via console Staff", serde_json::json!({"dim": adim}));
                } else {
                    set_toast(rt, uuid, format!("Joueur '{name}' introuvable en ligne."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::FreezePlayer { target, freeze, reason } => {
                let actor = player.name(&*host).unwrap_or_else(|| "Staff".into());
                if let Some(tp) = find_online_player_by_name(&*host, &target) {
                    let r = if reason.trim().is_empty() { "Vérification Staff" } else { reason.trim() };
                    self.staff.set_player_frozen(host, tp, freeze, &actor, r);
                    set_toast(rt, uuid, if freeze { format!("{target} gelé.") } else { format!("{target} dégelé.") });
                    relay_ingame_audit(
                        uuid,
                        &actor,
                        role,
                        "moderation",
                        if freeze { "warn" } else { "info" },
                        if freeze { "PLAYER_FROZEN" } else { "PLAYER_UNFROZEN" },
                        Some(tp.uuid()),
                        Some(&target),
                        r,
                        serde_json::json!({"freeze": freeze}),
                    );
                    push_hud_sync(host, level, rt, tp);
                } else {
                    set_toast(rt, uuid, format!("Joueur '{target}' introuvable en ligne."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::InspectInventory(name) => {
                if let Some(tp) = find_online_player_by_name(&*host, &name) {
                    let snap = StaffRuntime::build_invsee_snapshot(&*host, tp);
                    let count = snap.slots.len();
                    self.staff.set_active_invsee(uuid, snap);
                    set_toast(rt, uuid, format!("InvSee {name} : {count} slot(s) occupé(s)."));
                } else {
                    set_toast(rt, uuid, format!("Joueur '{name}' introuvable en ligne."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::CloseInvSee => {
                self.staff.clear_active_invsee(uuid);
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ApplyInGameSanction {
                target,
                kind,
                duration_secs,
                reason,
            } => {
                let actor = player.name(&*host).unwrap_or_else(|| "Staff".into());
                let kind_norm = kind.trim().to_ascii_lowercase();
                let clean_reason = reason.trim();
                if clean_reason.chars().count() < 3 {
                    set_toast(rt, uuid, "Motif obligatoire (min. 3 caractères) pour toute sanction.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                // Role & duration caps (`ADR-0018` + Master Plan):
                // Mod -> warn/kick/mute ; Admin -> + tempban <= 7j (604800s). Permabans stay on Web /admin + Passkey Step-Up.
                let allowed = match kind_norm.as_str() {
                    "warn" | "kick" | "mute" => true,
                    "tempban" | "ban_account" => role.is_admin() && duration_secs.is_some_and(|d| (60..=604_800).contains(&d)),
                    _ => false,
                };
                if !allowed {
                    set_toast(rt, uuid, "Sanction non autorisée en jeu (ban permanent ou >7j : admin.minefactory.fr + Passkey).");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                let target_p = find_online_player_by_name(&*host, &target);
                let target_uuid = target_p.map(|p| p.uuid());
                let gateway_kind = if kind_norm == "tempban" { "ban_account" } else { kind_norm.as_str() };
                // Immediate live enforcement in-game
                if let Some(tp) = target_p {
                    match gateway_kind {
                        "warn" => {
                            let _ = tp.tell(host, Text::literal(format!("[Avertissement Staff] {clean_reason}")));
                            set_toast(rt, tp.uuid(), format!("Avertissement : {clean_reason}"));
                            push_hud_sync(host, level, rt, tp);
                        }
                        "mute" => {
                            let until = duration_secs.map(|s| unix_now() + (s as i64));
                            if let Ok(mut g) = self.staff.inner.lock() {
                                g.muted_until.insert(tp.uuid(), until);
                            }
                            let _ = tp.tell(host, Text::literal(format!("[Modération] Vous avez été rendu muet : {clean_reason}")));
                            push_hud_sync(host, level, rt, tp);
                        }
                        "kick" => {
                            let _ = tp.disconnect(host, Text::literal(format!("[Minefactory] Expulsé : {clean_reason}")));
                        }
                        "ban_account" => {
                            let _ = tp.disconnect(host, Text::literal(format!("[Minefactory] Banni temporairement : {clean_reason}")));
                        }
                        _ => {}
                    }
                }
                // Asynchronous non-blocking persistence in `factory.sqlite` (`sanctions` + `audit_ledger` v2)
                let relayed = shared_gateway_bridge().enqueue_sanction(InGameSanctionRelay {
                    actor_uuid_num: uuid,
                    actor_uuid: format_uuid_dashed(uuid),
                    actor_name: actor,
                    actor_role: role.as_str().to_owned(),
                    target_uuid: target_uuid.map(format_uuid_dashed),
                    target_name: target.clone(),
                    kind: gateway_kind.to_owned(),
                    duration_secs,
                    reason: clean_reason.to_owned(),
                });
                set_toast(
                    rt,
                    uuid,
                    if relayed {
                        format!("Sanction {gateway_kind} appliquée à {target} (synchro Back-Office en cours)…")
                    } else {
                        format!("Sanction {gateway_kind} appliquée en jeu à {target}.")
                    },
                );
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::UpdateInGameReport { report_id, status, note } => {
                let actor = player.name(&*host).unwrap_or_else(|| "Staff".into());
                if let Some(db) = shared_world_db() {
                    match db.update_in_game_report(report_id, &status, &actor, Some(&note)) {
                        Ok(Some(_)) => {
                            self.staff.set_open_reports_cached(db.count_in_game_reports());
                            set_toast(rt, uuid, format!("Signalement #{report_id} -> {status}."));
                            relay_ingame_audit(
                                uuid,
                                &actor,
                                role,
                                "moderation",
                                "info",
                                "INGAME_REPORT_UPDATED",
                                None,
                                None,
                                if note.trim().is_empty() { "Traitement signalement en jeu" } else { note.trim() },
                                serde_json::json!({"report_id": report_id, "status": status}),
                            );
                        }
                        Ok(None) => set_toast(rt, uuid, format!("Signalement #{report_id} introuvable.")),
                        Err(e) => set_toast(rt, uuid, format!("Erreur signalement : {e}")),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::SendStaffChat(msg) => {
                let trimmed = msg.trim();
                if !trimmed.is_empty() {
                    let sender = player.name(&*host).unwrap_or_else(|| "Staff".into());
                    self.staff.broadcast_staff_chat(host, &sender, role, trimmed);
                    set_toast(rt, uuid, "Message envoyé sur le Staff Chat (/sc).");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabSpawnItem { item_id, count } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if !self.staff.is_quarantined_staff(uuid)
                    || player_dim_id(&*host, player) != DIM_ADMIN_LAB
                {
                    set_toast(rt, uuid, "Spawner strictement réservé à l'Admin Lab (quarantaine active).");
                } else {
                    let qty = count.clamp(1, 64);
                    let id = item_id.trim();
                    if give_item(host, player, id, qty) {
                        set_toast(rt, uuid, format!("Lab Spawner : +{qty}x {id}"));
                    } else {
                        set_toast(rt, uuid, format!("Item inconnu : {id}"));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabClearInventory => {
                if !self.staff.is_quarantined_staff(uuid)
                    || player_dim_id(&*host, player) != DIM_ADMIN_LAB
                {
                    set_toast(rt, uuid, "Nettoyage d'inventaire autorisé uniquement dans l'Admin Lab.");
                } else {
                    clear_player_inventory(host, player);
                    set_toast(rt, uuid, "Inventaire Admin Lab vidé.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabClearEntities => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    match self.admin_lab.clear_lab_entities(host) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabResetCloneSlot(slot_idx) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    match self.admin_lab.reset_clone_slot(host, slot_idx) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabTeleportCloneSlot(slot_idx) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    match self.admin_lab.teleport_to_clone_slot(host, db, &self.staff, player, slot_idx) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabInviteGuest(name) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db()
                    && let Some(gp) = find_online_player_by_name(&*host, &name)
                {
                    match self.admin_lab.invite_guest(host, db, &self.staff, player, gp, 30) {
                        Ok(()) => set_toast(rt, uuid, format!("{name} invité dans l'Admin Lab (30 min, quarantaine).")),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                } else {
                    set_toast(rt, uuid, format!("Joueur '{name}' introuvable en ligne."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabEvictGuest(raw_target) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    let guest_uuid = parse_uuid_u128(&raw_target)
                        .or_else(|| find_online_player_by_name(&*host, &raw_target).map(|p| p.uuid()));
                    if let Some(gid) = guest_uuid {
                        match self.admin_lab.evict_guest_by_uuid(host, db, &self.staff, gid) {
                            Ok(msg) => set_toast(rt, uuid, msg),
                            Err(e) => set_toast(rt, uuid, e),
                        }
                    } else {
                        set_toast(rt, uuid, format!("Invité '{raw_target}' introuvable dans le Lab."));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::LabClose => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    match self.admin_lab.close_lab_now(host, db, &self.staff) {
                        Ok(msg) => set_toast(rt, uuid, msg),
                        Err(e) => set_toast(rt, uuid, e),
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::SetWeather(mode) => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let (cmd, label) = match mode {
                        1 => ("weather rain", "Pluie"),
                        2 => ("weather thunder", "Orage"),
                        _ => ("weather clear", "Ciel dégagé"),
                    };
                    let _ = host.commands().run_command(cmd);
                    if let Ok(mut g) = self.staff.inner.lock() {
                        g.weather_mode = mode.min(2);
                    }
                    set_toast(rt, uuid, format!("Météo réglée sur : {label}."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ToggleRecoveryClaimEnabled => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let next = {
                        let mut g = self.staff.inner.lock().unwrap();
                        g.runtime_config.eco_recovery_claim_enabled =
                            !g.runtime_config.eco_recovery_claim_enabled;
                        g.runtime_config.eco_recovery_claim_enabled
                    };
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    relay_ingame_audit(uuid, &actor, role, "economy", "warn", "RECOVERY_CLAIM_TOGGLED", None, None, "Kill switch Recovery Claim", serde_json::json!({"enabled": next}));
                    set_toast(
                        rt,
                        uuid,
                        if next {
                            "/claim_recovery réactivé."
                        } else {
                            "/claim_recovery suspendu !"
                        },
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::ClearAlertBanner => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    self.staff.clear_active_alert_banner();
                    set_toast(rt, uuid, "Bannière d'alerte HUD effacée.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::RequestIslandSnapshots(island_id) => {
                self.staff.set_selected_island(uuid, island_id);
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandTeleportById { island_id } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                let Some(db) = shared_world_db() else {
                    set_toast(rt, uuid, "Base monde indisponible.");
                    push_hud_sync(host, level, rt, player);
                    return;
                };
                let Ok(Some(isl)) = db.find_island_by_id(&island_id) else {
                    set_toast(rt, uuid, format!("Île introuvable : {island_id}"));
                    push_hud_sync(host, level, rt, player);
                    return;
                };
                // Leave Admin Lab cleanly if currently in Lab, then auto-enable `/staff` quarantine
                // so offline inspection is ALWAYS safe, flight-enabled, and read-only unless Edit Override is active!
                self.admin_lab
                    .ensure_clean_exit_if_leaving_lab(host, db, &self.staff, player);
                if !self.staff.is_in_staff_mode(uuid)
                    && let Err(e) = self.staff.enter_staff_mode(host, db, player)
                {
                    set_toast(rt, uuid, format!("Impossible d'activer /staff : {e}"));
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                self.staff.set_selected_island(uuid, island_id.clone());
                host.close_menu(uuid);
                rt.open_modals.remove(&uuid);
                rt.open_machine_pos.remove(&uuid);
                rt.extraction_channels.remove(&uuid);
                let tick_now = rt.tick;
                if let Some(w) = rt.wilds.as_mut() {
                    w.remove_transit_player(uuid);
                    w.grant_sky_drop_immunity(uuid, tick_now);
                }

                let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                match rt.slots.acquire_for_staff_inspection(&island_id, uuid) {
                    slot_manager::AcquireOutcome::AlreadyLoaded { slot, ready } => {
                        let spawn = slot.spawn_pos();
                        let dest = if ready {
                            spawn
                        } else {
                            [spawn[0], spawn[1] + 2.5, spawn[2]]
                        };
                        let _ = EntityRef::from(player).teleport_to_level(
                            host,
                            DIM_ISLANDS,
                            dest,
                            Some([180.0, 12.0]),
                        );
                        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
                        rt.player_dims.insert(uuid, DIM_ISLANDS.to_owned());
                        apply_dynamic_view_distance(host, rt, player, DIM_ISLANDS);
                        self.staff.enforce_staff_abilities(host, player);
                        if !ready {
                            self.staff.rescue_staff_flight(host, player);
                        }
                        let mode_lbl = if rt.slots.is_slot_inspecting(&island_id) {
                            "Inspection hors ligne (sim en pause)"
                        } else {
                            "Île en ligne"
                        };
                        set_toast(rt, uuid, format!("[Staff TP] {} · {mode_lbl}", isl.name));
                    }
                    slot_manager::AcquireOutcome::NeedsLoad { slot } => {
                        // Offline island -> load in paused `StaffInspection` mode (ZERO offline catchup!)
                        self.enqueue_island_load_for_inspection(
                            host,
                            rt,
                            &island_id,
                            slot,
                            db,
                            Some(&isl),
                        );
                        let spawn = slot.spawn_pos();
                        let hover = [spawn[0], spawn[1] + 3.0, spawn[2]];
                        let _ = EntityRef::from(player).teleport_to_level(
                            host,
                            DIM_ISLANDS,
                            hover,
                            Some([180.0, 15.0]),
                        );
                        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
                        rt.player_dims.insert(uuid, DIM_ISLANDS.to_owned());
                        apply_dynamic_view_distance(host, rt, player, DIM_ISLANDS);
                        self.staff.rescue_staff_flight(host, player);
                        set_toast(
                            rt,
                            uuid,
                            format!(
                                "[Staff TP] Chargement hors ligne de {} (sim en pause, /staff actif)…",
                                isl.name
                            ),
                        );
                    }
                    slot_manager::AcquireOutcome::WaitForUnload { .. } => {
                        set_toast(
                            rt,
                            uuid,
                            "Cette île termine son déchargement — réessayez dans 2 s.",
                        );
                    }
                }
                relay_ingame_audit(
                    uuid,
                    &actor,
                    role,
                    "island",
                    "info",
                    "ISLAND_TELEPORT_INSPECT",
                    None,
                    Some(&island_id),
                    "Inspection TP Console Staff V2",
                    serde_json::json!({
                        "island_id": island_id,
                        "island_name": isl.name,
                        "offline_inspection": rt.slots.is_slot_inspecting(&island_id),
                    }),
                );
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandSnapshotById { island_id, reason } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    let r = if reason.trim().is_empty() { "Pin manuel Console V2" } else { reason.trim() };
                    self.staff.set_selected_island(uuid, island_id.clone());
                    if let Ok(mut g) = self.staff.inner.lock() {
                        g.pending_rpc_actions.push_back(StaffRpcAction::IslandSnapshot {
                            island_id: island_id.clone(),
                            actor: actor.clone(),
                            reason: r.to_owned(),
                        });
                    }
                    relay_ingame_audit(uuid, &actor, role, "island", "info", "ISLAND_SNAPSHOT_PINNED", None, Some(&island_id), r, serde_json::json!({"island_id": island_id}));
                    set_toast(rt, uuid, format!("Snapshot lancé pour l'île {island_id}."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandRollbackById {
                island_id,
                snapshot_id,
                reason,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    let r = if reason.trim().is_empty() { "Rollback Console V2" } else { reason.trim() };
                    if let Ok(mut g) = self.staff.inner.lock() {
                        g.pending_rpc_actions.push_back(StaffRpcAction::IslandRollback {
                            island_id: island_id.clone(),
                            snapshot_id,
                            actor: actor.clone(),
                            reason: r.to_owned(),
                        });
                    }
                    relay_ingame_audit(uuid, &actor, role, "island", "critical", "ISLAND_ROLLBACK", None, Some(&island_id), r, serde_json::json!({"island_id": island_id, "snapshot_id": snapshot_id}));
                    set_toast(rt, uuid, format!("Rollback #{snapshot_id} lancé sur {island_id}."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandQuarantineById {
                island_id,
                quarantine,
                reason,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    let r = if reason.trim().is_empty() { "Quarantaine Console V2" } else { reason.trim() };
                    if db.set_island_quarantine(&island_id, quarantine, &actor, r).is_ok() {
                        if let Ok(mut g) = self.staff.inner.lock() {
                            if quarantine {
                                g.quarantined_islands.insert(island_id.clone(), r.to_owned());
                            } else {
                                g.quarantined_islands.remove(&island_id);
                            }
                        }
                        relay_ingame_audit(uuid, &actor, role, "island", "warn", "ISLAND_QUARANTINE", None, Some(&island_id), r, serde_json::json!({"island_id": island_id, "quarantine": quarantine}));
                        set_toast(rt, uuid, format!("Île {island_id} : quarantaine {}.", if quarantine { "ACTIVE" } else { "LEVÉE" }));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandUnloadById { island_id, reason } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    let r = if reason.trim().is_empty() { "Déchargement Console V2" } else { reason.trim() };
                    if let Ok(mut g) = self.staff.inner.lock() {
                        g.pending_rpc_actions.push_back(StaffRpcAction::IslandUnload {
                            island_id: island_id.clone(),
                            actor: actor.clone(),
                            reason: r.to_owned(),
                        });
                    }
                    relay_ingame_audit(uuid, &actor, role, "island", "info", "ISLAND_UNLOAD", None, Some(&island_id), r, serde_json::json!({"island_id": island_id}));
                    set_toast(rt, uuid, format!("Déchargement demandé pour {island_id}."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandResetById { island_id, reason } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    let r = if reason.trim().is_empty() { "Reset Île Console V2" } else { reason.trim() };
                    if let Ok(mut g) = self.staff.inner.lock() {
                        g.pending_rpc_actions.push_back(StaffRpcAction::ResetIsland {
                            island_id: island_id.clone(),
                            actor: actor.clone(),
                            reason: r.to_owned(),
                            reply: crate::staff::new_rpc_sync_reply(),
                        });
                    }
                    relay_ingame_audit(uuid, &actor, role, "island", "critical", "ISLAND_RESET", None, Some(&island_id), r, serde_json::json!({"island_id": island_id}));
                    set_toast(rt, uuid, format!("Reset de l'île {island_id} (+pin pré-reset) lancé !"));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandSetCoreTier {
                island_id,
                tier,
                reason,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let target_t = tier.clamp(1, MAX_CORE_TIER);
                    let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                    let r = if reason.trim().is_empty() { "Support Core Tier Admin" } else { reason.trim() };
                    let prog = rt.island_progress.entry(island_id.clone()).or_default();
                    let cur_exp = prog.expanded_tier.max(1);
                    prog.core_tier = target_t;
                    prog.expanded_tier = target_t;
                    rt.dirty = true;
                    if let Some(slot) = rt.slots.slot_for_island(&island_id) {
                        crate::evolve_homestead_core_with_relocation(
                            host,
                            level,
                            rt,
                            slot.anchor(),
                            target_t,
                        );
                        let from_r = island_radius_for_tier(cur_exp);
                        let to_r = island_radius_for_tier(target_t);
                        if to_r > from_r {
                            rt.expansion_jobs.push(crate::world_gen::create_expansion_job(
                                island_id.clone(),
                                slot,
                                from_r,
                                to_r,
                                cur_exp,
                                target_t,
                            ));
                        }
                    }
                    relay_ingame_audit(uuid, &actor, role, "island", "warn", "ISLAND_CORE_TIER_SET", None, Some(&island_id), r, serde_json::json!({"island_id": island_id, "tier": target_t}));
                    set_toast(rt, uuid, format!("Core de {island_id} réglé sur T{target_t}."));
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandGrantQuest {
                island_id,
                quest_id,
                reason,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let qid = quest_id.trim();
                    let valid = MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter()).any(|q| q.id == qid);
                    if !valid {
                        set_toast(rt, uuid, format!("Quête inconnue : {qid}"));
                    } else {
                        let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                        let r = if reason.trim().is_empty() { "Support déblocage quête Admin" } else { reason.trim() };
                        let prog = rt.island_progress.entry(island_id.clone()).or_default();
                        prog.quest_completed.insert(qid.to_owned());
                        rt.dirty = true;
                        relay_ingame_audit(uuid, &actor, role, "island", "warn", "ISLAND_QUEST_GRANTED", None, Some(&island_id), r, serde_json::json!({"island_id": island_id, "quest_id": qid}));
                        set_toast(rt, uuid, format!("Quête '{qid}' validée sur {island_id}."));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::IslandUnlockAchievement {
                target,
                achievement_id,
                reason,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else {
                    let aid = achievement_id.trim();
                    if achievement_def(aid).is_none() {
                        set_toast(rt, uuid, format!("Succès inconnu : {aid}"));
                    } else if let Some(tp) = find_online_player_by_name(&*host, &target) {
                        let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                        let r = if reason.trim().is_empty() { "Support succès Admin" } else { reason.trim() };
                        let t_uuid = format_uuid_dashed(tp.uuid());
                        if let Some(db) = shared_world_db() {
                            let _ = db.grant_player_achievement(&t_uuid, aid);
                        }
                        rt.player_achievements.entry(tp.uuid()).or_default().insert(aid.to_owned());
                        relay_ingame_audit(uuid, &actor, role, "island", "warn", "ACHIEVEMENT_GRANTED", Some(tp.uuid()), Some(&target), r, serde_json::json!({"achievement_id": aid}));
                        set_toast(rt, uuid, format!("Succès '{aid}' débloqué pour {target}."));
                        push_hud_sync(host, level, rt, tp);
                    } else {
                        set_toast(rt, uuid, format!("Joueur '{target}' introuvable en ligne."));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::GrantRecoveryItem {
                target,
                item_id,
                count,
                reason,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                } else if let Some(db) = shared_world_db() {
                    let qty = count.clamp(1, 6400);
                    let id = item_id.trim();
                    let target_uuid = find_online_player_by_name(&*host, &target)
                        .map(|p| format_uuid_dashed(p.uuid()))
                        .or_else(|| parse_uuid_u128(&target).map(format_uuid_dashed));
                    if let Some(t_uuid) = target_uuid {
                        let actor = player.name(&*host).unwrap_or_else(|| "Admin".into());
                        let r = if reason.trim().is_empty() { "Support coffre récupération" } else { reason.trim() };
                        let src = format!("staff_grant:{actor}:{}", r.chars().take(64).collect::<String>());
                        match db.insert_recovery_item(&t_uuid, &src, id, qty, None) {
                            Ok(()) => {
                                relay_ingame_audit(uuid, &actor, role, "economy", "warn", "RECOVERY_GRANT", parse_uuid_u128(&t_uuid), Some(&target), r, serde_json::json!({"item_id": id, "count": qty}));
                                set_toast(rt, uuid, format!("Coffre récupération +{qty}x {id} envoyé à {target}."));
                            }
                            Err(e) => set_toast(rt, uuid, format!("Erreur coffre : {e}")),
                        }
                    } else {
                        set_toast(rt, uuid, format!("Cible '{target}' introuvable (connectée ou UUID)."));
                    }
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::SaveAdminVault {
                save_username,
                save_skin,
                save_settings,
                save_passkeys,
                save_island,
                save_inventory,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                let world_bundle = if save_island || save_inventory {
                    match self.export_admin_vault_world_locked(
                        host,
                        level,
                        rt,
                        uuid,
                        save_island,
                        save_inventory,
                    ) {
                        Ok(val) => Some(val),
                        Err(e) => {
                            set_toast(rt, uuid, format!("Erreur capture île/inv. : {e}"));
                            push_hud_sync(host, level, rt, player);
                            return;
                        }
                    }
                } else {
                    None
                };
                let payload = serde_json::json!({
                    "actor_uuid": format_uuid_dashed(uuid),
                    "save_username": save_username,
                    "save_skin": save_skin,
                    "save_settings": save_settings,
                    "save_passkeys": save_passkeys,
                    "save_island": save_island,
                    "save_inventory": save_inventory,
                    "world_bundle": world_bundle,
                });
                if shared_gateway_bridge().enqueue_vault_save(uuid, payload) {
                    set_toast(rt, uuid, "Sauvegarde du Coffre Anti-Reset en cours…");
                } else {
                    set_toast(
                        rt,
                        uuid,
                        "Pont Gateway indisponible (vérifiez GATEWAY_INTERNAL_URL).",
                    );
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::RestoreAdminVaultWorld {
                restore_island,
                restore_inventory,
            } => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                let (pid_opt, _) = self.staff.admin_vault_login_hints(uuid);
                let fallback_pid = pid_opt.unwrap_or_else(|| format_uuid_dashed(uuid));
                if shared_gateway_bridge().enqueue_vault_world_fetch(
                    uuid,
                    fallback_pid,
                    restore_island,
                    restore_inventory,
                    true,
                ) {
                    set_toast(rt, uuid, "Restauration Île / Inventaire depuis le Coffre…");
                } else {
                    set_toast(rt, uuid, "Pont Gateway indisponible pour restaurer le Coffre.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::DeleteAdminVault => {
                if !role.is_admin() {
                    set_toast(rt, uuid, "Réservé aux Administrateurs.");
                    push_hud_sync(host, level, rt, player);
                    return;
                }
                if shared_gateway_bridge().enqueue_vault_delete(uuid) {
                    set_toast(rt, uuid, "Suppression de votre sauvegarde Coffre en cours…");
                } else {
                    set_toast(rt, uuid, "Pont Gateway indisponible.");
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::RefreshAdminVault => {
                if role.is_admin() {
                    let _ = shared_gateway_bridge().enqueue_vault_status_fetch(uuid);
                }
                push_hud_sync(host, level, rt, player);
            }
            AdminUiAction::QuickTeleportHome => {
                if self.staff.is_in_admin_lab(uuid) {
                    self.admin_lab
                        .detach_lab_keeping_staff_mode(host, &self.staff, player);
                }
                self.request_return_home(host, level, rt, player);
            }
            AdminUiAction::QuickTeleportHub => {
                if self.staff.is_in_admin_lab(uuid) {
                    self.admin_lab
                        .detach_lab_keeping_staff_mode(host, &self.staff, player);
                }
                self.request_teleport_hub(host, level, rt, player);
            }
        }
    }

    /// Exports an Admin's home island (live voxels + logic state + achievements + prefs) and
    /// REAL survival inventory (`staff_saved_state` if currently in `/staff`/Lab, else live slots)
    /// into a JSON `AdminVaultWorldBundle` compatible with `factory-core`.
    pub(crate) fn export_admin_vault_world_locked(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        rt: &mut FactoryRuntime,
        player_uuid: u128,
        include_island: bool,
        include_inventory: bool,
    ) -> Result<serde_json::Value, String> {
        let db = shared_world_db().ok_or_else(|| "baf2-world.sqlite indisponible".to_owned())?;
        let uuid_dashed = format_uuid_dashed(player_uuid);

        let island_val = if include_island {
            if let Some(isl) = db.find_player_home_island(&uuid_dashed)? {
                let mut voxel_blob_opt: Option<Vec<u8>> = None;
                let mut block_count: u32 = 0;
                let mut state_json = db
                    .load_island_state_blob(&isl.island_id)?
                    .unwrap_or_else(|| "{}".to_owned());
                let mut core_tier = isl.core_tier.max(1);
                let mut expanded_tier = isl.expanded_tier.max(core_tier);
                let mut starwright_stage = isl.starwright_stage.max(1);
                let mut starwright_done = isl.starwright_done;
                let mut star_forge_deliveries = isl.star_forge_deliveries;
                let mut power = isl.power;
                let mut quests_completed_count: u32 = 0;

                if let Some(slot) = rt.slots.slot_for_island(&isl.island_id) {
                    let cap = crate::island_store::capture_slot_snapshot_full(&*host, level, slot);
                    if cap.missing_chunks == 0 && cap.snapshot.block_count() > 0 {
                        block_count = cap.snapshot.block_count();
                        voxel_blob_opt =
                            crate::island_store::encode_voxel_snapshot_gzip(&cap.snapshot).ok();
                    }
                    let logic =
                        super::extract_slot_logic_snapshot(host, rt, &isl.island_id, slot, false);
                    core_tier = logic.progress.core_tier.max(1);
                    expanded_tier = logic.progress.expanded_tier.max(core_tier);
                    starwright_stage = logic.progress.starwright_stage.max(1);
                    starwright_done = logic.progress.starwright_done;
                    star_forge_deliveries = logic.progress.star_forge_deliveries;
                    power = logic.progress.power;
                    quests_completed_count = logic.progress.quest_completed.len() as u32;
                    if let Ok(sj) = serde_json::to_string(&logic) {
                        state_json = sj;
                    }
                } else if let Ok(logic) = serde_json::from_str::<super::IslandLogicSnapshot>(&state_json) {
                    quests_completed_count = logic.progress.quest_completed.len() as u32;
                }

                if voxel_blob_opt.is_none()
                    && let Ok(Some(db_blob)) = db.load_island_voxel_blob(&isl.island_id)
                {
                    if let Ok(decoded) = crate::island_store::decode_voxel_snapshot_gzip(&db_blob) {
                        block_count = decoded.block_count();
                    }
                    voxel_blob_opt = Some(db_blob);
                }

                if let Some(vbytes) = voxel_blob_opt {
                    let achievements = db
                        .load_player_achievements(&uuid_dashed)
                        .unwrap_or_default();
                    let prefs = db
                        .load_player_prefs(&uuid_dashed)
                        .ok()
                        .and_then(|p| serde_json::to_value(p).ok());
                    Some(serde_json::json!({
                        "island_id": isl.island_id,
                        "island_name": isl.name,
                        "core_tier": core_tier,
                        "expanded_tier": expanded_tier,
                        "starwright_stage": starwright_stage,
                        "starwright_done": starwright_done,
                        "star_forge_deliveries": star_forge_deliveries,
                        "power": power,
                        "allow_visitors": isl.allow_visitors,
                        "block_count": block_count,
                        "quests_completed_count": quests_completed_count,
                        "voxel_blob_b64": encode_base64_std(&vbytes),
                        "state_json": state_json,
                        "achievements": achievements,
                        "prefs": prefs,
                    }))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        let inventory_val = if include_inventory {
            // ANTI-DUPE INVARIANT: when the Admin is currently in `/staff` or Admin Lab mode,
            // read their real saved survival inventory from `staff_saved_state`, NEVER their Lab/empty slots!
            if let Ok(Some(saved_staff)) = db.peek_staff_state(&uuid_dashed) {
                Some(serde_json::json!({
                    "slots": saved_staff.slots,
                    "source": "staff_saved",
                }))
            } else if let Some(p) = host.player(player_uuid) {
                let slots: Vec<crate::world_db::SavedStaffSlot> = p
                    .inventory_slots(&*host)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|(slot, st)| {
                        if st.count() == 0 {
                            return None;
                        }
                        Some(crate::world_db::SavedStaffSlot {
                            slot,
                            item_id: st.item().id(&*host),
                            count: st.count(),
                            damage: st.damage(),
                        })
                    })
                    .collect();
                Some(serde_json::json!({
                    "slots": slots,
                    "source": "survival",
                }))
            } else {
                self.staff
                    .inner
                    .lock()
                    .ok()
                    .and_then(|g| g.cached_inventories.get(&player_uuid).cloned())
                    .map(|cached| {
                        serde_json::json!({
                            "slots": cached,
                            "source": "cached",
                        })
                    })
            }
        } else {
            None
        };

        Ok(serde_json::json!({
            "island": island_val,
            "inventory": inventory_val,
        }))
    }

    /// Restores an Admin's saved island (voxels + machines + quests + achievements + prefs) and/or
    /// survival inventory from `/data/admin-vault`.
    /// - Automatic (`!manual`): runs AT MOST ONCE per world lifecycle (guarded by `world_meta` key
    ///   `admin_vault_restored:<preset_id>` which resets on Level 3/4 resets) and NEVER overwrites
    ///   an island that already has player progress.
    /// - Manual (`manual`): auto-pins `pin_pre_rollback` on the current island BEFORE overwriting.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_admin_vault_world_on_tick(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player_uuid: u128,
        preset_id: &str,
        bundle: &serde_json::Value,
        restore_island: bool,
        restore_inventory: bool,
        manual: bool,
        actor: &str,
    ) -> Result<serde_json::Value, String> {
        let db = shared_world_db().ok_or_else(|| "baf2-world.sqlite indisponible".to_owned())?;
        let uuid_dashed = format_uuid_dashed(player_uuid);
        let host_perm = host
            .player(player_uuid)
            .and_then(|p| p.permission_level(&*host))
            .unwrap_or(0);
        let eff_role = self.staff.effective_role(player_uuid, host_perm);
        if !manual && !eff_role.is_admin() {
            return Err("Restauration automatique réservée aux Administrateurs".into());
        }

        let marker_id = if preset_id.trim().is_empty() {
            uuid_dashed.as_str()
        } else {
            preset_id.trim()
        };
        let meta_key = format!("admin_vault_restored:{marker_id}");
        if !manual && db.get_meta(&meta_key).ok().flatten().is_some() {
            return Ok(serde_json::json!({ "ok": true, "skipped": "already_restored" }));
        }

        let player_opt = host.player(player_uuid);
        let pname = player_opt
            .and_then(|p| p.name(&*host))
            .unwrap_or_else(|| actor.to_owned());

        let mut island_restored = false;
        let mut restored_island_id: Option<String> = None;
        let mut island_was_pristine = true;

        if restore_island && let Some(isl_obj) = bundle.get("island").and_then(|v| v.as_object()) {
            let (home_row, _created) = match db.find_player_home_island(&uuid_dashed)? {
                Some(row) => (row, false),
                None => db.ensure_player_island(&uuid_dashed, &pname)?,
            };
            island_was_pristine = !home_row.has_relevant_data && home_row.core_tier <= 1;

            if manual || island_was_pristine {
                let b64 = isl_obj
                    .get("voxel_blob_b64")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let voxel_bytes = decode_base64_std(b64)
                    .map_err(|e| format!("voxel_blob_b64 invalide : {e}"))?;
                if voxel_bytes.is_empty() {
                    return Err("Blob voxel de l'île sauvegardée vide".into());
                }
                let state_json = isl_obj
                    .get("state_json")
                    .and_then(|v| v.as_str())
                    .unwrap_or("{}");
                let island_name = isl_obj
                    .get("island_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Mon Île");
                let core_tier = isl_obj
                    .get("core_tier")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1)
                    .max(1) as u32;
                let expanded_tier = isl_obj
                    .get("expanded_tier")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(u64::from(core_tier))
                    .max(u64::from(core_tier)) as u32;
                let starwright_stage = isl_obj
                    .get("starwright_stage")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1) as u32;
                let starwright_done = isl_obj
                    .get("starwright_done")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                let star_forge_deliveries = isl_obj
                    .get("star_forge_deliveries")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                let power = isl_obj.get("power").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let allow_visitors = isl_obj
                    .get("allow_visitors")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let block_count = isl_obj
                    .get("block_count")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;

                // Safety pin BEFORE manual overwrite so even a manual vault restore is 100% reversible
                if manual {
                    let _ = self.flush_all_active_islands(host);
                    let _ = StaffRuntime::snapshot_island_to_history(
                        shared_history(),
                        db,
                        &home_row.island_id,
                        Some("pin_pre_rollback"),
                        &format!("Auto pré-restauration Coffre par {actor}"),
                    );
                }

                // Evacuate & schedule wipe-only unload if the island is currently loaded in a slot
                {
                    let mut rt = self.runtime.lock().unwrap();
                    if let Some((slot, _was_loading)) = rt.slots.mark_force_unloading(&home_row.island_id) {
                        for job in rt.load_jobs.iter_mut().filter(|j| j.island_id == home_row.island_id) {
                            job.release_tickets(host);
                        }
                        rt.load_jobs.retain(|j| j.island_id != home_row.island_id);
                        for p in host.players().server_players() {
                            if player_dim_id(&*host, p) == DIM_ISLANDS
                                && let Some(pos) = EntityRef::from(p).position(&*host)
                            {
                                let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                                if slot.contains_xz(bp) {
                                    let _ = EntityRef::from(p).teleport_to_level(
                                        host,
                                        DIM_HUB,
                                        HOME_POS,
                                        Some([180.0, 8.0]),
                                    );
                                }
                            }
                        }
                        if !rt.unload_jobs.iter().any(|u| u.island_id == home_row.island_id) {
                            rt.unload_jobs.push(IslandUnloadJob::new_wipe_only(
                                home_row.island_id.clone(),
                                slot,
                            ));
                            self.ensure_overworld_ticking(host, &mut rt);
                        }
                    }
                    rt.island_progress.remove(&home_row.island_id);
                }

                let logic: super::IslandLogicSnapshot =
                    serde_json::from_str(state_json).unwrap_or_default();
                let mut q_ids: Vec<String> = logic.progress.quest_completed.iter().cloned().collect();
                q_ids.sort();
                let quests_json = serde_json::to_string(&q_ids).unwrap_or_else(|_| "[]".into());

                db.overwrite_island_from_vault(
                    &home_row.island_id,
                    island_name,
                    allow_visitors,
                    &voxel_bytes,
                    block_count,
                    state_json,
                    core_tier,
                    starwright_stage,
                    starwright_done,
                    star_forge_deliveries,
                    power,
                    expanded_tier,
                    &quests_json,
                )?;
                let _ = db.clear_last_locations_for_island(&home_row.island_id);

                // Restore saved achievements & player_prefs
                if let Some(arr) = isl_obj.get("achievements").and_then(|v| v.as_array()) {
                    let mut rt = self.runtime.lock().unwrap();
                    let entry = rt.player_achievements.entry(player_uuid).or_default();
                    for item in arr {
                        if let Some(aid) = item.as_str()
                            && !aid.trim().is_empty()
                        {
                            let _ = db.grant_player_achievement(&uuid_dashed, aid);
                            entry.insert(aid.to_owned());
                        }
                    }
                }
                if let Some(prefs_val) = isl_obj.get("prefs")
                    && let Ok(pr) = serde_json::from_value::<crate::world_db::PlayerPrefsRow>(prefs_val.clone())
                {
                    let _ = db.update_player_prefs(
                        &uuid_dashed,
                        &pname,
                        crate::world_db::PlayerPrefsPatch {
                            tutorial_dismissed: Some(pr.tutorial_dismissed),
                            quest_guide_disabled: Some(pr.quest_guide_disabled),
                            welcomed: Some(true),
                            pvp_opt_in: Some(pr.pvp_opt_in),
                            auto_step: Some(pr.auto_step),
                            dynamic_render_distance: Some(pr.dynamic_render_distance),
                            wilds_minimap_mode: Some(pr.wilds_minimap_mode.min(2)),
                        },
                    );
                }

                island_restored = true;
                restored_island_id = Some(home_row.island_id);
            }
        }

        let mut inventory_restored_slots = 0usize;
        if restore_inventory
            && let Some(inv_obj) = bundle.get("inventory").and_then(|v| v.as_object())
            && let Some(raw_slots) = inv_obj.get("slots")
            && let Ok(slots) = serde_json::from_value::<Vec<crate::world_db::SavedStaffSlot>>(raw_slots.clone())
        {
            if db.has_staff_state(&uuid_dashed) {
                // Admin is in /staff or Admin Lab: update survival backup cleanly without touching Lab inventory!
                if db.update_staff_state_slots(&uuid_dashed, &slots).unwrap_or(false) {
                    inventory_restored_slots = slots.len();
                }
            } else if let Some(p) = player_opt {
                let can_restore_inv = manual || island_was_pristine;
                if can_restore_inv {
                    clear_player_inventory(host, p);
                    for s in &slots {
                        if let Some(mut st) = crate::make_stack(&*host, &s.item_id, s.count.clamp(1, 64)) {
                            if s.damage > 0 {
                                st.set_damage(s.damage);
                            }
                            let _ = p.set_inventory_slot(host, s.slot, Some(st));
                            inventory_restored_slots += 1;
                        }
                    }
                }
            }
        }

        let _ = db.set_meta(&meta_key, &unix_now().to_string());

        if let Some(p) = player_opt
            && (island_restored || inventory_restored_slots > 0)
        {
            let msg = match (island_restored, inventory_restored_slots > 0) {
                (true, true) => format!(
                    "[Coffre Anti-Reset] Île et inventaire survie ({inventory_restored_slots} slots) restaurés ! Tapez /home pour retrouver votre île."
                ),
                (true, false) => {
                    "[Coffre Anti-Reset] Votre île sauvegardée a été restaurée ! Tapez /home pour y accéder."
                        .to_owned()
                }
                (false, true) => format!(
                    "[Coffre Anti-Reset] Inventaire survie restauré ({inventory_restored_slots} slots)."
                ),
                _ => String::new(),
            };
            if !msg.is_empty() {
                let _ = p.tell(host, Text::literal(msg.clone()));
                let mut rt = self.runtime.lock().unwrap();
                set_toast(&mut rt, player_uuid, msg);
                push_hud_sync(host, level, &mut rt, p);
            }
        }

        relay_ingame_audit(
            player_uuid,
            actor,
            StaffRole::Admin,
            "config",
            "warn",
            "ADMIN_VAULT_WORLD_RESTORED",
            Some(player_uuid),
            Some(&pname),
            if manual {
                "Restauration manuelle Coffre Anti-Reset"
            } else {
                "Auto-restauration post-reset Coffre Anti-Reset"
            },
            serde_json::json!({
                "preset_id": marker_id,
                "manual": manual,
                "island_restored": island_restored,
                "island_id": restored_island_id,
                "inventory_restored_slots": inventory_restored_slots,
            }),
        );

        Ok(serde_json::json!({
            "ok": true,
            "island_restored": island_restored,
            "island_id": restored_island_id,
            "inventory_restored_slots": inventory_restored_slots,
        }))
    }

    /// Drains internal RPC staff/moderation/island actions every server tick (`< 50ms` latency).
    pub(crate) fn drain_staff_rpc_actions(&self, host: &mut dyn ServerHost, level: LevelRef) {
        // Drain async Admin Vault bridge responses first so in-game `Moi` tab & post-reset restores apply live.
        for ev in shared_gateway_bridge().drain_vault_events() {
            match ev {
                GatewayVaultEvent::SummaryUpdated {
                    player_uuid,
                    summary,
                    toast,
                } => {
                    self.staff.set_admin_vault_summary(player_uuid, summary);
                    if let Some(p) = host.player(player_uuid) {
                        let mut rt = self.runtime.lock().unwrap();
                        if let Some(msg) = toast {
                            set_toast(&mut rt, player_uuid, msg);
                        }
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
                GatewayVaultEvent::WorldBundleReady {
                    player_uuid,
                    preset_id,
                    bundle,
                    restore_island,
                    restore_inventory,
                    manual,
                } => {
                    let actor = host
                        .player(player_uuid)
                        .and_then(|p| p.name(&*host))
                        .unwrap_or_else(|| "Admin".into());
                    if let Err(e) = self.apply_admin_vault_world_on_tick(
                        host,
                        level,
                        player_uuid,
                        &preset_id,
                        &bundle,
                        restore_island,
                        restore_inventory,
                        manual,
                        &actor,
                    ) && let Some(p) = host.player(player_uuid)
                    {
                        let mut rt = self.runtime.lock().unwrap();
                        set_toast(&mut rt, player_uuid, format!("Coffre Anti-Reset : {e}"));
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
                GatewayVaultEvent::ErrorToast {
                    player_uuid,
                    message,
                } => {
                    if let Some(p) = host.player(player_uuid) {
                        let mut rt = self.runtime.lock().unwrap();
                        set_toast(&mut rt, player_uuid, message);
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
            }
        }

        let actions: Vec<StaffRpcAction> = {
            let Ok(mut g) = self.staff.inner.lock() else {
                return;
            };
            g.pending_rpc_actions.drain(..).collect()
        };
        if actions.is_empty() {
            return;
        }
        for act in actions {
            match act {
                StaffRpcAction::SyncPlayerRole { player_uuid, role, .. } => {
                    if let Some(p) = host.player(player_uuid) {
                        if !role.is_staff()
                            && self.staff.is_in_staff_mode(player_uuid)
                            && let Some(db) = shared_world_db()
                        {
                            let _ = self.staff.exit_staff_mode(host, db, p, true);
                        }
                        let _ = host.player_resend_command_tree(p);
                        let _ = p.tell(
                            host,
                            Text::literal(format!(
                                "[Minefactory] Votre rôle Staff a été mis à jour : {}.",
                                role.as_str()
                            )),
                        );
                        let mut rt = self.runtime.lock().unwrap();
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
                StaffRpcAction::SyncPlayerBilling {
                    player_uuid,
                    is_founder: _,
                    badge_visible,
                    notify_unlock,
                } => {
                    if let Some(p) = host.player(player_uuid) {
                        if let Some(uname) = p.name(&*host) {
                            chat_text::set_founder_badge_for_name(&uname, badge_visible);
                        }
                        if notify_unlock {
                            let is_fr = self
                                .runtime
                                .lock()
                                .ok()
                                .and_then(|rt| rt.player_is_french.get(&player_uuid).copied())
                                .unwrap_or(true);
                            let _ = p.tell(host, chat_text::founder_unlock_card(is_fr));
                        }
                    }
                }
                StaffRpcAction::EnforceSanction {
                    player_uuid,
                    kind,
                    reason,
                    expires_at,
                } => {
                    if let Some(p) = host.player(player_uuid) {
                        match kind.as_str() {
                            "kick" | "ban_temp" | "ban_perm" | "ban_account" | "ban_ip" => {
                                let exp = expires_at
                                    .as_deref()
                                    .map(|e| format!(" (fin : {e})"))
                                    .unwrap_or_default();
                                let msg = format!(
                                    "Sanction Minefactory ({kind}){exp} — Motif : {}",
                                    if reason.is_empty() { "Décision de modération" } else { &reason }
                                );
                                let _ = p.disconnect(host, Text::literal(msg));
                            }
                            "mute" => {
                                let _ = p.tell(
                                    host,
                                    Text::literal(format!("[Modération] Vous avez été rendu muet dans le chat. Motif : {reason}")),
                                );
                            }
                            "warn" => {
                                let _ = p.tell(
                                    host,
                                    Text::literal(format!("[Modération · Avertissement] {reason}")),
                                );
                            }
                            "ban_economy" | "eco_freeze" => {
                                let _ = p.tell(
                                    host,
                                    Text::literal(format!("[Modération] Vos échanges économiques sont suspendus. Motif : {reason}")),
                                );
                            }
                            "eco_unfreeze" => {
                                let _ = p.tell(
                                    host,
                                    Text::literal("[Modération] Le gel économique de votre compte a été levé."),
                                );
                            }
                            "revoke" => {
                                let _ = p.tell(
                                    host,
                                    Text::literal("[Modération] Votre sanction a été levée."),
                                );
                            }
                            _ => {}
                        }
                    }
                }
                StaffRpcAction::IslandSnapshot {
                    island_id,
                    actor,
                    reason,
                } => {
                    let _ = self.flush_all_active_islands(host);
                    if let Some(db) = shared_world_db() {
                        let _ = StaffRuntime::snapshot_island_to_history(
                            shared_history(),
                            db,
                            &island_id,
                            Some("pin_manual"),
                            &format!("{actor}: {reason}"),
                        );
                    }
                }
                StaffRpcAction::IslandRollback {
                    island_id,
                    snapshot_id,
                    actor,
                    reason,
                } => {
                    if let Err(e) = self.execute_island_rollback(host, level, &island_id, snapshot_id, &actor, &reason) {
                        log::error!("baf2_engine: RPC rollback failed for {island_id} #{snapshot_id}: {e}");
                    }
                }
                StaffRpcAction::IslandQuarantine {
                    island_id,
                    quarantine,
                    reason,
                    ..
                } => {
                    if quarantine {
                        let rt = self.runtime.lock().unwrap();
                        if let Some(slot) = rt.slots.slot_for_island(&island_id) {
                            for p in host.players().server_players() {
                                let hp = p.permission_level(&*host).unwrap_or(0);
                                if self.staff.effective_role(p.uuid(), hp).is_admin() {
                                    continue;
                                }
                                if player_dim_id(&*host, p) == DIM_ISLANDS
                                    && let Some(pos) = EntityRef::from(p).position(&*host)
                                {
                                    let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                                    if slot.contains_xz(bp) {
                                        let _ = EntityRef::from(p).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                                        let _ = p.tell(
                                            host,
                                            Text::literal(format!("[Minefactory] Cette île a été placée en quarantaine administrative ({reason}).")),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                StaffRpcAction::IslandUnload { island_id, .. } => {
                    let mut rt = self.runtime.lock().unwrap();
                    if let Some((slot, was_loading)) = rt.slots.mark_force_unloading(&island_id) {
                        for job in rt.load_jobs.iter_mut().filter(|j| j.island_id == island_id) {
                            job.release_tickets(host);
                        }
                        rt.load_jobs.retain(|j| j.island_id != island_id);
                        for p in host.players().server_players() {
                            if player_dim_id(&*host, p) == DIM_ISLANDS
                                && let Some(pos) = EntityRef::from(p).position(&*host)
                            {
                                let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
                                if slot.contains_xz(bp) {
                                    let _ = EntityRef::from(p).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                                    let _ = p.tell(
                                        host,
                                        Text::literal("[Minefactory] Île déchargée par l'administration — retour au Hub."),
                                    );
                                }
                            }
                        }
                        if !rt.unload_jobs.iter().any(|u| u.island_id == island_id) {
                            if was_loading {
                                rt.unload_jobs.push(IslandUnloadJob::new_wipe_only(island_id, slot));
                            } else {
                                rt.unload_jobs.push(IslandUnloadJob::new(island_id, slot));
                            }
                            self.ensure_overworld_ticking(host, &mut rt);
                        }
                    }
                }
                StaffRpcAction::IslandCloneToLab { island_id, actor, .. } => {
                    if let Some(db) = shared_world_db() {
                        match self.admin_lab.queue_or_clone_island(host, db, shared_history(), &island_id, None, &actor) {
                            Ok(status) => {
                                log::info!("baf2_engine: RPC Admin Lab clone for '{island_id}' by {actor}: {status}");
                            }
                            Err(e) => {
                                log::warn!("baf2_engine: RPC clone '{island_id}' into Admin Lab failed: {e}");
                            }
                        }
                    }
                }
                StaffRpcAction::SnapshotPromoPosition { player_uuid } => {
                    self.staff.capture_promo_position(&*host, player_uuid);
                }
                StaffRpcAction::DisconnectForMerge { player_uuid } => {
                    if let Some(p) = host.player(player_uuid) {
                        // P0-15 + P0-13 + P0-03: Return any mouse-cursor `carried` stack first,
                        // checkpoint the live profile inventory to `player_island_inventories`
                        // (so `AdoptAsNewSlot` preserves 100% of carried items!), AND flush active
                        // Guest island state to SQLite BEFORE disconnecting!
                        host.close_menu(player_uuid);
                        let mut totals: std::collections::BTreeMap<String, u32> =
                            std::collections::BTreeMap::new();
                        for (_, st) in p.inventory_slots(&*host).unwrap_or_default() {
                            if st.count() > 0 {
                                let id = st.item().id(&*host);
                                *totals.entry(id).or_insert(0) += st.count();
                            }
                        }
                        let captured: Vec<crate::world_db::RecoveryItem> = totals
                            .into_iter()
                            .map(|(item_id, count)| crate::world_db::RecoveryItem { item_id, count })
                            .collect();
                        if let Ok(mut g) = self.staff.inner.lock() {
                            g.flushed_guest_inventories.insert(player_uuid, captured);
                        }
                        let guest_island_slot = {
                            let mut rt = self.runtime.lock().unwrap();
                            let _ = self.checkpoint_player_profile_inventory(&*host, &rt, p);
                            crate::wilds_runtime::save_wilds_harvest(&mut rt);
                            rt.player_home_island.get(&player_uuid).cloned().and_then(|isl_id| {
                                rt.slots.slot_for_island(&isl_id).map(|slot| (isl_id, slot))
                            })
                        };
                        if let (Some((isl_id, slot)), Some(db)) = (guest_island_slot, shared_world_db()) {
                            let mut blob_opt: Option<Vec<u8>> = None;
                            let mut block_count: u32 = 0;
                            if let Some(overworld) = host.level(DIM_ISLANDS) {
                                let cap = crate::island_store::capture_slot_snapshot_full(
                                    &*host, overworld, slot,
                                );
                                block_count = cap.snapshot.block_count();
                                if cap.missing_chunks == 0 && block_count > 0 {
                                    blob_opt = crate::island_store::encode_voxel_snapshot_gzip(
                                        &cap.snapshot,
                                    )
                                    .ok();
                                }
                            }
                            let mut rt = self.runtime.lock().unwrap();
                            let logic_snap =
                                super::extract_slot_logic_snapshot(host, &mut rt, &isl_id, slot, false);
                            if let Ok(state_json) = serde_json::to_string(&logic_snap) {
                                let has_data = block_count > 0
                                    || logic_snap.progress.core_tier > 1
                                    || logic_snap.progress.star_forge_deliveries > 0
                                    || !logic_snap.silos.is_empty()
                                    || !logic_snap.machine_slots.is_empty();
                                let _ = db.save_island_snapshot_atomic(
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
                                );
                            }
                        }
                        let _ = p.disconnect(
                            host,
                            Text::literal("Synchronisation de votre compte Minefactory..."),
                        );
                    }
                }
                StaffRpcAction::MergeWildsBooks {
                    guest_uuid,
                    target_uuid,
                    island_ids,
                } => {
                    let mut rt = self.runtime.lock().unwrap();
                    rt.wilds_harvest.merge_player(guest_uuid, target_uuid);
                    rt.wilds_chests.merge_player(guest_uuid, target_uuid);
                    rt.wilds_expedition.merge_player(guest_uuid, target_uuid);
                    for isl in &island_ids {
                        let g_key = crate::islands_hub::wilds_profile_key(guest_uuid, Some(isl.as_str()));
                        let t_key = crate::islands_hub::wilds_profile_key(target_uuid, Some(isl.as_str()));
                        rt.wilds_harvest.merge_player(g_key, t_key);
                        rt.wilds_chests.merge_player(g_key, t_key);
                        rt.wilds_expedition.merge_player(g_key, t_key);
                    }
                    crate::wilds_runtime::save_wilds_harvest(&mut rt);
                }
                StaffRpcAction::DisconnectForErase { player_uuid } => {
                    if let Some(p) = host.player(player_uuid) {
                        host.close_menu(player_uuid);
                        {
                            let mut rt = self.runtime.lock().unwrap();
                            rt.open_modals.remove(&player_uuid);
                            rt.open_machine_pos.remove(&player_uuid);
                            let uuid_str = format_uuid_dashed(player_uuid);
                            let _ = Self::detach_member_from_slots(host, &mut rt, &uuid_str);
                            rt.player_home_island.remove(&player_uuid);
                        }
                        let _ = p.disconnect(
                            host,
                            Text::literal("Votre compte Minefactory a été supprimé (RGPD)."),
                        );
                    }
                }
                StaffRpcAction::BroadcastAlertBanner {
                    id,
                    title,
                    body,
                    urgent,
                    duration_secs,
                    countdown_secs,
                } => {
                    let now = unix_now();
                    let countdown_target_unix = countdown_secs.map(|c| now + c as i64);
                    let expires_at_unix = now + (duration_secs as i64).max(countdown_secs.unwrap_or(0) as i64);
                    self.staff.set_active_alert_banner(ActiveAlertBanner {
                        id,
                        title: title.clone(),
                        body: body.clone(),
                        urgent,
                        expires_at_unix,
                        countdown_target_unix,
                    });
                    let card = chat_text::alert_card(&title, &body, urgent, countdown_secs.map(u64::from));
                    let players = host.players().server_players();
                    let pitch = if urgent { 1.35 } else { 0.95 };
                    let mut rt = self.runtime.lock().unwrap();
                    for p in players {
                        let _ = p.tell(host, card.clone());
                        let _ = p.play_sound(
                            host,
                            "minecraft:block.note_block.bell",
                            SoundSource::Players,
                            0.95,
                            pitch,
                        );
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
                StaffRpcAction::ClearAlertBanner => {
                    self.staff.clear_active_alert_banner();
                    let players = host.players().server_players();
                    let mut rt = self.runtime.lock().unwrap();
                    for p in players {
                        push_hud_sync(host, level, &mut rt, p);
                    }
                }
                StaffRpcAction::ResetIsland {
                    island_id,
                    actor,
                    reason,
                    reply,
                } => {
                    let res = self.execute_island_reset_to_starter(host, level, &island_id, &actor, &reason);
                    complete_rpc_sync_reply(&reply, res);
                }
                StaffRpcAction::ResetWilds {
                    actor,
                    reason,
                    alert_title,
                    alert_body,
                    reply,
                } => {
                    let now = unix_now();
                    self.staff.set_active_alert_banner(ActiveAlertBanner {
                        id: format!("wilds-reset-{now}"),
                        title: alert_title.clone(),
                        body: alert_body.clone(),
                        urgent: true,
                        expires_at_unix: now + 10,
                        countdown_target_unix: None,
                    });
                    let players = host.players().server_players();
                    let ok = {
                        let mut rt = self.runtime.lock().unwrap();
                        let tick = rt.tick;
                        let triggered = shared_world_db().is_some_and(|db| {
                            rt.wilds.as_mut().is_some_and(|w| w.trigger_reset(host, db, tick))
                        });
                        for p in players {
                            let card = chat_text::alert_card(&alert_title, &alert_body, true, None);
                            let _ = p.tell(host, card);
                            let _ = p.play_sound(
                                host,
                                "minecraft:block.note_block.bell",
                                SoundSource::Players,
                                0.9,
                                1.25,
                            );
                            push_hud_sync(host, level, &mut rt, p);
                        }
                        triggered
                    };
                    log::info!(
                        target: "minefactory_admin",
                        "{}",
                        serde_json::json!({
                            "stream": "admin_audit",
                            "action": "wilds.reset",
                            "actor": actor,
                            "reason": reason,
                            "triggered": ok,
                            "ts": now,
                        })
                    );
                    complete_rpc_sync_reply(
                        &reply,
                        Ok(serde_json::json!({ "ok": true, "triggered": ok })),
                    );
                }
                StaffRpcAction::ResetWorldFull {
                    actor,
                    reason,
                    disconnect_msg,
                    offline_notice,
                    reply,
                } => {
                    let res = self.execute_world_reset_live(
                        host,
                        &actor,
                        &reason,
                        &disconnect_msg,
                        offline_notice,
                    );
                    complete_rpc_sync_reply(&reply, res);
                }
                StaffRpcAction::RestoreWorldFromPath {
                    staged_sqlite_path,
                    actor,
                    reason,
                    disconnect_msg,
                    offline_notice,
                    reply,
                } => {
                    let res = self.execute_world_restore_live(
                        host,
                        &staged_sqlite_path,
                        &actor,
                        &reason,
                        &disconnect_msg,
                        offline_notice,
                    );
                    complete_rpc_sync_reply(&reply, res);
                }
                StaffRpcAction::FreezePlayer {
                    player_uuid,
                    freeze,
                    actor,
                    reason,
                } => {
                    if let Some(tp) = host.player(player_uuid) {
                        self.staff.set_player_frozen(host, tp, freeze, &actor, &reason);
                        let mut rt = self.runtime.lock().unwrap();
                        push_hud_sync(host, level, &mut rt, tp);
                    }
                }
                StaffRpcAction::UnstuckPlayer { player_uuid, actor } => {
                    if let Some(tp) = host.player(player_uuid) {
                        let _ = EntityRef::from(tp).teleport_to_level(host, DIM_HUB, HOME_POS, Some([180.0, 8.0]));
                        let _ = tp.set_velocity(host, [0.0, 0.0, 0.0]);
                        let _ = tp.tell(host, Text::literal(format!("[Staff] Vous avez été débloqué au Hub par {actor}.")));
                        let mut rt = self.runtime.lock().unwrap();
                        rt.extraction_channels.remove(&player_uuid);
                        set_toast(&mut rt, player_uuid, "Débloqué au Hub par le Staff.");
                        push_hud_sync(host, level, &mut rt, tp);
                    }
                }
                StaffRpcAction::LabControl {
                    action,
                    slot_index,
                    target_uuid,
                    actor: _,
                } => match action.as_str() {
                    "close" => {
                        if let Some(db) = shared_world_db() {
                            let _ = self.admin_lab.close_lab_now(host, db, &self.staff);
                        }
                    }
                    "reset-slot" => {
                        if let Some(idx) = slot_index {
                            let _ = self.admin_lab.reset_clone_slot(host, idx);
                        }
                    }
                    "evict-guest" => {
                        if let (Some(db), Some(gid)) = (shared_world_db(), target_uuid) {
                            let _ = self.admin_lab.evict_guest_by_uuid(host, db, &self.staff, gid);
                        }
                    }
                    "sim-pause" => {
                        let _ = self.admin_lab.handle_sim_control(&self.staff, "pause");
                    }
                    "sim-resume" => {
                        let _ = self.admin_lab.handle_sim_control(&self.staff, "resume");
                    }
                    _ => {}
                },
                StaffRpcAction::IslandProgression {
                    island_id,
                    op,
                    value,
                    target_uuid,
                    actor: _,
                    reason: _,
                } => {
                    let mut rt = self.runtime.lock().unwrap();
                    match op.as_str() {
                        "set_core_tier" => {
                            if let Ok(raw_t) = value.trim().parse::<u32>() {
                                let target_t = raw_t.clamp(1, MAX_CORE_TIER);
                                let prog = rt.island_progress.entry(island_id.clone()).or_default();
                                let cur_exp = prog.expanded_tier.max(1);
                                prog.core_tier = target_t;
                                prog.expanded_tier = target_t;
                                rt.dirty = true;
                                if let Some(slot) = rt.slots.slot_for_island(&island_id) {
                                    crate::evolve_homestead_core_with_relocation(
                                        host,
                                        level,
                                        &mut rt,
                                        slot.anchor(),
                                        target_t,
                                    );
                                    let from_r = island_radius_for_tier(cur_exp);
                                    let to_r = island_radius_for_tier(target_t);
                                    if to_r > from_r {
                                        rt.expansion_jobs.push(crate::world_gen::create_expansion_job(
                                            island_id.clone(),
                                            slot,
                                            from_r,
                                            to_r,
                                            cur_exp,
                                            target_t,
                                        ));
                                    }
                                }
                            }
                        }
                        "grant_quest" => {
                            let qid = value.trim();
                            if MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter()).any(|q| q.id == qid) {
                                let prog = rt.island_progress.entry(island_id.clone()).or_default();
                                prog.quest_completed.insert(qid.to_owned());
                                rt.dirty = true;
                            }
                        }
                        "unlock_achievement" => {
                            let aid = value.trim();
                            if achievement_def(aid).is_some()
                                && let Some(tu) = target_uuid
                            {
                                let t_uuid = format_uuid_dashed(tu);
                                if let Some(db) = shared_world_db() {
                                    let _ = db.grant_player_achievement(&t_uuid, aid);
                                }
                                rt.player_achievements.entry(tu).or_default().insert(aid.to_owned());
                                if let Some(tp) = host.player(tu) {
                                    push_hud_sync(host, level, &mut rt, tp);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                StaffRpcAction::ExportAdminVaultWorld {
                    player_uuid,
                    include_island,
                    include_inventory,
                    reply,
                } => {
                    let res = {
                        let mut rt = self.runtime.lock().unwrap();
                        self.export_admin_vault_world_locked(
                            host,
                            level,
                            &mut rt,
                            player_uuid,
                            include_island,
                            include_inventory,
                        )
                    };
                    complete_rpc_sync_reply(&reply, res);
                }
                StaffRpcAction::ApplyAdminVaultWorld {
                    player_uuid,
                    preset_id,
                    bundle,
                    restore_island,
                    restore_inventory,
                    manual,
                    actor,
                    reply,
                } => {
                    let res = self.apply_admin_vault_world_on_tick(
                        host,
                        level,
                        player_uuid,
                        &preset_id,
                        &bundle,
                        restore_island,
                        restore_inventory,
                        manual,
                        &actor,
                    );
                    if let Some(r) = reply {
                        complete_rpc_sync_reply(&r, res);
                    }
                }
            }
        }
    }

    /// Checks whether a player is allowed to use `/give_mf` or `/set_tier` (`allow_sandbox` OR Admin inside `DIM_ADMIN_LAB`).
    pub(crate) fn can_use_sandbox_dev_cmd(&self, host: &dyn ServerHost, player: PlayerRef, perm: u8) -> bool {
        self.allow_sandbox
            || (perm >= community::ROLE_ADMIN && player_dim_id(host, player) == DIM_ADMIN_LAB)
    }
}
