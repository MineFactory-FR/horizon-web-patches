//! Unified Staff RBAC, Admin Lab & In-Game Admin Panel protocol types (`ADR-0018`).
//!
//! Security invariant: `HudSync::staff` is strictly `None` for regular players (`Player` role),
//! so non-staff clients NEVER receive staff telemetry, panel metadata, or Admin Lab state.

use serde::{Deserialize, Serialize};

/// Canonical Admin, Keybinds & Client Options SSOT JSON (verified byte-for-byte with
/// `factory-schema/admin_ssot.json` by `ops/test_admin_ssot.py` in `./ops/verify.sh`).
pub const ADMIN_SSOT_JSON: &str = include_str!("admin_ssot.json");

/// Dedicated lazy-loaded runtime dimension reserved strictly for Staff testing & QA (`ADR-0018`).
pub const DIM_ADMIN_LAB: &str = "baf2_engine:admin_lab";

/// Canonical keybind category for public Minefactory shortcuts (`Options > Controls > Key Binds`).
pub const KEY_CATEGORY_MINEFACTORY: &str = "key.categories.baf2_ui";
/// Canonical stealth keybind category for Staff shortcuts (strictly hidden from non-staff players).
pub const KEY_CATEGORY_MINEFACTORY_STAFF: &str = "key.categories.baf2_ui_staff";

/// Contextual 1-click audit reason presets shared between In-Game Console (`V`) and Web `/admin`.
pub const STAFF_QUICK_REASONS_MOD: &[&str] = &[
    "Spam / Flood chat",
    "Comportement irrespectueux / Harcelement",
    "Exploit / Cheat confirme",
    "Aide / Deblocage support",
    "Verification Staff",
];

pub const STAFF_QUICK_REASONS_ISLANDS: &[&str] = &[
    "Enquete bug / duplication",
    "Support joueur / restauration",
    "Maintenance / optimisation tick",
    "Pin de securite pre-intervention",
];

pub const STAFF_QUICK_REASONS_LAB: &[&str] = &[
    "Test QA / equilibrage",
    "Reproduction bug joueur",
    "Session playtest invite",
];

pub fn is_admin_lab_dimension(dim_id: &str) -> bool {
    dim_id == DIM_ADMIN_LAB
}

/// Authoritative Staff role projected from `factory.sqlite` over Velocity HMAC-SHA256 forwarding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaffRole {
    #[default]
    Player,
    Moderator,
    Admin,
}

impl StaffRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Moderator => "moderator",
            Self::Admin => "admin",
        }
    }

    pub const fn permission_level(self) -> u8 {
        match self {
            Self::Player => 0,
            Self::Moderator => 2,
            Self::Admin => 4,
        }
    }

    pub const fn is_staff(self) -> bool {
        !matches!(self, Self::Player)
    }

    pub const fn is_admin(self) -> bool {
        matches!(self, Self::Admin)
    }

    pub fn from_permission_level(perm: u8) -> Self {
        if perm >= 4 {
            Self::Admin
        } else if perm >= 2 {
            Self::Moderator
        } else {
            Self::Player
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "player" | "0" => Some(Self::Player),
            "moderator" | "mod" | "2" => Some(Self::Moderator),
            "admin" | "op" | "4" => Some(Self::Admin),
            _ => None,
        }
    }
}

/// The 5 functional testing zones + Hub inside `baf2_engine:admin_lab` (`ADR-0018` §4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdminLabZone {
    #[default]
    Hub,
    Sandbox,
    BugClone,
    CombatWilds,
    QaShowroom,
    EconomyBench,
}

impl AdminLabZone {
    pub const ALL: &'static [AdminLabZone] = &[
        Self::Hub,
        Self::Sandbox,
        Self::BugClone,
        Self::CombatWilds,
        Self::QaShowroom,
        Self::EconomyBench,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Hub => "hub",
            Self::Sandbox => "sandbox",
            Self::BugClone => "clone",
            Self::CombatWilds => "arena",
            Self::QaShowroom => "showroom",
            Self::EconomyBench => "economy",
        }
    }

    pub const fn label_fr(self) -> &'static str {
        match self {
            Self::Hub => "Hub Lab (0, 64, 0)",
            Self::Sandbox => "Zone 1 · Bac à Sable",
            Self::BugClone => "Zone 2 · Clones Bugs",
            Self::CombatWilds => "Zone 3 · Arène Wilds",
            Self::QaShowroom => "Zone 4 · Showroom QA",
            Self::EconomyBench => "Zone 5 · Banc Économie",
        }
    }

    pub const fn spawn_pos(self) -> [f64; 3] {
        match self {
            Self::Hub => [0.5, 65.0, 0.5],
            Self::Sandbox => [0.5, 65.0, 256.5],
            Self::BugClone => [0.5, 65.0, -256.5],
            Self::CombatWilds => [256.5, 65.0, 0.5],
            Self::QaShowroom => [-256.5, 65.0, -21.0],
            Self::EconomyBench => [-256.5, 65.0, -256.5],
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hub" | "0" => Some(Self::Hub),
            "sandbox" | "zone1" | "1" => Some(Self::Sandbox),
            "clone" | "clones" | "bug" | "zone2" | "2" => Some(Self::BugClone),
            "arena" | "combat" | "wilds" | "zone3" | "3" => Some(Self::CombatWilds),
            "showroom" | "qa" | "zone4" | "4" => Some(Self::QaShowroom),
            "economy" | "eco" | "zone5" | "5" => Some(Self::EconomyBench),
            _ => None,
        }
    }
}

/// Bitmask flags for optional 3D Staff debug overlays (`baf2-ui/src/admin_debug.rs`).
pub const DEBUG_OVERLAY_CELL_BOUNDS: u8 = 1 << 0;
pub const DEBUG_OVERLAY_WILDS_PVP: u8 = 1 << 1;
pub const DEBUG_OVERLAY_CULL_RANGES: u8 = 1 << 2;

/// Compact live summary of an online player for the In-Game Admin Console V2 roster.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffPlayerEntry {
    pub name: String,
    pub uuid: String,
    pub role: StaffRole,
    pub map: String,
    pub island_id: String,
    pub frozen: bool,
    pub muted: bool,
    pub staff_mode: bool,
    pub vanished: bool,
    pub in_admin_lab: bool,
}

/// Resolvable in-game `/report` entry mirrored directly into the In-Game Console V2 & Web `/admin`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffReportEntry {
    pub id: i64,
    pub reporter_name: String,
    pub target_name: String,
    #[serde(default)]
    pub target_uuid: Option<String>,
    pub reason: String,
    pub status: String,
    #[serde(default)]
    pub claimed_by: Option<String>,
    #[serde(default)]
    pub resolution_note: Option<String>,
    pub created_at: i64,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// Single occupied inventory slot returned by structured visual InvSee (`9x4` grid + armor/offhand).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffInvSlot {
    pub slot: u32,
    pub item_id: String,
    pub count: u32,
}

/// Structured read-only inventory snapshot of an inspected player for the In-Game Console V2.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffInvSeeSnapshot {
    pub target_name: String,
    pub target_uuid: String,
    #[serde(default)]
    pub slots: Vec<StaffInvSlot>,
}

/// Summary row for the Islands & Snapshots browser inside the In-Game Console V2.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StaffIslandEntry {
    pub island_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon_item: String,
    #[serde(default)]
    pub tagline: String,
    pub owner_name: String,
    pub core_tier: u32,
    pub power: f64,
    #[serde(default)]
    pub tick_ms: Option<f32>,
    #[serde(default)]
    pub access_mode: crate::IslandAccessMode,
    #[serde(default)]
    pub member_count: u8,
    pub quarantined: bool,
    pub loaded: bool,
    #[serde(default)]
    pub inspecting: bool,
}

/// Complete detail view payload for a single opened island inside `(V) → Îles` (`ADR-0021`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StaffIslandDetail {
    pub island_id: String,
    pub name: String,
    #[serde(default)]
    pub icon_item: String,
    #[serde(default)]
    pub tagline: String,
    pub owner_uuid: String,
    pub owner_name: String,
    #[serde(default)]
    pub access_mode: crate::IslandAccessMode,
    pub core_tier: u32,
    pub island_size: u32,
    pub power: f64,
    pub power_cap: f64,
    pub machines: u32,
    pub belts: u32,
    pub star_forge_deliveries: u32,
    pub loaded: bool,
    pub inspecting: bool,
    pub quarantined: bool,
    #[serde(default)]
    pub quarantine_reason: Option<String>,
    #[serde(default)]
    pub slot_xz: Option<[i32; 2]>,
    #[serde(default)]
    pub tick_ms: Option<f32>,
    pub last_active_at: i64,
    #[serde(default)]
    pub members: Vec<crate::IslandMemberView>,
}

/// Snapshot metadata entry for an island selected inside the In-Game Console V2.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffSnapshotEntry {
    pub id: i64,
    pub pin_kind: Option<String>,
    pub note: String,
    pub block_count: u32,
    pub created_at: i64,
}

/// Active Bug Clone slot state (slots `0..8`) inside `baf2_engine:admin_lab`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffLabSlotEntry {
    pub slot_index: usize,
    pub source_island_id: String,
    pub cloned_by: String,
    pub block_count: u32,
    pub expires_in_secs: u64,
}

/// Active invited non-staff guest inside `baf2_engine:admin_lab`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffLabGuestEntry {
    pub name: String,
    pub uuid: String,
    pub expires_in_secs: u64,
}

/// Compact live summary of an Admin's out-of-DB anti-reset vault (`/data/admin-vault`)
/// displayed in the in-game `Moi` tab (`ModalKind::AdminPanel`). Strictly `None` for non-Admins!
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffVaultSummary {
    pub can_save: bool,
    pub has_saved_profile: bool,
    #[serde(default)]
    pub preset_id: Option<String>,
    pub save_username: bool,
    pub save_skin: bool,
    pub save_settings: bool,
    pub save_passkeys: bool,
    pub save_island: bool,
    pub save_inventory: bool,
    #[serde(default)]
    pub saved_custom_skins_count: u16,
    #[serde(default)]
    pub saved_passkeys_count: u16,
    #[serde(default)]
    pub saved_island_tier: Option<u32>,
    #[serde(default)]
    pub saved_island_blocks: Option<u32>,
    #[serde(default)]
    pub saved_inventory_slots: u16,
    #[serde(default)]
    pub anchors_count: u16,
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// Compact live summary for Staff HUD pill, F3 debug entries, and `ModalKind::AdminPanel`.
/// Strictly `None` inside `HudSync` for non-staff players!
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StaffHudState {
    pub role: StaffRole,
    pub staff_mode: bool,
    pub vanished: bool,
    pub flying: bool,
    pub god_mode: bool,
    pub speed_tier: u8,
    pub edit_override_secs: u16,
    pub in_admin_lab: bool,
    pub lab_zone: Option<AdminLabZone>,
    pub lab_open: bool,
    pub lab_sim_paused: bool,
    pub server_tps: f32,
    pub tick_ms_avg: f32,
    pub island_tick_ms: f32,
    pub online_players: u16,
    pub active_islands: u16,
    pub open_reports: u16,
    pub quarantined_islands: u16,
    pub slowmode_secs: u16,
    pub trade_enabled: bool,
    pub debug_overlay_mask: u8,
    #[serde(default)]
    pub recent_players: Vec<String>,
    #[serde(default)]
    pub top_islands: Vec<(String, f32)>,
    #[serde(default)]
    pub recovery_claim_enabled: bool,
    #[serde(default)]
    pub wilds_regen_secs: u64,
    #[serde(default)]
    pub weather_mode: u8,
    #[serde(default)]
    pub current_island_id: Option<String>,
    #[serde(default)]
    pub online_roster: Vec<StaffPlayerEntry>,
    #[serde(default)]
    pub reports_inbox: Vec<StaffReportEntry>,
    #[serde(default)]
    pub invsee: Option<StaffInvSeeSnapshot>,
    #[serde(default)]
    pub islands_list: Vec<StaffIslandEntry>,
    #[serde(default)]
    pub selected_island_id: Option<String>,
    #[serde(default)]
    pub selected_island_detail: Option<StaffIslandDetail>,
    #[serde(default)]
    pub selected_island_snapshots: Vec<StaffSnapshotEntry>,
    #[serde(default)]
    pub lab_slots: Vec<StaffLabSlotEntry>,
    #[serde(default)]
    pub lab_guests: Vec<StaffLabGuestEntry>,
    #[serde(default)]
    pub admin_vault: Option<StaffVaultSummary>,
}

/// Prominent temporary server/reset alert banner rendered top-center on the HUD.
/// When `urgent` is true, renders in high-visibility pulsing red (e.g. imminent reset/revert
/// countdown); when `urgent` is false, renders in warm amber/crimson (e.g. post-reset notice for
/// players who were offline during a reset).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertBannerHud {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub urgent: bool,
    #[serde(default)]
    pub countdown_secs: Option<u32>,
}

/// Client -> Server Staff & Admin Lab UI actions sent via `UiAction::Admin(...)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AdminUiAction {
    OpenPanel,
    ToggleStaffMode,
    ToggleFly,
    ToggleGod,
    ToggleVanish,
    SetSpeed(u8),
    ToggleEditOverride { reason: String },
    UnstuckPlayer(String),
    VisitPlayer(String),
    SummonPlayer(String),
    FreezePlayer {
        target: String,
        freeze: bool,
        reason: String,
    },
    InspectInventory(String),
    CloseInvSee,
    /// Relays a persistent in-game sanction (`warn`, `kick`, `mute`, or Admin `tempban <= 7j`)
    /// to `factory-gateway` asynchronously and enforces immediate live effect in-game.
    ApplyInGameSanction {
        target: String,
        kind: String,
        duration_secs: Option<u64>,
        reason: String,
    },
    /// Claims, resolves, or dismisses an in-game `/report` entry in `baf2-world.sqlite`.
    UpdateInGameReport {
        report_id: i64,
        status: String,
        note: String,
    },
    SendStaffChat(String),
    EnterAdminLab(AdminLabZone),
    LeaveAdminLab,
    ApplyLabPreset(String),
    GrantLabKit(String),
    LabCloneIsland { island_id: String },
    LabSpawnItem { item_id: String, count: u32 },
    LabClearInventory,
    LabClearEntities,
    LabResetCloneSlot(usize),
    LabTeleportCloneSlot(usize),
    LabInviteGuest(String),
    LabEvictGuest(String),
    LabClose,
    LabArenaAction(String),
    LabShowroomAction(String),
    LabEcoBenchAction(String),
    LabSimControl(String),
    SetLocalTime(i64),
    SetWeather(u8),
    ToggleDebugMask(u8),
    TriggerWildsReset,
    ToggleTradeEnabled,
    ToggleRecoveryClaimEnabled,
    CycleSlowmode,
    BroadcastMaintenance { message: String, urgent: bool },
    ClearAlertBanner,
    /// Pins a manual snapshot of the island currently under the Admin's feet (`pin_manual`).
    PinCurrentIslandSnapshot { reason: String },
    /// Auto-pins `pin_pre_reset`, alerts island members in red HUD, and resets the current island to T1 starter.
    ResetCurrentIslandWithBackup { reason: String },
    RequestIslandSnapshots(String),
    /// Teleports an Admin directly to `island_id`, transparently loading offline islands into
    /// read-only paused `SlotLifecycle::StaffInspection` mode (`ADR-0021`).
    IslandTeleportById { island_id: String },
    IslandSnapshotById { island_id: String, reason: String },
    IslandRollbackById {
        island_id: String,
        snapshot_id: i64,
        reason: String,
    },
    IslandQuarantineById {
        island_id: String,
        quarantine: bool,
        reason: String,
    },
    IslandUnloadById { island_id: String, reason: String },
    IslandResetById { island_id: String, reason: String },
    IslandSetCoreTier {
        island_id: String,
        tier: u32,
        reason: String,
    },
    IslandGrantQuest {
        island_id: String,
        quest_id: String,
        reason: String,
    },
    IslandUnlockAchievement {
        target: String,
        achievement_id: String,
        reason: String,
    },
    GrantRecoveryItem {
        target: String,
        item_id: String,
        count: u32,
        reason: String,
    },
    /// Saves the calling Admin's selected anti-reset vault categories (pseudo, full skin library,
    /// client settings, WebAuthn passkeys, own island voxels+state, survival inventory) to `/data/admin-vault`.
    SaveAdminVault {
        save_username: bool,
        save_skin: bool,
        save_settings: bool,
        save_passkeys: bool,
        save_island: bool,
        save_inventory: bool,
    },
    /// Manually restores the calling Admin's saved island and/or survival inventory from `/data/admin-vault`
    /// (pins `pin_pre_rollback` automatically before touching the island).
    RestoreAdminVaultWorld {
        restore_island: bool,
        restore_inventory: bool,
    },
    /// Deletes the calling Admin's own anti-reset vault profile from `/data/admin-vault`.
    DeleteAdminVault,
    /// Requests a live refresh of the calling Admin's vault summary from `factory-gateway`.
    RefreshAdminVault,
    /// 1-click quick teleport to the Staff member's own island (`/home`) from the `Moi` tab.
    QuickTeleportHome,
    /// 1-click quick teleport to the central Hub (`/hub`) from the `Moi` tab.
    QuickTeleportHub,
}
