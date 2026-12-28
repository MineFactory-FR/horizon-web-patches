//! Extended Internal Staff/Admin HTTP RPC Endpoints & Enriched Prometheus Metrics (`ADR-0018`, Lot D).
//!
//! Dispatched from `rpc.rs` after constant-time `X-Internal-Secret` authentication, serving:
//! - `POST /internal/staff/sync-player`
//! - `POST /internal/staff/enforce-sanction`
//! - `POST /internal/config/sync`
//! - `GET  /internal/admin/players/online`
//! - `GET  /internal/admin/islands`
//! - `GET  /internal/admin/islands/{id}/snapshots`
//! - `POST /internal/admin/islands/{id}/{snapshot,rollback,quarantine,unload,clone}`
//! - `GET  /internal/admin/player/{uuid}/inventory`
//! - `POST /internal/admin/player/{uuid}/recovery-grant`

use crate::rpc::RpcContext;
use crate::staff::{
    PersistedResetNotice, StaffRpcAction, clear_persisted_reset_notice, new_rpc_sync_reply,
    parse_rfc3339_unix, parse_uuid_u128, save_persisted_reset_notice,
};
use crate::world_db::unix_now;
use horizon_baf2_proto::StaffRole;
use serde::Deserialize;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Deserialize)]
struct SyncPlayerReq {
    player_uuid: String,
    role: String,
    #[serde(default)]
    is_guest: bool,
}

#[derive(Deserialize)]
struct SyncPlayerBillingReq {
    player_uuid: String,
    #[serde(default)]
    is_founder: bool,
    #[serde(default)]
    badge_visible: bool,
    #[serde(default)]
    notify_unlock: bool,
}

#[derive(Deserialize)]
struct EnforceSanctionReq {
    player_uuid: String,
    kind: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    expires_at: Option<String>,
}

#[derive(Deserialize)]
struct IslandActionRpcReq {
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    snapshot_id: Option<i64>,
    #[serde(default)]
    target_slot: Option<String>,
    #[serde(default)]
    quarantine: Option<bool>,
}

#[derive(Deserialize)]
struct RecoveryGrantRpcReq {
    item_id: String,
    count: u32,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct GdprErasePlayerRpcReq {
    player_uuid: String,
}

#[derive(Deserialize)]
struct ResetNoticeRpcReq {
    #[serde(default)]
    id: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    urgent: bool,
    #[serde(default)]
    duration_secs: Option<u32>,
    #[serde(default)]
    countdown_secs: Option<u32>,
    #[serde(default)]
    persist_for_offline: bool,
    #[serde(default)]
    offline_ttl_secs: Option<i64>,
    #[serde(default)]
    clear: bool,
}

#[derive(Deserialize)]
struct ResetIslandRpcReq {
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct ResetWildsRpcReq {
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    alert_title: Option<String>,
    #[serde(default)]
    alert_body: Option<String>,
}

#[derive(Deserialize)]
struct ResetWorldRpcReq {
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    disconnect_msg: Option<String>,
    #[serde(default)]
    offline_notice: Option<PersistedResetNotice>,
}

#[derive(Deserialize)]
struct RestoreWorldRpcReq {
    staged_filename: String,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    disconnect_msg: Option<String>,
    #[serde(default)]
    offline_notice: Option<PersistedResetNotice>,
}

#[derive(Deserialize)]
struct UpdateReportStatusRpcReq {
    status: String,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    resolution_note: Option<String>,
}

#[derive(Deserialize)]
struct FreezePlayerRpcReq {
    freeze: bool,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct UnstuckPlayerRpcReq {
    #[serde(default)]
    actor: String,
}

#[derive(Deserialize)]
struct LabActionRpcReq {
    #[serde(default)]
    slot_index: Option<usize>,
    #[serde(default)]
    target_uuid: Option<String>,
    #[serde(default)]
    actor: String,
}

#[derive(Deserialize)]
struct IslandProgressionRpcReq {
    op: String,
    value: String,
    #[serde(default)]
    target_uuid: Option<String>,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct VaultExportRpcReq {
    #[serde(default = "default_true_rpc")]
    include_island: bool,
    #[serde(default = "default_true_rpc")]
    include_inventory: bool,
}

fn default_true_rpc() -> bool {
    true
}

#[derive(Deserialize)]
struct VaultRestoreRpcReq {
    #[serde(default)]
    preset_id: String,
    bundle: serde_json::Value,
    #[serde(default = "default_true_rpc")]
    restore_island: bool,
    #[serde(default = "default_true_rpc")]
    restore_inventory: bool,
    #[serde(default)]
    actor: String,
}

fn wait_for_sync_reply(
    reply: &crate::staff::RpcSyncReply,
    timeout: Duration,
) -> (u16, serde_json::Value) {
    let (lock, cvar) = &**reply;
    let Ok(mut guard) = lock.lock() else {
        return (500, serde_json::json!({ "error": "rpc sync mutex poisoned" }));
    };
    let deadline = std::time::Instant::now() + timeout;
    while guard.is_none() {
        let now = std::time::Instant::now();
        if now >= deadline {
            return (
                504,
                serde_json::json!({ "error": "Timeout en attente du tick serveur de jeu" }),
            );
        }
        let rem = deadline.saturating_duration_since(now);
        let Ok((g, _)) = cvar.wait_timeout(guard, rem) else {
            return (500, serde_json::json!({ "error": "rpc sync condvar poisoned" }));
        };
        guard = g;
    }
    match guard.take() {
        Some(Ok(val)) => (200, val),
        Some(Err(e)) => (500, serde_json::json!({ "error": e })),
        None => (500, serde_json::json!({ "error": "empty rpc reply" })),
    }
}

fn is_safe_single_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn percent_decode_query_val(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(percent_decode_query_val(v));
        }
    }
    None
}

/// Attempts to handle an admin/staff internal RPC route. Returns `Some((status, json_body))` if matched.
pub fn try_handle_admin_rpc(
    ctx: &RpcContext,
    method: &str,
    path: &str,
    query: &str,
    body: &[u8],
) -> Option<(u16, serde_json::Value)> {
    // 1. POST /internal/staff/sync-player
    if method == "POST" && path == "/internal/staff/sync-player" {
        let Ok(req) = serde_json::from_slice::<SyncPlayerReq>(body) else {
            return Some((400, serde_json::json!({"error": "invalid sync-player payload"})));
        };
        let Some(uuid) = parse_uuid_u128(&req.player_uuid) else {
            return Some((400, serde_json::json!({"error": "invalid player_uuid"})));
        };
        let Some(role) = StaffRole::parse_str(&req.role) else {
            return Some((400, serde_json::json!({"error": "invalid role"})));
        };
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.roles.insert(uuid, role);
            if req.is_guest {
                g.guests.insert(uuid);
            } else {
                g.guests.remove(&uuid);
            }
            g.pending_rpc_actions.push_back(StaffRpcAction::SyncPlayerRole {
                player_uuid: uuid,
                role,
                is_guest: req.is_guest,
            });
        }
        return Some((
            200,
            serde_json::json!({ "synced": true, "role": role.as_str(), "permission_level": role.permission_level() }),
        ));
    }

    // 1b. POST /internal/billing/sync-player (`ADR-0020` live Founder cosmetic badge sync)
    if method == "POST" && path == "/internal/billing/sync-player" {
        let Ok(req) = serde_json::from_slice::<SyncPlayerBillingReq>(body) else {
            return Some((400, serde_json::json!({"error": "invalid billing sync payload"})));
        };
        let Some(uuid) = parse_uuid_u128(&req.player_uuid) else {
            return Some((400, serde_json::json!({"error": "invalid player_uuid"})));
        };
        let eff_visible = req.is_founder && req.badge_visible;
        if let Ok(mut g) = ctx.staff.inner.lock() {
            if req.is_founder {
                g.founder_entitled.insert(uuid);
                if eff_visible {
                    g.founder_badge_visible.insert(uuid);
                } else {
                    g.founder_badge_visible.remove(&uuid);
                }
            } else {
                g.founder_entitled.remove(&uuid);
                g.founder_badge_visible.remove(&uuid);
            }
            g.pending_rpc_actions.push_back(StaffRpcAction::SyncPlayerBilling {
                player_uuid: uuid,
                is_founder: req.is_founder,
                badge_visible: eff_visible,
                notify_unlock: req.notify_unlock && req.is_founder,
            });
        }
        return Some((
            200,
            serde_json::json!({
                "synced": true,
                "is_founder": req.is_founder,
                "badge_visible": eff_visible
            }),
        ));
    }

    // 2. POST /internal/staff/enforce-sanction
    if method == "POST" && path == "/internal/staff/enforce-sanction" {
        let Ok(req) = serde_json::from_slice::<EnforceSanctionReq>(body) else {
            return Some((400, serde_json::json!({"error": "invalid enforce-sanction payload"})));
        };
        let Some(uuid) = parse_uuid_u128(&req.player_uuid) else {
            return Some((400, serde_json::json!({"error": "invalid player_uuid"})));
        };
        if let Ok(mut g) = ctx.staff.inner.lock() {
            match req.kind.as_str() {
                "mute" => {
                    let until = req.expires_at.as_deref().and_then(parse_rfc3339_unix);
                    g.muted_until.insert(uuid, until);
                }
                "ban_economy" | "eco_freeze" => {
                    g.eco_frozen.insert(uuid);
                }
                "eco_unfreeze" => {
                    g.eco_frozen.remove(&uuid);
                }
                "revoke" => {
                    g.muted_until.remove(&uuid);
                    g.eco_frozen.remove(&uuid);
                }
                _ => {}
            }
            g.pending_rpc_actions.push_back(StaffRpcAction::EnforceSanction {
                player_uuid: uuid,
                kind: req.kind,
                reason: req.reason,
                expires_at: req.expires_at,
            });
        }
        return Some((200, serde_json::json!({ "enforced": true })));
    }

    // 3. POST /internal/config/sync
    if method == "POST" && path == "/internal/config/sync" {
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(body) else {
            return Some((400, serde_json::json!({"error": "invalid config json"})));
        };
        ctx.staff.apply_runtime_config_json(&val);
        return Some((200, serde_json::json!({ "synced": true })));
    }

    // 4. GET /internal/admin/players/online
    if method == "GET" && path == "/internal/admin/players/online" {
        let mut players = Vec::new();
        let online_snap: Vec<(u128, String, String)> = ctx
            .online_players
            .lock()
            .map(|m| m.iter().map(|(&u, (n, isl))| (u, n.clone(), isl.clone())).collect())
            .unwrap_or_default();
        let g = ctx.staff.inner.lock().ok();
        let now = unix_now();
        for (uid, name, island_id) in online_snap {
            let role = g
                .as_ref()
                .and_then(|s| s.roles.get(&uid).copied())
                .unwrap_or(StaffRole::Player);
            let sess = g.as_ref().and_then(|s| s.sessions.get(&uid));
            let frozen = g
                .as_ref()
                .is_some_and(|s| s.frozen_players.contains_key(&uid));
            let muted = g.as_ref().is_some_and(|s| {
                s.muted_until
                    .get(&uid)
                    .is_some_and(|opt| opt.is_none_or(|until| until > now))
            });
            players.push(serde_json::json!({
                "player_uuid": crate::format_uuid_dashed(uid),
                "display_name": name,
                "island_id": island_id,
                "role": role.as_str(),
                "staff_mode": sess.is_some_and(|s| s.staff_mode),
                "vanished": sess.is_some_and(|s| s.vanished),
                "in_admin_lab": sess.is_some_and(|s| s.in_admin_lab),
                "frozen": frozen,
                "muted": muted,
            }));
        }
        return Some((
            200,
            serde_json::json!({ "players": players, "server_supported": true }),
        ));
    }

    // 5. GET /internal/admin/islands
    if method == "GET" && path == "/internal/admin/islands" {
        let q = parse_query_param(query, "q");
        let limit = parse_query_param(query, "limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(50);
        match ctx.db.list_islands_for_admin(q.as_deref(), limit) {
            Ok(rows) => {
                let tick_map = ctx
                    .staff
                    .inner
                    .lock()
                    .map(|g| g.island_tick_ms.clone())
                    .unwrap_or_default();
                let loaded_set: std::collections::HashSet<String> = ctx
                    .online_players
                    .lock()
                    .map(|m| m.values().map(|(_, i)| i.clone()).collect())
                    .unwrap_or_default();
                let islands: Vec<serde_json::Value> = rows
                    .into_iter()
                    .map(|r| {
                        let tick_ms = tick_map.get(&r.island_id).copied();
                        let loaded = loaded_set.contains(&r.island_id);
                        serde_json::json!({
                            "island_id": r.island_id,
                            "name": r.name,
                            "owner_uuid": r.owner_uuid,
                            "owner_name": r.owner_name,
                            "core_tier": r.core_tier,
                            "power": r.power,
                            "last_active_at": r.last_active_at,
                            "quarantined": r.quarantined,
                            "quarantine_reason": r.quarantine_reason,
                            "tick_ms": tick_ms,
                            "loaded": loaded,
                        })
                    })
                    .collect();
                return Some((
                    200,
                    serde_json::json!({ "islands": islands, "server_supported": true }),
                ));
            }
            Err(e) => return Some((500, serde_json::json!({ "error": e }))),
        }
    }

    // 6. GET /internal/admin/islands/{id}/snapshots
    if method == "GET"
        && let Some(rest) = path.strip_prefix("/internal/admin/islands/")
        && let Some(island_id) = rest.strip_suffix("/snapshots")
    {
        let Some(hist) = ctx.history.as_ref() else {
            return Some((
                200,
                serde_json::json!({ "island_id": island_id, "snapshots": [], "server_supported": false }),
            ));
        };
        match hist.list_snapshots(island_id, 30) {
            Ok(snaps) => {
                return Some((
                    200,
                    serde_json::json!({
                        "island_id": island_id,
                        "snapshots": snaps,
                        "server_supported": true,
                    }),
                ));
            }
            Err(e) => return Some((500, serde_json::json!({ "error": e }))),
        }
    }

    // 7. POST /internal/admin/islands/{id}/{snapshot,rollback,quarantine,unload,clone}
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/islands/")
        && let Some((island_id, action)) = rest.rsplit_once('/')
        && matches!(action, "snapshot" | "rollback" | "quarantine" | "unload" | "clone")
    {
        let req = serde_json::from_slice::<IslandActionRpcReq>(body).unwrap_or(IslandActionRpcReq {
            actor: "staff-rpc".into(),
            reason: "Admin RPC".into(),
            snapshot_id: None,
            target_slot: None,
            quarantine: None,
        });
        let actor = if req.actor.trim().is_empty() {
            "staff-rpc".to_owned()
        } else {
            req.actor.trim().to_owned()
        };
        let reason = if req.reason.trim().is_empty() {
            "Admin RPC".to_owned()
        } else {
            req.reason.trim().to_owned()
        };
        match action {
            "quarantine" => {
                let next_q = req.quarantine.unwrap_or_else(|| {
                    ctx.staff.is_island_quarantined(island_id).is_none()
                });
                if let Err(e) = ctx.db.set_island_quarantine(island_id, next_q, &actor, &reason) {
                    return Some((500, serde_json::json!({ "error": e })));
                }
                if let Ok(mut g) = ctx.staff.inner.lock() {
                    if next_q {
                        g.quarantined_islands.insert(island_id.to_owned(), reason.clone());
                    } else {
                        g.quarantined_islands.remove(island_id);
                    }
                    g.pending_rpc_actions.push_back(StaffRpcAction::IslandQuarantine {
                        island_id: island_id.to_owned(),
                        quarantine: next_q,
                        actor,
                        reason,
                    });
                }
                return Some((
                    200,
                    serde_json::json!({ "ok": true, "island_id": island_id, "quarantined": next_q }),
                ));
            }
            "snapshot" => {
                if let Ok(mut g) = ctx.staff.inner.lock() {
                    g.pending_rpc_actions.push_back(StaffRpcAction::IslandSnapshot {
                        island_id: island_id.to_owned(),
                        actor,
                        reason,
                    });
                }
                return Some((200, serde_json::json!({ "ok": true, "queued": "snapshot" })));
            }
            "rollback" => {
                let Some(snap_id) = req.snapshot_id else {
                    return Some((400, serde_json::json!({ "error": "snapshot_id required" })));
                };
                if let Ok(mut g) = ctx.staff.inner.lock() {
                    g.pending_rpc_actions.push_back(StaffRpcAction::IslandRollback {
                        island_id: island_id.to_owned(),
                        snapshot_id: snap_id,
                        actor,
                        reason,
                    });
                }
                return Some((
                    200,
                    serde_json::json!({ "ok": true, "queued": "rollback", "snapshot_id": snap_id }),
                ));
            }
            "unload" => {
                if let Ok(mut g) = ctx.staff.inner.lock() {
                    g.pending_rpc_actions.push_back(StaffRpcAction::IslandUnload {
                        island_id: island_id.to_owned(),
                        actor,
                        reason,
                    });
                }
                return Some((200, serde_json::json!({ "ok": true, "queued": "unload" })));
            }
            "clone" => {
                if let Ok(mut g) = ctx.staff.inner.lock() {
                    g.pending_rpc_actions.push_back(StaffRpcAction::IslandCloneToLab {
                        island_id: island_id.to_owned(),
                        actor,
                        reason,
                        target_slot: req.target_slot,
                    });
                }
                return Some((200, serde_json::json!({ "ok": true, "queued": "clone" })));
            }
            _ => {}
        }
    }

    // 8. GET /internal/admin/player/{uuid}/inventory
    if method == "GET"
        && let Some(rest) = path.strip_prefix("/internal/admin/player/")
        && let Some(raw_uuid) = rest.strip_suffix("/inventory")
    {
        let Some(uid) = parse_uuid_u128(raw_uuid) else {
            return Some((400, serde_json::json!({ "error": "invalid player_uuid" })));
        };
        let items = ctx
            .staff
            .inner
            .lock()
            .ok()
            .and_then(|g| g.cached_inventories.get(&uid).cloned())
            .unwrap_or_default();
        return Some((
            200,
            serde_json::json!({ "player_uuid": raw_uuid, "items": items, "server_supported": true }),
        ));
    }

    // 9. POST /internal/admin/player/{uuid}/recovery-grant
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/player/")
        && let Some(raw_uuid) = rest.strip_suffix("/recovery-grant")
    {
        let Ok(req) = serde_json::from_slice::<RecoveryGrantRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid recovery-grant payload" })));
        };
        if req.count == 0 || req.count > 6400 || req.item_id.trim().is_empty() {
            return Some((400, serde_json::json!({ "error": "invalid item_id or count" })));
        }
        let source = format!(
            "staff_grant:{}:{}",
            req.actor.trim(),
            req.reason.trim().chars().take(64).collect::<String>()
        );
        match ctx
            .db
            .insert_recovery_item(raw_uuid, &source, req.item_id.trim(), req.count, None)
        {
            Ok(()) => {
                return Some((
                    200,
                    serde_json::json!({
                        "ok": true,
                        "player_uuid": raw_uuid,
                        "item_id": req.item_id.trim(),
                        "count": req.count,
                    }),
                ));
            }
            Err(e) => return Some((500, serde_json::json!({ "error": e }))),
        }
    }

    // 9b. POST /internal/admin/player/erase (GDPR Art. 17 complete world erasure)
    if method == "POST" && path == "/internal/admin/player/erase" {
        let Ok(req) = serde_json::from_slice::<GdprErasePlayerRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid erase payload" })));
        };
        let raw_uuid = req.player_uuid.trim();
        let Some(uid) = parse_uuid_u128(raw_uuid) else {
            return Some((400, serde_json::json!({ "error": "invalid player_uuid" })));
        };
        let was_online = ctx
            .online_players
            .lock()
            .map(|m| m.contains_key(&uid))
            .unwrap_or(false);
        if was_online {
            if let Ok(mut g) = ctx.staff.inner.lock() {
                g.pending_rpc_actions
                    .push_back(StaffRpcAction::DisconnectForErase { player_uuid: uid });
            }
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(25));
                let still_online = ctx
                    .online_players
                    .lock()
                    .map(|m| m.contains_key(&uid))
                    .unwrap_or(false);
                if !still_online {
                    std::thread::sleep(Duration::from_millis(30));
                    break;
                }
            }
        }
        match ctx.db.erase_player_gdpr(raw_uuid, Some(&ctx.world_dir)) {
            Ok(mut summary) => {
                let mut history_deleted = 0usize;
                if let Some(ref hist) = ctx.history
                    && let Some(arr) = summary.get("deleted_island_ids").and_then(|v| v.as_array())
                {
                    let ids: Vec<String> = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect();
                    if let Ok(n) = hist.delete_islands_history(&ids) {
                        history_deleted = n;
                    }
                }
                if let Some(obj) = summary.as_object_mut() {
                    obj.insert(
                        "history_snapshots_deleted".into(),
                        serde_json::json!(history_deleted),
                    );
                }
                return Some((200, summary));
            }
            Err(e) => return Some((500, serde_json::json!({ "error": e }))),
        }
    }

    // 10. GET /internal/admin/reports (merges in-game `/report` v2 into unified Back-Office queue)
    if method == "GET" && path == "/internal/admin/reports" {
        let status = parse_query_param(query, "status");
        let limit = parse_query_param(query, "limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(50);
        match ctx.db.list_in_game_reports_filtered(status.as_deref(), limit) {
            Ok(reports) => {
                return Some((
                    200,
                    serde_json::json!({ "reports": reports, "server_supported": true }),
                ));
            }
            Err(e) => return Some((500, serde_json::json!({ "error": e }))),
        }
    }

    // 10b. POST /internal/admin/reports/{id}/status (bidirectional claim/resolve/dismiss from Web /admin)
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/reports/")
        && let Some(raw_id) = rest.strip_suffix("/status")
        && let Ok(report_id) = raw_id.parse::<i64>()
    {
        let Ok(req) = serde_json::from_slice::<UpdateReportStatusRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid report status payload" })));
        };
        let actor = if req.actor.trim().is_empty() {
            "staff-web".to_owned()
        } else {
            req.actor.trim().to_owned()
        };
        match ctx.db.update_in_game_report(
            report_id,
            &req.status,
            &actor,
            req.resolution_note.as_deref(),
        ) {
            Ok(Some(rec)) => {
                ctx.staff.set_open_reports_cached(ctx.db.count_in_game_reports());
                return Some((200, serde_json::json!({ "updated": true, "report": rec })));
            }
            Ok(None) => return Some((404, serde_json::json!({ "error": "in-game report not found" }))),
            Err(e) => return Some((400, serde_json::json!({ "error": e }))),
        }
    }

    // 10c. POST /internal/admin/player/{uuid}/freeze
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/player/")
        && let Some(raw_uuid) = rest.strip_suffix("/freeze")
    {
        let Some(uid) = parse_uuid_u128(raw_uuid) else {
            return Some((400, serde_json::json!({ "error": "invalid player_uuid" })));
        };
        let Ok(req) = serde_json::from_slice::<FreezePlayerRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid freeze payload" })));
        };
        let actor = if req.actor.trim().is_empty() { "staff-web".into() } else { req.actor.trim().to_owned() };
        let reason = if req.reason.trim().is_empty() { "Vérification Staff".into() } else { req.reason.trim().to_owned() };
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::FreezePlayer {
                player_uuid: uid,
                freeze: req.freeze,
                actor,
                reason,
            });
        }
        return Some((200, serde_json::json!({ "ok": true, "freeze": req.freeze })));
    }

    // 10d. POST /internal/admin/player/{uuid}/unstuck
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/player/")
        && let Some(raw_uuid) = rest.strip_suffix("/unstuck")
    {
        let Some(uid) = parse_uuid_u128(raw_uuid) else {
            return Some((400, serde_json::json!({ "error": "invalid player_uuid" })));
        };
        let req = serde_json::from_slice::<UnstuckPlayerRpcReq>(body).unwrap_or(UnstuckPlayerRpcReq {
            actor: "staff-web".into(),
        });
        let actor = if req.actor.trim().is_empty() { "staff-web".into() } else { req.actor.trim().to_owned() };
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::UnstuckPlayer {
                player_uuid: uid,
                actor,
            });
        }
        return Some((200, serde_json::json!({ "ok": true })));
    }

    // 10e. GET /internal/admin/lab/status
    if method == "GET" && path == "/internal/admin/lab/status" {
        let online_map = ctx
            .online_players
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();
        let snap = ctx.admin_lab.status_json(&ctx.staff, &online_map, unix_now());
        return Some((200, snap));
    }

    // 10f. POST /internal/admin/lab/{close,reset-slot,evict-guest,sim-pause,sim-resume}
    if method == "POST"
        && let Some(action) = path.strip_prefix("/internal/admin/lab/")
        && matches!(action, "close" | "reset-slot" | "evict-guest" | "sim-pause" | "sim-resume")
    {
        let req = serde_json::from_slice::<LabActionRpcReq>(body).unwrap_or(LabActionRpcReq {
            slot_index: None,
            target_uuid: None,
            actor: "staff-web".into(),
        });
        let actor = if req.actor.trim().is_empty() { "staff-web".into() } else { req.actor.trim().to_owned() };
        let target_uuid = req.target_uuid.as_deref().and_then(parse_uuid_u128);
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::LabControl {
                action: action.to_owned(),
                slot_index: req.slot_index,
                target_uuid,
                actor,
            });
        }
        return Some((200, serde_json::json!({ "ok": true, "queued": action })));
    }

    // 10g. POST /internal/admin/islands/{id}/progression
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/islands/")
        && let Some(island_id) = rest.strip_suffix("/progression")
    {
        let Ok(req) = serde_json::from_slice::<IslandProgressionRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid progression payload" })));
        };
        if !matches!(req.op.as_str(), "set_core_tier" | "grant_quest" | "unlock_achievement") {
            return Some((400, serde_json::json!({ "error": "invalid progression op" })));
        }
        let actor = if req.actor.trim().is_empty() { "staff-web".into() } else { req.actor.trim().to_owned() };
        let reason = if req.reason.trim().is_empty() { "Support progression Staff".into() } else { req.reason.trim().to_owned() };
        let target_uuid = req.target_uuid.as_deref().and_then(parse_uuid_u128);
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::IslandProgression {
                island_id: island_id.to_owned(),
                op: req.op.clone(),
                value: req.value.clone(),
                target_uuid,
                actor,
                reason,
            });
        }
        return Some((200, serde_json::json!({ "ok": true, "queued": req.op })));
    }

    // 11. GET /internal/admin/world/stats (pre-flight reset/revert telemetry)
    if method == "GET" && path == "/internal/admin/world/stats" {
        let mut stats = ctx.db.world_reset_impact_stats();
        let online_players = ctx.online_players_count.load(Ordering::Relaxed);
        let active_islands = ctx.active_islands_count.load(Ordering::Relaxed);
        let history_blobs = ctx
            .history
            .as_ref()
            .map(|h| h.unique_blob_count())
            .unwrap_or(0);
        let active_alert = ctx.staff.active_alert_json(unix_now());
        if let Some(obj) = stats.as_object_mut() {
            obj.insert("online_players".into(), serde_json::json!(online_players));
            obj.insert("active_islands".into(), serde_json::json!(active_islands));
            obj.insert("history_blobs".into(), serde_json::json!(history_blobs));
            obj.insert("active_alert".into(), active_alert);
            obj.insert("server_supported".into(), serde_json::json!(true));
        }
        return Some((200, stats));
    }

    // 12. GET /internal/admin/islands/{id}/inspect (real machine/member/core breakdown from SQLite)
    if method == "GET"
        && let Some(rest) = path.strip_prefix("/internal/admin/islands/")
        && let Some(island_id) = rest.strip_suffix("/inspect")
    {
        match ctx.db.inspect_island_for_admin(island_id) {
            Ok(Some(mut detail)) => {
                let tick_ms = ctx
                    .staff
                    .inner
                    .lock()
                    .ok()
                    .and_then(|g| g.island_tick_ms.get(island_id).copied());
                let loaded = ctx
                    .online_players
                    .lock()
                    .ok()
                    .is_some_and(|m| m.values().any(|(_, isl)| isl == island_id));
                if let Some(obj) = detail.as_object_mut() {
                    obj.insert("tick_ms".into(), serde_json::json!(tick_ms));
                    obj.insert("loaded".into(), serde_json::json!(loaded));
                    obj.insert("server_supported".into(), serde_json::json!(true));
                }
                return Some((200, detail));
            }
            Ok(None) => return Some((404, serde_json::json!({ "error": "island not found" }))),
            Err(e) => return Some((500, serde_json::json!({ "error": e }))),
        }
    }

    // 13. POST /internal/admin/reset/notice (live red/amber HUD banner + optional durable offline notice)
    if method == "POST" && path == "/internal/admin/reset/notice" {
        let Ok(req) = serde_json::from_slice::<ResetNoticeRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid reset notice payload" })));
        };
        if req.clear {
            clear_persisted_reset_notice(&ctx.world_dir);
            if let Ok(mut g) = ctx.staff.inner.lock() {
                g.pending_rpc_actions.push_back(StaffRpcAction::ClearAlertBanner);
            }
            return Some((200, serde_json::json!({ "cleared": true })));
        }
        let now = unix_now();
        let notice_id = if req.id.trim().is_empty() {
            format!("notice-{now}")
        } else {
            req.id.trim().to_owned()
        };
        let title = if req.title.trim().is_empty() {
            "Alerte Minefactory".to_owned()
        } else {
            req.title.trim().to_owned()
        };
        let body_txt = req.body.trim().to_owned();
        if body_txt.is_empty() {
            return Some((400, serde_json::json!({ "error": "body required" })));
        }
        if req.persist_for_offline {
            let ttl = req.offline_ttl_secs.unwrap_or(7 * 86_400).clamp(300, 30 * 86_400);
            let persisted = PersistedResetNotice {
                id: notice_id.clone(),
                kind: if req.kind.trim().is_empty() { "notice".into() } else { req.kind.trim().to_owned() },
                title: title.clone(),
                body: body_txt.clone(),
                created_at_unix: now,
                expires_at_unix: now + ttl,
            };
            let _ = save_persisted_reset_notice(&ctx.world_dir, &persisted);
        }
        let duration_secs = req
            .duration_secs
            .or_else(|| req.countdown_secs.map(|c| c.saturating_add(4)))
            .unwrap_or(15)
            .clamp(3, 600);
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::BroadcastAlertBanner {
                id: notice_id.clone(),
                title,
                body: body_txt,
                urgent: req.urgent,
                duration_secs,
                countdown_secs: req.countdown_secs.map(|c| c.min(600)),
            });
        }
        return Some((200, serde_json::json!({ "ok": true, "notice_id": notice_id })));
    }

    // 14. POST /internal/admin/reset/island/{island_id} (level 1 reset: auto pin_pre_reset + red HUD + T1 starter)
    if method == "POST"
        && let Some(island_id) = path.strip_prefix("/internal/admin/reset/island/")
        && !island_id.is_empty()
        && !island_id.contains('/')
    {
        let req = serde_json::from_slice::<ResetIslandRpcReq>(body).unwrap_or(ResetIslandRpcReq {
            actor: "admin-rpc".into(),
            reason: "Reset île administratif".into(),
        });
        let actor = if req.actor.trim().is_empty() { "admin-rpc".into() } else { req.actor.trim().to_owned() };
        let reason = if req.reason.trim().is_empty() { "Reset île administratif".into() } else { req.reason.trim().to_owned() };
        let reply = new_rpc_sync_reply();
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::ResetIsland {
                island_id: island_id.to_owned(),
                actor,
                reason,
                reply: reply.clone(),
            });
        }
        return Some(wait_for_sync_reply(&reply, Duration::from_secs(12)));
    }

    // 15. POST /internal/admin/reset/wilds (level 2 reset: red HUD alert + clean Wilds cycle rotation)
    if method == "POST" && path == "/internal/admin/reset/wilds" {
        let req = serde_json::from_slice::<ResetWildsRpcReq>(body).unwrap_or(ResetWildsRpcReq {
            actor: "admin-rpc".into(),
            reason: "Régénération The Wilds".into(),
            alert_title: None,
            alert_body: None,
        });
        let actor = if req.actor.trim().is_empty() { "admin-rpc".into() } else { req.actor.trim().to_owned() };
        let reason = if req.reason.trim().is_empty() { "Régénération The Wilds".into() } else { req.reason.trim().to_owned() };
        let alert_title = req
            .alert_title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Régénération de The Wilds".into());
        let alert_body = req
            .alert_body
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Les biomes Wilds sont en cours de renouvellement — transit automatique en sécurité.".into());
        let reply = new_rpc_sync_reply();
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::ResetWilds {
                actor,
                reason,
                alert_title,
                alert_body,
                reply: reply.clone(),
            });
        }
        return Some(wait_for_sync_reply(&reply, Duration::from_secs(12)));
    }

    // 16. POST /internal/admin/reset/world (level 3/4 world wipe: disconnect all + wipe slots + wipe SQLite + .dat)
    if method == "POST" && path == "/internal/admin/reset/world" {
        if crate::is_lifecycle_live() {
            return Some((
                403,
                serde_json::json!({
                    "error": "Full world reset is disabled while LIFECYCLE_PHASE=live (fail-closed)."
                }),
            ));
        }
        let req = serde_json::from_slice::<ResetWorldRpcReq>(body).unwrap_or(ResetWorldRpcReq {
            actor: "admin-rpc".into(),
            reason: "Reset monde administratif".into(),
            disconnect_msg: None,
            offline_notice: None,
        });
        let actor = if req.actor.trim().is_empty() { "admin-rpc".into() } else { req.actor.trim().to_owned() };
        let reason = if req.reason.trim().is_empty() { "Reset monde administratif".into() } else { req.reason.trim().to_owned() };
        let disconnect_msg = req
            .disconnect_msg
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Reset du serveur Minefactory en cours — vous pouvez vous reconnecter dans quelques secondes.".into());
        let reply = new_rpc_sync_reply();
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::ResetWorldFull {
                actor,
                reason,
                disconnect_msg,
                offline_notice: req.offline_notice,
                reply: reply.clone(),
            });
        }
        return Some(wait_for_sync_reply(&reply, Duration::from_secs(15)));
    }

    // 17. POST /internal/admin/reset/restore-world (atomic online SQLite restore from <world_dir>/.restore-staging/<file>)
    if method == "POST" && path == "/internal/admin/reset/restore-world" {
        let Ok(req) = serde_json::from_slice::<RestoreWorldRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid restore-world payload" })));
        };
        if !is_safe_single_filename(&req.staged_filename) || !req.staged_filename.ends_with(".sqlite") {
            return Some((400, serde_json::json!({ "error": "invalid staged_filename" })));
        }
        let staged_path = ctx.world_dir.join(".restore-staging").join(&req.staged_filename);
        if !staged_path.is_file() {
            return Some((404, serde_json::json!({ "error": "staged world snapshot not found" })));
        }
        let actor = if req.actor.trim().is_empty() { "admin-rpc".into() } else { req.actor.trim().to_owned() };
        let reason = if req.reason.trim().is_empty() { "Restauration historique du monde".into() } else { req.reason.trim().to_owned() };
        let disconnect_msg = req
            .disconnect_msg
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Restauration d'une sauvegarde Minefactory en cours — reconnexion dans quelques secondes.".into());
        let reply = new_rpc_sync_reply();
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions.push_back(StaffRpcAction::RestoreWorldFromPath {
                staged_sqlite_path: staged_path,
                actor,
                reason,
                disconnect_msg,
                offline_notice: req.offline_notice,
                reply: reply.clone(),
            });
        }
        return Some(wait_for_sync_reply(&reply, Duration::from_secs(20)));
    }

    // 18. POST /internal/admin/player/{uuid}/vault-export (export Admin's home island + real survival inventory)
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/player/")
        && let Some(raw_uuid) = rest.strip_suffix("/vault-export")
    {
        let Some(player_uuid) = parse_uuid_u128(raw_uuid) else {
            return Some((400, serde_json::json!({ "error": "invalid player_uuid" })));
        };
        let req = serde_json::from_slice::<VaultExportRpcReq>(body).unwrap_or(VaultExportRpcReq {
            include_island: true,
            include_inventory: true,
        });
        let reply = new_rpc_sync_reply();
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions
                .push_back(StaffRpcAction::ExportAdminVaultWorld {
                    player_uuid,
                    include_island: req.include_island,
                    include_inventory: req.include_inventory,
                    reply: reply.clone(),
                });
        }
        return Some(wait_for_sync_reply(&reply, Duration::from_secs(10)));
    }

    // 19. POST /internal/admin/player/{uuid}/vault-restore (manual restore of saved Admin island/inventory)
    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/admin/player/")
        && let Some(raw_uuid) = rest.strip_suffix("/vault-restore")
    {
        let Some(player_uuid) = parse_uuid_u128(raw_uuid) else {
            return Some((400, serde_json::json!({ "error": "invalid player_uuid" })));
        };
        let Ok(req) = serde_json::from_slice::<VaultRestoreRpcReq>(body) else {
            return Some((400, serde_json::json!({ "error": "invalid vault-restore payload" })));
        };
        let actor = if req.actor.trim().is_empty() {
            "admin-web".to_owned()
        } else {
            req.actor.trim().to_owned()
        };
        let reply = new_rpc_sync_reply();
        if let Ok(mut g) = ctx.staff.inner.lock() {
            g.pending_rpc_actions
                .push_back(StaffRpcAction::ApplyAdminVaultWorld {
                    player_uuid,
                    preset_id: req.preset_id,
                    bundle: req.bundle,
                    restore_island: req.restore_island,
                    restore_inventory: req.restore_inventory,
                    manual: true,
                    actor,
                    reply: Some(reply.clone()),
                });
        }
        return Some(wait_for_sync_reply(&reply, Duration::from_secs(15)));
    }

    None
}

/// Appends Staff, Chat Moderation, Island Tick, Wilds Mobs, Quarantine & Admin Lab gauges to `/internal/metrics`.
pub fn render_extra_prometheus_metrics(ctx: &RpcContext) -> String {
    let (
        max_island_ms,
        quarantined,
        staff_active,
        chat_msgs,
        chat_blocked,
        lab_open,
        lab_players,
        wilds_mobs_total,
        wilds_ai_tick_ms_avg,
    ) = match ctx.staff.inner.lock() {
        Ok(g) => {
            let max_ms = g
                .island_tick_ms
                .values()
                .copied()
                .fold(0.0f32, f32::max);
            let staff_cnt = g.sessions.values().filter(|s| s.staff_mode).count();
            (
                max_ms,
                g.quarantined_islands.len(),
                staff_cnt,
                g.chat_mod.messages_total.load(Ordering::Relaxed),
                g.chat_mod.blocked_total.load(Ordering::Relaxed),
                usize::from(g.lab_open),
                g.lab_players,
                g.wilds_mobs_total,
                g.wilds_ai_tick_ms_avg,
            )
        }
        Err(_) => (0.0, 0, 0, 0, 0, 0, 0, 0, 0.0),
    };
    let in_game_reports = ctx.db.count_in_game_reports();
    let hist_blobs = ctx
        .history
        .as_ref()
        .map(|h| h.unique_blob_count())
        .unwrap_or(0);

    format!(
        "# HELP horizon_island_tick_ms_max Slowest active island tick duration in milliseconds.\n\
         # TYPE horizon_island_tick_ms_max gauge\n\
         horizon_island_tick_ms_max {max_island_ms:.3}\n\
         # HELP horizon_islands_quarantined Islands currently under administrative quarantine.\n\
         # TYPE horizon_islands_quarantined gauge\n\
         horizon_islands_quarantined {quarantined}\n\
         # HELP horizon_staff_mode_active Online staff members currently in quarantined /staff mode.\n\
         # TYPE horizon_staff_mode_active gauge\n\
         horizon_staff_mode_active {staff_active}\n\
         # HELP horizon_chat_messages_total Total public chat messages accepted by chat_mod.\n\
         # TYPE horizon_chat_messages_total counter\n\
         horizon_chat_messages_total {chat_msgs}\n\
         # HELP horizon_chat_blocked_total Total public chat messages blocked by mute/slowmode/anti-spam/links.\n\
         # TYPE horizon_chat_blocked_total counter\n\
         horizon_chat_blocked_total {chat_blocked}\n\
         # HELP horizon_ingame_reports_total Total /report submissions recorded on this shard.\n\
         # TYPE horizon_ingame_reports_total counter\n\
         horizon_ingame_reports_total {in_game_reports}\n\
         # HELP horizon_island_history_blobs Unique SHA-256 deduplicated snapshot blobs in island_history.sqlite.\n\
         # TYPE horizon_island_history_blobs gauge\n\
         horizon_island_history_blobs {hist_blobs}\n\
         # HELP horizon_admin_lab_open Whether the lazy baf2_engine:admin_lab dimension is currently loaded (1) or unloaded (0).\n\
         # TYPE horizon_admin_lab_open gauge\n\
         horizon_admin_lab_open {lab_open}\n\
         # HELP horizon_admin_lab_players Current staff/invited players inside baf2_engine:admin_lab.\n\
         # TYPE horizon_admin_lab_players gauge\n\
         horizon_admin_lab_players {lab_players}\n\
         # HELP horizon_wilds_mobs_total Active Wilds director creatures currently tracked on this shard.\n\
         # TYPE horizon_wilds_mobs_total gauge\n\
         horizon_wilds_mobs_total {wilds_mobs_total}\n\
         # HELP horizon_wilds_ai_tick_ms_avg Rolling average duration in milliseconds of the Wilds mob/events director tick.\n\
         # TYPE horizon_wilds_ai_tick_ms_avg gauge\n\
         horizon_wilds_ai_tick_ms_avg {wilds_ai_tick_ms_avg:.3}\n"
    )
}
