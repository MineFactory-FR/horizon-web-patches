//! Minefactory — Native Server Gameplay Engine (`baf2_engine`) for Horizon.
//!
//! Runs natively inside the dedicated Horizon server alongside `horizon-mods/baf2.hmod`.
//! Zero vanilla Minecraft items or blocks are hijacked; all Minefactory blocks and items
//! are real native `baf2:*` mod entries with:
//! - 60 FPS smooth conveyor sliding via `minecraft:item_display` (`BeltNetwork`, `teleport_duration = 2`)
//! - Real native right-click panels (`baf2:machine` 3-slot & `baf2:panel` 1-slot) on EVERY machine/bench/core/silo/reactor/drop_pad
//! - Bidirectional `baf2:sync` payload syncing live HUD, WAILA, Multi-Islands, and every UI button action
//! - Complete Minefactory systems: recipes, Water Pipe network, Nuclear Reactor multiblock, Starwright Orders, 7 Wilds Biomes, active Voltplate/Nova armor & all 15 tools.

mod admin_handlers;
mod admin_lab;
mod admin_lab_qa;
mod admin_rpc;
mod arc_caster;
mod chat_mod;
mod chat_text;
mod gateway_bridge;
mod island_history;
mod islands_hub;
mod staff;
mod belts;
mod core_links;
mod border_guard;
mod community;
mod forge;
mod holograms;
mod island_store;
mod gear;
mod machine_anim;
mod machine_ops;
mod machine_visuals;
mod multiplayer;
mod native_slots;
mod player_location;
mod quests;
mod reactor;
mod recipes;
mod rpc;
mod security;
mod slot_manager;
mod trade;
mod trees;
mod v5_systems;
mod wilds_compose;
mod wilds_events;
mod wilds_expedition;
mod wilds_harvest;
mod wilds_kit;
mod wilds_lifecycle;
mod wilds_mobs;
mod wilds_places;
mod wilds_plan;
mod wilds_sites;
mod wilds_terrain;
mod wilds_wonders;
mod wilds_world;
mod world_db;
mod world_gen;
mod commands;
mod engine_helpers;
mod fluid_networks;
mod hooks_blocks;
mod hooks_player;
mod hooks_protection;
mod machines_tick;
mod modals_actions;
mod quest_runtime;
mod snapshots_hud;
mod wilds_runtime;

use fluid_networks::*;
use quest_runtime::*;
use snapshots_hud::*;
use wilds_runtime::*;

use belts::{BeltHandoff, BeltNetwork};
use holograms::{HologramManager, HologramSpec, HubHologramManager, build_hub_holograms};
use horizon_baf2_proto::{
    ALL_MACHINE_CONTAINER_SPECS, ALL_SLOT_MACHINE_BLOCKS, ASSEMBLER_TARGETS, AchievementFrame,
    assembler_target_min_tier,
    AchievementToast, BAF2_ACHIEVEMENTS, BAF2_MACHINES_MOD_ID, BAF2_MACHINES_VERSION,
    BAF2_SYNC_CHANNEL, BatterySnapshot, BlockCategory, BlockSnapshot, ChannelBarSnapshot,
    ColliderSnapshot, CoreChargeItem, CoreChargeSnapshot, CoreReqProgress, DIM_HUB, DIM_ISLANDS,
    DIM_WILDS_TRANSIT, HudSync, ISLAND_VOID_DARKEN_START_Y, ISLAND_VOID_WARP_Y, IslandSummary,
    MAIN_QUESTS, MAX_CORE_TIER, MENU_BURNER_5, MENU_DRILL_BURNER_4, ModalKind,
    PVP_BACK_REVENGE_LOCK_TICKS, PVP_COMBAT_LOG_LOCK_TICKS, PVP_COMBAT_TAG_TICKS, QuestEvent,
    QuestProgress, SIDE_QUESTS, TerminalEntry, TerminalSnapshot, UiAction, WILDS_DROP_PAD_ENTRY_HEIGHT,
    WaterNetSnapshot, WildsMarkerKind, WildsMinimapMarker, WildsWaypointKind, WildsWaypointSync,
    achievement_def, battery_multiblock_capacity, block_has_ui, classify_block, coupled_slot_refuses,
    dynamic_view_distance_for_dimension, find_recipe, fluid_kind_key, fluid_kind_label,
    format_compact_rate, fuel_slot_of, is_wilds_dimension, island_diameter_for_tier,
    PATCH_NOTES_MANIFEST_EPOCH, island_radius_for_tier, latest_patch_note, machine_menu_for_block,
    modal_kind_for_block, patch_note_entries, pretty_item_name, reactor_heat_label,
    reactor_port_mode_label,
    slot_coords_for_menu, tier_gear_perk, tier_short_code, tier_storage_cap, waila_description,
};
use island_store::{
    IslandLoadJob, IslandLogicSnapshot, IslandProgress, IslandUnloadJob, IslandVoxelSnapshot,
    SlotCoord, UnloadJobPhase,
};
use mod_api::__private::native::BuiltMod;
use mod_api::{
    ArmorStandManipulateEvent, AttackEntityEvent, AttributeModifier, AttributeOperation,
    BlockBurnEvent, BlockEntityPart, BlockIgniteEvent, BlockPart, BlockSpreadEvent,
    BlockUpdateFlags, BonemealEvent, BreakBlockEvent, BucketEmptyEvent, ChatRecipientEvent,
    ClientInformationUpdatedEvent, Command, CommandArgumentValue, CommandSource,
    ContainerOpenedEvent, DispenserActsEvent, Dispensed, EffectApplicable, EffectCategory,
    EntityInteractEvent, EntityInteractSpecificEvent, EntityPlaceEvent, EntityRef,
    EntityTravelToDimensionEvent, ExplosionDetonateEvent, ExplosionStartEvent,
    FarmlandTrampleEvent, FillBucketEvent, Flow, FluidPlaceBlockEvent, FoodLevelChangedEvent, Hand,
    HangingBreakEvent, HangingPlaceEvent, Hooks, HopperPickupItemEvent, Host, HostBlockStates,
    HostSide, HostTransaction, IPayloadContext, IPayloadHandler, ITEMS, Identifier,
    InteractionResult, ItemPickedUpEvent, ItemStack, LevelHost, LevelRandomHost, LevelRef,
    LevelTickPostEvent, LivingDeathEvent, LivingDropsEvent, LivingIncomingDamageEvent, LoopContext,
    MenuClickedEvent, MenuClosedEvent, MenuContainer, MenuPart, MenuReplace, MenuSlotRulesEvent,
    MobEffectApplicableEvent, ModContainer, ModEntry, ModifierLifetime, ParticleKey,
    ParticleOptions, PayloadBytes, PayloadHandleError, PayloadId, PistonPreEvent,
    PlayerChangedDimensionEvent, PlayerCommandEvent, PlayerCommandsSentEvent,
    PlayerContainerCloseEvent, PlayerFishEvent, PlayerLoggedInEvent, PlayerLoggedOutEvent,
    PlayerRef, PlayerRespawnedEvent, PortalSpawnEvent, RegisterCommandsEvent, Registrar,
    RegistrationContext, ReplaceVanillaCommandsEvent, RightClickBlockEvent, RightClickItemEvent,
    RunModCommandEvent, Screen, ScreenEvent, ServerHost, ServerStoppingEvent, ServerTickEvent,
    ServerTickPhase, Side, SoundSource, Text, TicketController, TntPrimedEvent, TriState,
    VehicleDamageEvent,
};

/// Minefactory responsive default movement & crisp non-floaty gravity (100% native attributes,
/// zero potion effects, zero particles, zero HUD icons).
/// Syncing `abilities.walk_speed == MF_MOVEMENT_SPEED` guarantees neutral 1.0 resting FOV.
/// `MF_STEP_HEIGHT = 1.0625` lets players step straight up 1-block ledges (including from
/// 0.9375-tall farmland/path blocks) like stairs without native auto-jump bounce, while keeping
/// 1.5-block fences/walls and 2-block walls impassable and Shift edge-backoff intact over >=2 drops.
const MF_MOVEMENT_SPEED: f64 = 0.128;
const MF_WALK_SPEED_F32: f32 = 0.128;
const MF_GRAVITY: f64 = 0.115;
const MF_JUMP_STRENGTH: f64 = 0.505;
const MF_STEP_HEIGHT: f64 = 1.0625;
const VANILLA_STEP_HEIGHT: f64 = 0.6;
const MANUAL_MAX_VIEW_DISTANCE: i32 = 12;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

struct ParticlePalette {
    flame: ParticleKey,
    smoke: ParticleKey,
    large_smoke: ParticleKey,
    steam: ParticleKey,
    electric_spark: ParticleKey,
    crit: ParticleKey,
    splash: ParticleKey,
    snowflake: ParticleKey,
    happy_villager: ParticleKey,
    enchant: ParticleKey,
}

static PARTICLES: OnceLock<ParticlePalette> = OnceLock::new();
static TICKET_CONTROLLER: OnceLock<TicketController> = OnceLock::new();

pub const BUILT: &[BuiltMod] = &[
    BuiltMod {
        id: "baf2_engine",
        version: BAF2_MACHINES_VERSION,
        side: Side::Server,
    },
    BuiltMod {
        id: BAF2_MACHINES_MOD_ID,
        version: BAF2_MACHINES_VERSION,
        side: Side::Both,
    },
];

/// Shared `BlockEntityPart` supplying the exact `328x196` native vertical Minecraft container
/// screen geometry (`176x196` main panel + `150x196` attached side drawer, `inv=(8, 112)`)
/// for all 21 slot-bearing BAF2 machines (identical on server & client).
struct Baf2MachineScreenPart;

#[mod_api::horizon_part]
impl BlockPart for Baf2MachineScreenPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for Baf2MachineScreenPart {
    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        let menu_id = machine_menu_for_block(event.block)?;
        let slots = slot_coords_for_menu(menu_id)
            .iter()
            .map(|&(sx, sy, _)| Some([sx, sy]))
            .collect();
        Some(Screen {
            width: 328.0,
            height: 196.0,
            slots,
            inventory_x: 8.0,
            inventory_y: 112.0,
            own_labels: true,
            own_background: true,
            ..Default::default()
        })
    }
}

/// Machines with a Coupler whose window is open here. The slot rules read it: they are asked in the
/// middle of a click, on the server and in the client's own guess of it.
static OPEN_COUPLED: Mutex<Vec<([i32; 3], String)>> = Mutex::new(Vec::new());

/// Keeps fuel out of a machine that runs on power, so a shift-click never tries its fuel slot.
struct CoupledSlots;

#[mod_api::horizon_part]
impl MenuPart for CoupledSlots {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        let Some(pos) = event.context.pos else {
            return;
        };
        let coupled = OPEN_COUPLED.lock().unwrap_or_else(|e| e.into_inner());
        let Some((_, block_id)) = coupled.iter().find(|(p, _)| *p == pos) else {
            return;
        };
        if coupled_slot_refuses(block_id, event.slot, &event.stack.item().id(host)) {
            event.may_place = false;
        }
    }
}

/// Shared `side = "both"` native mod registering `baf2_machines:machine` `BlockEntityType`
/// and exact `ModContainer` slots for ALL 21 slot-bearing machines identically on server & client!
#[derive(Default)]
struct Baf2MachinesMod;

#[mod_api::__subscriptions]
impl Hooks for Baf2MachinesMod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = registrar
            .block_entity_type("machine")
            .blocks(ALL_SLOT_MACHINE_BLOCKS)
            .build();
        let _ = registrar.block_entity_part(&kind, Baf2MachineScreenPart);
        for menu in [MENU_BURNER_5, MENU_DRILL_BURNER_4] {
            registrar.menu_part(menu, CoupledSlots);
        }
        for spec in ALL_MACHINE_CONTAINER_SPECS {
            let block_key = registrar.block_key(spec.block_id);
            let all_slots: Vec<usize> = (0..spec.slots).collect();
            let mc = ModContainer {
                slots: spec.slots,
                faces: std::array::from_fn(|_| all_slots.clone()),
                inputs: spec.inputs.to_vec(),
                outputs: spec.outputs.to_vec(),
                menu: Some(spec.menu_id.to_owned()),
            };
            registrar.block_container(&block_key, mc);
        }
    }
}

const HOME_POS: [f64; 3] = [0.5, 65.5, 4.5];
const SILO_CAP: u32 = 4096;
const DENSE_SILO_CAP: u32 = 131_072;

fn sync_payload_id() -> PayloadId {
    PayloadId(BAF2_SYNC_CHANNEL.to_owned())
}

const FLUID_TANK_CAP: u32 = 2_000;
const CRYO_MIXER_RATE: u32 = 12;
const COLLIDER_NOVA_FOCUS: u32 = 480_000;
const COLLIDER_FOCUS_BY_LASERS: [u32; 5] = [0, 1_000, 2_500, 5_000, 8_000];
const COLLIDER_LASER_DRAW: f64 = 5_000.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct ColliderState {
    pub focus: u32,
    pub star_alloy: u32,
    pub glow_dust: u32,
    pub nova_out: u32,
    pub hold: bool,
}

fn silo_cap_for_id(block_id: &str) -> u32 {
    if block_id == "baf2:dense_silo" {
        DENSE_SILO_CAP
    } else {
        SILO_CAP
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FluidNodeInfo {
    /// Connected component identifier (`0` = isolated / none).
    network_id: u32,
    /// `0 = Empty, 1 = Water, 2 = Cryo`.
    fluid_kind: u8,
    supply_per_sec: u32,
    /// Water the machines on the line draw from it a second.
    used_per_sec: u32,
    stored: u32,
    cap: u32,
    tanks: u32,
}

#[derive(Clone, Debug, Default)]
struct FluidNetworkState {
    fluid_kind: u8,
    stored: u32,
    tanks: Vec<[i32; 3]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SiloData {
    pub item: String,
    pub count: u32,
    #[serde(default)]
    pub locked: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct MachineSlots {
    pub input_item: Option<String>,
    pub input_count: u32,
    pub fuel_item: Option<String>,
    pub fuel_count: u32,
    pub output_item: Option<String>,
    pub output_count: u32,
    pub burn_ticks: u32,
    pub progress: u32,
    pub max_progress: u32,
    #[serde(default)]
    pub reactor_temp: u32,
    #[serde(default)]
    pub reactor_coolant: u32,
    /// Retained across unloading and restarts until the paid cycle commits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle_seed: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct IslandRecord {
    index: u8,
    name: String,
    core_tier: u32,
    #[serde(default)]
    is_sandbox: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedState {
    core_tier: u32,
    core_delivered: BTreeMap<String, u32>,
    #[serde(default = "default_one")]
    starwright_stage: u32,
    #[serde(default)]
    starwright_done: u32,
    island_power: f64,
    #[serde(default)]
    island_powers: HashMap<u8, f64>,
    electrified: HashSet<[i32; 3]>,
    silos: HashMap<[i32; 3], SiloData>,
    sorting_filters: HashMap<[i32; 3], String>,
    assembler_targets: HashMap<[i32; 3], String>,
    #[serde(default)]
    splitter_modes: HashMap<[i32; 3], u8>,
    #[serde(default)]
    reactor_port_modes: HashMap<[i32; 3], u8>,
    #[serde(default)]
    reactors: HashMap<[i32; 3], reactor::ReactorState>,
    #[serde(default)]
    expanded_tiers: HashMap<u8, u32>,
    #[serde(default)]
    tutorial_dismissed: HashSet<u128>,
    #[serde(default)]
    machine_slots: HashMap<[i32; 3], MachineSlots>,
    #[serde(default)]
    fluid_tank_stored: HashMap<[i32; 3], (u8, u32)>,
    #[serde(default)]
    islands: Vec<IslandRecord>,
    #[serde(default)]
    quest_counts: BTreeMap<String, u32>,
    #[serde(default)]
    quest_completed: HashSet<String>,
    welcomed_players: HashSet<String>,
    #[serde(default)]
    coupler_levels: HashMap<[i32; 3], u8>,
    #[serde(default)]
    colliders: HashMap<[i32; 3], ColliderState>,
    #[serde(default)]
    mob_farm_mobs: HashMap<[i32; 3], String>,
    #[serde(default)]
    mob_farm_void: HashMap<[i32; 3], u32>,
    #[serde(default)]
    synth_plants: HashMap<[i32; 3], String>,
    #[serde(default)]
    core_charge_active: bool,
    #[serde(default)]
    core_charge_elapsed: u32,
    #[serde(default)]
    star_forge_deliveries: u32,
    #[serde(default)]
    state_version: u32,
    #[serde(default)]
    reactor_plans: HashMap<[i32; 3], reactor::ReactorPlan>,
    #[serde(default)]
    battery_plans: HashMap<[i32; 3], v5_systems::BatteryPlan>,
    #[serde(default)]
    quest_guide_disabled: HashSet<u128>,
}

fn default_one() -> u32 {
    1
}

fn default_shared_islands() -> Vec<IslandRecord> {
    vec![
        IslandRecord {
            index: world_gen::FRESH_ISLAND_INDEX,
            name: "Fresh Island (0%)".into(),
            core_tier: 1,
            is_sandbox: false,
        },
        IslandRecord {
            index: world_gen::ALL_SANDBOX_ISLAND_INDEX,
            name: "ALL Island (100% A5)".into(),
            core_tier: MAX_CORE_TIER,
            is_sandbox: true,
        },
    ]
}

impl Default for PersistedState {
    fn default() -> Self {
        let mut island_powers = HashMap::new();
        island_powers.insert(world_gen::FRESH_ISLAND_INDEX, 0.0);
        island_powers.insert(world_gen::ALL_SANDBOX_ISLAND_INDEX, 44000.0);
        Self {
            core_tier: 1,
            core_delivered: BTreeMap::new(),
            starwright_stage: 1,
            starwright_done: 0,
            island_power: 0.0,
            island_powers,
            electrified: HashSet::new(),
            silos: HashMap::new(),
            sorting_filters: HashMap::new(),
            assembler_targets: HashMap::new(),
            splitter_modes: HashMap::new(),
            reactor_port_modes: HashMap::new(),
            reactors: HashMap::new(),
            expanded_tiers: HashMap::new(),
            tutorial_dismissed: HashSet::new(),
            machine_slots: HashMap::new(),
            fluid_tank_stored: HashMap::new(),
            islands: default_shared_islands(),
            quest_counts: BTreeMap::new(),
            quest_completed: HashSet::new(),
            welcomed_players: HashSet::new(),
            coupler_levels: HashMap::new(),
            colliders: HashMap::new(),
            mob_farm_mobs: HashMap::new(),
            mob_farm_void: HashMap::new(),
            synth_plants: HashMap::new(),
            core_charge_active: false,
            core_charge_elapsed: 0,
            star_forge_deliveries: 0,
            state_version: 5,
            reactor_plans: HashMap::new(),
            battery_plans: HashMap::new(),
            quest_guide_disabled: HashSet::new(),
        }
    }
}

#[derive(Clone, Debug)]
struct OpenModalSession {
    kind: ModalKind,
    seq: u32,
    pos: [i32; 3],
    block_id: String,
    bench_id: String,
    cryo_mode: bool,
}

#[derive(Clone, Copy, Debug)]
struct DropPadStand {
    ticks: u32,
    pos: [i32; 3],
    triggered: bool,
}

/// Validated Homing Beacon return bookmark (`P0-25`).
#[derive(Clone, Debug)]
struct HomingBookmark {
    dim: String,
    pos: [f64; 3],
    /// When `dim == DIM_ISLANDS`, binds the bookmark to the exact island originally loaded at that slot.
    island_id: Option<String>,
    /// When inside `The Wilds`, binds the bookmark to the exact active seed so 2-cycle ping-pong
    /// regeneration NEVER suffocates a player in new terrain.
    wilds_seed: Option<i64>,
    #[allow(dead_code)]
    saved_tick: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct BackLocation {
    pub(crate) dim: String,
    pub(crate) pos: [f64; 3],
    pub(crate) rot: [f32; 2],
    pub(crate) island_id: Option<String>,
    pub(crate) wilds_seed: Option<i64>,
    #[allow(dead_code)]
    pub(crate) was_pvp_zone: bool,
    #[allow(dead_code)]
    pub(crate) from_death: bool,
    #[allow(dead_code)]
    pub(crate) saved_tick: u64,
}

#[derive(Clone, Debug)]
enum ExtractionDest {
    Home,
    Hub,
    VisitIsland {
        island_id: String,
        island_name: String,
        host_name: String,
    },
    HomingReturn(HomingBookmark),
    Back(BackLocation),
}

/// 3-second (`60` ticks) extraction channel required to leave PvP-enabled Wilds biomes.
#[derive(Clone, Debug)]
struct ExtractionChannel {
    dest: ExtractionDest,
    started_tick: u64,
    duration_ticks: u64,
    start_pos: [f64; 3],
    label: String,
}

const PVP_EXTRACTION_TICKS: u64 = 60;

/// Returns true ONLY when `BILLING_ENABLED` is explicitly enabled (`DL-01`).
pub(crate) fn is_billing_enabled() -> bool {
    std::env::var("BILLING_ENABLED")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

/// Returns true when `LIFECYCLE_PHASE=live` (fail-closed guard on destructive world wipes `P1-10`).
pub(crate) fn is_lifecycle_live() -> bool {
    std::env::var("LIFECYCLE_PHASE")
        .map(|v| v.trim().eq_ignore_ascii_case("live"))
        .unwrap_or(false)
}

/// Configured maximum concurrent players exposed to `factory-gateway` for the FIFO play queue (`DL-03`).
pub(crate) fn configured_max_players() -> Option<u64> {
    std::env::var("HORIZON_MAX_PLAYERS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| n > 0)
}

#[derive(Clone)]
struct CachedQuestGuideEntry {
    cached_tick: u64,
    island_id: String,
    tier: u32,
    q_hash: u64,
    inv_hash: u64,
    machine_count: usize,
    player_block_xz: [i32; 2],
    at_home: bool,
    main_card: Option<horizon_baf2_proto::ActiveQuestCard>,
    side_card: Option<horizon_baf2_proto::ActiveQuestCard>,
    highlights: Vec<String>,
    waypoint: Option<horizon_baf2_proto::QuestWaypoint3D>,
    forge_order_num: u32,
    forge_is_matter: bool,
    forge_reward_hint: String,
    forge_chips: Vec<horizon_baf2_proto::QuestChip>,
}

struct FactoryRuntime {
    initialized: bool,
    hub_provisioned: bool,
    #[allow(dead_code)]
    all_island_seeded: bool,
    tick: u64,
    persisted: PersistedState,
    /// Authoritative dynamic `184×184` slot registry on `minecraft:overworld` (`ADR-0010`).
    slots: slot_manager::SlotManager,
    /// Per-island authoritative progression & energy pools (100% isolated by `island_id`).
    island_progress: HashMap<String, IslandProgress>,
    /// Budgeted asynchronous island load jobs stepped inside `level_tick_post` on `DIM_ISLANDS`.
    load_jobs: Vec<IslandLoadJob>,
    /// Budgeted zero-residue island unload jobs stepped inside `level_tick_post` on `DIM_ISLANDS`.
    unload_jobs: Vec<IslandUnloadJob>,
    /// Non-destructive ticketed 144-chunk voxel checkpoint jobs stepped inside `level_tick_post` (`P0-01`).
    checkpoint_jobs: Vec<island_store::VoxelCheckpointJob>,
    /// Lightweight wake ticket `[0, 0]` keeping `DIM_ISLANDS` ticking while island jobs are queued (`P0-02`).
    overworld_wake_ticket: Option<mod_api::ChunkRequestTicket>,
    /// Round-robin cursor for staggered 5-minute full voxel checkpoints.
    next_voxel_checkpoint_idx: usize,
    /// In-memory deduplication set preventing a SQLite `UPDATE` on every single block edit.
    relevant_data_marked: HashSet<String>,
    /// Members who reconnected while their island was mid-unload (`(island_id, member_uuid, players)`).
    pending_reacquire: Vec<(String, String, Vec<u128>)>,
    /// Deferred exact-location restores waiting for an island load or Wilds startup/rotation.
    pending_location_restores: HashMap<u128, player_location::PendingPlayerRestore>,
    /// Last SQLite-flushed location per online player to deduplicate 10s crash-safety checkpoints.
    last_location_checkpoints: HashMap<u128, world_db::PlayerLastLocation>,
    /// Unified `The Wilds` 3h ping-pong lifecycle (`wilds_a` <-> `wilds_b` + `wilds_transit`).
    wilds: Option<wilds_lifecycle::WildsLifecycle>,
    /// Online player's home `island_id` (always loaded while member is online).
    player_home_island: HashMap<u128, String>,
    /// Per-player Dynamic Render Distance opt-in (defaults to `true`: Hub 6 / Islands 8 / Wilds 12 / Transit 4).
    player_dynamic_view: HashMap<u128, bool>,
    /// Per-player 1-block instant step-up preference (defaults to `true`: `1.0625`, OFF = vanilla `0.6`).
    player_auto_step: HashMap<u128, bool>,
    /// Active 3s PvP extraction channels (`uuid -> ExtractionChannel`).
    extraction_channels: HashMap<u128, ExtractionChannel>,
    /// Fast entity-id -> player UUID cache (for `living_incoming_damage`).
    player_entity_ids: HashMap<u32, u128>,
    /// Fast player UUID -> current dimension id cache.
    player_dims: HashMap<u128, String>,
    machines: HashMap<[i32; 3], String>,
    belts: BeltNetwork,
    machine_anim: machine_anim::MachineAnimController,
    holograms: HologramManager,
    hub_holograms: HubHologramManager,
    hub_leaderboard_cache: Vec<world_db::LeaderboardRow>,
    hub_leaderboard_cached_tick: u64,
    /// Working state of the machines, in memory only.
    live: machine_ops::MachineLive,
    watered: HashSet<[i32; 3]>,
    fluid_state: HashMap<[i32; 3], FluidNodeInfo>,
    fluid_networks: HashMap<u32, FluidNetworkState>,
    last_pipe_visual: HashMap<[i32; 3], String>,
    last_tank_visual: HashMap<[i32; 3], String>,
    last_silo_visual: HashMap<[i32; 3], String>,
    splitter_rr: HashMap<[i32; 3], u8>,
    player_island: HashMap<u128, u8>,
    open_modals: HashMap<u128, OpenModalSession>,
    open_machine_pos: HashMap<u128, [i32; 3]>,
    modal_seq_counter: u32,
    hover_pos: HashMap<u128, Option<[i32; 3]>>,
    hover_entity: HashMap<u128, Option<u32>>,
    toast: HashMap<u128, (String, u64)>,
    sky_charges: HashMap<u128, u32>,
    /// The tick each player's last [`QuestEvent::JetpackSecond`] was counted.
    jetpack_counted: HashMap<u128, u64>,
    homing_return: HashMap<u128, HomingBookmark>,
    /// Until when each player's uses of a beacon are the same press going on (`press_beacon`).
    beacon_held_until: HashMap<u128, u64>,
    last_click_tick: HashMap<u128, u64>,
    last_sound_tick: HashMap<(u128, String), u64>,
    /// Tick from which each player hears "new mission": set when a mission is accomplished or a
    /// tier opens, so the call comes once that sound has rung out, not over it.
    quest_new_due: HashMap<u128, u64>,
    core_pulses: HashMap<SlotCoord, CorePulse>,
    core_shape: HashMap<SlotCoord, u32>,
    pending_core_deliveries: HashSet<SlotCoord>,
    /// Players who muted local Minefactory quest cues in Options -> Horizon Settings.
    quest_sounds_muted: HashSet<u128>,
    /// The banner of the quest each player just completed, and the tick it stops being sent.
    quest_banners: HashMap<u128, (horizon_baf2_proto::QuestBanner, u64)>,
    /// Number of the last banner made: a client shows each number once.
    quest_banner_seq: u32,
    /// What each online player has seen done on their island, to tell a new completion.
    quest_banner_seen: HashMap<u128, QuestBannerSeen>,
    last_hud_sent: HashMap<u128, (Vec<u8>, u64)>,
    reactor_tutorial_anchor: HashMap<u128, [i32; 3]>,
    ore_scans: HashMap<u128, (String, u64, Vec<([i32; 3], u32)>)>,
    comet_beams: Vec<(String, [f64; 3], u64)>,
    /// The comets called with a Comet Beacon that have not touched the ground yet.
    falling_comets: Vec<FallingComet>,
    expansion_jobs: Vec<world_gen::IslandExpansionJob>,
    drop_pad_stand: HashMap<u128, DropPadStand>,
    /// Deferred post-placement adjustments `(dim_id, pos, block_id, flip_facing)` executed at
    /// `ServerTickEnd` on the exact same tick, AFTER Horizon finishes writing `EntityPlaceEvent.state`!
    pending_placed_blocks: Vec<(String, [i32; 3], String, bool)>,
    /// Tracks whether Minefactory base movement/gravity attributes have been applied for each online player.
    physics_applied: HashSet<u128>,
    /// The players who see in the dark thanks to their Nova set (`gear.rs`).
    nova_sight: HashSet<u128>,
    /// Tracks each online player's last PvP Wilds zone state (`true` = Wilds PvP ON -> fall damage enabled).
    last_pvp_zone: HashMap<u128, bool>,
    /// Consent-only `/visit`, `/tpa`, `/tpahere`, `/msg`, `/r`, `/ignore` manager (`ADR-0012`).
    social: community::SocialManager,
    /// Per-player unlocked modded Minefactory achievement IDs loaded from SQLite (`ADR-0012`).
    player_achievements: HashMap<u128, HashSet<String>>,
    /// Players already told about the newest patch note during this server uptime (mirrors SQLite `last_seen_patch_note_id`).
    patch_note_hinted: HashSet<u128>,
    /// Online player client locale (`true` = French `fr_*`, `false` = English/other) from `ClientInformationUpdatedEvent`.
    player_is_french: HashMap<u128, bool>,
    /// Active top-right modded achievement toast per player `(toast, expires_tick)`.
    player_achievement_toast: HashMap<u128, (AchievementToast, u64)>,
    achievement_seq: u32,
    /// Tracks distinct Wilds biomes explored per player for `baf2:wilds_explorer`.
    player_wilds_biomes_seen: HashMap<u128, HashSet<u8>>,
    /// Discovered Wilds Wonders `(cycle_seed, set_of_site_ids)` shown on the Dezoom minimap.
    player_wilds_wonders_seen: HashMap<u128, (i64, HashSet<u16>)>,
    /// Last Wilds death position `(cycle_seed, block_pos)` per player for minimap & `/wp death`.
    player_wilds_death_pos: HashMap<u128, (i64, [i32; 3])>,
    /// Single active Wilds-only waypoint `(cycle_seed, waypoint)` per player.
    player_wilds_waypoint: HashMap<u128, (i64, WildsWaypointSync)>,
    /// Persisted Wilds minimap mode (`0 = Compact`, `1 = Normal`, `2 = Dezoom`) mirrored from SQLite `player_prefs`.
    player_wilds_minimap_mode: HashMap<u128, u8>,
    /// 1-use `/back` bookmark per player (currently Admin-only, full PvP anti-abuse enforced).
    back_locations: HashMap<u128, BackLocation>,
    /// Anti-revenge (90s after PvP death) & combat-log (60s) lockout tick for `/back`.
    back_pvp_lock_until: HashMap<u128, u64>,
    /// Seamless abyssal void-fall -> Wilds reveal state `(reveal_seq, surface_y)` per player.
    player_skyfall_reveal: HashMap<u128, (u32, f32)>,
    skyfall_seq: u32,
    /// PvP combat-tag expiration tick per player (`15 s` lock on all teleports in PvP Wilds).
    pvp_combat_tag_until: HashMap<u128, u64>,
    /// Post-combat-log Wilds re-entry cooldown expiration tick (`15 s` = 300 ticks, `P0-26`).
    wilds_entry_cooldown_until: HashMap<u128, u64>,
    /// What each dead player carried, given back when they respawn: a death drops nothing.
    pending_death_restore: HashMap<u128, Vec<ItemStack>>,
    /// Felled trees, falling leaves and growing saplings (`trees.rs`).
    trees: trees::TreeRuntime,
    /// What each player has harvested in the Wild this cycle (`wilds_harvest.rs`).
    wilds_harvest: wilds_harvest::HarvestBook,
    /// Nodes to show as emptied to the player who emptied them, once the tick given has come:
    /// the game sends the real block back after a dig, and the emptied one must come after it.
    wilds_show_queue: Vec<(u64, u128, [i32; 3])>,
    /// The expedition streaks and the kills paid this cycle (`wilds_expedition.rs`).
    wilds_expedition: wilds_expedition::ExpeditionBook,
    /// Pending native BlockEntity menu opens deferred until `self.runtime` is unlocked so
    /// Horizon's synchronous `Hooks::container_opened` callback can never self-deadlock on `runtime`.
    pending_native_menus: Vec<PendingNativeMenuOpen>,
    /// The guards of the monuments and the roaming creatures (`wilds_mobs.rs`).
    wilds_mobs: wilds_mobs::WildsMobs,
    /// What each player took from each chest of the Wild this cycle, saved with the world.
    wilds_chests: wilds_places::ChestBook,
    /// Where the next entry of a player into the Wild lands, when it is not drawn: a comet they
    /// called takes them to where it falls.
    wilds_entry_target: HashMap<u128, [f64; 3]>,
    /// The chest window each player has open.
    wilds_open_chests: HashMap<u128, wilds_places::OpenChest>,
    /// The gates of the Wild's places that stand open, by place and gate number.
    wilds_gates: HashMap<(u16, u8), WildsGate>,
    /// The traps that were sprung, with the tick they were.
    wilds_traps: HashMap<[i32; 3], u64>,
    /// The storms, falling stars and supply drops of the Wild.
    wilds_events: wilds_events::WildsEvents,
    /// Per-player server-side rate limiting & cooldown guards (`security.rs`).
    security: security::PlayerSecurityState,
    /// Fractional per-item consumption accumulator for Core Charge Hold (`(island_id, item_id) -> frac`).
    /// Fractional accumulator for `Core Charge` item-rate consumption `(island_id, item_id) -> frac`.
    core_charge_frac: HashMap<(String, String), f64>,
    /// Belted Core Charge items buffered directly inside Homestead Core `(island_id, item_id) -> qty` (`D-BETA-03`).
    core_charge_belted: HashMap<(String, String), u32>,
    /// Live Barrier absorption points per player (`D-BETA-02` / `P0-07`).
    player_barrier_cur: HashMap<u128, f32>,
    /// Tick of last incoming combat hit per player (Barrier recharge delay `D-BETA-02`).
    player_barrier_last_hit_tick: HashMap<u128, u64>,
    /// Recent Wilds Boss damage contributors: `boss_entity_id -> (player_uuid -> last_hit_tick)` (`D-BETA-06`).
    wilds_boss_contributors: HashMap<u32, HashMap<u128, u64>>,
    /// Sliding 60-second harvest timestamps for `Arc Caster` on island deposits (`D-BETA-06`).
    arc_island_deposit_hits: HashMap<u128, VecDeque<u64>>,
    /// Per-slot cached `(machines, belts)` counts refreshed in 1 single O(N) pass at 1 Hz (0 scan at 2 Hz HUD).
    slot_machine_counts: HashMap<SlotCoord, (u32, u32)>,
    /// Per-slot cached electrical grid capacity refreshed at 1 Hz alongside `slot_machine_counts`.
    slot_power_caps: HashMap<SlotCoord, f64>,
    /// Tick of last `refresh_slot_stats_cache()` pass.
    slot_stats_tick: u64,
    /// RAM cache for `island_id -> (display_name, cached_tick)` (eliminates 2 Hz sync SQLite in `build_hud_sync`).
    island_name_cache: HashMap<String, (String, u64)>,
    /// RAM cache for `player_uuid -> (unclaimed_recovery_batches, cached_tick)` (eliminates 2 Hz sync SQLite).
    recovery_count_cache: HashMap<u128, (u32, u64)>,
    /// Dirty-hashed cache of serialized 89-quest `HudSync` lists per `island_id`.
    quest_hud_cache: HashMap<String, (u64, Vec<QuestProgress>, u32, u32, Option<String>)>,
    /// Per-player cached recursive quest guide + 3D waypoint (TTL 3s, invalidated on edits/inv/move `P0-17`).
    quest_guide_cache: HashMap<u128, CachedQuestGuideEntry>,
    /// Per-player cached Wilds nearby ore outcrops (`seed, block_xz, outcrops`; refreshed on >=8 block move `P0-17`).
    wilds_ore_cache: HashMap<u128, (i64, [i32; 2], Vec<([i32; 3], &'static str, u8)>)>,
    /// Per-staff cached `StaffHudState` `(cached_tick, panel_open, state)` eliminating 2 Hz sync SQLite (`P0-17`).
    staff_hud_cache: HashMap<u128, (u64, bool, horizon_baf2_proto::StaffHudState)>,
    /// Last `(island_id, q_hash)` whose full 89-quest list was sent to each player (`P0-17` delta HUD).
    player_last_quest_hash: HashMap<u128, (String, u64)>,
    /// Per-anchor `reactor::detect_multiblock` cache `(cached_tick, Option<DetectedReactor>)` (TTL 2s, invalidated on edits).
    reactor_detect_cache: HashMap<[i32; 3], (u64, Option<reactor::DetectedReactor>)>,
    dirty_fluid_recompute: bool,
    dirty: bool,
}

impl FactoryRuntime {
    /// Refreshes per-slot `(machines, belts)` and battery/vault power capacity in ONE single pass
    /// over `self.machines` so 2 Hz HUD syncs and energy ticks never re-scan `rt.machines` globally.
    pub(crate) fn refresh_slot_stats_cache(&mut self) {
        self.slot_machine_counts.clear();
        self.slot_power_caps.clear();
        let mut vault_bonus: HashMap<SlotCoord, f64> = HashMap::new();
        let mut cells_by_slot: HashMap<SlotCoord, HashSet<[i32; 3]>> = HashMap::new();
        for (&pos, id) in &self.machines {
            let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
            let entry = self.slot_machine_counts.entry(slot).or_insert((0, 0));
            if recipes::is_belt_block(id) {
                entry.1 += 1;
            } else {
                entry.0 += 1;
            }
            match id.as_str() {
                "baf2:charge_vault" => {
                    *vault_bonus.entry(slot).or_insert(0.0) += 8_000.0;
                }
                "baf2:battery_cell" => {
                    cells_by_slot.entry(slot).or_default().insert(pos);
                }
                _ => {}
            }
        }
        let all_slots: HashSet<SlotCoord> = self
            .slot_machine_counts
            .keys()
            .copied()
            .chain(vault_bonus.keys().copied())
            .chain(cells_by_slot.keys().copied())
            .collect();
        for slot in all_slots {
            let mut cap = 4_000.0 + vault_bonus.get(&slot).copied().unwrap_or(0.0);
            if let Some(battery_cells) = cells_by_slot.get(&slot) {
                let mut visited: HashSet<[i32; 3]> = HashSet::new();
                for &seed in battery_cells {
                    if !visited.insert(seed) {
                        continue;
                    }
                    let mut q = VecDeque::new();
                    q.push_back(seed);
                    let mut min_p = seed;
                    let mut max_p = seed;
                    let mut count = 0u32;
                    while let Some(cur) = q.pop_front() {
                        count += 1;
                        for i in 0..3 {
                            min_p[i] = min_p[i].min(cur[i]);
                            max_p[i] = max_p[i].max(cur[i]);
                        }
                        for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
                            let n = [cur[0] + d[0], cur[1] + d[1], cur[2] + d[2]];
                            if battery_cells.contains(&n) && visited.insert(n) {
                                q.push_back(n);
                            }
                        }
                    }
                    let w = (max_p[0] - min_p[0] + 1) as u32;
                    let h = (max_p[1] - min_p[1] + 1) as u32;
                    let d = (max_p[2] - min_p[2] + 1) as u32;
                    if w >= 2 && h >= 2 && d >= 2 && w <= 12 && h <= 12 && d <= 12 && count == w * h * d {
                        cap += battery_multiblock_capacity(w, h, d) as f64;
                    }
                }
            }
            self.slot_power_caps.insert(slot, cap);
        }
        self.slot_stats_tick = self.tick;
    }
    pub(crate) fn wilds_seed(&self) -> i64 {
        self.wilds.as_ref().map(|w| w.active_seed).unwrap_or(1)
    }

    pub(crate) fn try_slot_for_player(&self, uuid: u128) -> Option<SlotCoord> {
        let isl_id = self.player_home_island.get(&uuid)?;
        self.slots.slot_for_island(isl_id)
    }

    pub(crate) fn slot_for_player(&self, uuid: u128) -> SlotCoord {
        self.try_slot_for_player(uuid)
            .unwrap_or_else(|| SlotCoord::new(0, 0))
    }

    pub(crate) fn slot_progress(&self, slot: SlotCoord) -> IslandProgress {
        if let Some(isl_id) = self.slots.island_at_slot(slot)
            && let Some(p) = self.island_progress.get(isl_id)
        {
            return p.clone();
        }
        IslandProgress::default()
    }

    pub(crate) fn slot_progress_mut(&mut self, slot: SlotCoord) -> Option<&mut IslandProgress> {
        let isl_id = self.slots.island_at_slot(slot)?.to_owned();
        Some(self.island_progress.entry(isl_id).or_default())
    }

    pub(crate) fn player_progress(&self, uuid: u128) -> IslandProgress {
        if let Some(isl_id) = self.player_home_island.get(&uuid)
            && let Some(p) = self.island_progress.get(isl_id)
        {
            return p.clone();
        }
        IslandProgress::default()
    }

    pub(crate) fn player_progress_mut(&mut self, uuid: u128) -> Option<(String, &mut IslandProgress)> {
        let isl_id = self.player_home_island.get(&uuid)?.clone();
        let entry = self.island_progress.entry(isl_id.clone()).or_default();
        Some((isl_id, entry))
    }

    pub(crate) fn is_dynamic_view_enabled(&self, uuid: u128) -> bool {
        self.player_dynamic_view.get(&uuid).copied().unwrap_or(true)
    }

    pub(crate) fn is_auto_step_enabled(&self, uuid: u128) -> bool {
        self.player_auto_step.get(&uuid).copied().unwrap_or(true)
    }

    pub(crate) fn pvp_combat_remaining_secs(&self, uuid: u128) -> u8 {
        let Some(&until) = self.pvp_combat_tag_until.get(&uuid) else {
            return 0;
        };
        if self.tick >= until {
            return 0;
        }
        (until - self.tick).div_ceil(20).min(255) as u8
    }
}

impl Default for FactoryRuntime {
    fn default() -> Self {
        // P0-01: NEVER restore stale absolute-coordinate per-slot maps from `runtime_state_v6` at boot!
        // `baf2-world.sqlite` (`island_voxel_blobs` + `island_state_blobs`) is the sole SSOT of every
        // island in relative `[dx, y, dz]` coordinates, loaded strictly on demand per active slot.
        let persisted = PersistedState {
            core_tier: 1,
            starwright_stage: 1,
            islands: default_shared_islands(),
            ..PersistedState::default()
        };
        Self {
            initialized: false,
            hub_provisioned: false,
            all_island_seeded: false,
            tick: 0,
            persisted,
            slots: slot_manager::SlotManager::default(),
            island_progress: HashMap::new(),
            load_jobs: Vec::new(),
            unload_jobs: Vec::new(),
            checkpoint_jobs: Vec::new(),
            overworld_wake_ticket: None,
            next_voxel_checkpoint_idx: 0,
            relevant_data_marked: HashSet::new(),
            pending_reacquire: Vec::new(),
            pending_location_restores: HashMap::new(),
            last_location_checkpoints: HashMap::new(),
            wilds: None,
            player_home_island: HashMap::new(),
            player_dynamic_view: HashMap::new(),
            player_auto_step: HashMap::new(),
            extraction_channels: HashMap::new(),
            player_entity_ids: HashMap::new(),
            player_dims: HashMap::new(),
            machines: HashMap::new(),
            belts: BeltNetwork::default(),
            machine_anim: machine_anim::MachineAnimController::default(),
            holograms: HologramManager::default(),
            hub_holograms: HubHologramManager::default(),
            hub_leaderboard_cache: Vec::new(),
            hub_leaderboard_cached_tick: 0,
            live: machine_ops::MachineLive::default(),
            watered: HashSet::new(),
            fluid_state: HashMap::new(),
            fluid_networks: HashMap::new(),
            last_pipe_visual: HashMap::new(),
            last_tank_visual: HashMap::new(),
            last_silo_visual: HashMap::new(),
            splitter_rr: HashMap::new(),
            player_island: HashMap::new(),
            open_modals: HashMap::new(),
            open_machine_pos: HashMap::new(),
            modal_seq_counter: 1,
            hover_pos: HashMap::new(),
            hover_entity: HashMap::new(),
            toast: HashMap::new(),
            sky_charges: HashMap::new(),
            jetpack_counted: HashMap::new(),
            homing_return: HashMap::new(),
            beacon_held_until: HashMap::new(),
            last_click_tick: HashMap::new(),
            last_sound_tick: HashMap::new(),
            quest_new_due: HashMap::new(),
            core_pulses: HashMap::new(),
            core_shape: HashMap::new(),
            pending_core_deliveries: HashSet::new(),
            quest_sounds_muted: HashSet::new(),
            quest_banners: HashMap::new(),
            quest_banner_seq: 0,
            quest_banner_seen: HashMap::new(),
            last_hud_sent: HashMap::new(),
            reactor_tutorial_anchor: HashMap::new(),
            ore_scans: HashMap::new(),
            comet_beams: Vec::new(),
            falling_comets: Vec::new(),
            expansion_jobs: Vec::new(),
            drop_pad_stand: HashMap::new(),
            pending_placed_blocks: Vec::new(),
            pending_native_menus: Vec::new(),
            physics_applied: HashSet::new(),
            nova_sight: HashSet::new(),
            last_pvp_zone: HashMap::new(),
            social: community::SocialManager::default(),
            player_achievements: HashMap::new(),
            patch_note_hinted: HashSet::new(),
            player_is_french: HashMap::new(),
            player_achievement_toast: HashMap::new(),
            achievement_seq: 1,
            player_wilds_biomes_seen: HashMap::new(),
            player_wilds_wonders_seen: HashMap::new(),
            player_wilds_death_pos: HashMap::new(),
            player_wilds_waypoint: HashMap::new(),
            player_wilds_minimap_mode: HashMap::new(),
            back_locations: HashMap::new(),
            back_pvp_lock_until: HashMap::new(),
            player_skyfall_reveal: HashMap::new(),
            skyfall_seq: 1,
            pvp_combat_tag_until: HashMap::new(),
            wilds_entry_cooldown_until: HashMap::new(),
            pending_death_restore: HashMap::new(),
            trees: trees::TreeRuntime::default(),
            wilds_harvest: wilds_harvest::HarvestBook::default(),
            wilds_show_queue: Vec::new(),
            wilds_expedition: wilds_expedition::ExpeditionBook::default(),
            wilds_mobs: wilds_mobs::WildsMobs::default(),
            wilds_chests: wilds_places::ChestBook::default(),
            wilds_entry_target: HashMap::new(),
            wilds_open_chests: HashMap::new(),
            wilds_gates: HashMap::new(),
            wilds_traps: HashMap::new(),
            wilds_events: wilds_events::WildsEvents::default(),
            security: security::PlayerSecurityState::default(),
            core_charge_frac: HashMap::new(),
            core_charge_belted: HashMap::new(),
            player_barrier_cur: HashMap::new(),
            player_barrier_last_hit_tick: HashMap::new(),
            wilds_boss_contributors: HashMap::new(),
            arc_island_deposit_hits: HashMap::new(),
            slot_machine_counts: HashMap::new(),
            slot_power_caps: HashMap::new(),
            slot_stats_tick: 0,
            island_name_cache: HashMap::new(),
            recovery_count_cache: HashMap::new(),
            quest_hud_cache: HashMap::new(),
            quest_guide_cache: HashMap::new(),
            wilds_ore_cache: HashMap::new(),
            staff_hud_cache: HashMap::new(),
            player_last_quest_hash: HashMap::new(),
            reactor_detect_cache: HashMap::new(),
            dirty_fluid_recompute: false,
            dirty: false,
        }
    }
}

fn level_dim_id(host: &dyn Host, level: LevelRef) -> String {
    level
        .dimension()
        .id(host)
        .unwrap_or_else(|| DIM_ISLANDS.to_owned())
}

fn player_dim_id(host: &dyn Host, player: PlayerRef) -> String {
    EntityRef::from(player)
        .level(host)
        .and_then(|l| l.dimension().id(host))
        .unwrap_or_else(|| DIM_ISLANDS.to_owned())
}

/// Applies per-map dynamic view distance (`6` Hub / `8` Islands / `12` Wilds / `4` Transit)
/// when the player has Dynamic Render Distance enabled (default ON), or unlocks the server cap
/// (`12`) when manual mode is selected so the client's Render Distance slider is never throttled.
fn apply_dynamic_view_distance(
    host: &mut dyn ServerHost,
    rt: &FactoryRuntime,
    player: PlayerRef,
    dim_id: &str,
) {
    let chunks = if rt.is_dynamic_view_enabled(player.uuid()) {
        dynamic_view_distance_for_dimension(dim_id)
    } else {
        MANUAL_MAX_VIEW_DISTANCE
    };
    let _ = player.set_view_distance(host, chunks);
}

/// Applies Minefactory default speed/gravity/jump/step-height attributes (zero effects/particles, neutral FOV)
/// and toggles `minecraft:fall_damage_multiplier` cleanly based on whether the player is in an
/// endgame Wilds PvP ON biome (while always suppressing fall damage during sky-drop immunity!).
fn apply_minefactory_physics_and_fall_guard(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    uuid: u128,
    dim_id: &str,
    pos: [f64; 3],
    force_base: bool,
    check_abilities: bool,
) {
    let Some(living) = host.living(EntityRef::from(player)) else {
        return;
    };
    let step_height = if rt.is_auto_step_enabled(uuid) {
        MF_STEP_HEIGHT
    } else {
        VANILLA_STEP_HEIGHT
    };
    let staff_walk = shared_staff()
        .staff_speed_tier(uuid)
        .map(staff::staff_walk_speed_for_tier)
        .unwrap_or(MF_WALK_SPEED_F32);
    let target_move_speed = MF_MOVEMENT_SPEED * (f64::from(staff_walk) / f64::from(MF_WALK_SPEED_F32));
    if force_base || !rt.physics_applied.contains(&uuid) {
        let _ = living.set_attribute_base(host, "minecraft:movement_speed", target_move_speed);
        let _ = living.set_attribute_base(host, "minecraft:gravity", MF_GRAVITY);
        let _ = living.set_attribute_base(host, "minecraft:jump_strength", MF_JUMP_STRENGTH);
        let _ = living.set_attribute_base(host, "minecraft:step_height", step_height);
        if let Some(mut ab) = player.abilities(&*host) {
            ab.walk_speed = staff_walk;
            let _ = player.set_abilities(host, ab);
        }
        rt.physics_applied.insert(uuid);
    } else if check_abilities
        && let Some(mut ab) = player.abilities(&*host)
        && (ab.walk_speed - staff_walk).abs() > 1e-4
    {
        ab.walk_speed = staff_walk;
        let _ = player.set_abilities(host, ab);
        let _ = living.set_attribute_base(host, "minecraft:movement_speed", target_move_speed);
        let _ = living.set_attribute_base(host, "minecraft:step_height", step_height);
    }

    let block_pos = [
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ];
    let has_immunity = rt
        .wilds
        .as_ref()
        .is_some_and(|w| w.has_sky_drop_immunity(uuid, rt.tick));
    let fall_enabled = !has_immunity
        && multiplayer::is_fall_damage_enabled_in(dim_id, block_pos, rt.wilds_seed());
    if rt.last_pvp_zone.get(&uuid).copied() != Some(fall_enabled) {
        if let Ok(mod_id) = Identifier::from_parts("baf2", "no_fall_damage") {
            if !fall_enabled {
                let _ = living.replace_attribute_modifier(
                    host,
                    "minecraft:fall_damage_multiplier",
                    AttributeModifier::new(mod_id, -1.0, AttributeOperation::AddMultipliedTotal),
                    ModifierLifetime::Transient,
                );
            } else {
                let _ = living.remove_attribute_modifier(
                    host,
                    "minecraft:fall_damage_multiplier",
                    &mod_id,
                );
            }
        }
        rt.last_pvp_zone.insert(uuid, fall_enabled);
    }
}

/// Extracts all logical factory state & progression belonging to `slot` in relative `[dx, y, dz]`
/// coordinates. When `drain == true`, removes all entries from live RAM and discards every
/// `ItemDisplay`/`TextDisplay` inside `slot` (zero residue on unload!).
fn extract_slot_logic_snapshot(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    island_id: &str,
    slot: SlotCoord,
    drain: bool,
) -> IslandLogicSnapshot {
    let mut progress = if drain {
        rt.island_progress.remove(island_id).unwrap_or_default()
    } else {
        rt.island_progress.get(island_id).cloned().unwrap_or_default()
    };
    progress.last_saved_unix = world_db::unix_now();

    let mut snap = IslandLogicSnapshot {
        version: island_store::LOGIC_SNAPSHOT_VERSION,
        progress,
        ..IslandLogicSnapshot::default()
    };

    for &p in &rt.persisted.electrified {
        if slot.contains_xz(p) {
            snap.electrified.push(slot.world_to_local(p));
        }
    }
    for (&p, v) in &rt.persisted.silos {
        if slot.contains_xz(p) {
            snap.silos.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, v) in &rt.persisted.sorting_filters {
        if slot.contains_xz(p) {
            snap.sorting_filters.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, v) in &rt.persisted.assembler_targets {
        if slot.contains_xz(p) {
            snap.assembler_targets.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, &v) in &rt.persisted.splitter_modes {
        if slot.contains_xz(p) {
            snap.splitter_modes.push((slot.world_to_local(p), v));
        }
    }
    for (&p, &v) in &rt.persisted.reactor_port_modes {
        if slot.contains_xz(p) {
            snap.reactor_port_modes.push((slot.world_to_local(p), v));
        }
    }
    for (&p, v) in &rt.persisted.reactors {
        if slot.contains_xz(p) {
            snap.reactors.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, v) in &rt.persisted.machine_slots {
        if slot.contains_xz(p) {
            snap.machine_slots.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, &v) in &rt.persisted.fluid_tank_stored {
        if slot.contains_xz(p) {
            snap.fluid_tank_stored.push((slot.world_to_local(p), v));
        }
    }
    for (&p, &v) in &rt.persisted.coupler_levels {
        if slot.contains_xz(p) {
            snap.coupler_levels.push((slot.world_to_local(p), v));
        }
    }
    for (&p, v) in &rt.persisted.colliders {
        if slot.contains_xz(p) {
            snap.colliders.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, v) in &rt.persisted.mob_farm_mobs {
        if slot.contains_xz(p) {
            snap.mob_farm_mobs.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, &v) in &rt.persisted.mob_farm_void {
        if slot.contains_xz(p) {
            snap.mob_farm_void.push((slot.world_to_local(p), v));
        }
    }
    for (&p, v) in &rt.persisted.synth_plants {
        if slot.contains_xz(p) {
            snap.synth_plants.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, v) in &rt.persisted.reactor_plans {
        if slot.contains_xz(p) {
            snap.reactor_plans.push((slot.world_to_local(p), v.clone()));
        }
    }
    for (&p, v) in &rt.persisted.battery_plans {
        if slot.contains_xz(p) {
            snap.battery_plans.push((slot.world_to_local(p), v.clone()));
        }
    }

    if drain {
        snap.belt_items = clear_slot_logic_state(host, rt, island_id, slot, false);
    } else {
        snap.belt_items = rt.belts.snapshot_slot_items(slot);
    }

    snap
}

/// Clears every in-memory runtime map, belt lane, hologram, tree timer, and expansion ticket
/// belonging to `slot` (`island_id`). Called both AFTER an ACID unload commit AND BEFORE injecting
/// a freshly loaded island (`P0-01`, `P0-03`, `P0-05`, `P1-08`).
fn clear_slot_logic_state(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    island_id: &str,
    slot: SlotCoord,
    remove_progress: bool,
) -> Vec<island_store::SavedBeltItem> {
    if remove_progress {
        rt.island_progress.remove(island_id);
        rt.island_name_cache.remove(island_id);
        rt.quest_hud_cache.remove(island_id);
        rt.relevant_data_marked.remove(island_id);
    }
    rt.core_charge_frac.retain(|(id, _), _| id != island_id);
    rt.core_charge_belted.retain(|(id, _), _| id != island_id);
    rt.quest_guide_cache.retain(|_, e| e.island_id != island_id);
    let drained_belts = rt.belts.drain_slot_for_unload(host, slot);
    rt.machine_anim.clear_slot(host, slot);
    rt.core_pulses.remove(&slot);
    rt.core_shape.remove(&slot);
    rt.pending_core_deliveries.remove(&slot);
    rt.holograms.clear_slot(host, slot);
    rt.trees.clear_slot(slot);
    rt.machines.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.electrified.retain(|&p| !slot.contains_xz(p));
    rt.persisted.silos.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.sorting_filters.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.assembler_targets.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.splitter_modes.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.reactor_port_modes.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.reactors.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.machine_slots.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.fluid_tank_stored.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.coupler_levels.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.colliders.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.mob_farm_mobs.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.mob_farm_void.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.synth_plants.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.reactor_plans.retain(|&p, _| !slot.contains_xz(p));
    rt.persisted.battery_plans.retain(|&p, _| !slot.contains_xz(p));
    rt.live.retain(|&p| !slot.contains_xz(p));
    rt.watered.retain(|&p| !slot.contains_xz(p));
    rt.fluid_state.retain(|&p, _| !slot.contains_xz(p));
    rt.last_pipe_visual.retain(|&p, _| !slot.contains_xz(p));
    rt.last_tank_visual.retain(|&p, _| !slot.contains_xz(p));
    rt.last_silo_visual.retain(|&p, _| !slot.contains_xz(p));
    rt.splitter_rr.retain(|&p, _| !slot.contains_xz(p));
    // Release any chunk tickets held by in-flight expansion jobs for this slot (`P0-03`)!
    let mut kept_exp = Vec::with_capacity(rt.expansion_jobs.len());
    for mut job in rt.expansion_jobs.drain(..) {
        if job.island_id == island_id || job.slot == slot {
            for t in job.active_tickets.drain(..) {
                let _ = t.release(host);
            }
        } else {
            kept_exp.push(job);
        }
    }
    rt.expansion_jobs = kept_exp;
    rt.dirty_fluid_recompute = true;
    drained_belts
}

/// Injects a previously saved relative `IslandLogicSnapshot` into live `FactoryRuntime` translated
/// to `slot`, purging any stale slot state first (`P0-01`) and applying safe capped offline catch-up.
#[allow(dead_code)]
fn inject_slot_logic_snapshot(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    island_id: &str,
    slot: SlotCoord,
    snap: IslandLogicSnapshot,
) -> Option<multiplayer::OfflineCatchupResult> {
    let _ = clear_slot_logic_state(host, rt, island_id, slot, false);
    inject_slot_logic_snapshot_without_clear(host, rt, island_id, slot, snap)
}

fn inject_slot_logic_snapshot_without_clear(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    island_id: &str,
    slot: SlotCoord,
    mut snap: IslandLogicSnapshot,
) -> Option<multiplayer::OfflineCatchupResult> {
    let now = world_db::unix_now();
    // Skip offline catchup entirely during paused StaffInspection of an offline island (`ADR-0021`)!
    let offline_secs = if !rt.slots.is_slot_inspecting(island_id)
        && snap.progress.last_saved_unix > 0
        && now > snap.progress.last_saved_unix + 60
    {
        (now - snap.progress.last_saved_unix) as u64
    } else {
        0
    };
    let mut catchup_out = None;
    if offline_secs > 0 {
        let cap = power_capacity_for_slot(rt, slot).max(snap.progress.power);
        let max_heat = snap
            .reactors
            .iter()
            .map(|(_, r)| r.heat_pct)
            .max()
            .unwrap_or(0);
        let net = snap.progress.power_net_per_sec.max(0.0);
        // D-BETA-04: Bound offline power catch-up to REAL stored fuel energy (reactor pellets +
        // passive solar panels + burner fuel) so relogging with 0 fuel NEVER prints free energy!
        let solar_count = rt
            .machines
            .iter()
            .filter(|&(p, id)| slot.contains_xz(*p) && id == "baf2:solar_panel")
            .count() as u32;
        let stored_fuel_e = estimate_offline_stored_fuel_energy(&snap, solar_count, offline_secs);
        let res = multiplayer::compute_safe_offline_catchup_bounded(
            offline_secs,
            snap.progress.power,
            cap,
            net,
            max_heat,
            Some(stored_fuel_e),
        );
        snap.progress.power = res.final_power;
        // Deduct pellets consumed by running reactors during offline catch-up (1 pellet = 60,000 E)
        let solar_e = f64::from(solar_count) * 3.0 * 0.5 * (res.effective_secs as f64);
        let reactor_e_used = (res.energy_gained - solar_e).max(0.0);
        if reactor_e_used > 0.0 {
            let mut pellets_needed = (reactor_e_used / 60_000.0).ceil() as u32;
            for (_, r) in &mut snap.reactors {
                if pellets_needed == 0 {
                    break;
                }
                if r.running && r.fuel_pellets > 0 {
                    let take = r.fuel_pellets.min(pellets_needed);
                    r.fuel_pellets -= take;
                    r.waste_stored = r.waste_stored.saturating_add(take);
                    pellets_needed -= take;
                }
            }
        }
        // Keep safe 76..=89% reactors running; only pause reactors already overheating (>= 90%)!
        for (_, r) in &mut snap.reactors {
            if r.heat_pct >= reactor::HEAT_HOT_PCT {
                r.heat_pct = res.reactor_heat_clamped;
                r.running = false;
                r.temp_c = reactor::heat_pct_to_temp_c(r.heat_pct);
            }
        }
        catchup_out = Some(res);
    }

    snap.progress.core_tier = snap.progress.core_tier.clamp(1, MAX_CORE_TIER);
    snap.progress.starwright_stage = snap.progress.starwright_stage.max(1);
    snap.progress.expanded_tier = snap.progress.expanded_tier.clamp(1, MAX_CORE_TIER);
    rt.island_progress.insert(island_id.to_owned(), snap.progress);

    for rel in snap.electrified {
        rt.persisted.electrified.insert(slot.local_to_world(rel));
    }
    for (rel, v) in snap.silos {
        rt.persisted.silos.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.sorting_filters {
        rt.persisted.sorting_filters.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.assembler_targets {
        rt.persisted.assembler_targets.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.splitter_modes {
        rt.persisted.splitter_modes.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.reactor_port_modes {
        rt.persisted.reactor_port_modes.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.reactors {
        rt.persisted.reactors.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.machine_slots {
        rt.persisted.machine_slots.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.fluid_tank_stored {
        rt.persisted.fluid_tank_stored.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.coupler_levels {
        rt.persisted.coupler_levels.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.colliders {
        rt.persisted.colliders.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.mob_farm_mobs {
        rt.persisted.mob_farm_mobs.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.mob_farm_void {
        rt.persisted.mob_farm_void.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.synth_plants {
        rt.persisted.synth_plants.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.reactor_plans {
        rt.persisted.reactor_plans.insert(slot.local_to_world(rel), v);
    }
    for (rel, v) in snap.battery_plans {
        rt.persisted.battery_plans.insert(slot.local_to_world(rel), v);
    }
    rt.belts.restore_slot_items(host, slot, &snap.belt_items);
    rt.dirty_fluid_recompute = true;
    catchup_out
}

/// Collects every tracked BAF2 machine/belt/sapling from a decoded `IslandVoxelSnapshot` so it
/// can be registered cleanly AFTER all blocks are placed (`P0-04`).
fn collect_machines_from_voxel_snapshot(
    slot: SlotCoord,
    snap: &IslandVoxelSnapshot,
) -> Vec<([i32; 3], String)> {
    let base_ids: Vec<&str> = snap
        .palette
        .iter()
        .map(|s| s.split('[').next().unwrap_or(s.as_str()))
        .collect();
    let mut out = Vec::new();
    for r in &snap.runs {
        let Some(&bid) = base_ids.get(r.block_idx as usize) else {
            continue;
        };
        if !trees::is_sapling(bid) && !is_tracked_machine(bid) {
            continue;
        }
        for dy in 0..i32::from(r.height) {
            let wp = slot.local_to_world([i32::from(r.dx), i32::from(r.y) + dy, i32::from(r.dz)]);
            out.push((wp, bid.to_owned()));
        }
    }
    out
}

fn register_collected_machines(rt: &mut FactoryRuntime, items: Vec<([i32; 3], String)>) {
    let tick = rt.tick;
    for (wp, bid) in items {
        if trees::is_sapling(&bid) {
            rt.trees.track_sapling(wp, tick);
        } else {
            rt.machines.insert(wp, bid);
        }
    }
}

static WORLD_DB: OnceLock<world_db::WorldDb> = OnceLock::new();
static SHARED_STAFF: OnceLock<staff::StaffRuntime> = OnceLock::new();
static SHARED_ADMIN_LAB: OnceLock<admin_lab::AdminLabRuntime> = OnceLock::new();
static SHARED_HISTORY: OnceLock<island_history::IslandHistoryDb> = OnceLock::new();
static SHARED_TICK_METRICS: OnceLock<Arc<rpc::TickMetrics>> = OnceLock::new();
static SHARED_ONLINE_PLAYERS: OnceLock<Arc<Mutex<HashMap<u128, (String, String)>>>> = OnceLock::new();

fn shared_staff() -> &'static staff::StaffRuntime {
    SHARED_STAFF.get_or_init(staff::StaffRuntime::default)
}

fn shared_admin_lab() -> &'static admin_lab::AdminLabRuntime {
    SHARED_ADMIN_LAB.get_or_init(admin_lab::AdminLabRuntime::default)
}

fn shared_history() -> Option<&'static island_history::IslandHistoryDb> {
    if let Some(h) = SHARED_HISTORY.get() {
        return Some(h);
    }
    let path = world_db_path().with_file_name("island_history.sqlite");
    match island_history::IslandHistoryDb::open(&path) {
        Ok(db) => Some(SHARED_HISTORY.get_or_init(|| db)),
        Err(err) => {
            log::error!(
                "baf2-server: failed to open island_history.sqlite at {}: {err}",
                path.display()
            );
            None
        }
    }
}

fn format_uuid_dashed(u: u128) -> String {
    let h = format!("{u:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

fn parse_uuid_dashed(s: &str) -> Option<u128> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

fn world_db_path() -> PathBuf {
    if let Ok(p) = std::env::var("BAF2_WORLD_DB_PATH")
        && !p.trim().is_empty()
    {
        return PathBuf::from(p);
    }
    state_path().with_file_name("baf2-world.sqlite")
}

pub(crate) fn resolved_world_dir() -> PathBuf {
    std::env::var("HORIZON_WORLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            world_db_path()
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
        })
}

fn shared_world_db() -> Option<&'static world_db::WorldDb> {
    if let Some(db) = WORLD_DB.get() {
        return Some(db);
    }
    let path = world_db_path();
    match world_db::WorldDb::open(&path) {
        Ok(db) => Some(WORLD_DB.get_or_init(|| db)),
        Err(err) => {
            log::error!(
                "baf2-server: failed to open baf2-world.sqlite at {}: {err}",
                path.display()
            );
            None
        }
    }
}

fn state_path() -> PathBuf {
    std::env::var("BAF2_STATE_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("baf2-state.json"))
}

#[allow(dead_code)]
fn load_state() -> Option<PersistedState> {
    None
}

#[allow(dead_code)]
fn save_state(_state: &PersistedState) {
    // P0-01: Per-island state is persisted exclusively in relative coordinates inside `island_state_blobs`.
}

fn parse_id(id: &str) -> Option<Identifier> {
    if let Some((ns, path)) = id.split_once(':') {
        Identifier::from_parts(ns, path).ok()
    } else {
        Identifier::from_parts("minecraft", id).ok()
    }
}

fn make_stack(host: &dyn Host, id: &str, count: u32) -> Option<ItemStack> {
    let ident = parse_id(id)?;
    let key = host.item_key(&ident)?;
    let limit = host.max_stack_size(key).unwrap_or(64).clamp(1, 64);
    ItemStack::new(key, count.clamp(1, limit))
}

/// Plays a crisp Astra one-shot sound with per-player cooldown (STRICTLY ZERO SOUND-LOOPS).
fn play_oneshot(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    sound: &str,
    vol: f32,
    pitch: f32,
) {
    let key = (player.uuid(), sound.to_owned());
    if let Some(&last) = rt.last_sound_tick.get(&key)
        && rt.tick.saturating_sub(last) < 10
    {
        return;
    }
    rt.last_sound_tick.insert(key, rt.tick);
    let pos = EntityRef::from(player)
        .position(&*host)
        .unwrap_or(HOME_POS);
    level.play_sound(host, sound, pos, SoundSource::Players, vol, pitch);
}

/// How long a completed quest's banner stays in the HUD sync: longer than the client shows it,
/// so a sync lost on the way does not lose the banner.
const QUEST_BANNER_SYNC_TICKS: u64 = 120;
/// Past this many ticks without a pass, a player was away: what they had seen done is forgotten.
const QUEST_BANNER_SEEN_GAP_TICKS: u64 = 60;

/// The completed quests of their island a player was last shown, and when.
struct QuestBannerSeen {
    island_id: String,
    tick: u64,
    done: HashSet<String>,
}

/// Plays one of the mission sounds (`baf2-mod/quest_audio.py`). They share a key and carry their
/// own loudness order, from the step to the new tier, so all play at volume 1 and pitch 1.
fn play_quest_cue(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    cue: &str,
) {
    if rt.quest_sounds_muted.contains(&player.uuid()) {
        return;
    }
    play_oneshot(host, level, rt, player, cue, 1.0, 1.0);
}

/// "New mission" is due for `player` no sooner than `ticks` from now.
fn announce_next_mission(rt: &mut FactoryRuntime, player: u128, ticks: u64) {
    let due = rt.quest_new_due.entry(player).or_insert(0);
    *due = (*due).max(rt.tick + ticks);
}

fn spawn_particle(
    host: &mut dyn ServerHost,
    level: LevelRef,
    key_fn: impl FnOnce(&ParticlePalette) -> ParticleKey,
    at: [f64; 3],
    spread: [f64; 3],
    speed: f64,
    count: i32,
) {
    if let Some(pal) = PARTICLES.get() {
        let opts = ParticleOptions::simple(key_fn(pal));
        let _ = level.send_particles(host, &opts, None, at, spread, speed, count);
    }
}

/// The same, seen from afar: sent to the players within 512 blocks whatever their particle
/// setting. For what the sky does in the Wild.
fn spawn_particle_far(
    host: &mut dyn ServerHost,
    level: LevelRef,
    key_fn: impl FnOnce(&ParticlePalette) -> ParticleKey,
    at: [f64; 3],
    spread: [f64; 3],
    speed: f64,
    count: i32,
) {
    if let Some(pal) = PARTICLES.get() {
        let opts = ParticleOptions::simple(key_fn(pal));
        let _ = level.send_particles_forced(host, &opts, None, at, spread, speed, count);
    }
}


fn grant_sandbox_kit(host: &mut dyn ServerHost, player: PlayerRef, kit_index: u8) -> &'static str {
    let items: &[(&str, u32)] = match kit_index {
        0 => &[
            ("baf2:nova_wrench", 1),
            ("baf2:pocket_terminal", 1),
            ("baf2:nova_multitool", 1),
            ("baf2:nova_blade", 1),
            ("baf2:nova_jetpack", 1),
            ("baf2:iron_hammer", 1),
            ("baf2:ore_lens", 1),
            ("baf2:vein_breaker", 1),
            ("baf2:arc_caster", 1),
            ("baf2:homing_beacon", 1),
            ("baf2:pull_charm", 1),
            ("baf2:sky_pack", 1),
            ("baf2:starbore_drill", 1),
            ("baf2:jetpack", 1),
            ("baf2:mob_cage", 2),
            ("baf2:comet_beacon", 2),
            ("baf2:nova_helmet", 1),
            ("baf2:nova_chestplate", 1),
            ("baf2:nova_leggings", 1),
            ("baf2:nova_boots", 1),
        ],
        1 => &[
            ("baf2:express_belt", 64),
            ("baf2:fast_loader", 8),
            ("baf2:express_loader", 8),
            ("baf2:dense_silo", 4),
            ("baf2:wireless_terminal", 1),
            ("baf2:electric_drill", 2),
            ("baf2:deep_drill", 2),
            ("baf2:assembler", 2),
            ("baf2:condenser", 2),
            ("baf2:synthesizer", 1),
            ("baf2:mob_farm", 1),
            ("baf2:coolant_mixer", 1),
            ("baf2:fluid_pipe", 32),
            ("baf2:fluid_tank", 4),
            ("baf2:power_coupler", 4),
            ("baf2:advanced_coupler", 4),
            ("baf2:nova_coupler", 4),
            ("baf2:battery_cell", 8),
            ("baf2:reactor_frame", 32),
            ("baf2:reactor_glass", 16),
            ("baf2:reactor_port", 4),
            ("baf2:reactor_blueprint", 4),
            ("baf2:fuel_rod", 12),
            ("baf2:graphite_block", 12),
            ("baf2:coolant_channel", 12),
            ("baf2:collider", 1),
            ("baf2:laser", 4),
            ("baf2:glow_lamp", 8),
            ("baf2:uranium_glass", 8),
        ],
        _ => &[
            ("baf2:iron_plate", 64),
            ("baf2:copper_wire", 64),
            ("baf2:steel_bar", 64),
            ("baf2:motor", 32),
            ("baf2:logic_board", 32),
            ("baf2:relay_coil", 32),
            ("baf2:heat_exchanger", 16),
            ("baf2:focus_lens", 16),
            ("baf2:machine_hull", 16),
            ("baf2:voltite_cell", 16),
            ("baf2:star_alloy", 32),
            ("baf2:glow_dust", 32),
            ("baf2:comet_core", 16),
            ("baf2:starframe", 16),
            ("baf2:uranium_fuel_rod", 32),
            ("baf2:spent_pellet", 16),
            ("baf2:plutonium_pellet", 16),
            ("baf2:cryo_cell", 16),
            ("baf2:biomass", 32),
            ("baf2:dusk_moss", 16),
            ("baf2:nova_matter", 16),
            ("baf2:isotope_shard", 16),
        ],
    };
    for &(id, qty) in items {
        give_item(host, player, id, qty);
    }
    match kit_index {
        0 => "Kit Sandbox: Nova Multitool/Jetpack/Blade, Pocket Terminal & Armure Nova!",
        1 => "Kit Sandbox: Express Belts, Dense Silos, Reacteur Fuel Rods, Collider & Lasers!",
        _ => "Kit Sandbox: Nova Matter, Glow Dust, Plutonium, Relay Coils & Star Alloys!",
    }
}

fn facing_delta(facing: &str) -> [i32; 3] {
    belts::facing_delta(facing)
}

fn left_facing(facing: &str) -> &'static str {
    match facing {
        "north" => "west",
        "west" => "south",
        "south" => "east",
        _ => "north",
    }
}

fn right_facing(facing: &str) -> &'static str {
    match facing {
        "north" => "east",
        "east" => "south",
        "south" => "west",
        _ => "north",
    }
}

fn next_facing(facing: &str) -> &'static str {
    right_facing(facing)
}

fn opposite_facing(facing: &str) -> &'static str {
    match facing {
        "north" => "south",
        "south" => "north",
        "east" => "west",
        _ => "east",
    }
}

fn short_name(id: &str) -> String {
    pretty_item_name(id)
}

fn held_main_hand(host: &dyn Host, player: PlayerRef) -> Option<(String, u32)> {
    let sel = player.selected_slot(host)? as u32;
    let slots = player.inventory_slots(host)?;
    slots
        .into_iter()
        .find(|(s, _)| *s == sel)
        .map(|(_, st)| (st.item().id(host), st.count()))
}

#[allow(dead_code)]
fn player_slot_stack(host: &dyn Host, player: PlayerRef, target_slot: u32) -> Option<ItemStack> {
    let slots = player.inventory_slots(host)?;
    slots
        .into_iter()
        .find(|(s, _)| *s == target_slot)
        .map(|(_, st)| st)
}

fn count_item_in_inventory(host: &dyn Host, player: PlayerRef, target_id: &str) -> u32 {
    count_in_inventory(host, player, target_id, |_| true)
}

/// How many of `target_id` a player carries that are as good as new: what a silo or a trade takes.
fn count_unworn_in_inventory(host: &dyn Host, player: PlayerRef, target_id: &str) -> u32 {
    count_in_inventory(host, player, target_id, |stack| !gear::is_worn(stack))
}

fn count_in_inventory(
    host: &dyn Host,
    player: PlayerRef,
    target_id: &str,
    counts: fn(&ItemStack) -> bool,
) -> u32 {
    player
        .inventory_slots(host)
        .unwrap_or_default()
        .iter()
        .filter(|(_, stack)| stack.item().id(host) == target_id && counts(stack))
        .fold(0, |total, (_, stack)| total.saturating_add(stack.count()))
}

fn consume_items_from_inventory(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    target_id: &str,
    need: u32,
) -> u32 {
    take_from_inventory(host, player, target_id, need, |_| true)
}

/// Takes up to `need` of `target_id`, leaving the worn ones where they are.
fn consume_unworn_from_inventory(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    target_id: &str,
    need: u32,
) -> u32 {
    take_from_inventory(host, player, target_id, need, |stack| !gear::is_worn(stack))
}

fn take_from_inventory(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    target_id: &str,
    mut need: u32,
    takes: fn(&ItemStack) -> bool,
) -> u32 {
    let initial = need;
    let Some(slots) = player.inventory_slots(&*host) else {
        return 0;
    };
    for (slot, stack) in slots {
        if need == 0 {
            break;
        }
        if stack.item().id(&*host) != target_id || !takes(&stack) {
            continue;
        }
        let take = stack.count().min(need);
        if player.set_inventory_slot(host, slot, stack.shrink(take)).is_err() {
            break;
        }
        need -= take;
    }
    initial - need
}

/// Takes a use of a teleport beacon at `tick`: true when it is a new press. A held button sends a
/// use every four ticks, and so does one the client missed the release of while the world loaded:
/// one press is one trip, for as long as it lasts.
fn press_beacon(held_until: &mut HashMap<u128, u64>, player: u128, tick: u64) -> bool {
    /// Uses closer than this are one press.
    const HELD_TICKS: u64 = 10;
    /// Time for the world to load after a trip, while the client sends nothing.
    const TRIP_TICKS: u64 = 60;
    let until = held_until.entry(player).or_insert(0);
    if tick < *until {
        *until = (*until).max(tick + HELD_TICKS);
        return false;
    }
    *until = tick + TRIP_TICKS;
    true
}

/// How many more of `item_id` the inventory of a player takes.
fn room_in_inventory(host: &dyn Host, player: PlayerRef, item_id: &str) -> u32 {
    const MAIN_SLOTS: u32 = 36;
    let max_stack = native_slots::item_max_stack_size(host, item_id);
    let Some(slots) = player.inventory_slots(host) else {
        return 0;
    };
    let (mut taken, mut room) = (0, 0);
    for (_, stack) in slots.iter().filter(|(slot, _)| *slot < MAIN_SLOTS) {
        taken += 1;
        if stack.item().id(host) == item_id {
            room += max_stack.saturating_sub(stack.count());
        }
    }
    room + MAIN_SLOTS.saturating_sub(taken) * max_stack
}

/// Checks whether a player's 36 main inventory slots can accept ALL items in `needed` simultaneously
/// without any partial drop or overflow (`P0-16` atomic recovery-chest pre-validation).
fn has_inventory_room_for_batch(
    host: &dyn Host,
    player: PlayerRef,
    needed: &BTreeMap<&str, u32>,
) -> bool {
    const MAIN_SLOTS: u32 = 36;
    let Some(slots) = player.inventory_slots(host) else {
        return false;
    };
    let mut taken_slots = 0u32;
    let mut partial_room: HashMap<String, u32> = HashMap::new();
    for (_, stack) in slots.iter().filter(|(slot, _)| *slot < MAIN_SLOTS) {
        taken_slots += 1;
        let id = stack.item().id(host);
        let max_stack = native_slots::item_max_stack_size(host, &id).max(1);
        let rem = max_stack.saturating_sub(stack.count());
        if rem > 0 {
            *partial_room.entry(id).or_insert(0) += rem;
        }
    }
    let mut free_slots = MAIN_SLOTS.saturating_sub(taken_slots);
    for (&item_id, &qty) in needed {
        if qty == 0 {
            continue;
        }
        let existing_room = partial_room.get(item_id).copied().unwrap_or(0);
        if qty <= existing_room {
            continue;
        }
        let leftover = qty - existing_room;
        let max_stack = native_slots::item_max_stack_size(host, item_id).max(1);
        let slots_needed = leftover.div_ceil(max_stack);
        if slots_needed > free_slots {
            return false;
        }
        free_slots -= slots_needed;
    }
    true
}

/// The item a player holds on the cursor of the window they have open.
fn cursor_item(host: &dyn Host, player: PlayerRef) -> Option<String> {
    let carried = player.container_menu(host)?.carried(host)??;
    Some(carried.item().id(host))
}

/// Takes one item off the cursor of the window a player has open.
fn take_one_from_cursor(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    let Some(cursor) = player.container_menu(&*host).map(|menu| menu.cursor()) else {
        return false;
    };
    let Some(resource) = cursor.resource(host) else {
        return false;
    };
    let took: Result<u32, ()> =
        host.transaction(|host, tx| Ok(cursor.extract(host, tx, &resource, 1)));
    took == Ok(1)
}

fn consume_one_from_selected_slot(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    let Some(sel) = player.selected_slot(&*host) else {
        return false;
    };
    let Some(slots) = player.inventory_slots(&*host) else {
        return false;
    };
    for (slot, stack) in slots {
        if slot as usize == sel {
            let next = stack.shrink(1);
            return player.set_inventory_slot(host, slot, next).is_ok();
        }
    }
    false
}

fn give_item(host: &mut dyn ServerHost, player: PlayerRef, item_id: &str, mut count: u32) -> bool {
    let max_stack = native_slots::item_max_stack_size(&*host, item_id);
    let mut ok = true;
    while count > 0 {
        let chunk = count.min(max_stack);
        if let Some(stack) = make_stack(&*host, item_id, chunk) {
            if player.give_stack(host, stack.clone()).is_err() {
                // Fallback: drop at player's feet in their active level or store in Recovery Chest so
                // ZERO items are ever lost on full inventory / dead player / provenance refusal (`P1-20`).
                let dropped = EntityRef::from(player)
                    .level(&*host)
                    .zip(EntityRef::from(player).position(&*host))
                    .is_some_and(|(lvl, ppos)| {
                        lvl.spawn_item(host, ppos[0], ppos[1] + 0.25, ppos[2], stack, 0)
                            .is_ok()
                    });
                if !dropped {
                    if let Some(db) = shared_world_db() {
                        let active_island = SHARED_ONLINE_PLAYERS
                            .get()
                            .and_then(|m| m.lock().ok())
                            .and_then(|m| m.get(&player.uuid()).map(|(_, iid)| iid.clone()))
                            .filter(|s| !s.is_empty());
                        let _ = db.insert_recovery_item(
                            &format_uuid_dashed(player.uuid()),
                            "overflow_refund",
                            item_id,
                            chunk,
                            active_island.as_deref(),
                        );
                    } else {
                        ok = false;
                        break;
                    }
                }
            }
        } else {
            return false;
        }
        count -= chunk;
    }
    ok
}

/// Closes any open modal or native machine menu for EVERY player currently viewing `pos` (`P1-20`).
fn close_block_viewers_at(host: &mut dyn ServerHost, rt: &mut FactoryRuntime, pos: [i32; 3]) {
    let viewers: Vec<u128> = rt
        .open_modals
        .iter()
        .filter(|(_, m)| m.pos == pos)
        .map(|(&u, _)| u)
        .chain(
            rt.open_machine_pos
                .iter()
                .filter(|&(_, &p)| p == pos)
                .map(|(&u, _)| u),
        )
        .collect();
    for uid in viewers {
        host.close_menu(uid);
        rt.open_modals.remove(&uid);
        rt.open_machine_pos.remove(&uid);
    }
}

// Runtime-only feedback. Scheduling replaces an older pulse on this island.
// No persistence, ambient sound, forced particles or recurring timer at rest.
struct CorePulse {
    island: String,
    start: u64,
    tier: u32,
}

/// Keep the physical and logical changes in the same server tick. A failed
/// physical commit must not transfer runtime ownership or publish a report.
pub(crate) fn evolve_homestead_core_with_relocation(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    origin: [i32; 3],
    tier: u32,
) -> usize {
    let slot = SlotCoord::from_world_xz(origin[0], origin[2]);
    let Some(growth) = world_gen::plan_growth(host, level, origin, tier, |p| {
        core_links::occupied(rt, p)
    }) else {
        log::warn!("Core geometry update deferred at {origin:?}");
        return 0;
    };
    let links = core_links::capture(host, level, &growth.moved);
    if !growth.commit(host, level) {
        log::warn!("Core relocation cancelled at {origin:?} after failed readback");
        return 0;
    }
    let shape = growth.shape;
    let moved = growth.moved;
    rt.core_shape.insert(slot, shape);
    if shape < tier {
        log::info!("Core decorative growth limited to {shape}/{tier} by un-relocatable blocks");
    }
    if moved.is_empty() {
        return 0;
    }

    let mut had_nuclear = false;
    let mut moved_silos: Vec<[i32; 3]> = Vec::new();

    for entry in &moved {
        let src = entry.src;
        let dst = entry.dst;
        close_block_viewers_at(host, rt, src);

        if let Some(bid) = rt.machines.remove(&src) {
            rt.machines.insert(dst, bid);
        }
        if rt.persisted.electrified.remove(&src) {
            rt.persisted.electrified.insert(dst);
        }
        if let Some(s) = rt.persisted.silos.remove(&src) {
            rt.persisted.silos.insert(dst, s);
            moved_silos.push(dst);
        }
        if let Some(v) = rt.persisted.sorting_filters.remove(&src) {
            rt.persisted.sorting_filters.insert(dst, v);
        }
        if let Some(v) = rt.persisted.assembler_targets.remove(&src) {
            rt.persisted.assembler_targets.insert(dst, v);
        }
        if let Some(v) = rt.persisted.splitter_modes.remove(&src) {
            rt.persisted.splitter_modes.insert(dst, v);
        }
        if let Some(v) = rt.persisted.reactor_port_modes.remove(&src) {
            rt.persisted.reactor_port_modes.insert(dst, v);
            had_nuclear = true;
        }
        if let Some(v) = rt.persisted.reactors.remove(&src) {
            rt.persisted.reactors.insert(dst, v);
            had_nuclear = true;
        }
        if let Some(v) = rt.persisted.machine_slots.remove(&src) {
            rt.persisted.machine_slots.insert(dst, v);
        }
        if let Some(v) = rt.persisted.fluid_tank_stored.remove(&src) {
            rt.persisted.fluid_tank_stored.insert(dst, v);
        }
        if let Some(v) = rt.persisted.coupler_levels.remove(&src) {
            rt.persisted.coupler_levels.insert(dst, v);
        }
        if let Some(v) = rt.persisted.colliders.remove(&src) {
            rt.persisted.colliders.insert(dst, v);
        }
        if let Some(v) = rt.persisted.mob_farm_mobs.remove(&src) {
            rt.persisted.mob_farm_mobs.insert(dst, v);
        }
        if let Some(v) = rt.persisted.mob_farm_void.remove(&src) {
            rt.persisted.mob_farm_void.insert(dst, v);
        }
        if let Some(v) = rt.persisted.synth_plants.remove(&src) {
            rt.persisted.synth_plants.insert(dst, v);
        }
        if let Some(v) = rt.persisted.reactor_plans.remove(&src) {
            rt.persisted.reactor_plans.insert(dst, v);
            had_nuclear = true;
        }
        if let Some(v) = rt.persisted.battery_plans.remove(&src) {
            rt.persisted.battery_plans.insert(dst, v);
        }

        // Preserve live transient machine state (active burner fuel, pending outputs, seeds, etc.)
        if let Some(v) = rt.live.burning.remove(&src) {
            rt.live.burning.insert(dst, v);
        }
        if let Some(v) = rt.live.seeds.remove(&src) {
            rt.live.seeds.insert(dst, v);
        }
        if let Some(v) = rt.live.loader_credit.remove(&src) {
            rt.live.loader_credit.insert(dst, v);
        }
        if rt.live.pending_outputs.remove(&src) {
            rt.live.pending_outputs.insert(dst);
        }
        if rt.live.coil_due.remove(&src) {
            rt.live.coil_due.insert(dst);
        }
        rt.live.visuals.remove(&src);
        rt.live.draw_per_s.remove(&src);
        rt.live.forge_deliveries.remove(&src);
        rt.live.water_want.remove(&src);
        rt.live.water_short.remove(&src);
        rt.live.makers_busy.remove(&src);
        rt.live.makers_unpowered.remove(&src);
        rt.live.mixers_running.remove(&src);
        rt.live.mixers_blocked.remove(&src);
        rt.live.mixers_full_reactor.remove(&src);

        rt.belts.relocate_tile(host, src, dst);
        rt.trees.relocate(src, dst);
        if reactor::is_nuclear_block(&entry.block_id) {
            had_nuclear = true;
        }

        rt.holograms.remove(host, src);
        rt.watered.remove(&src);
        rt.fluid_state.remove(&src);
        rt.last_pipe_visual.remove(&src);
        rt.last_tank_visual.remove(&src);
        rt.last_silo_visual.remove(&src);
        if let Some(rr) = rt.splitter_rr.remove(&src) {
            rt.splitter_rr.insert(dst, rr);
        }
    }

    if had_nuclear {
        rt.reactor_detect_cache.clear();
    }
    for silo_pos in moved_silos {
        sync_silo_visual(host, level, rt, silo_pos);
    }
    for entry in &moved {
        // Relocation is not a new placement. Never pivot the player's output
        // or auto-connect an unrelated belt at its new location.
        refresh_belt_shapes(host, level, entry.src, None);
        refresh_belt_shapes(host, level, entry.dst, None);
    }
    recompute_fluid_networks(host, level, rt, 0.0);
    rt.slot_stats_tick = 0;
    rt.dirty = true;

    let count = moved.len();
    let report = core_links::report(host, level, origin, tier, &moved, links);
    let broken = report.links.len();
    if let Some(progress) = rt.slot_progress_mut(slot) {
        progress.core_moves = Some(report.into());
    }
    for p in host.players().server_players() {
        if rt.try_slot_for_player(p.uuid()) == Some(slot) {
            let msg = if rt.player_is_french.get(&p.uuid()).copied().unwrap_or(true) {
                format!("Cœur · Blocs déplacés {count} · Raccords à refaire {broken}. Ouvrez le Cœur puis Raccords.")
            } else {
                format!("Core · Blocks moved {count} · Links to reconnect {broken}. Open the Core and select Connections.")
            };
            let _ = p.tell(host, Text::literal(msg));
        }
    }
    count
}

fn start_core_pulse(rt: &mut FactoryRuntime, slot: SlotCoord, tier: u32) {
    if let Some(island) = rt.slots.island_at_slot(slot) {
        rt.core_pulses.insert(
            slot,
            CorePulse {
                island: island.to_owned(),
                // advance_core_pulses runs just after incrementing the tick.
                start: rt.tick.saturating_add(1),
                tier: rt.core_shape.get(&slot).copied().unwrap_or(tier),
            },
        );
    }
}

// One wave in 25 ticks, ending on the seed. Always below the tier's top.
fn core_light_step(tier: u32, elapsed: u64) -> Option<(f64, f64, bool)> {
    if elapsed > 24 || !elapsed.is_multiple_of(3) {
        return None;
    }
    let s = elapsed as f64 / 24.;
    let peak = match tier {
        1..=2 => 1.9,
        3 => 3.0,
        4..=5 => 3.45,
        6..=7 => 3.8,
        8..=10 => 4.06,
        11..=13 => 4.3,
        _ => 4.5,
    };
    let height = 1.12 + (peak - 1.12) * (s * s * (3. - 2. * s));
    let radius = (1.03 - 0.44 * s) + 0.20 * (s * std::f64::consts::PI).sin();
    Some((height, radius, elapsed == 24))
}

fn advance_core_pulses(host: &mut dyn ServerHost, level: LevelRef, rt: &mut FactoryRuntime) {
    if rt.core_pulses.is_empty() {
        return;
    }
    let now = rt.tick;
    let slots = &rt.slots;
    rt.core_pulses.retain(|slot, event| {
        let elapsed = now.saturating_sub(event.start);
        if elapsed > 24
            || slots.island_at_slot(*slot) != Some(event.island.as_str())
            || !slots.is_slot_strictly_active(*slot)
        {
            return false;
        }
        if let Some((height, radius, finish)) = core_light_step(event.tier, elapsed) {
            let [x, y, z] = slot.anchor();
            let at = [x as f64 + 0.5, y as f64 + height, z as f64 + 0.5];
            for sign in [-1., 1.] {
                let phase =
                    elapsed as f64 * std::f64::consts::PI / 24. + std::f64::consts::FRAC_PI_4;
                let (s, c) = phase.sin_cos();
                spawn_particle(
                    host,
                    level,
                    |p| p.electric_spark,
                    [at[0] + radius * sign * c, at[1], at[2] + radius * sign * s],
                    [0.035, 0.06, 0.035],
                    0.01,
                    2,
                );
            }
            if finish {
                spawn_particle(host, level, |p| p.flame, at, [0.39, 0.23, 0.39], 0.008, 6);
                return false;
            }
        }
        true
    });
}

// Personal sound instead of a broadcast per member. Co-op must not multiply
// the volume or leak a cue to a player who has muted their missions.
fn core_cue(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    cue: &str,
    volume: f32,
) {
    let uid = player.uuid();
    if rt.quest_sounds_muted.contains(&uid) {
        return;
    }
    let key = (uid, cue.to_owned());
    if rt
        .last_sound_tick
        .get(&key)
        .is_some_and(|&last| rt.tick.saturating_sub(last) < 20)
    {
        return;
    }
    rt.last_sound_tick.insert(key, rt.tick);
    let _ = player.play_sound(host, cue, SoundSource::Players, volume, 1.0);
}

/// Closes open modals/menus for EVERY player viewing any block inside `[min_pos..=max_pos]` (`P1-20`).
fn close_block_viewers_in_box(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    min_pos: [i32; 3],
    max_pos: [i32; 3],
) {
    let in_box = |p: [i32; 3]| {
        (min_pos[0]..=max_pos[0]).contains(&p[0])
            && (min_pos[1]..=max_pos[1]).contains(&p[1])
            && (min_pos[2]..=max_pos[2]).contains(&p[2])
    };
    let viewers: Vec<u128> = rt
        .open_modals
        .iter()
        .filter(|(_, m)| in_box(m.pos))
        .map(|(&u, _)| u)
        .chain(
            rt.open_machine_pos
                .iter()
                .filter(|&(_, &p)| in_box(p))
                .map(|(&u, _)| u),
        )
        .collect();
    for uid in viewers {
        host.close_menu(uid);
        rt.open_modals.remove(&uid);
        rt.open_machine_pos.remove(&uid);
    }
}

/// Refunds any buffered inputs/output inside a Particle Collider at `pos` (`P1-20`).
fn refund_collider_contents(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
) {
    if let Some(col) = rt.persisted.colliders.remove(&pos) {
        if col.star_alloy > 0 {
            give_item(host, player, "baf2:star_alloy", col.star_alloy);
        }
        if col.glow_dust > 0 {
            give_item(host, player, "baf2:glow_dust", col.glow_dust);
        }
        if col.nova_out > 0 {
            give_item(host, player, "baf2:nova_matter", col.nova_out);
        }
    }
}

/// Authentic minimal 0% Fresh Island starter kit (zero pre-built machines!).
fn grant_starter_kit(host: &mut dyn ServerHost, player: PlayerRef) {
    for &(id, qty) in STARTER_KIT {
        give_item(host, player, id, qty);
    }
}

/// What a new player starts with. It must complete no quest by itself (a test in `quests.rs`
/// checks it): a quest asks for something the player does.
/// A Guest's merge takes one kit off what it recovers (`multiplayer::filter_non_starter_items`).
pub(crate) const STARTER_KIT: &[(&str, u32)] = &[
    ("minecraft:iron_pickaxe", 1),
    ("minecraft:stone_axe", 1),
    ("baf2:wrench", 1),
    ("minecraft:oak_log", 8),
    ("minecraft:cobblestone", 16),
    ("minecraft:coal", 8),
    ("minecraft:iron_ingot", 8),
];

fn is_tracked_machine(block_id: &str) -> bool {
    block_id.starts_with("baf2:")
        && !block_id.starts_with("baf2:workshop_")
        && !matches!(
            block_id,
            "baf2:scaffolding"
                | "baf2:voltite_block"
                | "baf2:uranium_block"
                | "baf2:voltite_ore"
                | "baf2:uranium_ore"
                | "baf2:comet_ore"
                | "baf2:comet_heart"
                | "baf2:isotope_comet_block"
                | "baf2:dusk_moss_stone"
        )
        && !recipes::is_deposit_block(block_id)
}

#[allow(dead_code)]
fn scan_island_machines(host: &dyn Host, level: LevelRef, rt: &mut FactoryRuntime) {
    rt.live.draw_per_s.clear();
    rt.live.visuals.clear();
    rt.machines.clear();
    let active_slots = rt.slots.all_active_slots();
    for (_, slot) in active_slots {
        let (min_x, max_x, min_z, max_z) = slot.bounds_xz();
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                for y in 60..=112 {
                    if let Some(key) = level.block(host, [x, y, z]) {
                        let id = key.id(host);
                        if is_tracked_machine(&id) {
                            rt.machines.insert([x, y, z], id);
                        }
                    }
                }
            }
        }
    }
}

fn is_corner_belt_block(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:conveyor_belt" | "baf2:fast_belt" | "baf2:express_belt"
    )
}

/// All logistics transport blocks whose placement direction MUST point AWAY from the player
/// (exact opposite of vanilla Furnace facing-toward-player orientation!).
fn is_forward_placed_logistics(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:conveyor_belt"
            | "baf2:fast_belt"
            | "baf2:express_belt"
            | "baf2:belt_lift"
            | "baf2:belt_drop"
            | "baf2:belt_tunnel"
            | "baf2:splitter"
            | "baf2:sorting_gate"
            | "baf2:belt_loader"
            | "baf2:fast_loader"
            | "baf2:express_loader"
    )
}

fn facing_left_dir(facing: &str) -> &'static str {
    match facing {
        "north" => "west",
        "east" => "north",
        "south" => "east",
        _ => "south",
    }
}

fn facing_right_dir(facing: &str) -> &'static str {
    match facing {
        "north" => "east",
        "east" => "south",
        "south" => "west",
        _ => "north",
    }
}

fn dir_between(from: [i32; 3], to: [i32; 3]) -> Option<&'static str> {
    if from[1] != to[1] {
        return None;
    }
    match (to[0] - from[0], to[2] - from[2]) {
        (0, -1) => Some("north"),
        (0, 1) => Some("south"),
        (1, 0) => Some("east"),
        (-1, 0) => Some("west"),
        _ => None,
    }
}

/// True if the block at `neighbor_pos` (OR a `baf2:belt_lift` one block directly below `neighbor_pos`)
/// is a belt or directional BAF2 block whose output `facing` points directly into `target_pos`.
fn block_feeds_into(
    host: &dyn Host,
    level: LevelRef,
    neighbor_pos: [i32; 3],
    target_pos: [i32; 3],
    ignore_pos: Option<[i32; 3]>,
) -> bool {
    if !border_guard::same_slot_xz(neighbor_pos, target_pos) {
        return false;
    }
    let [x, y, z] = neighbor_pos;
    [neighbor_pos, [x, y - 1, z], [x, y + 1, z]].into_iter().any(|from| {
        Some(from) != ignore_pos && core_links::feeds(host, level, from, target_pos)
    })
}

/// Recomputes the `turn` property (`straight | left | right` + connected `_run`) of a single conveyor belt tile
/// based on its `facing` and adjacent feeder blocks (same plane + rising `belt_lift` below).
pub(crate) fn sync_belt_shape(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    ignore_pos: Option<[i32; 3]>,
) {
    if ignore_pos == Some(pos) {
        return;
    }
    let Some(key) = level.block(&*host, pos) else {
        return;
    };
    let bid = key.id(&*host);
    if !is_corner_belt_block(&bid) {
        return;
    }
    let Some(facing) = level.block_property(&*host, pos, "facing") else {
        return;
    };
    let cur_turn = level
        .block_property(&*host, pos, "turn")
        .unwrap_or_else(|| "straight".to_owned());

    let back_d = facing_delta(opposite_facing(&facing));
    let left_d = facing_delta(facing_left_dir(&facing));
    let right_d = facing_delta(facing_right_dir(&facing));

    let back_pos = [pos[0] + back_d[0], pos[1], pos[2] + back_d[2]];
    let left_pos = [pos[0] + left_d[0], pos[1], pos[2] + left_d[2]];
    let right_pos = [pos[0] + right_d[0], pos[1], pos[2] + right_d[2]];

    let back_feeds = block_feeds_into(&*host, level, back_pos, pos, ignore_pos);
    let left_feeds = block_feeds_into(&*host, level, left_pos, pos, ignore_pos);
    let right_feeds = block_feeds_into(&*host, level, right_pos, pos, ignore_pos);

    let desired_turn = if back_feeds {
        "straight"
    } else if left_feeds && !right_feeds {
        "left"
    } else if right_feeds && !left_feeds {
        "right"
    } else {
        "straight"
    };

    let output = belts::next_belt_pos(&*host, level, pos, &bid, &facing);
    let connected = (back_feeds || left_feeds || right_feeds)
        && Some(output) != ignore_pos
        && border_guard::same_slot_xz(pos, output)
        && core_links::accepts(host, level, output, &facing);
    let desired_turn = match (connected, desired_turn) {
        (true, "right") => "right_run",
        (true, "left") => "left_run",
        (true, _) => "straight_run",
        _ => desired_turn,
    };

    if desired_turn != cur_turn {
        let state_str = format!("{bid}[facing={facing},turn={desired_turn}]");
        if let Some(st) = host.block_state_id(&state_str) {
            let _ = level.set_block(
                host,
                pos,
                st,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
            );
        }
    }
}

/// If a newly placed belt at `new_pos` (facing `new_facing`) sits immediately downstream of a
/// perpendicular dead-end belt at `pivot = new_pos - delta(new_facing)`, bend `pivot` seamlessly
/// into an L-corner feeding `new_pos`!
fn auto_curve_dead_end_behind(host: &mut dyn ServerHost, level: LevelRef, new_pos: [i32; 3]) {
    let Some(new_key) = level.block(&*host, new_pos) else {
        return;
    };
    let new_bid = new_key.id(&*host);
    if !is_corner_belt_block(&new_bid) {
        return;
    }
    let Some(new_facing) = level.block_property(&*host, new_pos, "facing") else {
        return;
    };
    let back_d = facing_delta(opposite_facing(&new_facing));
    let pivot = [new_pos[0] + back_d[0], new_pos[1], new_pos[2] + back_d[2]];
    if !border_guard::same_slot_xz(new_pos, pivot) {
        return;
    }
    let Some(piv_key) = level.block(&*host, pivot) else {
        return;
    };
    let piv_bid = piv_key.id(&*host);
    if !is_corner_belt_block(&piv_bid) {
        return;
    }
    let Some(piv_facing) = level.block_property(&*host, pivot, "facing") else {
        return;
    };
    // Only bend perpendicular dead-end belts (e.g. `east` dead-end turning into newly placed `north` belt)
    let [pdx, _, pdz] = facing_delta(&piv_facing);
    let [ndx, _, ndz] = facing_delta(&new_facing);
    if pdx * ndx + pdz * ndz != 0 {
        return;
    }
    // Never redirect if `pivot` already feeds a BAF2 block straight ahead!
    let piv_fwd = [pivot[0] + pdx, pivot[1], pivot[2] + pdz];
    let fwd_occupied = level
        .block(&*host, piv_fwd)
        .is_some_and(|k| k.id(&*host).starts_with("baf2:"));
    if fwd_occupied {
        return;
    }
    // Pivot must have a feeder behind it so it forms a true continuous 90-degree corner
    let piv_back_d = facing_delta(opposite_facing(&piv_facing));
    let piv_back = [pivot[0] + piv_back_d[0], pivot[1], pivot[2] + piv_back_d[2]];
    if !block_feeds_into(&*host, level, piv_back, pivot, None) {
        return;
    }
    if dir_between(pivot, new_pos) == Some(new_facing.as_str()) {
        let state_str = format!("{piv_bid}[facing={new_facing},turn=straight]");
        if let Some(st) = host.block_state_id(&state_str) {
            let _ = level.set_block(
                host,
                pivot,
                st,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
            );
        }
        sync_belt_shape(host, level, pivot, None);
    }
}

/// If a newly placed belt `pos` (facing `F`) bridges an incoming feeder behind it (`pos - delta(F)`)
/// and EXACTLY ONE perpendicular outgoing belt on its left/right flank facing AWAY from `pos`
/// (with `pos`'s own straight-ahead exit empty), automatically pivot `pos` to complete the L-corner!
fn auto_bridge_corner_at(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(key) = level.block(&*host, pos) else {
        return;
    };
    let bid = key.id(&*host);
    if !is_corner_belt_block(&bid) {
        return;
    }
    let Some(facing) = level.block_property(&*host, pos, "facing") else {
        return;
    };
    let fwd_d = facing_delta(&facing);
    let fwd_pos = [pos[0] + fwd_d[0], pos[1], pos[2] + fwd_d[2]];
    if level
        .block(&*host, fwd_pos)
        .is_some_and(|k| k.id(&*host).starts_with("baf2:"))
    {
        return;
    }
    let back_d = facing_delta(opposite_facing(&facing));
    let back_pos = [pos[0] + back_d[0], pos[1], pos[2] + back_d[2]];
    if !block_feeds_into(&*host, level, back_pos, pos, None) {
        return;
    }
    let left_dir = facing_left_dir(&facing);
    let right_dir = facing_right_dir(&facing);
    let is_outgoing_belt = |dir: &str| -> bool {
        let d = facing_delta(dir);
        let npos = [pos[0] + d[0], pos[1], pos[2] + d[2]];
        if !border_guard::same_slot_xz(pos, npos) {
            return false;
        }
        level.block(&*host, npos).is_some_and(|k| {
            let nid = k.id(&*host);
            recipes::is_belt_block(&nid)
                && level.block_property(&*host, npos, "facing").as_deref() == Some(dir)
        })
    };
    let left_out = is_outgoing_belt(left_dir);
    let right_out = is_outgoing_belt(right_dir);
    let new_exit = match (left_out, right_out) {
        (true, false) => Some(left_dir),
        (false, true) => Some(right_dir),
        _ => None,
    };
    if let Some(exit_dir) = new_exit {
        let state_str = format!("{bid}[facing={exit_dir},turn=straight]");
        if let Some(st) = host.block_state_id(&state_str) {
            let _ = level.set_block(
                host,
                pos,
                st,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
            );
        }
    }
}

fn sync_belt_and_neighbors(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    ignore_pos: Option<[i32; 3]>,
) {
    if ignore_pos.is_none() {
        auto_curve_dead_end_behind(host, level, pos);
        auto_bridge_corner_at(host, level, pos);
    }
    refresh_belt_shapes(host, level, pos, ignore_pos);
}

fn refresh_belt_shapes(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    ignore_pos: Option<[i32; 3]>,
) {
    sync_belt_shape(host, level, pos, ignore_pos);
    for d in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
        let n_same = [pos[0] + d[0], pos[1], pos[2] + d[2]];
        if border_guard::same_slot_xz(pos, n_same) {
            sync_belt_shape(host, level, n_same, ignore_pos);
            // A lift can feed the floor above and a drop the one below.
            for dy in [-1, 1] {
                sync_belt_shape(host, level, [n_same[0], pos[1] + dy, n_same[2]], ignore_pos);
            }
        }
    }
}


pub(crate) fn power_capacity_for_slot(rt: &FactoryRuntime, slot: SlotCoord) -> f64 {
    if rt.slot_stats_tick > 0 && rt.tick.saturating_sub(rt.slot_stats_tick) <= 25 {
        return rt.slot_power_caps.get(&slot).copied().unwrap_or(4_000.0);
    }
    // Base Core = 4,000, Charge Vault = +8,000 each
    let mut cap = 4_000.0;
    let mut battery_cells: HashSet<[i32; 3]> = HashSet::new();
    for (&pos, id) in &rt.machines {
        if !slot.contains_xz(pos) {
            continue;
        }
        match id.as_str() {
            "baf2:charge_vault" => cap += 8_000.0,
            "baf2:battery_cell" => {
                battery_cells.insert(pos);
            }
            _ => {}
        }
    }
    // Group contiguous Battery Cell multiblocks (2x2x2..12x12x12 scaling formula)
    let mut visited: HashSet<[i32; 3]> = HashSet::new();
    for &seed in &battery_cells {
        if !visited.insert(seed) {
            continue;
        }
        let mut q = VecDeque::new();
        q.push_back(seed);
        let mut min_p = seed;
        let mut max_p = seed;
        let mut count = 0u32;
        while let Some(cur) = q.pop_front() {
            count += 1;
            for i in 0..3 {
                min_p[i] = min_p[i].min(cur[i]);
                max_p[i] = max_p[i].max(cur[i]);
            }
            for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
                let n = [cur[0] + d[0], cur[1] + d[1], cur[2] + d[2]];
                if battery_cells.contains(&n) && visited.insert(n) {
                    q.push_back(n);
                }
            }
        }
        let w = (max_p[0] - min_p[0] + 1) as u32;
        let h = (max_p[1] - min_p[1] + 1) as u32;
        let d = (max_p[2] - min_p[2] + 1) as u32;
        if w >= 2 && h >= 2 && d >= 2 && w <= 12 && h <= 12 && d <= 12 && count == w * h * d {
            cap += battery_multiblock_capacity(w, h, d) as f64;
        }
    }
    cap
}

pub(crate) fn slot_power_get(rt: &FactoryRuntime, slot: SlotCoord) -> f64 {
    rt.slots
        .island_at_slot(slot)
        .and_then(|id| rt.island_progress.get(id))
        .map(|p| p.power)
        .unwrap_or(0.0)
}

pub(crate) fn slot_power_net(rt: &FactoryRuntime, slot: SlotCoord) -> f64 {
    rt.slots
        .island_at_slot(slot)
        .and_then(|id| rt.island_progress.get(id))
        .map(|p| p.power_net_per_sec)
        .unwrap_or(0.0)
}

fn slot_power_set(rt: &mut FactoryRuntime, slot: SlotCoord, val: f64) {
    if let Some(p) = rt.slot_progress_mut(slot) {
        p.power = val.max(0.0);
    }
}

fn next_tier_spec(tier: u32) -> Option<&'static recipes::CoreTierSpec> {
    recipes::CORE_TIERS.iter().find(|s| s.tier == tier + 1)
}

fn current_tier_spec(tier: u32) -> &'static recipes::CoreTierSpec {
    recipes::CORE_TIERS
        .iter()
        .find(|s| s.tier == tier)
        .unwrap_or(&recipes::CORE_TIERS[0])
}

fn count_machines_and_belts_for_slot(rt: &FactoryRuntime, slot: SlotCoord) -> (u32, u32) {
    if rt.slot_stats_tick > 0 && rt.tick.saturating_sub(rt.slot_stats_tick) <= 25 {
        return rt.slot_machine_counts.get(&slot).copied().unwrap_or((0, 0));
    }
    let mut machines = 0u32;
    let mut belts = 0u32;
    for (&pos, id) in &rt.machines {
        if !slot.contains_xz(pos) {
            continue;
        }
        if recipes::is_belt_block(id) {
            belts += 1;
        } else {
            machines += 1;
        }
    }
    (machines, belts)
}

fn count_storage_for_slot(rt: &FactoryRuntime, slot: SlotCoord) -> u32 {
    rt.machines
        .iter()
        .filter(|&(pos, id)| slot.contains_xz(*pos) && security::is_storage_cap_block(id))
        .count() as u32
}

fn count_silo_item_for_slot(rt: &FactoryRuntime, slot: SlotCoord, item_id: &str) -> u32 {
    rt.machines
        .iter()
        .filter(|&(pos, id)| {
            slot.contains_xz(*pos) && matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo")
        })
        .filter_map(|(pos, _)| rt.persisted.silos.get(pos))
        .filter(|s| s.item == item_id)
        .map(|s| s.count)
        .fold(0u32, u32::saturating_add)
}

fn consume_silo_item_for_slot(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    slot: SlotCoord,
    item_id: &str,
    want: u32,
) -> u32 {
    if want == 0 {
        return 0;
    }
    let silo_coords: Vec<[i32; 3]> = rt
        .machines
        .iter()
        .filter(|&(pos, id)| {
            slot.contains_xz(*pos) && matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo")
        })
        .map(|(&pos, _)| pos)
        .collect();
    let mut rem = want;
    let mut taken = 0u32;
    for sp in silo_coords {
        if rem == 0 {
            break;
        }
        if let Some(s) = rt.persisted.silos.get_mut(&sp)
            && s.item == item_id
            && s.count > 0
        {
            let pull = s.count.min(rem);
            s.count -= pull;
            if s.count == 0 && !s.locked {
                s.item.clear();
            }
            rem -= pull;
            taken += pull;
            sync_silo_visual(host, level, rt, sp);
        }
    }
    taken
}


fn set_toast(rt: &mut FactoryRuntime, uuid: u128, msg: impl Into<String>) {
    rt.toast.insert(uuid, (msg.into(), rt.tick + 100));
}

/// The mission the Core still waits for before its next tier, if any.
fn mission_the_core_waits_for(prog: &IslandProgress) -> Option<&'static horizon_baf2_proto::QuestDef> {
    horizon_baf2_proto::core_tier_mission(prog.core_tier + 1)
        .filter(|mission| !prog.quest_completed.contains(mission.id))
}

/// The ground an active island is owed: its Core grew, its blocks did not follow yet. Read from
/// the saved tiers rather than queued when the Core grows, so that a disconnection or a restart
/// before the last chunk loses nothing.
fn owed_expansion(rt: &FactoryRuntime) -> Option<world_gen::IslandExpansionJob> {
    rt.slots.all_simulating_slots().into_iter().find_map(|(island_id, slot)| {
        let p = rt.island_progress.get(&island_id)?;
        let (built, wanted) = (p.expanded_tier.max(1), p.core_tier.min(MAX_CORE_TIER));
        (wanted > built).then(|| {
            world_gen::create_expansion_job(
                island_id,
                slot,
                island_radius_for_tier(built),
                island_radius_for_tier(wanted),
                built,
                wanted,
            )
        })
    })
}

fn try_complete_core_tier(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    slot: SlotCoord,
    player_opt: Option<PlayerRef>,
) -> bool {
    let Some(island_id) = rt.slots.island_at_slot(slot).map(str::to_owned) else {
        return false;
    };
    let prog_snap = rt.island_progress.get(&island_id).cloned().unwrap_or_default();
    let Some(next) = next_tier_spec(prog_snap.core_tier) else {
        return false;
    };
    let items_complete = next
        .requirements
        .iter()
        .all(|&(id, need)| prog_snap.core_delivered.get(id).copied().unwrap_or(0) >= need);
    if !items_complete {
        return false;
    }
    if let Some(mission) = mission_the_core_waits_for(&prog_snap) {
        if let Some(p) = player_opt {
            set_toast(
                rt,
                p.uuid(),
                format!("The Core has all its items. Finish the mission \"{}\" to grow it.", mission.title),
            );
        }
        return false;
    }
    let charge_complete =
        next.charge_seconds == 0 || prog_snap.core_charge_elapsed >= next.charge_seconds;
    if !charge_complete {
        if !prog_snap.core_charge_active {
            if let Some(p) = rt.island_progress.get_mut(&island_id) {
                p.core_charge_active = true;
            }
            rt.dirty = true;
            if let Some(p) = player_opt {
                core_cue(host, rt, p, "baf2:power_pulse", 0.32);
                set_toast(
                    rt,
                    p.uuid(),
                    format!(
                        "Items prets ! Maintien Charge {} W/s ({}s) demarre pour {} !",
                        next.charge_power_per_s, next.charge_seconds, next.name
                    ),
                );
            }
        }
        return false;
    }

    let (deliveries_now, power_now) = {
        let p = rt.island_progress.entry(island_id.clone()).or_default();
        p.core_tier = next.tier;
        p.core_delivered.clear();
        p.core_charge_active = false;
        p.core_charge_elapsed = 0;
        // `expanded_tier` stays behind until the ground is built: see `owed_expansion`.
        (p.star_forge_deliveries, p.power)
    };
    rt.core_charge_frac.retain(|(id, _), _| id != &island_id);
    rt.dirty = true;

    // The monument changes at once for whoever is there; any player blocks in its growth envelope
    // are shifted losslessly to the nearest free tile outside the Core 3x3!
    evolve_homestead_core_with_relocation(host, level, rt, slot.anchor(), next.tier);
    start_core_pulse(rt, slot, next.tier);

    let diam = island_diameter_for_tier(next.tier);
    // Grant modded tier milestone achievements to all online members of this island (`ADR-0012`)
    let online_now = host.players().server_players();
    for p in online_now {
        if rt.player_home_island.get(&p.uuid()).map(String::as_str) == Some(island_id.as_str()) {
            if next.tier >= 2 {
                grant_modded_achievement(host, level, rt, p, "baf2:core_tier_2");
                if next.tier == 2 && shared_staff().is_guest(p.uuid()) {
                    let _ = p.tell(
                        host,
                        Text::literal(
                            "§e[Astuce]§r Tu joues en §fmode Invité§r : crée un compte depuis le menu titre (Google, Discord, GitHub ou e-mail) pour sauvegarder ton île définitivement.",
                        ),
                    );
                }
            }
            if next.tier >= 5 {
                grant_modded_achievement(host, level, rt, p, "baf2:core_tier_5");
            }
            if next.tier >= 6 {
                grant_modded_achievement(host, level, rt, p, "baf2:core_tier_s1");
            }
            if next.tier >= 11 {
                grant_modded_achievement(host, level, rt, p, "baf2:core_tier_a1");
            }
        }
    }
    if let Some(db) = shared_world_db() {
        let _ = db.update_island_metrics(&island_id, next.tier, deliveries_now, power_now, true);
    }

    // Notify & reward ONLY online members of THIS island!
    // D-BETA-05: Shared island rewards (seeds, reactor blocks, trophies) are granted ONCE per
    // island; personal equipment/tools are granted to every online co-op member.
    let mut member_uuids: Vec<u128> = rt
        .player_home_island
        .iter()
        .filter(|(_, iid)| iid.as_str() == island_id)
        .map(|(&uid, _)| uid)
        .collect();
    member_uuids.sort_unstable();
    let mut granted_shared = false;
    for uid in member_uuids {
        if let Some(p) = host.player(uid) {
            let msg = if rt.player_is_french.get(&uid).copied().unwrap_or(true) {
                format!("Cœur au palier {} · Île de {diam} × {diam}", next.tier)
            } else {
                format!("Core tier {} · {diam} × {diam} island", next.tier)
            };
            let _ = p.tell(host, Text::literal(format!("* {msg}")));
            core_cue(host, rt, p, "baf2:tier_up", 1.0);
            // The new tier opens missions: announce the first once the five seconds have rung out.
            announce_next_mission(rt, uid, 110);
            for &(rid, rqty) in next.reward_items {
                if !granted_shared || recipes::is_personal_gear_reward(rid) {
                    give_item(host, p, rid, rqty);
                }
            }
            granted_shared = true;
            set_toast(rt, uid, msg.clone());
        }
    }

    true
}

fn try_deliver_to_core(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    slot: SlotCoord,
    item_id: &str,
    amount: u32,
    player_opt: Option<PlayerRef>,
) -> u32 {
    let Some(island_id) = rt.slots.island_at_slot(slot).map(str::to_owned) else {
        return 0;
    };
    let (cur_tier, charge_active) = rt
        .island_progress
        .get(&island_id)
        .map(|p| (p.core_tier, p.core_charge_active))
        .unwrap_or((1, false));
    let Some(next) = next_tier_spec(cur_tier) else {
        return 0;
    };
    if let Some(&(_, req)) = next.requirements.iter().find(|&&(id, _)| id == item_id) {
        let accept = {
            let prog = rt.island_progress.entry(island_id.clone()).or_default();
            let cur = prog.core_delivered.get(item_id).copied().unwrap_or(0);
            if cur >= req {
                0
            } else {
                let a = amount.min(req - cur);
                prog.core_delivered.insert(item_id.to_owned(), cur + a);
                a
            }
        };
        if accept > 0 {
            rt.dirty = true;
            if player_opt.is_some() {
                try_complete_core_tier(host, level, rt, slot, player_opt);
            } else {
                // A loader may still owe its debit and belts.step owns the live lanes.
                rt.pending_core_deliveries.insert(slot);
            }
            return accept;
        }
    }
    // D-BETA-03 (`P0-11`): Accept active S1..A5 Core Charge items directly via conveyor belts
    // (or hand delivery) into Homestead Core, while keeping island Silos as automatic fallback!
    if charge_active
        && next.charge_seconds > 0
        && let Some(ci) = next.charge_items.iter().find(|c| c.item_id == item_id)
    {
        let cap = ci.per_min.max(16);
        let key = (island_id, item_id.to_owned());
        let buf = rt.core_charge_belted.entry(key).or_insert(0);
        if *buf < cap {
            let a = amount.min(cap - *buf);
            *buf += a;
            rt.dirty = true;
            return a;
        }
    }
    0
}

/// Hands the Core what a player carries of one item its next tier asks for: at most `amount`, and
/// never more than what is still missing. Returns how many it took.
fn deliver_carried_to_core(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    slot: SlotCoord,
    player: PlayerRef,
    item_id: &str,
    amount: u32,
) -> u32 {
    let missing = core_still_wants(&rt.slot_progress(slot), item_id);
    let take = count_item_in_inventory(&*host, player, item_id).min(missing).min(amount);
    if take == 0 {
        return 0;
    }
    let removed = consume_items_from_inventory(host, player, item_id, take);
    let taken = try_deliver_to_core(host, level, rt, slot, item_id, removed, Some(player));
    if taken < removed {
        give_item(host, player, item_id, removed - taken);
    }
    taken
}

/// How many of an item the next tier of a Core still misses.
fn core_still_wants(prog: &IslandProgress, item_id: &str) -> u32 {
    let need = next_tier_spec(prog.core_tier)
        .and_then(|next| next.requirements.iter().find(|&&(id, _)| id == item_id))
        .map_or(0, |&(_, need)| need);
    need.saturating_sub(prog.core_delivered.get(item_id).copied().unwrap_or(0))
}

/// What a machine was set to make: an Assembler's product, a Synthesizer's plant.
fn machine_target<'a>(rt: &'a FactoryRuntime, pos: [i32; 3], block_id: &str) -> Option<&'a str> {
    if block_id == "baf2:synthesizer" {
        rt.persisted.synth_plants.get(&pos).map(String::as_str)
    } else {
        rt.persisted.assembler_targets.get(&pos).map(String::as_str)
    }
}

fn insert_into_machine_slot(
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    item_id: &str,
    count: u32,
) -> bool {
    let is_fuel_machine = matches!(
        block_id,
        "baf2:generator" | "baf2:volt_engine" | "baf2:burner_drill"
    );
    let is_elec = rt.persisted.electrified.contains(&pos)
        || rt.persisted.coupler_levels.get(&pos).copied().unwrap_or(0) > 0;
    if is_fuel_machine && !is_elec && recipes::machine_fuel_ticks(block_id, item_id).is_some() {
        let slots = rt.persisted.machine_slots.entry(pos).or_default();
        if (slots.fuel_item.as_deref() == Some(item_id) || slots.fuel_item.is_none())
            && slots.fuel_count + count <= 64
        {
            slots.fuel_item = Some(item_id.to_owned());
            slots.fuel_count += count;
            rt.dirty = true;
            return true;
        }
        return false;
    }
    let target = machine_target(rt, pos, block_id);
    let watered = rt.watered.contains(&pos);
    if recipes::processor_recipe(block_id, item_id, target, watered, machine_ops::tier_at(rt, pos)).is_some() {
        let slots = rt.persisted.machine_slots.entry(pos).or_default();
        if (slots.input_item.as_deref() == Some(item_id) || slots.input_item.is_none())
            && slots.input_count + count <= 64
        {
            slots.input_item = Some(item_id.to_owned());
            slots.input_count += count;
            rt.dirty = true;
            return true;
        }
    }
    false
}

/// Puts up to `count` of `item_id` in a chest, a trapped chest or a barrel. Returns how many went in.
pub(crate) fn insert_into_chest(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    item_id: &str,
    count: u32,
) -> u32 {
    let Some(resource) = make_stack(&*host, item_id, 1).map(|stack| mod_api::ItemResource::of(&stack)) else {
        return 0;
    };
    let Some(chest) = level.capability(host, &ITEMS, pos, None) else {
        return 0;
    };
    let went: Result<u32, ()> =
        host.transaction(|host, tx| Ok(chest.insert_any(host, tx, &resource, count)));
    went.unwrap_or(0)
}

/// Marks what a player emptied off a belt: it stays on the ground where a thrown item goes on the
/// belt it falls on.
const OFF_BELT_TAG: &str = "baf2_off_belt";

/// Turns a block to `facing`, straightening a belt that was a corner, and has the belts around it
/// take their new shape. False when it has no such state.
fn turn_block(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    facing: &str,
) -> bool {
    let state = if is_corner_belt_block(block_id) {
        format!("{block_id}[facing={facing},turn=straight]")
    } else if let Some(activity) = level.block_property(&*host, pos, "activity") {
        format!("{block_id}[facing={facing},activity={activity}]")
    } else {
        format!("{block_id}[facing={facing}]")
    };
    let Some(state) = host.block_state_id(&state) else {
        return false;
    };
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    if !matches!(level.set_block(host, pos, state, flags), Ok(true)) {
        return false;
    }
    sync_belt_and_neighbors(host, level, pos, None);
    true
}

fn emit_from_machine(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    out_pos: [i32; 3],
    item_id: &str,
) -> bool {
    let Some(block_key) = level.block(&*host, out_pos) else {
        return false;
    };
    let dst_id = block_key.id(&*host);
    if recipes::is_belt_block(&dst_id) {
        let facing = level
            .block_property(&*host, out_pos, "facing")
            .unwrap_or_else(|| "east".to_owned());
        return rt.belts.try_insert(host, out_pos, item_id, &facing);
    }
    if matches!(dst_id.as_str(), "baf2:storage_silo" | "baf2:dense_silo") {
        let cap = silo_cap_for_id(&dst_id);
        let accepted = {
            let entry = rt.persisted.silos.entry(out_pos).or_default();
            if entry.count == 0 && !entry.locked {
                entry.item = item_id.to_owned();
                entry.count = 1;
                true
            } else if entry.item == item_id && entry.count < cap {
                entry.count += 1;
                true
            } else {
                false
            }
        };
        if accepted {
            rt.dirty = true;
            sync_silo_visual(host, level, rt, out_pos);
        }
        return accepted;
    }
    if recipes::is_chest_block(&dst_id) {
        return insert_into_chest(host, level, out_pos, item_id, 1) > 0;
    }
    if dst_id == "baf2:homestead_core" {
        let slot = SlotCoord::from_world_xz(out_pos[0], out_pos[2]);
        return try_deliver_to_core(host, level, rt, slot, item_id, 1, None) > 0;
    }
    if dst_id == "baf2:star_forge" || dst_id == "baf2:forge_hopper" {
        let slot = SlotCoord::from_world_xz(out_pos[0], out_pos[2]);
        let accepted = forge::deliver(host, level, rt, slot, item_id, 1, false) > 0;
        if accepted && dst_id == "baf2:forge_hopper" {
            rt.live.forge_deliveries.insert(out_pos);
        }
        return accepted;
    }
    // D-BETA-06: Particle Collider accepts `star_alloy` & `glow_dust` automatically via belts/loaders!
    if dst_id == "baf2:collider" {
        let st = rt.persisted.colliders.entry(out_pos).or_default();
        match item_id {
            "baf2:star_alloy" if st.star_alloy < 64 => {
                st.star_alloy += 1;
                rt.dirty = true;
                return true;
            }
            "baf2:glow_dust" if st.glow_dust < 64 => {
                st.glow_dust += 1;
                rt.dirty = true;
                return true;
            }
            _ => return false,
        }
    }
    if dst_id == "baf2:reactor_port" {
        let mode = rt.persisted.reactor_port_modes.get(&out_pos).copied().unwrap_or(0) % 4;
        if mode == 0 && (item_id == "baf2:uranium_fuel_rod" || item_id == "baf2:uranium_pellet") {
            let reader = reactor::WorldBlockReader {
                host: &*host,
                level,
                port_modes: &rt.persisted.reactor_port_modes,
            };
            if let Some(det) = reactor::detect_multiblock(&reader, out_pos) {
                let fuel_cap = det.fuel_cap();
                let st = rt.persisted.reactors.entry(det.min_pos).or_default();
                let room = fuel_cap.saturating_sub(st.fuel_pellets);
                let units = reactor::pellets_per_item(item_id);
                if reactor::fitting_fuel(room, 1, item_id) == 1 {
                    st.fuel_pellets += units;
                    rt.dirty = true;
                    return true;
                }
            }
        }
        return false;
    }
    if dst_id.starts_with("baf2:") {
        if native_slots::slot_layout(&dst_id).is_some() {
            let electrified = rt.persisted.electrified.contains(&out_pos)
                || rt.persisted.coupler_levels.get(&out_pos).copied().unwrap_or(0) > 0;
            let target = machine_target(rt, out_pos, &dst_id);
            let watered = rt.watered.contains(&out_pos);
            let tier = machine_ops::tier_at(rt, out_pos);
            return native_slots::try_insert_belt_item(
                host,
                level,
                out_pos,
                &dst_id,
                item_id,
                electrified,
                target,
                watered,
                tier,
            );
        }
        return insert_into_machine_slot(rt, out_pos, &dst_id, item_id, 1);
    }
    false
}


struct SyncPayloadHandler {
    queue: Arc<Mutex<VecDeque<(u128, UiAction)>>>,
}

impl IPayloadHandler for SyncPayloadHandler {
    fn handle(
        &self,
        payload: PayloadBytes,
        context: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        let player = context
            .player()
            .map_err(|e| PayloadHandleError::Failed(format!("no player: {e:?}")))?;
        let action: UiAction = serde_json::from_slice(&payload.0)
            .map_err(|e| PayloadHandleError::Failed(format!("bad UiAction json: {e}")))?;
        if let Ok(mut q) = self.queue.lock() {
            security::enqueue_ui_action(&mut q, player.uuid(), action);
        }
        Ok(())
    }
}

struct Baf2Engine {
    runtime: Mutex<FactoryRuntime>,
    action_queue: Arc<Mutex<VecDeque<(u128, UiAction)>>>,
    allow_sandbox: bool,
    online_players: Arc<Mutex<HashMap<u128, (String, String)>>>,
    online_players_count: Arc<AtomicUsize>,
    active_islands_count: Arc<AtomicUsize>,
    tick_metrics: Arc<rpc::TickMetrics>,
    pending_announcements: Arc<Mutex<VecDeque<rpc::MaintenanceAnnouncement>>>,
    trades: Mutex<trade::TradeManager>,
    staff: staff::StaffRuntime,
    admin_lab: admin_lab::AdminLabRuntime,
    rpc_started: AtomicBool,
    boot_started_at: std::time::Instant,
    server_ready: Arc<AtomicBool>,
    server_phase: Arc<std::sync::atomic::AtomicU8>,
    boot_duration_ms: Arc<std::sync::atomic::AtomicU64>,
}

struct TickMetricsGuard<'a> {
    metrics: &'a rpc::TickMetrics,
    started: std::time::Instant,
}

impl Drop for TickMetricsGuard<'_> {
    fn drop(&mut self) {
        self.metrics.record_tick(self.started.elapsed());
    }
}

impl Default for Baf2Engine {
    fn default() -> Self {
        let allow_sandbox = multiplayer::allow_sandbox_island_from_env();
        let mut rt = FactoryRuntime::default();
        if !allow_sandbox {
            rt.persisted.islands.retain(|i| !i.is_sandbox);
        }
        let online_players = Arc::new(Mutex::new(HashMap::new()));
        let tick_metrics = Arc::new(rpc::TickMetrics::default());
        let _ = SHARED_ONLINE_PLAYERS.set(online_players.clone());
        let _ = SHARED_TICK_METRICS.set(tick_metrics.clone());
        Self {
            runtime: Mutex::new(rt),
            action_queue: Arc::new(Mutex::new(VecDeque::new())),
            allow_sandbox,
            online_players,
            online_players_count: Arc::new(AtomicUsize::new(0)),
            active_islands_count: Arc::new(AtomicUsize::new(0)),
            tick_metrics,
            pending_announcements: Arc::new(Mutex::new(VecDeque::new())),
            trades: Mutex::new(trade::TradeManager::default()),
            staff: shared_staff().clone(),
            admin_lab: shared_admin_lab().clone(),
            rpc_started: AtomicBool::new(false),
            boot_started_at: std::time::Instant::now(),
            server_ready: Arc::new(AtomicBool::new(false)),
            server_phase: Arc::new(std::sync::atomic::AtomicU8::new(
                rpc::PHASE_STARTING_RESOURCES,
            )),
            boot_duration_ms: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }
}


#[mod_api::__subscriptions]
impl Hooks for Baf2Engine {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = PARTICLES.set(ParticlePalette {
            flame: registrar.particle_key("minecraft:flame"),
            smoke: registrar.particle_key("minecraft:smoke"),
            large_smoke: registrar.particle_key("minecraft:large_smoke"),
            steam: registrar.particle_key("minecraft:campfire_cosy_smoke"),
            electric_spark: registrar.particle_key("minecraft:electric_spark"),
            crit: registrar.particle_key("minecraft:crit"),
            splash: registrar.particle_key("minecraft:splash"),
            snowflake: registrar.particle_key("minecraft:snowflake"),
            happy_villager: registrar.particle_key("minecraft:happy_villager"),
            enchant: registrar.particle_key("minecraft:enchant"),
        });
        // Register ADR-0010 custom dimensions (`hub`, `wilds_transit`, `wilds` template),
        // unified Wilds ChunkGenerator + BiomeSource, and transient island I/O ticket controller!
        wilds_world::register_world_types(registrar);
        admin_lab::register_admin_lab_dimension_template(registrar);
        let _ = TICKET_CONTROLLER.set(registrar.register_ticket_controller("island_io", false));

        let handler = Arc::new(SyncPayloadHandler {
            queue: self.action_queue.clone(),
        });
        registrar
            .payload_handlers()
            .registrar("2")
            .optional()
            .play_bidirectional(sync_payload_id(), handler, None);
        self.start_internal_rpc_once();
    }

    fn level_tick_post(&self, host: HostSide, event: &mut LevelTickPostEvent) {
        self.hook_level_tick_post(host, event)
    }

    fn player_changed_dimension(&self, host: &mut dyn ServerHost, event: &mut PlayerChangedDimensionEvent<'_>) {
        self.hook_player_changed_dimension(host, event)
    }

    fn replace_vanilla_commands(&self, _arg1: &mut dyn ServerHost, event: &mut ReplaceVanillaCommandsEvent<'_>) {
        self.hook_replace_vanilla_commands(_arg1, event)
    }

    fn register_commands(&self, _arg1: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        self.hook_register_commands(_arg1, event)
    }

    fn player_commands_sent(&self, host: &mut dyn ServerHost, event: &mut PlayerCommandsSentEvent<'_>) {
        self.hook_player_commands_sent(host, event)
    }

    fn player_command(&self, host: &mut dyn ServerHost, event: &mut PlayerCommandEvent<'_>) -> Flow {
        self.hook_player_command(host, event)
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        self.hook_run_mod_command(host, event)
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        self.hook_player_logged_in(host, event)
    }

    fn food_level_changed(&self, _host: &mut dyn ServerHost, event: &mut FoodLevelChangedEvent<'_>) -> Flow {
        self.hook_food_level_changed(_host, event)
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        self.hook_living_drops(host, event)
    }

    fn player_respawned(&self, host: &mut dyn ServerHost, event: &mut PlayerRespawnedEvent<'_>) {
        self.hook_player_respawned(host, event)
    }

    fn server_stopping(&self, host: &mut dyn ServerHost, _arg1: &mut ServerStoppingEvent) {
        self.hook_server_stopping(host, _arg1)
    }

    fn living_incoming_damage(&self, _level: &mut dyn LevelRandomHost, event: &mut LivingIncomingDamageEvent<'_>) -> Flow {
        self.hook_living_incoming_damage(_level, event)
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        self.hook_living_death(host, event)
    }

    // The guest is already absent from host.player() in player_logged_out.
    // Run ALL pre-save hooks (promo position, cursor close, inventory checkpoint, last location,
    // founder badge cleanup, Lab guest eviction & `/staff` exit) while the entity is still live (`P0-13`).
    fn player_leaving(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerLeavingEvent<'_>) {
        self.hook_player_leaving(host, event);
    }

    fn player_logged_out(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        self.hook_player_logged_out(host, event)
    }

    fn attack_entity(&self, host: &mut dyn ServerHost, event: &mut AttackEntityEvent<'_>) -> Flow {
        self.hook_attack_entity(host, event)
    }

    fn menu_closed(&self, _arg1: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        self.hook_menu_closed(_arg1, event)
    }

    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        self.hook_menu_clicked(host, event)
    }

    fn player_container_close(&self, _arg1: &mut dyn ServerHost, event: &mut PlayerContainerCloseEvent<'_>) {
        self.hook_player_container_close(_arg1, event)
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        self.hook_break_block(host, event)
    }

    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
        self.hook_entity_place(host, event)
    }

    fn right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        self.hook_right_click_block(host, event)
    }

    fn right_click_item(&self, host: HostSide, event: &mut RightClickItemEvent<'_>) -> Flow {
        self.hook_right_click_item(host, event)
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        self.hook_server_tick(host, event)
    }

    fn portal_spawn(&self, _arg1: &dyn LevelHost, event: &mut PortalSpawnEvent) -> Flow {
        self.hook_portal_spawn(_arg1, event)
    }

    fn entity_travel_to_dimension(&self, _arg1: &mut dyn ServerHost, event: &mut EntityTravelToDimensionEvent<'_>) -> Flow {
        self.hook_entity_travel_to_dimension(_arg1, event)
    }

    fn explosion_start(&self, _arg1: &mut dyn ServerHost, event: &mut ExplosionStartEvent<'_>) -> Flow {
        self.hook_explosion_start(_arg1, event)
    }

    fn explosion_detonate(&self, host: &mut dyn ServerHost, event: &mut ExplosionDetonateEvent<'_>) {
        self.hook_explosion_detonate(host, event)
    }

    fn tnt_primed(&self, host: &mut dyn ServerHost, event: &mut TntPrimedEvent) -> Flow {
        self.hook_tnt_primed(host, event)
    }

    fn piston_pre(&self, level: &dyn LevelHost, event: &mut PistonPreEvent<'_>) -> Flow {
        self.hook_piston_pre(level, event)
    }

    fn bucket_empty(&self, host: &mut dyn ServerHost, event: &mut BucketEmptyEvent<'_>) -> Flow {
        self.hook_bucket_empty(host, event)
    }

    fn fill_bucket(&self, host: &mut dyn ServerHost, event: &mut FillBucketEvent<'_>) -> Flow {
        self.hook_fill_bucket(host, event)
    }

    fn fluid_place_block(&self, level: &dyn LevelHost, event: &mut FluidPlaceBlockEvent<'_>) -> Flow {
        self.hook_fluid_place_block(level, event)
    }

    fn block_spread(&self, level: &dyn LevelHost, event: &mut BlockSpreadEvent<'_>) -> Flow {
        self.hook_block_spread(level, event)
    }

    fn dispenser_acts(&self, host: &mut dyn ServerHost, event: &mut DispenserActsEvent<'_>) -> Option<Dispensed> {
        self.hook_dispenser_acts(host, event)
    }

    fn hopper_pickup_item(&self, _arg1: &dyn LevelHost, event: &mut HopperPickupItemEvent<'_>) -> Flow {
        self.hook_hopper_pickup_item(_arg1, event)
    }

    fn container_opened(&self, host: &mut dyn ServerHost, event: &mut ContainerOpenedEvent<'_>) -> Flow {
        self.hook_container_opened(host, event)
    }

    fn entity_interact(&self, host: HostSide, event: &mut EntityInteractEvent<'_>) -> Option<InteractionResult> {
        self.hook_entity_interact(host, event)
    }

    fn entity_interact_specific(&self, host: &mut dyn ServerHost, event: &mut EntityInteractSpecificEvent<'_>) -> Flow {
        self.hook_entity_interact_specific(host, event)
    }

    fn armor_stand_manipulate(&self, host: &mut dyn ServerHost, event: &mut ArmorStandManipulateEvent<'_>) -> Flow {
        self.hook_armor_stand_manipulate(host, event)
    }

    fn hanging_break(&self, host: &mut dyn ServerHost, event: &mut HangingBreakEvent<'_>) -> Flow {
        self.hook_hanging_break(host, event)
    }

    fn hanging_place(&self, host: &mut dyn ServerHost, event: &mut HangingPlaceEvent<'_>) -> Flow {
        self.hook_hanging_place(host, event)
    }

    fn vehicle_damage(&self, host: &mut dyn ServerHost, event: &mut VehicleDamageEvent<'_>) -> Flow {
        self.hook_vehicle_damage(host, event)
    }

    fn block_burn(&self, _arg1: &dyn LevelHost, event: &mut BlockBurnEvent) -> Flow {
        self.hook_block_burn(_arg1, event)
    }

    fn block_ignite(&self, _arg1: &dyn LevelHost, event: &mut BlockIgniteEvent<'_>) -> Flow {
        self.hook_block_ignite(_arg1, event)
    }

    fn farmland_trample(&self, _arg1: &dyn LoopContext, event: &mut FarmlandTrampleEvent) -> Flow {
        self.hook_farmland_trample(_arg1, event)
    }

    fn bonemeal(&self, host: HostSide, event: &mut BonemealEvent<'_>) -> Flow {
        self.hook_bonemeal(host, event)
    }

    fn item_picked_up(&self, host: &mut dyn ServerHost, event: &mut ItemPickedUpEvent<'_>) {
        self.hook_item_picked_up(host, event)
    }

    fn client_information_updated(&self, host: &mut dyn ServerHost, event: &mut ClientInformationUpdatedEvent<'_>) {
        self.hook_client_information_updated(host, event)
    }

    fn player_fish(&self, host: &mut dyn ServerHost, event: &mut PlayerFishEvent<'_>) -> Flow {
        self.hook_player_fish(host, event)
    }

    fn mob_effect_applicable(&self, host: &mut dyn ServerHost, event: &mut MobEffectApplicableEvent) -> Option<EffectApplicable> {
        self.hook_mob_effect_applicable(host, event)
    }

    fn chat_recipient(&self, _host: &mut dyn ServerHost, event: &mut ChatRecipientEvent<'_>) -> Flow {
        self.hook_chat_recipient(_host, event)
    }

    fn player_login_profile(&self, event: &mut mod_api::PlayerLoginProfileEvent<'_>) {
        self.hook_player_login_profile(event)
    }

    fn player_name_format(&self, _arg1: &dyn mod_api::LoopContext, event: &mut mod_api::PlayerNameFormatEvent<'_>) {
        self.hook_player_name_format(_arg1, event)
    }

    fn server_chat(&self, host: &mut dyn ServerHost, event: &mut mod_api::ServerChatEvent<'_>) -> Flow {
        self.hook_server_chat(host, event)
    }

    fn tab_complete(&self, host: &mut dyn ServerHost, event: &mut mod_api::TabCompleteEvent<'_>) {
        self.hook_tab_complete(host, event);
    }

    fn item_toss(&self, _host: &mut dyn ServerHost, event: &mut mod_api::ItemTossEvent) -> Flow {
        self.hook_item_toss(_host, event)
    }

    /// Exempts legitimate high-speed Wilds sky-drops & abyssal plunges from `MoveFail::TooQuickly`
    /// rubber-banding (`resend_teleport`), eliminating double/triple fall rollbacks!
    fn player_move_check(
        &self,
        _: &dyn LoopContext,
        event: &mut mod_api::PlayerMoveCheckEvent<'_>,
    ) -> Flow {
        if event.reason == mod_api::MoveFail::TooQuickly
            && let Ok(rt) = self.runtime.try_lock()
            && rt
                .wilds
                .as_ref()
                .is_some_and(|w| w.is_skyfall_move_exempt(event.player, rt.tick))
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    /// Ensures `/staff`, Admin Lab, and `/god` players provoke ZERO mob reaction (just like
    /// Creative mode) across both vanilla AI goals/brains and Wilds mobs!
    fn living_change_target(
        &self,
        _host: &dyn Host,
        event: &mut mod_api::LivingChangeTargetEvent<'_>,
    ) -> Flow {
        if let Some(target) = *event.new_target
            && self.staff.is_entity_mob_immune(target.entity().id())
        {
            *event.new_target = None;
        }
        Flow::Continue
    }
}

/// Computes Barrier capacity from Core tier + Endless Forge rank (`D-BETA-02` / `P0-07`).
pub(crate) fn barrier_max_for_tier_and_rank(tier: u32, forge_rank: u32) -> u32 {
    let base = if tier >= 14 {
        100
    } else if tier >= 12 {
        90
    } else if tier >= 9 {
        80
    } else if tier >= 6 {
        60
    } else {
        40
    };
    base + 5 * forge_rank
}

pub(crate) fn barrier_max_for_player(rt: &FactoryRuntime, uuid: u128) -> u32 {
    let prog = rt.player_progress(uuid);
    barrier_max_for_tier_and_rank(prog.core_tier.max(1), forge::rank(&prog))
}

/// Barrier recharge points per 0.5s server step after 5s out of combat (`D-BETA-02`).
pub(crate) fn barrier_recharge_per_half_sec(tier: u32) -> f32 {
    if tier >= 15 {
        10.0 // 20/s at A5
    } else if tier >= 9 {
        5.0 // 10/s (2x faster at S4+)
    } else {
        2.5 // 5/s base
    }
}

/// Applies real Barrier combat absorption: returns `(remaining_barrier, residual_hp_damage)` (`P0-07`).
pub(crate) fn absorb_barrier_damage(barrier_cur: f32, incoming_damage: f32) -> (f32, f32) {
    if incoming_damage <= 0.0 || barrier_cur <= 0.0 {
        return (barrier_cur.max(0.0), incoming_damage.max(0.0));
    }
    let absorbed = barrier_cur.min(incoming_damage);
    ((barrier_cur - absorbed).max(0.0), (incoming_damage - absorbed).max(0.0))
}

/// Deducts `drawn` from BOTH the live per-step remaining power budget `avail_power` and the
/// step's net `delta` (`P0-08`: eliminates 20x underpowered machine free-energy exploit!).
pub(crate) fn deduct_island_power_budget(avail_power: &mut f64, delta: &mut f64, drawn: f64) {
    let d = drawn.max(0.0);
    *avail_power = (*avail_power - d).max(0.0);
    *delta -= d;
}

/// Estimates real stored fuel + passive solar energy available during offline catch-up (`D-BETA-04`),
/// preventing zero-fuel relogging from fabricating free energy!
pub(crate) fn estimate_offline_stored_fuel_energy(
    snap: &IslandLogicSnapshot,
    solar_count: u32,
    raw_offline_secs: u64,
) -> f64 {
    let eff_secs = raw_offline_secs.min(world_db::MAX_OFFLINE_CATCHUP_SECS) as f64;
    // Solar panels produce avg ~3 W/s across day/night -> 50% offline efficiency factor
    let mut total_e = f64::from(solar_count) * 3.0 * 0.5 * eff_secs;
    // Running reactors contribute up to 60,000 E per stored uranium pellet
    for (_, r) in &snap.reactors {
        if r.running && r.fuel_pellets > 0 {
            total_e += f64::from(r.fuel_pellets) * 60_000.0;
        }
    }
    // Generators/engines with buffered burn ticks or legacy fuel counts
    for (_, m) in &snap.machine_slots {
        if m.burn_ticks > 0 {
            total_e += f64::from(m.burn_ticks) * 1.5;
        }
        if let Some(ref fid) = m.fuel_item
            && m.fuel_count > 0
            && let Some((ticks, pwr)) = recipes::fuel_ticks_for_item(fid)
        {
            total_e += f64::from(m.fuel_count) * (f64::from(ticks) / 20.0) * pwr;
        }
    }
    total_e
}

/// Returns the highest-tier Wilds harvest tool currently carried by `player` (`D-BETA-06` D-24 check).
pub(crate) fn best_wilds_harvest_tool(host: &dyn ServerHost, player: PlayerRef) -> String {
    let mut best_rank = 0u8;
    let mut best_id = String::new();
    for (_, st) in player.inventory_slots(host).unwrap_or_default() {
        if st.count() == 0 {
            continue;
        }
        let id = st.item().id(host);
        let rank = match id.as_str() {
            "baf2:nova_multitool" => 6,
            "baf2:starbore_drill" => 5,
            "baf2:vein_breaker" => 4,
            "baf2:iron_hammer" => 3,
            "minecraft:iron_pickaxe" | "minecraft:diamond_pickaxe" | "minecraft:netherite_pickaxe" => 2,
            "minecraft:stone_pickaxe" | "minecraft:wooden_pickaxe" => 1,
            _ => 0,
        };
        if rank > best_rank {
            best_rank = rank;
            best_id = id;
        }
    }
    best_id
}

/// Constructs the native BAF2 mod entries for `horizon_mod_host::main_with`.
pub fn native_mod_entries() -> Vec<ModEntry> {
    vec![
        ModEntry::new("baf2_engine", Box::<Baf2Engine>::default()),
        ModEntry::new(BAF2_MACHINES_MOD_ID, Box::<Baf2MachinesMod>::default()),
    ]
}

#[cfg(test)]
mod lot2_gameplay_tests {
    use super::*;

    #[test]
    fn one_press_of_a_beacon_is_one_trip() {
        let mut held = HashMap::new();
        assert!(press_beacon(&mut held, 7, 100));
        // The button is still down, or the client missed its release: a use every four ticks.
        for tick in (104..2_000).step_by(4) {
            assert!(!press_beacon(&mut held, 7, tick), "sent home again at {tick}");
        }
        // Someone else's beacon is their own, and a new press after a pause is a new trip.
        assert!(press_beacon(&mut held, 8, 200));
        assert!(press_beacon(&mut held, 7, 2_020));
    }

    #[test]
    fn the_core_takes_each_item_up_to_what_it_misses() {
        let mut prog = IslandProgress { core_tier: 1, ..IslandProgress::default() };
        assert_eq!(core_still_wants(&prog, "minecraft:iron_ingot"), 40);
        prog.core_delivered.insert("minecraft:iron_ingot".to_owned(), 31);
        assert_eq!(core_still_wants(&prog, "minecraft:iron_ingot"), 9);
        prog.core_delivered.insert("minecraft:iron_ingot".to_owned(), 40);
        assert_eq!(core_still_wants(&prog, "minecraft:iron_ingot"), 0);
        assert_eq!(core_still_wants(&prog, "baf2:motor"), 0, "asked for by a later tier");
        prog.core_tier = MAX_CORE_TIER;
        assert_eq!(core_still_wants(&prog, "minecraft:glass"), 0);
    }

    #[test]
    fn chests_and_silos_take_what_machines_make() {
        for id in ["minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel"] {
            assert!(recipes::is_chest_block(id) && recipes::is_storage_block(id), "{id}");
        }
        for id in ["baf2:storage_silo", "baf2:dense_silo"] {
            assert!(recipes::is_storage_block(id) && !recipes::is_chest_block(id), "{id}");
        }
        assert!(!recipes::is_storage_block("minecraft:ender_chest"), "it belongs to whoever opens it");
        for id in ["baf2:belt_loader", "baf2:fast_loader", "baf2:express_loader"] {
            assert!(recipes::is_loader_block(id) && recipes::is_belt_block(id), "{id}");
        }
    }

    #[test]
    fn barrier_absorbs_combat_damage_and_recharges_by_tier() {
        assert_eq!(barrier_max_for_tier_and_rank(1, 0), 40);
        assert_eq!(barrier_max_for_tier_and_rank(6, 0), 60);
        assert_eq!(barrier_max_for_tier_and_rank(9, 2), 90);
        assert_eq!(barrier_max_for_tier_and_rank(14, 0), 100);
        // Full absorption when barrier >= incoming damage
        assert_eq!(absorb_barrier_damage(40.0, 12.5), (27.5, 0.0));
        // Partial absorption overflows cleanly to residual HP damage
        assert_eq!(absorb_barrier_damage(10.0, 25.0), (0.0, 15.0));
        // Depleted barrier passes full damage through
        assert_eq!(absorb_barrier_damage(0.0, 8.0), (0.0, 8.0));
        // Tier 9 (2x) and Tier 15 (20/s) recharge acceleration
        assert!(barrier_recharge_per_half_sec(15) > barrier_recharge_per_half_sec(9));
        assert!(barrier_recharge_per_half_sec(9) > barrier_recharge_per_half_sec(5));
    }

    #[test]
    fn power_pool_budget_blocks_100_presses_on_one_generator_exploit() {
        // 1 Generator produces +10 E per 0.5s step; 100 Presses each want 2 E per 0.5s step.
        // Without decrementing `avail_power`, all 100 would run (200 E drawn from 10 E!).
        // With `deduct_island_power_budget`, at most 5 presses can run on 10 E!
        let mut avail = 10.0;
        let mut delta = 0.0;
        let mut ran = 0u32;
        for _ in 0..100 {
            if avail >= 2.0 {
                deduct_island_power_budget(&mut avail, &mut delta, 2.0);
                ran += 1;
            }
        }
        assert_eq!(ran, 5, "P0-08: only 5 presses may draw 2 E each from a 10 E budget");
        assert_eq!(avail, 0.0);
        assert_eq!(delta, -10.0);
    }

    #[test]
    fn offline_stored_fuel_energy_prevents_zero_fuel_free_energy_relog() {
        let mut snap = IslandLogicSnapshot::default();
        // 0 solar panels, 0 fuel pellets -> 0 stored energy!
        assert_eq!(estimate_offline_stored_fuel_energy(&snap, 0, 3600), 0.0);
        // Running reactor with 2 pellets -> 120,000 E ceiling
        snap.reactors.push((
            [0, 65, 0],
            reactor::ReactorState {
                running: true,
                fuel_pellets: 2,
                ..Default::default()
            },
        ));
        assert_eq!(estimate_offline_stored_fuel_energy(&snap, 0, 3600), 120_000.0);
        // Idle reactor (not running) does NOT fabricate energy
        snap.reactors[0].1.running = false;
        assert_eq!(estimate_offline_stored_fuel_energy(&snap, 0, 3600), 0.0);
    }
}
