//! Acid SQLite WAL persistence (`baf2-world.sqlite`) for Minefactory Multiplayer (`ADR-0003`).
//!
//! Single Source of Truth owned exclusively by `horizon-baf2-server`:
//! - `islands` (2D spiral grid by `island_id`, per-island Core Tier, power, quests, privacy)
//! - `island_members` (Owner / Co-op membership & anti-grief authorization)
//! - `island_coop_invites` (expiring Co-op invite codes)
//! - `island_state_blobs` (atomic per-island machine/reactor/silo JSON state)
//! - `player_prefs` (home/active island, tutorials, PvP opt-in, last seen)
//! - `recovery_chests` (non-starter surplus items from atomic Guest -> Account merges)
//! - `trade_ledger` (atomic P2P trade audit trail)
//! - `world_meta` (schema version, Wilds regen timestamp, atomic world snapshot migration)

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[allow(dead_code)]
pub const ISLAND_GRID_SPACING: i32 = horizon_baf2_proto::ISLAND_CELL_SIZE;
pub const MAX_OFFLINE_CATCHUP_SECS: u64 = 8 * 3600;
/// Maximum total members (owner + co-op) permitted per island (`P0-23`).
pub const MAX_ISLAND_COOP_MEMBERS: usize = 8;

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    Owner,
    Coop,
}

impl MemberRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Coop => "coop",
        }
    }

    pub fn from_db(s: &str) -> Option<Self> {
        match s {
            "owner" => Some(Self::Owner),
            "coop" => Some(Self::Coop),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldIslandRow {
    pub island_id: String,
    pub grid_x: i32,
    pub grid_z: i32,
    pub owner_uuid: String,
    pub name: String,
    pub core_tier: u32,
    pub starwright_stage: u32,
    pub starwright_done: u32,
    pub star_forge_deliveries: u32,
    pub power: f64,
    pub is_sandbox: bool,
    pub allow_visitors: bool,
    #[serde(default)]
    pub access_mode: horizon_baf2_proto::IslandAccessMode,
    #[serde(default)]
    pub icon_item: String,
    #[serde(default)]
    pub tagline: String,
    pub expanded_tier: u32,
    pub has_relevant_data: bool,
    pub last_active_at: i64,
}

impl WorldIslandRow {
    #[allow(dead_code)]
    pub fn origin(&self) -> [i32; 3] {
        [
            self.grid_x * ISLAND_GRID_SPACING,
            64,
            self.grid_z * ISLAND_GRID_SPACING,
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IslandMemberRow {
    pub island_id: String,
    pub player_uuid: String,
    pub display_name: String,
    pub role: MemberRole,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LeaderboardRow {
    pub island_id: String,
    pub name: String,
    #[serde(default)]
    pub icon_item: String,
    #[serde(default)]
    pub tagline: String,
    pub owner_uuid: String,
    pub owner_name: String,
    pub core_tier: u32,
    pub star_forge_deliveries: u32,
    pub power: f64,
    pub member_count: u32,
    pub allow_visitors: bool,
    #[serde(default)]
    pub access_mode: horizon_baf2_proto::IslandAccessMode,
    pub grid_x: i32,
    pub grid_z: i32,
}

/// Persisted slot inside a per-profile player inventory (`player_island_inventories`, `ADR-0021`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedProfileSlot {
    pub slot: u32,
    pub item_id: String,
    pub count: u32,
    #[serde(default)]
    pub damage: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInventoryRecord {
    pub slots: Vec<SavedProfileSlot>,
    pub starter_kit_granted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandInviteRow {
    pub code: String,
    pub island_id: String,
    pub uses_count: u32,
    pub max_uses: u32,
    pub expires_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerIslandSummaryRow {
    pub island: WorldIslandRow,
    pub role: MemberRole,
    pub owner_name: String,
    pub member_count: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecoveryItem {
    pub item_id: String,
    pub count: u32,
}

/// What a player carried when they died, with the wear a [`RecoveryItem`] leaves out. Rows saved
/// before wear was kept read as unworn.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CarriedItem {
    #[serde(flatten)]
    pub item: RecoveryItem,
    #[serde(default)]
    pub damage: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecoveryChestRow {
    pub id: i64,
    pub target_player_uuid: String,
    pub target_island_id: Option<String>,
    pub source_guest_uuid: String,
    pub items: Vec<RecoveryItem>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GuestInspection {
    pub guest_uuid: String,
    pub exists: bool,
    pub has_relevant_data: bool,
    pub island_id: Option<String>,
    pub island_name: Option<String>,
    pub core_tier: u32,
    pub target_has_island: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestMergeStrategy {
    PromoteInPlace,
    TransferIsland,
    /// Adopts the Guest's island as a new independent profile slot when the target has `< 3` owned islands (`ADR-0021`).
    AdoptAsNewSlot,
    SurplusToRecovery,
    ReplaceTarget,
    DiscardGuest,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GuestMergeOutcome {
    pub strategy_applied: GuestMergeStrategy,
    pub guest_uuid: String,
    pub target_uuid: String,
    pub active_island_id: Option<String>,
    pub recovered_items_count: usize,
    pub guest_deleted: bool,
    pub playerdata_removed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TradeLedgerEntry {
    pub trade_id: String,
    pub player_a_uuid: String,
    pub player_b_uuid: String,
    pub items_a: Vec<RecoveryItem>,
    pub items_b: Vec<RecoveryItem>,
    pub status: String,
    pub created_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct WorldStatsSummary {
    pub islands_total: u32,
    pub members_total: u32,
    pub weekly_active_players: u32,
    pub total_players_seen: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlayerProgressionRow {
    pub has_island: bool,
    pub island_name: Option<String>,
    pub core_tier: u32,
    pub star_forge_deliveries: u32,
    pub completed_quests: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerPrefsRow {
    pub tutorial_dismissed: bool,
    pub quest_guide_disabled: bool,
    pub welcomed: bool,
    pub pvp_opt_in: bool,
    pub auto_step: bool,
    pub dynamic_render_distance: bool,
    /// Persisted Wilds minimap mode (`0 = Compact/Réduite` default, `1 = Normal`, `2 = Dezoom`).
    #[serde(default)]
    pub wilds_minimap_mode: u8,
}

impl Default for PlayerPrefsRow {
    fn default() -> Self {
        Self {
            tutorial_dismissed: false,
            quest_guide_disabled: false,
            welcomed: false,
            pvp_opt_in: true,
            auto_step: true,
            dynamic_render_distance: true,
            wilds_minimap_mode: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerPrefsPatch {
    pub tutorial_dismissed: Option<bool>,
    pub quest_guide_disabled: Option<bool>,
    pub welcomed: Option<bool>,
    pub pvp_opt_in: Option<bool>,
    pub auto_step: Option<bool>,
    pub dynamic_render_distance: Option<bool>,
    pub wilds_minimap_mode: Option<u8>,
}

/// Persisted last safe world location for seamless return across restarts, deploys,
/// WASM update reloads, crash recoveries, and normal reconnects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerLastLocation {
    pub player_uuid: String,
    pub dim_id: String,
    pub pos: [f64; 3],
    pub rot: [f32; 2],
    /// Island ID when standing inside `DIM_ISLANDS` (`minecraft:overworld`).
    pub island_id: Option<String>,
    /// Anchor-relative `(dx, dz)` offset on `island_id` so dynamic slot relocation stays exact.
    pub rel_xz: Option<[f64; 2]>,
    /// Active Wilds seed when inside `The Wilds` (or Wilds transit) to validate terrain match.
    pub wilds_seed: Option<i64>,
    /// Last Wilds biome index (`0..=6`) for safe biome fallback across 3h Wilds rotations.
    pub wilds_biome: Option<u8>,
    /// True when the player was actively in quarantined `/staff` mode (including Admin Lab).
    pub was_staff_mode: bool,
    /// Optional Admin Lab zone key (`hub`, `sandbox`, `clone`, `arena`, `showroom`, `economy`).
    pub lab_zone: Option<String>,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct WorldDb {
    conn: Arc<Mutex<Connection>>,
    /// Dedicated WAL read-only connection used by RPC/metrics/leaderboard queries so background
    /// reads never contend with game-tick write transactions (`P1-10`).
    ro_conn: Arc<Mutex<Connection>>,
    db_path: PathBuf,
    member_role_cache:
        Arc<std::sync::RwLock<std::collections::HashMap<(String, String), Option<MemberRole>>>>,
}

/// Compact payload for batching the periodic 60s island logic-state checkpoint into 1 SQLite tx.
pub struct LogicCheckpointRow<'a> {
    pub island_id: &'a str,
    pub state_json: &'a str,
    pub core_tier: u32,
    pub starwright_stage: u32,
    pub starwright_done: u32,
    pub star_forge_deliveries: u32,
    pub power: f64,
    pub expanded_tier: u32,
    pub has_relevant_data: bool,
}

impl WorldDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let db_path = path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("create world db dir: {e}"))?;
        }
        let conn = Connection::open(&db_path).map_err(|e| format!("open baf2-world.sqlite: {e}"))?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS world_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS islands (
                island_id TEXT PRIMARY KEY,
                grid_x INTEGER NOT NULL,
                grid_z INTEGER NOT NULL,
                owner_uuid TEXT NOT NULL,
                name TEXT NOT NULL,
                core_tier INTEGER NOT NULL DEFAULT 1,
                starwright_stage INTEGER NOT NULL DEFAULT 1,
                starwright_done INTEGER NOT NULL DEFAULT 0,
                star_forge_deliveries INTEGER NOT NULL DEFAULT 0,
                power REAL NOT NULL DEFAULT 0.0,
                is_sandbox INTEGER NOT NULL DEFAULT 0,
                allow_visitors INTEGER NOT NULL DEFAULT 1,
                core_delivered_json TEXT NOT NULL DEFAULT '{}',
                quest_counts_json TEXT NOT NULL DEFAULT '{}',
                quest_completed_json TEXT NOT NULL DEFAULT '[]',
                expanded_tier INTEGER NOT NULL DEFAULT 1,
                has_relevant_data INTEGER NOT NULL DEFAULT 0,
                last_active_at INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                UNIQUE(grid_x, grid_z)
            );

            CREATE TABLE IF NOT EXISTS island_members (
                island_id TEXT NOT NULL REFERENCES islands(island_id) ON DELETE CASCADE,
                player_uuid TEXT NOT NULL,
                display_name TEXT NOT NULL,
                role TEXT NOT NULL CHECK(role IN ('owner', 'coop')),
                joined_at INTEGER NOT NULL,
                PRIMARY KEY (island_id, player_uuid)
            );
            CREATE INDEX IF NOT EXISTS idx_island_members_player ON island_members(player_uuid);

            CREATE TABLE IF NOT EXISTS island_coop_invites (
                invite_code TEXT PRIMARY KEY,
                island_id TEXT NOT NULL REFERENCES islands(island_id) ON DELETE CASCADE,
                created_by TEXT NOT NULL,
                expires_at INTEGER NOT NULL,
                max_uses INTEGER NOT NULL DEFAULT 1,
                uses_count INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS island_state_blobs (
                island_id TEXT PRIMARY KEY REFERENCES islands(island_id) ON DELETE CASCADE,
                state_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS island_voxel_blobs (
                island_id TEXT PRIMARY KEY REFERENCES islands(island_id) ON DELETE CASCADE,
                voxel_blob BLOB NOT NULL,
                block_count INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS player_prefs (
                player_uuid TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                home_island_id TEXT,
                active_island_id TEXT,
                tutorial_dismissed INTEGER NOT NULL DEFAULT 0,
                quest_guide_disabled INTEGER NOT NULL DEFAULT 0,
                welcomed INTEGER NOT NULL DEFAULT 0,
                pvp_opt_in INTEGER NOT NULL DEFAULT 1,
                auto_step INTEGER NOT NULL DEFAULT 1,
                dynamic_render_distance INTEGER NOT NULL DEFAULT 1,
                last_seen_at INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS recovery_chests (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                target_player_uuid TEXT NOT NULL,
                target_island_id TEXT,
                source_guest_uuid TEXT NOT NULL,
                items_json TEXT NOT NULL,
                claimed_at INTEGER,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_recovery_target ON recovery_chests(target_player_uuid, claimed_at);

            CREATE TABLE IF NOT EXISTS trade_ledger (
                trade_id TEXT PRIMARY KEY,
                player_a_uuid TEXT NOT NULL,
                player_b_uuid TEXT NOT NULL,
                items_a_json TEXT NOT NULL,
                items_b_json TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                completed_at INTEGER
            );

            CREATE TABLE IF NOT EXISTS player_achievements (
                player_uuid TEXT NOT NULL,
                achievement_id TEXT NOT NULL,
                unlocked_at INTEGER NOT NULL,
                PRIMARY KEY (player_uuid, achievement_id)
            );
            CREATE INDEX IF NOT EXISTS idx_player_achievements_player ON player_achievements(player_uuid);

            CREATE TABLE IF NOT EXISTS player_ignores (
                player_uuid TEXT NOT NULL,
                ignored_uuid TEXT NOT NULL,
                ignored_name TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (player_uuid, ignored_uuid)
            );
            CREATE INDEX IF NOT EXISTS idx_player_ignores_player ON player_ignores(player_uuid);

            CREATE TABLE IF NOT EXISTS pending_death_restores (
                player_uuid TEXT PRIMARY KEY,
                was_pvp INTEGER NOT NULL DEFAULT 0,
                items_json TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS combat_log_penalties (
                player_uuid TEXT PRIMARY KEY,
                expires_at INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );

            -- Schema v11 (`ADR-0018`): Staff quarantine saved survival state, island quarantine, in-game reports
            CREATE TABLE IF NOT EXISTS staff_saved_state (
                player_uuid TEXT PRIMARY KEY,
                dim_id TEXT NOT NULL,
                pos_x REAL NOT NULL,
                pos_y REAL NOT NULL,
                pos_z REAL NOT NULL,
                gamemode TEXT NOT NULL DEFAULT 'survival',
                inventory_json TEXT NOT NULL,
                saved_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS island_quarantine (
                island_id TEXT PRIMARY KEY REFERENCES islands(island_id) ON DELETE CASCADE,
                reason TEXT NOT NULL,
                actor TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS in_game_reports (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                reporter_uuid TEXT NOT NULL,
                reporter_name TEXT NOT NULL,
                target_uuid TEXT,
                target_name TEXT NOT NULL,
                reason TEXT NOT NULL,
                chat_evidence_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL DEFAULT 'open',
                claimed_by TEXT,
                resolution_note TEXT,
                resolved_at INTEGER,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS admin_plots (
                plot_id TEXT PRIMARY KEY,
                owner_uuid TEXT NOT NULL,
                label TEXT NOT NULL,
                preset TEXT NOT NULL DEFAULT 'T1',
                origin_x INTEGER NOT NULL,
                origin_z INTEGER NOT NULL,
                infinite_power INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );

            -- Schema v14: Exact last-location persistence across restarts, deploys & reloads
            CREATE TABLE IF NOT EXISTS player_last_locations (
                player_uuid TEXT PRIMARY KEY,
                dim_id TEXT NOT NULL,
                pos_x REAL NOT NULL,
                pos_y REAL NOT NULL,
                pos_z REAL NOT NULL,
                yaw REAL NOT NULL DEFAULT 180.0,
                pitch REAL NOT NULL DEFAULT 10.0,
                island_id TEXT,
                rel_x REAL,
                rel_z REAL,
                wilds_seed INTEGER,
                wilds_biome INTEGER,
                was_staff_mode INTEGER NOT NULL DEFAULT 0,
                lab_zone TEXT,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_player_last_locations_island
                ON player_last_locations(island_id);

            -- Schema v15 (`ADR-0021`): Per-profile isolated player inventories (slots + wear/durability)
            CREATE TABLE IF NOT EXISTS player_island_inventories (
                player_uuid TEXT NOT NULL,
                island_id TEXT NOT NULL REFERENCES islands(island_id) ON DELETE CASCADE,
                inventory_json TEXT NOT NULL DEFAULT '[]',
                starter_kit_granted INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (player_uuid, island_id)
            );
            CREATE INDEX IF NOT EXISTS idx_player_island_inv_player
                ON player_island_inventories(player_uuid);
            ",
        )
        .map_err(|e| format!("init baf2-world.sqlite schema: {e}"))?;

        // Idempotent additive migrations for pre-v8 databases
        let _ = conn.execute(
            "ALTER TABLE player_prefs ADD COLUMN auto_step INTEGER NOT NULL DEFAULT 1",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE player_prefs ADD COLUMN dynamic_render_distance INTEGER NOT NULL DEFAULT 1",
            [],
        );
        // Idempotent additive migrations for resolvable in-game `/report` v2
        let _ = conn.execute(
            "ALTER TABLE in_game_reports ADD COLUMN status TEXT NOT NULL DEFAULT 'open'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE in_game_reports ADD COLUMN claimed_by TEXT",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE in_game_reports ADD COLUMN resolution_note TEXT",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE in_game_reports ADD COLUMN resolved_at INTEGER",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE player_prefs ADD COLUMN last_seen_notice_id TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE player_prefs ADD COLUMN last_seen_patch_note_id TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute("ALTER TABLE player_prefs ADD COLUMN name_color TEXT NOT NULL DEFAULT ''", []);
        let _ = conn.execute("ALTER TABLE player_prefs ADD COLUMN chat_color TEXT NOT NULL DEFAULT ''", []);
        let _ = conn.execute(
            "ALTER TABLE player_prefs ADD COLUMN wilds_minimap_mode INTEGER NOT NULL DEFAULT 0",
            [],
        );
        // Schema v15 (`ADR-0021`): 3-mode visitor access, native item emblem, optional tagline, delete/reset cooldown
        let added_access_mode = conn
            .execute(
                "ALTER TABLE islands ADD COLUMN access_mode TEXT NOT NULL DEFAULT 'request'",
                [],
            )
            .is_ok();
        if added_access_mode {
            let _ = conn.execute(
                "UPDATE islands SET access_mode = 'private' WHERE allow_visitors = 0",
                [],
            );
        }
        let _ = conn.execute(
            "ALTER TABLE islands ADD COLUMN icon_item TEXT NOT NULL DEFAULT 'baf2:homestead_core'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE islands ADD COLUMN tagline TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE player_prefs ADD COLUMN last_island_delete_or_reset_at INTEGER NOT NULL DEFAULT 0",
            [],
        );

        conn.execute(
            "INSERT INTO world_meta (key, value) VALUES ('schema_version', '15')
             ON CONFLICT(key) DO UPDATE SET value = '15'",
            [],
        )
        .map_err(|e| format!("seed world_meta: {e}"))?;

        let rw_arc = Arc::new(Mutex::new(conn));
        let ro_conn = if !db_path.as_os_str().is_empty()
            && db_path != Path::new(":memory:")
            && let Ok(ro) = Connection::open_with_flags(
                &db_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
        {
            let _ = ro.execute_batch("PRAGMA busy_timeout = 5000; PRAGMA query_only = ON;");
            Arc::new(Mutex::new(ro))
        } else {
            Arc::clone(&rw_arc)
        };

        Ok(Self {
            conn: rw_arc,
            ro_conn,
            db_path,
            member_role_cache: Arc::new(std::sync::RwLock::new(std::collections::HashMap::new())),
        })
    }

    fn invalidate_member_role_cache(&self) {
        if let Ok(mut cache) = self.member_role_cache.write() {
            cache.clear();
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row("SELECT value FROM world_meta WHERE key = ?1", params![key], |r| {
            r.get::<_, String>(0)
        })
        .optional()
        .map_err(|e| format!("get_meta({key}): {e}"))
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO world_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| format!("set_meta({key}): {e}"))?;
        Ok(())
    }

    /// Atomic persistence of the full runtime snapshot inside `baf2-world.sqlite` (`world_meta`),
    /// eliminating non-atomic flat-file `baf2-state.json` truncation risks.
    #[allow(dead_code)]
    pub fn save_runtime_snapshot_json(&self, state_json: &str) -> Result<(), String> {
        self.set_meta("runtime_state_v6", state_json)
    }

    #[allow(dead_code)]
    pub fn load_runtime_snapshot_json(&self) -> Result<Option<String>, String> {
        self.get_meta("runtime_state_v6")
    }

    /// Atomically persists an island's compressed relative voxel snapshot (`island_voxel_blobs`),
    /// relative logical factory state (`island_state_blobs`), and denormalized leaderboard metrics
    /// (`islands`) in a single ACID SQLite transaction.
    ///
    /// **CRITICAL SAFETY INVARIANT (ADR-0010)**: On dynamic island unload, this transaction MUST
    /// commit cleanly BEFORE a single block is wiped from the live `minecraft:overworld` slot.
    #[allow(clippy::too_many_arguments)]
    pub fn save_island_snapshot_atomic(
        &self,
        island_id: &str,
        voxel_blob: Option<&[u8]>,
        block_count: u32,
        state_json: &str,
        core_tier: u32,
        starwright_stage: u32,
        starwright_done: u32,
        star_forge_deliveries: u32,
        power: f64,
        expanded_tier: u32,
        has_relevant_data: bool,
    ) -> Result<(), String> {
        let now = unix_now();
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin save_island_snapshot_atomic: {e}"))?;
        if let Some(blob) = voxel_blob {
            tx.execute(
                "INSERT INTO island_voxel_blobs (island_id, voxel_blob, block_count, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(island_id) DO UPDATE SET
                   voxel_blob = excluded.voxel_blob,
                   block_count = excluded.block_count,
                   updated_at = excluded.updated_at",
                params![island_id, blob, i64::from(block_count), now],
            )
            .map_err(|e| format!("upsert island_voxel_blobs: {e}"))?;
        }
        tx.execute(
            "INSERT INTO island_state_blobs (island_id, state_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(island_id) DO UPDATE SET
               state_json = excluded.state_json,
               updated_at = excluded.updated_at",
            params![island_id, state_json, now],
        )
        .map_err(|e| format!("upsert island_state_blobs: {e}"))?;
        tx.execute(
            "UPDATE islands
             SET core_tier = MAX(core_tier, ?2),
                 starwright_stage = MAX(starwright_stage, ?3),
                 starwright_done = MAX(starwright_done, ?4),
                 star_forge_deliveries = MAX(star_forge_deliveries, ?5),
                 power = ?6,
                 expanded_tier = MAX(expanded_tier, ?7),
                 has_relevant_data = MAX(has_relevant_data, ?8),
                 last_active_at = ?9,
                 updated_at = ?9
             WHERE island_id = ?1",
            params![
                island_id,
                core_tier,
                starwright_stage,
                starwright_done,
                star_forge_deliveries,
                power,
                expanded_tier,
                i32::from(has_relevant_data),
                now
            ],
        )
        .map_err(|e| format!("update islands snapshot metrics: {e}"))?;
        tx.commit()
            .map_err(|e| format!("commit save_island_snapshot_atomic: {e}"))?;
        Ok(())
    }

    /// Exact-set ACID island restore from an Admin's anti-reset vault snapshot (overwrites voxels,
    /// logic state, island name, visitor flag, Core Tier, quests & power cleanly).
    #[allow(clippy::too_many_arguments)]
    pub fn overwrite_island_from_vault(
        &self,
        island_id: &str,
        island_name: &str,
        allow_visitors: bool,
        voxel_blob: &[u8],
        block_count: u32,
        state_json: &str,
        core_tier: u32,
        starwright_stage: u32,
        starwright_done: u32,
        star_forge_deliveries: u32,
        power: f64,
        expanded_tier: u32,
        quest_completed_json: &str,
    ) -> Result<(), String> {
        let now = unix_now();
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin overwrite_island_from_vault: {e}"))?;
        tx.execute(
            "INSERT INTO island_voxel_blobs (island_id, voxel_blob, block_count, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(island_id) DO UPDATE SET
               voxel_blob = excluded.voxel_blob,
               block_count = excluded.block_count,
               updated_at = excluded.updated_at",
            params![island_id, voxel_blob, i64::from(block_count), now],
        )
        .map_err(|e| format!("vault upsert island_voxel_blobs: {e}"))?;
        tx.execute(
            "INSERT INTO island_state_blobs (island_id, state_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(island_id) DO UPDATE SET
               state_json = excluded.state_json,
               updated_at = excluded.updated_at",
            params![island_id, state_json, now],
        )
        .map_err(|e| format!("vault upsert island_state_blobs: {e}"))?;
        let clean_name = island_name.trim();
        let effective_name = if clean_name.is_empty() { "Mon Île" } else { clean_name };
        tx.execute(
            "UPDATE islands
             SET name = ?2,
                 allow_visitors = ?3,
                 core_tier = ?4,
                 starwright_stage = ?5,
                 starwright_done = ?6,
                 star_forge_deliveries = ?7,
                 power = ?8,
                 expanded_tier = ?9,
                 quest_completed_json = ?10,
                 has_relevant_data = 1,
                 last_active_at = ?11,
                 updated_at = ?11
             WHERE island_id = ?1",
            params![
                island_id,
                effective_name,
                i32::from(allow_visitors),
                core_tier.max(1),
                starwright_stage.max(1),
                starwright_done,
                star_forge_deliveries,
                power,
                expanded_tier.max(core_tier).max(1),
                quest_completed_json,
                now
            ],
        )
        .map_err(|e| format!("vault update islands: {e}"))?;
        tx.commit()
            .map_err(|e| format!("commit overwrite_island_from_vault: {e}"))?;
        Ok(())
    }

    /// Commits periodic logical state snapshots for multiple active islands in a SINGLE SQLite
    /// transaction (eliminates N per-island WAL fsyncs every 60s under multi-island load).
    pub fn save_island_logic_states_batch(&self, rows: &[LogicCheckpointRow<'_>]) -> Result<usize, String> {
        if rows.is_empty() {
            return Ok(0);
        }
        let now = unix_now();
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin save_island_logic_states_batch: {e}"))?;
        {
            let mut upsert_blob = tx
                .prepare_cached(
                    "INSERT INTO island_state_blobs (island_id, state_json, updated_at)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(island_id) DO UPDATE SET
                       state_json = excluded.state_json,
                       updated_at = excluded.updated_at",
                )
                .map_err(|e| format!("prepare batch state blob: {e}"))?;
            let mut update_island = tx
                .prepare_cached(
                    "UPDATE islands
                     SET core_tier = MAX(core_tier, ?2),
                         starwright_stage = MAX(starwright_stage, ?3),
                         starwright_done = MAX(starwright_done, ?4),
                         star_forge_deliveries = MAX(star_forge_deliveries, ?5),
                         power = ?6,
                         expanded_tier = MAX(expanded_tier, ?7),
                         has_relevant_data = MAX(has_relevant_data, ?8),
                         last_active_at = ?9,
                         updated_at = ?9
                     WHERE island_id = ?1",
                )
                .map_err(|e| format!("prepare batch island metrics: {e}"))?;
            for row in rows {
                upsert_blob
                    .execute(params![row.island_id, row.state_json, now])
                    .map_err(|e| format!("batch upsert island_state_blobs({}): {e}", row.island_id))?;
                update_island
                    .execute(params![
                        row.island_id,
                        row.core_tier,
                        row.starwright_stage,
                        row.starwright_done,
                        row.star_forge_deliveries,
                        row.power,
                        row.expanded_tier,
                        i32::from(row.has_relevant_data),
                        now,
                    ])
                    .map_err(|e| format!("batch update islands({}): {e}", row.island_id))?;
            }
        }
        tx.commit()
            .map_err(|e| format!("commit save_island_logic_states_batch: {e}"))?;
        Ok(rows.len())
    }

    pub fn load_island_voxel_blob(&self, island_id: &str) -> Result<Option<Vec<u8>>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT voxel_blob FROM island_voxel_blobs WHERE island_id = ?1",
            params![island_id],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()
        .map_err(|e| format!("load_island_voxel_blob: {e}"))
    }

    pub fn load_island_state_blob(&self, island_id: &str) -> Result<Option<String>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT state_json FROM island_state_blobs WHERE island_id = ?1",
            params![island_id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| format!("load_island_state_blob: {e}"))
    }

    #[allow(dead_code)]
    pub fn save_island_state_blob(&self, island_id: &str, state_json: &str) -> Result<(), String> {
        let now = unix_now();
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO island_state_blobs (island_id, state_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(island_id) DO UPDATE SET
               state_json = excluded.state_json,
               updated_at = excluded.updated_at",
            params![island_id, state_json, now],
        )
        .map_err(|e| format!("save_island_state_blob: {e}"))?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn list_island_member_uuids(&self, island_id: &str) -> Result<Vec<String>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare("SELECT player_uuid FROM island_members WHERE island_id = ?1")
            .map_err(|e| format!("prepare list_island_member_uuids: {e}"))?;
        let rows = stmt
            .query_map(params![island_id], |r| r.get::<_, String>(0))
            .map_err(|e| format!("query list_island_member_uuids: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    /// Allocates the next free `(grid_x, grid_z)` coordinate on a 2D spiral grid around `(0, 0)`,
    /// strictly skipping `(0, 0)` (Community Hub + Wilds East) and `(1, 0)` (reserved optional Sandbox).
    pub fn next_free_spiral_slot(&self) -> Result<(i32, i32), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare("SELECT grid_x, grid_z FROM islands")
            .map_err(|e| format!("query grid slots: {e}"))?;
        let occupied: Vec<(i32, i32)> = stmt
            .query_map([], |r| Ok((r.get::<_, i32>(0)?, r.get::<_, i32>(1)?)))
            .map_err(|e| format!("map grid slots: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(compute_next_spiral_slot(&occupied))
    }

    /// Returns an existing home/co-op island for `player_uuid`, or allocates a new isolated island on the 2D grid.
    pub fn ensure_player_island(
        &self,
        player_uuid: &str,
        display_name: &str,
    ) -> Result<(WorldIslandRow, bool), String> {
        if let Some(existing) = self.find_primary_island_for_player(player_uuid)? {
            self.touch_player_seen(player_uuid, display_name, Some(&existing.island_id))?;
            return Ok((existing, false));
        }

        let (gx, gz) = self.next_free_spiral_slot()?;
        let now = unix_now();
        let short_tag: String = player_uuid
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(12)
            .collect();
        let island_id = format!("isl_{short_tag}_{now}");
        let clean_name = display_name.trim();
        let island_name = if clean_name.is_empty() {
            format!("Island ({gx},{gz})")
        } else {
            format!("Usine de {clean_name}")
        };

        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin ensure_player_island tx: {e}"))?;
        tx.execute(
            "INSERT INTO islands (
                island_id, grid_x, grid_z, owner_uuid, name, core_tier, starwright_stage,
                starwright_done, star_forge_deliveries, power, is_sandbox, allow_visitors,
                expanded_tier, has_relevant_data, last_active_at, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, 1, 1, 0, 0, 0.0, 0, 1, 1, 0, ?6, ?6, ?6)",
            params![island_id, gx, gz, player_uuid, island_name, now],
        )
        .map_err(|e| format!("insert island: {e}"))?;
        tx.execute(
            "INSERT INTO island_members (island_id, player_uuid, display_name, role, joined_at)
             VALUES (?1, ?2, ?3, 'owner', ?4)",
            params![island_id, player_uuid, display_name, now],
        )
        .map_err(|e| format!("insert island owner: {e}"))?;
        tx.execute(
            "INSERT INTO player_prefs (player_uuid, display_name, home_island_id, active_island_id, last_seen_at)
             VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(player_uuid) DO UPDATE SET
               display_name = excluded.display_name,
               home_island_id = COALESCE(player_prefs.home_island_id, excluded.home_island_id),
               active_island_id = COALESCE(player_prefs.active_island_id, excluded.active_island_id),
               last_seen_at = excluded.last_seen_at",
            params![player_uuid, display_name, island_id, now],
        )
        .map_err(|e| format!("upsert player_prefs: {e}"))?;
        tx.commit().map_err(|e| format!("commit ensure_player_island: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();

        Ok((
            WorldIslandRow {
                island_id,
                grid_x: gx,
                grid_z: gz,
                owner_uuid: player_uuid.to_owned(),
                name: island_name,
                core_tier: 1,
                starwright_stage: 1,
                starwright_done: 0,
                star_forge_deliveries: 0,
                power: 0.0,
                is_sandbox: false,
                allow_visitors: true,
                access_mode: horizon_baf2_proto::IslandAccessMode::Request,
                icon_item: horizon_baf2_proto::DEFAULT_ISLAND_ICON_ITEM.to_owned(),
                tagline: String::new(),
                expanded_tier: 1,
                has_relevant_data: false,
                last_active_at: now,
            },
            true,
        ))
    }

    pub fn touch_player_seen(
        &self,
        player_uuid: &str,
        display_name: &str,
        home_island_id: Option<&str>,
    ) -> Result<(), String> {
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO player_prefs (player_uuid, display_name, home_island_id, active_island_id, last_seen_at)
             VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(player_uuid) DO UPDATE SET
               display_name = excluded.display_name,
               home_island_id = COALESCE(excluded.home_island_id, player_prefs.home_island_id),
               last_seen_at = excluded.last_seen_at",
            params![player_uuid, display_name, home_island_id, now],
        )
        .map_err(|e| format!("touch_player_seen: {e}"))?;
        Ok(())
    }

    pub fn load_player_prefs(&self, player_uuid: &str) -> Result<PlayerPrefsRow, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        let row = conn
            .query_row(
                "SELECT tutorial_dismissed, quest_guide_disabled, welcomed, pvp_opt_in,
                        auto_step, dynamic_render_distance, wilds_minimap_mode
                 FROM player_prefs WHERE player_uuid = ?1",
                params![player_uuid],
                |r| {
                    Ok(PlayerPrefsRow {
                        tutorial_dismissed: r.get::<_, i64>(0)? != 0,
                        quest_guide_disabled: r.get::<_, i64>(1)? != 0,
                        welcomed: r.get::<_, i64>(2)? != 0,
                        pvp_opt_in: r.get::<_, i64>(3)? != 0,
                        auto_step: r.get::<_, i64>(4)? != 0,
                        dynamic_render_distance: r.get::<_, i64>(5)? != 0,
                        wilds_minimap_mode: r.get::<_, i64>(6)?.clamp(0, 2) as u8,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("load_player_prefs: {e}"))?;
        Ok(row.unwrap_or_default())
    }

    /// The colours of a player's name and messages in the chat, each empty when they picked none
    /// (`chat_text::ChatColor::pref`).
    pub fn load_chat_colors(&self, player_uuid: &str) -> Result<(String, String), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT name_color, chat_color FROM player_prefs WHERE player_uuid = ?1",
            params![player_uuid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map(Option::unwrap_or_default)
        .map_err(|e| format!("load_chat_colors: {e}"))
    }

    pub fn save_chat_colors(
        &self,
        player_uuid: &str,
        display_name: &str,
        name_color: &str,
        chat_color: &str,
    ) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO player_prefs (player_uuid, display_name, name_color, chat_color, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(player_uuid) DO UPDATE SET
               name_color = excluded.name_color,
               chat_color = excluded.chat_color",
            params![player_uuid, display_name, name_color, chat_color, unix_now()],
        )
        .map(drop)
        .map_err(|e| format!("save_chat_colors: {e}"))
    }

    pub fn update_player_prefs(
        &self,
        player_uuid: &str,
        display_name: &str,
        patch: PlayerPrefsPatch,
    ) -> Result<PlayerPrefsRow, String> {
        let now = unix_now();
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin update_player_prefs: {e}"))?;
        let cur = tx
            .query_row(
                "SELECT tutorial_dismissed, quest_guide_disabled, welcomed, pvp_opt_in,
                        auto_step, dynamic_render_distance, wilds_minimap_mode
                 FROM player_prefs WHERE player_uuid = ?1",
                params![player_uuid],
                |r| {
                    Ok(PlayerPrefsRow {
                        tutorial_dismissed: r.get::<_, i64>(0)? != 0,
                        quest_guide_disabled: r.get::<_, i64>(1)? != 0,
                        welcomed: r.get::<_, i64>(2)? != 0,
                        pvp_opt_in: r.get::<_, i64>(3)? != 0,
                        auto_step: r.get::<_, i64>(4)? != 0,
                        dynamic_render_distance: r.get::<_, i64>(5)? != 0,
                        wilds_minimap_mode: r.get::<_, i64>(6)?.clamp(0, 2) as u8,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("read player_prefs: {e}"))?
            .unwrap_or_default();

        let next = PlayerPrefsRow {
            tutorial_dismissed: patch.tutorial_dismissed.unwrap_or(cur.tutorial_dismissed),
            quest_guide_disabled: patch
                .quest_guide_disabled
                .unwrap_or(cur.quest_guide_disabled),
            welcomed: patch.welcomed.unwrap_or(cur.welcomed),
            pvp_opt_in: patch.pvp_opt_in.unwrap_or(cur.pvp_opt_in),
            auto_step: patch.auto_step.unwrap_or(cur.auto_step),
            dynamic_render_distance: patch
                .dynamic_render_distance
                .unwrap_or(cur.dynamic_render_distance),
            wilds_minimap_mode: patch
                .wilds_minimap_mode
                .map_or(cur.wilds_minimap_mode, |m| m.min(2)),
        };
        let safe_name = if display_name.trim().is_empty() {
            "Engineer"
        } else {
            display_name.trim()
        };
        tx.execute(
            "INSERT INTO player_prefs (
                player_uuid, display_name, tutorial_dismissed, quest_guide_disabled,
                welcomed, pvp_opt_in, auto_step, dynamic_render_distance,
                wilds_minimap_mode, last_seen_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(player_uuid) DO UPDATE SET
               display_name = CASE WHEN excluded.display_name != '' THEN excluded.display_name ELSE player_prefs.display_name END,
               tutorial_dismissed = excluded.tutorial_dismissed,
               quest_guide_disabled = excluded.quest_guide_disabled,
               welcomed = excluded.welcomed,
               pvp_opt_in = excluded.pvp_opt_in,
               auto_step = excluded.auto_step,
               dynamic_render_distance = excluded.dynamic_render_distance,
               wilds_minimap_mode = excluded.wilds_minimap_mode,
               last_seen_at = excluded.last_seen_at",
            params![
                player_uuid,
                safe_name,
                i32::from(next.tutorial_dismissed),
                i32::from(next.quest_guide_disabled),
                i32::from(next.welcomed),
                i32::from(next.pvp_opt_in),
                i32::from(next.auto_step),
                i32::from(next.dynamic_render_distance),
                i32::from(next.wilds_minimap_mode),
                now,
            ],
        )
        .map_err(|e| format!("upsert update_player_prefs: {e}"))?;
        tx.commit()
            .map_err(|e| format!("commit update_player_prefs: {e}"))?;
        Ok(next)
    }

    /// Atomically propagates a player username change across `island_members`, `player_prefs`,
    /// and auto-generated `"Usine de <old>"` island names owned by the player (preserving custom names).
    pub fn rename_player(
        &self,
        player_uuid: &str,
        old_name: Option<&str>,
        new_name: &str,
    ) -> Result<bool, String> {
        let clean_new = new_name.trim();
        if clean_new.is_empty() {
            return Err("new_name must not be empty".to_owned());
        }
        let now = unix_now();
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin rename_player tx: {e}"))?;
        let mut changed = 0usize;
        changed += tx
            .execute(
                "UPDATE island_members SET display_name = ?1 WHERE player_uuid = ?2",
                params![clean_new, player_uuid],
            )
            .map_err(|e| format!("rename island_members: {e}"))?;
        changed += tx
            .execute(
                "UPDATE player_prefs SET display_name = ?1 WHERE player_uuid = ?2",
                params![clean_new, player_uuid],
            )
            .map_err(|e| format!("rename player_prefs: {e}"))?;

        let owned_islands: Vec<(String, String)> = {
            let mut stmt = tx
                .prepare("SELECT island_id, name FROM islands WHERE owner_uuid = ?1 AND is_sandbox = 0")
                .map_err(|e| format!("query owned islands for rename: {e}"))?;
            stmt.query_map(params![player_uuid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| format!("map owned islands for rename: {e}"))?
            .filter_map(Result::ok)
            .collect()
        };

        let expected_old_default = old_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|old| format!("Usine de {old}"));
        let new_default_name = format!("Usine de {clean_new}");
        for (island_id, cur_name) in owned_islands {
            let matches_default = expected_old_default
                .as_deref()
                .is_some_and(|exp| cur_name.eq_ignore_ascii_case(exp))
                || (expected_old_default.is_none() && cur_name.starts_with("Usine de "));
            if matches_default && cur_name != new_default_name {
                changed += tx
                    .execute(
                        "UPDATE islands SET name = ?1, updated_at = ?2 WHERE island_id = ?3",
                        params![new_default_name, now, island_id],
                    )
                    .map_err(|e| format!("rename default island name: {e}"))?;
            }
        }
        tx.commit().map_err(|e| format!("commit rename_player: {e}"))?;
        Ok(changed > 0)
    }

    pub fn find_primary_island_for_player(
        &self,
        player_uuid: &str,
    ) -> Result<Option<WorldIslandRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        // P0-23: Honor explicit `player_prefs.active_island_id` FIRST (as long as the player is
        // still a valid member of that island), so joining a Co-op island persists across relogs!
        let active: Option<WorldIslandRow> = conn
            .query_row(
                "SELECT i.island_id, i.grid_x, i.grid_z, i.owner_uuid, i.name, i.core_tier,
                        i.starwright_stage, i.starwright_done, i.star_forge_deliveries, i.power,
                        i.is_sandbox, i.allow_visitors, i.expanded_tier, i.has_relevant_data, i.last_active_at,
                        i.access_mode, i.icon_item, i.tagline
                 FROM player_prefs p
                 JOIN island_members m ON m.island_id = p.active_island_id AND m.player_uuid = p.player_uuid
                 JOIN islands i ON i.island_id = m.island_id
                 WHERE p.player_uuid = ?1 AND i.is_sandbox = 0
                 LIMIT 1",
                params![player_uuid],
                row_to_island,
            )
            .optional()
            .map_err(|e| format!("find_primary_island_for_player(active): {e}"))?;
        if active.is_some() {
            return Ok(active);
        }
        conn.query_row(
            "SELECT i.island_id, i.grid_x, i.grid_z, i.owner_uuid, i.name, i.core_tier,
                    i.starwright_stage, i.starwright_done, i.star_forge_deliveries, i.power,
                    i.is_sandbox, i.allow_visitors, i.expanded_tier, i.has_relevant_data, i.last_active_at,
                    i.access_mode, i.icon_item, i.tagline
             FROM islands i
             JOIN island_members m ON m.island_id = i.island_id
             WHERE m.player_uuid = ?1 AND i.is_sandbox = 0
             ORDER BY CASE WHEN m.role = 'owner' THEN 0 ELSE 1 END, i.created_at ASC
             LIMIT 1",
            params![player_uuid],
            row_to_island,
        )
        .optional()
        .map_err(|e| format!("find_primary_island_for_player: {e}"))
    }

    #[allow(dead_code)]
    pub fn find_island_by_grid(&self, gx: i32, gz: i32) -> Result<Option<WorldIslandRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT island_id, grid_x, grid_z, owner_uuid, name, core_tier,
                    starwright_stage, starwright_done, star_forge_deliveries, power,
                    is_sandbox, allow_visitors, expanded_tier, has_relevant_data, last_active_at,
                    access_mode, icon_item, tagline
             FROM islands WHERE grid_x = ?1 AND grid_z = ?2",
            params![gx, gz],
            row_to_island,
        )
        .optional()
        .map_err(|e| format!("find_island_by_grid: {e}"))
    }

    #[allow(dead_code)]
    pub fn find_island_by_id(&self, island_id: &str) -> Result<Option<WorldIslandRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT island_id, grid_x, grid_z, owner_uuid, name, core_tier,
                    starwright_stage, starwright_done, star_forge_deliveries, power,
                    is_sandbox, allow_visitors, expanded_tier, has_relevant_data, last_active_at,
                    access_mode, icon_item, tagline
             FROM islands WHERE island_id = ?1",
            params![island_id],
            row_to_island,
        )
        .optional()
        .map_err(|e| format!("find_island_by_id: {e}"))
    }

    /// Finds a player's home island (checking `player_prefs.home_island_id` first, then ownership).
    pub fn find_player_home_island(
        &self,
        player_uuid: &str,
    ) -> Result<Option<WorldIslandRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let home_id: Option<String> = conn
            .query_row(
                "SELECT home_island_id FROM player_prefs WHERE player_uuid = ?1",
                params![player_uuid],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(|e| format!("find_player_home_island pref: {e}"))?
            .flatten();
        if let Some(id) = home_id
            && let Some(row) = conn
                .query_row(
                    "SELECT island_id, grid_x, grid_z, owner_uuid, name, core_tier,
                            starwright_stage, starwright_done, star_forge_deliveries, power,
                            is_sandbox, allow_visitors, expanded_tier, has_relevant_data, last_active_at,
                            access_mode, icon_item, tagline
                     FROM islands WHERE island_id = ?1",
                    params![id],
                    row_to_island,
                )
                .optional()
                .map_err(|e| format!("find_player_home_island id: {e}"))?
        {
            return Ok(Some(row));
        }
        conn.query_row(
            "SELECT island_id, grid_x, grid_z, owner_uuid, name, core_tier,
                    starwright_stage, starwright_done, star_forge_deliveries, power,
                    is_sandbox, allow_visitors, expanded_tier, has_relevant_data, last_active_at,
                    access_mode, icon_item, tagline
             FROM islands WHERE owner_uuid = ?1 AND is_sandbox = 0
             ORDER BY created_at ASC LIMIT 1",
            params![player_uuid],
            row_to_island,
        )
        .optional()
        .map_err(|e| format!("find_player_home_island owner: {e}"))
    }

    pub fn find_island_by_owner_name(
        &self,
        display_name: &str,
    ) -> Result<Option<WorldIslandRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT i.island_id, i.grid_x, i.grid_z, i.owner_uuid, i.name, i.core_tier,
                    i.starwright_stage, i.starwright_done, i.star_forge_deliveries, i.power,
                    i.is_sandbox, i.allow_visitors, i.expanded_tier, i.has_relevant_data, i.last_active_at,
                    i.access_mode, i.icon_item, i.tagline
             FROM islands i
             JOIN island_members m ON m.island_id = i.island_id
             LEFT JOIN player_prefs pp ON pp.player_uuid = m.player_uuid
             WHERE LOWER(m.display_name) = LOWER(?1) AND i.is_sandbox = 0
             ORDER BY CASE
                        WHEN pp.active_island_id = i.island_id THEN 0
                        WHEN m.role = 'owner' THEN 1
                        ELSE 2
                      END,
                      i.last_active_at DESC
             LIMIT 1",
            params![display_name.trim()],
            row_to_island,
        )
        .optional()
        .map_err(|e| format!("find_island_by_owner_name: {e}"))
    }

    pub fn get_member_role(
        &self,
        island_id: &str,
        player_uuid: &str,
    ) -> Result<Option<MemberRole>, String> {
        if let Ok(cache) = self.member_role_cache.read()
            && let Some(&cached) = cache.get(&(island_id.to_owned(), player_uuid.to_owned()))
        {
            return Ok(cached);
        }
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT role FROM island_members WHERE island_id = ?1 AND player_uuid = ?2",
                params![island_id, player_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("get_member_role: {e}"))?;
        let role = raw.as_deref().and_then(MemberRole::from_db);
        drop(conn);
        if let Ok(mut cache) = self.member_role_cache.write() {
            if cache.len() > 8192 {
                cache.clear();
            }
            cache.insert((island_id.to_owned(), player_uuid.to_owned()), role);
        }
        Ok(role)
    }

    pub fn list_island_members(&self, island_id: &str) -> Result<Vec<IslandMemberRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT island_id, player_uuid, display_name, role
                 FROM island_members WHERE island_id = ?1
                 ORDER BY CASE WHEN role = 'owner' THEN 0 ELSE 1 END, joined_at ASC",
            )
            .map_err(|e| format!("prepare list_island_members: {e}"))?;
        let rows = stmt
            .query_map(params![island_id], |r| {
                let role_s: String = r.get(3)?;
                Ok(IslandMemberRow {
                    island_id: r.get(0)?,
                    player_uuid: r.get(1)?,
                    display_name: r.get(2)?,
                    role: MemberRole::from_db(&role_s).unwrap_or(MemberRole::Coop),
                })
            })
            .map_err(|e| format!("query list_island_members: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn update_island_metrics(
        &self,
        island_id: &str,
        core_tier: u32,
        star_forge_deliveries: u32,
        power: f64,
        has_relevant_data: bool,
    ) -> Result<(), String> {
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "UPDATE islands
             SET core_tier = MAX(core_tier, ?2),
                 star_forge_deliveries = MAX(star_forge_deliveries, ?3),
                 power = ?4,
                 has_relevant_data = MAX(has_relevant_data, ?5),
                 last_active_at = ?6,
                 updated_at = ?6
             WHERE island_id = ?1",
            params![
                island_id,
                core_tier,
                star_forge_deliveries,
                power,
                i32::from(has_relevant_data),
                now
            ],
        )
        .map_err(|e| format!("update_island_metrics: {e}"))?;
        Ok(())
    }

    pub fn mark_island_relevant_data(&self, island_id: &str) -> Result<(), String> {
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "UPDATE islands SET has_relevant_data = 1, last_active_at = ?2, updated_at = ?2 WHERE island_id = ?1",
            params![island_id, now],
        )
        .map_err(|e| format!("mark_island_relevant_data: {e}"))?;
        Ok(())
    }

    pub fn touch_island_last_active(&self, island_id: &str, ts: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "UPDATE islands SET last_active_at = ?2, updated_at = ?2 WHERE island_id = ?1",
            params![island_id, ts],
        )
        .map_err(|e| format!("touch_island_last_active: {e}"))?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn set_island_allow_visitors(
        &self,
        island_id: &str,
        actor_uuid: &str,
        allow_visitors: bool,
    ) -> Result<bool, String> {
        let mode = if allow_visitors {
            horizon_baf2_proto::IslandAccessMode::Request
        } else {
            horizon_baf2_proto::IslandAccessMode::Private
        };
        self.set_island_access_mode(island_id, actor_uuid, mode)
    }

    /// Sets one of the 3 explicit visitor access modes (`private | request | open`), keeping legacy
    /// `allow_visitors` cleanly synchronized (`ADR-0021` D3).
    pub fn set_island_access_mode(
        &self,
        island_id: &str,
        actor_uuid: &str,
        mode: horizon_baf2_proto::IslandAccessMode,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let changed = conn
            .execute(
                "UPDATE islands SET access_mode = ?3, allow_visitors = ?4, updated_at = ?5
                 WHERE island_id = ?1 AND owner_uuid = ?2",
                params![
                    island_id,
                    actor_uuid,
                    mode.as_str(),
                    i32::from(mode.allows_visitors()),
                    unix_now(),
                ],
            )
            .map_err(|e| format!("set_island_access_mode: {e}"))?;
        Ok(changed > 0)
    }

    pub fn rename_island(
        &self,
        island_id: &str,
        actor_uuid: &str,
        new_name: &str,
    ) -> Result<bool, String> {
        let clean = horizon_baf2_proto::sanitize_island_name(new_name);
        if clean.is_empty() {
            return Err("Nom d'île invalide (1 à 32 caractères)".to_owned());
        }
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let changed = conn
            .execute(
                "UPDATE islands SET name = ?3, updated_at = ?4
                 WHERE island_id = ?1 AND owner_uuid = ?2",
                params![island_id, actor_uuid, clean, unix_now()],
            )
            .map_err(|e| format!("rename_island: {e}"))?;
        Ok(changed > 0)
    }

    /// Updates an owned island's name, native item emblem, and optional tagline (`ADR-0021`).
    pub fn update_island_meta(
        &self,
        island_id: &str,
        actor_uuid: &str,
        name: &str,
        icon_item: &str,
        tagline: &str,
    ) -> Result<bool, String> {
        let clean_name = horizon_baf2_proto::sanitize_island_name(name);
        if clean_name.is_empty() {
            return Err("Nom d'île invalide (1 à 32 caractères)".to_owned());
        }
        let clean_icon = horizon_baf2_proto::sanitize_island_icon(icon_item);
        let clean_tag = horizon_baf2_proto::sanitize_island_tagline(tagline);
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let changed = conn
            .execute(
                "UPDATE islands SET name = ?3, icon_item = ?4, tagline = ?5, updated_at = ?6
                 WHERE island_id = ?1 AND owner_uuid = ?2",
                params![island_id, actor_uuid, clean_name, clean_icon, clean_tag, unix_now()],
            )
            .map_err(|e| format!("update_island_meta: {e}"))?;
        Ok(changed > 0)
    }

    /// Lists every owned and joined Co-op island profile belonging to `player_uuid` (`ADR-0021`).
    pub fn list_player_islands(&self, player_uuid: &str) -> Result<Vec<PlayerIslandSummaryRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT i.island_id, i.grid_x, i.grid_z, i.owner_uuid, i.name, i.core_tier,
                        i.starwright_stage, i.starwright_done, i.star_forge_deliveries, i.power,
                        i.is_sandbox, i.allow_visitors, i.expanded_tier, i.has_relevant_data, i.last_active_at,
                        i.access_mode, i.icon_item, i.tagline,
                        m.role,
                        COALESCE((SELECT mo.display_name FROM island_members mo WHERE mo.island_id = i.island_id AND mo.role = 'owner' LIMIT 1), 'Engineer'),
                        (SELECT COUNT(*) FROM island_members mc WHERE mc.island_id = i.island_id)
                 FROM islands i
                 JOIN island_members m ON m.island_id = i.island_id
                 WHERE m.player_uuid = ?1 AND i.is_sandbox = 0
                 ORDER BY CASE WHEN m.role = 'owner' THEN 0 ELSE 1 END, i.created_at ASC",
            )
            .map_err(|e| format!("prepare list_player_islands: {e}"))?;
        let rows = stmt
            .query_map(params![player_uuid], |r| {
                let island = row_to_island(r)?;
                let role_s: String = r.get(18)?;
                let owner_name: String = r.get(19)?;
                let member_count = r.get::<_, i64>(20)?.clamp(1, u8::MAX as i64) as u8;
                Ok(PlayerIslandSummaryRow {
                    island,
                    role: MemberRole::from_db(&role_s).unwrap_or(MemberRole::Coop),
                    owner_name,
                    member_count,
                })
            })
            .map_err(|e| format!("query list_player_islands: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    /// Returns `(owned_count, coop_count)` for `player_uuid` across non-sandbox islands.
    pub fn count_player_islands(&self, player_uuid: &str) -> Result<(u8, u8), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let owned: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM islands i
                 JOIN island_members m ON m.island_id = i.island_id
                 WHERE m.player_uuid = ?1 AND m.role = 'owner' AND i.is_sandbox = 0",
                params![player_uuid],
                |r| r.get(0),
            )
            .map_err(|e| format!("count owned islands: {e}"))?;
        let coop: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM islands i
                 JOIN island_members m ON m.island_id = i.island_id
                 WHERE m.player_uuid = ?1 AND m.role = 'coop' AND i.is_sandbox = 0",
                params![player_uuid],
                |r| r.get(0),
            )
            .map_err(|e| format!("count coop islands: {e}"))?;
        Ok((owned.clamp(0, u8::MAX as i64) as u8, coop.clamp(0, u8::MAX as i64) as u8))
    }

    /// Creates a brand-new owned island profile enforcing `ADR-0021` quotas (3 owned for accounts,
    /// 1 total for unlinked Guests) and switches `active_island_id` atomically.
    #[allow(clippy::too_many_arguments)]
    pub fn create_player_island(
        &self,
        player_uuid: &str,
        display_name: &str,
        is_guest: bool,
        name: &str,
        access_mode: horizon_baf2_proto::IslandAccessMode,
        icon_item: &str,
        tagline: &str,
    ) -> Result<WorldIslandRow, String> {
        let (owned, coop) = self.count_player_islands(player_uuid)?;
        if is_guest {
            if owned.saturating_add(coop) >= horizon_baf2_proto::MAX_ISLANDS_GUEST {
                return Err(
                    "Mode Invité limité à 1 île — créez un compte gratuit pour débloquer jusqu'à 3 îles + 3 Co-op."
                        .to_owned(),
                );
            }
        } else if owned >= horizon_baf2_proto::MAX_OWNED_ISLANDS_ACCOUNT {
            return Err(format!(
                "Limite atteinte : vous possédez déjà {}/{} îles.",
                owned,
                horizon_baf2_proto::MAX_OWNED_ISLANDS_ACCOUNT
            ));
        }

        let clean_name = horizon_baf2_proto::sanitize_island_name(name);
        let effective_name = if clean_name.is_empty() {
            let clean_player = display_name.trim();
            if clean_player.is_empty() {
                format!("Usine #{}", owned + 1)
            } else {
                format!("Usine de {clean_player} #{}", owned + 1)
            }
        } else {
            clean_name
        };
        let clean_icon = horizon_baf2_proto::sanitize_island_icon(icon_item);
        let clean_tag = horizon_baf2_proto::sanitize_island_tagline(tagline);
        let (gx, gz) = self.next_free_spiral_slot()?;
        let now = unix_now();
        let short_tag: String = player_uuid
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(12)
            .collect();
        let nonce = (os_random_u64() & 0xFFFF) as u16;
        let island_id = format!("isl_{short_tag}_{now}_{nonce:04x}");

        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin create_player_island tx: {e}"))?;
        tx.execute(
            "INSERT INTO islands (
                island_id, grid_x, grid_z, owner_uuid, name, core_tier, starwright_stage,
                starwright_done, star_forge_deliveries, power, is_sandbox, allow_visitors,
                access_mode, icon_item, tagline,
                expanded_tier, has_relevant_data, last_active_at, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, 1, 1, 0, 0, 0.0, 0, ?6, ?7, ?8, ?9, 1, 0, ?10, ?10, ?10)",
            params![
                island_id,
                gx,
                gz,
                player_uuid,
                effective_name,
                i32::from(access_mode.allows_visitors()),
                access_mode.as_str(),
                clean_icon,
                clean_tag,
                now,
            ],
        )
        .map_err(|e| format!("insert new island: {e}"))?;
        tx.execute(
            "INSERT INTO island_members (island_id, player_uuid, display_name, role, joined_at)
             VALUES (?1, ?2, ?3, 'owner', ?4)",
            params![island_id, player_uuid, display_name, now],
        )
        .map_err(|e| format!("insert new island owner: {e}"))?;
        tx.execute(
            "INSERT INTO player_prefs (player_uuid, display_name, home_island_id, active_island_id, last_seen_at)
             VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(player_uuid) DO UPDATE SET
               display_name = excluded.display_name,
               home_island_id = COALESCE(player_prefs.home_island_id, excluded.home_island_id),
               active_island_id = excluded.active_island_id,
               last_seen_at = excluded.last_seen_at",
            params![player_uuid, display_name, island_id, now],
        )
        .map_err(|e| format!("update active_island on create: {e}"))?;
        tx.commit().map_err(|e| format!("commit create_player_island: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();

        Ok(WorldIslandRow {
            island_id,
            grid_x: gx,
            grid_z: gz,
            owner_uuid: player_uuid.to_owned(),
            name: effective_name,
            core_tier: 1,
            starwright_stage: 1,
            starwright_done: 0,
            star_forge_deliveries: 0,
            power: 0.0,
            is_sandbox: false,
            allow_visitors: access_mode.allows_visitors(),
            access_mode,
            icon_item: clean_icon.to_owned(),
            tagline: clean_tag,
            expanded_tier: 1,
            has_relevant_data: false,
            last_active_at: now,
        })
    }

    /// Switches `player_prefs.active_island_id` to `island_id` after verifying membership.
    pub fn set_active_island(
        &self,
        player_uuid: &str,
        display_name: &str,
        island_id: &str,
    ) -> Result<WorldIslandRow, String> {
        if self.get_member_role(island_id, player_uuid)?.is_none() {
            return Err("Vous n'êtes pas membre de cette île.".to_owned());
        }
        let Some(row) = self.find_island_by_id(island_id)? else {
            return Err("Île introuvable.".to_owned());
        };
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO player_prefs (player_uuid, display_name, home_island_id, active_island_id, last_seen_at)
             VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(player_uuid) DO UPDATE SET
               display_name = CASE WHEN excluded.display_name != '' THEN excluded.display_name ELSE player_prefs.display_name END,
               active_island_id = excluded.active_island_id,
               last_seen_at = excluded.last_seen_at",
            params![player_uuid, display_name, island_id, now],
        )
        .map_err(|e| format!("set_active_island: {e}"))?;
        Ok(row)
    }

    /// Lists unexpired Co-op invite codes with remaining uses for `island_id`.
    pub fn list_active_coop_invites(&self, island_id: &str) -> Result<Vec<IslandInviteRow>, String> {
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT invite_code, island_id, uses_count, max_uses, expires_at
                 FROM island_coop_invites
                 WHERE island_id = ?1 AND expires_at > ?2 AND uses_count < max_uses
                 ORDER BY expires_at DESC LIMIT 12",
            )
            .map_err(|e| format!("prepare list_active_coop_invites: {e}"))?;
        let rows = stmt
            .query_map(params![island_id, now], |r| {
                Ok(IslandInviteRow {
                    code: r.get(0)?,
                    island_id: r.get(1)?,
                    uses_count: r.get::<_, i64>(2)?.max(0) as u32,
                    max_uses: r.get::<_, i64>(3)?.max(1) as u32,
                    expires_at: r.get(4)?,
                })
            })
            .map_err(|e| format!("query list_active_coop_invites: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    /// Revokes an active Co-op invite code (owner-only).
    pub fn revoke_coop_invite(
        &self,
        island_id: &str,
        owner_uuid: &str,
        code: &str,
    ) -> Result<bool, String> {
        if self.get_member_role(island_id, owner_uuid)? != Some(MemberRole::Owner) {
            return Err("Seul le propriétaire peut révoquer un code Co-op.".to_owned());
        }
        let clean = code.trim().to_ascii_uppercase();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let deleted = conn
            .execute(
                "DELETE FROM island_coop_invites WHERE island_id = ?1 AND invite_code = ?2",
                params![island_id, clean],
            )
            .map_err(|e| format!("revoke_coop_invite: {e}"))?;
        Ok(deleted > 0)
    }

    /// Atomically transfers ownership of `island_id` from `current_owner_uuid` to an existing Co-op
    /// member (`target_name`), demoting the previous owner to `coop` and enforcing the target's
    /// owned-island quota (`ADR-0021`). Returns `(new_owner_uuid, new_owner_display_name)`.
    pub fn transfer_island_ownership(
        &self,
        island_id: &str,
        current_owner_uuid: &str,
        target_name: &str,
    ) -> Result<(String, String), String> {
        if self.get_member_role(island_id, current_owner_uuid)? != Some(MemberRole::Owner) {
            return Err("Seul le propriétaire peut transférer cette île.".to_owned());
        }
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin transfer_island_ownership: {e}"))?;
        let target: Option<(String, String)> = tx
            .query_row(
                "SELECT player_uuid, display_name FROM island_members
                 WHERE island_id = ?1 AND role = 'coop' AND LOWER(display_name) = LOWER(?2)
                 LIMIT 1",
                params![island_id, target_name.trim()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("lookup transfer target: {e}"))?;
        let Some((target_uuid, target_display)) = target else {
            return Err(format!("Membre Co-op '{target_name}' introuvable sur cette île."));
        };
        let target_owned: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM islands WHERE owner_uuid = ?1 AND is_sandbox = 0",
                params![target_uuid],
                |r| r.get(0),
            )
            .map_err(|e| format!("count target owned islands: {e}"))?;
        if target_owned >= i64::from(horizon_baf2_proto::MAX_OWNED_ISLANDS_ACCOUNT) {
            return Err(format!(
                "{target_display} possède déjà {}/{} îles — transfert impossible.",
                target_owned,
                horizon_baf2_proto::MAX_OWNED_ISLANDS_ACCOUNT
            ));
        }
        let now = unix_now();
        tx.execute(
            "UPDATE islands SET owner_uuid = ?2, updated_at = ?3 WHERE island_id = ?1 AND owner_uuid = ?4",
            params![island_id, target_uuid, now, current_owner_uuid],
        )
        .map_err(|e| format!("update island owner_uuid: {e}"))?;
        tx.execute(
            "UPDATE island_members SET role = 'coop' WHERE island_id = ?1 AND player_uuid = ?2",
            params![island_id, current_owner_uuid],
        )
        .map_err(|e| format!("demote previous owner: {e}"))?;
        tx.execute(
            "UPDATE island_members SET role = 'owner' WHERE island_id = ?1 AND player_uuid = ?2",
            params![island_id, target_uuid],
        )
        .map_err(|e| format!("promote new owner: {e}"))?;
        tx.commit().map_err(|e| format!("commit transfer_island_ownership: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();
        Ok((target_uuid, target_display))
    }

    /// Remaining seconds before `player_uuid` may delete or reset another island (`ADR-0021`, 1 h).
    pub fn get_delete_or_reset_cooldown_remaining(&self, player_uuid: &str) -> Result<u32, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let last_ts: i64 = conn
            .query_row(
                "SELECT last_island_delete_or_reset_at FROM player_prefs WHERE player_uuid = ?1",
                params![player_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("read delete cooldown: {e}"))?
            .unwrap_or(0);
        if last_ts <= 0 {
            return Ok(0);
        }
        let elapsed = unix_now().saturating_sub(last_ts);
        let rem = horizon_baf2_proto::ISLAND_DELETE_COOLDOWN_SECS.saturating_sub(elapsed);
        Ok(rem.clamp(0, u32::MAX as i64) as u32)
    }

    pub fn record_player_reset_cooldown(&self, player_uuid: &str) -> Result<(), String> {
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "UPDATE player_prefs SET last_island_delete_or_reset_at = ?2 WHERE player_uuid = ?1",
            params![player_uuid, now],
        )
        .map_err(|e| format!("record_player_reset_cooldown: {e}"))?;
        Ok(())
    }

    /// Atomically deletes a solo owned island (`ADR-0021`):
    /// - Enforces anti-spam cooldown (`1 h`), ownership, `member_count == 1` (never destroys a shared Co-op!),
    ///   and requires at least 1 other owned or Co-op island so the player is never stranded without an island.
    /// - Cascades `island_members`, `island_voxel_blobs`, `island_state_blobs`, `island_coop_invites`,
    ///   and `player_island_inventories`.
    /// - Returns the fallback island selected as the player's new `active_island_id`.
    pub fn delete_solo_island(
        &self,
        island_id: &str,
        owner_uuid: &str,
    ) -> Result<WorldIslandRow, String> {
        let rem = self.get_delete_or_reset_cooldown_remaining(owner_uuid)?;
        if rem > 0 {
            return Err(format!(
                "Cooldown suppression/reset actif : réessayez dans {} min.",
                rem.div_ceil(60)
            ));
        }
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin delete_solo_island: {e}"))?;
        let is_owner: bool = tx
            .query_row(
                "SELECT 1 FROM islands WHERE island_id = ?1 AND owner_uuid = ?2 AND is_sandbox = 0",
                params![island_id, owner_uuid],
                |_| Ok(true),
            )
            .optional()
            .map_err(|e| format!("check delete owner: {e}"))?
            .unwrap_or(false);
        if !is_owner {
            return Err("Seul le propriétaire peut supprimer cette île.".to_owned());
        }
        let other_members: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM island_members WHERE island_id = ?1 AND player_uuid != ?2",
                params![island_id, owner_uuid],
                |r| r.get(0),
            )
            .map_err(|e| format!("count delete coop members: {e}"))?;
        if other_members > 0 {
            return Err(
                "Suppression bloquée : cette île a des membres Co-op. Transférez d'abord la propriété ou retirez les membres."
                    .to_owned(),
            );
        }
        let fallback: Option<WorldIslandRow> = tx
            .query_row(
                "SELECT i.island_id, i.grid_x, i.grid_z, i.owner_uuid, i.name, i.core_tier,
                        i.starwright_stage, i.starwright_done, i.star_forge_deliveries, i.power,
                        i.is_sandbox, i.allow_visitors, i.expanded_tier, i.has_relevant_data, i.last_active_at,
                        i.access_mode, i.icon_item, i.tagline
                 FROM islands i
                 JOIN island_members m ON m.island_id = i.island_id
                 WHERE m.player_uuid = ?1 AND i.island_id != ?2 AND i.is_sandbox = 0
                 ORDER BY CASE WHEN m.role = 'owner' THEN 0 ELSE 1 END, i.created_at ASC
                 LIMIT 1",
                params![owner_uuid, island_id],
                row_to_island,
            )
            .optional()
            .map_err(|e| format!("find fallback island for delete: {e}"))?;
        let Some(fallback_row) = fallback else {
            return Err(
                "Impossible de supprimer votre dernière île — utilisez « Réinitialiser T1 » à la place."
                    .to_owned(),
            );
        };

        let now = unix_now();
        let _ = tx.execute(
            "DELETE FROM player_last_locations WHERE island_id = ?1",
            params![island_id],
        );
        let _ = tx.execute(
            "DELETE FROM player_island_inventories WHERE island_id = ?1",
            params![island_id],
        );
        // Mark every member whose on-disk `.dat` belonged to this island so offline members
        // receive a clean starter inventory on next login instead of saving pre-reset `.dat` back.
        let members: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT player_uuid FROM island_members WHERE island_id = ?1")
                .map_err(|e| format!("list members reset_single_island: {e}"))?;
            stmt.query_map(params![island_id], |r| r.get(0))
                .map_err(|e| format!("map members reset_single_island: {e}"))?
                .filter_map(Result::ok)
                .collect()
        };
        for m_uuid in members {
            let key = format!("dat_island:{m_uuid}");
            let cur: Option<String> = tx
                .query_row(
                    "SELECT value FROM world_meta WHERE key = ?1",
                    params![&key],
                    |r| r.get(0),
                )
                .optional()
                .unwrap_or(None);
            if cur.is_none() || cur.as_deref() == Some(island_id) {
                let _ = tx.execute(
                    "INSERT INTO world_meta (key, value) VALUES (?1, '__reset__')
                     ON CONFLICT(key) DO UPDATE SET value = '__reset__'",
                    params![&key],
                );
            }
        }
        tx.execute(
            "DELETE FROM islands WHERE island_id = ?1 AND owner_uuid = ?2",
            params![island_id, owner_uuid],
        )
        .map_err(|e| format!("delete solo island row: {e}"))?;
        tx.execute(
            "UPDATE player_prefs
             SET active_island_id = ?2,
                 home_island_id = CASE WHEN home_island_id = ?3 THEN ?2 ELSE home_island_id END,
                 last_island_delete_or_reset_at = ?4
             WHERE player_uuid = ?1",
            params![owner_uuid, fallback_row.island_id, island_id, now],
        )
        .map_err(|e| format!("update prefs after delete_solo_island: {e}"))?;
        tx.commit().map_err(|e| format!("commit delete_solo_island: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();
        Ok(fallback_row)
    }

    /// Saves a player's full per-profile inventory (slots `0..41` + wear/damage) atomically (`ADR-0021`).
    pub fn save_profile_inventory(
        &self,
        player_uuid: &str,
        island_id: &str,
        slots: &[SavedProfileSlot],
        starter_kit_granted: bool,
    ) -> Result<(), String> {
        let now = unix_now();
        let json = serde_json::to_string(slots)
            .map_err(|e| format!("serialize profile inventory: {e}"))?;
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO player_island_inventories (player_uuid, island_id, inventory_json, starter_kit_granted, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(player_uuid, island_id) DO UPDATE SET
               inventory_json = excluded.inventory_json,
               starter_kit_granted = MAX(player_island_inventories.starter_kit_granted, excluded.starter_kit_granted),
               updated_at = excluded.updated_at",
            params![player_uuid, island_id, json, i32::from(starter_kit_granted), now],
        )
        .map_err(|e| format!("save_profile_inventory: {e}"))?;
        Ok(())
    }

    /// Loads a player's saved per-profile inventory for `island_id`, if any (`ADR-0021`).
    pub fn load_profile_inventory(
        &self,
        player_uuid: &str,
        island_id: &str,
    ) -> Result<Option<ProfileInventoryRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let raw: Option<(String, i64)> = conn
            .query_row(
                "SELECT inventory_json, starter_kit_granted FROM player_island_inventories
                 WHERE player_uuid = ?1 AND island_id = ?2",
                params![player_uuid, island_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("load_profile_inventory: {e}"))?;
        Ok(raw.map(|(json, kit)| ProfileInventoryRecord {
            slots: serde_json::from_str(&json).unwrap_or_default(),
            starter_kit_granted: kit != 0,
        }))
    }

    /// Returns the most recently saved `island_id` in `player_island_inventories` for `player_uuid`,
    /// used on login to detect if `.dat` still belongs to a previously active island (e.g. after
    /// being kicked from a Co-op island while offline) (`ADR-0021`).
    pub fn latest_inventory_island_for_player(
        &self,
        player_uuid: &str,
    ) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT island_id FROM player_island_inventories
             WHERE player_uuid = ?1
             ORDER BY updated_at DESC
             LIMIT 1",
            params![player_uuid],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| format!("latest_inventory_island_for_player: {e}"))
    }

    /// Clears saved profile inventories for `island_id` (used when an island is reset to T1).
    pub fn clear_profile_inventory_for_island(&self, island_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "DELETE FROM player_island_inventories WHERE island_id = ?1",
            params![island_id],
        )
        .map_err(|e| format!("clear_profile_inventory_for_island: {e}"))?;
        Ok(())
    }

    /// Loads all canonical modded achievement IDs unlocked by `player_uuid` (`ADR-0012`).
    pub fn load_player_achievements(&self, player_uuid: &str) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT achievement_id FROM player_achievements
                 WHERE player_uuid = ?1 ORDER BY unlocked_at ASC",
            )
            .map_err(|e| format!("prepare load_player_achievements: {e}"))?;
        let rows = stmt
            .query_map(params![player_uuid], |r| r.get::<_, String>(0))
            .map_err(|e| format!("query load_player_achievements: {e}"))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("row load_player_achievements: {e}"))?);
        }
        Ok(out)
    }

    /// Grants a modded achievement idempotently; returns `Ok(true)` ONLY on the first unlock!
    pub fn grant_player_achievement(
        &self,
        player_uuid: &str,
        achievement_id: &str,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO player_achievements (player_uuid, achievement_id, unlocked_at)
                 VALUES (?1, ?2, ?3)",
                params![player_uuid, achievement_id, unix_now()],
            )
            .map_err(|e| format!("grant_player_achievement: {e}"))?;
        Ok(changed > 0)
    }

    pub fn create_coop_invite(
        &self,
        island_id: &str,
        owner_uuid: &str,
        max_uses: u32,
        ttl_secs: i64,
    ) -> Result<String, String> {
        let role = self.get_member_role(island_id, owner_uuid)?;
        if role != Some(MemberRole::Owner) {
            return Err("Seul le propriétaire de l'île peut créer une invitation Co-op".into());
        }
        let now = unix_now();
        let expires_at = now + ttl_secs.clamp(300, 7 * 86400);
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        // Cryptographic random 8-char code + pure INSERT retry (never overwrites another island's code!)
        for attempt in 0..16u64 {
            let seed = os_random_u64()
                ^ ((now as u64).wrapping_mul(0x9e3779b97f4a7c15))
                ^ attempt.wrapping_mul(0x517cc1b727220a95);
            let code = format_coop_code(seed);
            let res = conn.execute(
                "INSERT INTO island_coop_invites (invite_code, island_id, created_by, expires_at, max_uses, uses_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                params![code, island_id, owner_uuid, expires_at, max_uses.clamp(1, 20)],
            );
            match res {
                Ok(_) => return Ok(code),
                Err(e) if e.to_string().contains("UNIQUE") => continue,
                Err(e) => return Err(format!("create_coop_invite: {e}")),
            }
        }
        Err("create_coop_invite: failed to allocate unique invite code".into())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn join_coop_by_code(
        &self,
        raw_code: &str,
        player_uuid: &str,
        display_name: &str,
    ) -> Result<WorldIslandRow, String> {
        self.join_coop_by_code_with_quota(raw_code, player_uuid, display_name, false)
    }

    pub fn join_coop_by_code_with_quota(
        &self,
        raw_code: &str,
        player_uuid: &str,
        display_name: &str,
        is_guest: bool,
    ) -> Result<WorldIslandRow, String> {
        let code = raw_code.trim().to_ascii_uppercase();
        let now = unix_now();
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin join_coop tx: {e}"))?;
        let island_id: Option<String> = tx
            .query_row(
                "SELECT island_id FROM island_coop_invites
                 WHERE invite_code = ?1 AND expires_at > ?2 AND uses_count < max_uses",
                params![code, now],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("lookup coop invite: {e}"))?;
        let Some(island_id) = island_id else {
            return Err(format!("Code Co-op invalide ou expiré : {code}"));
        };
        // P0-23: Verify membership, player Co-op quota & member cap BEFORE consuming a use on the invite code!
        let existing_role: Option<String> = tx
            .query_row(
                "SELECT role FROM island_members WHERE island_id = ?1 AND player_uuid = ?2",
                params![island_id, player_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("check existing coop member: {e}"))?;
        if existing_role.is_some() {
            return Err("Vous êtes déjà membre de cette île.".into());
        }
        let player_coop_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM island_members m
                 JOIN islands i ON i.island_id = m.island_id
                 WHERE m.player_uuid = ?1 AND m.role = 'coop' AND i.is_sandbox = 0",
                params![player_uuid],
                |r| r.get(0),
            )
            .map_err(|e| format!("count player coop memberships: {e}"))?;
        let max_coop = if is_guest {
            i64::from(horizon_baf2_proto::MAX_ISLANDS_GUEST)
        } else {
            i64::from(horizon_baf2_proto::MAX_COOP_ISLANDS_ACCOUNT)
        };
        if player_coop_count >= max_coop {
            return Err(if is_guest {
                "Mode Invité limité à 1 Co-op — créez un compte gratuit pour rejoindre jusqu'à 3 îles Co-op."
                    .into()
            } else {
                format!(
                    "Limite atteinte : vous êtes déjà membre de {player_coop_count}/{max_coop} îles Co-op."
                )
            });
        }
        let current_members: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM island_members WHERE island_id = ?1",
                params![island_id],
                |r| r.get(0),
            )
            .map_err(|e| format!("count island members: {e}"))?;
        if current_members >= MAX_ISLAND_COOP_MEMBERS as i64 {
            return Err(format!(
                "Cette île a atteint la limite maximale de {MAX_ISLAND_COOP_MEMBERS} membres Co-op."
            ));
        }
        let updated = tx
            .execute(
                "UPDATE island_coop_invites SET uses_count = uses_count + 1
                 WHERE invite_code = ?1 AND expires_at > ?2 AND uses_count < max_uses",
                params![code, now],
            )
            .map_err(|e| format!("redeem coop invite: {e}"))?;
        if updated == 0 {
            return Err(format!("Code Co-op épuisé : {code}"));
        }
        tx.execute(
            "INSERT INTO island_members (island_id, player_uuid, display_name, role, joined_at)
             VALUES (?1, ?2, ?3, 'coop', ?4)
             ON CONFLICT(island_id, player_uuid) DO UPDATE SET display_name = excluded.display_name",
            params![island_id, player_uuid, display_name, now],
        )
        .map_err(|e| format!("insert coop member: {e}"))?;
        tx.execute(
            "INSERT INTO player_prefs (player_uuid, display_name, home_island_id, active_island_id, last_seen_at)
             VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(player_uuid) DO UPDATE SET
               display_name = excluded.display_name,
               active_island_id = excluded.active_island_id,
               last_seen_at = excluded.last_seen_at",
            params![player_uuid, display_name, island_id, now],
        )
        .map_err(|e| format!("update player_prefs coop: {e}"))?;
        let row = tx
            .query_row(
                "SELECT island_id, grid_x, grid_z, owner_uuid, name, core_tier,
                        starwright_stage, starwright_done, star_forge_deliveries, power,
                        is_sandbox, allow_visitors, expanded_tier, has_relevant_data, last_active_at,
                        access_mode, icon_item, tagline
                 FROM islands WHERE island_id = ?1",
                params![island_id],
                row_to_island,
            )
            .map_err(|e| format!("load joined island: {e}"))?;
        tx.commit().map_err(|e| format!("commit join_coop: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();
        Ok(row)
    }

    #[allow(dead_code)]
    pub fn kick_coop_member(
        &self,
        island_id: &str,
        owner_uuid: &str,
        target_name: &str,
    ) -> Result<bool, String> {
        Ok(self
            .kick_coop_member_returning_uuid(island_id, owner_uuid, target_name)?
            .is_some())
    }

    /// Removes a Co-op member by display name (owner-only), resets their `active_island_id`
    /// in `player_prefs`, and returns their `player_uuid` so live runtime slots can immediately
    /// revoke permissions and evacuate them (`P0-23`).
    pub fn kick_coop_member_returning_uuid(
        &self,
        island_id: &str,
        owner_uuid: &str,
        target_name: &str,
    ) -> Result<Option<String>, String> {
        if self.get_member_role(island_id, owner_uuid)? != Some(MemberRole::Owner) {
            return Err("Seul le propriétaire peut retirer un membre Co-op".into());
        }
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin kick_coop_member: {e}"))?;
        let kicked_uuid: Option<String> = tx
            .query_row(
                "SELECT player_uuid FROM island_members
                 WHERE island_id = ?1 AND role = 'coop' AND LOWER(display_name) = LOWER(?2)
                 LIMIT 1",
                params![island_id, target_name.trim()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("find kick_coop_member: {e}"))?;
        let Some(kicked_uuid) = kicked_uuid else {
            return Ok(None);
        };
        tx.execute(
            "DELETE FROM island_members WHERE island_id = ?1 AND player_uuid = ?2 AND role = 'coop'",
            params![island_id, kicked_uuid],
        )
        .map_err(|e| format!("delete kick_coop_member: {e}"))?;
        tx.execute(
            "UPDATE player_prefs
             SET active_island_id = CASE
                 WHEN home_island_id IS NOT NULL AND home_island_id != ?1 THEN home_island_id
                 ELSE NULL
             END
             WHERE player_uuid = ?2 AND active_island_id = ?1",
            params![island_id, kicked_uuid],
        )
        .map_err(|e| format!("reset kicked active_island_id: {e}"))?;
        let _ = tx.execute(
            "DELETE FROM player_last_locations WHERE player_uuid = ?1 AND island_id = ?2",
            params![kicked_uuid, island_id],
        );
        tx.commit().map_err(|e| format!("commit kick_coop_member: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();
        Ok(Some(kicked_uuid))
    }

    pub fn leave_coop_island(&self, island_id: &str, player_uuid: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin leave_coop_island: {e}"))?;
        let deleted = tx
            .execute(
                "DELETE FROM island_members WHERE island_id = ?1 AND player_uuid = ?2 AND role = 'coop'",
                params![island_id, player_uuid],
            )
            .map_err(|e| format!("leave_coop_island: {e}"))?;
        if deleted > 0 {
            tx.execute(
                "UPDATE player_prefs
                 SET active_island_id = CASE
                     WHEN home_island_id IS NOT NULL AND home_island_id != ?1 THEN home_island_id
                     ELSE NULL
                 END
                 WHERE player_uuid = ?2 AND active_island_id = ?1",
                params![island_id, player_uuid],
            )
            .map_err(|e| format!("reset leaver active_island_id: {e}"))?;
            let _ = tx.execute(
                "DELETE FROM player_last_locations WHERE player_uuid = ?1 AND island_id = ?2",
                params![player_uuid, island_id],
            );
        }
        tx.commit().map_err(|e| format!("commit leave_coop_island: {e}"))?;
        drop(conn);
        if deleted > 0 {
            self.invalidate_member_role_cache();
        }
        Ok(deleted > 0)
    }

    /// Top industrial islands deduplicated to at most 1 best owned island per owner (`ADR-0021`).
    pub fn leaderboard(&self, limit: usize) -> Result<Vec<LeaderboardRow>, String> {
        let conn = self.ro_conn.lock().map_err(|_| "world_db ro mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "WITH ranked AS (
                    SELECT i.island_id, i.name, i.icon_item, i.tagline, i.owner_uuid,
                           COALESCE((SELECT m.display_name FROM island_members m WHERE m.island_id = i.island_id AND m.role = 'owner' LIMIT 1), 'Engineer') AS owner_name,
                           i.core_tier, i.star_forge_deliveries, i.power,
                           (SELECT COUNT(*) FROM island_members m WHERE m.island_id = i.island_id) AS member_count,
                           i.allow_visitors, i.access_mode, i.grid_x, i.grid_z, i.created_at,
                           ROW_NUMBER() OVER (
                               PARTITION BY i.owner_uuid
                               ORDER BY i.core_tier DESC, i.star_forge_deliveries DESC, i.power DESC, i.created_at ASC
                           ) AS owner_rank
                    FROM islands i
                    WHERE i.is_sandbox = 0
                 )
                 SELECT island_id, name, icon_item, tagline, owner_uuid, owner_name,
                        core_tier, star_forge_deliveries, power, member_count,
                        allow_visitors, access_mode, grid_x, grid_z
                 FROM ranked
                 WHERE owner_rank = 1
                 ORDER BY core_tier DESC, star_forge_deliveries DESC, power DESC, created_at ASC
                 LIMIT ?1",
            )
            .map_err(|e| format!("prepare leaderboard: {e}"))?;
        let rows = stmt
            .query_map(params![limit.clamp(1, 100) as i64], |r| {
                let allow_visitors = r.get::<_, i64>(10)? != 0;
                let access_raw: Option<String> = r.get(11)?;
                let access_mode = horizon_baf2_proto::IslandAccessMode::from_db(
                    access_raw.as_deref(),
                    allow_visitors,
                );
                let icon_raw: String = r.get(2)?;
                Ok(LeaderboardRow {
                    island_id: r.get(0)?,
                    name: r.get(1)?,
                    icon_item: horizon_baf2_proto::sanitize_island_icon(&icon_raw).to_owned(),
                    tagline: r.get(3)?,
                    owner_uuid: r.get(4)?,
                    owner_name: r.get(5)?,
                    core_tier: r.get::<_, i64>(6)?.max(1) as u32,
                    star_forge_deliveries: r.get::<_, i64>(7)?.max(0) as u32,
                    power: r.get(8)?,
                    member_count: r.get::<_, i64>(9)?.max(1) as u32,
                    allow_visitors,
                    access_mode,
                    grid_x: r.get(12)?,
                    grid_z: r.get(13)?,
                })
            })
            .map_err(|e| format!("query leaderboard: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn inspect_guest(
        &self,
        guest_uuid: &str,
        target_uuid: Option<&str>,
    ) -> Result<GuestInspection, String> {
        // Inspect ONLY an island OWNED by `guest_uuid` (never a co-op partner's island -> prevents P0-28!)
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let guest_owned_island: Option<WorldIslandRow> = conn
            .query_row(
                "SELECT island_id, grid_x, grid_z, owner_uuid, name, core_tier,
                        starwright_stage, starwright_done, star_forge_deliveries, power,
                        is_sandbox, allow_visitors, expanded_tier, has_relevant_data, last_active_at,
                        access_mode, icon_item, tagline
                 FROM islands
                 WHERE owner_uuid = ?1 AND is_sandbox = 0
                 LIMIT 1",
                params![guest_uuid],
                row_to_island,
            )
            .optional()
            .map_err(|e| format!("inspect_guest owned island: {e}"))?;
        let has_pref: bool = conn
            .query_row(
                "SELECT 1 FROM player_prefs WHERE player_uuid = ?1",
                params![guest_uuid],
                |_| Ok(true),
            )
            .optional()
            .map_err(|e| format!("inspect_guest pref: {e}"))?
            .unwrap_or(false);
        let has_coop_membership: bool = conn
            .query_row(
                "SELECT 1 FROM island_members WHERE player_uuid = ?1 AND role = 'coop' LIMIT 1",
                params![guest_uuid],
                |_| Ok(true),
            )
            .optional()
            .map_err(|e| format!("inspect_guest coop: {e}"))?
            .unwrap_or(false);
        drop(conn);

        let target_has_island = match target_uuid {
            Some(tid) => Some(self.find_primary_island_for_player(tid)?.is_some()),
            None => None,
        };

        if let Some(isl) = guest_owned_island {
            let relevant = isl.has_relevant_data
                || isl.core_tier > 1
                || isl.star_forge_deliveries > 0
                || isl.power > 10.0;
            Ok(GuestInspection {
                guest_uuid: guest_uuid.to_owned(),
                exists: true,
                has_relevant_data: relevant,
                island_id: Some(isl.island_id),
                island_name: Some(isl.name),
                core_tier: isl.core_tier,
                target_has_island,
            })
        } else {
            Ok(GuestInspection {
                guest_uuid: guest_uuid.to_owned(),
                exists: has_pref || has_coop_membership,
                has_relevant_data: false,
                island_id: None,
                island_name: None,
                core_tier: 0,
                target_has_island,
            })
        }
    }

    /// Executes an atomic, anti-dupe Guest -> Account merge inside a single SQLite transaction
    /// and deletes all legacy Guest rows + Horizon `players/data/<guest_uuid>.dat` (zero zombies).
    /// `surplus_items` is given as it is: with `SurplusToRecovery` the starter kit is taken off
    /// here, once, from it and from what the Guest's island holds.
    pub fn merge_guest_into(
        &self,
        guest_uuid: &str,
        target_uuid: &str,
        target_name: &str,
        requested_strategy: GuestMergeStrategy,
        surplus_items: &[RecoveryItem],
        world_dir: Option<&Path>,
    ) -> Result<GuestMergeOutcome, String> {
        let now = unix_now();
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin merge_guest_into tx: {e}"))?;

        let guest_island_id: Option<String> = tx
            .query_row(
                "SELECT island_id FROM islands WHERE owner_uuid = ?1 AND is_sandbox = 0 LIMIT 1",
                params![guest_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("find guest island: {e}"))?;

        // Track target's OWNED island separately from Co-op membership so `ReplaceTarget` NEVER deletes
        // another player's Co-op island (`P0-28`)!
        let target_owned_island_id: Option<String> = tx
            .query_row(
                "SELECT island_id FROM islands WHERE owner_uuid = ?1 AND is_sandbox = 0 LIMIT 1",
                params![target_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("find target owned island: {e}"))?;

        let target_island_id: Option<String> = tx
            .query_row(
                "SELECT i.island_id FROM islands i
                 JOIN island_members m ON m.island_id = i.island_id
                 WHERE m.player_uuid = ?1 AND i.is_sandbox = 0
                 ORDER BY CASE WHEN m.role = 'owner' THEN 0 ELSE 1 END LIMIT 1",
                params![target_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("find target island: {e}"))?;

        // Helper: count non-guest members on `guest_island_id` so we never destroy a shared Co-op factory!
        let guest_island_other_members: i64 = if let Some(g_isl) = guest_island_id.as_deref() {
            tx.query_row(
                "SELECT COUNT(*) FROM island_members WHERE island_id = ?1 AND player_uuid != ?2",
                params![g_isl, guest_uuid],
                |r| r.get(0),
            )
            .unwrap_or(0)
        } else {
            0
        };

        // Transfer any Co-op memberships the Guest held on OTHER players' islands to `target_uuid` (`P0-28`)!
        if guest_uuid != target_uuid {
            let coop_islands: Vec<String> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT island_id FROM island_members
                         WHERE player_uuid = ?1 AND role = 'coop'",
                    )
                    .map_err(|e| format!("list guest coop memberships: {e}"))?;
                let list: Vec<String> = stmt
                    .query_map(params![guest_uuid], |r| r.get(0))
                    .map_err(|e| format!("map guest coop memberships: {e}"))?
                    .filter_map(Result::ok)
                    .collect();
                list
            };
            for c_isl in coop_islands {
                tx.execute(
                    "INSERT OR IGNORE INTO island_members (island_id, player_uuid, display_name, role, joined_at)
                     VALUES (?1, ?2, ?3, 'coop', ?4)",
                    params![c_isl, target_uuid, target_name, now],
                )
                .map_err(|e| format!("transfer coop membership: {e}"))?;
                // Preserve the guest's isolated profile inventory on shared Co-op islands too (`P0-dupe`).
                let _ = tx.execute(
                    "UPDATE OR IGNORE player_island_inventories
                     SET player_uuid = ?2
                     WHERE player_uuid = ?1 AND island_id = ?3",
                    params![guest_uuid, target_uuid, c_isl],
                );
            }
        }

        let mut active_island_id = target_island_id.clone();
        let mut recovered_items_count = 0usize;
        let mut should_migrate_playerdata = false;

        match requested_strategy {
            GuestMergeStrategy::PromoteInPlace => {
                // Same UUID upgraded in place — just update display names everywhere
                tx.execute(
                    "UPDATE island_members SET display_name = ?2 WHERE player_uuid = ?1",
                    params![target_uuid, target_name],
                )
                .map_err(|e| format!("promote member name: {e}"))?;
                tx.execute(
                    "UPDATE islands SET name = ?2, updated_at = ?3
                     WHERE owner_uuid = ?1 AND name LIKE 'Usine de %'",
                    params![target_uuid, format!("Usine de {target_name}"), now],
                )
                .map_err(|e| format!("promote island name: {e}"))?;
                tx.execute(
                    "UPDATE player_prefs SET display_name = ?2, last_seen_at = ?3 WHERE player_uuid = ?1",
                    params![target_uuid, target_name, now],
                )
                .map_err(|e| format!("promote prefs: {e}"))?;
                active_island_id = guest_island_id.or(target_island_id);
                tx.commit().map_err(|e| format!("commit promote: {e}"))?;
                return Ok(GuestMergeOutcome {
                    strategy_applied: GuestMergeStrategy::PromoteInPlace,
                    guest_uuid: guest_uuid.to_owned(),
                    target_uuid: target_uuid.to_owned(),
                    active_island_id,
                    recovered_items_count: 0,
                    guest_deleted: false,
                    playerdata_removed: false,
                });
            }
            GuestMergeStrategy::TransferIsland => {
                if let Some(g_isl) = guest_island_id.as_deref()
                    && target_island_id.is_none()
                {
                    tx.execute(
                        "UPDATE islands SET owner_uuid = ?2, name = ?3, updated_at = ?4
                         WHERE island_id = ?1 AND owner_uuid = ?5",
                        params![g_isl, target_uuid, format!("Usine de {target_name}"), now, guest_uuid],
                    )
                    .map_err(|e| format!("transfer island owner: {e}"))?;
                    tx.execute(
                        "DELETE FROM island_members WHERE island_id = ?1 AND player_uuid = ?2",
                        params![g_isl, guest_uuid],
                    )
                    .map_err(|e| format!("delete guest member: {e}"))?;
                    tx.execute(
                        "INSERT OR REPLACE INTO island_members (island_id, player_uuid, display_name, role, joined_at)
                         VALUES (?1, ?2, ?3, 'owner', ?4)",
                        params![g_isl, target_uuid, target_name, now],
                    )
                    .map_err(|e| format!("insert target owner: {e}"))?;
                    let _ = tx.execute(
                        "UPDATE OR REPLACE player_island_inventories SET player_uuid = ?2 WHERE player_uuid = ?1 AND island_id = ?3",
                        params![guest_uuid, target_uuid, g_isl],
                    );
                    active_island_id = Some(g_isl.to_owned());
                    should_migrate_playerdata = true;
                } else if let Some(g_isl) = guest_island_id.as_deref() {
                    // ADR-0021: If target already owns an island but still has a free owned slot (< 3),
                    // automatically adopt the Guest's island into a new profile slot instead of destroying it!
                    let target_owned_cnt: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM islands WHERE owner_uuid = ?1 AND is_sandbox = 0",
                            params![target_uuid],
                            |r| r.get(0),
                        )
                        .unwrap_or(0);
                    let g_relevant: bool = tx
                        .query_row(
                            "SELECT has_relevant_data OR core_tier > 1 OR star_forge_deliveries > 0 OR power > 10.0 FROM islands WHERE island_id = ?1",
                            params![g_isl],
                            |r| r.get::<_, i64>(0),
                        )
                        .unwrap_or(0)
                        != 0;
                    if g_relevant
                        && target_owned_cnt < i64::from(horizon_baf2_proto::MAX_OWNED_ISLANDS_ACCOUNT)
                    {
                        tx.execute(
                            "UPDATE islands SET owner_uuid = ?2, name = ?3, updated_at = ?4
                             WHERE island_id = ?1 AND owner_uuid = ?5",
                            params![
                                g_isl,
                                target_uuid,
                                format!("Usine de {target_name} #{}", target_owned_cnt + 1),
                                now,
                                guest_uuid,
                            ],
                        )
                        .map_err(|e| format!("adopt guest island owner: {e}"))?;
                        tx.execute(
                            "DELETE FROM island_members WHERE island_id = ?1 AND player_uuid = ?2",
                            params![g_isl, guest_uuid],
                        )
                        .map_err(|e| format!("delete adopted guest member: {e}"))?;
                        tx.execute(
                            "INSERT OR REPLACE INTO island_members (island_id, player_uuid, display_name, role, joined_at)
                             VALUES (?1, ?2, ?3, 'owner', ?4)",
                            params![g_isl, target_uuid, target_name, now],
                        )
                        .map_err(|e| format!("insert adopted target owner: {e}"))?;
                        let _ = tx.execute(
                            "UPDATE OR REPLACE player_island_inventories SET player_uuid = ?2 WHERE player_uuid = ?1 AND island_id = ?3",
                            params![guest_uuid, target_uuid, g_isl],
                        );
                        active_island_id = Some(g_isl.to_owned());
                    } else {
                        promote_oldest_coop_or_delete_guest_island(
                            &tx,
                            g_isl,
                            guest_uuid,
                            guest_island_other_members,
                            now,
                        )?;
                    }
                }
            }
            GuestMergeStrategy::AdoptAsNewSlot => {
                if let Some(g_isl) = guest_island_id.as_deref() {
                    let target_owned_cnt: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM islands WHERE owner_uuid = ?1 AND is_sandbox = 0",
                            params![target_uuid],
                            |r| r.get(0),
                        )
                        .unwrap_or(0);
                    if target_owned_cnt < i64::from(horizon_baf2_proto::MAX_OWNED_ISLANDS_ACCOUNT) {
                        let new_name = if target_owned_cnt == 0 {
                            format!("Usine de {target_name}")
                        } else {
                            format!("Usine de {target_name} #{}", target_owned_cnt + 1)
                        };
                        tx.execute(
                            "UPDATE islands SET owner_uuid = ?2, name = ?3, updated_at = ?4
                             WHERE island_id = ?1 AND owner_uuid = ?5",
                            params![g_isl, target_uuid, new_name, now, guest_uuid],
                        )
                        .map_err(|e| format!("adopt_as_new_slot owner: {e}"))?;
                        tx.execute(
                            "DELETE FROM island_members WHERE island_id = ?1 AND player_uuid = ?2",
                            params![g_isl, guest_uuid],
                        )
                        .map_err(|e| format!("adopt_as_new_slot clean guest member: {e}"))?;
                        tx.execute(
                            "INSERT OR REPLACE INTO island_members (island_id, player_uuid, display_name, role, joined_at)
                             VALUES (?1, ?2, ?3, 'owner', ?4)",
                            params![g_isl, target_uuid, target_name, now],
                        )
                        .map_err(|e| format!("adopt_as_new_slot bind owner: {e}"))?;
                        let _ = tx.execute(
                            "UPDATE OR REPLACE player_island_inventories SET player_uuid = ?2 WHERE player_uuid = ?1 AND island_id = ?3",
                            params![guest_uuid, target_uuid, g_isl],
                        );
                        active_island_id = Some(g_isl.to_owned());
                        if target_owned_cnt == 0 {
                            should_migrate_playerdata = true;
                        }
                    } else {
                        // Slots full (3/3): gracefully preserve non-starter items in Recovery Chest!
                        let mut combined_items: Vec<RecoveryItem> = surplus_items.to_vec();
                        if guest_island_other_members == 0
                            && let Ok(Some(state_json)) = tx
                                .query_row(
                                    "SELECT state_json FROM island_state_blobs WHERE island_id = ?1",
                                    params![g_isl],
                                    |r| r.get::<_, String>(0),
                                )
                                .optional()
                        {
                            combined_items.extend(extract_recovery_items_from_state_json(&state_json));
                        }
                        let final_items = crate::multiplayer::filter_non_starter_items(&combined_items);
                        if !final_items.is_empty() {
                            let items_json = serde_json::to_string(&final_items)
                                .map_err(|e| format!("serialize recovery items: {e}"))?;
                            tx.execute(
                                "INSERT INTO recovery_chests (target_player_uuid, target_island_id, source_guest_uuid, items_json, created_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5)",
                                params![target_uuid, target_island_id, guest_uuid, items_json, now],
                            )
                            .map_err(|e| format!("insert recovery chest: {e}"))?;
                            recovered_items_count = final_items.len();
                        }
                        promote_oldest_coop_or_delete_guest_island(
                            &tx,
                            g_isl,
                            guest_uuid,
                            guest_island_other_members,
                            now,
                        )?;
                    }
                }
            }
            GuestMergeStrategy::SurplusToRecovery => {
                // What the caller sends and what the Guest's saved island holds in its silos and on
                // its belts (`P0-27`), less one starter kit taken off the whole: the filter also
                // merges the piles of one item.
                let mut combined_items: Vec<RecoveryItem> = surplus_items.to_vec();
                if let Some(g_isl) = guest_island_id.as_deref()
                    && guest_island_other_members == 0
                    && let Ok(Some(state_json)) = tx
                        .query_row(
                            "SELECT state_json FROM island_state_blobs WHERE island_id = ?1",
                            params![g_isl],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()
                {
                    combined_items.extend(extract_recovery_items_from_state_json(&state_json));
                }
                let final_items = crate::multiplayer::filter_non_starter_items(&combined_items);

                if !final_items.is_empty() {
                    let items_json = serde_json::to_string(&final_items)
                        .map_err(|e| format!("serialize recovery items: {e}"))?;
                    tx.execute(
                        "INSERT INTO recovery_chests (target_player_uuid, target_island_id, source_guest_uuid, items_json, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![target_uuid, target_island_id, guest_uuid, items_json, now],
                    )
                    .map_err(|e| format!("insert recovery chest: {e}"))?;
                    recovered_items_count = final_items.len();
                }
                if let Some(g_isl) = guest_island_id.as_deref() {
                    promote_oldest_coop_or_delete_guest_island(
                        &tx,
                        g_isl,
                        guest_uuid,
                        guest_island_other_members,
                        now,
                    )?;
                }
            }
            GuestMergeStrategy::ReplaceTarget => {
                if let Some(g_isl) = guest_island_id.as_deref() {
                    // ONLY delete `target_owned_island_id` (`AND owner_uuid = target_uuid`), NEVER a co-op partner's island!
                    if let Some(old_t) = target_owned_island_id.as_deref()
                        && old_t != g_isl
                    {
                        tx.execute(
                            "DELETE FROM islands WHERE island_id = ?1 AND owner_uuid = ?2",
                            params![old_t, target_uuid],
                        )
                        .map_err(|e| format!("delete replaced target island: {e}"))?;
                    }
                    tx.execute(
                        "UPDATE islands SET owner_uuid = ?2, name = ?3, updated_at = ?4
                         WHERE island_id = ?1 AND owner_uuid = ?5",
                        params![g_isl, target_uuid, format!("Usine de {target_name}"), now, guest_uuid],
                    )
                    .map_err(|e| format!("replace target owner: {e}"))?;
                    tx.execute(
                        "DELETE FROM island_members WHERE island_id = ?1 AND player_uuid = ?2",
                        params![g_isl, guest_uuid],
                    )
                    .map_err(|e| format!("clean old guest member: {e}"))?;
                    tx.execute(
                        "INSERT OR REPLACE INTO island_members (island_id, player_uuid, display_name, role, joined_at)
                         VALUES (?1, ?2, ?3, 'owner', ?4)",
                        params![g_isl, target_uuid, target_name, now],
                    )
                    .map_err(|e| format!("bind target owner: {e}"))?;
                    let _ = tx.execute(
                        "UPDATE OR REPLACE player_island_inventories SET player_uuid = ?2 WHERE player_uuid = ?1 AND island_id = ?3",
                        params![guest_uuid, target_uuid, g_isl],
                    );
                    active_island_id = Some(g_isl.to_owned());
                    should_migrate_playerdata = true;
                }
            }
            GuestMergeStrategy::DiscardGuest => {
                if let Some(g_isl) = guest_island_id.as_deref() {
                    promote_oldest_coop_or_delete_guest_island(
                        &tx,
                        g_isl,
                        guest_uuid,
                        guest_island_other_members,
                        now,
                    )?;
                }
            }
        }

        // Read guest & target preferences BEFORE deleting the guest row so user preferences
        // transfer cleanly onto brand-new targets without ever clobbering an established account.
        let guest_prefs: Option<PlayerPrefsRow> = if guest_uuid != target_uuid {
            tx.query_row(
                "SELECT tutorial_dismissed, quest_guide_disabled, welcomed, pvp_opt_in,
                        auto_step, dynamic_render_distance, wilds_minimap_mode
                 FROM player_prefs WHERE player_uuid = ?1",
                params![guest_uuid],
                |r| {
                    Ok(PlayerPrefsRow {
                        tutorial_dismissed: r.get::<_, i64>(0)? != 0,
                        quest_guide_disabled: r.get::<_, i64>(1)? != 0,
                        welcomed: r.get::<_, i64>(2)? != 0,
                        pvp_opt_in: r.get::<_, i64>(3)? != 0,
                        auto_step: r.get::<_, i64>(4)? != 0,
                        dynamic_render_distance: r.get::<_, i64>(5)? != 0,
                        wilds_minimap_mode: r.get::<_, i64>(6)?.clamp(0, 2) as u8,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("read guest prefs before merge: {e}"))?
        } else {
            None
        };
        let guest_chat_colors: Option<(String, String)> = tx
            .query_row(
                "SELECT name_color, chat_color FROM player_prefs WHERE player_uuid = ?1 AND ?1 <> ?2",
                params![guest_uuid, target_uuid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("read guest chat colours before merge: {e}"))?;
        let target_prefs: Option<PlayerPrefsRow> = tx
            .query_row(
                "SELECT tutorial_dismissed, quest_guide_disabled, welcomed, pvp_opt_in,
                        auto_step, dynamic_render_distance, wilds_minimap_mode
                 FROM player_prefs WHERE player_uuid = ?1",
                params![target_uuid],
                |r| {
                    Ok(PlayerPrefsRow {
                        tutorial_dismissed: r.get::<_, i64>(0)? != 0,
                        quest_guide_disabled: r.get::<_, i64>(1)? != 0,
                        welcomed: r.get::<_, i64>(2)? != 0,
                        pvp_opt_in: r.get::<_, i64>(3)? != 0,
                        auto_step: r.get::<_, i64>(4)? != 0,
                        dynamic_render_distance: r.get::<_, i64>(5)? != 0,
                        wilds_minimap_mode: r.get::<_, i64>(6)?.clamp(0, 2) as u8,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("read target prefs before merge: {e}"))?;

        let merged_prefs = match (target_prefs, guest_prefs) {
            (Some(t), Some(g)) => PlayerPrefsRow {
                tutorial_dismissed: t.tutorial_dismissed || g.tutorial_dismissed,
                quest_guide_disabled: t.quest_guide_disabled,
                welcomed: t.welcomed || g.welcomed,
                pvp_opt_in: t.pvp_opt_in,
                auto_step: t.auto_step,
                dynamic_render_distance: t.dynamic_render_distance,
                wilds_minimap_mode: t.wilds_minimap_mode,
            },
            (Some(t), None) => t,
            (None, Some(g)) => g,
            (None, None) => PlayerPrefsRow::default(),
        };

        // Always eliminate EVERY remaining guest record when guest_uuid != target_uuid (zero zombies!)
        // Transfer all unlocked modded achievements atomically before purging guest rows (`ADR-0012`).
        let mut guest_deleted = false;
        if guest_uuid != target_uuid {
            let _ = tx.execute(
                "INSERT OR IGNORE INTO player_achievements (player_uuid, achievement_id, unlocked_at)
                 SELECT ?1, achievement_id, unlocked_at FROM player_achievements WHERE player_uuid = ?2",
                params![target_uuid, guest_uuid],
            );
            let _ = tx.execute(
                "INSERT OR IGNORE INTO player_ignores (player_uuid, ignored_uuid, ignored_name, created_at)
                 SELECT ?1, ignored_uuid, ignored_name, created_at FROM player_ignores
                 WHERE player_uuid = ?2 AND ignored_uuid != ?1",
                params![target_uuid, guest_uuid],
            );
            let _ = tx.execute(
                "DELETE FROM player_ignores WHERE player_uuid = ?1 OR ignored_uuid = ?1",
                params![guest_uuid],
            );
            let _ = tx.execute(
                "DELETE FROM pending_death_restores WHERE player_uuid = ?1",
                params![guest_uuid],
            );
            let _ = tx.execute(
                "DELETE FROM combat_log_penalties WHERE player_uuid = ?1",
                params![guest_uuid],
            );
            // Transfer any unclaimed recovery chests owned by the Guest to the permanent account!
            let _ = tx.execute(
                "UPDATE recovery_chests
                 SET target_player_uuid = ?1,
                     target_island_id = COALESCE(?3, target_island_id)
                 WHERE target_player_uuid = ?2 AND claimed_at IS NULL",
                params![target_uuid, guest_uuid, active_island_id],
            );
            if should_migrate_playerdata {
                let loc_sql = if requested_strategy == GuestMergeStrategy::ReplaceTarget {
                    "INSERT OR REPLACE INTO player_last_locations (
                        player_uuid, dim_id, pos_x, pos_y, pos_z, yaw, pitch,
                        island_id, rel_x, rel_z, wilds_seed, wilds_biome,
                        was_staff_mode, lab_zone, updated_at
                     )
                     SELECT ?1, dim_id, pos_x, pos_y, pos_z, yaw, pitch,
                            island_id, rel_x, rel_z, wilds_seed, wilds_biome,
                            0, NULL, updated_at
                     FROM player_last_locations WHERE player_uuid = ?2"
                } else {
                    "INSERT OR IGNORE INTO player_last_locations (
                        player_uuid, dim_id, pos_x, pos_y, pos_z, yaw, pitch,
                        island_id, rel_x, rel_z, wilds_seed, wilds_biome,
                        was_staff_mode, lab_zone, updated_at
                     )
                     SELECT ?1, dim_id, pos_x, pos_y, pos_z, yaw, pitch,
                            island_id, rel_x, rel_z, wilds_seed, wilds_biome,
                            0, NULL, updated_at
                     FROM player_last_locations WHERE player_uuid = ?2"
                };
                let _ = tx.execute(loc_sql, params![target_uuid, guest_uuid]);
            }
            let _ = tx.execute(
                "DELETE FROM player_last_locations WHERE player_uuid = ?1",
                params![guest_uuid],
            );
            let _ = tx.execute(
                "DELETE FROM player_achievements WHERE player_uuid = ?1",
                params![guest_uuid],
            );
            let _ = tx.execute(
                "DELETE FROM player_island_inventories WHERE player_uuid = ?1",
                params![guest_uuid],
            );
            let _ = tx.execute(
                "DELETE FROM world_meta WHERE key = ?1",
                params![format!("dat_island:{guest_uuid}")],
            );
            // Track which island `target_uuid`'s on-disk `.dat` file actually belongs to so an
            // adopted Guest island (`should_migrate_playerdata == false`) NEVER gets overwritten
            // by `target`'s prior island `.dat` on next login!
            let target_dat_key = format!("dat_island:{target_uuid}");
            if should_migrate_playerdata {
                if let Some(ref act_id) = active_island_id {
                    let _ = tx.execute(
                        "INSERT INTO world_meta (key, value) VALUES (?1, ?2)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        params![&target_dat_key, act_id],
                    );
                }
            } else if let Some(ref prev_target_isl) = target_island_id {
                let _ = tx.execute(
                    "INSERT OR IGNORE INTO world_meta (key, value) VALUES (?1, ?2)",
                    params![&target_dat_key, prev_target_isl],
                );
            }
            let m_del = tx
                .execute(
                    "DELETE FROM island_members WHERE player_uuid = ?1",
                    params![guest_uuid],
                )
                .map_err(|e| format!("purge guest memberships: {e}"))?;
            let p_del = tx
                .execute(
                    "DELETE FROM player_prefs WHERE player_uuid = ?1",
                    params![guest_uuid],
                )
                .map_err(|e| format!("purge guest prefs: {e}"))?;
            guest_deleted = m_del > 0 || p_del > 0 || guest_island_id.is_some();
        }

        // Update target player_prefs (preserving explicit target prefs or adopting guest prefs)
        tx.execute(
            "INSERT INTO player_prefs (
                player_uuid, display_name, home_island_id, active_island_id,
                tutorial_dismissed, quest_guide_disabled, welcomed, pvp_opt_in,
                auto_step, dynamic_render_distance, wilds_minimap_mode, last_seen_at
             ) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(player_uuid) DO UPDATE SET
               display_name = excluded.display_name,
               home_island_id = COALESCE(excluded.home_island_id, player_prefs.home_island_id),
               active_island_id = COALESCE(excluded.active_island_id, player_prefs.active_island_id),
               tutorial_dismissed = excluded.tutorial_dismissed,
               quest_guide_disabled = excluded.quest_guide_disabled,
               welcomed = excluded.welcomed,
               pvp_opt_in = excluded.pvp_opt_in,
               auto_step = excluded.auto_step,
               dynamic_render_distance = excluded.dynamic_render_distance,
               wilds_minimap_mode = excluded.wilds_minimap_mode,
               last_seen_at = excluded.last_seen_at",
            params![
                target_uuid,
                target_name,
                active_island_id,
                i32::from(merged_prefs.tutorial_dismissed),
                i32::from(merged_prefs.quest_guide_disabled),
                i32::from(merged_prefs.welcomed),
                i32::from(merged_prefs.pvp_opt_in),
                i32::from(merged_prefs.auto_step),
                i32::from(merged_prefs.dynamic_render_distance),
                i32::from(merged_prefs.wilds_minimap_mode),
                now,
            ],
        )
        .map_err(|e| format!("upsert target prefs: {e}"))?;
        // The guest's chat colours fill the ones the account has not picked.
        if let Some((name_color, chat_color)) = guest_chat_colors {
            tx.execute(
                "UPDATE player_prefs SET
                   name_color = CASE WHEN name_color = '' THEN ?2 ELSE name_color END,
                   chat_color = CASE WHEN chat_color = '' THEN ?3 ELSE chat_color END
                 WHERE player_uuid = ?1",
                params![target_uuid, name_color, chat_color],
            )
            .map_err(|e| format!("adopt guest chat colours: {e}"))?;
        }

        tx.commit().map_err(|e| format!("commit merge_guest_into: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();

        let playerdata_removed = if guest_uuid != target_uuid {
            if should_migrate_playerdata {
                let overwrite = requested_strategy == GuestMergeStrategy::ReplaceTarget;
                migrate_or_remove_horizon_playerdata(world_dir, guest_uuid, target_uuid, overwrite)
            } else {
                remove_horizon_playerdata(world_dir, guest_uuid)
            }
        } else {
            false
        };

        Ok(GuestMergeOutcome {
            strategy_applied: requested_strategy,
            guest_uuid: guest_uuid.to_owned(),
            target_uuid: target_uuid.to_owned(),
            active_island_id,
            recovered_items_count,
            guest_deleted,
            playerdata_removed,
        })
    }

    /// Purges a batch of expired empty Guests from `baf2-world.sqlite` and Horizon `players/data/`.
    /// Strictly enforces `AND owner_uuid = ?2` and zero co-op partners so another player's island is NEVER deleted (`P0-28`)!
    pub fn purge_empty_guests(
        &self,
        guest_uuids: &[String],
        world_dir: Option<&Path>,
    ) -> Result<usize, String> {
        let mut purged = 0usize;
        for gid in guest_uuids {
            let insp = self.inspect_guest(gid, None)?;
            if !insp.has_relevant_data {
                let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
                let tx = conn
                    .transaction()
                    .map_err(|e| format!("begin purge guest tx: {e}"))?;
                if let Some(isl_id) = insp.island_id {
                    let other_members: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM island_members WHERE island_id = ?1 AND player_uuid != ?2",
                            params![&isl_id, gid],
                            |r| r.get(0),
                        )
                        .unwrap_or(0);
                    promote_oldest_coop_or_delete_guest_island(
                        &tx,
                        &isl_id,
                        gid,
                        other_members,
                        unix_now(),
                    )?;
                }
                tx.execute(
                    "DELETE FROM island_members WHERE player_uuid = ?1",
                    params![gid],
                )
                .map_err(|e| format!("purge empty guest member: {e}"))?;
                let _ = tx.execute(
                    "DELETE FROM player_ignores WHERE player_uuid = ?1 OR ignored_uuid = ?1",
                    params![gid],
                );
                let _ = tx.execute(
                    "DELETE FROM pending_death_restores WHERE player_uuid = ?1",
                    params![gid],
                );
                let _ = tx.execute(
                    "DELETE FROM combat_log_penalties WHERE player_uuid = ?1",
                    params![gid],
                );
                let _ = tx.execute(
                    "DELETE FROM player_last_locations WHERE player_uuid = ?1",
                    params![gid],
                );
                tx.execute(
                    "DELETE FROM player_prefs WHERE player_uuid = ?1",
                    params![gid],
                )
                .map_err(|e| format!("purge empty guest prefs: {e}"))?;
                tx.commit().map_err(|e| format!("commit purge guest: {e}"))?;
                drop(conn);
                self.invalidate_member_role_cache();
                let _ = remove_horizon_playerdata(world_dir, gid);
                purged += 1;
            }
        }
        Ok(purged)
    }

    /// GDPR Art. 17 complete world-side erasure for a permanent or guest player:
    /// - Promotes oldest Co-op member on every shared owned island, or deletes solo islands cleanly.
    /// - Purges `island_members`, `player_prefs`, `player_island_inventories`, `player_last_locations`,
    ///   `player_achievements`, `player_ignores`, `pending_death_restores`, `combat_log_penalties`,
    ///   `recovery_chests`, `staff_saved_state`, `world_meta` (`dat_island:<uuid>`), and `players/data/<uuid>.dat*`.
    pub fn erase_player_gdpr(
        &self,
        player_uuid: &str,
        world_dir: Option<&Path>,
    ) -> Result<serde_json::Value, String> {
        let now = unix_now();
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin erase_player_gdpr: {e}"))?;

        let owned_islands: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT island_id FROM islands WHERE owner_uuid = ?1")
                .map_err(|e| format!("list owned islands for erasure: {e}"))?;
            stmt.query_map(params![player_uuid], |r| r.get(0))
                .map_err(|e| format!("map owned islands for erasure: {e}"))?
                .filter_map(Result::ok)
                .collect()
        };

        let mut deleted_islands = 0usize;
        let mut deleted_island_ids: Vec<String> = Vec::new();
        let mut promoted_islands = 0usize;
        for isl_id in &owned_islands {
            let other_members: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM island_members WHERE island_id = ?1 AND player_uuid != ?2",
                    params![isl_id, player_uuid],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            promote_oldest_coop_or_delete_guest_island(&tx, isl_id, player_uuid, other_members, now)?;
            if other_members > 0 {
                promoted_islands += 1;
            } else {
                let _ = tx.execute("DELETE FROM island_state_blobs WHERE island_id = ?1", params![isl_id]);
                let _ = tx.execute("DELETE FROM island_voxel_blobs WHERE island_id = ?1", params![isl_id]);
                let _ = tx.execute("DELETE FROM island_coop_invites WHERE island_id = ?1", params![isl_id]);
                let _ = tx.execute("DELETE FROM player_island_inventories WHERE island_id = ?1", params![isl_id]);
                let _ = tx.execute("DELETE FROM player_last_locations WHERE island_id = ?1", params![isl_id]);
                deleted_islands += 1;
                deleted_island_ids.push(isl_id.clone());
            }
        }

        let _ = tx.execute("DELETE FROM island_members WHERE player_uuid = ?1", params![player_uuid]);
        let _ = tx.execute("DELETE FROM player_island_inventories WHERE player_uuid = ?1", params![player_uuid]);
        let _ = tx.execute("DELETE FROM player_last_locations WHERE player_uuid = ?1", params![player_uuid]);
        let _ = tx.execute("DELETE FROM player_achievements WHERE player_uuid = ?1", params![player_uuid]);
        let _ = tx.execute(
            "DELETE FROM player_ignores WHERE player_uuid = ?1 OR ignored_uuid = ?1",
            params![player_uuid],
        );
        let _ = tx.execute("DELETE FROM pending_death_restores WHERE player_uuid = ?1", params![player_uuid]);
        let _ = tx.execute("DELETE FROM combat_log_penalties WHERE player_uuid = ?1", params![player_uuid]);
        tx.execute(
            "DELETE FROM recovery_chests WHERE target_player_uuid = ?1 OR source_guest_uuid = ?1",
            params![player_uuid],
        )
        .map_err(|e| format!("erase recovery_chests: {e}"))?;
        tx.execute(
            "UPDATE in_game_reports
             SET reporter_uuid = 'erased', reporter_name = 'Erased Player'
             WHERE reporter_uuid = ?1",
            params![player_uuid],
        )
        .map_err(|e| format!("anonymize in_game_reports reporter: {e}"))?;
        tx.execute(
            "UPDATE in_game_reports
             SET target_uuid = NULL, target_name = 'Erased Player', chat_evidence_json = '[]'
             WHERE target_uuid = ?1",
            params![player_uuid],
        )
        .map_err(|e| format!("anonymize in_game_reports target: {e}"))?;
        let _ = tx.execute("DELETE FROM staff_saved_state WHERE player_uuid = ?1", params![player_uuid]);
        let _ = tx.execute(
            "DELETE FROM world_meta WHERE key = ?1",
            params![format!("dat_island:{player_uuid}")],
        );
        let prefs_deleted = tx
            .execute("DELETE FROM player_prefs WHERE player_uuid = ?1", params![player_uuid])
            .unwrap_or(0);

        tx.commit().map_err(|e| format!("commit erase_player_gdpr: {e}"))?;
        drop(conn);
        self.invalidate_member_role_cache();
        let dat_removed = remove_horizon_playerdata(world_dir, player_uuid);

        Ok(serde_json::json!({
            "erased": true,
            "player_uuid": player_uuid,
            "deleted_islands": deleted_islands,
            "deleted_island_ids": deleted_island_ids,
            "promoted_islands": promoted_islands,
            "prefs_deleted": prefs_deleted,
            "dat_removed": dat_removed,
        }))
    }

    /// Atomically claims all unclaimed Recovery Chest batches for `player_uuid` (impossible to double-claim).
    #[allow(dead_code)]
    pub fn claim_recovery_chests(&self, player_uuid: &str) -> Result<Vec<RecoveryChestRow>, String> {
        let now = unix_now();
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin claim_recovery_chests: {e}"))?;
        let rows: Vec<RecoveryChestRow> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id, target_player_uuid, target_island_id, source_guest_uuid, items_json, created_at
                     FROM recovery_chests
                     WHERE target_player_uuid = ?1 AND claimed_at IS NULL
                     ORDER BY id ASC",
                )
                .map_err(|e| format!("prepare recovery_chests: {e}"))?;
            let mapped = stmt
                .query_map(params![player_uuid], |r| {
                    let items_raw: String = r.get(4)?;
                    let items: Vec<RecoveryItem> =
                        serde_json::from_str(&items_raw).unwrap_or_default();
                    Ok(RecoveryChestRow {
                        id: r.get(0)?,
                        target_player_uuid: r.get(1)?,
                        target_island_id: r.get(2)?,
                        source_guest_uuid: r.get(3)?,
                        items,
                        created_at: r.get(5)?,
                    })
                })
                .map_err(|e| format!("query recovery_chests: {e}"))?;
            mapped.filter_map(Result::ok).collect()
        };
        for row in &rows {
            tx.execute(
                "UPDATE recovery_chests SET claimed_at = ?2 WHERE id = ?1 AND claimed_at IS NULL",
                params![row.id, now],
            )
            .map_err(|e| format!("mark recovery claimed: {e}"))?;
        }
        tx.commit().map_err(|e| format!("commit claim_recovery_chests: {e}"))?;
        Ok(rows)
    }

    /// Lists unclaimed Recovery Chest batches without marking them claimed yet (`P0-23` two-phase
    /// delivery: items are given to the player first, then each delivered batch is marked claimed).
    pub fn list_unclaimed_recovery_chests(
        &self,
        player_uuid: &str,
    ) -> Result<Vec<RecoveryChestRow>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, target_player_uuid, target_island_id, source_guest_uuid, items_json, created_at
                 FROM recovery_chests
                 WHERE target_player_uuid = ?1 AND claimed_at IS NULL
                 ORDER BY id ASC",
            )
            .map_err(|e| format!("prepare list_unclaimed_recovery_chests: {e}"))?;
        let rows = stmt
            .query_map(params![player_uuid], |r| {
                let items_raw: String = r.get(4)?;
                let items: Vec<RecoveryItem> = serde_json::from_str(&items_raw).unwrap_or_default();
                Ok(RecoveryChestRow {
                    id: r.get(0)?,
                    target_player_uuid: r.get(1)?,
                    target_island_id: r.get(2)?,
                    source_guest_uuid: r.get(3)?,
                    items,
                    created_at: r.get(5)?,
                })
            })
            .map_err(|e| format!("query list_unclaimed_recovery_chests: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    /// Marks one Recovery Chest batch claimed AFTER successful in-game item delivery (`P0-23`).
    pub fn mark_recovery_chest_claimed(
        &self,
        id: i64,
        player_uuid: &str,
    ) -> Result<bool, String> {
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let changed = conn
            .execute(
                "UPDATE recovery_chests SET claimed_at = ?3
                 WHERE id = ?1 AND target_player_uuid = ?2 AND claimed_at IS NULL",
                params![id, player_uuid, now],
            )
            .map_err(|e| format!("mark_recovery_chest_claimed: {e}"))?;
        Ok(changed > 0)
    }

    /// Persists an `/ignore` entry in SQLite so ignores survive disconnects & restarts (`P0-26`).
    pub fn add_player_ignore(
        &self,
        player_uuid: &str,
        ignored_uuid: &str,
        ignored_name: &str,
    ) -> Result<bool, String> {
        if player_uuid == ignored_uuid {
            return Ok(false);
        }
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let changed = conn
            .execute(
                "INSERT INTO player_ignores (player_uuid, ignored_uuid, ignored_name, created_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(player_uuid, ignored_uuid) DO UPDATE SET ignored_name = excluded.ignored_name",
                params![player_uuid, ignored_uuid, ignored_name.trim(), now],
            )
            .map_err(|e| format!("add_player_ignore: {e}"))?;
        Ok(changed > 0)
    }

    /// Removes an `/ignore` entry by target display name (works even when target is offline, `P0-26`).
    pub fn remove_player_ignore_by_name(
        &self,
        player_uuid: &str,
        ignored_name: &str,
    ) -> Result<Option<String>, String> {
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin remove_player_ignore_by_name: {e}"))?;
        let target_uuid: Option<String> = tx
            .query_row(
                "SELECT ignored_uuid FROM player_ignores
                 WHERE player_uuid = ?1 AND LOWER(ignored_name) = LOWER(?2)
                 LIMIT 1",
                params![player_uuid, ignored_name.trim()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("lookup ignore by name: {e}"))?;
        let Some(target_uuid) = target_uuid else {
            return Ok(None);
        };
        tx.execute(
            "DELETE FROM player_ignores WHERE player_uuid = ?1 AND ignored_uuid = ?2",
            params![player_uuid, target_uuid],
        )
        .map_err(|e| format!("delete ignore by name: {e}"))?;
        tx.commit().map_err(|e| format!("commit remove_player_ignore_by_name: {e}"))?;
        Ok(Some(target_uuid))
    }

    /// Lists all `ignored_uuid` strings for `player_uuid` on login (`P0-26`).
    pub fn list_player_ignores(&self, player_uuid: &str) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare("SELECT ignored_uuid FROM player_ignores WHERE player_uuid = ?1")
            .map_err(|e| format!("prepare list_player_ignores: {e}"))?;
        let rows = stmt
            .query_map(params![player_uuid], |r| r.get::<_, String>(0))
            .map_err(|e| format!("query list_player_ignores: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    /// Lists all ignored display names for `player_uuid` (for `/unignore` Tab-completion).
    pub fn list_player_ignore_names(&self, player_uuid: &str) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare("SELECT ignored_name FROM player_ignores WHERE player_uuid = ?1 ORDER BY LOWER(ignored_name)")
            .map_err(|e| format!("prepare list_player_ignore_names: {e}"))?;
        let rows = stmt
            .query_map(params![player_uuid], |r| r.get::<_, String>(0))
            .map_err(|e| format!("query list_player_ignore_names: {e}"))?
            .filter_map(Result::ok)
            .filter(|n| !n.trim().is_empty())
            .collect();
        Ok(rows)
    }

    /// Persists a player's saved death-restore items to SQLite so a server crash/restart between
    /// death and respawn NEVER wipes inventory (`P0-26`).
    pub fn save_pending_death_restore(
        &self,
        player_uuid: &str,
        was_pvp: bool,
        items: &[CarriedItem],
    ) -> Result<(), String> {
        if items.is_empty() {
            return Ok(());
        }
        let now = unix_now();
        let items_json =
            serde_json::to_string(items).map_err(|e| format!("serialize death restore: {e}"))?;
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO pending_death_restores (player_uuid, was_pvp, items_json, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(player_uuid) DO UPDATE SET
               was_pvp = excluded.was_pvp,
               items_json = excluded.items_json,
               created_at = excluded.created_at",
            params![player_uuid, i32::from(was_pvp), items_json, now],
        )
        .map_err(|e| format!("save_pending_death_restore: {e}"))?;
        Ok(())
    }

    /// Atomically reads and deletes a pending death-restore batch (`P0-26`).
    pub fn take_pending_death_restore(
        &self,
        player_uuid: &str,
    ) -> Result<Option<(bool, Vec<CarriedItem>)>, String> {
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin take_pending_death_restore: {e}"))?;
        let row: Option<(i64, String)> = tx
            .query_row(
                "SELECT was_pvp, items_json FROM pending_death_restores WHERE player_uuid = ?1",
                params![player_uuid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("query pending_death_restores: {e}"))?;
        if row.is_some() {
            tx.execute(
                "DELETE FROM pending_death_restores WHERE player_uuid = ?1",
                params![player_uuid],
            )
            .map_err(|e| format!("delete pending_death_restores: {e}"))?;
        }
        tx.commit().map_err(|e| format!("commit take_pending_death_restore: {e}"))?;
        Ok(row.map(|(was_pvp, json)| {
            let items: Vec<CarriedItem> = serde_json::from_str(&json).unwrap_or_default();
            (was_pvp != 0, items)
        }))
    }

    pub fn clear_pending_death_restore(&self, player_uuid: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "DELETE FROM pending_death_restores WHERE player_uuid = ?1",
            params![player_uuid],
        )
        .map_err(|e| format!("clear_pending_death_restore: {e}"))?;
        Ok(())
    }

    /// Records a PvP combat-log penalty so disconnecting under Combat Tag spawns the player at
    /// the Hub with a 15s Wilds entry cooldown on next login (zero item loss per ADR-0015 D-04).
    pub fn record_combat_log_penalty(
        &self,
        player_uuid: &str,
        expires_at: i64,
    ) -> Result<(), String> {
        let now = unix_now();
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO combat_log_penalties (player_uuid, expires_at, created_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(player_uuid) DO UPDATE SET
               expires_at = excluded.expires_at,
               created_at = excluded.created_at",
            params![player_uuid, expires_at, now],
        )
        .map_err(|e| format!("record_combat_log_penalty: {e}"))?;
        Ok(())
    }

    /// Atomically consumes an unexpired PvP combat-log penalty on login.
    pub fn take_combat_log_penalty(&self, player_uuid: &str) -> Result<bool, String> {
        let now = unix_now();
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin take_combat_log_penalty: {e}"))?;
        let exp: Option<i64> = tx
            .query_row(
                "SELECT expires_at FROM combat_log_penalties WHERE player_uuid = ?1",
                params![player_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("query combat_log_penalties: {e}"))?;
        if exp.is_some() {
            tx.execute(
                "DELETE FROM combat_log_penalties WHERE player_uuid = ?1",
                params![player_uuid],
            )
            .map_err(|e| format!("delete combat_log_penalties: {e}"))?;
        }
        tx.commit().map_err(|e| format!("commit take_combat_log_penalty: {e}"))?;
        Ok(exp.is_some_and(|ts| ts > now))
    }

    /// Inserts an overflow/refund item directly into `recovery_chests` for `player_uuid` (`P1-20`).
    pub fn insert_recovery_item(
        &self,
        player_uuid: &str,
        source_tag: &str,
        item_id: &str,
        count: u32,
        target_island_id: Option<&str>,
    ) -> Result<(), String> {
        if count == 0 || item_id.is_empty() {
            return Ok(());
        }
        let now = unix_now();
        let items = vec![RecoveryItem {
            item_id: item_id.to_owned(),
            count,
        }];
        let items_json =
            serde_json::to_string(&items).map_err(|e| format!("serialize recovery item: {e}"))?;
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO recovery_chests(target_player_uuid, target_island_id, source_guest_uuid, items_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![player_uuid, target_island_id, source_tag, items_json, now],
        )
        .map_err(|e| format!("insert recovery item: {e}"))?;
        Ok(())
    }

    pub fn count_unclaimed_recovery_batches(&self, player_uuid: &str) -> Result<u32, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let cnt: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM recovery_chests WHERE target_player_uuid = ?1 AND claimed_at IS NULL",
                params![player_uuid],
                |r| r.get(0),
            )
            .map_err(|e| format!("count recovery: {e}"))?;
        Ok(cnt.max(0) as u32)
    }

    pub fn record_trade_completed(
        &self,
        trade_id: &str,
        player_a_uuid: &str,
        player_b_uuid: &str,
        items_a: &[RecoveryItem],
        items_b: &[RecoveryItem],
    ) -> Result<(), String> {
        let now = unix_now();
        let a_json = serde_json::to_string(items_a).map_err(|e| format!("serialize trade a: {e}"))?;
        let b_json = serde_json::to_string(items_b).map_err(|e| format!("serialize trade b: {e}"))?;
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO trade_ledger (trade_id, player_a_uuid, player_b_uuid, items_a_json, items_b_json, status, created_at, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'completed', ?6, ?6)",
            params![trade_id, player_a_uuid, player_b_uuid, a_json, b_json, now],
        )
        .map_err(|e| format!("record_trade_completed: {e}"))?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn list_recent_trades(&self, limit: usize) -> Result<Vec<TradeLedgerEntry>, String> {
        self.list_recent_trades_filtered(None, limit)
    }

    pub fn list_recent_trades_filtered(
        &self,
        player_uuid: Option<&str>,
        limit: usize,
    ) -> Result<Vec<TradeLedgerEntry>, String> {
        let filter = player_uuid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT trade_id, player_a_uuid, player_b_uuid, items_a_json, items_b_json, status, created_at, completed_at
                 FROM trade_ledger
                 WHERE (?1 IS NULL OR LOWER(player_a_uuid) = ?1 OR LOWER(player_b_uuid) = ?1)
                 ORDER BY created_at DESC LIMIT ?2",
            )
            .map_err(|e| format!("prepare list_recent_trades: {e}"))?;
        let rows = stmt
            .query_map(params![filter, limit.clamp(1, 200) as i64], |r| {
                let a_raw: String = r.get(3)?;
                let b_raw: String = r.get(4)?;
                Ok(TradeLedgerEntry {
                    trade_id: r.get(0)?,
                    player_a_uuid: r.get(1)?,
                    player_b_uuid: r.get(2)?,
                    items_a: serde_json::from_str(&a_raw).unwrap_or_default(),
                    items_b: serde_json::from_str(&b_raw).unwrap_or_default(),
                    status: r.get(5)?,
                    created_at: r.get(6)?,
                    completed_at: r.get(7)?,
                })
            })
            .map_err(|e| format!("query list_recent_trades: {e}"))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn stats_summary(&self) -> Result<WorldStatsSummary, String> {
        let conn = self.ro_conn.lock().map_err(|_| "world_db ro mutex poisoned".to_owned())?;
        let islands: i64 = conn
            .query_row("SELECT COUNT(*) FROM islands WHERE is_sandbox = 0", [], |r| r.get(0))
            .unwrap_or(0);
        let members: i64 = conn
            .query_row("SELECT COUNT(*) FROM island_members", [], |r| r.get(0))
            .unwrap_or(0);
        let week_cutoff = unix_now().saturating_sub(7 * 86_400);
        let weekly_active: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM player_prefs WHERE last_seen_at >= ?1",
                params![week_cutoff],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let total_seen: i64 = conn
            .query_row("SELECT COUNT(*) FROM player_prefs", [], |r| r.get(0))
            .unwrap_or(0);
        Ok(WorldStatsSummary {
            islands_total: islands.max(0) as u32,
            members_total: members.max(0) as u32,
            weekly_active_players: weekly_active.max(0) as u32,
            total_players_seen: total_seen.max(0) as u32,
        })
    }

    pub fn update_island_quest_completed(
        &self,
        island_id: &str,
        completed_quests: &[String],
    ) -> Result<(), String> {
        let now = unix_now();
        let json = serde_json::to_string(completed_quests).unwrap_or_else(|_| "[]".into());
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "UPDATE islands
             SET quest_completed_json = ?2, has_relevant_data = 1, last_active_at = ?3, updated_at = ?3
             WHERE island_id = ?1",
            params![island_id, json, now],
        )
        .map_err(|e| format!("update_island_quest_completed: {e}"))?;
        Ok(())
    }

    pub fn player_progression(&self, player_uuid: &str) -> Result<PlayerProgressionRow, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let active_row: Option<(String, i64, i64, String)> = conn
            .query_row(
                "SELECT i.name, i.core_tier, i.star_forge_deliveries, i.quest_completed_json
                 FROM player_prefs p
                 JOIN island_members m ON m.island_id = p.active_island_id AND m.player_uuid = p.player_uuid
                 JOIN islands i ON i.island_id = m.island_id
                 WHERE p.player_uuid = ?1 AND i.is_sandbox = 0
                 LIMIT 1",
                params![player_uuid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("player_progression(active): {e}"))?;
        let row: Option<(String, i64, i64, String)> = if active_row.is_some() {
            active_row
        } else {
            conn.query_row(
                "SELECT i.name, i.core_tier, i.star_forge_deliveries, i.quest_completed_json
                 FROM islands i
                 JOIN island_members m ON m.island_id = i.island_id
                 WHERE m.player_uuid = ?1 AND i.is_sandbox = 0
                 ORDER BY CASE WHEN m.role = 'owner' THEN 0 ELSE 1 END, i.created_at ASC
                 LIMIT 1",
                params![player_uuid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("player_progression: {e}"))?
        };
        match row {
            Some((name, tier, deliveries, quests_raw)) => {
                let completed_quests: Vec<String> =
                    serde_json::from_str(&quests_raw).unwrap_or_default();
                Ok(PlayerProgressionRow {
                    has_island: true,
                    island_name: Some(name),
                    core_tier: tier.clamp(1, 15) as u32,
                    star_forge_deliveries: deliveries.max(0) as u32,
                    completed_quests,
                })
            }
            None => Ok(PlayerProgressionRow {
                has_island: false,
                island_name: None,
                core_tier: 1,
                star_forge_deliveries: 0,
                completed_quests: Vec::new(),
            }),
        }
    }
}

fn row_to_island(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorldIslandRow> {
    let allow_visitors = r.get::<_, i64>(11)? != 0;
    let access_raw: Option<String> = r.get(15).ok();
    let access_mode = horizon_baf2_proto::IslandAccessMode::from_db(
        access_raw.as_deref(),
        allow_visitors,
    );
    let icon_raw: String = r
        .get::<_, String>(16)
        .unwrap_or_else(|_| horizon_baf2_proto::DEFAULT_ISLAND_ICON_ITEM.to_owned());
    let tagline: String = r.get::<_, String>(17).unwrap_or_default();
    Ok(WorldIslandRow {
        island_id: r.get(0)?,
        grid_x: r.get(1)?,
        grid_z: r.get(2)?,
        owner_uuid: r.get(3)?,
        name: r.get(4)?,
        core_tier: r.get::<_, i64>(5)?.max(1) as u32,
        starwright_stage: r.get::<_, i64>(6)?.max(1) as u32,
        starwright_done: r.get::<_, i64>(7)?.max(0) as u32,
        star_forge_deliveries: r.get::<_, i64>(8)?.max(0) as u32,
        power: r.get(9)?,
        is_sandbox: r.get::<_, i64>(10)? != 0,
        allow_visitors,
        access_mode,
        icon_item: horizon_baf2_proto::sanitize_island_icon(&icon_raw).to_owned(),
        tagline,
        expanded_tier: r.get::<_, i64>(12)?.max(1) as u32,
        has_relevant_data: r.get::<_, i64>(13)? != 0,
        last_active_at: r.get(14)?,
    })
}

/// Deterministic 2D spiral grid skipping `(0, 0)` (Hub) and `(1, 0)` (optional Sandbox).
/// Uses O(1) HashSet lookup with effectively unbounded rings (`ring <= 100_000`, > 40B slots -> fixes P2-10!).
pub fn compute_next_spiral_slot(occupied: &[(i32, i32)]) -> (i32, i32) {
    let occ: std::collections::HashSet<(i32, i32)> = occupied.iter().copied().collect();
    for ring in 1_i32..=100_000 {
        for dx in -ring..=ring {
            for dz in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                if (dx == 0 && dz == 0) || (dx == 1 && dz == 0) {
                    continue;
                }
                if !occ.contains(&(dx, dz)) {
                    return (dx, dz);
                }
            }
        }
    }
    (0, 100_001)
}

fn os_random_u64() -> u64 {
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let mut buf = [0u8; 8];
            if f.read_exact(&mut buf).is_ok() {
                return u64::from_le_bytes(buf);
            }
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let addr = (&nanos as *const u64) as u64;
    nanos
        .wrapping_mul(0x517cc1b727220a95)
        ^ addr.rotate_left(17)
        ^ 0x9e3779b97f4a7c15
}

fn format_coop_code(mut seed: u64) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut out = String::with_capacity(8);
    for _ in 0..8 {
        let idx = (seed as usize) % ALPHABET.len();
        out.push(ALPHABET[idx] as char);
        seed = seed.rotate_right(5).wrapping_mul(0x517cc1b727220a95) ^ 0x9e3779b97f4a7c15;
    }
    out
}

/// Extracts recoverable items from a Guest's saved `IslandLogicSnapshot` JSON (`silos` + `belt_items`)
/// so `SurplusToRecovery` NEVER loses a Guest's factory stock (`P0-27`).
fn extract_recovery_items_from_state_json(state_json: &str) -> Vec<RecoveryItem> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(state_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(silos) = val.get("silos").and_then(|v| v.as_array()) {
        for entry in silos {
            if let Some(pair) = entry.as_array()
                && pair.len() == 2
                && let Some(item) = pair[1].get("item").and_then(|v| v.as_str())
                && let Some(count) = pair[1].get("count").and_then(|v| v.as_u64())
                && !item.is_empty()
                && count > 0
            {
                out.push(RecoveryItem {
                    item_id: item.to_owned(),
                    count: count.min(u32::MAX as u64) as u32,
                });
            }
        }
    }
    if let Some(belts) = val.get("belt_items").and_then(|v| v.as_array()) {
        for item in belts {
            if let Some(id) = item.get("item_id").and_then(|v| v.as_str())
                && !id.is_empty()
            {
                out.push(RecoveryItem {
                    item_id: id.to_owned(),
                    count: 1,
                });
            }
        }
    }
    out
}

fn sanitize_uuid_filename(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_hexdigit() || *c == '-')
        .collect();
    (clean.len() >= 32).then_some(clean)
}

/// Deletes a solo Guest island OR automatically promotes the oldest co-op member to `owner`
/// when other members share the island so no co-op factory is ever orphaned without an owner (`P0-04`).
fn promote_oldest_coop_or_delete_guest_island(
    tx: &rusqlite::Transaction<'_>,
    island_id: &str,
    guest_uuid: &str,
    other_members: i64,
    now: i64,
) -> Result<(), String> {
    if other_members <= 0 {
        tx.execute(
            "DELETE FROM islands WHERE island_id = ?1 AND owner_uuid = ?2",
            params![island_id, guest_uuid],
        )
        .map_err(|e| format!("delete guest island: {e}"))?;
        return Ok(());
    }
    let next_owner: Option<String> = tx
        .query_row(
            "SELECT player_uuid FROM island_members
             WHERE island_id = ?1 AND player_uuid != ?2
             ORDER BY joined_at ASC, player_uuid ASC
             LIMIT 1",
            params![island_id, guest_uuid],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("find co-op successor owner: {e}"))?;
    if let Some(new_owner_uuid) = next_owner {
        tx.execute(
            "UPDATE islands SET owner_uuid = ?2, updated_at = ?3
             WHERE island_id = ?1 AND owner_uuid = ?4",
            params![island_id, new_owner_uuid, now, guest_uuid],
        )
        .map_err(|e| format!("promote co-op island owner: {e}"))?;
        tx.execute(
            "UPDATE island_members SET role = 'owner'
             WHERE island_id = ?1 AND player_uuid = ?2",
            params![island_id, new_owner_uuid],
        )
        .map_err(|e| format!("promote co-op member role: {e}"))?;
        tx.execute(
            "DELETE FROM island_members WHERE island_id = ?1 AND player_uuid = ?2",
            params![island_id, guest_uuid],
        )
        .map_err(|e| format!("remove old guest owner member: {e}"))?;
    }
    Ok(())
}

/// Migrates `<guest>.dat` -> `<target>.dat` on `TransferIsland` (when `<target>.dat` does not exist
/// yet) or on `ReplaceTarget` (`overwrite = true`, preserving carried inventory!), then deletes any
/// residual `<guest>.dat*` (`P0-03` / `P0-30`).
fn migrate_or_remove_horizon_playerdata(
    world_dir: Option<&Path>,
    guest_uuid: &str,
    target_uuid: &str,
    overwrite: bool,
) -> bool {
    let Some(wdir) = world_dir else {
        return false;
    };
    let (Some(g_clean), Some(t_clean)) = (
        sanitize_uuid_filename(guest_uuid),
        sanitize_uuid_filename(target_uuid),
    ) else {
        return false;
    };
    let mut handled = false;
    for sub in [
        "baf2_skyblock/players/data",
        "players/data",
        "baf2_skyblock/playerdata",
        "playerdata",
    ] {
        let base = wdir.join(sub);
        let src = base.join(format!("{g_clean}.dat"));
        let dst = base.join(format!("{t_clean}.dat"));
        if src.exists() {
            if overwrite || !dst.exists() {
                let moved = std::fs::rename(&src, &dst).is_ok()
                    || (std::fs::copy(&src, &dst).is_ok() && std::fs::remove_file(&src).is_ok());
                if moved {
                    handled = true;
                }
            } else if std::fs::remove_file(&src).is_ok() {
                handled = true;
            }
        }
        let old_src = base.join(format!("{g_clean}.dat_old"));
        if old_src.exists() && std::fs::remove_file(&old_src).is_ok() {
            handled = true;
        }
    }
    handled
}

fn remove_horizon_playerdata(world_dir: Option<&Path>, guest_uuid: &str) -> bool {
    let Some(wdir) = world_dir else {
        return false;
    };
    let Some(clean) = sanitize_uuid_filename(guest_uuid) else {
        return false;
    };
    let mut removed = false;
    // Horizon 26.3 writes to `baf2_skyblock/players/data/<uuid>.dat`; also clean legacy `playerdata/` (`P0-30`).
    for sub in [
        "baf2_skyblock/players/data",
        "players/data",
        "baf2_skyblock/playerdata",
        "playerdata",
    ] {
        let base = wdir.join(sub);
        for suffix in [".dat", ".dat_old"] {
            let candidate = base.join(format!("{clean}{suffix}"));
            if candidate.exists() && std::fs::remove_file(&candidate).is_ok() {
                removed = true;
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(tag: &str) -> (WorldDb, PathBuf) {
        let dir = std::env::temp_dir().join(format!("baf2-world-db-{tag}-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).expect("open temp world db");
        (db, dir)
    }

    #[test]
    fn spiral_grid_never_allocates_hub_or_sandbox_slots() {
        let mut occupied = Vec::new();
        for _ in 0..120 {
            let slot = compute_next_spiral_slot(&occupied);
            assert_ne!(slot, (0, 0), "Hub (0,0) must never be allocated");
            assert_ne!(slot, (1, 0), "Sandbox (1,0) must never be allocated");
            assert!(!occupied.contains(&slot));
            occupied.push(slot);
        }
    }

    #[test]
    fn coop_invite_and_anti_grief_roles_persist_acid() {
        let (db, dir) = temp_db("coop");
        let (isl, created) = db
            .ensure_player_island("11111111-1111-4111-8111-111111111111", "Alice")
            .unwrap();
        assert!(created);
        assert_eq!(
            db.get_member_role(&isl.island_id, "11111111-1111-4111-8111-111111111111")
                .unwrap(),
            Some(MemberRole::Owner)
        );
        assert_eq!(
            db.get_member_role(&isl.island_id, "22222222-2222-4222-8222-222222222222")
                .unwrap(),
            None
        );

        let code = db
            .create_coop_invite(&isl.island_id, "11111111-1111-4111-8111-111111111111", 1, 3600)
            .unwrap();
        let joined = db
            .join_coop_by_code(&code, "22222222-2222-4222-8222-222222222222", "Bob")
            .unwrap();
        assert_eq!(joined.island_id, isl.island_id);
        assert_eq!(
            db.get_member_role(&isl.island_id, "22222222-2222-4222-8222-222222222222")
                .unwrap(),
            Some(MemberRole::Coop)
        );
        // Single-use code rejected on second use
        assert!(
            db.join_coop_by_code(&code, "33333333-3333-4333-8333-333333333333", "Charlie")
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guest_merge_surplus_to_recovery_eliminates_zombies_and_prevents_double_claim() {
        let (db, dir) = temp_db("merge");
        let guest_uuid = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        let target_uuid = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

        let (g_isl, _) = db.ensure_player_island(guest_uuid, "Guest_42").unwrap();
        db.mark_island_relevant_data(&g_isl.island_id).unwrap();
        let (t_isl, _) = db.ensure_player_island(target_uuid, "Lucas").unwrap();
        db.update_island_metrics(&t_isl.island_id, 4, 12, 1200.0, true)
            .unwrap();

        // Simulate Horizon playerdata file for Guest
        let pdir = dir.join("baf2_skyblock/playerdata");
        std::fs::create_dir_all(&pdir).unwrap();
        let pfile = pdir.join(format!("{guest_uuid}.dat"));
        std::fs::write(&pfile, b"fake-nbt").unwrap();

        let surplus = vec![RecoveryItem {
            item_id: "baf2:voltite_cell".into(),
            count: 3,
        }];
        let out = db
            .merge_guest_into(
                guest_uuid,
                target_uuid,
                "Lucas",
                GuestMergeStrategy::SurplusToRecovery,
                &surplus,
                Some(&dir),
            )
            .unwrap();
        assert!(out.guest_deleted);
        assert!(out.playerdata_removed);
        assert!(!pfile.exists(), "legacy guest playerdata must be deleted");
        assert_eq!(out.recovered_items_count, 1);

        // Guest island and prefs are completely gone (0 zombie!)
        let after = db.inspect_guest(guest_uuid, Some(target_uuid)).unwrap();
        assert!(!after.exists);
        assert!(after.island_id.is_none());

        // Recovery chest can be claimed ONCE and never duplicated!
        let batch1 = db.claim_recovery_chests(target_uuid).unwrap();
        assert_eq!(batch1.len(), 1);
        assert_eq!(batch1[0].items[0].item_id, "baf2:voltite_cell");
        let batch2 = db.claim_recovery_chests(target_uuid).unwrap();
        assert!(batch2.is_empty(), "recovery chest must never double-claim");

        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn guest_merge_takes_one_starter_kit_off_what_the_island_held() {
        let (db, dir) = temp_db("merge_kit");
        let guest_uuid = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
        let target_uuid = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";

        let (g_isl, _) = db.ensure_player_island(guest_uuid, "Guest_7").unwrap();
        db.mark_island_relevant_data(&g_isl.island_id).unwrap();
        let (t_isl, _) = db.ensure_player_island(target_uuid, "Lina").unwrap();
        db.update_island_metrics(&t_isl.island_id, 4, 12, 1200.0, true)
            .unwrap();

        // The Guest's island: ingots in a silo and riding a belt one by one, two lumps of coal
        // on the belt, and two drills the Guest built, stored in a silo.
        let state = serde_json::json!({
            "silos": [
                [[1, 65, 1], { "item": "minecraft:iron_ingot", "count": 20 }],
                [[2, 65, 1], { "item": "baf2:burner_drill", "count": 2 }],
            ],
            "belt_items": [
                { "item_id": "minecraft:iron_ingot" },
                { "item_id": "minecraft:iron_ingot" },
                { "item_id": "minecraft:iron_ingot" },
                { "item_id": "minecraft:coal" },
                { "item_id": "minecraft:coal" },
            ],
        });
        db.save_island_state_blob(&g_isl.island_id, &state.to_string())
            .unwrap();
        let surplus = vec![RecoveryItem {
            item_id: "minecraft:iron_ingot".into(),
            count: 5,
        }];
        db.merge_guest_into(
            guest_uuid,
            target_uuid,
            "Lina",
            GuestMergeStrategy::SurplusToRecovery,
            &surplus,
            None,
        )
        .unwrap();

        let kit = |item: &str| {
            crate::STARTER_KIT
                .iter()
                .find(|(id, _)| *id == item)
                .map_or(0, |(_, count)| *count)
        };
        assert!(kit("minecraft:iron_ingot") > 0 && kit("minecraft:coal") >= 2);
        let chests = db.claim_recovery_chests(target_uuid).unwrap();
        assert_eq!(chests.len(), 1);
        let count_of = |item: &str| {
            chests[0]
                .items
                .iter()
                .filter(|pile| pile.item_id == item)
                .map(|pile| pile.count)
                .sum::<u32>()
        };
        // 20 + 3 + 5 ingots, less the kit's, taken off once and not once per pile.
        assert_eq!(count_of("minecraft:iron_ingot"), 28 - kit("minecraft:iron_ingot"));
        // Less coal than the kit gave: none comes back.
        assert_eq!(count_of("minecraft:coal"), 0);
        // Machines are no part of the kit.
        assert_eq!(count_of("baf2:burner_drill"), 2);
        assert_eq!(chests[0].items.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn in_game_reports_v2_claim_resolve_and_open_count_persist() {
        let dir = std::env::temp_dir().join(format!("baf2-report-v2-test-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).unwrap();

        let id = db
            .insert_in_game_report(
                "00000000-0000-4000-8000-000000000001",
                "Reporter1",
                Some("00000000-0000-4000-8000-000000000002"),
                "BadPlayer",
                "Spam repetitif dans le chat",
                r#"["hello","hello","hello"]"#,
            )
            .unwrap();
        assert_eq!(db.count_in_game_reports(), 1);
        let entries = db.list_staff_report_entries(10).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].status, "open");
        assert_eq!(entries[0].evidence.len(), 3);

        let claimed = db
            .update_in_game_report(id, "claimed", "ModAlice", None)
            .unwrap()
            .unwrap();
        assert_eq!(claimed["status"], "claimed");
        assert_eq!(claimed["claimed_by"], "ModAlice");
        assert_eq!(db.count_in_game_reports(), 1);

        let resolved = db
            .update_in_game_report(id, "resolved", "ModAlice", Some("Mute 1h applique"))
            .unwrap()
            .unwrap();
        assert_eq!(resolved["status"], "resolved");
        assert_eq!(resolved["resolution_note"], "Mute 1h applique");
        assert!(resolved["resolved_at"].is_i64());
        assert_eq!(db.count_in_game_reports(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_player_updates_members_prefs_and_default_island_name() {
        let (db, dir) = temp_db("rename");
        let uuid = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
        let (isl, created) = db.ensure_player_island(uuid, "OldEngineer").unwrap();
        assert!(created);
        assert_eq!(isl.name, "Usine de OldEngineer");

        let updated = db
            .rename_player(uuid, Some("OldEngineer"), "NovaBuilder")
            .unwrap();
        assert!(updated);

        let after = db.find_primary_island_for_player(uuid).unwrap().unwrap();
        assert_eq!(after.name, "Usine de NovaBuilder");
        let lb = db.leaderboard(10).unwrap();
        assert_eq!(lb[0].owner_name, "NovaBuilder");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chat_colours_persist_and_a_guest_only_fills_the_missing_ones() {
        let (db, dir) = temp_db("chat_colours");
        let guest = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
        let account = "ffffffff-ffff-4fff-8fff-ffffffffffff";
        let pair = |name: &str, text: &str| (name.to_owned(), text.to_owned());
        assert_eq!(db.load_chat_colors(guest).unwrap(), pair("", ""));

        db.save_chat_colors(guest, "Guest", "ocean", "#FF8800").unwrap();
        assert_eq!(db.load_chat_colors(guest).unwrap(), pair("ocean", "#FF8800"));
        // The other preferences keep their defaults, and changing one keeps the colours.
        assert_eq!(db.load_player_prefs(guest).unwrap(), PlayerPrefsRow::default());
        let patch = PlayerPrefsPatch { auto_step: Some(false), ..Default::default() };
        db.update_player_prefs(guest, "Guest", patch).unwrap();
        assert_eq!(db.load_chat_colors(guest).unwrap(), pair("ocean", "#FF8800"));

        db.save_chat_colors(account, "Vet", "#5C9DFF", "").unwrap();
        db.merge_guest_into(guest, account, "Vet", GuestMergeStrategy::DiscardGuest, &[], None)
            .unwrap();
        assert_eq!(db.load_chat_colors(account).unwrap(), pair("#5C9DFF", "#FF8800"));
        assert_eq!(db.load_chat_colors(guest).unwrap(), pair("", ""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn player_prefs_persist_auto_step_dynamic_rd_and_survive_guest_merge() {
        let (db, dir) = temp_db("prefs");
        let guest = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
        let target_new = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
        let target_existing = "ffffffff-ffff-4fff-8fff-ffffffffffff";

        // Default prefs: auto_step=true, dynamic_render_distance=true, wilds_minimap_mode=0 (Compact)
        let def = db.load_player_prefs(guest).unwrap();
        assert!(def.auto_step);
        assert!(def.dynamic_render_distance);
        assert!(!def.tutorial_dismissed);
        assert_eq!(def.wilds_minimap_mode, 0);

        // Update guest prefs (including persisted Wilds minimap choice = 2 / Dezoom)
        let upd = db
            .update_player_prefs(
                guest,
                "GuestPrefs",
                PlayerPrefsPatch {
                    auto_step: Some(false),
                    dynamic_render_distance: Some(false),
                    quest_guide_disabled: Some(true),
                    tutorial_dismissed: Some(true),
                    welcomed: Some(true),
                    wilds_minimap_mode: Some(2),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(!upd.auto_step);
        assert!(!upd.dynamic_render_distance);
        assert!(upd.quest_guide_disabled);
        assert!(upd.tutorial_dismissed);
        assert!(upd.welcomed);
        assert_eq!(upd.wilds_minimap_mode, 2);

        // Merge into brand-new target (no player_prefs yet) -> adopts ALL guest prefs!
        db.merge_guest_into(
            guest,
            target_new,
            "NewAcc",
            GuestMergeStrategy::DiscardGuest,
            &[],
            None,
        )
        .unwrap();
        let adopted = db.load_player_prefs(target_new).unwrap();
        assert!(!adopted.auto_step);
        assert!(!adopted.dynamic_render_distance);
        assert!(adopted.quest_guide_disabled);
        assert!(adopted.tutorial_dismissed);
        assert!(adopted.welcomed);
        assert_eq!(adopted.wilds_minimap_mode, 2);

        // Established target keeps its own auto_step/dynamic_rd/wilds_minimap_mode when another guest merges in
        db.update_player_prefs(
            target_existing,
            "VetAcc",
            PlayerPrefsPatch {
                auto_step: Some(true),
                dynamic_render_distance: Some(false),
                quest_guide_disabled: Some(false),
                welcomed: Some(true),
                wilds_minimap_mode: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        db.update_player_prefs(
            guest,
            "GuestPC2",
            PlayerPrefsPatch {
                auto_step: Some(false),
                dynamic_render_distance: Some(true),
                tutorial_dismissed: Some(true),
                wilds_minimap_mode: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        db.merge_guest_into(
            guest,
            target_existing,
            "VetAcc",
            GuestMergeStrategy::DiscardGuest,
            &[],
            None,
        )
        .unwrap();
        let vet = db.load_player_prefs(target_existing).unwrap();
        assert!(vet.auto_step, "existing account auto_step must not be clobbered");
        assert!(
            !vet.dynamic_render_distance,
            "existing account dynamic_rd must not be clobbered"
        );
        assert!(vet.tutorial_dismissed, "tutorial_dismissed OR-merges cleanly");
        assert_eq!(
            vet.wilds_minimap_mode, 1,
            "existing account wilds_minimap_mode must not be clobbered"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modded_achievements_persist_merge_and_rename_island_work() {
        let dir = std::env::temp_dir().join(format!(
            "baf2-world-db-ach-{}",
            std::process::id() ^ (unix_now() as u32)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("world.sqlite")).unwrap();

        let guest = "44444444-4444-4444-4444-444444444444";
        let target = "55555555-5555-5555-5555-555555555555";
        let (isl, _) = db.ensure_player_island(guest, "GuestAch").unwrap();

        // Rename island (owner only)
        assert!(db.rename_island(&isl.island_id, guest, "Méga Usine Alpha").unwrap());
        assert!(!db.rename_island(&isl.island_id, target, "Pirate").unwrap());
        assert!(db.rename_island(&isl.island_id, guest, "   ").is_err());

        // Idempotent modded achievement grants
        assert!(db.grant_player_achievement(guest, "baf2:first_island").unwrap());
        assert!(!db.grant_player_achievement(guest, "baf2:first_island").unwrap());
        assert!(db.grant_player_achievement(guest, "baf2:first_abyss_drop").unwrap());
        assert_eq!(db.load_player_achievements(guest).unwrap().len(), 2);

        // Merge transfers achievements atomically to target and purges guest rows
        db.merge_guest_into(guest, target, "TargetAch", GuestMergeStrategy::TransferIsland, &[], None)
            .unwrap();
        let merged = db.load_player_achievements(target).unwrap();
        assert!(merged.contains(&"baf2:first_island".to_owned()));
        assert!(merged.contains(&"baf2:first_abyss_drop".to_owned()));
        assert!(db.load_player_achievements(guest).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guest_purge_and_replace_target_never_delete_coop_owners_island_and_recover_silos() {
        let (db, dir) = temp_db("coop-safety-surplus");
        let alice = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        let guest = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let bob = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

        // Alice creates a fresh island (has_relevant_data == 0) and invites Guest as Co-op
        let (alice_isl, _) = db.ensure_player_island(alice, "Alice").unwrap();
        let code = db.create_coop_invite(&alice_isl.island_id, alice, 4, 3600).unwrap();
        assert_eq!(code.len(), 8);
        db.join_coop_by_code(&code, guest, "GuestCoop").unwrap();

        // P0-28: Purging expired Guest MUST NOT delete Alice's island!
        let purged = db.purge_empty_guests(&[guest.to_owned()], Some(&dir)).unwrap();
        assert_eq!(purged, 1);
        assert!(
            db.find_island_by_id(&alice_isl.island_id).unwrap().is_some(),
            "purging a Co-op Guest must NEVER delete the owner's island!"
        );

        // P0-28: Bob is a Co-op on Alice's island (owns none himself) and merges a Guest with ReplaceTarget -> Alice's island survives!
        db.join_coop_by_code(&code, bob, "Bob").unwrap();
        let guest2 = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
        let (guest2_isl, _) = db.ensure_player_island(guest2, "Guest2").unwrap();
        db.merge_guest_into(
            guest2,
            bob,
            "Bob",
            GuestMergeStrategy::ReplaceTarget,
            &[],
            Some(&dir),
        )
        .unwrap();
        assert!(
            db.find_island_by_id(&alice_isl.island_id).unwrap().is_some(),
            "ReplaceTarget by a Co-op member must NEVER delete the owner's island!"
        );
        assert!(db.find_island_by_id(&guest2_isl.island_id).unwrap().is_some());

        // P0-27: SurplusToRecovery extracts real silo/belt items from Guest's saved state_json even if caller sends []!
        let guest3 = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
        let (g3_isl, _) = db.ensure_player_island(guest3, "Guest3").unwrap();
        let state_json = serde_json::json!({
            "silos": [
                [[0, 65, 0], { "item": "baf2:iron_plate", "count": 42, "locked": false }]
            ],
            "belt_items": [
                { "local_pos": [1, 65, 0], "item_id": "baf2:copper_wire", "progress": 0.5, "entry_facing": null, "last_facing": "east" }
            ]
        })
        .to_string();
        db.save_island_snapshot_atomic(&g3_isl.island_id, None, 0, &state_json, 2, 1, 0, 0, 500.0, 2, true)
            .unwrap();
        let out = db
            .merge_guest_into(
                guest3,
                alice,
                "Alice",
                GuestMergeStrategy::SurplusToRecovery,
                &[],
                Some(&dir),
            )
            .unwrap();
        assert_eq!(out.recovered_items_count, 2, "must extract both silo & belt non-starter items");
        let batches = db.claim_recovery_chests(alice).unwrap();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].items.len(), 2);

        // P0-30: TransferIsland migrates `baf2_skyblock/players/data/<guest>.dat` -> `<target>.dat`!
        let guest4 = "ffffffff-ffff-4fff-8fff-ffffffffffff";
        let target4 = "99999999-9999-4999-8999-999999999999";
        let _ = db.ensure_player_island(guest4, "Guest4").unwrap();
        let pdata_dir = dir.join("baf2_skyblock/players/data");
        std::fs::create_dir_all(&pdata_dir).unwrap();
        std::fs::write(pdata_dir.join(format!("{guest4}.dat")), b"NBT-INV").unwrap();
        let tr = db
            .merge_guest_into(
                guest4,
                target4,
                "Target4",
                GuestMergeStrategy::TransferIsland,
                &[],
                Some(&dir),
            )
            .unwrap();
        assert!(tr.playerdata_removed);
        assert!(!pdata_dir.join(format!("{guest4}.dat")).exists());
        assert_eq!(
            std::fs::read(pdata_dir.join(format!("{target4}.dat"))).unwrap(),
            b"NBT-INV"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn coop_active_island_cap_ignores_death_restore_and_combat_log_persist() {
        let (db, dir) = temp_db("lot4-persistence");
        let alice = "11111111-1111-4111-8111-111111111111";
        let bob = "22222222-2222-4222-8222-222222222222";

        let (alice_isl, _) = db.ensure_player_island(alice, "Alice").unwrap();
        let (bob_isl, _) = db.ensure_player_island(bob, "Bob").unwrap();

        // P0-23: Bob owns bob_isl, joins Alice's Co-op -> find_primary_island_for_player MUST return Alice's island!
        let code = db.create_coop_invite(&alice_isl.island_id, alice, 20, 3600).unwrap();
        db.join_coop_by_code(&code, bob, "Bob").unwrap();
        assert_eq!(
            db.find_primary_island_for_player(bob).unwrap().unwrap().island_id,
            alice_isl.island_id
        );
        // Joining again when already member must fail without consuming uses
        assert!(db.join_coop_by_code(&code, bob, "Bob").is_err());

        // Cap at MAX_ISLAND_COOP_MEMBERS (Alice + Bob = 2, add 6 more -> 8, 9th fails!)
        for idx in 3..=MAX_ISLAND_COOP_MEMBERS {
            let uid = format!("{idx:08x}-0000-4000-8000-000000000000");
            db.join_coop_by_code(&code, &uid, &format!("M{idx}")).unwrap();
        }
        assert!(
            db.join_coop_by_code(&code, "99999999-0000-4000-8000-000000000000", "Overflow")
                .is_err()
        );

        // Leaving Co-op resets Bob's active_island_id cleanly back to bob_isl!
        assert!(db.leave_coop_island(&alice_isl.island_id, bob).unwrap());
        assert_eq!(
            db.find_primary_island_for_player(bob).unwrap().unwrap().island_id,
            bob_isl.island_id
        );

        // Two-phase recovery chest claim
        db.insert_recovery_item(bob, "test", "baf2:iron_plate", 12, None).unwrap();
        let unclaimed = db.list_unclaimed_recovery_chests(bob).unwrap();
        assert_eq!(unclaimed.len(), 1);
        assert!(db.mark_recovery_chest_claimed(unclaimed[0].id, bob).unwrap());
        assert!(db.list_unclaimed_recovery_chests(bob).unwrap().is_empty());

        // Persistent /ignore + offline /unignore by name
        assert!(db.add_player_ignore(alice, bob, "Bob").unwrap());
        assert_eq!(db.list_player_ignores(alice).unwrap(), vec![bob.to_owned()]);
        assert_eq!(
            db.remove_player_ignore_by_name(alice, "bob").unwrap().as_deref(),
            Some(bob)
        );
        assert!(db.list_player_ignores(alice).unwrap().is_empty());

        // Persistent pending_death_restores survives restart
        let saved = vec![CarriedItem {
            item: RecoveryItem {
                item_id: "minecraft:iron_pickaxe".into(),
                count: 1,
            },
            damage: 37,
        }];
        db.save_pending_death_restore(alice, false, &saved).unwrap();
        let (was_pvp, loaded) = db.take_pending_death_restore(alice).unwrap().unwrap();
        assert!(!was_pvp);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].item.item_id, "minecraft:iron_pickaxe");
        assert_eq!(loaded[0].damage, 37, "a worn tool comes back as worn");
        let before_wear: Vec<CarriedItem> =
            serde_json::from_str(r#"[{"item_id":"baf2:wrench","count":1}]"#).unwrap();
        assert_eq!((before_wear[0].item.count, before_wear[0].damage), (1, 0));
        assert!(db.take_pending_death_restore(alice).unwrap().is_none());

        // Combat-log penalty round-trip
        db.record_combat_log_penalty(alice, unix_now() + 600).unwrap();
        assert!(db.take_combat_log_penalty(alice).unwrap());
        assert!(!db.take_combat_log_penalty(alice).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedStaffSlot {
    pub slot: u32,
    pub item_id: String,
    pub count: u32,
    #[serde(default)]
    pub damage: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedStaffState {
    pub player_uuid: String,
    pub dim_id: String,
    pub pos: [f64; 3],
    pub gamemode: String,
    pub slots: Vec<SavedStaffSlot>,
    pub saved_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminIslandRow {
    pub island_id: String,
    pub name: String,
    pub owner_uuid: String,
    pub owner_name: Option<String>,
    pub core_tier: u32,
    pub power: f64,
    pub last_active_at: i64,
    pub quarantined: bool,
    pub quarantine_reason: Option<String>,
    #[serde(default)]
    pub access_mode: horizon_baf2_proto::IslandAccessMode,
    #[serde(default)]
    pub icon_item: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub member_count: u8,
    #[serde(default)]
    pub star_forge_deliveries: u32,
}

impl WorldDb {
    pub fn save_staff_state(&self, st: &SavedStaffState) -> Result<(), String> {
        let inv_json = serde_json::to_string(&st.slots).unwrap_or_else(|_| "[]".into());
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO staff_saved_state (player_uuid, dim_id, pos_x, pos_y, pos_z, gamemode, inventory_json, saved_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(player_uuid) DO UPDATE SET
               dim_id = excluded.dim_id,
               pos_x = excluded.pos_x,
               pos_y = excluded.pos_y,
               pos_z = excluded.pos_z,
               gamemode = excluded.gamemode,
               inventory_json = excluded.inventory_json,
               saved_at = excluded.saved_at",
            params![
                &st.player_uuid,
                &st.dim_id,
                st.pos[0],
                st.pos[1],
                st.pos[2],
                &st.gamemode,
                &inv_json,
                st.saved_at,
            ],
        )
        .map_err(|e| format!("save_staff_state: {e}"))?;
        Ok(())
    }

    pub fn take_staff_state(&self, player_uuid: &str) -> Result<Option<SavedStaffState>, String> {
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn.transaction().map_err(|e| format!("tx take_staff_state: {e}"))?;
        let row: Option<SavedStaffState> = tx
            .query_row(
                "SELECT player_uuid, dim_id, pos_x, pos_y, pos_z, gamemode, inventory_json, saved_at
                 FROM staff_saved_state WHERE player_uuid = ?1",
                params![player_uuid],
                |r| {
                    let inv_raw: String = r.get(6)?;
                    let slots: Vec<SavedStaffSlot> =
                        serde_json::from_str(&inv_raw).unwrap_or_default();
                    Ok(SavedStaffState {
                        player_uuid: r.get(0)?,
                        dim_id: r.get(1)?,
                        pos: [r.get(2)?, r.get(3)?, r.get(4)?],
                        gamemode: r.get(5)?,
                        slots,
                        saved_at: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("query staff_saved_state: {e}"))?;
        if row.is_some() {
            let _ = tx.execute(
                "DELETE FROM staff_saved_state WHERE player_uuid = ?1",
                params![player_uuid],
            );
        }
        tx.commit().map_err(|e| format!("commit take_staff_state: {e}"))?;
        Ok(row)
    }

    pub fn has_staff_state(&self, player_uuid: &str) -> bool {
        let Ok(conn) = self.conn.lock() else {
            return false;
        };
        conn.query_row(
            "SELECT 1 FROM staff_saved_state WHERE player_uuid = ?1",
            params![player_uuid],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .ok()
        .flatten()
        .is_some()
    }

    /// Read-only peek of `staff_saved_state` (used when an Admin saves their anti-reset survival
    /// inventory while actively in `/staff` or Admin Lab mode).
    pub fn peek_staff_state(&self, player_uuid: &str) -> Result<Option<SavedStaffState>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT player_uuid, dim_id, pos_x, pos_y, pos_z, gamemode, inventory_json, saved_at
             FROM staff_saved_state WHERE player_uuid = ?1",
            params![player_uuid],
            |r| {
                let inv_raw: String = r.get(6)?;
                let slots: Vec<SavedStaffSlot> =
                    serde_json::from_str(&inv_raw).unwrap_or_default();
                Ok(SavedStaffState {
                    player_uuid: r.get(0)?,
                    dim_id: r.get(1)?,
                    pos: [r.get(2)?, r.get(3)?, r.get(4)?],
                    gamemode: r.get(5)?,
                    slots,
                    saved_at: r.get(7)?,
                })
            },
        )
        .optional()
        .map_err(|e| format!("peek_staff_state: {e}"))
    }

    /// Updates ONLY the saved survival inventory slots inside `staff_saved_state` when an Admin
    /// triggers a vault inventory restore while in `/staff` or Admin Lab mode.
    pub fn update_staff_state_slots(
        &self,
        player_uuid: &str,
        slots: &[SavedStaffSlot],
    ) -> Result<bool, String> {
        let inv_json = serde_json::to_string(slots).unwrap_or_else(|_| "[]".into());
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let updated = conn
            .execute(
                "UPDATE staff_saved_state SET inventory_json = ?1 WHERE player_uuid = ?2",
                params![&inv_json, player_uuid],
            )
            .map_err(|e| format!("update_staff_state_slots: {e}"))?;
        Ok(updated > 0)
    }

    pub fn save_player_last_location(&self, loc: &PlayerLastLocation) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO player_last_locations (
                player_uuid, dim_id, pos_x, pos_y, pos_z, yaw, pitch,
                island_id, rel_x, rel_z, wilds_seed, wilds_biome,
                was_staff_mode, lab_zone, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(player_uuid) DO UPDATE SET
               dim_id = excluded.dim_id,
               pos_x = excluded.pos_x,
               pos_y = excluded.pos_y,
               pos_z = excluded.pos_z,
               yaw = excluded.yaw,
               pitch = excluded.pitch,
               island_id = excluded.island_id,
               rel_x = excluded.rel_x,
               rel_z = excluded.rel_z,
               wilds_seed = excluded.wilds_seed,
               wilds_biome = excluded.wilds_biome,
               was_staff_mode = excluded.was_staff_mode,
               lab_zone = excluded.lab_zone,
               updated_at = excluded.updated_at",
            params![
                &loc.player_uuid,
                &loc.dim_id,
                loc.pos[0],
                loc.pos[1],
                loc.pos[2],
                f64::from(loc.rot[0]),
                f64::from(loc.rot[1]),
                loc.island_id.as_deref(),
                loc.rel_xz.map(|r| r[0]),
                loc.rel_xz.map(|r| r[1]),
                loc.wilds_seed,
                loc.wilds_biome.map(i64::from),
                i32::from(loc.was_staff_mode),
                loc.lab_zone.as_deref(),
                loc.updated_at,
            ],
        )
        .map_err(|e| format!("save_player_last_location: {e}"))?;
        Ok(())
    }

    pub fn save_player_last_locations_batch(&self, locs: &[PlayerLastLocation]) -> Result<usize, String> {
        if locs.is_empty() {
            return Ok(0);
        }
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin save_player_last_locations_batch: {e}"))?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO player_last_locations (
                        player_uuid, dim_id, pos_x, pos_y, pos_z, yaw, pitch,
                        island_id, rel_x, rel_z, wilds_seed, wilds_biome,
                        was_staff_mode, lab_zone, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                     ON CONFLICT(player_uuid) DO UPDATE SET
                       dim_id = excluded.dim_id,
                       pos_x = excluded.pos_x,
                       pos_y = excluded.pos_y,
                       pos_z = excluded.pos_z,
                       yaw = excluded.yaw,
                       pitch = excluded.pitch,
                       island_id = excluded.island_id,
                       rel_x = excluded.rel_x,
                       rel_z = excluded.rel_z,
                       wilds_seed = excluded.wilds_seed,
                       wilds_biome = excluded.wilds_biome,
                       was_staff_mode = excluded.was_staff_mode,
                       lab_zone = excluded.lab_zone,
                       updated_at = excluded.updated_at",
                )
                .map_err(|e| format!("prepare save_player_last_locations_batch: {e}"))?;
            for loc in locs {
                stmt.execute(params![
                    &loc.player_uuid,
                    &loc.dim_id,
                    loc.pos[0],
                    loc.pos[1],
                    loc.pos[2],
                    f64::from(loc.rot[0]),
                    f64::from(loc.rot[1]),
                    loc.island_id.as_deref(),
                    loc.rel_xz.map(|r| r[0]),
                    loc.rel_xz.map(|r| r[1]),
                    loc.wilds_seed,
                    loc.wilds_biome.map(i64::from),
                    i32::from(loc.was_staff_mode),
                    loc.lab_zone.as_deref(),
                    loc.updated_at,
                ])
                .map_err(|e| format!("exec save_player_last_locations_batch: {e}"))?;
            }
        }
        tx.commit()
            .map_err(|e| format!("commit save_player_last_locations_batch: {e}"))?;
        Ok(locs.len())
    }

    pub fn load_player_last_location(&self, player_uuid: &str) -> Result<Option<PlayerLastLocation>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.query_row(
            "SELECT player_uuid, dim_id, pos_x, pos_y, pos_z, yaw, pitch,
                    island_id, rel_x, rel_z, wilds_seed, wilds_biome,
                    was_staff_mode, lab_zone, updated_at
             FROM player_last_locations WHERE player_uuid = ?1",
            params![player_uuid],
            |r| {
                let rel_x: Option<f64> = r.get(8)?;
                let rel_z: Option<f64> = r.get(9)?;
                let rel_xz = match (rel_x, rel_z) {
                    (Some(rx), Some(rz)) => Some([rx, rz]),
                    _ => None,
                };
                let wb: Option<i64> = r.get(11)?;
                Ok(PlayerLastLocation {
                    player_uuid: r.get(0)?,
                    dim_id: r.get(1)?,
                    pos: [r.get(2)?, r.get(3)?, r.get(4)?],
                    rot: [r.get::<_, f64>(5)? as f32, r.get::<_, f64>(6)? as f32],
                    island_id: r.get(7)?,
                    rel_xz,
                    wilds_seed: r.get(10)?,
                    wilds_biome: wb.and_then(|v| u8::try_from(v).ok()),
                    was_staff_mode: r.get::<_, i64>(12)? != 0,
                    lab_zone: r.get(13)?,
                    updated_at: r.get(14)?,
                })
            },
        )
        .optional()
        .map_err(|e| format!("load_player_last_location: {e}"))
    }

    pub fn clear_player_last_location(&self, player_uuid: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "DELETE FROM player_last_locations WHERE player_uuid = ?1",
            params![player_uuid],
        )
        .map_err(|e| format!("clear_player_last_location: {e}"))?;
        Ok(())
    }

    pub fn clear_last_locations_for_island(&self, island_id: &str) -> Result<usize, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "DELETE FROM player_last_locations WHERE island_id = ?1",
            params![island_id],
        )
        .map_err(|e| format!("clear_last_locations_for_island: {e}"))
    }

    pub fn set_island_quarantine(
        &self,
        island_id: &str,
        quarantine: bool,
        actor: &str,
        reason: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        if quarantine {
            conn.execute(
                "INSERT INTO island_quarantine (island_id, reason, actor, created_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(island_id) DO UPDATE SET reason = excluded.reason, actor = excluded.actor, created_at = excluded.created_at",
                params![island_id, reason.trim(), actor.trim(), unix_now()],
            )
            .map_err(|e| format!("set_island_quarantine: {e}"))?;
        } else {
            conn.execute(
                "DELETE FROM island_quarantine WHERE island_id = ?1",
                params![island_id],
            )
            .map_err(|e| format!("clear_island_quarantine: {e}"))?;
        }
        Ok(())
    }

    pub fn list_quarantined_islands(&self) -> Result<std::collections::HashMap<String, String>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare("SELECT island_id, reason FROM island_quarantine")
            .map_err(|e| format!("prepare list_quarantined_islands: {e}"))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| format!("query list_quarantined_islands: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("collect list_quarantined_islands: {e}"))?;
        Ok(rows.into_iter().collect())
    }

    pub fn list_islands_for_admin(&self, query: Option<&str>, limit: usize) -> Result<Vec<AdminIslandRow>, String> {
        let q_like = query
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_ascii_lowercase()));
        let conn = self.ro_conn.lock().map_err(|_| "world_db ro mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT i.island_id, i.name, i.owner_uuid,
                        (SELECT m.display_name FROM island_members m WHERE m.island_id = i.island_id AND m.role = 'owner' LIMIT 1),
                        i.core_tier, i.power, i.last_active_at,
                        q.reason,
                        i.allow_visitors, i.access_mode, i.icon_item, i.tagline,
                        (SELECT COUNT(*) FROM island_members mc WHERE mc.island_id = i.island_id),
                        i.star_forge_deliveries
                 FROM islands i
                 LEFT JOIN island_quarantine q ON q.island_id = i.island_id
                 WHERE (?1 IS NULL
                        OR LOWER(i.name) LIKE ?1
                        OR LOWER(i.island_id) LIKE ?1
                        OR LOWER(i.owner_uuid) LIKE ?1
                        OR EXISTS (
                            SELECT 1 FROM island_members m2
                            WHERE m2.island_id = i.island_id
                              AND m2.role = 'owner'
                              AND LOWER(m2.display_name) LIKE ?1
                        ))
                 ORDER BY i.last_active_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| format!("prepare list_islands_for_admin: {e}"))?;
        let rows = stmt
            .query_map(params![q_like, limit.clamp(1, 200) as i64], |r| {
                let q_reason: Option<String> = r.get(7)?;
                let allow_visitors = r.get::<_, i64>(8)? != 0;
                let access_raw: Option<String> = r.get(9)?;
                let icon_raw: String = r.get(10)?;
                Ok(AdminIslandRow {
                    island_id: r.get(0)?,
                    name: r.get(1)?,
                    owner_uuid: r.get(2)?,
                    owner_name: r.get(3)?,
                    core_tier: r.get::<_, i64>(4)?.max(1) as u32,
                    power: r.get(5)?,
                    last_active_at: r.get(6)?,
                    quarantined: q_reason.is_some(),
                    quarantine_reason: q_reason,
                    access_mode: horizon_baf2_proto::IslandAccessMode::from_db(
                        access_raw.as_deref(),
                        allow_visitors,
                    ),
                    icon_item: horizon_baf2_proto::sanitize_island_icon(&icon_raw).to_owned(),
                    tagline: r.get(11)?,
                    member_count: r.get::<_, i64>(12)?.clamp(1, u8::MAX as i64) as u8,
                    star_forge_deliveries: r.get::<_, i64>(13)?.max(0) as u32,
                })
            })
            .map_err(|e| format!("query list_islands_for_admin: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("collect list_islands_for_admin: {e}"))?;
        Ok(rows)
    }

    pub fn insert_in_game_report(
        &self,
        reporter_uuid: &str,
        reporter_name: &str,
        target_uuid: Option<&str>,
        target_name: &str,
        reason: &str,
        chat_evidence_json: &str,
    ) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO in_game_reports (reporter_uuid, reporter_name, target_uuid, target_name, reason, chat_evidence_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                reporter_uuid,
                reporter_name,
                target_uuid,
                target_name,
                reason.trim(),
                chat_evidence_json,
                unix_now(),
            ],
        )
        .map_err(|e| format!("insert_in_game_report: {e}"))?;
        Ok(conn.last_insert_rowid())
    }

    pub fn count_in_game_reports(&self) -> u64 {
        let Ok(conn) = self.ro_conn.lock() else {
            return 0;
        };
        conn.query_row(
            "SELECT COUNT(*) FROM in_game_reports WHERE status IN ('open', 'claimed')",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        .max(0) as u64
    }

    /// RGPD 12-month moderation retention purge for closed in-game `/report` entries (`P0-3`).
    pub fn purge_expired_in_game_reports(&self, retention_days: i64) -> Result<usize, String> {
        let cutoff = unix_now().saturating_sub(retention_days.max(30) * 86_400);
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "DELETE FROM in_game_reports
             WHERE status IN ('resolved', 'dismissed')
               AND COALESCE(resolved_at, created_at) < ?1",
            params![cutoff],
        )
        .map_err(|e| format!("purge_expired_in_game_reports: {e}"))
    }

    pub fn list_in_game_reports_filtered(
        &self,
        status_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<serde_json::Value>, String> {
        let conn = self.ro_conn.lock().map_err(|_| "world_db ro mutex poisoned".to_owned())?;
        let status_norm = status_filter
            .map(str::trim)
            .filter(|s| matches!(*s, "open" | "claimed" | "resolved" | "dismissed"));
        let mut stmt = conn
            .prepare(
                "SELECT id, reporter_uuid, reporter_name, target_uuid, target_name, reason,
                        chat_evidence_json, status, claimed_by, resolution_note, resolved_at, created_at
                 FROM in_game_reports
                 WHERE (?1 IS NULL OR status = ?1)
                 ORDER BY CASE WHEN status IN ('open', 'claimed') THEN 0 ELSE 1 END, id DESC
                 LIMIT ?2",
            )
            .map_err(|e| format!("prepare list_in_game_reports: {e}"))?;
        let rows = stmt
            .query_map(params![status_norm, limit.clamp(1, 200) as i64], |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, i64>(0)?,
                    "reporter_uuid": r.get::<_, String>(1)?,
                    "reporter_name": r.get::<_, String>(2)?,
                    "target_uuid": r.get::<_, Option<String>>(3)?,
                    "target_name": r.get::<_, String>(4)?,
                    "reason": r.get::<_, String>(5)?,
                    "chat_evidence_json": r.get::<_, String>(6)?,
                    "status": r.get::<_, String>(7)?,
                    "claimed_by": r.get::<_, Option<String>>(8)?,
                    "resolution_note": r.get::<_, Option<String>>(9)?,
                    "resolved_at": r.get::<_, Option<i64>>(10)?,
                    "created_at": r.get::<_, i64>(11)?,
                }))
            })
            .map_err(|e| format!("query list_in_game_reports: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("collect list_in_game_reports: {e}"))?;
        Ok(rows)
    }

    pub fn list_staff_report_entries(
        &self,
        limit: usize,
    ) -> Result<Vec<horizon_baf2_proto::StaffReportEntry>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, reporter_name, target_name, target_uuid, reason, status,
                        claimed_by, resolution_note, created_at, chat_evidence_json
                 FROM in_game_reports
                 ORDER BY CASE WHEN status IN ('open', 'claimed') THEN 0 ELSE 1 END, id DESC
                 LIMIT ?1",
            )
            .map_err(|e| format!("prepare list_staff_report_entries: {e}"))?;
        let rows = stmt
            .query_map(params![limit.clamp(1, 40) as i64], |r| {
                let raw_ev: String = r.get(9)?;
                let evidence: Vec<String> = serde_json::from_str(&raw_ev).unwrap_or_default();
                Ok(horizon_baf2_proto::StaffReportEntry {
                    id: r.get(0)?,
                    reporter_name: r.get(1)?,
                    target_name: r.get(2)?,
                    target_uuid: r.get(3)?,
                    reason: r.get(4)?,
                    status: r.get(5)?,
                    claimed_by: r.get(6)?,
                    resolution_note: r.get(7)?,
                    created_at: r.get(8)?,
                    evidence: evidence.into_iter().take(6).collect(),
                })
            })
            .map_err(|e| format!("query list_staff_report_entries: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("collect list_staff_report_entries: {e}"))?;
        Ok(rows)
    }

    pub fn update_in_game_report(
        &self,
        report_id: i64,
        status: &str,
        actor_name: &str,
        resolution_note: Option<&str>,
    ) -> Result<Option<serde_json::Value>, String> {
        let status = status.trim();
        if !matches!(status, "open" | "claimed" | "resolved" | "dismissed") {
            return Err("invalid report status".into());
        }
        let now = unix_now();
        let resolved_at = matches!(status, "resolved" | "dismissed").then_some(now);
        let claimed_by = match status {
            "open" => None,
            _ => Some(actor_name.trim().to_owned()),
        };
        let note = resolution_note
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(240).collect::<String>());
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let updated = conn
            .execute(
                "UPDATE in_game_reports
                 SET status = ?1,
                     claimed_by = COALESCE(?2, claimed_by),
                     resolution_note = COALESCE(?3, resolution_note),
                     resolved_at = ?4
                 WHERE id = ?5",
                params![status, claimed_by, note, resolved_at, report_id],
            )
            .map_err(|e| format!("update_in_game_report: {e}"))?;
        if updated == 0 {
            return Ok(None);
        }
        let rec = conn
            .query_row(
                "SELECT id, reporter_uuid, reporter_name, target_uuid, target_name, reason,
                        chat_evidence_json, status, claimed_by, resolution_note, resolved_at, created_at
                 FROM in_game_reports WHERE id = ?1",
                params![report_id],
                |r| {
                    Ok(serde_json::json!({
                        "id": r.get::<_, i64>(0)?,
                        "reporter_uuid": r.get::<_, String>(1)?,
                        "reporter_name": r.get::<_, String>(2)?,
                        "target_uuid": r.get::<_, Option<String>>(3)?,
                        "target_name": r.get::<_, String>(4)?,
                        "reason": r.get::<_, String>(5)?,
                        "chat_evidence_json": r.get::<_, String>(6)?,
                        "status": r.get::<_, String>(7)?,
                        "claimed_by": r.get::<_, Option<String>>(8)?,
                        "resolution_note": r.get::<_, Option<String>>(9)?,
                        "resolved_at": r.get::<_, Option<i64>>(10)?,
                        "created_at": r.get::<_, i64>(11)?,
                    }))
                },
            )
            .map_err(|e| format!("fetch updated in_game_report: {e}"))?;
        Ok(Some(rec))
    }

    pub fn upsert_admin_plot(
        &self,
        plot_id: &str,
        owner_uuid: &str,
        label: &str,
        preset: &str,
        origin_x: i32,
        origin_z: i32,
        infinite_power: bool,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "INSERT INTO admin_plots (plot_id, owner_uuid, label, preset, origin_x, origin_z, infinite_power, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(plot_id) DO UPDATE SET
               owner_uuid = excluded.owner_uuid,
               label = excluded.label,
               preset = excluded.preset,
               origin_x = excluded.origin_x,
               origin_z = excluded.origin_z,
               infinite_power = excluded.infinite_power,
               updated_at = excluded.updated_at",
            params![
                plot_id,
                owner_uuid,
                label,
                preset,
                origin_x,
                origin_z,
                i64::from(infinite_power),
                unix_now(),
            ],
        )
        .map_err(|e| format!("upsert_admin_plot: {e}"))?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn list_admin_plots(&self) -> Result<Vec<(String, String, String, i32, i32, bool)>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let mut stmt = conn
            .prepare("SELECT plot_id, label, preset, origin_x, origin_z, infinite_power FROM admin_plots ORDER BY updated_at DESC")
            .map_err(|e| format!("prepare list_admin_plots: {e}"))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i32>(3)?,
                    r.get::<_, i32>(4)?,
                    r.get::<_, i64>(5)? != 0,
                ))
            })
            .map_err(|e| format!("query list_admin_plots: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("collect list_admin_plots: {e}"))?;
        Ok(rows)
    }

    pub fn get_last_seen_notice_id(&self, player_uuid: &str) -> Result<String, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let val: Option<String> = conn
            .query_row(
                "SELECT last_seen_notice_id FROM player_prefs WHERE player_uuid = ?1",
                params![player_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("get_last_seen_notice_id: {e}"))?;
        Ok(val.unwrap_or_default())
    }

    pub fn set_last_seen_notice_id(&self, player_uuid: &str, notice_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "UPDATE player_prefs SET last_seen_notice_id = ?2 WHERE player_uuid = ?1",
            params![player_uuid, notice_id],
        )
        .map_err(|e| format!("set_last_seen_notice_id: {e}"))?;
        Ok(())
    }

    pub fn get_last_seen_patch_note_id(&self, player_uuid: &str) -> Result<String, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let val: Option<String> = conn
            .query_row(
                "SELECT last_seen_patch_note_id FROM player_prefs WHERE player_uuid = ?1",
                params![player_uuid],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("get_last_seen_patch_note_id: {e}"))?;
        Ok(val.unwrap_or_default())
    }

    pub fn set_last_seen_patch_note_id(&self, player_uuid: &str, note_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        conn.execute(
            "UPDATE player_prefs SET last_seen_patch_note_id = ?2 WHERE player_uuid = ?1",
            params![player_uuid, note_id],
        )
        .map_err(|e| format!("set_last_seen_patch_note_id: {e}"))?;
        Ok(())
    }

    /// Resets a single island atomically back to a pristine T1 starter island while preserving
    /// its `island_id`, grid cell, ownership and co-op membership.
    pub fn reset_single_island_to_starter(&self, island_id: &str) -> Result<WorldIslandRow, String> {
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let now = unix_now();
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin reset_single_island_to_starter: {e}"))?;
        let changed = tx
            .execute(
                "UPDATE islands
                 SET core_tier = 1,
                     starwright_stage = 1,
                     starwright_done = 0,
                     star_forge_deliveries = 0,
                     power = 0.0,
                     core_delivered_json = '{}',
                     quest_counts_json = '{}',
                     quest_completed_json = '[]',
                     expanded_tier = 1,
                     has_relevant_data = 0,
                     updated_at = ?2
                 WHERE island_id = ?1",
                params![island_id, now],
            )
            .map_err(|e| format!("update islands reset_single_island_to_starter: {e}"))?;
        if changed == 0 {
            return Err(format!("Île '{island_id}' introuvable"));
        }
        tx.execute(
            "DELETE FROM island_state_blobs WHERE island_id = ?1",
            params![island_id],
        )
        .map_err(|e| format!("delete state blob reset_single_island: {e}"))?;
        tx.execute(
            "DELETE FROM island_voxel_blobs WHERE island_id = ?1",
            params![island_id],
        )
        .map_err(|e| format!("delete voxel blob reset_single_island: {e}"))?;
        let _ = tx.execute(
            "DELETE FROM player_last_locations WHERE island_id = ?1",
            params![island_id],
        );
        let _ = tx.execute(
            "DELETE FROM player_island_inventories WHERE island_id = ?1",
            params![island_id],
        );
        // Mark every member whose on-disk `.dat` belonged to this island so offline members
        // receive a clean starter inventory on next login instead of saving pre-reset `.dat` back.
        let members: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT player_uuid FROM island_members WHERE island_id = ?1")
                .map_err(|e| format!("list members reset_single_island: {e}"))?;
            stmt.query_map(params![island_id], |r| r.get(0))
                .map_err(|e| format!("map members reset_single_island: {e}"))?
                .filter_map(Result::ok)
                .collect()
        };
        for m_uuid in members {
            let key = format!("dat_island:{m_uuid}");
            let cur: Option<String> = tx
                .query_row(
                    "SELECT value FROM world_meta WHERE key = ?1",
                    params![&key],
                    |r| r.get(0),
                )
                .optional()
                .unwrap_or(None);
            if cur.is_none() || cur.as_deref() == Some(island_id) {
                let _ = tx.execute(
                    "INSERT INTO world_meta (key, value) VALUES (?1, '__reset__')
                     ON CONFLICT(key) DO UPDATE SET value = '__reset__'",
                    params![&key],
                );
            }
        }
        let row = tx
            .query_row(
                "SELECT island_id, grid_x, grid_z, owner_uuid, name, core_tier,
                        starwright_stage, starwright_done, star_forge_deliveries, power,
                        is_sandbox, allow_visitors, expanded_tier, has_relevant_data, last_active_at,
                        access_mode, icon_item, tagline
                 FROM islands WHERE island_id = ?1",
                params![island_id],
                row_to_island,
            )
            .map_err(|e| format!("reload island after reset: {e}"))?;
        tx.commit()
            .map_err(|e| format!("commit reset_single_island_to_starter: {e}"))?;
        Ok(row)
    }

    /// Atomically wipes all gameplay world tables in `baf2-world.sqlite` for a clean World/Full Reset
    /// (preserves schema + `in_game_reports` audit trail; resets Wilds cycle metadata).
    pub fn wipe_world_for_reset(&self) -> Result<serde_json::Value, String> {
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin wipe_world_for_reset: {e}"))?;
        let islands_deleted = tx.execute("DELETE FROM islands", []).unwrap_or(0);
        let members_deleted = tx.execute("DELETE FROM island_members", []).unwrap_or(0);
        let _ = tx.execute("DELETE FROM island_coop_invites", []);
        let _ = tx.execute("DELETE FROM island_state_blobs", []);
        let _ = tx.execute("DELETE FROM island_voxel_blobs", []);
        let prefs_deleted = tx.execute("DELETE FROM player_prefs", []).unwrap_or(0);
        let recovery_deleted = tx.execute("DELETE FROM recovery_chests", []).unwrap_or(0);
        let trades_deleted = tx.execute("DELETE FROM trade_ledger", []).unwrap_or(0);
        let _ = tx.execute("DELETE FROM player_achievements", []);
        let _ = tx.execute("DELETE FROM player_ignores", []);
        let _ = tx.execute("DELETE FROM pending_death_restores", []);
        let _ = tx.execute("DELETE FROM combat_log_penalties", []);
        let _ = tx.execute("DELETE FROM staff_saved_state", []);
        let _ = tx.execute("DELETE FROM player_last_locations", []);
        let _ = tx.execute("DELETE FROM island_quarantine", []);
        let _ = tx.execute("DELETE FROM admin_plots", []);
        let _ = tx.execute("DELETE FROM world_meta WHERE key LIKE 'wilds_%'", []);
        let _ = tx.execute(
            "DELETE FROM world_meta WHERE key LIKE 'admin_vault_restored:%'",
            [],
        );
        tx.commit()
            .map_err(|e| format!("commit wipe_world_for_reset: {e}"))?;
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        drop(conn);
        self.invalidate_member_role_cache();
        Ok(serde_json::json!({
            "islands_deleted": islands_deleted,
            "members_deleted": members_deleted,
            "player_prefs_deleted": prefs_deleted,
            "recovery_chests_deleted": recovery_deleted,
            "trades_deleted": trades_deleted,
        }))
    }

    /// Restores `baf2-world.sqlite` online and atomically from a verified snapshot SQLite file.
    /// Runs `PRAGMA integrity_check` on the source first and copies the intersection of columns per table
    /// inside a single `BEGIN IMMEDIATE ... COMMIT` transaction (schema-evolution safe, zero restart!).
    pub fn restore_from_sqlite_file(&self, src_path: &Path) -> Result<WorldStatsSummary, String> {
        if !src_path.is_file() {
            return Err(format!("Snapshot monde introuvable: {}", src_path.display()));
        }
        let mut conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let src_str = src_path
            .to_str()
            .ok_or_else(|| "Chemin snapshot monde non UTF-8".to_owned())?;
        conn.execute("ATTACH DATABASE ?1 AS restore_src", params![src_str])
            .map_err(|e| format!("attach restore_src: {e}"))?;

        let result: Result<(), String> = (|| {
            let integrity: String = conn
                .query_row("PRAGMA restore_src.integrity_check", [], |r| r.get(0))
                .map_err(|e| format!("integrity_check restore_src: {e}"))?;
            if integrity != "ok" {
                return Err(format!("Snapshot baf2-world.sqlite corrompu: {integrity}"));
            }

            let list_tables = |c: &Connection, schema: &str| -> Result<Vec<String>, String> {
                let mut stmt = c
                    .prepare(&format!(
                        "SELECT name FROM {schema}.sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'"
                    ))
                    .map_err(|e| format!("list_tables {schema}: {e}"))?;
                let rows = stmt
                    .query_map([], |r| r.get::<_, String>(0))
                    .map_err(|e| format!("query tables {schema}: {e}"))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("collect tables {schema}: {e}"))?;
                Ok(rows)
            };

            let main_tables = list_tables(&conn, "main")?;
            let src_tables: std::collections::HashSet<String> =
                list_tables(&conn, "restore_src")?.into_iter().collect();

            let quote_ident = |id: &str| -> String { format!("\"{}\"", id.replace('"', "\"\"")) };
            let list_cols = |c: &Connection, schema: &str, tbl: &str| -> Result<Vec<String>, String> {
                let mut stmt = c
                    .prepare(&format!("PRAGMA {schema}.table_info({})", quote_ident(tbl)))
                    .map_err(|e| format!("table_info {schema}.{tbl}: {e}"))?;
                let rows = stmt
                    .query_map([], |r| r.get::<_, String>(1))
                    .map_err(|e| format!("query cols {schema}.{tbl}: {e}"))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("collect cols {schema}.{tbl}: {e}"))?;
                Ok(rows)
            };

            conn.execute_batch("PRAGMA foreign_keys = OFF;")
                .map_err(|e| format!("disable fk: {e}"))?;
            let tx = conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| format!("begin restore tx: {e}"))?;

            for tbl in &main_tables {
                let qtbl = quote_ident(tbl);
                tx.execute(&format!("DELETE FROM main.{qtbl}"), [])
                    .map_err(|e| format!("clear table {tbl}: {e}"))?;
                if src_tables.contains(tbl) {
                    let main_cols = list_cols(&tx, "main", tbl)?;
                    let src_cols: std::collections::HashSet<String> =
                        list_cols(&tx, "restore_src", tbl)?.into_iter().collect();
                    let common: Vec<String> = main_cols
                        .into_iter()
                        .filter(|c| src_cols.contains(c))
                        .map(|c| quote_ident(&c))
                        .collect();
                    if !common.is_empty() {
                        let col_list = common.join(", ");
                        tx.execute(
                            &format!(
                                "INSERT INTO main.{qtbl} ({col_list}) SELECT {col_list} FROM restore_src.{qtbl}"
                            ),
                            [],
                        )
                        .map_err(|e| format!("restore table {tbl}: {e}"))?;
                    }
                }
            }
            tx.commit().map_err(|e| format!("commit restore tx: {e}"))?;
            let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA wal_checkpoint(TRUNCATE);");
            Ok(())
        })();

        let _ = conn.execute_batch("PRAGMA foreign_keys = ON; DETACH DATABASE restore_src;");
        result?;
        drop(conn);
        self.invalidate_member_role_cache();
        self.stats_summary()
    }

    /// Returns exact pre-flight world counts and file size for the Reset / Revert console.
    pub fn world_reset_impact_stats(&self) -> serde_json::Value {
        let stats = self.stats_summary().unwrap_or_default();
        let (recovery_unclaimed, trades_total, achievements_total) = match self.conn.lock() {
            Ok(conn) => {
                let rec: u64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM recovery_chests WHERE claimed_at IS NULL",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap_or(0)
                    .max(0) as u64;
                let tr: u64 = conn
                    .query_row("SELECT COUNT(*) FROM trade_ledger", [], |r| r.get::<_, i64>(0))
                    .unwrap_or(0)
                    .max(0) as u64;
                let ach: u64 = conn
                    .query_row("SELECT COUNT(*) FROM player_achievements", [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap_or(0)
                    .max(0) as u64;
                (rec, tr, ach)
            }
            Err(_) => (0, 0, 0),
        };
        let db_bytes = std::fs::metadata(&self.db_path).map(|m| m.len()).unwrap_or(0);
        serde_json::json!({
            "islands_total": stats.islands_total,
            "members_total": stats.members_total,
            "weekly_active_players": stats.weekly_active_players,
            "total_players_seen": stats.total_players_seen,
            "recovery_unclaimed": recovery_unclaimed,
            "trades_total": trades_total,
            "achievements_total": achievements_total,
            "world_db_bytes": db_bytes,
        })
    }

    /// Returns full live admin inspection details for a single island (row, members, quarantine,
    /// completed quests, and real machine/reactor/silo breakdown parsed from `island_state_blobs`).
    pub fn inspect_island_for_admin(&self, island_id: &str) -> Result<Option<serde_json::Value>, String> {
        let conn = self.conn.lock().map_err(|_| "world_db mutex poisoned".to_owned())?;
        let row_opt: Option<serde_json::Value> = conn
            .query_row(
                "SELECT i.island_id, i.grid_x, i.grid_z, i.owner_uuid,
                        COALESCE((SELECT display_name FROM island_members m WHERE m.island_id = i.island_id AND m.role = 'owner' LIMIT 1), i.owner_uuid),
                        i.name, i.core_tier, i.starwright_stage, i.starwright_done,
                        i.star_forge_deliveries, i.power, i.is_sandbox, i.allow_visitors,
                        i.expanded_tier, i.has_relevant_data, i.last_active_at, i.quest_completed_json,
                        q.reason, q.actor, q.created_at
                 FROM islands i
                 LEFT JOIN island_quarantine q ON q.island_id = i.island_id
                 WHERE i.island_id = ?1",
                params![island_id],
                |r| {
                    let quests_raw: String = r.get(16)?;
                    let quests: Vec<String> = serde_json::from_str(&quests_raw).unwrap_or_default();
                    let q_reason: Option<String> = r.get(17)?;
                    Ok(serde_json::json!({
                        "island_id": r.get::<_, String>(0)?,
                        "grid_x": r.get::<_, i32>(1)?,
                        "grid_z": r.get::<_, i32>(2)?,
                        "owner_uuid": r.get::<_, String>(3)?,
                        "owner_name": r.get::<_, String>(4)?,
                        "name": r.get::<_, String>(5)?,
                        "core_tier": r.get::<_, i64>(6)?,
                        "starwright_stage": r.get::<_, i64>(7)?,
                        "starwright_done": r.get::<_, i64>(8)?,
                        "star_forge_deliveries": r.get::<_, i64>(9)?,
                        "power": r.get::<_, f64>(10)?,
                        "is_sandbox": r.get::<_, i64>(11)? != 0,
                        "allow_visitors": r.get::<_, i64>(12)? != 0,
                        "expanded_tier": r.get::<_, i64>(13)?,
                        "has_relevant_data": r.get::<_, i64>(14)? != 0,
                        "last_active_at": r.get::<_, i64>(15)?,
                        "completed_quests_count": quests.len(),
                        "quarantined": q_reason.is_some(),
                        "quarantine_reason": q_reason,
                        "quarantine_actor": r.get::<_, Option<String>>(18)?,
                        "quarantine_at": r.get::<_, Option<i64>>(19)?,
                    }))
                },
            )
            .optional()
            .map_err(|e| format!("inspect_island_for_admin: {e}"))?;
        let Some(mut base) = row_opt else {
            return Ok(None);
        };
        let mut mstmt = conn
            .prepare("SELECT player_uuid, display_name, role, joined_at FROM island_members WHERE island_id = ?1 ORDER BY role DESC, joined_at ASC")
            .map_err(|e| format!("prepare inspect members: {e}"))?;
        let members: Vec<serde_json::Value> = mstmt
            .query_map(params![island_id], |r| {
                Ok(serde_json::json!({
                    "player_uuid": r.get::<_, String>(0)?,
                    "display_name": r.get::<_, String>(1)?,
                    "role": r.get::<_, String>(2)?,
                    "joined_at": r.get::<_, i64>(3)?,
                }))
            })
            .map_err(|e| format!("query inspect members: {e}"))?
            .filter_map(Result::ok)
            .collect();

        let state_raw: Option<String> = conn
            .query_row(
                "SELECT state_json FROM island_state_blobs WHERE island_id = ?1",
                params![island_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        let voxel_row: Option<(Vec<u8>, i64)> = conn
            .query_row(
                "SELECT voxel_blob, block_count FROM island_voxel_blobs WHERE island_id = ?1",
                params![island_id],
                |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .unwrap_or(None);
        let voxel_blocks: i64 = voxel_row.as_ref().map(|(_, c)| *c).unwrap_or(0);

        let mut block_counts: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
        let mut total_machines = 0u32;
        let mut total_silos = 0u32;
        let mut total_reactors = 0u32;
        let mut total_batteries = 0u32;
        let mut total_belts = 0u32;
        let mut power_cap = 0.0f64;

        // Decode real gzipped voxel snapshot to count every real `baf2:*` block placed on the island
        if let Some((ref blob, _)) = voxel_row
            && let Ok(snap) = crate::island_store::decode_voxel_snapshot_gzip(blob)
        {
            for run in &snap.runs {
                if let Some(raw_state) = snap.palette.get(run.block_idx as usize) {
                    let block_id = raw_state.split('[').next().unwrap_or(raw_state);
                    if block_id.starts_with("baf2:") {
                        let cnt = u32::from(run.height);
                        *block_counts.entry(block_id.to_owned()).or_insert(0) += cnt;
                        if block_id.contains("belt") || block_id.contains("splitter") || block_id.contains("sorter") {
                            total_belts = total_belts.saturating_add(cnt);
                        } else if block_id.contains("silo") {
                            total_silos = total_silos.saturating_add(cnt);
                        } else if block_id == "baf2:reactor_core" {
                            total_reactors = total_reactors.saturating_add(cnt);
                        } else if block_id == "baf2:battery_core" {
                            total_batteries = total_batteries.saturating_add(cnt);
                        } else {
                            total_machines = total_machines.saturating_add(cnt);
                        }
                    }
                }
            }
        }

        // Supplement with logical state blob telemetry (`silos`, `reactors`, `battery_plans`, `progress.power_cap`)
        if let Some(raw) = state_raw
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            if let Some(arr) = val.get("silos").and_then(|v| v.as_array()) {
                total_silos = total_silos.max(arr.len() as u32);
            }
            if let Some(arr) = val.get("reactors").and_then(|v| v.as_array()) {
                total_reactors = total_reactors.max(arr.len() as u32);
            }
            if let Some(arr) = val.get("battery_plans").and_then(|v| v.as_array()) {
                total_batteries = total_batteries.max(arr.len() as u32);
            }
            if let Some(arr) = val.get("machine_slots").and_then(|v| v.as_array()) {
                total_machines = total_machines.max(arr.len() as u32);
            }
            if let Some(cap) = val
                .get("progress")
                .and_then(|p| p.get("power_cap"))
                .and_then(|v| v.as_f64())
            {
                power_cap = cap;
            }
        }
        let mut breakdown: Vec<serde_json::Value> = block_counts
            .into_iter()
            .map(|(block_id, count)| serde_json::json!({ "block_id": block_id, "count": count }))
            .collect();
        breakdown.sort_by(|a, b| {
            b["count"]
                .as_u64()
                .unwrap_or(0)
                .cmp(&a["count"].as_u64().unwrap_or(0))
        });

        if let Some(obj) = base.as_object_mut() {
            obj.insert("members".into(), serde_json::Value::Array(members));
            obj.insert("voxel_block_count".into(), serde_json::json!(voxel_blocks));
            obj.insert("power_cap".into(), serde_json::json!(power_cap));
            obj.insert(
                "telemetry".into(),
                serde_json::json!({
                    "machines_total": total_machines,
                    "silos_total": total_silos,
                    "reactors_total": total_reactors,
                    "batteries_total": total_batteries,
                    "belts_total": total_belts,
                    "breakdown": breakdown,
                }),
            );
        }
        Ok(Some(base))
    }
}

#[cfg(test)]
mod admin_query_tests {
    use super::*;

    #[test]
    fn trade_filter_by_player_uuid_and_island_search_by_owner_name_work() {
        let dir = std::env::temp_dir().join(format!("hf-world-db-admin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(&dir).expect("open temp world db");

        let (isl, _) = db
            .ensure_player_island("uuid-owner-1", "Krizyx")
            .expect("create island");
        db.rename_island(&isl.island_id, "uuid-owner-1", "Usine Alpha")
            .expect("rename island");
        let (isl2, _) = db
            .ensure_player_island("uuid-owner-2", "OtherPlayer")
            .expect("create second island");
        db.rename_island(&isl2.island_id, "uuid-owner-2", "Usine Beta")
            .expect("rename second island");

        // Owner display_name search matches `Krizyx` even when island was renamed to `Usine Alpha`
        let found = db.list_islands_for_admin(Some("krizyx"), 10).expect("search islands");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].island_id, isl.island_id);
        assert_eq!(found[0].owner_name.as_deref(), Some("Krizyx"));

        // Trade filter isolates player UUID accurately
        db.record_trade_completed("tr-1", "uuid-a", "uuid-b", &[], &[])
            .expect("log trade 1");
        db.record_trade_completed("tr-2", "uuid-c", "uuid-d", &[], &[])
            .expect("log trade 2");

        let only_b = db
            .list_recent_trades_filtered(Some("uuid-b"), 50)
            .expect("filter trades");
        assert_eq!(only_b.len(), 1);
        assert_eq!(only_b[0].player_a_uuid, "uuid-a");
        assert_eq!(only_b[0].player_b_uuid, "uuid-b");

        let all = db.list_recent_trades_filtered(None, 50).expect("all trades");
        assert_eq!(all.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn island_reset_inspect_world_wipe_and_online_restore_roundtrip() {
        let dir = std::env::temp_dir().join(format!("hf-world-db-reset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).expect("open world db");

        let (isl, _) = db
            .ensure_player_island("uuid-founder-1", "FounderOne")
            .expect("create island");
        let snap = crate::island_store::IslandVoxelSnapshot {
            version: 1,
            palette: vec!["baf2:solar_panel".into(), "baf2:storage_silo".into()],
            runs: vec![
                crate::island_store::VoxelRun { dx: 0, y: 65, dz: 0, height: 3, block_idx: 0 },
                crate::island_store::VoxelRun { dx: 1, y: 65, dz: 0, height: 2, block_idx: 1 },
            ],
            block_entities: Vec::new(),
        };
        let blob = crate::island_store::encode_voxel_snapshot_gzip(&snap).unwrap();
        db.save_island_snapshot_atomic(&isl.island_id, Some(&blob), 5, "{}", 4, 2, 1, 7, 1200.0, 3, true)
            .expect("save island snapshot");

        // 1. Inspect decodes real baf2:* block breakdown
        let detail = db
            .inspect_island_for_admin(&isl.island_id)
            .expect("inspect")
            .expect("island detail");
        assert_eq!(detail["core_tier"], 4);
        assert_eq!(detail["telemetry"]["machines_total"], 3);
        assert_eq!(detail["telemetry"]["silos_total"], 2);

        // 2. Snapshot current DB via VACUUM INTO before resetting
        let snap_path = dir.join("pre-reset.sqlite");
        {
            let conn = db.conn.lock().unwrap();
            conn.execute("VACUUM INTO ?1", params![snap_path.to_str().unwrap()])
                .expect("vacuum into");
        }

        // 3. Level 1 single-island reset drops back to T1 while keeping ownership
        let reset_row = db
            .reset_single_island_to_starter(&isl.island_id)
            .expect("reset single island");
        assert_eq!(reset_row.core_tier, 1);
        assert_eq!(reset_row.power, 0.0);
        assert!(!reset_row.has_relevant_data);

        // 4. Level 3/4 full world wipe empties islands & members
        let wiped = db.wipe_world_for_reset().expect("wipe world");
        assert_eq!(wiped["islands_deleted"], 1);
        assert_eq!(db.stats_summary().unwrap().islands_total, 0);

        // 5. Online restore recovers exact pre-reset T4 island & members cleanly
        let restored = db
            .restore_from_sqlite_file(&snap_path)
            .expect("online restore");
        assert_eq!(restored.islands_total, 1);
        assert_eq!(restored.members_total, 1);
        let after = db
            .inspect_island_for_admin(&isl.island_id)
            .expect("inspect after restore")
            .expect("restored island");
        assert_eq!(after["core_tier"], 4);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn player_last_locations_roundtrip_and_cleanup_on_resets_and_merges() {
        let dir = std::env::temp_dir().join(format!(
            "baf2_last_loc_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).expect("open world db");

        let (isl_a, _) = db.ensure_player_island("u-alice", "Alice").unwrap();
        let (isl_b, _) = db.ensure_player_island("u-bob", "Bob").unwrap();
        let loc_a = PlayerLastLocation {
            player_uuid: "u-alice".into(),
            dim_id: "minecraft:overworld".into(),
            pos: [78.4, 71.0, -64.2],
            rot: [135.0, -12.5],
            island_id: Some(isl_a.island_id.clone()),
            rel_xz: Some([78.4, -64.2]),
            wilds_seed: None,
            wilds_biome: None,
            was_staff_mode: false,
            lab_zone: None,
            updated_at: 1_700_000_000,
        };
        let loc_b = PlayerLastLocation {
            player_uuid: "u-bob".into(),
            dim_id: "baf2_engine:wilds_a".into(),
            pos: [312.5, 82.0, -410.5],
            rot: [270.0, 4.0],
            island_id: None,
            rel_xz: None,
            wilds_seed: Some(999),
            wilds_biome: Some(3),
            was_staff_mode: false,
            lab_zone: None,
            updated_at: 1_700_000_005,
        };
        let written = db
            .save_player_last_locations_batch(&[loc_a.clone(), loc_b.clone()])
            .expect("batch save");
        assert_eq!(written, 2);
        assert_eq!(db.load_player_last_location("u-alice").unwrap(), Some(loc_a.clone()));
        assert_eq!(db.load_player_last_location("u-bob").unwrap(), Some(loc_b.clone()));

        // Resetting island A clears Alice's saved island location while keeping Bob's Wilds location intact
        let _ = db
            .reset_single_island_to_starter(&isl_a.island_id)
            .expect("reset A");
        assert_eq!(db.load_player_last_location("u-alice").unwrap(), None);
        assert_eq!(db.load_player_last_location("u-bob").unwrap(), Some(loc_b.clone()));

        // Co-op kick clears kicked member's saved location on that island
        let code = db
            .create_coop_invite(&isl_b.island_id, "u-bob", 2, 3600)
            .unwrap();
        let _ = db.join_coop_by_code(&code, "u-charlie", "Charlie").unwrap();
        db.save_player_last_location(&PlayerLastLocation {
            player_uuid: "u-charlie".into(),
            dim_id: "minecraft:overworld".into(),
            pos: [12.0, 65.0, 12.0],
            rot: [180.0, 0.0],
            island_id: Some(isl_b.island_id.clone()),
            rel_xz: Some([12.0, 12.0]),
            wilds_seed: None,
            wilds_biome: None,
            was_staff_mode: false,
            lab_zone: None,
            updated_at: 1_700_000_010,
        })
        .unwrap();
        let kicked = db
            .kick_coop_member_returning_uuid(&isl_b.island_id, "u-bob", "Charlie")
            .unwrap();
        assert_eq!(kicked.as_deref(), Some("u-charlie"));
        assert_eq!(db.load_player_last_location("u-charlie").unwrap(), None);

        // Full world wipe clears all remaining last locations
        let _ = db.wipe_world_for_reset().unwrap();
        assert_eq!(db.load_player_last_location("u-bob").unwrap(), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lot1_coop_owner_promotion_replace_target_dat_cache_and_batch_checkpoint() {
        let dir = std::env::temp_dir().join(format!(
            "baf2-world-lot1-coop-merge-cache-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).expect("open world db");

        // 1. Co-op island owned by Guest with 2 co-op partners (Bob oldest, Charlie second)
        let (g_isl, _) = db.ensure_player_island("u-guest-coop", "GuestOne").unwrap();
        let code = db
            .create_coop_invite(&g_isl.island_id, "u-guest-coop", 4, 3600)
            .unwrap();
        db.join_coop_by_code(&code, "u-bob-oldest", "Bob").unwrap();
        // Ensure Charlie has a strictly later joined_at or higher uuid tie-breaker
        db.join_coop_by_code(&code, "u-charlie-second", "Charlie")
            .unwrap();

        // Populate member_role_cache before merge
        assert_eq!(
            db.get_member_role(&g_isl.island_id, "u-guest-coop").unwrap(),
            Some(MemberRole::Owner)
        );
        assert_eq!(
            db.get_member_role(&g_isl.island_id, "u-bob-oldest").unwrap(),
            Some(MemberRole::Coop)
        );

        // Give the Guest an existing unclaimed recovery chest AND a saved silo on the shared co-op island
        db.insert_recovery_item("u-guest-coop", "prior_refund", "baf2:steel_bar", 8, None)
            .unwrap();
        let shared_state = serde_json::json!({
            "silos": [[0, 65, 0, { "item_id": "baf2:uranium_pellet", "count": 50 }]]
        })
        .to_string();
        db.save_island_snapshot_atomic(&g_isl.island_id, None, 0, &shared_state, 2, 1, 0, 0, 100.0, 2, true)
            .unwrap();

        // Target already has their own island
        let (t_isl, _) = db.ensure_player_island("u-target-main", "TargetMain").unwrap();

        // Merge Guest -> Target with SurplusToRecovery carrying live inventory
        let carried = vec![RecoveryItem {
            item_id: "baf2:motor".into(),
            count: 5,
        }];
        let out = db
            .merge_guest_into(
                "u-guest-coop",
                "u-target-main",
                "TargetMain",
                GuestMergeStrategy::SurplusToRecovery,
                &carried,
                None,
            )
            .unwrap();
        assert_eq!(out.recovered_items_count, 1);

        // P0-04: Oldest co-op (Bob) MUST be promoted to Owner on both `islands` & `island_members`,
        // and member_role_cache MUST immediately reflect the promotion!
        let reloaded_g_isl = db.find_island_by_id(&g_isl.island_id).unwrap().unwrap();
        assert_eq!(reloaded_g_isl.owner_uuid, "u-bob-oldest");
        assert_eq!(
            db.get_member_role(&g_isl.island_id, "u-bob-oldest").unwrap(),
            Some(MemberRole::Owner)
        );
        assert_eq!(
            db.get_member_role(&g_isl.island_id, "u-guest-coop").unwrap(),
            None
        );

        // Target gets BOTH the carried motor AND the re-targeted prior recovery chest,
        // WITHOUT duplicating Bob's co-op island silo (`baf2:uranium_pellet`)!
        let claimed: Vec<RecoveryItem> = db
            .claim_recovery_chests("u-target-main")
            .unwrap()
            .into_iter()
            .flat_map(|r| r.items)
            .collect();
        assert!(claimed.iter().any(|i| i.item_id == "baf2:motor" && i.count == 5));
        assert!(claimed.iter().any(|i| i.item_id == "baf2:steel_bar" && i.count == 8));
        assert!(!claimed.iter().any(|i| i.item_id == "baf2:uranium_pellet"));

        // 2. ReplaceTarget MUST overwrite existing `<target>.dat` and `player_last_locations` (`P0-03`)
        let g2_uuid = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        let t2_uuid = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let (g2_isl, _) = db.ensure_player_island(g2_uuid, "GuestReplace").unwrap();
        let (t2_isl, _) = db.ensure_player_island(t2_uuid, "TargetReplace").unwrap();
        let pdata_dir = dir.join("baf2_skyblock/players/data");
        std::fs::create_dir_all(&pdata_dir).unwrap();
        std::fs::write(pdata_dir.join(format!("{g2_uuid}.dat")), b"GUEST_INVENTORY_BYTES").unwrap();
        std::fs::write(pdata_dir.join(format!("{t2_uuid}.dat")), b"OLD_TARGET_BYTES").unwrap();
        db.save_player_last_location(&PlayerLastLocation {
            player_uuid: t2_uuid.into(),
            dim_id: "minecraft:overworld".into(),
            pos: [10.0, 65.0, 10.0],
            rot: [0.0, 0.0],
            island_id: Some(t2_isl.island_id.clone()),
            rel_xz: Some([10.0, 10.0]),
            wilds_seed: None,
            wilds_biome: None,
            was_staff_mode: false,
            lab_zone: None,
            updated_at: 100,
        })
        .unwrap();
        db.save_player_last_location(&PlayerLastLocation {
            player_uuid: g2_uuid.into(),
            dim_id: "minecraft:overworld".into(),
            pos: [22.0, 66.0, -5.0],
            rot: [90.0, 5.0],
            island_id: Some(g2_isl.island_id.clone()),
            rel_xz: Some([22.0, -5.0]),
            wilds_seed: None,
            wilds_biome: None,
            was_staff_mode: false,
            lab_zone: None,
            updated_at: 200,
        })
        .unwrap();
        let out2 = db
            .merge_guest_into(
                g2_uuid,
                t2_uuid,
                "TargetReplace",
                GuestMergeStrategy::ReplaceTarget,
                &[],
                Some(&dir),
            )
            .unwrap();
        assert!(out2.playerdata_removed);
        assert!(!pdata_dir.join(format!("{g2_uuid}.dat")).exists());
        assert_eq!(
            std::fs::read(pdata_dir.join(format!("{t2_uuid}.dat"))).unwrap(),
            b"GUEST_INVENTORY_BYTES"
        );
        let t2_loc = db.load_player_last_location(t2_uuid).unwrap().unwrap();
        assert_eq!(t2_loc.island_id.as_deref(), Some(g2_isl.island_id.as_str()));

        // 3. Batch 60s logic checkpoint commits multiple islands in 1 transaction
        let batch_written = db
            .save_island_logic_states_batch(&[
                LogicCheckpointRow {
                    island_id: &t_isl.island_id,
                    state_json: r#"{"batch":"one"}"#,
                    core_tier: 3,
                    starwright_stage: 1,
                    starwright_done: 0,
                    star_forge_deliveries: 2,
                    power: 777.0,
                    expanded_tier: 3,
                    has_relevant_data: true,
                },
                LogicCheckpointRow {
                    island_id: &g2_isl.island_id,
                    state_json: r#"{"batch":"two"}"#,
                    core_tier: 4,
                    starwright_stage: 1,
                    starwright_done: 0,
                    star_forge_deliveries: 5,
                    power: 1234.0,
                    expanded_tier: 4,
                    has_relevant_data: true,
                },
            ])
            .unwrap();
        assert_eq!(batch_written, 2);
        assert_eq!(
            db.load_island_state_blob(&t_isl.island_id).unwrap().as_deref(),
            Some(r#"{"batch":"one"}"#)
        );
        assert_eq!(
            db.find_island_by_id(&g2_isl.island_id).unwrap().unwrap().core_tier,
            4
        );

        // 4. Cache invalidates cleanly on co-op leave / kick / wipe
        assert!(db.leave_coop_island(&g_isl.island_id, "u-charlie-second").unwrap());
        assert_eq!(
            db.get_member_role(&g_isl.island_id, "u-charlie-second").unwrap(),
            None
        );
        let _ = db.wipe_world_for_reset().unwrap();
        assert_eq!(
            db.get_member_role(&g_isl.island_id, "u-bob-oldest").unwrap(),
            None
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn admin_vault_world_overwrite_staff_state_and_reset_marker_clear() {
        let dir = std::env::temp_dir().join(format!(
            "baf2-world-admin-vault-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).expect("open world db");

        let admin_uuid = "11111111-2222-4333-8444-555555555555";
        let (isl, _) = db.ensure_player_island(admin_uuid, "VaultAdmin").unwrap();
        assert_eq!(
            db.find_player_home_island(admin_uuid).unwrap().map(|r| r.island_id),
            Some(isl.island_id.clone())
        );

        // 1. Overwrite island from Admin Vault restores voxels, state, name, quests, Core Tier & power
        let snap = crate::island_store::IslandVoxelSnapshot {
            version: 1,
            palette: vec!["baf2:solar_panel".into()],
            runs: vec![crate::island_store::VoxelRun {
                dx: 2,
                y: 65,
                dz: -2,
                height: 4,
                block_idx: 0,
            }],
            block_entities: Vec::new(),
        };
        let blob = crate::island_store::encode_voxel_snapshot_gzip(&snap).unwrap();
        db.overwrite_island_from_vault(
            &isl.island_id,
            "Bastion Admin",
            false,
            &blob,
            4,
            r#"{"machines":9}"#,
            5,
            3,
            2,
            11,
            4800.0,
            5,
            r#"["q_intro","q_reactor"]"#,
        )
        .expect("overwrite_island_from_vault");

        let reloaded = db.find_island_by_id(&isl.island_id).unwrap().unwrap();
        assert_eq!(reloaded.name, "Bastion Admin");
        assert!(!reloaded.allow_visitors);
        assert_eq!(reloaded.core_tier, 5);
        assert_eq!(reloaded.star_forge_deliveries, 11);
        assert!(reloaded.has_relevant_data);
        assert_eq!(
            db.load_island_state_blob(&isl.island_id).unwrap().as_deref(),
            Some(r#"{"machines":9}"#)
        );
        assert_eq!(
            db.load_island_voxel_blob(&isl.island_id).unwrap().as_deref(),
            Some(blob.as_slice())
        );
        let prog = db.player_progression(admin_uuid).unwrap();
        assert_eq!(prog.completed_quests, vec!["q_intro", "q_reactor"]);

        // 2. Staff saved state peek + slot update preserves survival inventory cleanly while in /staff
        let initial_slots = vec![SavedStaffSlot {
            slot: 0,
            item_id: "baf2:wrench".into(),
            count: 1,
            damage: 0,
        }];
        db.save_staff_state(&SavedStaffState {
            player_uuid: admin_uuid.into(),
            dim_id: "minecraft:overworld".into(),
            pos: [0.0, 66.0, 0.0],
            gamemode: "survival".into(),
            slots: initial_slots,
            saved_at: unix_now(),
        })
        .expect("save_staff_state");
        assert_eq!(
            db.peek_staff_state(admin_uuid).unwrap().unwrap().slots.len(),
            1
        );
        let restored_slots = vec![
            SavedStaffSlot {
                slot: 0,
                item_id: "baf2:wrench".into(),
                count: 1,
                damage: 0,
            },
            SavedStaffSlot {
                slot: 1,
                item_id: "baf2:solar_panel".into(),
                count: 32,
                damage: 0,
            },
        ];
        assert!(db.update_staff_state_slots(admin_uuid, &restored_slots).unwrap());
        let peeked = db.peek_staff_state(admin_uuid).unwrap().unwrap();
        assert_eq!(peeked.slots.len(), 2);
        assert_eq!(peeked.slots[1].item_id, "baf2:solar_panel");

        // 3. World reset clears `admin_vault_restored:*` markers so 1-time post-reset auto-restore re-arms!
        db.set_meta("admin_vault_restored:adm-test123", "1700000000")
            .unwrap();
        assert!(
            db.get_meta("admin_vault_restored:adm-test123")
                .unwrap()
                .is_some()
        );
        let _ = db.wipe_world_for_reset().unwrap();
        assert_eq!(
            db.get_meta("admin_vault_restored:adm-test123").unwrap(),
            None
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_seen_patch_note_id_persists_across_restarts() {
        let dir = std::env::temp_dir().join(format!(
            "baf2_patch_note_seen_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("baf2-world.sqlite");
        {
            let db = WorldDb::open(&db_path).expect("open world db");
            let _ = db.ensure_player_island("u-joss", "Joss").unwrap();
            assert_eq!(db.get_last_seen_patch_note_id("u-joss").unwrap(), "");
            db.set_last_seen_patch_note_id("u-joss", "2026-12-24-journal-centralise-bilingue-et-changelog-web")
                .unwrap();
            assert_eq!(
                db.get_last_seen_patch_note_id("u-joss").unwrap(),
                "2026-12-24-journal-centralise-bilingue-et-changelog-web"
            );
        }
        // Re-open fresh handle (simulating server restart): persisted ID prevents re-spam!
        {
            let db = WorldDb::open(&db_path).expect("reopen world db");
            assert_eq!(
                db.get_last_seen_patch_note_id("u-joss").unwrap(),
                "2026-12-24-journal-centralise-bilingue-et-changelog-web"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gdpr_erase_clears_recovery_chests_anonymizes_reports_and_returns_deleted_islands() {
        let dir = std::env::temp_dir().join(format!(
            "baf2_gdpr_p03_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).expect("open world db");
        let hist = crate::island_history::IslandHistoryDb::open(dir.join("island_history.sqlite"))
            .expect("open history db");

        let (isl, _) = db.ensure_player_island("u-erased", "ErasedUser").unwrap();
        hist.record_rolling_snapshot(&isl.island_id, b"voxel1", "{}", 42, unix_now())
            .unwrap();
        assert_eq!(hist.list_snapshots(&isl.island_id, 5).unwrap().len(), 1);

        db.insert_recovery_item("u-erased", "u-src", "baf2:iron_plate", 5, Some(&isl.island_id))
            .unwrap();
        db.insert_recovery_item("u-other", "u-erased", "baf2:copper_plate", 3, None)
            .unwrap();
        let rep_id = db
            .insert_in_game_report("u-erased", "ErasedUser", Some("u-other"), "Other", "spam", "[\"hi\"]")
            .unwrap();
        let _ = db
            .insert_in_game_report("u-other", "Other", Some("u-erased"), "ErasedUser", "grief", "[\"bad\"]")
            .unwrap();

        let summary = db.erase_player_gdpr("u-erased", Some(&dir)).unwrap();
        let deleted_ids: Vec<String> = summary["deleted_island_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(deleted_ids, vec![isl.island_id.clone()]);
        assert_eq!(hist.delete_islands_history(&deleted_ids).unwrap(), 1);
        assert!(hist.list_snapshots(&isl.island_id, 5).unwrap().is_empty());
        assert_eq!(hist.unique_blob_count(), 0);

        // Both target_player_uuid and source_guest_uuid rows in recovery_chests are erased!
        assert!(db.list_unclaimed_recovery_chests("u-erased").unwrap().is_empty());
        assert!(db.list_unclaimed_recovery_chests("u-other").unwrap().is_empty());

        // in_game_reports anonymized for both reporter and target
        let reports = db.list_in_game_reports_filtered(None, 10).unwrap();
        assert_eq!(reports.len(), 2);
        assert!(reports.iter().all(|r| {
            r["reporter_uuid"].as_str() != Some("u-erased")
                && r["target_uuid"].as_str() != Some("u-erased")
        }));

        // Close report and verify 365-day retention purge
        let _ = db.update_in_game_report(rep_id, "resolved", "mod", Some("done"));
        {
            let conn = db.conn.lock().unwrap();
            let old_ts = unix_now() - 400 * 86_400;
            conn.execute(
                "UPDATE in_game_reports SET resolved_at = ?1, created_at = ?1 WHERE id = ?2",
                params![old_ts, rep_id],
            )
            .unwrap();
        }
        assert_eq!(db.purge_expired_in_game_reports(365).unwrap(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
