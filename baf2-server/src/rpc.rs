//! Internal loopback/cluster HTTP/1.1 JSON Control Plane (`BAF2_RPC_BIND`) bridging
//! `factory-gateway` <-> `horizon-baf2-server` for atomic Guest inspection, Guest -> Account merge,
//! TTL purge, leaderboard queries, and K8s `/internal/health` readiness probes (`ADR-0003`).

use crate::world_db::{GuestMergeStrategy, RecoveryItem, WorldDb};
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PHASE_STARTING_RESOURCES: u8 = 0;
pub const PHASE_LOADING_WORLDS: u8 = 1;
pub const PHASE_READY: u8 = 2;
pub const PHASE_STOPPING: u8 = 3;

pub fn phase_str(code: u8) -> &'static str {
    match code {
        PHASE_STARTING_RESOURCES => "starting_resources",
        PHASE_LOADING_WORLDS => "loading_worlds",
        PHASE_READY => "ready",
        PHASE_STOPPING => "stopping",
        _ => "starting_resources",
    }
}

const MAX_HTTP_REQ_BYTES: usize = 64 * 1024;
const MAX_CONCURRENT_RPC_WORKERS: usize = 16;

#[derive(Debug, Clone, Copy)]
pub struct TickMetricsSnapshot {
    pub ticks_total: u64,
    pub tps: f64,
    pub tick_ms_avg: f64,
    pub tick_ms_max: f64,
    pub tick_ms_last: f64,
}

struct TickWindow {
    started: Instant,
    ticks: u64,
    sum_us: u64,
    max_us: u64,
    last_tps: f64,
    last_avg_ms: f64,
    last_max_ms: f64,
}

impl Default for TickWindow {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            ticks: 0,
            sum_us: 0,
            max_us: 0,
            last_tps: 20.0,
            last_avg_ms: 0.0,
            last_max_ms: 0.0,
        }
    }
}

pub struct TickMetrics {
    ticks_total: AtomicU64,
    last_tick_us: AtomicU64,
    window: Mutex<TickWindow>,
}

impl Default for TickMetrics {
    fn default() -> Self {
        Self {
            ticks_total: AtomicU64::new(0),
            last_tick_us: AtomicU64::new(0),
            window: Mutex::new(TickWindow::default()),
        }
    }
}

impl TickMetrics {
    pub fn record_tick(&self, dur: Duration) {
        let us = dur.as_micros().min(u64::MAX as u128) as u64;
        self.ticks_total.fetch_add(1, Ordering::Relaxed);
        self.last_tick_us.store(us, Ordering::Relaxed);
        if let Ok(mut w) = self.window.lock() {
            w.ticks = w.ticks.saturating_add(1);
            w.sum_us = w.sum_us.saturating_add(us);
            if us > w.max_us {
                w.max_us = us;
            }
            let elapsed = w.started.elapsed().as_secs_f64();
            if elapsed >= 5.0 && w.ticks > 0 {
                w.last_tps = (w.ticks as f64 / elapsed).min(20.0);
                w.last_avg_ms = (w.sum_us as f64 / w.ticks as f64) / 1000.0;
                w.last_max_ms = w.max_us as f64 / 1000.0;
                w.started = Instant::now();
                w.ticks = 0;
                w.sum_us = 0;
                w.max_us = 0;
            }
        }
    }

    pub fn snapshot(&self) -> TickMetricsSnapshot {
        let ticks_total = self.ticks_total.load(Ordering::Relaxed);
        let last_tick_ms = self.last_tick_us.load(Ordering::Relaxed) as f64 / 1000.0;
        if let Ok(w) = self.window.lock() {
            let elapsed = w.started.elapsed().as_secs_f64();
            if w.ticks >= 5 && elapsed >= 0.25 {
                let tps = (w.ticks as f64 / elapsed).min(20.0);
                let avg_ms = (w.sum_us as f64 / w.ticks as f64) / 1000.0;
                let max_ms = (w.max_us as f64 / 1000.0).max(w.last_max_ms);
                return TickMetricsSnapshot {
                    ticks_total,
                    tps,
                    tick_ms_avg: avg_ms,
                    tick_ms_max: max_ms,
                    tick_ms_last: last_tick_ms,
                };
            }
            return TickMetricsSnapshot {
                ticks_total,
                tps: if ticks_total == 0 { 20.0 } else { w.last_tps },
                tick_ms_avg: w.last_avg_ms,
                tick_ms_max: w.last_max_ms.max(w.max_us as f64 / 1000.0),
                tick_ms_last: last_tick_ms,
            };
        }
        TickMetricsSnapshot {
            ticks_total,
            tps: 20.0,
            tick_ms_avg: 0.0,
            tick_ms_max: 0.0,
            tick_ms_last: last_tick_ms,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MaintenanceAnnouncement {
    pub message: String,
    pub urgent: bool,
    pub flush_now: bool,
}

#[derive(Clone)]
pub struct RpcContext {
    pub db: WorldDb,
    pub world_dir: PathBuf,
    pub rpc_secret: Option<String>,
    pub allow_sandbox: bool,
    pub started_at_unix: i64,
    pub started_at: Instant,
    pub ready: Arc<AtomicBool>,
    pub phase: Arc<AtomicU8>,
    pub boot_duration_ms: Arc<AtomicU64>,
    pub online_players: Arc<Mutex<HashMap<u128, (String, String)>>>,
    pub online_players_count: Arc<AtomicUsize>,
    pub active_islands_count: Arc<AtomicUsize>,
    pub tick_metrics: Arc<TickMetrics>,
    pub pending_announcements: Arc<Mutex<VecDeque<MaintenanceAnnouncement>>>,
    pub staff: crate::staff::StaffRuntime,
    pub admin_lab: crate::admin_lab::AdminLabRuntime,
    pub history: Option<crate::island_history::IslandHistoryDb>,
}

#[derive(Deserialize)]
struct MergeReq {
    guest_uuid: String,
    target_uuid: String,
    target_name: String,
    strategy: GuestMergeStrategy,
    #[serde(default)]
    surplus_items: Vec<RecoveryItem>,
}

#[derive(Deserialize)]
struct PurgeReq {
    guest_uuids: Vec<String>,
}

#[derive(Deserialize)]
struct RenamePlayerReq {
    player_uuid: String,
    #[serde(default)]
    old_name: Option<String>,
    new_name: String,
}

#[derive(Deserialize)]
struct MaintenanceAnnounceReq {
    message: String,
    #[serde(default)]
    urgent: bool,
    #[serde(default)]
    flush_now: bool,
}

pub fn spawn_rpc_server(bind_addr: String, ctx: RpcContext) {
    std::thread::Builder::new()
        .name("baf2-internal-rpc".into())
        .spawn(move || {
            let listener = match TcpListener::bind(&bind_addr) {
                Ok(l) => l,
                Err(err) => {
                    log::error!("baf2-rpc: failed to bind {bind_addr}: {err}");
                    return;
                }
            };
            log::info!("baf2-rpc: listening on http://{bind_addr}");
            let active_workers = Arc::new(AtomicUsize::new(0));
            for mut stream in listener.incoming().flatten() {
                let prev = active_workers.fetch_add(1, Ordering::AcqRel);
                if prev >= MAX_CONCURRENT_RPC_WORKERS {
                    active_workers.fetch_sub(1, Ordering::AcqRel);
                    send_json(
                        &mut stream,
                        503,
                        &serde_json::json!({"error": "internal rpc concurrency limit reached"}),
                    );
                    continue;
                }
                let c = ctx.clone();
                let workers = active_workers.clone();
                if std::thread::Builder::new()
                    .name("baf2-rpc-worker".into())
                    .spawn(move || {
                        struct Guard(Arc<AtomicUsize>);
                        impl Drop for Guard {
                            fn drop(&mut self) {
                                self.0.fetch_sub(1, Ordering::AcqRel);
                            }
                        }
                        let _g = Guard(workers);
                        handle_conn(stream, &c);
                    })
                    .is_err()
                {
                    active_workers.fetch_sub(1, Ordering::AcqRel);
                }
            }
        })
        .ok();
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn handle_conn(mut stream: TcpStream, ctx: &RpcContext) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut content_len: usize = 0;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > MAX_HTTP_REQ_BYTES {
                    send_json(&mut stream, 413, &serde_json::json!({"error": "payload too large"}));
                    return;
                }
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none()
                    && let Some(pos) = find_subslice(&buf, b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let hdr_str = String::from_utf8_lossy(&buf[..pos]);
                    for line in hdr_str.lines().skip(1) {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse::<usize>().unwrap_or(0);
                        }
                    }
                }
                if let Some(hend) = header_end
                    && buf.len() >= hend + content_len
                {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let Some(hend) = header_end else {
        send_json(&mut stream, 400, &serde_json::json!({"error": "bad request"}));
        return;
    };
    let head = String::from_utf8_lossy(&buf[..hend - 4]);
    let mut lines = head.lines();
    let Some(req_line) = lines.next() else {
        send_json(&mut stream, 400, &serde_json::json!({"error": "empty request"}));
        return;
    };
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut secret_header: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("x-internal-secret")
        {
            secret_header = Some(v.trim().to_owned());
        }
    }

    let body = &buf[hend..(hend + content_len).min(buf.len())];

    // `/internal/health` is always available for Docker/K8s readiness probes
    if method == "GET" && path == "/internal/health" {
        let stats = ctx.db.stats_summary().unwrap_or_default();
        let tick = ctx.tick_metrics.snapshot();
        let ready = ctx.ready.load(Ordering::Acquire);
        let phase = phase_str(ctx.phase.load(Ordering::Acquire));
        let boot_elapsed_ms = ctx.started_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let boot_done_ms = ctx.boot_duration_ms.load(Ordering::Acquire);
        let boot_duration_ms = if boot_done_ms > 0 {
            Some(boot_done_ms)
        } else {
            None
        };
        send_json(
            &mut stream,
            200,
            &serde_json::json!({
                "status": "ok",
                "ready": ready,
                "phase": phase,
                "boot_elapsed_ms": boot_elapsed_ms,
                "boot_duration_ms": boot_duration_ms,
                "db_path": ctx.db.db_path().display().to_string(),
                "started_at_unix": ctx.started_at_unix,
                "online_players": ctx.online_players_count.load(Ordering::Relaxed),
                "max_players": crate::configured_max_players(),
                "active_islands": ctx.active_islands_count.load(Ordering::Relaxed),
                "islands_total": stats.islands_total,
                "members_total": stats.members_total,
                "weekly_active_players": stats.weekly_active_players,
                "total_players_seen": stats.total_players_seen,
                "sandbox_allowed": ctx.allow_sandbox,
                "tps": (tick.tps * 100.0).round() / 100.0,
                "tick_ms_avg": (tick.tick_ms_avg * 100.0).round() / 100.0,
                "tick_ms_max": (tick.tick_ms_max * 100.0).round() / 100.0,
                "ticks_total": tick.ticks_total,
            }),
        );
        return;
    }

    // All mutating & data-inspection RPC endpoints require constant-time `X-Internal-Secret`
    // Fail-closed in production (`!ctx.allow_sandbox`) if `INTERNAL_RPC_SECRET` is missing/empty (`P0-32`)!
    match ctx.rpc_secret.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(expected) => {
            let ok = secret_header
                .as_deref()
                .is_some_and(|got| constant_time_eq(got.as_bytes(), expected.as_bytes()));
            if !ok {
                send_json(&mut stream, 401, &serde_json::json!({"error": "unauthorized internal rpc"}));
                return;
            }
        }
        None if !ctx.allow_sandbox => {
            send_json(
                &mut stream,
                503,
                &serde_json::json!({"error": "internal rpc disabled: INTERNAL_RPC_SECRET not configured"}),
            );
            return;
        }
        None => {}
    }

    if method == "GET" && path == "/internal/metrics" {
        let body = render_prometheus_metrics(ctx);
        send_text(
            &mut stream,
            200,
            "text/plain; version=0.0.4; charset=utf-8",
            &body,
        );
        return;
    }

    if method == "GET" && path == "/internal/leaderboard" {
        let limit = parse_query_param(query, "limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(20);
        match ctx.db.leaderboard(limit) {
            Ok(rows) => send_json(&mut stream, 200, &serde_json::json!({ "leaderboard": rows })),
            Err(e) => send_json(&mut stream, 500, &serde_json::json!({ "error": e })),
        }
        return;
    }

    if method == "GET" && path == "/internal/trades" {
        let limit = parse_query_param(query, "limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(25);
        let player_uuid = parse_query_param(query, "player_uuid");
        match ctx.db.list_recent_trades_filtered(player_uuid.as_deref(), limit) {
            Ok(rows) => send_json(&mut stream, 200, &serde_json::json!({ "trades": rows })),
            Err(e) => send_json(&mut stream, 500, &serde_json::json!({ "error": e })),
        }
        return;
    }

    if method == "GET"
        && let Some(rest) = path.strip_prefix("/internal/player/")
        && let Some(player_uuid) = rest.strip_suffix("/progression")
    {
        match ctx.db.player_progression(player_uuid) {
            Ok(prog) => {
                let unlocked = build_unlocked_tiers_payload(prog.core_tier, &prog.completed_quests);
                send_json(
                    &mut stream,
                    200,
                    &serde_json::json!({
                        "has_island": prog.has_island,
                        "island_name": prog.island_name,
                        "core_tier": prog.core_tier,
                        "star_forge_deliveries": prog.star_forge_deliveries,
                        "completed_quests": prog.completed_quests,
                        "unlocked_tiers": unlocked,
                    }),
                );
            }
            Err(e) => send_json(&mut stream, 500, &serde_json::json!({ "error": e })),
        }
        return;
    }

    if method == "GET"
        && let Some(rest) = path.strip_prefix("/internal/guest/")
        && let Some(guest_uuid) = rest.strip_suffix("/inspect")
    {
        let target_uuid = parse_query_param(query, "target_uuid");
        match ctx.db.inspect_guest(guest_uuid, target_uuid.as_deref()) {
            Ok(insp) => send_json(&mut stream, 200, &insp),
            Err(e) => send_json(&mut stream, 500, &serde_json::json!({ "error": e })),
        }
        return;
    }

    if method == "POST"
        && let Some(rest) = path.strip_prefix("/internal/guest/")
        && let Some(guest_uuid) = rest.strip_suffix("/flush")
    {
        let Some(uid) = crate::staff::parse_uuid_u128(guest_uuid) else {
            send_json(&mut stream, 400, &serde_json::json!({ "error": "invalid guest_uuid" }));
            return;
        };
        let was_online = ctx
            .online_players
            .lock()
            .map(|m| m.contains_key(&uid))
            .unwrap_or(false);
        if was_online {
            if let Ok(mut g) = ctx.staff.inner.lock() {
                g.pending_rpc_actions
                    .push_back(crate::staff::StaffRpcAction::DisconnectForMerge { player_uuid: uid });
            }
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(25));
                let still_online = ctx
                    .online_players
                    .lock()
                    .map(|m| m.contains_key(&uid))
                    .unwrap_or(false);
                if !still_online {
                    // Brief grace so Horizon finishes closing `<guest>.dat` synchronously on disk
                    std::thread::sleep(Duration::from_millis(30));
                    break;
                }
            }
        }
        let still_online = ctx
            .online_players
            .lock()
            .map(|m| m.contains_key(&uid))
            .unwrap_or(false);
        let surplus_items = ctx.staff.take_flushed_guest_inventory(uid);
        send_json(
            &mut stream,
            200,
            &serde_json::json!({
                "ok": true,
                "was_online": was_online,
                "flushed": !still_online,
                "surplus_items": surplus_items,
            }),
        );
        return;
    }

    if method == "POST" && path == "/internal/guest/merge" {
        let Ok(req) = serde_json::from_slice::<MergeReq>(body) else {
            send_json(&mut stream, 400, &serde_json::json!({"error": "invalid merge payload"}));
            return;
        };
        if req.strategy == GuestMergeStrategy::PromoteInPlace
            && let Some(uid) = crate::staff::parse_uuid_u128(&req.target_uuid)
        {
            ctx.staff.mark_promo_reconnect_pending(uid);
        }
        let guest_island_ids: Vec<String> = ctx
            .db
            .list_player_islands(&req.guest_uuid)
            .unwrap_or_default()
            .into_iter()
            .map(|r| r.island.island_id)
            .collect();
        match ctx.db.merge_guest_into(
            &req.guest_uuid,
            &req.target_uuid,
            &req.target_name,
            req.strategy,
            &req.surplus_items,
            Some(&ctx.world_dir),
        ) {
            Ok(outcome) => {
                if req.guest_uuid != req.target_uuid
                    && let (Some(g_uid), Some(t_uid)) = (
                        crate::staff::parse_uuid_u128(&req.guest_uuid),
                        crate::staff::parse_uuid_u128(&req.target_uuid),
                    )
                    && let Ok(mut g) = ctx.staff.inner.lock()
                {
                    let mut all_ids = guest_island_ids;
                    if let Some(ref act) = outcome.active_island_id
                        && !all_ids.contains(act)
                    {
                        all_ids.push(act.clone());
                    }
                    g.pending_rpc_actions.push_back(
                        crate::staff::StaffRpcAction::MergeWildsBooks {
                            guest_uuid: g_uid,
                            target_uuid: t_uid,
                            island_ids: all_ids,
                        },
                    );
                }
                send_json(&mut stream, 200, &outcome);
            }
            Err(e) => send_json(&mut stream, 500, &serde_json::json!({ "error": e })),
        }
        return;
    }

    if method == "POST" && path == "/internal/guests/purge" {
        let Ok(req) = serde_json::from_slice::<PurgeReq>(body) else {
            send_json(&mut stream, 400, &serde_json::json!({"error": "invalid purge payload"}));
            return;
        };
        match ctx
            .db
            .purge_empty_guests(&req.guest_uuids, Some(&ctx.world_dir))
        {
            Ok(purged) => send_json(&mut stream, 200, &serde_json::json!({ "purged": purged })),
            Err(e) => send_json(&mut stream, 500, &serde_json::json!({ "error": e })),
        }
        return;
    }

    if method == "POST" && path == "/internal/player/rename" {
        let Ok(req) = serde_json::from_slice::<RenamePlayerReq>(body) else {
            send_json(&mut stream, 400, &serde_json::json!({"error": "invalid rename payload"}));
            return;
        };
        let new_name = req.new_name.trim();
        if new_name.len() < 3 || new_name.len() > 32 {
            send_json(&mut stream, 400, &serde_json::json!({"error": "invalid new_name length"}));
            return;
        }
        match ctx
            .db
            .rename_player(&req.player_uuid, req.old_name.as_deref(), new_name)
        {
            Ok(updated) => {
                let hex_only: String = req
                    .player_uuid
                    .chars()
                    .filter(|c| c.is_ascii_hexdigit())
                    .collect();
                if hex_only.len() == 32
                    && let Ok(uuid_num) = u128::from_str_radix(&hex_only, 16)
                {
                    if let Ok(mut map) = ctx.online_players.lock()
                        && let Some(entry) = map.get_mut(&uuid_num)
                    {
                        entry.0 = new_name.to_owned();
                    }
                    ctx.staff.mark_promo_reconnect_pending(uuid_num);
                }
                send_json(
                    &mut stream,
                    200,
                    &serde_json::json!({ "updated": updated, "new_name": new_name }),
                );
            }
            Err(e) => send_json(&mut stream, 500, &serde_json::json!({ "error": e })),
        }
        return;
    }

    if method == "POST" && path == "/internal/maintenance/announce" {
        let Ok(req) = serde_json::from_slice::<MaintenanceAnnounceReq>(body) else {
            send_json(&mut stream, 400, &serde_json::json!({"error": "invalid announce payload"}));
            return;
        };
        let msg = req.message.trim();
        if msg.is_empty() || msg.chars().count() > 256 {
            send_json(&mut stream, 400, &serde_json::json!({"error": "invalid message length"}));
            return;
        }
        if let Ok(mut q) = ctx.pending_announcements.lock() {
            if q.len() >= 32 {
                q.pop_front();
            }
            q.push_back(MaintenanceAnnouncement {
                message: msg.to_owned(),
                urgent: req.urgent,
                flush_now: req.flush_now,
            });
        }
        let online_players = ctx.online_players_count.load(Ordering::Relaxed);
        send_json(
            &mut stream,
            200,
            &serde_json::json!({ "ok": true, "online_players": online_players }),
        );
        return;
    }

    if let Some((status, payload)) =
        crate::admin_rpc::try_handle_admin_rpc(ctx, method, path, query, body)
    {
        send_json(&mut stream, status, &payload);
        return;
    }

    send_json(&mut stream, 404, &serde_json::json!({"error": "not found"}));
}

fn tier_name_fr(tier: u32) -> &'static str {
    match tier {
        1 => "Palier 1 : Thermique",
        2 => "Palier 2 : Courant",
        3 => "Palier 3 : Précision",
        4 => "Palier 4 : Voltaïque",
        5 => "Palier 5 : Forge Stellaire",
        6 => "Stade 1 : Première Lueur",
        7 => "Stade 2 : Cristal",
        8 => "Stade 3 : Dorure",
        9 => "Stade 4 : Chargé",
        10 => "Stade 5 : Cœur Stellaire",
        11 => "Atomique 1 : Isotope",
        12 => "Atomique 2 : Fission",
        13 => "Atomique 3 : Critique",
        14 => "Atomique 4 : Collisionneur",
        _ => "Atomique 5 : Cœur Nova",
    }
}

fn tier_gear_perk_fr(tier: u32) -> &'static str {
    match tier {
        6 => "La Barrière absorbe 60 dégâts",
        7 => "Le Lance-Arc traverse 2 créatures",
        8 => "Le Lance-Arc inflige 45 dégâts",
        9 => "Barrière à 80 PV et recharge 2× plus vite",
        10 => "Le Lance-Arc rebondit sur une 2ᵉ créature",
        11 => "Le Lance-Arc inflige 50 dégâts",
        12 => "La Barrière absorbe 90 dégâts",
        13 => "Le Lance-Arc inflige 55 dégâts",
        14 => "La Barrière absorbe 100 dégâts",
        15 => "Recharge de Barrière accélérée (20/s)",
        _ => "",
    }
}

/// Serializes ONLY tiers `1..=max_unlocked_tier` (strict anti-spoiler boundary: locked tiers
/// above the player's achieved `core_tier` are never returned over the wire).
fn build_unlocked_tiers_payload(
    max_unlocked_tier: u32,
    completed_quests: &[String],
) -> Vec<serde_json::Value> {
    let cap = max_unlocked_tier.clamp(1, horizon_baf2_proto::MAX_CORE_TIER);
    let completed_set: std::collections::HashSet<&str> =
        completed_quests.iter().map(String::as_str).collect();
    crate::recipes::CORE_TIERS
        .iter()
        .filter(|spec| spec.tier <= cap)
        .map(|spec| {
            let diam = horizon_baf2_proto::island_diameter_for_tier(spec.tier);
            let reqs: Vec<serde_json::Value> = spec
                .requirements
                .iter()
                .map(|&(item, count)| serde_json::json!({ "item": item, "count": count }))
                .collect();
            let charge_items: Vec<serde_json::Value> = spec
                .charge_items
                .iter()
                .map(|ci| serde_json::json!({ "item": ci.item_id, "per_min": ci.per_min }))
                .collect();
            let rewards: Vec<serde_json::Value> = spec
                .reward_items
                .iter()
                .map(|&(item, count)| serde_json::json!({ "item": item, "count": count }))
                .collect();
            let deposits: Vec<&str> = spec.new_deposits.iter().map(|&(d, _)| d).collect();
            let quests: Vec<serde_json::Value> = horizon_baf2_proto::MAIN_QUESTS
                .iter()
                .chain(horizon_baf2_proto::SIDE_QUESTS.iter())
                .filter(|q| q.phase == spec.tier)
                .map(|q| {
                    let (title_fr, obj_fr) = crate::recipes::quest_fr(q.id).unwrap_or((q.title, q.objective));
                    serde_json::json!({
                        "id": q.id,
                        "is_side": q.is_side,
                        "title": q.title,
                        "title_fr": title_fr,
                        "objective": q.objective,
                        "objective_fr": obj_fr,
                        "reward_item": q.reward_item,
                        "reward_count": q.reward_count,
                        "completed": completed_set.contains(q.id),
                    })
                })
                .collect();
            serde_json::json!({
                "tier": spec.tier,
                "code": spec.code,
                "name_en": spec.name,
                "name_fr": tier_name_fr(spec.tier),
                "diameter": diam,
                "max_machines": spec.max_machines,
                "max_belts": spec.max_belts,
                "max_storage": spec.max_storage,
                "requirements": reqs,
                "charge_seconds": spec.charge_seconds,
                "charge_power_per_s": spec.charge_power_per_s,
                "charge_items": charge_items,
                "new_deposits": deposits,
                "rewards": rewards,
                "gear_perk_en": spec.gear_perk,
                "gear_perk_fr": tier_gear_perk_fr(spec.tier),
                "quests": quests,
            })
        })
        .collect()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v.to_owned());
        }
    }
    None
}

fn sqlite_files_bytes(path: &std::path::Path) -> u64 {
    let base = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let wal_path = std::path::PathBuf::from(format!("{}-wal", path.display()));
    let wal = std::fs::metadata(wal_path).map(|m| m.len()).unwrap_or(0);
    base.saturating_add(wal)
}

fn render_prometheus_metrics(ctx: &RpcContext) -> String {
    let stats = ctx.db.stats_summary().unwrap_or_default();
    let tick = ctx.tick_metrics.snapshot();
    let now = crate::world_db::unix_now();
    let uptime_secs = now.saturating_sub(ctx.started_at_unix).max(0);
    let online = ctx.online_players_count.load(Ordering::Relaxed);
    let active_islands = ctx.active_islands_count.load(Ordering::Relaxed);
    let db_bytes = sqlite_files_bytes(ctx.db.db_path());
    let server_ready = if ctx.ready.load(Ordering::Acquire) { 1 } else { 0 };
    let boot_duration_secs = ctx.boot_duration_ms.load(Ordering::Acquire) as f64 / 1000.0;

    let mut out = format!(
        "# HELP horizon_server_up Whether the Minefactory game server RPC is up.\n\
         # TYPE horizon_server_up gauge\n\
         horizon_server_up 1\n\
         # HELP horizon_server_ready Whether Hub, Wilds and game loop are ready to accept players.\n\
         # TYPE horizon_server_ready gauge\n\
         horizon_server_ready {server_ready}\n\
         # HELP horizon_server_boot_duration_seconds Measured seconds from RPC startup until ready.\n\
         # TYPE horizon_server_boot_duration_seconds gauge\n\
         horizon_server_boot_duration_seconds {boot_duration_secs:.3}\n\
         # HELP horizon_server_uptime_seconds Game server process uptime in seconds.\n\
         # TYPE horizon_server_uptime_seconds gauge\n\
         horizon_server_uptime_seconds {uptime_secs}\n\
         # HELP horizon_server_tps Effective server ticks per second (capped at 20.0).\n\
         # TYPE horizon_server_tps gauge\n\
         horizon_server_tps {:.2}\n\
         # HELP horizon_server_tick_duration_ms_avg Rolling average server tick duration in milliseconds.\n\
         # TYPE horizon_server_tick_duration_ms_avg gauge\n\
         horizon_server_tick_duration_ms_avg {:.3}\n\
         # HELP horizon_server_tick_duration_ms_max Rolling maximum server tick duration in milliseconds.\n\
         # TYPE horizon_server_tick_duration_ms_max gauge\n\
         horizon_server_tick_duration_ms_max {:.3}\n\
         # HELP horizon_server_tick_duration_ms_last Last observed server tick duration in milliseconds.\n\
         # TYPE horizon_server_tick_duration_ms_last gauge\n\
         horizon_server_tick_duration_ms_last {:.3}\n\
         # HELP horizon_server_ticks_total Total server ticks processed since startup.\n\
         # TYPE horizon_server_ticks_total counter\n\
         horizon_server_ticks_total {}\n\
         # HELP horizon_players_online Currently connected multiplayer players.\n\
         # TYPE horizon_players_online gauge\n\
         horizon_players_online {online}\n\
         # HELP horizon_islands_active Currently loaded/active dynamic islands.\n\
         # TYPE horizon_islands_active gauge\n\
         horizon_islands_active {active_islands}\n\
         # HELP horizon_islands_total Total persisted islands in baf2-world.sqlite.\n\
         # TYPE horizon_islands_total gauge\n\
         horizon_islands_total {}\n\
         # HELP horizon_members_total Total persisted island memberships.\n\
         # TYPE horizon_members_total gauge\n\
         horizon_members_total {}\n\
         # HELP horizon_players_weekly_active Unique players active over the last 7 days.\n\
         # TYPE horizon_players_weekly_active gauge\n\
         horizon_players_weekly_active {}\n\
         # HELP horizon_players_total_seen Total unique players observed by world DB.\n\
         # TYPE horizon_players_total_seen gauge\n\
         horizon_players_total_seen {}\n\
         # HELP horizon_world_db_bytes On-disk size in bytes of baf2-world.sqlite (+ WAL).\n\
         # TYPE horizon_world_db_bytes gauge\n\
         horizon_world_db_bytes {db_bytes}\n",
        tick.tps,
        tick.tick_ms_avg,
        tick.tick_ms_max,
        tick.tick_ms_last,
        tick.ticks_total,
        stats.islands_total,
        stats.members_total,
        stats.weekly_active_players,
        stats.total_players_seen,
    );
    out.push_str(&crate::admin_rpc::render_extra_prometheus_metrics(ctx));
    out
}

fn send_text(stream: &mut TcpStream, status: u16, content_type: &str, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn send_json<T: serde::Serialize>(stream: &mut TcpStream, status: u16, payload: &T) {
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_db::unix_now;

    fn http_roundtrip(addr: &str, raw_req: &str) -> String {
        let mut s = TcpStream::connect(addr).expect("connect rpc");
        s.write_all(raw_req.as_bytes()).unwrap();
        s.flush().unwrap();
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        resp
    }

    #[test]
    fn rpc_enforces_secret_and_executes_health_inspect_and_merge() {
        let dir = std::env::temp_dir().join(format!("baf2-rpc-test-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        drop(listener);

        let ready_flag = Arc::new(AtomicBool::new(false));
        let phase_flag = Arc::new(AtomicU8::new(PHASE_STARTING_RESOURCES));
        let boot_ms = Arc::new(AtomicU64::new(0));
        let ctx = RpcContext {
            db: db.clone(),
            world_dir: dir.clone(),
            rpc_secret: Some("super-secret-internal-rpc-key-12345".into()),
            allow_sandbox: false,
            started_at_unix: unix_now(),
            started_at: Instant::now(),
            ready: ready_flag.clone(),
            phase: phase_flag.clone(),
            boot_duration_ms: boot_ms.clone(),
            online_players: Arc::new(Mutex::new(HashMap::new())),
            online_players_count: Arc::new(AtomicUsize::new(2)),
            active_islands_count: Arc::new(AtomicUsize::new(1)),
            tick_metrics: {
                let m = Arc::new(TickMetrics::default());
                m.record_tick(Duration::from_micros(3200));
                m
            },
            pending_announcements: Arc::new(Mutex::new(VecDeque::new())),
            staff: crate::staff::StaffRuntime::default(),
            admin_lab: crate::admin_lab::AdminLabRuntime::default(),
            history: crate::island_history::IslandHistoryDb::open(dir.join("island_history.sqlite")).ok(),
        };
        let staff_ref = ctx.staff.clone();
        let pending_q = ctx.pending_announcements.clone();
        spawn_rpc_server(addr.clone(), ctx);
        std::thread::sleep(Duration::from_millis(60));

        // 1. Health endpoint works without secret and reports truthful readiness lifecycle
        let h0 = http_roundtrip(&addr, "GET /internal/health HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(h0.starts_with("HTTP/1.1 200 OK"), "got: {h0}");
        assert!(h0.contains("\"ready\":false"), "booting server must report ready=false: {h0}");
        assert!(h0.contains("\"phase\":\"starting_resources\""), "got: {h0}");

        // Transition to ready (mirrors hub + wilds open in Baf2Engine)
        phase_flag.store(PHASE_READY, Ordering::Release);
        boot_ms.store(6420, Ordering::Release);
        ready_flag.store(true, Ordering::Release);

        let h = http_roundtrip(&addr, "GET /internal/health HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(h.starts_with("HTTP/1.1 200 OK"), "got: {h}");
        assert!(h.contains("\"ready\":true"), "got: {h}");
        assert!(h.contains("\"phase\":\"ready\""), "got: {h}");
        assert!(h.contains("\"boot_duration_ms\":6420"), "got: {h}");
        assert!(h.contains("\"online_players\":2"));
        assert!(h.contains("\"ticks_total\":1"));

        // 1b. Prometheus metrics endpoint fails closed without secret (401) and succeeds with secret
        let unauth_metrics = http_roundtrip(&addr, "GET /internal/metrics HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(unauth_metrics.starts_with("HTTP/1.1 401 Unauthorized"), "got: {unauth_metrics}");
        let ok_metrics = http_roundtrip(
            &addr,
            "GET /internal/metrics HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\n\r\n",
        );
        assert!(ok_metrics.starts_with("HTTP/1.1 200 OK"), "got: {ok_metrics}");
        assert!(ok_metrics.contains("horizon_server_up 1"));
        assert!(ok_metrics.contains("horizon_server_ready 1"));
        assert!(ok_metrics.contains("horizon_players_online 2"));
        assert!(ok_metrics.contains("horizon_server_ticks_total 1"));

        // 2. Inspect rejected without secret (401)
        let unauth = http_roundtrip(
            &addr,
            "GET /internal/guest/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa/inspect HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(unauth.starts_with("HTTP/1.1 401 Unauthorized"));

        // 3. Create guest + inspect with secret -> 200
        let guest = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        let target = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let (isl, _) = db.ensure_player_island(guest, "GuestTest").unwrap();
        db.mark_island_relevant_data(&isl.island_id).unwrap();

        let insp = http_roundtrip(
            &addr,
            &format!(
                "GET /internal/guest/{guest}/inspect?target_uuid={target} HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\n\r\n"
            ),
        );
        assert!(insp.starts_with("HTTP/1.1 200 OK"), "got: {insp}");
        assert!(insp.contains("\"has_relevant_data\":true"));

        // 4. Execute merge via RPC
        let body = serde_json::json!({
            "guest_uuid": guest,
            "target_uuid": target,
            "target_name": "RealLucas",
            "strategy": "transfer_island",
            "surplus_items": []
        })
        .to_string();
        let merge_req = format!(
            "POST /internal/guest/merge HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let merged = http_roundtrip(&addr, &merge_req);
        assert!(merged.starts_with("HTTP/1.1 200 OK"), "got: {merged}");
        assert!(merged.contains("\"guest_deleted\":true"));

        // 5. Player progression endpoint strictly gates unlocked tiers <= core_tier (anti-spoiler)
        let (t_isl, _) = db.ensure_player_island(target, "RealLucas").unwrap();
        db.update_island_metrics(&t_isl.island_id, 3, 2, 500.0, true).unwrap();
        db.update_island_quest_completed(&t_isl.island_id, &["t1_drills".into()]).unwrap();
        let prog = http_roundtrip(
            &addr,
            &format!(
                "GET /internal/player/{target}/progression HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\n\r\n"
            ),
        );
        assert!(prog.starts_with("HTTP/1.1 200 OK"), "got: {prog}");
        assert!(prog.contains("\"core_tier\":3"));
        assert!(prog.contains("Tier 3: Precision"));
        assert!(!prog.contains("Tier 4: Voltaic"), "must NOT leak locked Tier 4");
        assert!(!prog.contains("Atomic 5: Nova Core"), "must NOT leak locked Tier 15");

        // 6. Player rename RPC propagates display_name & default island name
        let ren_body = serde_json::json!({
            "player_uuid": target,
            "old_name": "RealLucas",
            "new_name": "LucasPrime"
        })
        .to_string();
        let ren_req = format!(
            "POST /internal/player/rename HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{ren_body}",
            ren_body.len()
        );
        let ren = http_roundtrip(&addr, &ren_req);
        assert!(ren.starts_with("HTTP/1.1 200 OK"), "got: {ren}");
        assert!(ren.contains("\"updated\":true"));
        assert!(ren.contains("\"new_name\":\"LucasPrime\""));

        // 7. Maintenance announce endpoint fails closed without secret (401) and queues with secret (200)
        let ann_body = serde_json::json!({
            "message": "[Minefactory] Redémarrage dans 30s",
            "urgent": false,
            "flush_now": true
        })
        .to_string();
        let unauth_ann = http_roundtrip(
            &addr,
            &format!(
                "POST /internal/maintenance/announce HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{ann_body}",
                ann_body.len()
            ),
        );
        assert!(unauth_ann.starts_with("HTTP/1.1 401 Unauthorized"), "got: {unauth_ann}");
        let ok_ann = http_roundtrip(
            &addr,
            &format!(
                "POST /internal/maintenance/announce HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{ann_body}",
                ann_body.len()
            ),
        );
        assert!(ok_ann.starts_with("HTTP/1.1 200 OK"), "got: {ok_ann}");
        assert!(ok_ann.contains("\"online_players\":2"));
        let queued = pending_q.lock().unwrap().pop_front().expect("queued announcement");
        assert_eq!(queued.message, "[Minefactory] Redémarrage dans 30s");
        assert!(queued.flush_now);

        // 8. Admin RPC: sync-player, config/sync, islands list, recovery-grant & enriched metrics
        let sync_body = serde_json::json!({
            "player_uuid": target,
            "role": "admin",
            "is_guest": false
        })
        .to_string();
        let sync_resp = http_roundtrip(
            &addr,
            &format!(
                "POST /internal/staff/sync-player HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{sync_body}",
                sync_body.len()
            ),
        );
        assert!(sync_resp.starts_with("HTTP/1.1 200 OK"), "got: {sync_resp}");
        assert!(sync_resp.contains("\"permission_level\":4"));
        let target_u128 = crate::staff::parse_uuid_u128(target).unwrap();
        assert_eq!(staff_ref.effective_permission(target_u128, 0), 4);

        let cfg_body = serde_json::json!({
            "chat.slowmode_secs": 5,
            "eco.trade_enabled": false
        })
        .to_string();
        let cfg_resp = http_roundtrip(
            &addr,
            &format!(
                "POST /internal/config/sync HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{cfg_body}",
                cfg_body.len()
            ),
        );
        assert!(cfg_resp.starts_with("HTTP/1.1 200 OK"), "got: {cfg_resp}");
        assert_eq!(staff_ref.inner.lock().unwrap().runtime_config.chat_slowmode_secs, 5);
        assert!(!staff_ref.inner.lock().unwrap().runtime_config.eco_trade_enabled);

        let isl_resp = http_roundtrip(
            &addr,
            "GET /internal/admin/islands HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\n\r\n",
        );
        assert!(isl_resp.starts_with("HTTP/1.1 200 OK"), "got: {isl_resp}");
        assert!(isl_resp.contains(&t_isl.island_id));

        let grant_body = serde_json::json!({
            "item_id": "baf2:wrench",
            "count": 2,
            "actor": "AdminLucas",
            "reason": "Compensation bug"
        })
        .to_string();
        let grant_resp = http_roundtrip(
            &addr,
            &format!(
                "POST /internal/admin/player/{target}/recovery-grant HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{grant_body}",
                grant_body.len()
            ),
        );
        assert!(grant_resp.starts_with("HTTP/1.1 200 OK"), "got: {grant_resp}");
        assert!(!db.list_unclaimed_recovery_chests(target).unwrap().is_empty());

        let m2 = http_roundtrip(
            &addr,
            "GET /internal/metrics HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\n\r\n",
        );
        assert!(m2.contains("horizon_island_tick_ms_max"));
        assert!(m2.contains("horizon_admin_lab_open 0"));

        db.insert_in_game_report(
            guest,
            "GuestTest",
            Some(target),
            "LucasPrime",
            "Test grief report",
            "[]",
        )
        .unwrap();
        let rep_resp = http_roundtrip(
            &addr,
            "GET /internal/admin/reports?limit=10 HTTP/1.1\r\nHost: localhost\r\nX-Internal-Secret: super-secret-internal-rpc-key-12345\r\n\r\n",
        );
        assert!(rep_resp.starts_with("HTTP/1.1 200 OK"), "got: {rep_resp}");
        assert!(rep_resp.contains("Test grief report"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
