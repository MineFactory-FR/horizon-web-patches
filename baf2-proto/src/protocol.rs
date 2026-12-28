//! Bidirectional `baf2_sync:v2` snapshots (`HudSync`, `BlockSnapshot`) and `UiAction`.

use serde::{Deserialize, Serialize};
use crate::*;

/// Row inside `Island power` (`island-power-overview.png`) or `Water / Cryo Network` detail modal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerBreakdownRow {
    pub icon_item: String,
    pub title: String,
    pub subtitle: String,
    pub value_text: String,
    /// `0=muted/idle, 1=positive/green, 2=negative/orange, 3=storage/gold`
    pub tone: u8,
}

/// Complete `Island power` breakdown modal (`Charge Vault`, `Charging Pad`, `Solar Panel`, `Details`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IslandPowerSnapshot {
    pub stored: u64,
    pub cap: u64,
    pub net_per_s: i32,
    pub status_text: String,
    pub making_total: u32,
    pub storage_total: u64,
    pub using_total: u32,
    pub making: Vec<PowerBreakdownRow>,
    pub storage: Vec<PowerBreakdownRow>,
    pub using: Vec<PowerBreakdownRow>,
}

/// Complete `Water` / `Cryo` Network breakdown modal (`Details` button, `Fluid Tank`, `Fluid Pipe`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WaterNetDetailSnapshot {
    pub pos: [i32; 3],
    /// `0=empty, 1=water, 2=cryo`
    pub fluid_kind: u8,
    pub stored: u32,
    pub cap: u32,
    pub net_per_s: i32,
    pub status_text: String,
    pub making_total: u32,
    pub storage_total: u32,
    pub using_total: u32,
    pub making: Vec<PowerBreakdownRow>,
    pub storage: Vec<PowerBreakdownRow>,
    pub using: Vec<PowerBreakdownRow>,
}

/// 3D GPU world overlay payload consumed by `Hooks::render_level_stage` (`WorldDrawContext`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorldOverlaySync {
    #[serde(default)]
    pub quest_waypoint: Option<QuestWaypoint3D>,
    #[serde(default)]
    pub guide_ghosts: Vec<GuideGhost3D>,
    /// `(from, to, argb)` for Particle Collider lasers & Comet sky beams.
    #[serde(default)]
    pub beams: Vec<([f64; 3], [f64; 3], u32)>,
    /// `(pos, argb)` for Ore Lens 3D vein outlines.
    #[serde(default)]
    pub ore_highlights: Vec<([i32; 3], u32)>,
}

/// Battery multiblock snapshot (`2x2x2`..`12x12x12` of `baf2:battery_cell`) — Plan + Running modes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatterySnapshot {
    pub origin_pos: [i32; 3],
    pub dims: [u32; 3],
    pub formed: bool,
    pub capacity: u64,
    pub stored: u64,
    pub made_per_s: u32,
    pub used_per_s: u32,
    pub net_per_s: i32,
    /// `"charging" | "draining" | "full" | "steady" | "unformed"`
    pub state: String,
    #[serde(default)]
    pub plan_mode: bool,
    #[serde(default)]
    pub plan_dims: [u32; 3],
    #[serde(default)]
    pub guide_on: bool,
    #[serde(default)]
    pub preview_cap: u64,
    #[serde(default)]
    pub cells_need: u32,
    #[serde(default)]
    pub cells_have: u32,
    #[serde(default)]
    pub blocks_left: u32,
    #[serde(default)]
    pub wrong_count: u32,
}

/// Particle Collider + 4-Laser focus multiblock snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ColliderSnapshot {
    pub pos: [i32; 3],
    pub focus: u32,
    pub focus_need: u32,
    pub focus_per_s: u32,
    pub lasers_firing: u8,
    /// N, E, S, W slot states: 0=empty, 1=ready/aimed-wrong, 2=firing, 3=blocked, 4=aimed-wrong
    pub laser_slots: [u8; 4],
    /// Exact distance in blocks (1..=3) along N, E, S, W for each detected Laser (0 if none).
    #[serde(default)]
    pub laser_dists: [u8; 4],
    /// Count of properly aimed unobstructed Lasers (0..=4), even when idle/waiting/on hold.
    #[serde(default)]
    pub lasers_ready: u8,
    pub star_alloy: u32,
    pub glow_dust: u32,
    pub nova_out: u32,
    pub hold: bool,
    pub state: String,
    pub power_draw: u32,
}

/// Water / Cryo fluid network snapshot (`Baf2WaterPanel`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WaterNetSnapshot {
    pub pos: [i32; 3],
    /// `0=empty, 1=water, 2=cryo`
    pub fluid_kind: u8,
    pub stored: u32,
    pub cap: u32,
    pub made_per_s: u32,
    pub used_per_s: u32,
    pub net_per_s: i32,
    pub makers: u32,
    pub users: u32,
    pub tanks: u32,
    pub pipes: u32,
    pub status: String,
}

/// Item row inside the island-wide Wireless / Pocket Terminal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TerminalEntry {
    pub item_id: String,
    pub label: String,
    pub count: u32,
    /// 0=other, 1=ores, 2=bars, 3=parts, 4=farm, 5=nuclear
    pub category: u8,
}

/// Island-wide Wireless / Pocket Terminal snapshot (`Baf2TerminalPanel`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TerminalSnapshot {
    pub is_pocket: bool,
    pub silo_count: u32,
    pub entries: Vec<TerminalEntry>,
}

/// Result of the last simulated step. A partially completed recipe can be stalled.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineActivity {
    #[default]
    Idle,
    Running,
    NoPower,
    NoInput,
    OutputFull,
    Paused,
    Danger,
    Low,
    Mid,
    High,
    Full,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<MachineActivity>,
    pub pos: [i32; 3],
    pub block_id: String,
    pub display_name: String,
    pub category: BlockCategory,
    pub facing: String,
    pub electrified: bool,
    pub water_connected: bool,
    pub progress: u32,
    pub max_progress: u32,
    pub burn_ticks: u32,
    pub power_rate: i32,
    pub input_item: Option<String>,
    pub input_count: u32,
    pub fuel_item: Option<String>,
    pub fuel_count: u32,
    pub output_item: Option<String>,
    pub output_count: u32,
    pub silo_item: Option<String>,
    pub silo_count: u32,
    pub silo_cap: u32,
    pub silo_locked: bool,
    pub filter_item: Option<String>,
    pub assembler_target: Option<String>,
    pub splitter_mode: u8,
    pub reactor_port_mode: u8,
    pub reactor_temp: u32,
    pub reactor_valid: bool,
    pub reactor_mw: i32,
    pub reactor_coolant: u32,
    pub deposit_yield: Option<String>,
    pub hint: String,
    /// `0 = empty, 1 = water, 2 = cryo`.
    #[serde(default)]
    pub fluid_kind: u8,
    #[serde(default)]
    pub fluid_stored: u32,
    #[serde(default)]
    pub fluid_cap: u32,
    #[serde(default)]
    pub fluid_rate: u32,
    /// `0=none, 1=Power Coupler (2x, 8W/s), 2=Advanced Coupler (4x, 32W/s), 3=Nova Coupler (8x, 128W/s)`.
    #[serde(default)]
    pub coupler_level: u8,
    #[serde(default)]
    pub couplable: bool,
    #[serde(default)]
    pub mob_cage_type: Option<String>,
    #[serde(default)]
    pub mob_void_mask: u32,
    #[serde(default)]
    pub synth_plant: Option<String>,
    #[serde(default)]
    pub stalled_reason: Option<String>,
    #[serde(default)]
    pub field_planted: u32,
    #[serde(default)]
    pub field_ripe: u32,
    #[serde(default)]
    pub water_in_stored: u32,
    #[serde(default)]
    pub water_in_cap: u32,
    #[serde(default)]
    pub cryo_out_stored: u32,
    #[serde(default)]
    pub cryo_out_cap: u32,
    #[serde(default)]
    pub water_rate_net: i32,
    #[serde(default)]
    pub cryo_rate_net: i32,
    /// Bitmask of occupied container slots (`bit i = 1` if slot `i` holds a real item stack).
    #[serde(default)]
    pub slot_occupied_mask: u16,
    /// What the machine makes of `input_item`, and how many at a time.
    #[serde(default)]
    pub product: Option<(String, u32)>,
}

/// Visual rank badge & rail accent for a living mob under the player's crosshair.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobWailaRank {
    #[default]
    Passive,
    Hostile,
    Elite,
    Boss,
}

/// Sober, name-free WAILA snapshot for a living mob under the crosshair.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MobWailaSnapshot {
    pub health: u32,
    pub max_health: u32,
    #[serde(default)]
    pub rank: MobWailaRank,
    /// True when the mob already renders a native top-center BossBar (Wilds Boss):
    /// client shifts cleanly underneath and previews loot icons without duplicating HP.
    #[serde(default)]
    pub has_boss_bar: bool,
    /// Up to 3 iconic item IDs previewing the mob's key drops.
    #[serde(default)]
    pub loot_items: Vec<String>,
}

/// Latest growth that moved blocks. Coordinates are relative to the island
/// anchor in saves and projected into current world coordinates in HudSync.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreMoves {
    pub tier: u32,
    pub blocks: Vec<CoreMove>,
    pub links: Vec<CoreLink>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreMove {
    pub id: String,
    pub from: [i32; 3],
    pub to: [i32; 3],
}

/// Endpoints *after* movement. Item links point from output to input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreLink {
    pub from: [i32; 3],
    pub to: [i32; 3],
    pub fluid: bool,
    /// Live evaluation computed when opening the Homestead Core modal (not persisted on disk).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repaired: bool,
}

/// Authoritative server -> client HUD + WAILA + Open Panel snapshot (`baf2:sync`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HudSync {
    pub core_tier: u32,
    #[serde(default = "default_tier_one")]
    pub effective_tier: u32,
    #[serde(default)]
    pub is_sandbox_island: bool,
    pub core_tier_name: String,
    pub core_reqs: Vec<CoreReqProgress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_moves: Option<CoreMoves>,
    /// The mission the Core also waits for before its next tier. Empty when it waits for none.
    #[serde(default)]
    pub core_mission: String,
    /// French title of `core_mission` when available (`D-BETA-08`).
    #[serde(default)]
    pub core_mission_fr: String,
    pub starwright_stage: u32,
    pub starwright_order: String,
    pub starwright_done: u32,
    pub starwright_needed: u32,
    pub island_power: f64,
    pub island_power_cap: f64,
    pub island_power_net: f64,
    pub active_island: u8,
    pub island_count: u8,
    pub islands: Vec<IslandSummary>,
    pub machine_count: u32,
    pub machine_cap: u32,
    pub belt_count: u32,
    pub belt_cap: u32,
    pub sky_charges: u32,
    pub sky_max: u32,
    pub active_quest: String,
    #[serde(default)]
    pub quests: Vec<QuestProgress>,
    #[serde(default)]
    pub main_quests_done: u32,
    #[serde(default)]
    pub main_quests_total: u32,
    #[serde(default)]
    pub side_quests_done: u32,
    #[serde(default)]
    pub side_quests_total: u32,
    pub waila: Option<BlockSnapshot>,
    pub open_block: Option<BlockSnapshot>,
    pub status_toast: Option<String>,
    #[serde(default)]
    pub inventory_counts: std::collections::BTreeMap<String, u32>,
    #[serde(default = "default_island_size")]
    pub island_size: u32,
    #[serde(default)]
    pub next_island_size: u32,
    #[serde(default)]
    pub next_tier_rewards: Vec<String>,
    /// Exact `(item_id, count)` rewards granted upon reaching the next Core tier (`D-BETA-08`).
    #[serde(default)]
    pub next_tier_reward_items: Vec<(String, u32)>,
    #[serde(default)]
    pub open_reactor: Option<ReactorSnapshot>,
    #[serde(default)]
    pub reactor_tutorial: Option<ReactorTutorialHud>,
    #[serde(default)]
    pub storage_count: u32,
    #[serde(default)]
    pub storage_cap: u32,
    #[serde(default)]
    pub core_charge: Option<CoreChargeSnapshot>,
    #[serde(default)]
    pub open_battery: Option<BatterySnapshot>,
    #[serde(default)]
    pub open_collider: Option<ColliderSnapshot>,
    #[serde(default)]
    pub open_water: Option<WaterNetSnapshot>,
    #[serde(default)]
    pub open_terminal: Option<TerminalSnapshot>,
    #[serde(default)]
    pub barrier_cur: u32,
    #[serde(default)]
    pub barrier_max: u32,
    #[serde(default)]
    pub gear_perk_text: String,
    #[serde(default)]
    pub forge_rank: u32,
    /// Pure `ModScreen` modal sync (`v5.0.0`): server bumps `open_modal_seq` to open a clean modal.
    #[serde(default)]
    pub open_modal: ModalKind,
    #[serde(default)]
    pub open_modal_seq: u32,
    #[serde(default)]
    pub open_bench_id: String,
    #[serde(default)]
    pub island_power_detail: Option<IslandPowerSnapshot>,
    #[serde(default)]
    pub water_detail: Option<WaterNetDetailSnapshot>,
    #[serde(default)]
    pub active_main_card: Option<ActiveQuestCard>,
    #[serde(default)]
    pub active_side_card: Option<ActiveQuestCard>,
    /// The quest that just completed, kept a few seconds (`QuestBanner::seq` says which).
    #[serde(default)]
    pub quest_banner: Option<QuestBanner>,
    #[serde(default)]
    pub quest_highlight_items: Vec<String>,
    #[serde(default = "default_true")]
    pub quest_guide_enabled: bool,
    #[serde(default)]
    pub world_overlay: WorldOverlaySync,
    #[serde(default)]
    pub forge_order_num: u32,
    #[serde(default)]
    pub forge_is_matter: bool,
    #[serde(default)]
    pub forge_reward_hint: String,
    #[serde(default)]
    pub forge_chips: Vec<QuestChip>,
    /// Current authoritative map tag (`"islands" | "hub" | "wilds" | "transit"`).
    #[serde(default)]
    pub current_map: String,
    /// Authoritative Wilds biome HUD & transition banner (`ADR-0010`).
    #[serde(default)]
    pub wilds_hud: Option<WildsHudSnapshot>,
    /// Immersive 3h Wilds reset scene overlay (`baf2_engine:wilds_transit`).
    #[serde(default)]
    pub wilds_transit: Option<WildsTransitSnapshot>,
    /// Active extraction channel bar (e.g. 3s PvP ON `/home` channel).
    #[serde(default)]
    pub channel_bar: Option<ChannelBarSnapshot>,
    /// Server-recommended dynamic render distance for the player's current map (`6`/`8`/`12`/`4`).
    #[serde(default)]
    pub dynamic_view_distance: u8,
    /// Monotonic counter bumped whenever an abyssal void-fall sky-drop lands in `The Wilds` (`ADR-0012`).
    #[serde(default)]
    pub skyfall_reveal_seq: u32,
    /// Target Wilds surface Y for the smooth reverse `black -> blue sky` reveal (`ADR-0012`).
    #[serde(default)]
    pub skyfall_surface_y: f32,
    /// Active PvP combat-tag remaining seconds (`0` = out of combat; `1..=15` = teleports blocked).
    #[serde(default)]
    pub pvp_combat_secs: u8,
    /// Latest unlocked modded BAF2 achievement toast (`ADR-0012`).
    #[serde(default)]
    pub achievement_toast: Option<AchievementToast>,
    /// Canonical IDs of all modded BAF2 achievements unlocked by this player (`ADR-0012`).
    #[serde(default)]
    pub unlocked_achievements: Vec<String>,
    /// The patch notes of the server's build, strictly newest first: sent once when the server
    /// opens the journal (`/patchnotes`) or answers `UiAction::RequestPatchNotes`, empty otherwise.
    #[serde(default)]
    pub patch_notes: Vec<PatchNoteEntry>,
    /// Authoritative manifest epoch (`<latest_published_at>#<hash>`) accompanying `patch_notes`.
    #[serde(default)]
    pub patch_notes_epoch: String,
    /// Staff HUD pill, F3 debug telemetry & Admin Panel live state (`ADR-0018`).
    /// Strictly `None` for non-staff players.
    #[serde(default)]
    pub staff: Option<StaffHudState>,
    /// Live target player snapshot populated only while `open_modal == ModalKind::PlayerProfile`.
    #[serde(default)]
    pub open_profile: Option<PlayerProfileSnapshot>,
    /// Prominent temporary server/reset alert banner (red pulsing when urgent, optional countdown).
    #[serde(default)]
    pub alert_banner: Option<AlertBannerHud>,
    /// Authoritative client-side edit permission hint for zero-flicker anti-grief prediction.
    #[serde(default)]
    pub edit_permission: Option<EditPermissionHint>,
    /// True when the connected player is using a temporary Guest session (`D-BETA-08` subtle save nudge).
    #[serde(default)]
    pub is_guest: bool,
    /// Authoritative active island ID for the connected player (`ADR-0021`).
    #[serde(default)]
    pub active_island_id: String,
    /// Authoritative custom display name of the player's active island (`ADR-0021`).
    #[serde(default)]
    pub active_island_name: String,
    /// Number of actionable pending `/visit` and `/tpa` requests waiting for this player (`ADR-0021`).
    #[serde(default)]
    pub pending_social_requests: u8,
    /// Number of unclaimed recovery chests waiting for this player (`ADR-0021`).
    #[serde(default)]
    pub unclaimed_recovery_batches: u16,
    /// Rich on-demand payload for the revamped `(B)` console (`None` during normal 2 Hz ticks).
    #[serde(default)]
    pub island_hub: Option<IslandHubSnapshot>,
    /// Sober, name-free WAILA snapshot for the living mob currently under the crosshair.
    #[serde(default)]
    pub waila_mob: Option<MobWailaSnapshot>,
    /// Peak temperature (`°C`) of any running overheating Nuclear Reactor on the player's home
    /// island (`0` when all reactors are safe or offline) for global exception-driven HUD alerts.
    #[serde(default)]
    pub reactor_overheat_temp: u16,
}

/// Authoritative server -> client edit permission hint so the client never flashes ghost
/// placed/broken blocks or disappears held items in protected anti-grief zones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum EditPermissionHint {
    /// Unrestricted editing in current dimension (e.g. Admin Lab for staff, or active Admin Edit Override).
    Unrestricted,
    /// Strictly read-only zone (Hub, Wilds Transit, Wilds, visited island, quarantined island, `/staff` mode).
    ReadOnly { reason: String },
    /// Editable only within this inclusive world-coordinate box (player's active island cell).
    EditableBox {
        min_x: i32,
        max_x: i32,
        min_y: i32,
        max_y: i32,
        min_z: i32,
        max_z: i32,
    },
}

impl EditPermissionHint {
    /// Returns `None` if `pos` is editable according to this hint, or `Some(reason)` if protected.
    pub fn refusal_at(&self, pos: [i32; 3]) -> Option<&str> {
        match self {
            Self::Unrestricted => None,
            Self::ReadOnly { reason } => Some(reason.as_str()),
            Self::EditableBox {
                min_x,
                max_x,
                min_y,
                max_y,
                min_z,
                max_z,
            } => {
                if pos[0] < *min_x || pos[0] > *max_x || pos[2] < *min_z || pos[2] > *max_z {
                    Some("Limite de votre île atteinte (anti-grief)")
                } else if pos[1] < *min_y || pos[1] > *max_y {
                    Some("Hors limites verticales constructibles de l'île (Y 36–255)")
                } else {
                    None
                }
            }
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_tier_one() -> u32 {
    1
}

fn default_island_size() -> u32 {
    23
}

/// Authoritative target player snapshot shown inside the 100% native Horizon
/// `ModalKind::PlayerProfile` modal (Social info + RBAC-gated Staff/Admin controls).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerProfileSnapshot {
    pub name: String,
    pub uuid: String,
    pub online: bool,
    pub is_self: bool,
    pub role: StaffRole,
    pub name_color_hex: Option<String>,
    pub map_label: String,
    pub island_id: String,
    pub island_name: String,
    pub island_tier: u32,
    pub island_public: bool,
    pub same_coop: bool,
    pub viewer_is_island_owner: bool,
    pub target_is_my_coop_member: bool,
    pub is_ignored: bool,
    pub is_frozen: bool,
    pub is_muted: bool,
    pub is_vanished: bool,
    pub is_eco_frozen: bool,
    pub pvp_combat_secs: u8,
    pub achievements_count: u32,
}

/// Authoritative client -> server UI action (`baf2:sync`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiAction {
    HoverPos {
        pos: Option<[i32; 3]>,
    },
    HoverEntity {
        entity_id: Option<u32>,
    },
    InteractBlock {
        pos: [i32; 3],
    },
    BenchCraft {
        pos: [i32; 3],
        bench_id: String,
        recipe_id: String,
        times: u32,
    },
    RotateBlock {
        pos: [i32; 3],
    },
    CoreDeliverAll {
        pos: [i32; 3],
    },
    /// Hands the Core one of the items it asks for, at most `amount` of it.
    CoreDeliver {
        pos: [i32; 3],
        item_id: String,
        amount: u32,
    },
    CoreFeedDuskMoss {
        pos: [i32; 3],
    },
    /// Clears the persisted Homestead Core relocation & broken-links report once reviewed/repaired.
    CoreDismissMoves {
        pos: [i32; 3],
    },
    StarForgeDeliver {
        pos: [i32; 3],
    },
    SiloDeposit {
        pos: [i32; 3],
        all: bool,
    },
    SiloWithdraw {
        pos: [i32; 3],
        amount: u32,
    },
    SiloToggleLock {
        pos: [i32; 3],
    },
    SetAssemblerTarget {
        pos: [i32; 3],
        target_id: String,
    },
    SetSortingFilter {
        pos: [i32; 3],
        item_id: Option<String>,
    },
    CycleSplitterMode {
        pos: [i32; 3],
    },
    CycleReactorPortMode {
        pos: [i32; 3],
    },
    RechargeSkyPack {
        pos: [i32; 3],
    },
    TeleportWilds {
        biome: u8,
    },
    TeleportHome,
    TeleportHub,
    SwitchIsland {
        index: u8,
    },
    CreateIsland,
    QuickTakeOutput {
        pos: [i32; 3],
    },
    QuickInsertHand {
        pos: [i32; 3],
        fuel: bool,
    },
    GiveSandboxKit {
        kit_index: u8,
    },
    ReactorTogglePower {
        pos: [i32; 3],
    },
    ReactorScram {
        pos: [i32; 3],
    },
    ReactorSetRods {
        pos: [i32; 3],
        rods: u8,
    },
    ReactorSetPowerPct {
        pos: [i32; 3],
        power_pct: u8,
    },
    ReactorToggleOverdrive {
        pos: [i32; 3],
    },
    ReactorTakeApart {
        pos: [i32; 3],
    },
    ReactorFeedFuel {
        pos: [i32; 3],
    },
    ReactorTakeWaste {
        pos: [i32; 3],
    },
    ReactorCyclePort {
        pos: [i32; 3],
    },
    ReactorDismissTutorial,
    InstallCoupler {
        pos: [i32; 3],
    },
    RemoveCoupler {
        pos: [i32; 3],
    },
    CoreToggleCharge {
        pos: [i32; 3],
    },
    BatteryTakeApart {
        pos: [i32; 3],
    },
    ColliderToggleHold {
        pos: [i32; 3],
    },
    ColliderTakeOutput {
        pos: [i32; 3],
    },
    ColliderInsertInputs {
        pos: [i32; 3],
    },
    MobFarmToggleVoid {
        pos: [i32; 3],
        drop_idx: u8,
    },
    MobFarmLoadCage {
        pos: [i32; 3],
    },
    SynthSetPlant {
        pos: [i32; 3],
        item_id: String,
    },
    TerminalTake {
        item_id: String,
        amount: u32,
    },
    TerminalStore {
        item_id: String,
        all: bool,
    },
    OpenPocketTerminal,
    OpenIslandPower,
    OpenWaterDetails {
        pos: [i32; 3],
        cryo: bool,
    },
    OpenBench {
        bench_id: String,
    },
    OpenQuests,
    ToggleQuestGuide,
    /// Idempotent setter mirroring `Options > Horizon Settings > 3D Quest Guide`.
    SetQuestGuide {
        enabled: bool,
    },
    /// Idempotent setter mirroring `Options > Horizon Settings > Quest Sounds`.
    SetQuestSounds {
        enabled: bool,
    },
    /// Persists the player's Wilds minimap display mode (`0 = Compact`, `1 = Normal`, `2 = Dezoom`)
    /// into `player_prefs` so their choice survives reloads, restarts, and device switches.
    SetWildsMinimapMode {
        mode: u8,
    },
    ReactorPlanResize {
        pos: [i32; 3],
        axis: u8,
        delta: i8,
    },
    ReactorToggleGuide {
        pos: [i32; 3],
    },
    ReactorToggleGlass {
        pos: [i32; 3],
    },
    ReactorFillShell {
        pos: [i32; 3],
    },
    ReactorEnterPlan {
        pos: [i32; 3],
    },
    BatteryPlanResize {
        pos: [i32; 3],
        axis: u8,
        delta: i8,
    },
    BatteryToggleGuide {
        pos: [i32; 3],
    },
    BatteryFillShell {
        pos: [i32; 3],
    },
    BatteryEnterPlan {
        pos: [i32; 3],
    },
    TerminalTakeFill {
        item_id: String,
    },
    CloseMenu,
    OpenDirectCraft,
    RequestSync,
    SetDynamicRenderDistance {
        enabled: bool,
    },
    SetAutoStep {
        enabled: bool,
    },
    OpenAchievements,
    /// The client opened its patch notes journal: asks for the notes of the server's build
    /// (`HudSync::patch_notes`).
    RequestPatchNotes,
    /// Opens or refreshes the native `ModalKind::PlayerProfile` modal for `target`.
    OpenPlayerProfile {
        target: String,
    },
    /// Requests to visit `target`'s island (same approval rules as `/visit <target>`).
    SocialVisitPlayer {
        target: String,
    },
    /// Sends `/tpa <target>` (`here == false`) or `/tpahere <target>` (`here == true`).
    SocialTpaPlayer {
        target: String,
        here: bool,
    },
    /// Initiates a secure atomic trade request with `target` (`/trade <target>`).
    SocialTradePlayer {
        target: String,
    },
    /// Generates a Co-op invite code for the viewer's island (`/coop`).
    SocialCoopInvite,
    /// Removes `target` from the viewer's Co-op island (`/coop_kick <target>`).
    SocialCoopKick {
        target: String,
    },
    /// Toggles `/ignore` / `/unignore` for `target`.
    SocialToggleIgnore {
        target: String,
    },
    /// Submits a moderated in-game player report (`/report <target> <reason>`).
    SocialReportPlayer {
        target: String,
        reason: String,
    },
    /// Toggles own island visitor privacy (`public` / `private`) from own profile.
    SocialSetIslandPrivacy {
        public: bool,
    },
    /// Requests the rich on-demand `(B)` Island Hub snapshot (`ADR-0021`).
    RequestIslandHub,
    /// Switches the player's active profile to `island_id` (atomic inventory swap + TP, `ADR-0021`).
    SwitchIslandById {
        island_id: String,
    },
    /// Creates a brand-new island profile within the player's quota (`ADR-0021`).
    CreateNewIsland {
        name: String,
        access_mode: IslandAccessMode,
        icon_item: String,
        tagline: String,
    },
    /// Updates name, native item emblem, and optional tagline on an owned island (`ADR-0021`).
    UpdateIslandMeta {
        island_id: String,
        name: String,
        icon_item: String,
        tagline: String,
    },
    /// Sets one of the 3 explicit visitor access modes (`private | request | open`) on an owned island.
    SetIslandAccessMode {
        island_id: String,
        access_mode: IslandAccessMode,
    },
    /// Deletes a solo owned island (auto-snapshot + cooldown + profile inventory purge, `ADR-0021`).
    DeleteIsland {
        island_id: String,
    },
    /// Resets the player's last remaining owned island to fresh Tier 1 (`ADR-0021`).
    ResetIsland {
        island_id: String,
    },
    /// Transfers ownership of an owned Co-op island to an existing Co-op member (`ADR-0021`).
    TransferIslandOwnership {
        island_id: String,
        target_name: String,
    },
    /// Joins a Co-op island using an invite code directly from `(B)` (`ADR-0021`).
    JoinCoopCode {
        code: String,
    },
    /// Leaves a specific joined Co-op island (`ADR-0021`).
    LeaveCoopIsland {
        island_id: String,
    },
    /// Revokes an active Co-op invite code on the player's owned island (`ADR-0021`).
    RevokeCoopInvite {
        code: String,
    },
    /// Accepts or declines a pending `/visit`, `/tpa`, or `/tpahere` request in 1 click (`ADR-0021`).
    RespondSocialRequest {
        kind: String,
        requester_name: String,
        accept: bool,
    },
    /// Kicks a live non-member visitor from the player's active island (`ADR-0021`).
    KickIslandVisitor {
        target_name: String,
    },
    /// Claims waiting recovery chest items in 1 click from `(B)` (`ADR-0021`).
    ClaimRecoveryChest,
    /// Visits an island from `(B) Voyages` (direct read-only TP if `Open` & loaded, else `/visit` request).
    VisitIslandById {
        island_id: String,
    },
    /// Staff & Admin Lab control action (`ADR-0018`, server verifies authoritative `StaffRole`).
    Admin(AdminUiAction),
}

