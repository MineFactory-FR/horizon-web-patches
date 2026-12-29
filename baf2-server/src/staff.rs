//! Authoritative Server-Side Staff RBAC, Velocity Profile Extraction, Hybrid `/staff` Quarantine,
//! Moderation Powers, Runtime Config Mirror & Admin RPC Queue (`ADR-0018`, Lot D).
//!
//! Security & Anti-Dupe Invariants:
//! - `on_login_profile` reads HMAC-forwarded `mf_role` / `mf_is_guest` / `mf_muted_until` / `mf_eco_frozen`
//!   and STRICTLY STRIPS every `mf_*` property before `LoginFinished`.
//! - Entering `/staff` ACID-saves the player's survival inventory/position/gamemode into
//!   `staff_saved_state` (`baf2-world.sqlite`), wipes their active inventory, and enforces
//!   quarantine (blocks drops, trades, recovery claim, quests, achievements, survival edits unless
//!   Admin `Edit-Override` is explicitly active with 10-min auto-expiry + `pin_pre_edit` snapshot).
//! - Exiting `/staff` (or recovering on login after a server crash) wipes staff items and restores
//!   the exact survival inventory & position atomically.

use crate::chat_mod::ChatModerationState;
use crate::island_history::IslandHistoryDb;
use crate::world_db::{SavedStaffSlot, SavedStaffState, WorldDb, unix_now};
use horizon_baf2_proto::{
    AdminLabZone, AlertBannerHud, StaffHudState, StaffInvSeeSnapshot, StaffInvSlot,
    StaffIslandEntry, StaffLabGuestEntry, StaffLabSlotEntry, StaffPlayerEntry, StaffReportEntry,
    StaffRole, StaffSnapshotEntry, StaffVaultSummary,
};
use mod_api::{
    EntityRef, GameMode, PlayerRef, ProfileProperty, ServerHost, Text,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

pub const EDIT_OVERRIDE_TTL_SECS: i64 = 10 * 60;

#[derive(Clone, Debug)]
pub struct ServerRuntimeConfig {
    pub chat_slowmode_secs: u64,
    pub wilds_regen_secs: u64,
    pub eco_trade_enabled: bool,
    pub eco_recovery_claim_enabled: bool,
    pub eco_blocked_items: HashSet<String>,
}

impl Default for ServerRuntimeConfig {
    fn default() -> Self {
        Self {
            chat_slowmode_secs: 0,
            wilds_regen_secs: 10_800,
            eco_trade_enabled: true,
            eco_recovery_claim_enabled: true,
            eco_blocked_items: HashSet::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ActiveStaffSession {
    pub staff_mode: bool,
    pub vanished: bool,
    pub flying: bool,
    pub god_mode: bool,
    pub speed_tier: u8,
    pub edit_override_until: Option<i64>,
    pub edit_override_reason: Option<String>,
    pub debug_overlay_mask: u8,
    pub in_admin_lab: bool,
    pub lab_zone: Option<AdminLabZone>,
}

/// Synchronization barrier for blocking admin RPC actions that execute on the main server tick.
pub type RpcSyncReply = Arc<(Mutex<Option<Result<serde_json::Value, String>>>, Condvar)>;

pub fn new_rpc_sync_reply() -> RpcSyncReply {
    Arc::new((Mutex::new(None), Condvar::new()))
}

pub fn complete_rpc_sync_reply(reply: &RpcSyncReply, value: Result<serde_json::Value, String>) {
    let (lock, cvar) = &**reply;
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(value);
        cvar.notify_all();
    }
}

/// Active server-wide or per-player HUD alert banner with optional live countdown target.
#[derive(Clone, Debug)]
pub struct ActiveAlertBanner {
    pub id: String,
    pub title: String,
    pub body: String,
    pub urgent: bool,
    pub expires_at_unix: i64,
    pub countdown_target_unix: Option<i64>,
}

impl ActiveAlertBanner {
    pub fn to_hud(&self, now: i64) -> Option<AlertBannerHud> {
        if now > self.expires_at_unix {
            return None;
        }
        let countdown_secs = self
            .countdown_target_unix
            .map(|t| t.saturating_sub(now).clamp(0, u32::MAX as i64) as u32);
        Some(AlertBannerHud {
            id: self.id.clone(),
            title: self.title.clone(),
            body: self.body.clone(),
            urgent: self.urgent,
            countdown_secs,
        })
    }
}

/// Persisted out-of-DB reset/maintenance notice stored at `<world_dir>/reset-notice-latest.json`
/// so players who were OFFLINE during a reset receive a one-time in-game HUD banner on next login.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedResetNotice {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub created_at_unix: i64,
    pub expires_at_unix: i64,
}

pub fn reset_notice_file_path(world_dir: &Path) -> PathBuf {
    world_dir.join("reset-notice-latest.json")
}

pub fn load_persisted_reset_notice(world_dir: &Path, now: i64) -> Option<PersistedResetNotice> {
    let raw = std::fs::read_to_string(reset_notice_file_path(world_dir)).ok()?;
    let notice: PersistedResetNotice = serde_json::from_str(&raw).ok()?;
    if notice.id.trim().is_empty() || now >= notice.expires_at_unix {
        return None;
    }
    Some(notice)
}

pub fn save_persisted_reset_notice(world_dir: &Path, notice: &PersistedResetNotice) -> Result<(), String> {
    let path = reset_notice_file_path(world_dir);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(notice).map_err(|e| format!("serialize notice: {e}"))?;
    std::fs::write(&tmp, data).map_err(|e| format!("write notice tmp: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("rename notice: {e}"))?;
    Ok(())
}

pub fn clear_persisted_reset_notice(world_dir: &Path) {
    let _ = std::fs::remove_file(reset_notice_file_path(world_dir));
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum StaffRpcAction {
    SyncPlayerRole {
        player_uuid: u128,
        role: StaffRole,
        is_guest: bool,
    },
    SyncPlayerBilling {
        player_uuid: u128,
        is_founder: bool,
        badge_visible: bool,
        notify_unlock: bool,
    },
    EnforceSanction {
        player_uuid: u128,
        kind: String,
        reason: String,
        expires_at: Option<String>,
    },
    IslandSnapshot {
        island_id: String,
        actor: String,
        reason: String,
    },
    IslandRollback {
        island_id: String,
        snapshot_id: i64,
        actor: String,
        reason: String,
    },
    IslandQuarantine {
        island_id: String,
        quarantine: bool,
        actor: String,
        reason: String,
    },
    IslandUnload {
        island_id: String,
        actor: String,
        reason: String,
    },
    IslandCloneToLab {
        island_id: String,
        actor: String,
        reason: String,
        target_slot: Option<String>,
    },
    /// Captures live `(dimension, pos, rot)` right before a `PromotedInPlace` or live rename reconnect.
    SnapshotPromoPosition {
        player_uuid: u128,
    },
    /// Cleanly flushes carried inventory + island state & disconnects an online Guest before merge (`P0-03`).
    DisconnectForMerge {
        player_uuid: u128,
    },
    /// Transfers live in-memory Wilds harvest/chest/expedition books on Guest -> Account merge.
    MergeWildsBooks {
        guest_uuid: u128,
        target_uuid: u128,
        island_ids: Vec<String>,
    },
    /// Cleanly disconnects an online player before GDPR Art. 17 world erasure.
    DisconnectForErase {
        player_uuid: u128,
    },
    /// Broadcasts a high-visibility red/amber HUD alert banner (+ optional countdown) to all online players.
    BroadcastAlertBanner {
        id: String,
        title: String,
        body: String,
        urgent: bool,
        duration_secs: u32,
        countdown_secs: Option<u32>,
    },
    /// Clears any active global HUD alert banner immediately.
    ClearAlertBanner,
    /// Pins `pin_pre_reset`, notifies members in red HUD, and resets a single island cleanly to T1 starter.
    ResetIsland {
        island_id: String,
        actor: String,
        reason: String,
        reply: RpcSyncReply,
    },
    /// Broadcasts red HUD alert and triggers a clean Wilds season/cycle reset.
    ResetWilds {
        actor: String,
        reason: String,
        alert_title: String,
        alert_body: String,
        reply: RpcSyncReply,
    },
    /// Atomically flushes & disconnects all online players, clears all slots/caches, wipes `baf2-world.sqlite`
    /// & `players/data/*.dat`, and optionally persists a returning-player reset notice.
    ResetWorldFull {
        actor: String,
        reason: String,
        disconnect_msg: String,
        offline_notice: Option<PersistedResetNotice>,
        reply: RpcSyncReply,
    },
    /// Atomically disconnects all online players, restores `baf2-world.sqlite` from a staged snapshot path,
    /// evicts all in-memory slots/caches, and optionally persists a returning-player restore notice.
    RestoreWorldFromPath {
        staged_sqlite_path: PathBuf,
        actor: String,
        reason: String,
        disconnect_msg: String,
        offline_notice: Option<PersistedResetNotice>,
        reply: RpcSyncReply,
    },
    /// Freezes or unfreezes an online player in place (movement + edit + TP lock).
    FreezePlayer {
        player_uuid: u128,
        freeze: bool,
        actor: String,
        reason: String,
    },
    /// Teleports an online player safely to Hub spawn (`(0.5, 65, 0.5)`).
    UnstuckPlayer {
        player_uuid: u128,
        actor: String,
    },
    /// Executes an Admin Lab management control (`close`, `reset-slot`, `evict-guest`, `sim-pause`, `sim-resume`).
    LabControl {
        action: String,
        slot_index: Option<usize>,
        target_uuid: Option<u128>,
        actor: String,
    },
    /// Applies an authoritative island progression change (`set_core_tier`, `grant_quest`, `unlock_achievement`).
    IslandProgression {
        island_id: String,
        op: String,
        value: String,
        target_uuid: Option<u128>,
        actor: String,
        reason: String,
    },
    /// Exports an Admin's home island (voxels + logic state + achievements + prefs) and real
    /// survival inventory for anti-reset storage inside `/data/admin-vault`.
    ExportAdminVaultWorld {
        player_uuid: u128,
        include_island: bool,
        include_inventory: bool,
        reply: RpcSyncReply,
    },
    /// Applies a saved Admin Vault island and/or survival inventory bundle (either automatic once
    /// after a World/Full Reset or manually requested from `Moi` with `pin_pre_rollback` safety).
    ApplyAdminVaultWorld {
        player_uuid: u128,
        preset_id: String,
        bundle: serde_json::Value,
        restore_island: bool,
        restore_inventory: bool,
        manual: bool,
        actor: String,
        reply: Option<RpcSyncReply>,
    },
}

#[derive(Clone, Debug)]
pub struct FrozenPlayerState {
    pub dim: String,
    pub pos: [f64; 3],
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct PendingPromoRestore {
    pub dimension: String,
    pub pos: [f64; 3],
    pub rot: [f32; 2],
    pub expires_at_unix: i64,
}

#[derive(Default)]
pub struct StaffInner {
    pub roles: HashMap<u128, StaffRole>,
    pub guests: HashSet<u128>,
    pub muted_until: HashMap<u128, Option<i64>>,
    pub eco_frozen: HashSet<u128>,
    pub sessions: HashMap<u128, ActiveStaffSession>,
    pub runtime_config: ServerRuntimeConfig,
    pub chat_mod: ChatModerationState,
    pub quarantined_islands: HashMap<String, String>,
    pub island_tick_ms: HashMap<String, f32>,
    pub pending_rpc_actions: VecDeque<StaffRpcAction>,
    pub cached_inventories: HashMap<u128, Vec<SavedStaffSlot>>,
    /// Carried inventory captured right before disconnecting an online Guest for merge (`P0-03`).
    pub flushed_guest_inventories: HashMap<u128, Vec<crate::world_db::RecoveryItem>>,
    pub pending_promo_uuids: HashMap<u128, i64>,
    pub pending_promo_restores: HashMap<u128, PendingPromoRestore>,
    pub active_alert_banner: Option<ActiveAlertBanner>,
    pub player_returning_alerts: HashMap<u128, ActiveAlertBanner>,
    pub lab_open: bool,
    pub lab_players: usize,
    pub lab_sim_paused: bool,
    pub wilds_mobs_total: usize,
    pub wilds_ai_tick_ms_avg: f32,
    pub cached_open_reports: u64,
    pub frozen_players: HashMap<u128, FrozenPlayerState>,
    pub active_invsee: HashMap<u128, StaffInvSeeSnapshot>,
    pub selected_island_id: HashMap<u128, String>,
    pub weather_mode: u8,
    pub admin_preset_ids: HashMap<u128, String>,
    pub admin_vault_flags: HashMap<u128, u8>,
    pub admin_vault_summaries: HashMap<u128, StaffVaultSummary>,
    /// Fast entity-id -> player UUID mirror so `living_change_target` can enforce Creative-like
    /// mob immunity for `/staff` without touching `FactoryRuntime`'s mutex!
    pub player_entity_to_uuid: HashMap<u32, u128>,
    /// Cosmetic Founder entitlement & display toggle (`ADR-0020`, 100% non-P2W).
    pub founder_entitled: HashSet<u128>,
    pub founder_badge_visible: HashSet<u128>,
    /// One-shot validated 1-click Co-op invite code forwarded via signed Velocity property `mf_coop_code`.
    pub pending_coop_codes: HashMap<u128, String>,
}

#[derive(Clone, Default)]
pub struct StaffRuntime {
    pub inner: Arc<Mutex<StaffInner>>,
}

impl StaffRuntime {
    pub fn hydrate_from_db(&self, db: &WorldDb) {
        let q = db.list_quarantined_islands().ok();
        let reports = db.count_in_game_reports();
        if let Ok(mut g) = self.inner.lock() {
            if let Some(q) = q {
                g.quarantined_islands = q;
            }
            g.cached_open_reports = reports;
        }
    }

    pub fn open_reports_cached(&self) -> u64 {
        self.inner
            .lock()
            .ok()
            .map(|g| g.cached_open_reports)
            .unwrap_or(0)
    }

    pub fn bump_open_reports_cached(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.cached_open_reports = g.cached_open_reports.saturating_add(1);
        }
    }

    pub fn set_open_reports_cached(&self, count: u64) {
        if let Ok(mut g) = self.inner.lock() {
            g.cached_open_reports = count;
        }
    }

    pub fn take_flushed_guest_inventory(&self, uuid: u128) -> Vec<crate::world_db::RecoveryItem> {
        self.inner
            .lock()
            .ok()
            .and_then(|mut g| g.flushed_guest_inventories.remove(&uuid))
            .unwrap_or_default()
    }

    pub fn is_player_frozen(&self, uuid: u128) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.frozen_players.get(&uuid).map(|f| f.reason.clone()))
    }

    pub fn set_player_frozen(
        &self,
        host: &mut dyn ServerHost,
        target: PlayerRef,
        freeze: bool,
        actor: &str,
        reason: &str,
    ) -> bool {
        let uuid = target.uuid();
        if freeze {
            let dim = target
                .dimension(&*host)
                .map(|id| id.to_string())
                .unwrap_or_else(|| horizon_baf2_proto::DIM_ISLANDS.to_owned());
            let pos = EntityRef::from(target)
                .position(&*host)
                .unwrap_or([0.5, 65.0, 0.5]);
            let clean_reason = if reason.trim().is_empty() {
                "Vérification Staff en cours".to_owned()
            } else {
                reason.trim().chars().take(160).collect()
            };
            if let Ok(mut g) = self.inner.lock() {
                g.frozen_players.insert(
                    uuid,
                    FrozenPlayerState {
                        dim,
                        pos,
                        reason: clean_reason.clone(),
                    },
                );
            }
            let _ = target.set_velocity(host, [0.0, 0.0, 0.0]);
            let _ = target.tell(
                host,
                Text::literal(format!(
                    "[Staff] Position gelée par {actor} ({clean_reason}). Attends dans le chat — ne te déconnecte pas."
                )),
            );
            true
        } else {
            let removed = self
                .inner
                .lock()
                .ok()
                .is_some_and(|mut g| g.frozen_players.remove(&uuid).is_some());
            if removed {
                let _ = target.tell(
                    host,
                    Text::literal(format!(
                        "[Staff] Gel levé par {actor}. Bon jeu !"
                    )),
                );
            }
            removed
        }
    }

    /// Enforces Freeze anchor every couple of ticks without blocking: any frozen player drifting
    /// more than 0.35 blocks from their freeze point is snapped back cleanly.
    pub fn enforce_frozen_players(&self, host: &mut dyn ServerHost) {
        let frozen: Vec<(u128, FrozenPlayerState)> = {
            let Ok(g) = self.inner.lock() else {
                return;
            };
            if g.frozen_players.is_empty() {
                return;
            }
            g.frozen_players
                .iter()
                .map(|(&u, f)| (u, f.clone()))
                .collect()
        };
        for (uid, st) in frozen {
            let Some(p) = host.player(uid) else {
                continue;
            };
            let cur_dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
            let cur_pos = EntityRef::from(p).position(&*host).unwrap_or(st.pos);
            let dist_sq = (cur_pos[0] - st.pos[0]).powi(2)
                + (cur_pos[1] - st.pos[1]).powi(2)
                + (cur_pos[2] - st.pos[2]).powi(2);
            if cur_dim != st.dim || dist_sq > 0.12 {
                let _ = EntityRef::from(p).teleport_to_level(host, &st.dim, st.pos, None);
                let _ = p.set_velocity(host, [0.0, 0.0, 0.0]);
            }
        }
    }

    pub fn build_invsee_snapshot(host: &dyn ServerHost, target: PlayerRef) -> StaffInvSeeSnapshot {
        let target_name = target.name(host).unwrap_or_else(|| "Joueur".into());
        let target_uuid = crate::format_uuid_dashed(target.uuid());
        let slots = target
            .inventory_slots(host)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(idx, st)| {
                if st.count() == 0 {
                    return None;
                }
                Some(StaffInvSlot {
                    slot: idx,
                    item_id: st.item().id(host),
                    count: st.count(),
                })
            })
            .collect();
        StaffInvSeeSnapshot {
            target_name,
            target_uuid,
            slots,
        }
    }

    pub fn set_active_invsee(&self, staff_uuid: u128, snap: StaffInvSeeSnapshot) {
        if let Ok(mut g) = self.inner.lock() {
            g.active_invsee.insert(staff_uuid, snap);
        }
    }

    pub fn clear_active_invsee(&self, staff_uuid: u128) {
        if let Ok(mut g) = self.inner.lock() {
            g.active_invsee.remove(&staff_uuid);
        }
    }

    pub fn set_selected_island(&self, staff_uuid: u128, island_id: String) {
        if let Ok(mut g) = self.inner.lock() {
            g.selected_island_id.insert(staff_uuid, island_id);
        }
    }

    pub fn set_active_alert_banner(&self, banner: ActiveAlertBanner) {
        if let Ok(mut g) = self.inner.lock() {
            g.active_alert_banner = Some(banner);
        }
    }

    pub fn clear_active_alert_banner(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.active_alert_banner = None;
        }
    }

    pub fn set_player_returning_alert(&self, uuid: u128, banner: ActiveAlertBanner) {
        if let Ok(mut g) = self.inner.lock() {
            g.player_returning_alerts.insert(uuid, banner);
        }
    }

    pub fn has_live_alert_banner(&self, now: i64) -> bool {
        let Ok(mut g) = self.inner.lock() else {
            return false;
        };
        if let Some(ref b) = g.active_alert_banner
            && now > b.expires_at_unix
        {
            g.active_alert_banner = None;
        }
        g.player_returning_alerts.retain(|_, b| now <= b.expires_at_unix);
        g.active_alert_banner.is_some() || !g.player_returning_alerts.is_empty()
    }

    pub fn effective_alert_banner_for(&self, uuid: u128, now: i64) -> Option<AlertBannerHud> {
        let Ok(mut g) = self.inner.lock() else {
            return None;
        };
        if let Some(ref b) = g.active_alert_banner {
            if let Some(hud) = b.to_hud(now) {
                return Some(hud);
            }
            g.active_alert_banner = None;
        }
        if let Some(b) = g.player_returning_alerts.get(&uuid) {
            if let Some(hud) = b.to_hud(now) {
                return Some(hud);
            }
            g.player_returning_alerts.remove(&uuid);
        }
        None
    }

    pub fn active_alert_json(&self, now: i64) -> serde_json::Value {
        let Ok(g) = self.inner.lock() else {
            return serde_json::Value::Null;
        };
        g.active_alert_banner
            .as_ref()
            .and_then(|b| b.to_hud(now))
            .map(|h| serde_json::to_value(h).unwrap_or(serde_json::Value::Null))
            .unwrap_or(serde_json::Value::Null)
    }

    /// Marks `uuid` for seamless position/dimension preservation on an imminent `PromotedInPlace`
    /// or live username-rename reconnect (30-second window).
    pub fn mark_promo_reconnect_pending(&self, uuid: u128) {
        let exp = unix_now() + 30;
        if let Ok(mut g) = self.inner.lock() {
            g.pending_promo_uuids.insert(uuid, exp);
            g.pending_rpc_actions
                .push_back(StaffRpcAction::SnapshotPromoPosition { player_uuid: uuid });
        }
    }

    pub fn is_promo_reconnect_pending(&self, uuid: u128) -> bool {
        let now = unix_now();
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.pending_promo_uuids.get(&uuid).is_some_and(|&exp| exp >= now))
    }

    pub fn capture_promo_position(&self, host: &dyn ServerHost, uuid: u128) {
        let Some(p) = host.player(uuid) else {
            return;
        };
        let dim = p
            .dimension(host)
            .map(|id| id.to_string())
            .unwrap_or_else(|| horizon_baf2_proto::DIM_ISLANDS.to_owned());
        let Some(pos) = EntityRef::from(p).position(host) else {
            return;
        };
        let rot = EntityRef::from(p).rotation(host).unwrap_or([180.0, 10.0]);
        let exp = unix_now() + 30;
        if let Ok(mut g) = self.inner.lock() {
            g.pending_promo_restores.insert(
                uuid,
                PendingPromoRestore {
                    dimension: dim,
                    pos,
                    rot,
                    expires_at_unix: exp,
                },
            );
        }
    }

    pub fn take_pending_promo_restore(&self, uuid: u128) -> Option<PendingPromoRestore> {
        let now = unix_now();
        let mut g = self.inner.lock().ok()?;
        g.pending_promo_uuids.remove(&uuid);
        g.pending_promo_restores.retain(|_, v| v.expires_at_unix >= now);
        g.pending_promo_restores.remove(&uuid)
    }

    pub fn take_pending_coop_code(&self, uuid: u128) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|mut g| g.pending_coop_codes.remove(&uuid))
    }

    /// Reads signed Velocity forwarding properties (`mf_role`, `mf_is_guest`, `mf_muted_until`, `mf_eco_frozen`, `mf_coop_code`)
    /// and strictly strips every `mf_*` property before `LoginFinished` reaches clients (`ADR-0018`).
    pub fn on_login_profile(&self, uuid: u128, properties: &mut Vec<ProfileProperty>) {
        let mut parsed_role: Option<StaffRole> = None;
        let mut is_guest = false;
        let mut muted_opt: Option<Option<i64>> = None;
        let mut eco_frozen = false;
        let mut admin_preset_id: Option<String> = None;
        let mut admin_vault_flags: Option<u8> = None;
        let mut founder_entitled = false;
        let mut founder_badge = false;
        let mut pending_coop_code: Option<String> = None;

        for prop in properties.iter() {
            match prop.name.as_str() {
                "mf_role" => parsed_role = StaffRole::parse_str(&prop.value),
                "mf_is_guest" => is_guest = prop.value.eq_ignore_ascii_case("true"),
                "mf_muted_until" => {
                    if prop.value.eq_ignore_ascii_case("permanent") {
                        muted_opt = Some(None);
                    } else if let Some(ts) = parse_rfc3339_unix(&prop.value) {
                        muted_opt = Some(Some(ts));
                    }
                }
                "mf_eco_frozen" => eco_frozen = prop.value.eq_ignore_ascii_case("true"),
                "mf_founder_entitled" => founder_entitled = prop.value.eq_ignore_ascii_case("true"),
                "mf_founder_badge" => founder_badge = prop.value.eq_ignore_ascii_case("true"),
                "mf_coop_code" => {
                    let clean = prop.value.trim().to_ascii_uppercase();
                    if (4..=24).contains(&clean.len())
                        && clean
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
                    {
                        pending_coop_code = Some(clean);
                    }
                }
                "mf_admin_preset_id" => {
                    let t = prop.value.trim();
                    if !t.is_empty() && t.len() <= 48 {
                        admin_preset_id = Some(t.to_owned());
                    }
                }
                "mf_admin_vault_flags" => {
                    if let Ok(v) = prop.value.trim().parse::<u8>() {
                        admin_vault_flags = Some(v);
                    }
                }
                _ => {}
            }
        }
        // Fail-closed wire hygiene: never expose internal `mf_*` attributes to clients
        properties.retain(|p| !p.name.starts_with("mf_"));

        if let Ok(mut g) = self.inner.lock() {
            if let Some(role) = parsed_role {
                g.roles.insert(uuid, role);
            }
            if is_guest {
                g.guests.insert(uuid);
            } else {
                g.guests.remove(&uuid);
            }
            match muted_opt {
                Some(m) => {
                    g.muted_until.insert(uuid, m);
                }
                None => {
                    g.muted_until.remove(&uuid);
                }
            }
            if eco_frozen {
                g.eco_frozen.insert(uuid);
            } else {
                g.eco_frozen.remove(&uuid);
            }
            if founder_entitled {
                g.founder_entitled.insert(uuid);
                if founder_badge {
                    g.founder_badge_visible.insert(uuid);
                } else {
                    g.founder_badge_visible.remove(&uuid);
                }
            } else {
                g.founder_entitled.remove(&uuid);
                g.founder_badge_visible.remove(&uuid);
            }
            match admin_preset_id {
                Some(pid) => {
                    g.admin_preset_ids.insert(uuid, pid);
                }
                None => {
                    g.admin_preset_ids.remove(&uuid);
                }
            }
            match admin_vault_flags {
                Some(flags) => {
                    g.admin_vault_flags.insert(uuid, flags);
                }
                None => {
                    g.admin_vault_flags.remove(&uuid);
                }
            }
            match pending_coop_code {
                Some(code) => {
                    g.pending_coop_codes.insert(uuid, code);
                }
                None => {
                    g.pending_coop_codes.remove(&uuid);
                }
            }
        }
    }

    pub fn admin_vault_login_hints(&self, uuid: u128) -> (Option<String>, u8) {
        self.inner
            .lock()
            .ok()
            .map(|g| {
                (
                    g.admin_preset_ids.get(&uuid).cloned(),
                    g.admin_vault_flags.get(&uuid).copied().unwrap_or(0),
                )
            })
            .unwrap_or((None, 0))
    }

    pub fn set_admin_vault_summary(&self, uuid: u128, summary: StaffVaultSummary) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(ref pid) = summary.preset_id {
                g.admin_preset_ids.insert(uuid, pid.clone());
            } else {
                g.admin_preset_ids.remove(&uuid);
            }
            g.admin_vault_summaries.insert(uuid, summary);
        }
    }

    /// Authoritative effective role: gateway Velocity/RPC SSOT wins when known; falls back to Horizon op level.
    pub fn effective_role(&self, uuid: u128, host_perm: u8) -> StaffRole {
        if let Ok(g) = self.inner.lock()
            && let Some(&role) = g.roles.get(&uuid)
        {
            return role;
        }
        StaffRole::from_permission_level(host_perm)
    }

    pub fn effective_permission(&self, uuid: u128, host_perm: u8) -> u8 {
        self.effective_role(uuid, host_perm).permission_level()
    }

    pub fn is_guest(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .map(|g| g.guests.contains(&uuid))
            .unwrap_or(false)
    }

    pub fn is_in_staff_mode(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).map(|s| s.staff_mode))
            .unwrap_or(false)
    }

    pub fn is_quarantined_staff(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).map(|s| s.staff_mode || s.in_admin_lab))
            .unwrap_or(false)
    }

    pub fn is_in_admin_lab(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).map(|s| s.in_admin_lab))
            .unwrap_or(false)
    }

    pub fn current_lab_zone(&self, uuid: u128) -> Option<AdminLabZone> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).and_then(|s| s.lab_zone))
    }

    pub fn is_item_eco_blocked(&self, item_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.runtime_config.eco_blocked_items.contains(item_id))
    }

    pub fn wilds_regen_secs(&self) -> i64 {
        self.inner
            .lock()
            .ok()
            .map(|g| g.runtime_config.wilds_regen_secs as i64)
            .unwrap_or(10_800)
    }

    pub fn is_god_mode(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).map(|s| s.god_mode && (s.staff_mode || s.in_admin_lab)))
            .unwrap_or(false)
    }

    /// Returns `true` when `uuid` is in `/staff` mode, Admin Lab, or God mode — all mobs must
    /// ignore them completely just like Creative mode (zero target acquisition, zero aggro, zero traps).
    pub fn is_mob_immune_staff(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).map(|s| s.staff_mode || s.in_admin_lab || s.god_mode))
            .unwrap_or(false)
    }

    pub fn register_player_entity(&self, entity_id: u32, uuid: u128) {
        if let Ok(mut g) = self.inner.lock() {
            g.player_entity_to_uuid.insert(entity_id, uuid);
        }
    }

    /// Lock-safe check used directly inside `Hooks::living_change_target` and mob AI loops.
    pub fn is_entity_mob_immune(&self, entity_id: u32) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| {
                let uuid = *g.player_entity_to_uuid.get(&entity_id)?;
                g.sessions
                    .get(&uuid)
                    .map(|s| s.staff_mode || s.in_admin_lab || s.god_mode)
            })
            .unwrap_or(false)
    }

    /// Immediately drops aggro on every mob within 48 blocks currently targeting `player`
    /// (called on entering `/staff` or enabling `/god`).
    pub fn pacify_mobs_targeting_player(host: &mut dyn ServerHost, player: PlayerRef) {
        let ent = EntityRef::from(player);
        let target_id = ent.id();
        let Some(level) = ent.level(&*host) else {
            return;
        };
        let Some(pos) = ent.position(&*host) else {
            return;
        };
        let min = [pos[0] - 48.0, pos[1] - 32.0, pos[2] - 48.0];
        let max = [pos[0] + 48.0, pos[1] + 32.0, pos[2] + 48.0];
        let Some(nearby) = level.entities_in(&*host, min, max) else {
            return;
        };
        for e in nearby {
            if let Some(mob) = host.mob(e)
                && mob.target(&*host).is_some_and(|t| t.entity().id() == target_id)
            {
                mob.set_target(host, None);
            }
        }
    }

    pub fn is_eco_frozen(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.eco_frozen.contains(&uuid))
    }

    pub fn is_founder_entitled(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.founder_entitled.contains(&uuid))
    }

    pub fn has_founder_badge_visible(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.founder_entitled.contains(&uuid) && g.founder_badge_visible.contains(&uuid))
    }

    pub fn set_founder_badge_visible(&self, uuid: u128, visible: bool) -> bool {
        if let Ok(mut g) = self.inner.lock() {
            if !g.founder_entitled.contains(&uuid) {
                return false;
            }
            if visible {
                g.founder_badge_visible.insert(uuid);
            } else {
                g.founder_badge_visible.remove(&uuid);
            }
            return true;
        }
        false
    }

    pub fn is_vanished(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).map(|s| s.vanished))
            .unwrap_or(false)
    }

    pub fn is_muted_now(&self, uuid: u128, now_unix: i64) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| {
                g.muted_until
                    .get(&uuid)
                    .is_some_and(|opt| opt.is_none_or(|until| until > now_unix))
            })
    }

    pub fn is_island_quarantined(&self, island_id: &str) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.quarantined_islands.get(island_id).cloned())
    }

    pub fn has_active_edit_override(&self, uuid: u128, now: i64) -> bool {
        let Ok(mut g) = self.inner.lock() else {
            return false;
        };
        if let Some(sess) = g.sessions.get_mut(&uuid)
            && let Some(until) = sess.edit_override_until
        {
            if until > now {
                return true;
            }
            sess.edit_override_until = None;
            sess.edit_override_reason = None;
        }
        false
    }

    pub fn apply_runtime_config_json(&self, cfg: &serde_json::Value) {
        let Ok(mut g) = self.inner.lock() else {
            return;
        };
        if let Some(v) = cfg.get("chat.slowmode_secs").and_then(|x| x.as_u64()) {
            g.runtime_config.chat_slowmode_secs = v.min(300);
        }
        if let Some(v) = cfg.get("wilds.regen_secs").and_then(|x| x.as_u64()) {
            g.runtime_config.wilds_regen_secs = v.clamp(600, 604_800);
        }
        if let Some(v) = cfg.get("eco.trade_enabled").and_then(|x| x.as_bool()) {
            g.runtime_config.eco_trade_enabled = v;
        }
        if let Some(v) = cfg.get("eco.recovery_claim_enabled").and_then(|x| x.as_bool()) {
            g.runtime_config.eco_recovery_claim_enabled = v;
        }
        if let Some(arr) = cfg.get("eco.blocked_items").and_then(|x| x.as_array()) {
            g.runtime_config.eco_blocked_items = arr
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
                .filter(|s| !s.is_empty())
                .collect();
        }
    }

    pub fn record_island_tick_ms(&self, island_id: &str, ms: f32) {
        if let Ok(mut g) = self.inner.lock() {
            g.island_tick_ms.insert(island_id.to_owned(), ms);
        }
    }

    pub fn prune_unloaded_island_ticks(&self, active_ids: &HashSet<String>) {
        if let Ok(mut g) = self.inner.lock() {
            g.island_tick_ms.retain(|id, _| active_ids.contains(id));
        }
    }

    pub fn cache_player_inventory(&self, host: &dyn ServerHost, player: PlayerRef) {
        let Some(slots) = player.inventory_slots(host) else {
            return;
        };
        let saved: Vec<SavedStaffSlot> = slots
            .into_iter()
            .filter_map(|(idx, st)| {
                if st.count() == 0 {
                    return None;
                }
                let id = st.item().id(host);
                Some(SavedStaffSlot {
                    slot: idx,
                    item_id: id,
                    count: st.count(),
                    damage: st.damage(),
                })
            })
            .collect();
        if let Ok(mut g) = self.inner.lock() {
            g.cached_inventories.insert(player.uuid(), saved);
        }
    }

    /// Builds `Option<StaffHudState>` for `HudSync` (`None` for regular players -> zero leak!).
    #[allow(clippy::too_many_arguments)]
    pub fn build_hud_state(
        &self,
        uuid: u128,
        host_perm: u8,
        current_dim: &str,
        tps: f32,
        tick_ms_avg: f32,
        online_players: usize,
        active_islands: usize,
        open_reports: u64,
        recent_players: Vec<String>,
        current_island_id: Option<String>,
        online_roster: Vec<StaffPlayerEntry>,
        reports_inbox: Vec<StaffReportEntry>,
        islands_list: Vec<StaffIslandEntry>,
        selected_island_id: Option<String>,
        selected_island_detail: Option<horizon_baf2_proto::StaffIslandDetail>,
        selected_island_snapshots: Vec<StaffSnapshotEntry>,
        lab_slots: Vec<StaffLabSlotEntry>,
        lab_guests: Vec<StaffLabGuestEntry>,
        now: i64,
    ) -> Option<StaffHudState> {
        let role = self.effective_role(uuid, host_perm);
        if !role.is_staff() {
            return None;
        }
        let g = self.inner.lock().ok()?;
        let sess = g.sessions.get(&uuid).cloned().unwrap_or_default();
        let edit_rem = sess
            .edit_override_until
            .map(|u| u.saturating_sub(now).clamp(0, u16::MAX as i64) as u16)
            .unwrap_or(0);
        let mut top_islands: Vec<(String, f32)> = g
            .island_tick_ms
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        top_islands.sort_by(|a, b| b.1.total_cmp(&a.1));
        top_islands.truncate(5);
        let max_isl_ms = top_islands.first().map(|(_, v)| *v).unwrap_or(0.0);

        Some(StaffHudState {
            role,
            staff_mode: sess.staff_mode,
            vanished: sess.vanished,
            flying: sess.flying,
            god_mode: sess.god_mode,
            speed_tier: sess.speed_tier.max(1),
            edit_override_secs: edit_rem,
            in_admin_lab: current_dim == horizon_baf2_proto::DIM_ADMIN_LAB || sess.in_admin_lab,
            lab_zone: sess.lab_zone,
            lab_open: g.lab_open,
            lab_sim_paused: g.lab_sim_paused,
            server_tps: tps,
            tick_ms_avg,
            island_tick_ms: max_isl_ms,
            online_players: online_players.min(u16::MAX as usize) as u16,
            active_islands: active_islands.min(u16::MAX as usize) as u16,
            open_reports: open_reports.min(u16::MAX as u64) as u16,
            quarantined_islands: g.quarantined_islands.len().min(u16::MAX as usize) as u16,
            slowmode_secs: g.runtime_config.chat_slowmode_secs.min(u16::MAX as u64) as u16,
            trade_enabled: g.runtime_config.eco_trade_enabled,
            debug_overlay_mask: sess.debug_overlay_mask,
            recent_players,
            top_islands,
            recovery_claim_enabled: g.runtime_config.eco_recovery_claim_enabled,
            wilds_regen_secs: g.runtime_config.wilds_regen_secs,
            weather_mode: g.weather_mode,
            current_island_id,
            online_roster,
            reports_inbox,
            invsee: g.active_invsee.get(&uuid).cloned(),
            islands_list,
            selected_island_id,
            selected_island_detail,
            selected_island_snapshots,
            lab_slots,
            lab_guests,
            admin_vault: if role.is_admin() {
                g.admin_vault_summaries.get(&uuid).cloned()
            } else {
                None
            },
        })
    }

    pub fn clear_player_on_logout(&self, host: &mut dyn ServerHost, db: Option<&WorldDb>, uuid: u128) {
        if let Some(player) = host.player(uuid)
            && self.is_in_staff_mode(uuid)
            && let Some(db) = db
        {
            let _ = self.exit_staff_mode(host, db, player, false);
        }
        let now = crate::world_db::unix_now();
        if let Ok(mut g) = self.inner.lock() {
            g.chat_mod.clear_player(uuid);
            g.sessions.remove(&uuid);
            g.cached_inventories.remove(&uuid);
            g.frozen_players.remove(&uuid);
            g.active_invsee.remove(&uuid);
            g.selected_island_id.remove(&uuid);
            g.admin_preset_ids.remove(&uuid);
            g.admin_vault_flags.remove(&uuid);
            g.admin_vault_summaries.remove(&uuid);
            g.founder_entitled.remove(&uuid);
            g.founder_badge_visible.remove(&uuid);
            g.roles.remove(&uuid);
            g.muted_until
                .retain(|_, until| until.is_none_or(|ts| ts > now));
            if g.flushed_guest_inventories.len() > 256 {
                g.flushed_guest_inventories.clear();
            }
            g.player_entity_to_uuid.retain(|_, &mut u| u != uuid);
        }
    }

    /// Enters hybrid `/staff` mode: ACID-saves survival inventory/position/gamemode into SQLite,
    /// wipes active inventory, enables flight & god mode, and isolates player from survival economy.
    pub fn enter_staff_mode(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        player: PlayerRef,
    ) -> Result<(), String> {
        self.enter_staff_mode_with_return(host, db, player, None, true)
    }

    /// Enters hybrid `/staff` mode with an optional explicit survival return target (used when
    /// resuming a recent `/staff` or `Admin Lab` session across reconnects so `staff_saved_state`
    /// always points back to a valid survival location, never `DIM_ADMIN_LAB` or `DIM_WILDS_TRANSIT`).
    pub fn enter_staff_mode_with_return(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        player: PlayerRef,
        return_override: Option<(String, [f64; 3])>,
        notify: bool,
    ) -> Result<(), String> {
        let uuid = player.uuid();
        let uuid_str = crate::format_uuid_dashed(uuid);
        if self.is_in_staff_mode(uuid) {
            return Ok(());
        }

        let (dim_id, pos) = if let Some((override_dim, override_pos)) = return_override
            && override_dim != horizon_baf2_proto::DIM_ADMIN_LAB
            && override_dim != horizon_baf2_proto::DIM_WILDS_TRANSIT
        {
            (override_dim, override_pos)
        } else {
            let live_dim = player
                .dimension(&*host)
                .map(|id| id.to_string())
                .unwrap_or_else(|| horizon_baf2_proto::DIM_ISLANDS.to_owned());
            let live_pos = EntityRef::from(player)
                .position(&*host)
                .unwrap_or([0.5, 65.5, 4.5]);
            if live_dim == horizon_baf2_proto::DIM_ADMIN_LAB
                || live_dim == horizon_baf2_proto::DIM_WILDS_TRANSIT
            {
                (horizon_baf2_proto::DIM_ISLANDS.to_owned(), [0.5, 65.5, 4.5])
            } else {
                (live_dim, live_pos)
            }
        };
        let gm = match player.game_mode(&*host).unwrap_or(GameMode::Survival) {
            GameMode::Creative => "creative",
            GameMode::Adventure => "adventure",
            GameMode::Spectator => "spectator",
            GameMode::Survival => "survival",
        };
        let slots: Vec<SavedStaffSlot> = player
            .inventory_slots(&*host)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(slot, st)| {
                if st.count() == 0 {
                    return None;
                }
                let item_id = st.item().id(&*host);
                Some(SavedStaffSlot {
                    slot,
                    item_id,
                    count: st.count(),
                    damage: st.damage(),
                })
            })
            .collect();

        db.save_staff_state(&SavedStaffState {
            player_uuid: uuid_str,
            dim_id,
            pos,
            gamemode: gm.to_owned(),
            slots,
            saved_at: unix_now(),
        })?;

        // Wipe active survival inventory before granting Staff powers (anti-dupe quarantine!)
        clear_player_inventory(host, player);

        // Grant native Creative-like flight permission (`may_fly = true`) WITHOUT forcing
        // `flying = true` so double-Space toggles flight on/off naturally and landing works.
        if let Some(mut ab) = player.abilities(&*host) {
            ab.may_fly = true;
            ab.invulnerable = true;
            ab.fly_speed = staff_fly_speed_for_tier(1);
            ab.walk_speed = staff_walk_speed_for_tier(1);
            let _ = player.set_abilities(host, ab);
        }

        if let Ok(mut g) = self.inner.lock() {
            let sess = g.sessions.entry(uuid).or_default();
            sess.staff_mode = true;
            sess.flying = true;
            sess.god_mode = true;
            sess.speed_tier = 1;
            g.player_entity_to_uuid.insert(EntityRef::from(player).id(), uuid);
        }
        Self::pacify_mobs_targeting_player(host, player);
        if notify {
            let _ = player.tell(
                host,
                Text::literal(
                    "[Staff] Mode Staff ACTIF — inventaire survie sauvegardé et isolé (drops/trades/quêtes bloqués). Tapez /staff off pour revenir en survie.",
                ),
            );
        }
        Ok(())
    }

    /// Exits hybrid `/staff` mode: clears vanish/fly/god/edit-override, wipes staff inventory,
    /// and atomically restores survival inventory, gamemode, and position from `staff_saved_state`.
    pub fn exit_staff_mode(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        player: PlayerRef,
        notify: bool,
    ) -> Result<(), String> {
        let uuid = player.uuid();
        let uuid_str = crate::format_uuid_dashed(uuid);

        // Safety invariant: NEVER wipe a survival player's inventory if they are not actually
        // in quarantined `/staff` / Admin Lab mode and have no saved state in SQLite!
        let in_quarantine = self.is_quarantined_staff(uuid);
        let has_saved = db.has_staff_state(&uuid_str);
        if !in_quarantine && !has_saved {
            if notify {
                let _ = player.tell(
                    host,
                    Text::literal("[Staff] Vous n'êtes pas actuellement en mode /staff ni dans l'Admin Lab."),
                );
            }
            return Ok(());
        }

        let _ = player.hide(host, None);
        clear_player_inventory(host, player);

        let restored = db.take_staff_state(&uuid_str)?;
        let target_gm = match restored.as_ref().map(|r| r.gamemode.as_str()) {
            Some("adventure") => GameMode::Adventure,
            _ => GameMode::Survival,
        };
        let _ = player.set_game_mode(host, target_gm);
        if let Some(mut ab) = player.abilities(&*host) {
            ab.invulnerable = false;
            ab.flying = false;
            ab.may_fly = false;
            ab.instabuild = false;
            ab.may_build = true;
            ab.fly_speed = 0.05;
            ab.walk_speed = staff_walk_speed_for_tier(1);
            let _ = player.set_abilities(host, ab);
        }

        if let Some(saved) = restored {
            for s in &saved.slots {
                if let Some(mut st) = crate::make_stack(&*host, &s.item_id, s.count.clamp(1, 64)) {
                    if s.damage > 0 {
                        st.set_damage(s.damage);
                    }
                    let _ = player.set_inventory_slot(host, s.slot, Some(st));
                }
            }
            let _ = EntityRef::from(player).teleport_to_level(
                host,
                &saved.dim_id,
                saved.pos,
                Some([0.0, 0.0]),
            );
        }

        if let Ok(mut g) = self.inner.lock()
            && let Some(sess) = g.sessions.get_mut(&uuid)
        {
            sess.staff_mode = false;
            sess.vanished = false;
            sess.flying = false;
            sess.god_mode = false;
            sess.speed_tier = 1;
            sess.edit_override_until = None;
            sess.edit_override_reason = None;
            sess.in_admin_lab = false;
            sess.lab_zone = None;
        }

        if notify {
            let _ = player.tell(
                host,
                Text::literal("[Staff] Mode Staff DÉSACTIVÉ — inventaire survie et position restaurés."),
            );
        }
        Ok(())
    }

    /// Crash-safe login inventory & gamemode recovery: if the server crashed while `player` was in
    /// `/staff` or `Admin Lab` mode, wipes any leftover Lab/Creative items and restores their saved
    /// survival inventory & gamemode WITHOUT blindly teleporting to stale old-slot coordinates.
    /// Returns the consumed `SavedStaffState` so login routing can use its survival fallback safely.
    pub fn recover_survival_inventory_on_login(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        player: PlayerRef,
    ) -> Option<SavedStaffState> {
        let uuid = player.uuid();
        let uuid_str = crate::format_uuid_dashed(uuid);
        if !db.has_staff_state(&uuid_str) {
            return None;
        }
        let _ = player.hide(host, None);
        clear_player_inventory(host, player);
        let restored = db.take_staff_state(&uuid_str).ok().flatten();
        let target_gm = match restored.as_ref().map(|r| r.gamemode.as_str()) {
            Some("adventure") => GameMode::Adventure,
            _ => GameMode::Survival,
        };
        let _ = player.set_game_mode(host, target_gm);
        if let Some(mut ab) = player.abilities(&*host) {
            ab.invulnerable = false;
            ab.flying = false;
            ab.may_fly = false;
            ab.instabuild = false;
            ab.may_build = true;
            ab.fly_speed = 0.05;
            ab.walk_speed = staff_walk_speed_for_tier(1);
            let _ = player.set_abilities(host, ab);
        }
        if let Some(ref saved) = restored {
            for s in &saved.slots {
                if let Some(mut st) = crate::make_stack(&*host, &s.item_id, s.count.clamp(1, 64)) {
                    if s.damage > 0 {
                        st.set_damage(s.damage);
                    }
                    let _ = player.set_inventory_slot(host, s.slot, Some(st));
                }
            }
        }
        if let Ok(mut g) = self.inner.lock()
            && let Some(sess) = g.sessions.get_mut(&uuid)
        {
            sess.staff_mode = false;
            sess.vanished = false;
            sess.flying = false;
            sess.god_mode = false;
            sess.speed_tier = 1;
            sess.edit_override_until = None;
            sess.edit_override_reason = None;
            sess.in_admin_lab = false;
            sess.lab_zone = None;
        }
        restored
    }

    /// Crash-safe login recovery: if the server crashed while `player` was in `/staff` mode,
    /// immediately restores their saved survival inventory & gamemode on next login.
    pub fn recover_on_login_if_needed(&self, host: &mut dyn ServerHost, db: &WorldDb, player: PlayerRef) {
        if self
            .recover_survival_inventory_on_login(host, db, player)
            .is_some()
        {
            let _ = player.tell(
                host,
                Text::literal(
                    "[Staff] Reprise après redémarrage : votre inventaire survie sauvegardé a été restauré automatiquement.",
                ),
            );
        }
    }

    pub fn toggle_fly(&self, host: &mut dyn ServerHost, player: PlayerRef) -> bool {
        let mut ok = true;
        let uuid = player.uuid();
        if !self.is_quarantined_staff(uuid) {
            let _ = player.tell(
                host,
                Text::literal("[Staff] Activez d'abord /staff ou entrez dans l'Admin Lab pour utiliser /fly."),
            );
            ok = false;
        }
        if !ok {
            return false;
        }
        let Some(mut ab) = player.abilities(&*host) else {
            return false;
        };
        let next = !ab.may_fly;
        ab.may_fly = next;
        // Native Creative behavior: turning flight permission ON lets double-Space take off and
        // land cleanly; turning it OFF immediately grounds the player.
        if !next {
            ab.flying = false;
        }
        let _ = player.set_abilities(host, ab);
        if let Ok(mut g) = self.inner.lock() {
            g.sessions.entry(uuid).or_default().flying = next;
        }
        let _ = player.tell(
            host,
            Text::literal(if next {
                "[Staff] Vol Créatif ACTIVÉ (double-Espace pour voler ou atterrir)."
            } else {
                "[Staff] Vol DÉSACTIVÉ."
            }),
        );
        next
    }

    pub fn toggle_god(&self, host: &mut dyn ServerHost, player: PlayerRef) -> bool {
        let uuid = player.uuid();
        if !self.is_quarantined_staff(uuid) {
            let _ = player.tell(
                host,
                Text::literal("[Staff] Activez d'abord /staff ou entrez dans l'Admin Lab pour utiliser /god."),
            );
            return false;
        }
        let Some(mut ab) = player.abilities(&*host) else {
            return false;
        };
        let next = !ab.invulnerable;
        ab.invulnerable = next;
        let _ = player.set_abilities(host, ab);
        if let Ok(mut g) = self.inner.lock() {
            g.sessions.entry(uuid).or_default().god_mode = next;
        }
        if next {
            Self::pacify_mobs_targeting_player(host, player);
        }
        let _ = player.tell(
            host,
            Text::literal(if next {
                "[Staff] Mode Invulnérable (God) ACTIVÉ."
            } else {
                "[Staff] Mode Invulnérable (God) DÉSACTIVÉ."
            }),
        );
        next
    }

    pub fn toggle_vanish(&self, host: &mut dyn ServerHost, player: PlayerRef) -> bool {
        let uuid = player.uuid();
        let next = {
            let mut g = self.inner.lock().unwrap();
            let sess = g.sessions.entry(uuid).or_default();
            sess.vanished = !sess.vanished;
            sess.vanished
        };
        let _ = player.hide(host, if next { Some(2) } else { None });
        let _ = player.tell(
            host,
            Text::literal(if next {
                "[Staff] Vanish ACTIVÉ — invisible pour les joueurs (visible Staff uniquement)."
            } else {
                "[Staff] Vanish DÉSACTIVÉ — à nouveau visible de tous."
            }),
        );
        next
    }

    /// Returns the active Staff speed tier (`1`, `2`, or `4`) when the player is in `/staff`
    /// or inside the Admin Lab so physics ticks never fight Staff speed boosts.
    pub fn staff_speed_tier(&self, uuid: u128) -> Option<u8> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).filter(|s| s.staff_mode || s.in_admin_lab).map(|s| s.speed_tier.max(1)))
    }

    /// Re-enforces active Staff / Admin Lab abilities (`may_fly`, `invulnerable`, `fly_speed`,
    /// `walk_speed`) while **strictly preserving `ab.flying`** whenever `want_fly` is true so
    /// native Creative double-Space takeoff/landing works seamlessly without server snap-back!
    pub fn enforce_staff_abilities(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let uuid = player.uuid();
        let sess_opt = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(&uuid).cloned());
        let Some(sess) = sess_opt else {
            return;
        };
        if !sess.staff_mode && !sess.in_admin_lab {
            return;
        }
        let want_fly = sess.flying || sess.in_admin_lab;
        let want_god = sess.god_mode || sess.in_admin_lab;
        let fly_speed = staff_fly_speed_for_tier(sess.speed_tier);
        let walk_speed = staff_walk_speed_for_tier(sess.speed_tier);
        if let Some(mut ab) = player.abilities(&*host)
            && reconcile_staff_abilities(&mut ab, want_fly, want_god, fly_speed, walk_speed)
        {
            let _ = player.set_abilities(host, ab);
        }
    }

    /// Emergency mid-air catch used exclusively when rescuing a Staff member from the void (`y < 10`).
    pub fn rescue_staff_flight(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let uuid = player.uuid();
        let tier = self.staff_speed_tier(uuid).unwrap_or(1);
        if let Some(mut ab) = player.abilities(&*host) {
            ab.may_fly = true;
            ab.flying = true;
            ab.invulnerable = true;
            ab.fly_speed = staff_fly_speed_for_tier(tier);
            ab.walk_speed = staff_walk_speed_for_tier(tier);
            let _ = player.set_abilities(host, ab);
        }
    }

    pub fn set_speed(&self, host: &mut dyn ServerHost, player: PlayerRef, tier: u8) -> bool {
        let uuid = player.uuid();
        if !self.is_quarantined_staff(uuid) {
            let _ = player.tell(
                host,
                Text::literal("[Staff] Activez /staff ou entrez dans l'Admin Lab pour changer /speed."),
            );
            return false;
        }
        let clamped = match tier {
            4.. => 4,
            2..=3 => 2,
            _ => 1,
        };
        let fly_speed = staff_fly_speed_for_tier(clamped);
        let walk_speed = staff_walk_speed_for_tier(clamped);
        if let Some(mut ab) = player.abilities(&*host) {
            ab.fly_speed = fly_speed;
            ab.walk_speed = walk_speed;
            let _ = player.set_abilities(host, ab);
        }
        if let Ok(mut g) = self.inner.lock() {
            g.sessions.entry(uuid).or_default().speed_tier = clamped;
        }
        let _ = player.tell(
            host,
            Text::literal(format!("[Staff] Vitesse de déplacement & vol réglée à ×{clamped}.")),
        );
        true
    }

    pub fn toggle_edit_override(
        &self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        reason: &str,
        snapshot_pinned: bool,
    ) -> bool {
        let uuid = player.uuid();
        let now = unix_now();
        let active = {
            let mut g = self.inner.lock().unwrap();
            let sess = g.sessions.entry(uuid).or_default();
            if sess.edit_override_until.is_some_and(|u| u > now) {
                sess.edit_override_until = None;
                sess.edit_override_reason = None;
                false
            } else {
                sess.edit_override_until = Some(now + EDIT_OVERRIDE_TTL_SECS);
                sess.edit_override_reason = Some(reason.trim().to_owned());
                true
            }
        };
        let _ = player.tell(
            host,
            Text::literal(if active {
                if snapshot_pinned {
                    format!(
                        "[Admin] Edit-Override ACTIVÉ pour 10 min (motif: {}). Snapshot pré-intervention épinglé.",
                        reason.trim()
                    )
                } else {
                    format!(
                        "[Admin] Edit-Override ACTIVÉ pour 10 min (motif: {}).",
                        reason.trim()
                    )
                }
            } else {
                "[Admin] Edit-Override DÉSACTIVÉ.".into()
            }),
        );
        active
    }

    pub fn broadcast_staff_chat(&self, host: &mut dyn ServerHost, sender_name: &str, role: StaffRole, msg: &str) {
        let line = format!("[StaffChat · {}] {}: {}", role.as_str().to_uppercase(), sender_name, msg.trim());
        log::info!(
            target: "minefactory_staff_chat",
            "{}",
            serde_json::json!({
                "stream": "staff_chat",
                "sender": sender_name,
                "role": role.as_str(),
                "message": msg.trim(),
                "ts": unix_now(),
            })
        );
        let players = host.players().server_players();
        for p in players {
            let hp = p.permission_level(&*host).unwrap_or(0);
            if self.effective_role(p.uuid(), hp).is_staff() {
                let _ = p.tell(host, Text::literal(line.clone()));
            }
        }
    }

    pub fn send_invsee_report(&self, host: &mut dyn ServerHost, viewer: PlayerRef, target: PlayerRef) {
        let tname = target.name(&*host).unwrap_or_else(|| "Joueur".into());
        let slots = target.inventory_slots(&*host).unwrap_or_default();
        let mut items: Vec<String> = Vec::new();
        for (idx, st) in slots {
            if st.count() > 0 {
                let id = st.item().id(&*host);
                items.push(format!("#{idx}:{id}×{}", st.count()));
            }
        }
        let header = format!("[InvSee · {tname}] {} slot(s) occupé(s) :", items.len());
        let _ = viewer.tell(host, Text::literal(header));
        if items.is_empty() {
            let _ = viewer.tell(host, Text::literal("  (inventaire vide)"));
        } else {
            for chunk in items.chunks(6) {
                let _ = viewer.tell(host, Text::literal(format!("  {}", chunk.join(" | "))));
            }
        }
    }

    pub fn snapshot_island_to_history(
        history: Option<&IslandHistoryDb>,
        db: &WorldDb,
        island_id: &str,
        pin_kind: Option<&str>,
        note: &str,
    ) -> Result<i64, String> {
        let Some(hist) = history else {
            return Err("island_history.sqlite indisponible".into());
        };
        let voxel_blob = db
            .load_island_voxel_blob(island_id)?
            .ok_or_else(|| format!("Aucun blob voxel enregistré pour l'île {island_id}"))?;
        let state_json = db
            .load_island_state_blob(island_id)?
            .unwrap_or_else(|| "{}".into());
        let block_count = crate::island_store::decode_voxel_snapshot_gzip(&voxel_blob)
            .map(|s| s.block_count())
            .unwrap_or(0);
        let now = unix_now();
        match pin_kind {
            Some(kind) => {
                hist.record_pinned_snapshot(island_id, kind, note, &voxel_blob, &state_json, block_count, now)
            }
            None => hist.record_rolling_snapshot(island_id, &voxel_blob, &state_json, block_count, now),
        }
    }
}

pub fn clear_player_inventory(host: &mut dyn ServerHost, player: PlayerRef) {
    // P0-15: Close any open container/inventory & return cursor `carried` stack into slots first
    // so Creative/Staff items held on the mouse cursor can never survive inventory clearing!
    host.close_menu(player.uuid());
    for slot in 0u32..41 {
        let _ = player.set_inventory_slot(host, slot, None);
    }
}

/// Authoritative Staff creative fly speed for speed tier `1` / `2` / `4`.
pub fn staff_fly_speed_for_tier(tier: u8) -> f32 {
    match tier {
        4.. => 0.20,
        2..=3 => 0.10,
        _ => 0.05,
    }
}

/// Authoritative Staff walk speed for speed tier `1` / `2` / `4` (`0.128` matches Minefactory base walk speed).
pub fn staff_walk_speed_for_tier(tier: u8) -> f32 {
    match tier {
        4.. => 0.28,
        2..=3 => 0.19,
        _ => crate::MF_WALK_SPEED_F32,
    }
}

/// Pure reconciliation of Staff abilities that preserves native Creative flight behavior:
/// - Sets `ab.may_fly = want_fly` and `ab.invulnerable = want_god`.
/// - **NEVER forces `ab.flying = true`** when `want_fly` is true, so double-Space takeoff & landing
///   work natively without server snap-back.
/// - Only clears `ab.flying = false` when flight permission is turned OFF (`!want_fly`).
///
/// Returns `true` iff any ability field changed and needs `player.set_abilities`.
pub fn reconcile_staff_abilities(
    ab: &mut mod_api::PlayerAbilities,
    want_fly: bool,
    want_god: bool,
    fly_speed: f32,
    walk_speed: f32,
) -> bool {
    reconcile_staff_ability_fields(
        &mut ab.may_fly,
        &mut ab.flying,
        &mut ab.invulnerable,
        &mut ab.fly_speed,
        &mut ab.walk_speed,
        want_fly,
        want_god,
        fly_speed,
        walk_speed,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn reconcile_staff_ability_fields(
    may_fly: &mut bool,
    flying: &mut bool,
    invulnerable: &mut bool,
    cur_fly_speed: &mut f32,
    cur_walk_speed: &mut f32,
    want_fly: bool,
    want_god: bool,
    fly_speed: f32,
    walk_speed: f32,
) -> bool {
    let mut dirty = false;
    if *may_fly != want_fly {
        *may_fly = want_fly;
        dirty = true;
    }
    if !want_fly && *flying {
        *flying = false;
        dirty = true;
    }
    if *invulnerable != want_god {
        *invulnerable = want_god;
        dirty = true;
    }
    if (*cur_fly_speed - fly_speed).abs() > 0.002 {
        *cur_fly_speed = fly_speed;
        dirty = true;
    }
    if (*cur_walk_speed - walk_speed).abs() > 0.002 {
        *cur_walk_speed = walk_speed;
        dirty = true;
    }
    dirty
}

pub fn parse_uuid_u128(raw: &str) -> Option<u128> {
    let hex: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

/// Minimal RFC3339 (`YYYY-MM-DDTHH:MM:SSZ` or `+00:00`) parser to Unix seconds without extra crates.
pub fn parse_rfc3339_unix(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let min: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_profile_extracts_and_strips_all_mf_properties() {
        let rt = StaffRuntime::default();
        let uid = 0x1234_5678_u128;
        let mut props = vec![
            ProfileProperty::new("textures".into(), "skin-payload".into(), Some("sig".into())),
            ProfileProperty::new("mf_role".into(), "admin".into(), None),
            ProfileProperty::new("mf_is_guest".into(), "false".into(), None),
            ProfileProperty::new("mf_muted_until".into(), "2030-01-01T00:00:00Z".into(), None),
            ProfileProperty::new("mf_eco_frozen".into(), "true".into(), None),
            ProfileProperty::new("mf_founder_entitled".into(), "true".into(), None),
            ProfileProperty::new("mf_founder_badge".into(), "true".into(), None),
            ProfileProperty::new("mf_coop_code".into(), "  mf-9a2x  ".into(), None),
        ];
        rt.on_login_profile(uid, &mut props);

        // Every `mf_*` property MUST be stripped while preserving `textures`
        assert_eq!(props.len(), 1);
        assert_eq!(props[0].name, "textures");
        assert_eq!(rt.effective_role(uid, 0), StaffRole::Admin);
        assert_eq!(rt.effective_permission(uid, 0), 4);
        assert!(rt.is_eco_frozen(uid));
        assert!(rt.is_founder_entitled(uid));
        assert!(rt.has_founder_badge_visible(uid));
        assert!(rt.set_founder_badge_visible(uid, false));
        assert!(!rt.has_founder_badge_visible(uid));
        assert_eq!(rt.take_pending_coop_code(uid).as_deref(), Some("MF-9A2X"));
        assert_eq!(rt.take_pending_coop_code(uid), None);
        assert!(rt.inner.lock().unwrap().muted_until.contains_key(&uid));
    }

    #[test]
    fn staff_saved_state_and_island_quarantine_persist_acid() {
        let dir = std::env::temp_dir().join(format!("baf2-staff-test-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).unwrap();

        let uid = "00000000-0000-4000-8000-000000000001";
        let (isl, _) = db.ensure_player_island(uid, "AdminTest").unwrap();

        let saved = SavedStaffState {
            player_uuid: uid.into(),
            dim_id: "minecraft:overworld".into(),
            pos: [12.5, 65.0, -4.5],
            gamemode: "survival".into(),
            slots: vec![SavedStaffSlot {
                slot: 0,
                item_id: "baf2:wrench".into(),
                count: 1,
                damage: 0,
            }],
            saved_at: unix_now(),
        };
        db.save_staff_state(&saved).unwrap();
        assert!(db.has_staff_state(uid));
        let loaded = db.take_staff_state(uid).unwrap().unwrap();
        assert_eq!(loaded.slots.len(), 1);
        assert_eq!(loaded.slots[0].item_id, "baf2:wrench");
        assert!(!db.has_staff_state(uid));

        db.set_island_quarantine(&isl.island_id, true, "AdminTest", "Enquête dupe")
            .unwrap();
        let q = db.list_quarantined_islands().unwrap();
        assert_eq!(q.get(&isl.island_id).map(String::as_str), Some("Enquête dupe"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconcile_staff_abilities_preserves_native_creative_flight_toggle() {
        let mut may_fly = false;
        let mut flying = false;
        let mut invulnerable = false;
        let mut fly_speed = 0.05f32;
        let mut walk_speed = crate::MF_WALK_SPEED_F32;

        // Enabling fly grants `may_fly` without forcing `flying = true` (player stays grounded until double-Space)
        let dirty = reconcile_staff_ability_fields(
            &mut may_fly,
            &mut flying,
            &mut invulnerable,
            &mut fly_speed,
            &mut walk_speed,
            true,
            true,
            staff_fly_speed_for_tier(1),
            staff_walk_speed_for_tier(1),
        );
        assert!(dirty);
        assert!(may_fly);
        assert!(!flying, "must NOT force flying=true so double-Space landing works");
        assert!(invulnerable);

        // Subsequent tick while grounded does NOT re-send packet or force flying
        assert!(!reconcile_staff_ability_fields(
            &mut may_fly,
            &mut flying,
            &mut invulnerable,
            &mut fly_speed,
            &mut walk_speed,
            true,
            true,
            staff_fly_speed_for_tier(1),
            staff_walk_speed_for_tier(1),
        ));
        assert!(!flying);

        // Player double-Spaces to take off (`flying = true`): reconciliation keeps `flying = true`
        flying = true;
        assert!(!reconcile_staff_ability_fields(
            &mut may_fly,
            &mut flying,
            &mut invulnerable,
            &mut fly_speed,
            &mut walk_speed,
            true,
            true,
            staff_fly_speed_for_tier(1),
            staff_walk_speed_for_tier(1),
        ));
        assert!(flying);

        // Speed tier 4 updates both fly_speed and walk_speed cleanly while preserving `flying`
        assert!(reconcile_staff_ability_fields(
            &mut may_fly,
            &mut flying,
            &mut invulnerable,
            &mut fly_speed,
            &mut walk_speed,
            true,
            true,
            staff_fly_speed_for_tier(4),
            staff_walk_speed_for_tier(4),
        ));
        assert!((fly_speed - 0.20).abs() < 1e-4);
        assert!((walk_speed - 0.28).abs() < 1e-4);
        assert!(flying);

        // Turning fly permission OFF grounds the player cleanly
        assert!(reconcile_staff_ability_fields(
            &mut may_fly,
            &mut flying,
            &mut invulnerable,
            &mut fly_speed,
            &mut walk_speed,
            false,
            false,
            staff_fly_speed_for_tier(1),
            staff_walk_speed_for_tier(1),
        ));
        assert!(!may_fly);
        assert!(!flying);
        assert!(!invulnerable);
    }
}
