//! Dedicated Lazy-Loaded `baf2_engine:admin_lab` Dimension & 5-Zone QA/Testing Toolkit (`ADR-0018`, Lot E).
//!
//! Architecture & Cost Guarantees:
//! - Strictly lazy-loaded on first Staff entry (`0` chunks / `0` CPU / `0` RAM at server boot).
//! - Backed by a dedicated procedural `AdminLabChunkGenerator` (`baf2_engine:admin_lab_gen`) so
//!   every platform (Hub Lab, Zone 1 Sandbox, all 8 Zone 2 Bug Clone pads, Zone 3 Combat Arena,
//!   Zone 4 QA Showroom with all BAF2 blocks on pedestals, and Zone 5 Economy Test Bench) is
//!   **100% solid at chunk generation time** — zero void falls, zero unloaded-chunk `set_block` drops!
//! - Dynamic mutations (Zone 1 `T1..ALL` presets & Zone 2 island clones) use transient
//!   `ChunkRequestTicket`s via `TICKET_CONTROLLER` and release them as soon as blocks are stamped.
//! - Automatically unloads (`runtime_levels().unload(DIM_ADMIN_LAB)`) after 5 min (`6000` ticks) empty.
//! - Automatically pauses Lab simulation if server TPS drops below `16.0` for `5 s` (`100` ticks).
//! - Every Staff member or invited tester enters under full survival quarantine (`staff_saved_state` ACID
//!   save/restore, zero item leakage back to survival, zero quest/achievement/trade contamination).

use crate::island_history::IslandHistoryDb;
use crate::island_store;
use crate::multiplayer;
use crate::staff::{StaffRuntime, clear_player_inventory};
use crate::world_db::{WorldDb, unix_now};
use crate::world_gen;
use horizon_baf2_proto::{AdminLabZone, DIM_ADMIN_LAB, MAX_CORE_TIER};
use mod_api::{
    BiomeSourceKind, BlockKey, BlockUpdateFlags, ChunkAccess, ChunkGenerator, ChunkRequestTicket,
    ChunkTicketState, DimensionSettings, EntityRef, GameMode, LevelRef, PlayerRef, Registrar,
    RuntimeGenerator, RuntimeLevel, ServerHost, SpawnReason, Text,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

pub const DIM_ADMIN_LAB_TEMPLATE: &str = "baf2_engine:admin_lab_template";
pub const GEN_ADMIN_LAB_ID: &str = "baf2_engine:admin_lab_gen";
pub const ADMIN_LAB_EMPTY_UNLOAD_TICKS: u64 = 20 * 60 * 5; // 5 minutes at 0 players
pub const ADMIN_LAB_LOW_TPS_THRESHOLD: f64 = 16.0;
pub const ADMIN_LAB_LOW_TPS_TICKS: u32 = 100; // 5 seconds sustained < 16 TPS
pub const MAX_BUG_CLONE_SLOTS: usize = 8;
pub const BUG_CLONE_TTL_SECS: i64 = 24 * 3600;
pub const MOCK_AH_TAX_RATE: f64 = 0.05;

/// All 6 Solar Pop calibration presets (`ticks` of day).
pub const SOLAR_POP_TIMES: &[(&str, i64)] = &[
    ("Aube", 23_468),
    ("Zénith", 6_000),
    ("Heure dorée", 11_960),
    ("Coucher", 12_557),
    ("Crépuscule", 13_396),
    ("Nuit", 14_117),
];

/// Complete validated catalog of BAF2 native blocks displayed in Zone 4 QA Showroom.
/// Every ID is verified against `baf2-mod/project/assets/baf2/blockstates/*.json`.
pub const QA_SHOWROOM_BLOCKS: &[&str] = &[
    // Core & Benches
    "baf2:homestead_core",
    "baf2:machine_bench",
    "baf2:parts_bench",
    "baf2:tool_bench",
    "baf2:atomic_bench",
    "baf2:wireless_terminal",
    // Extractors & Processors
    "baf2:burner_drill",
    "baf2:electric_drill",
    "baf2:deep_drill",
    "baf2:smelter",
    "baf2:crusher",
    "baf2:alloy_kiln",
    "baf2:wire_mill",
    "baf2:press",
    "baf2:shatter_mill",
    "baf2:crystal_vat",
    "baf2:recycler",
    "baf2:centrifuge",
    "baf2:synthesizer",
    "baf2:assembler",
    "baf2:tree_cutter",
    "baf2:crop_harvester",
    "baf2:mob_farm",
    "baf2:sky_tap",
    // Logistics & Storage
    "baf2:conveyor_belt",
    "baf2:fast_belt",
    "baf2:express_belt",
    "baf2:belt_loader",
    "baf2:fast_loader",
    "baf2:express_loader",
    "baf2:belt_lift",
    "baf2:belt_drop",
    "baf2:belt_tunnel",
    "baf2:splitter",
    "baf2:sorting_gate",
    "baf2:storage_silo",
    "baf2:dense_silo",
    "baf2:drop_pad",
    // Energy, Fluids & Nuclear
    "baf2:generator",
    "baf2:solar_panel",
    "baf2:volt_engine",
    "baf2:charge_vault",
    "baf2:battery_cell",
    "baf2:charging_pad",
    "baf2:water_pump",
    "baf2:fluid_pipe",
    "baf2:fluid_tank",
    "baf2:coolant_mixer",
    "baf2:condenser",
    "baf2:reactor_frame",
    "baf2:reactor_glass",
    "baf2:reactor_core",
    "baf2:fuel_rod",
    "baf2:coolant_channel",
    "baf2:reactor_port",
    "baf2:reactor_blueprint",
    // Endgame & Orbital
    "baf2:collider",
    "baf2:laser",
    "baf2:star_forge",
    "baf2:forge_hopper",
    // Geology, Decor & Trophies
    "baf2:stone_deposit",
    "baf2:coal_deposit",
    "baf2:iron_deposit",
    "baf2:copper_deposit",
    "baf2:gold_deposit",
    "baf2:voltite_deposit",
    "baf2:uranium_deposit",
    "baf2:graphite_block",
    "baf2:voltite_block",
    "baf2:uranium_block",
    "baf2:voltite_ore",
    "baf2:uranium_ore",
    "baf2:comet_ore",
    "baf2:comet_heart",
    "baf2:isotope_comet_block",
    "baf2:dusk_moss_stone",
    "baf2:glow_lamp",
    "baf2:uranium_glass",
    "baf2:scaffolding",
    "baf2:iron_trophy",
    "baf2:gold_trophy",
    "baf2:diamond_trophy",
    "baf2:moonstone_trophy",
    "baf2:nova_trophy",
    // Append new displays to keep existing pedestal coordinates stable.
    "baf2:reactor_slag",
    "baf2:spawner_block",
    "baf2:isotope_comet_heart",
    "baf2:wilds_chest_1",
    "baf2:wilds_chest_2",
    "baf2:wilds_chest_3",
    "baf2:wilds_chest_4",
    "baf2:wilds_chest_5",
    "baf2:wilds_tablet",
    "baf2:workshop_brace",
    "baf2:workshop_floor",
    "baf2:workshop_glass",
    "baf2:workshop_grate",
    "baf2:workshop_light",
    "baf2:workshop_pillar",
    "baf2:workshop_stripes",
    "baf2:workshop_vent",
    "baf2:core_plinth",
    "baf2:core_pylon",
    "baf2:core_spire",
];

/// Pre-resolved `BlockKey` palette for `AdminLabChunkGenerator`.
#[derive(Clone)]
struct AdminLabBlockKeys {
    quartz_block: BlockKey,
    polished_deepslate: BlockKey,
    polished_andesite: BlockKey,
    smooth_stone: BlockKey,
    grass_block: BlockKey,
    dirt: BlockKey,
    cyan_concrete: BlockKey,
    red_concrete: BlockKey,
    emerald_block: BlockKey,
    diorite_wall: BlockKey,
    deepslate_brick_wall: BlockKey,
    crafting_table: BlockKey,
    glow_lamp: BlockKey,
    homestead_core: BlockKey,
    machine_bench: BlockKey,
    parts_bench: BlockKey,
    tool_bench: BlockKey,
    atomic_bench: BlockKey,
    wireless_terminal: BlockKey,
    storage_silo: BlockKey,
    dense_silo: BlockKey,
    drop_pad: BlockKey,
    stone_deposit: BlockKey,
    coal_deposit: BlockKey,
    iron_deposit: BlockKey,
}

impl AdminLabBlockKeys {
    fn from_registrar(r: &mut dyn Registrar) -> Self {
        Self {
            quartz_block: r.block_key("minecraft:quartz_block"),
            polished_deepslate: r.block_key("minecraft:polished_deepslate"),
            polished_andesite: r.block_key("minecraft:polished_andesite"),
            smooth_stone: r.block_key("minecraft:smooth_stone"),
            grass_block: r.block_key("minecraft:grass_block"),
            dirt: r.block_key("minecraft:dirt"),
            cyan_concrete: r.block_key("minecraft:cyan_concrete"),
            red_concrete: r.block_key("minecraft:red_concrete"),
            emerald_block: r.block_key("minecraft:emerald_block"),
            diorite_wall: r.block_key("minecraft:diorite_wall"),
            deepslate_brick_wall: r.block_key("minecraft:deepslate_brick_wall"),
            crafting_table: r.block_key("minecraft:crafting_table"),
            glow_lamp: r.block_key("baf2:glow_lamp"),
            homestead_core: r.block_key("baf2:homestead_core"),
            machine_bench: r.block_key("baf2:machine_bench"),
            parts_bench: r.block_key("baf2:parts_bench"),
            tool_bench: r.block_key("baf2:tool_bench"),
            atomic_bench: r.block_key("baf2:atomic_bench"),
            wireless_terminal: r.block_key("baf2:wireless_terminal"),
            storage_silo: r.block_key("baf2:storage_silo"),
            dense_silo: r.block_key("baf2:dense_silo"),
            drop_pad: r.block_key("baf2:drop_pad"),
            stone_deposit: r.block_key("baf2:stone_deposit"),
            coal_deposit: r.block_key("baf2:coal_deposit"),
            iron_deposit: r.block_key("baf2:iron_deposit"),
        }
    }
}

/// Procedural ChunkGenerator for `baf2_engine:admin_lab` (`baf2_engine:admin_lab_gen`).
/// Generates all 6 Admin Lab zones + all 8 Bug Clone pads directly into terrain during chunk
/// generation with 0 chunk tickets and 0 void falls, leaving every other chunk pure void.
struct AdminLabChunkGenerator {
    keys: AdminLabBlockKeys,
}

fn chunk_overlaps_rect(base_x: i32, base_z: i32, min_x: i32, max_x: i32, min_z: i32, max_z: i32) -> bool {
    base_x <= max_x && base_x + 15 >= min_x && base_z <= max_z && base_z + 15 >= min_z
}

fn fill_pad_in_chunk(
    chunk: &mut dyn ChunkAccess,
    base_x: i32,
    base_z: i32,
    ox: i32,
    oy: i32,
    oz: i32,
    radius: i32,
    floor: mod_api::BlockState,
    border: mod_api::BlockState,
    sub_floor: mod_api::BlockState,
) {
    let min_x = (ox - radius).max(base_x);
    let max_x = (ox + radius).min(base_x + 15);
    let min_z = (oz - radius).max(base_z);
    let max_z = (oz + radius).min(base_z + 15);
    if min_x > max_x || min_z > max_z {
        return;
    }
    for x in min_x..=max_x {
        let dx = x - ox;
        for z in min_z..=max_z {
            let dz = z - oz;
            let top = if dx.abs() == radius || dz.abs() == radius {
                border
            } else {
                floor
            };
            chunk.set_block([x, oy, z], top);
            chunk.set_block([x, oy - 1, z], sub_floor);
        }
    }
}

fn set_if_in_chunk(chunk: &mut dyn ChunkAccess, base_x: i32, base_z: i32, pos: [i32; 3], st: mod_api::BlockState) {
    if pos[0] >= base_x && pos[0] <= base_x + 15 && pos[2] >= base_z && pos[2] <= base_z + 15 {
        chunk.set_block(pos, st);
    }
}

fn set_key_if_in_chunk(
    chunk: &mut dyn ChunkAccess,
    base_x: i32,
    base_z: i32,
    pos: [i32; 3],
    key: mod_api::BlockKey,
) {
    if pos[0] >= base_x && pos[0] <= base_x + 15 && pos[2] >= base_z && pos[2] <= base_z + 15 {
        let st = chunk.state(key);
        chunk.set_block(pos, st);
    }
}

impl ChunkGenerator for AdminLabChunkGenerator {
    fn build_terrain(&self, chunk: &mut dyn ChunkAccess) {
        let cp = chunk.pos();
        let base_x = cp.x * 16;
        let base_z = cp.z * 16;
        let oy = 64i32;
        let k = &self.keys;

        let deepslate = chunk.state(k.polished_deepslate);
        let quartz = chunk.state(k.quartz_block);
        let smooth = chunk.state(k.smooth_stone);
        let andesite = chunk.state(k.polished_andesite);

        // 1. Hub Lab `(0, 64, 0)` — radius 10
        if chunk_overlaps_rect(base_x, base_z, -10, 10, -10, 10) {
            fill_pad_in_chunk(chunk, base_x, base_z, 0, oy, 0, 10, quartz, deepslate, deepslate);
            let wall = chunk.state(k.diorite_wall);
            let lamp = chunk.state(k.glow_lamp);
            for (dx, dz) in [(0, 8), (0, -8), (8, 0), (-8, 0)] {
                set_if_in_chunk(chunk, base_x, base_z, [dx, oy + 1, dz], wall);
                set_if_in_chunk(chunk, base_x, base_z, [dx, oy + 2, dz], lamp);
            }
            set_key_if_in_chunk(chunk, base_x, base_z, [-3, oy + 1, -2], k.machine_bench);
            set_key_if_in_chunk(chunk, base_x, base_z, [-1, oy + 1, -2], k.parts_bench);
            set_key_if_in_chunk(chunk, base_x, base_z, [1, oy + 1, -2], k.tool_bench);
            set_key_if_in_chunk(chunk, base_x, base_z, [3, oy + 1, -2], k.atomic_bench);
            set_key_if_in_chunk(chunk, base_x, base_z, [-2, oy + 1, 2], k.crafting_table);
            set_key_if_in_chunk(chunk, base_x, base_z, [2, oy + 1, 2], k.wireless_terminal);
            set_key_if_in_chunk(chunk, base_x, base_z, [0, oy, 4], k.drop_pad);
        }

        // 2. Zone 1 Sandbox `(0, 64, 256)` — solid 33x33 starter pad + Core + deposits
        if chunk_overlaps_rect(base_x, base_z, -16, 16, 240, 272) {
            let grass = chunk.state(k.grass_block);
            let dirt = chunk.state(k.dirt);
            fill_pad_in_chunk(chunk, base_x, base_z, 0, oy, 256, 16, grass, deepslate, dirt);
            set_key_if_in_chunk(chunk, base_x, base_z, [0, oy + 1, 256], k.homestead_core);
            set_key_if_in_chunk(chunk, base_x, base_z, [-5, oy, 256], k.stone_deposit);
            set_key_if_in_chunk(chunk, base_x, base_z, [5, oy, 256], k.coal_deposit);
            set_key_if_in_chunk(chunk, base_x, base_z, [0, oy, 251], k.iron_deposit);
        }

        // 3. Zone 2 Bug Clones (all 8 chunk-aligned slots `clone_0..clone_7`)
        let cyan = chunk.state(k.cyan_concrete);
        for slot_idx in 0..MAX_BUG_CLONE_SLOTS {
            let [cx, cy, cz] = clone_slot_origin(slot_idx);
            if chunk_overlaps_rect(base_x, base_z, cx - 10, cx + 10, cz - 10, cz + 10) {
                fill_pad_in_chunk(chunk, base_x, base_z, cx, cy, cz, 10, deepslate, cyan, deepslate);
            }
        }

        // 4. Zone 3 Combat / Wilds Arena `(256, 64, 0)` — `[240..=272, -16..=16]`
        if chunk_overlaps_rect(base_x, base_z, 240, 272, -16, 16) {
            let red = chunk.state(k.red_concrete);
            let wall = chunk.state(k.deepslate_brick_wall);
            let lamp = chunk.state(k.glow_lamp);
            fill_pad_in_chunk(chunk, base_x, base_z, 256, oy, 0, 16, deepslate, red, deepslate);
            for i in -16..=16 {
                set_if_in_chunk(chunk, base_x, base_z, [256 + i, oy + 1, -16], wall);
                set_if_in_chunk(chunk, base_x, base_z, [256 + i, oy + 1, 16], wall);
                set_if_in_chunk(chunk, base_x, base_z, [256 - 16, oy + 1, i], wall);
                set_if_in_chunk(chunk, base_x, base_z, [256 + 16, oy + 1, i], wall);
            }
            for (dx, dz) in [(-15, -15), (15, -15), (-15, 15), (15, 15)] {
                set_if_in_chunk(chunk, base_x, base_z, [256 + dx, oy + 1, dz], lamp);
            }
        }

        // 5. Zone 4 QA Complex `(-256, 64, 0)` — solid floor across the full Galerie (`39×47`) +
        //    Nef Industrielle (`41×38`) footprint (`x ∈ [-276..-236], z ∈ [-23..+62]`) so players
        //    never drop into void while `PendingQaComplexJob` stamps the full Émail Essentiel complex.
        if chunk_overlaps_rect(
            base_x,
            base_z,
            crate::admin_lab_qa::QA_MIN_X,
            crate::admin_lab_qa::QA_MAX_X,
            crate::admin_lab_qa::QA_MIN_Z,
            crate::admin_lab_qa::QA_MAX_Z,
        ) {
            let min_x = crate::admin_lab_qa::QA_MIN_X.max(base_x);
            let max_x = crate::admin_lab_qa::QA_MAX_X.min(base_x + 15);
            let min_z = crate::admin_lab_qa::QA_MIN_Z.max(base_z);
            let max_z = crate::admin_lab_qa::QA_MAX_Z.min(base_z + 15);
            for x in min_x..=max_x {
                for z in min_z..=max_z {
                    chunk.set_block([x, oy, z], smooth);
                    chunk.set_block([x, oy - 1, z], deepslate);
                }
            }
        }

        // 6. Zone 5 Economy Test Bench `(-256, 64, -256)` — radius 10
        if chunk_overlaps_rect(base_x, base_z, -266, -246, -266, -246) {
            let emerald = chunk.state(k.emerald_block);
            fill_pad_in_chunk(chunk, base_x, base_z, -256, oy, -256, 10, andesite, emerald, deepslate);
            set_key_if_in_chunk(chunk, base_x, base_z, [-256, oy + 1, -254], k.wireless_terminal);
            set_key_if_in_chunk(chunk, base_x, base_z, [-254, oy + 1, -254], k.storage_silo);
            set_key_if_in_chunk(chunk, base_x, base_z, [-258, oy + 1, -254], k.dense_silo);
            set_key_if_in_chunk(chunk, base_x, base_z, [-256, oy + 1, -258], k.drop_pad);
        }
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct BugCloneSlot {
    pub slot_index: usize,
    pub source_island_id: String,
    pub snapshot_id: Option<i64>,
    pub cloned_by: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub block_count: u32,
}

#[derive(Clone, Debug)]
pub struct LabGuestInvite {
    pub guest_uuid: u128,
    pub host_admin_uuid: u128,
    pub expires_at: i64,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct MockAhListing {
    pub id: u64,
    pub seller: String,
    pub item_id: String,
    pub qty: u32,
    pub price: u64,
    pub sold: bool,
}

#[derive(Clone, Debug)]
pub struct EconomyTestBench {
    pub mock_credits: u64,
    pub tax_collected: u64,
    pub next_listing_id: u64,
    pub listings: Vec<MockAhListing>,
    pub drones_dispatched: u64,
    pub contracts_completed: u64,
}

impl Default for EconomyTestBench {
    fn default() -> Self {
        Self {
            mock_credits: 100_000,
            tax_collected: 0,
            next_listing_id: 1,
            listings: Vec::new(),
            drones_dispatched: 0,
            contracts_completed: 0,
        }
    }
}

impl EconomyTestBench {
    pub fn list_item(&mut self, seller: &str, item_id: &str, qty: u32, price: u64) -> MockAhListing {
        let id = self.next_listing_id;
        self.next_listing_id += 1;
        let rec = MockAhListing {
            id,
            seller: seller.to_owned(),
            item_id: item_id.to_owned(),
            qty: qty.max(1),
            price: price.max(1),
            sold: false,
        };
        self.listings.push(rec.clone());
        rec
    }

    pub fn buy_listing(&mut self, listing_id: u64) -> Result<(u64, u64), String> {
        let Some(item) = self.listings.iter_mut().find(|l| l.id == listing_id && !l.sold) else {
            return Err(format!("Annonce mock #{listing_id} introuvable ou déjà vendue."));
        };
        if self.mock_credits < item.price {
            return Err(format!(
                "Crédits mock insuffisants ({} < {}).",
                self.mock_credits, item.price
            ));
        }
        let tax = ((item.price as f64) * MOCK_AH_TAX_RATE).round() as u64;
        let net = item.price.saturating_sub(tax);
        self.mock_credits -= item.price;
        self.tax_collected += tax;
        item.sold = true;
        Ok((net, tax))
    }

    pub fn dispatch_drones(&mut self, count: u64) -> (u64, u64) {
        let n = count.clamp(1, 500);
        self.drones_dispatched += n;
        let est_watts = n * 45;
        (self.drones_dispatched, est_watts)
    }

    pub fn complete_contract(&mut self) -> (u64, u64) {
        self.contracts_completed += 1;
        let reward = 2_500;
        self.mock_credits += reward;
        (self.contracts_completed, reward)
    }
}

/// Ticket-backed async Zone 1 Sandbox preset stamping job (never writes into unloaded chunks!).
struct PendingPresetJob {
    player_uuid: u128,
    preset: String,
    tickets: Vec<ChunkRequestTicket>,
    requested: bool,
}

/// Ticket-backed async Zone 2 Bug Clone stamping job (never writes into unloaded chunks!).
struct PendingCloneJob {
    island_id: String,
    snapshot_id: Option<i64>,
    actor: String,
    teleport_player: Option<u128>,
    slot_index: usize,
    voxel_snap: Option<island_store::IslandVoxelSnapshot>,
    tickets: Vec<ChunkRequestTicket>,
    requested: bool,
}

/// Ticket-backed async Zone 4 QA Complex stamping job (24 chunks around `[-256, 64, 0]`).
struct PendingQaComplexJob {
    notify_player: Option<u128>,
    teleport_on_done: bool,
    tickets: Vec<ChunkRequestTicket>,
    requested: bool,
}

/// Queued arrival waiting for lazy-opened `baf2_engine:admin_lab` to report `is_open`.
pub struct PendingLabArrival {
    pub uuid: u128,
    pub zone: AdminLabZone,
    pub custom_target: Option<([f64; 3], [f32; 2])>,
    pub resumed: bool,
}

pub struct AdminLabInner {
    pub open_requested: bool,
    pub empty_since_tick: Option<u64>,
    pub low_tps_streak: u32,
    pub sim_paused: bool,
    pub sim_step_budget: u32,
    pub infinite_power: bool,
    pub arena_pvp_enabled: bool,
    pub dummy_entity_id: Option<u32>,
    pub dummy_damage_total: f64,
    pub dummy_hits: u64,
    pub dummy_first_hit_at: Option<i64>,
    pub pending_dummy_msgs: VecDeque<String>,
    pub pending_arrivals: Vec<PendingLabArrival>,
    pending_presets: Vec<PendingPresetJob>,
    pending_clones: Vec<PendingCloneJob>,
    qa_complex_stamped: bool,
    pending_qa_entity_purge: bool,
    pending_qa_complex: Option<PendingQaComplexJob>,
    pending_qa_refill: Option<u128>,
    lab_sim: crate::admin_lab_qa::AdminLabSim,
    pub active_clones: HashMap<usize, BugCloneSlot>,
    pub guest_invites: HashMap<u128, LabGuestInvite>,
    pub eco_bench: EconomyTestBench,
}

impl Default for AdminLabInner {
    fn default() -> Self {
        Self {
            open_requested: false,
            empty_since_tick: None,
            low_tps_streak: 0,
            sim_paused: false,
            sim_step_budget: 0,
            // Zone 4 Nef showroom runs continuously day & night unless Staff toggles `/admin lab power`.
            infinite_power: true,
            arena_pvp_enabled: false,
            dummy_entity_id: None,
            dummy_damage_total: 0.0,
            dummy_hits: 0,
            dummy_first_hit_at: None,
            pending_dummy_msgs: VecDeque::new(),
            pending_arrivals: Vec::new(),
            pending_presets: Vec::new(),
            pending_clones: Vec::new(),
            qa_complex_stamped: false,
            // Purge any persisted `item_display` entities from disk on first active Lab tick.
            pending_qa_entity_purge: true,
            pending_qa_complex: None,
            pending_qa_refill: None,
            lab_sim: crate::admin_lab_qa::AdminLabSim::default(),
            active_clones: HashMap::new(),
            guest_invites: HashMap::new(),
            eco_bench: EconomyTestBench::default(),
        }
    }
}

#[derive(Clone, Default)]
pub struct AdminLabRuntime {
    pub inner: Arc<Mutex<AdminLabInner>>,
}

/// Registers the `baf2_engine:admin_lab_gen` procedural chunk generator and
/// `baf2_engine:admin_lab_template` dimension type during `Hooks::register`.
pub fn register_admin_lab_dimension_template(registrar: &mut dyn Registrar) {
    let keys = AdminLabBlockKeys::from_registrar(registrar);
    registrar.register_chunk_generator("admin_lab_gen", AdminLabChunkGenerator { keys });
    registrar.register_dimension(
        "admin_lab_template",
        DimensionSettings {
            min_y: 0,
            height: 256,
            logical_height: 256,
            has_skylight: true,
            has_ceiling: false,
            generator: GEN_ADMIN_LAB_ID.to_owned(),
            biome: "minecraft:plains".to_owned(),
            biome_source: BiomeSourceKind::Fixed,
            has_fixed_time: false,
            skybox: "overworld".to_owned(),
            sky_light_level: 15.0,
            sea_level: Some(62),
            bed_can_sleep: "never".to_owned(),
            bed_can_set_spawn: "never".to_owned(),
            day_cycle: "overworld".to_owned(),
            ..DimensionSettings::default()
        },
    );
}

pub fn clone_slot_origin(slot_index: usize) -> [i32; 3] {
    let idx = (slot_index % MAX_BUG_CLONE_SLOTS) as i32;
    let grid_x = idx - 3; // [-3..=+4] * 256 -> zero overlap with Hub (0,0) or Eco (-256,-256)
    let x = if grid_x == -1 { 5 * 256 } else { grid_x * 256 };
    [x, 64, -256]
}

/// Exact Zone 3 Combat/Wilds Arena bounds (`[240..=272, -16..=16]`), matching physical perimeter walls
/// and the client 3D wireframe overlay (`baf2-ui/src/admin_debug.rs`).
pub fn is_pos_in_arena(pos: [i32; 3]) -> bool {
    (240..=272).contains(&pos[0]) && (-16..=16).contains(&pos[2])
}

fn open_lab_dimension_request() -> RuntimeLevel {
    RuntimeLevel::new(
        DIM_ADMIN_LAB_TEMPLATE,
        RuntimeGenerator::Mod(GEN_ADMIN_LAB_ID.to_owned()),
        0xAD1A_B001,
    )
}

impl AdminLabRuntime {
    fn ensure_dimension_opening(&self, host: &mut dyn ServerHost) -> bool {
        if host.runtime_levels().is_open(DIM_ADMIN_LAB) {
            return true;
        }
        match host
            .runtime_levels()
            .open(DIM_ADMIN_LAB, open_lab_dimension_request())
        {
            Ok(_) => log::info!("baf2_engine: lazy-opening Admin Lab dimension '{DIM_ADMIN_LAB}' (procedural generator)"),
            Err(e) => log::debug!("baf2_engine: Admin Lab open note: {e:?}"),
        }
        if let Ok(mut g) = self.inner.lock() {
            g.open_requested = true;
            g.empty_since_tick = None;
            g.pending_qa_entity_purge = true;
        }
        false
    }

    /// Removes all belt items on `pos` inside `AdminLabSim` (interactive break/click in Zone 4).
    pub fn clear_lab_belt_tile(&self, host: &mut dyn ServerHost, pos: [i32; 3]) -> Vec<String> {
        let mut sim = {
            let Ok(mut g) = self.inner.lock() else {
                return Vec::new();
            };
            std::mem::take(&mut g.lab_sim)
        };
        let recovered = sim.belts.clear_tile(host, pos);
        sim.machine_anim.remove(host, pos);
        if let Ok(mut g) = self.inner.lock() {
            g.lab_sim = sim;
        }
        recovered
    }

    pub fn collect_lab_belt_tile(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        player: PlayerRef,
        pos: [i32; 3],
    ) -> Option<usize> {
        let mut sim = {
            let Ok(mut g) = self.inner.lock() else {
                return Some(0);
            };
            std::mem::take(&mut g.lab_sim)
        };
        let collected = sim.belts.collect_tile(host, level, player, pos);
        if let Ok(mut g) = self.inner.lock() {
            g.lab_sim = sim;
        }
        collected
    }

    /// Inserts an item by hand onto a belt tile inside `AdminLabSim`.
    pub fn try_insert_lab_belt_item(
        &self,
        host: &mut dyn ServerHost,
        pos: [i32; 3],
        item_id: &str,
        facing: &str,
    ) -> bool {
        let mut sim = {
            let Ok(mut g) = self.inner.lock() else {
                return false;
            };
            std::mem::take(&mut g.lab_sim)
        };
        let ok = sim.belts.try_insert(host, pos, item_id, facing);
        if let Ok(mut g) = self.inner.lock() {
            g.lab_sim = sim;
        }
        ok
    }

    /// Clears stale `entry_facing` curve tangents on `pos` inside `AdminLabSim` after rotation.
    pub fn clear_lab_belt_entry_facing(&self, pos: [i32; 3]) {
        if let Ok(mut g) = self.inner.lock() {
            g.lab_sim.belts.clear_tile_entry_facing(pos);
        }
    }

    /// Purges all `minecraft:item_display` and `minecraft:block_display` entities inside `DIM_ADMIN_LAB`
    /// before clean shutdown so no transient belt/machine displays are persisted into region files on disk.
    pub fn purge_displays_on_shutdown(&self, host: &mut dyn ServerHost) {
        if host.runtime_levels().is_open(DIM_ADMIN_LAB) {
            let _ = host.commands().run_command(&format!(
                "execute in {DIM_ADMIN_LAB} run kill @e[type=minecraft:item_display]"
            ));
            let _ = host.commands().run_command(&format!(
                "execute in {DIM_ADMIN_LAB} run kill @e[type=minecraft:block_display]"
            ));
        }
        if let Ok(mut g) = self.inner.lock() {
            g.lab_sim = crate::admin_lab_qa::AdminLabSim::default();
            g.pending_qa_entity_purge = true;
        }
    }

    /// Queues lazy opening of `baf2_engine:admin_lab` and entry of `player` into `zone`.
    /// Automatically puts the player into `/staff` survival quarantine first (ACID save + wipe).
    pub fn request_enter(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
        zone: AdminLabZone,
    ) -> Result<(), String> {
        self.request_enter_at(host, db, staff, player, zone, None, None, false)
    }

    /// Like [`Self::request_enter`], allowing an exact `(pos, rot)` target inside `DIM_ADMIN_LAB`
    /// and an explicit survival return fallback (used when seamlessly resuming an Admin Lab session
    /// across restarts/reloads).
    #[allow(clippy::too_many_arguments)]
    pub fn request_enter_at(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
        zone: AdminLabZone,
        custom_target: Option<([f64; 3], [f32; 2])>,
        survival_return_override: Option<(String, [f64; 3])>,
        resumed: bool,
    ) -> Result<(), String> {
        let uuid = player.uuid();
        if !staff.is_in_staff_mode(uuid) {
            staff.enter_staff_mode_with_return(host, db, player, survival_return_override, !resumed)?;
        }

        if !self.ensure_dimension_opening(host) {
            if let Ok(mut g) = self.inner.lock() {
                g.pending_arrivals.retain(|a| a.uuid != uuid);
                g.pending_arrivals.push(PendingLabArrival {
                    uuid,
                    zone,
                    custom_target,
                    resumed,
                });
            }
            let _ = player.tell(
                host,
                Text::literal(if resumed {
                    format!(
                        "[Admin Lab] Réouverture de l'Admin Lab en cours… reprise de votre position dans {} imminente.",
                        zone.label_fr()
                    )
                } else {
                    format!(
                        "[Admin Lab] Ouverture paresseuse de la dimension en cours… téléportation vers {} imminente.",
                        zone.label_fr()
                    )
                }),
            );
            return Ok(());
        }

        self.teleport_into_open_lab_at(host, staff, player, zone, custom_target, resumed);
        Ok(())
    }

    /// Detaches a Staff member from `DIM_ADMIN_LAB` while keeping their `/staff` survival quarantine
    /// active (e.g. `/admin visit <player>` from inside Admin Lab): wipes Creative/Lab items, switches
    /// back to Survival with Staff fly/god preserved, and clears `in_admin_lab` so the anti-escape
    /// sweep never bounces them back to old survival coordinates.
    pub fn detach_lab_keeping_staff_mode(
        &self,
        host: &mut dyn ServerHost,
        staff: &StaffRuntime,
        player: PlayerRef,
    ) {
        let uuid = player.uuid();
        clear_player_inventory(host, player);
        let _ = player.set_game_mode(host, GameMode::Survival);
        if let Ok(mut g) = self.inner.lock() {
            g.pending_arrivals.retain(|a| a.uuid != uuid);
        }
        if let Ok(mut sg) = staff.inner.lock()
            && let Some(sess) = sg.sessions.get_mut(&uuid)
        {
            sess.in_admin_lab = false;
            sess.lab_zone = None;
        }
        staff.enforce_staff_abilities(host, player);
    }

    /// Exits `baf2_engine:admin_lab` and restores survival inventory & position cleanly.
    pub fn leave_lab(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
    ) -> Result<(), String> {
        let uuid = player.uuid();
        if let Ok(mut g) = self.inner.lock() {
            g.pending_arrivals.retain(|a| a.uuid != uuid);
            g.guest_invites.remove(&uuid);
        }
        staff.exit_staff_mode(host, db, player, true)?;
        // Also evict any temporary lab guests hosted by this Admin!
        self.evict_guests_of_admin(host, db, staff, uuid);
        Ok(())
    }

    /// Fail-closed anti-escape guard: if `player` is currently in `DIM_ADMIN_LAB` (or flagged
    /// `in_admin_lab`), atomically wipes their Lab inventory/Creative mode and restores survival
    /// state BEFORE any teleport out of `admin_lab` (`/home`, `/hub`, `/wilds`, `/visit`).
    pub fn ensure_clean_exit_if_leaving_lab(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
    ) -> bool {
        let uuid = player.uuid();
        let in_dim = crate::player_dim_id(&*host, player) == DIM_ADMIN_LAB;
        if !in_dim && !staff.is_in_admin_lab(uuid) {
            return false;
        }
        let _ = self.leave_lab(host, db, staff, player);
        true
    }

    fn allocate_clone_slot(&self) -> usize {
        let g = self.inner.lock().unwrap();
        (0..MAX_BUG_CLONE_SLOTS)
            .find(|i| {
                !g.active_clones.contains_key(i)
                    && !g.pending_clones.iter().any(|p| p.slot_index == *i)
            })
            .unwrap_or(0)
    }

    /// Auto-opens `DIM_ADMIN_LAB` if currently unloaded at rest and queues a ticket-backed clone
    /// (used by Back-Office RPC so chunks are guaranteed loaded before stamping!).
    pub fn queue_or_clone_island(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        history: Option<&IslandHistoryDb>,
        island_id: &str,
        snapshot_id: Option<i64>,
        actor: &str,
    ) -> Result<String, String> {
        let voxel_snap = load_voxel_snapshot_for_clone(db, history, island_id, snapshot_id)?;
        let slot_index = self.allocate_clone_slot();
        self.ensure_dimension_opening(host);
        if let Ok(mut g) = self.inner.lock() {
            g.empty_since_tick = None;
            g.pending_clones.push(PendingCloneJob {
                island_id: island_id.to_owned(),
                snapshot_id,
                actor: actor.to_owned(),
                teleport_player: None,
                slot_index,
                voxel_snap: Some(voxel_snap),
                tickets: Vec::new(),
                requested: false,
            });
        }
        Ok(format!("queued:{island_id}:clone_{slot_index}"))
    }

    /// Interactive player command/UI clone: enforces Admin Lab quarantine first, loads target clone
    /// chunks with transient tickets, stamps all blocks cleanly, and teleports the Admin on arrival.
    #[allow(clippy::too_many_arguments)]
    pub fn request_clone_for_player(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        history: Option<&IslandHistoryDb>,
        staff: &StaffRuntime,
        player: PlayerRef,
        island_id: &str,
        snapshot_id: Option<i64>,
        actor: &str,
    ) -> Result<String, String> {
        let voxel_snap = load_voxel_snapshot_for_clone(db, history, island_id, snapshot_id)?;
        let uuid = player.uuid();
        if !staff.is_in_admin_lab(uuid) || crate::player_dim_id(&*host, player) != DIM_ADMIN_LAB {
            self.request_enter(host, db, staff, player, AdminLabZone::BugClone)?;
        }
        let slot_index = self.allocate_clone_slot();
        if let Ok(mut g) = self.inner.lock() {
            g.empty_since_tick = None;
            g.pending_clones.push(PendingCloneJob {
                island_id: island_id.to_owned(),
                snapshot_id,
                actor: actor.to_owned(),
                teleport_player: Some(uuid),
                slot_index,
                voxel_snap: Some(voxel_snap),
                tickets: Vec::new(),
                requested: false,
            });
        }
        Ok(format!(
            "[Admin Lab · Zone 2] Clonage de '{island_id}' sur clone_{slot_index} en cours (chargement chunks sécurisé)…"
        ))
    }

    pub fn is_invited_guest(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.guest_invites.contains_key(&uuid))
    }

    pub fn has_pending_arrival(&self, uuid: u128) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.pending_arrivals.iter().any(|a| a.uuid == uuid))
    }

    pub fn is_arena_pvp_enabled(&self) -> bool {
        self.inner.lock().ok().is_some_and(|g| g.arena_pvp_enabled)
    }

    /// Live snapshot of active Bug Clone slots (`0..8`) for In-Game Console V2 & Web `/admin`.
    pub fn snapshot_lab_slots(&self, now: i64) -> Vec<horizon_baf2_proto::StaffLabSlotEntry> {
        let Ok(g) = self.inner.lock() else {
            return Vec::new();
        };
        let mut out: Vec<horizon_baf2_proto::StaffLabSlotEntry> = g
            .active_clones
            .values()
            .filter(|c| c.expires_at > now)
            .map(|c| horizon_baf2_proto::StaffLabSlotEntry {
                slot_index: c.slot_index,
                source_island_id: c.source_island_id.clone(),
                cloned_by: c.cloned_by.clone(),
                block_count: c.block_count,
                expires_in_secs: c.expires_at.saturating_sub(now).max(0) as u64,
            })
            .collect();
        out.sort_by_key(|s| s.slot_index);
        out
    }

    /// Live snapshot of invited non-staff guests inside Admin Lab.
    pub fn snapshot_lab_guests(
        &self,
        online_names: &HashMap<u128, (String, String)>,
        now: i64,
    ) -> Vec<horizon_baf2_proto::StaffLabGuestEntry> {
        let Ok(g) = self.inner.lock() else {
            return Vec::new();
        };
        let mut out: Vec<horizon_baf2_proto::StaffLabGuestEntry> = g
            .guest_invites
            .values()
            .filter(|inv| inv.expires_at > now)
            .map(|inv| {
                let name = online_names
                    .get(&inv.guest_uuid)
                    .map(|(n, _)| n.clone())
                    .unwrap_or_else(|| crate::format_uuid_dashed(inv.guest_uuid));
                horizon_baf2_proto::StaffLabGuestEntry {
                    name,
                    uuid: crate::format_uuid_dashed(inv.guest_uuid),
                    expires_in_secs: inv.expires_at.saturating_sub(now).max(0) as u64,
                }
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Structured JSON status for `GET /internal/admin/lab/status` (Web `/admin` parity).
    pub fn status_json(
        &self,
        staff: &StaffRuntime,
        online_names: &HashMap<u128, (String, String)>,
        now: i64,
    ) -> serde_json::Value {
        let (lab_open, lab_players, lab_sim_paused, lab_roster) = match staff.inner.lock() {
            Ok(sg) => {
                let mut roster = Vec::new();
                for (&uid, sess) in &sg.sessions {
                    if sess.in_admin_lab {
                        let name = online_names
                            .get(&uid)
                            .map(|(n, _)| n.clone())
                            .unwrap_or_else(|| crate::format_uuid_dashed(uid));
                        roster.push(serde_json::json!({
                            "uuid": crate::format_uuid_dashed(uid),
                            "name": name,
                            "zone": sess.lab_zone.map(|z| z.key()).unwrap_or("hub"),
                        }));
                    }
                }
                (sg.lab_open, sg.lab_players, sg.lab_sim_paused, roster)
            }
            Err(_) => (false, 0, false, Vec::new()),
        };
        let (arena_pvp, infinite_power, pending_clones) = match self.inner.lock() {
            Ok(g) => (g.arena_pvp_enabled, g.infinite_power, g.pending_clones.len()),
            Err(_) => (false, false, 0),
        };
        serde_json::json!({
            "open": lab_open,
            "players_count": lab_players,
            "players": lab_roster,
            "sim_paused": lab_sim_paused,
            "arena_pvp": arena_pvp,
            "infinite_power": infinite_power,
            "pending_clones": pending_clones,
            "max_slots": MAX_BUG_CLONE_SLOTS,
            "slots": self.snapshot_lab_slots(now),
            "guests": self.snapshot_lab_guests(online_names, now),
            "server_supported": true,
        })
    }

    /// Resets a Bug Clone slot (`0..8`) cleanly and removes its metadata.
    pub fn reset_clone_slot(&self, host: &mut dyn ServerHost, slot_index: usize) -> Result<String, String> {
        if slot_index >= MAX_BUG_CLONE_SLOTS {
            return Err(format!("Slot clone invalide (0..{}).", MAX_BUG_CLONE_SLOTS - 1));
        }
        if let Ok(mut g) = self.inner.lock() {
            g.active_clones.remove(&slot_index);
            g.pending_clones.retain(|j| j.slot_index != slot_index);
        }
        if let Some(level) = host.level(DIM_ADMIN_LAB) {
            let [ox, oy, oz] = clone_slot_origin(slot_index);
            if let (Some(air), Some(deepslate), Some(cyan)) = (
                host.block_state_id("minecraft:air"),
                host.block_state_id("minecraft:polished_deepslate"),
                host.block_state_id("minecraft:cyan_concrete"),
            ) {
                for x in (ox - 12)..=(ox + 12) {
                    for z in (oz - 12)..=(oz + 12) {
                        for y in (oy + 1)..=(oy + 16) {
                            let _ = level.set_block(host, [x, y, z], air, BlockUpdateFlags::NONE);
                        }
                        if (x - ox).abs() <= 10 && (z - oz).abs() <= 10 {
                            let top = if (x - ox).abs() == 10 || (z - oz).abs() == 10 {
                                cyan
                            } else {
                                deepslate
                            };
                            let _ = level.set_block(host, [x, oy, z], top, BlockUpdateFlags::NONE);
                        }
                    }
                }
            }
        }
        Ok(format!("Slot Bug Clone #{slot_index} réinitialisé."))
    }

    /// Teleports a Staff member directly onto Bug Clone slot `0..8` (auto-entering Lab quarantine if needed).
    pub fn teleport_to_clone_slot(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
        slot_index: usize,
    ) -> Result<String, String> {
        if slot_index >= MAX_BUG_CLONE_SLOTS {
            return Err(format!("Slot clone invalide (0..{}).", MAX_BUG_CLONE_SLOTS - 1));
        }
        if !staff.is_in_admin_lab(player.uuid()) || crate::player_dim_id(&*host, player) != DIM_ADMIN_LAB {
            self.request_enter(host, db, staff, player, AdminLabZone::BugClone)?;
        }
        if host.runtime_levels().is_open(DIM_ADMIN_LAB) {
            let [ox, oy, oz] = clone_slot_origin(slot_index);
            let _ = EntityRef::from(player).teleport_to_level(
                host,
                DIM_ADMIN_LAB,
                [f64::from(ox) + 0.5, f64::from(oy) + 2.0, f64::from(oz) + 0.5],
                Some([180.0, 10.0]),
            );
            staff.enforce_staff_abilities(host, player);
        }
        Ok(format!("Téléporté sur Bug Clone slot #{slot_index}."))
    }

    /// Evicts a specific invited guest from Admin Lab and restores their survival inventory immediately.
    pub fn evict_guest_by_uuid(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        guest_uuid: u128,
    ) -> Result<String, String> {
        let removed = self
            .inner
            .lock()
            .ok()
            .is_some_and(|mut g| g.guest_invites.remove(&guest_uuid).is_some());
        if let Some(p) = host.player(guest_uuid)
            && (removed || staff.is_in_admin_lab(guest_uuid))
        {
            let name = p.name(&*host).unwrap_or_else(|| "Invité".into());
            let _ = p.tell(
                host,
                Text::literal("[Admin Lab] Votre session invitée a été terminée par un Administrateur — retour en survie."),
            );
            let _ = self.leave_lab(host, db, staff, p);
            return Ok(format!("Invité {name} expulsé du Lab et restauré en survie."));
        }
        if removed {
            Ok("Invitation Lab révoquée.".into())
        } else {
            Err("Aucun invité Lab actif pour cet identifiant.".into())
        }
    }

    /// Evicts everyone currently in `DIM_ADMIN_LAB` cleanly back to survival and unloads the dimension now.
    pub fn close_lab_now(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
    ) -> Result<String, String> {
        let in_lab: Vec<PlayerRef> = host
            .players()
            .server_players()
            .into_iter()
            .filter(|&p| {
                crate::player_dim_id(&*host, p) == DIM_ADMIN_LAB || staff.is_in_admin_lab(p.uuid())
            })
            .collect();
        let evacuated = in_lab.len();
        for p in in_lab {
            let _ = self.leave_lab(host, db, staff, p);
        }
        let mut old_sim = {
            let mut g = self.inner.lock().unwrap();
            g.guest_invites.clear();
            g.pending_arrivals.clear();
            g.pending_presets.clear();
            g.pending_clones.clear();
            if let Some(mut job) = g.pending_qa_complex.take() {
                for t in job.tickets.drain(..) {
                    let _ = t.release(host);
                }
            }
            g.qa_complex_stamped = false;
            g.pending_qa_entity_purge = true;
            g.dummy_entity_id = None;
            g.open_requested = false;
            g.empty_since_tick = None;
            std::mem::take(&mut g.lab_sim)
        };
        if host.runtime_levels().is_open(DIM_ADMIN_LAB) {
            let _ = host.commands().run_command(&format!(
                "execute in {DIM_ADMIN_LAB} run kill @e[type=minecraft:item_display]"
            ));
            let _ = host.commands().run_command(&format!(
                "execute in {DIM_ADMIN_LAB} run kill @e[type=minecraft:block_display]"
            ));
        }
        old_sim.clear(host);
        let unloaded = if host.runtime_levels().is_open(DIM_ADMIN_LAB) {
            host.runtime_levels().unload(DIM_ADMIN_LAB).is_ok()
        } else {
            true
        };
        if let Ok(mut sg) = staff.inner.lock() {
            sg.lab_open = !unloaded;
            sg.lab_players = 0;
        }
        Ok(format!(
            "Admin Lab fermé ({evacuated} joueur(s) restaurés en survie, dimension déchargée={unloaded})."
        ))
    }

    /// Clears non-player entities inside `DIM_ADMIN_LAB` (`kill @e[type=!player]` scoped to Admin Lab).
    pub fn clear_lab_entities(&self, host: &mut dyn ServerHost) -> Result<String, String> {
        if !host.runtime_levels().is_open(DIM_ADMIN_LAB) {
            return Err("L'Admin Lab est actuellement fermé.".into());
        }
        let _ = host.commands().run_command(&format!(
            "execute in {DIM_ADMIN_LAB} run kill @e[type=!minecraft:player]"
        ));
        let mut old_sim = {
            let mut g = self.inner.lock().unwrap();
            g.dummy_entity_id = None;
            g.dummy_damage_total = 0.0;
            g.dummy_hits = 0;
            g.dummy_first_hit_at = None;
            g.pending_qa_entity_purge = true;
            std::mem::take(&mut g.lab_sim)
        };
        old_sim.clear(host);
        Ok("Entités non-joueurs purgées dans l'Admin Lab.".into())
    }

    pub fn invite_guest(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        admin: PlayerRef,
        guest: PlayerRef,
        minutes: u64,
    ) -> Result<(), String> {
        let mins = minutes.clamp(1, 60);
        let expires_at = unix_now() + (mins as i64) * 60;
        if let Ok(mut g) = self.inner.lock() {
            g.guest_invites.insert(
                guest.uuid(),
                LabGuestInvite {
                    guest_uuid: guest.uuid(),
                    host_admin_uuid: admin.uuid(),
                    expires_at,
                },
            );
        }
        self.request_enter(host, db, staff, guest, AdminLabZone::Hub)?;
        let _ = guest.tell(
            host,
            Text::literal(format!(
                "[Admin Lab] Invité par un Administrateur pour {mins} min (inventaire survie sauvegardé et isolé — retour auto en survie à la sortie)."
            )),
        );
        Ok(())
    }

    pub fn evict_guests_of_admin(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        admin_uuid: u128,
    ) {
        let to_evict: Vec<u128> = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            let list: Vec<u128> = g
                .guest_invites
                .values()
                .filter(|inv| inv.host_admin_uuid == admin_uuid)
                .map(|inv| inv.guest_uuid)
                .collect();
            for uid in &list {
                g.guest_invites.remove(uid);
            }
            list
        };
        for uid in to_evict {
            if let Some(p) = host.player(uid) {
                let _ = p.tell(
                    host,
                    Text::literal("[Admin Lab] L'administrateur hôte a quitté le Lab — retour automatique en survie."),
                );
                let _ = staff.exit_staff_mode(host, db, p, false);
            }
        }
    }

    fn teleport_into_open_lab_at(
        &self,
        host: &mut dyn ServerHost,
        staff: &StaffRuntime,
        player: PlayerRef,
        zone: AdminLabZone,
        custom_target: Option<([f64; 3], [f32; 2])>,
        resumed: bool,
    ) {
        let (target_pos, target_rot) = match custom_target {
            Some((pos, rot)) => (
                crate::player_location::sanitize_admin_lab_pos(pos, zone),
                crate::player_location::sanitize_rot(rot),
            ),
            None => (
                zone.spawn_pos(),
                if zone == AdminLabZone::QaShowroom {
                    [0.0, 8.0]
                } else {
                    [180.0, 0.0]
                },
            ),
        };
        if zone == AdminLabZone::QaShowroom
            && let Ok(mut g) = self.inner.lock()
            && !g.qa_complex_stamped
            && g.pending_qa_complex.is_none()
        {
            g.pending_qa_complex = Some(PendingQaComplexJob {
                notify_player: Some(player.uuid()),
                teleport_on_done: false,
                tickets: Vec::new(),
                requested: false,
            });
        }
        let _ = EntityRef::from(player).teleport_to_level(
            host,
            DIM_ADMIN_LAB,
            target_pos,
            Some(target_rot),
        );
        let _ = player.set_velocity(host, [0.0, 0.0, 0.0]);
        let _ = player.set_game_mode(host, GameMode::Creative);
        if let Ok(mut g) = staff.inner.lock() {
            let sess = g.sessions.entry(player.uuid()).or_default();
            sess.in_admin_lab = true;
            sess.lab_zone = Some(zone);
            sess.flying = true;
            sess.god_mode = true;
            g.lab_open = true;
        }
        // Re-apply Staff flight permission & god mode (`may_fly = true`, preserving natural double-Space).
        // When resuming a mid-air Admin Lab position (no solid floor beneath), engage hover once so
        // the Staff member doesn't drop from altitude on reconnect.
        let resumed_midair = resumed
            && host
                .level(DIM_ADMIN_LAB)
                .is_some_and(|lvl| !crate::player_location::has_safe_floor_below(&*host, lvl, target_pos));
        if resumed_midair {
            staff.rescue_staff_flight(host, player);
        } else {
            staff.enforce_staff_abilities(host, player);
        }
        let _ = player.tell(
            host,
            Text::literal(if resumed {
                format!(
                    "[Admin Lab] Session reprise sur place dans {}. Tapez /admin lab leave pour revenir en survie.",
                    zone.label_fr()
                )
            } else {
                format!(
                    "[Admin Lab] Bienvenue dans {}. Utilisez /admin lab <hub|sandbox|clone|arena|showroom|eco|leave> ou la touche Staff (V par défaut).",
                    zone.label_fr()
                )
            }),
        );
    }

    /// Applies a 1-click Sandbox preset (`T1`, `T5`, `T10`, `T15`, `ALL`) in Zone 1 (`[0, 64, +256]`).
    /// Auto-enters Lab quarantine if called from outside Lab, and uses transient `ChunkRequestTicket`s
    /// so every preset block is stamped onto loaded chunks (zero silent drops!).
    pub fn apply_sandbox_preset(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
        preset_raw: &str,
    ) -> Result<String, String> {
        let preset = preset_raw.trim().to_ascii_uppercase();
        if !matches!(
            preset.as_str(),
            "ALL" | "SHOWCASE" | "T1" | "1" | "T5" | "5" | "T10" | "10" | "T15" | "15"
        ) {
            return Err("Presets disponibles : T1, T5, T10, T15, ALL.".into());
        }

        let uuid = player.uuid();
        if !staff.is_in_admin_lab(uuid) || crate::player_dim_id(&*host, player) != DIM_ADMIN_LAB {
            self.request_enter(host, db, staff, player, AdminLabZone::Sandbox)?;
        }

        if let Ok(mut g) = self.inner.lock() {
            g.empty_since_tick = None;
            g.pending_presets.retain(|p| p.player_uuid != uuid);
            g.pending_presets.push(PendingPresetJob {
                player_uuid: uuid,
                preset: preset.clone(),
                tickets: Vec::new(),
                requested: false,
            });
        }
        Ok(format!(
            "Génération du preset {preset} en Zone 1 (chargement des chunks en cours)…"
        ))
    }

    /// Grants one of the 3 curated Staff testing kits (`starter`, `atomic`, `nova`) strictly inside `DIM_ADMIN_LAB`.
    pub fn grant_lab_kit(
        &self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        kit_name: &str,
    ) -> Result<String, String> {
        if crate::player_dim_id(&*host, player) != DIM_ADMIN_LAB {
            return Err("Les kits Admin Lab ne peuvent être distribués que dans l'Admin Lab.".into());
        }
        let items: &[(&str, u32)] = match kit_name.trim().to_ascii_lowercase().as_str() {
            "starter" | "t1" => &[
                ("baf2:wrench", 1),
                ("baf2:iron_hammer", 1),
                ("baf2:machine_bench", 1),
                ("baf2:burner_drill", 4),
                ("baf2:smelter", 4),
                ("baf2:crusher", 4),
                ("baf2:conveyor_belt", 64),
                ("minecraft:coal", 64),
                ("baf2:recall_beacon", 1),
            ],
            "atomic" | "t10" => &[
                ("baf2:wrench", 1),
                ("baf2:vein_breaker", 1),
                ("baf2:arc_caster", 1),
                ("baf2:electric_drill", 4),
                ("baf2:solar_panel", 8),
                ("baf2:battery_cell", 16),
                ("baf2:reactor_frame", 32),
                ("baf2:reactor_core", 1),
                ("baf2:fuel_rod", 4),
                ("baf2:reactor_port", 2),
                ("baf2:fluid_pipe", 32),
                ("baf2:fast_belt", 64),
            ],
            "nova" | "t15" | "endgame" => &[
                ("baf2:wrench", 1),
                ("baf2:nova_helmet", 1),
                ("baf2:nova_chestplate", 1),
                ("baf2:nova_leggings", 1),
                ("baf2:nova_boots", 1),
                ("baf2:arc_caster", 1),
                ("baf2:nova_coupler", 16),
                ("baf2:express_belt", 64),
                ("baf2:dense_silo", 8),
                ("baf2:collider", 1),
                ("baf2:laser", 4),
                ("baf2:star_forge", 1),
                ("baf2:wireless_terminal", 1),
            ],
            _ => return Err("Kits disponibles : starter, atomic, nova.".into()),
        };
        let mut given = 0u32;
        for &(id, qty) in items {
            if crate::give_item(host, player, id, qty) {
                given += 1;
            }
        }
        Ok(format!(
            "Kit '{}' équipé ({given} piles distribuées, quarantaine Admin Lab).",
            kit_name.trim()
        ))
    }

    /// Zone 3: Arena controls (`pvp`, `dummy`, `reset`, `spawn <mob>`).
    /// Always enforces Lab quarantine before any teleport into `DIM_ADMIN_LAB`!
    pub fn handle_arena_action(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
        action: &str,
    ) -> Result<String, String> {
        let mut parts = action.trim().splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next().unwrap_or("").trim();

        if cmd == "pvp" || cmd == "toggle_pvp" {
            let next = {
                let mut g = self.inner.lock().unwrap();
                g.arena_pvp_enabled = !g.arena_pvp_enabled;
                g.arena_pvp_enabled
            };
            return Ok(format!(
                "Arène Zone 3 : mode {}.",
                if next {
                    "PvP ACTIF (Combat Tag 15 s testable)"
                } else {
                    "Safe (PvP OFF)"
                }
            ));
        }

        if !staff.is_in_admin_lab(player.uuid()) || crate::player_dim_id(&*host, player) != DIM_ADMIN_LAB {
            self.request_enter(host, db, staff, player, AdminLabZone::CombatWilds)?;
            return Ok("Entrée en Arène Zone 3 en cours — relancez l'action une fois arrivé.".into());
        }
        let Some(level) = host.level(DIM_ADMIN_LAB) else {
            return Err("Entrez d'abord dans l'Admin Lab (/admin lab arena).".into());
        };

        match cmd.as_str() {
            "dummy" => {
                let spawned = level.spawn_mob(host, "minecraft:iron_golem", [256.5, 65.0, 5.5], SpawnReason::Command);
                if let Some(ent) = spawned {
                    if let Ok(mut g) = self.inner.lock() {
                        g.dummy_entity_id = Some(ent.id());
                        g.dummy_damage_total = 0.0;
                        g.dummy_hits = 0;
                        g.dummy_first_hit_at = None;
                    }
                    Ok("Mannequin DPS apparu en Zone 3 (256, 65, 5) — frappez-le pour mesurer le DPS.".into())
                } else {
                    Err("Téléportez-vous d'abord en Zone 3 (/admin lab arena) pour charger le chunk de l'Arène.".into())
                }
            }
            "reset" => {
                provision_combat_arena(host, level);
                if let Ok(mut g) = self.inner.lock() {
                    g.dummy_entity_id = None;
                    g.dummy_damage_total = 0.0;
                    g.dummy_hits = 0;
                    g.dummy_first_hit_at = None;
                }
                let _ = EntityRef::from(player).teleport_to_level(
                    host,
                    DIM_ADMIN_LAB,
                    AdminLabZone::CombatWilds.spawn_pos(),
                    Some([180.0, 0.0]),
                );
                staff.enforce_staff_abilities(host, player);
                Ok("Arène Combat/Wilds réinitialisée proprement.".into())
            }
            "spawn" => {
                let kind = match arg.to_ascii_lowercase().as_str() {
                    "skeleton" => "minecraft:skeleton",
                    "creeper" => "minecraft:creeper",
                    "blaze" => "minecraft:blaze",
                    "wither_skeleton" => "minecraft:wither_skeleton",
                    "iron_golem" | "golem" => "minecraft:iron_golem",
                    "warden" | "boss" => "minecraft:warden",
                    _ => "minecraft:zombie",
                };
                if level
                    .spawn_mob(host, kind, [256.5, 65.0, 7.5], SpawnReason::Command)
                    .is_some()
                {
                    Ok(format!("Entité de test '{kind}' apparue dans l'Arène Zone 3."))
                } else {
                    Err(format!("Échec d'apparition de '{kind}' (placez-vous en Zone 3)."))
                }
            }
            _ => Err("Actions Arène : pvp · dummy · spawn <zombie|skeleton|blaze|golem|boss> · reset".into()),
        }
    }

    /// Records a hit on the Zone 3 DPS dummy and queues a chat summary for Lab players.
    pub fn record_dummy_hit(&self, entity_id: u32, damage: f32) -> bool {
        let Ok(mut g) = self.inner.lock() else {
            return false;
        };
        if g.dummy_entity_id != Some(entity_id) {
            return false;
        }
        let now = unix_now();
        let first = *g.dummy_first_hit_at.get_or_insert(now);
        g.dummy_hits += 1;
        g.dummy_damage_total += f64::from(damage.max(0.0));
        let elapsed = (now - first).max(1) as f64;
        let dps = g.dummy_damage_total / elapsed;
        let msg = format!(
            "[DPS Dummy] Coup #{}: {:.1} dmg | Total {:.1} | DPS moyen {:.1}/s",
            g.dummy_hits, damage, g.dummy_damage_total, dps
        );
        if g.pending_dummy_msgs.len() < 16 {
            g.pending_dummy_msgs.push_back(msg);
        }
        true
    }

    /// Zone 4: QA Showroom actions (`rebuild`, `sky <0..5>`).
    /// Always enforces Lab quarantine before any teleport into `DIM_ADMIN_LAB`!
    pub fn handle_showroom_action(
        &self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        staff: &StaffRuntime,
        player: PlayerRef,
        action: &str,
    ) -> Result<String, String> {
        let mut parts = action.trim().splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next().unwrap_or("").trim();

        if cmd == "sky" || cmd == "time" {
            let idx = arg.parse::<usize>().unwrap_or(1).min(SOLAR_POP_TIMES.len() - 1);
            let (label, ticks) = SOLAR_POP_TIMES[idx];
            let _ = player.set_time(host, ticks, false);
            return Ok(format!("Ciel Solar Pop réglé sur '{label}' ({ticks} ticks)."));
        }

        if !staff.is_in_admin_lab(player.uuid()) || crate::player_dim_id(&*host, player) != DIM_ADMIN_LAB {
            self.request_enter(host, db, staff, player, AdminLabZone::QaShowroom)?;
            return Ok("Téléportation vers le Complexe QA Zone 4 (Galerie 104 blocs + 92 items + Graine T15 + Nef 4 lignes)…".into());
        }
        if host.level(DIM_ADMIN_LAB).is_none() {
            return Err("Entrez d'abord dans l'Admin Lab (/admin lab showroom).".into());
        }

        match cmd.as_str() {
            "rebuild" | "build" | "" => {
                if let Ok(mut g) = self.inner.lock() {
                    g.empty_since_tick = None;
                    if let Some(mut old) = g.pending_qa_complex.take() {
                        for t in old.tickets.drain(..) {
                            let _ = t.release(host);
                        }
                    }
                    g.pending_qa_complex = Some(PendingQaComplexJob {
                        notify_player: Some(player.uuid()),
                        teleport_on_done: true,
                        tickets: Vec::new(),
                        requested: false,
                    });
                }
                Ok("Régénération du Complexe QA (Galerie 104 blocs + 92 items + Graine T15 + Nef 4 lignes) en cours…".into())
            }
            "refill" | "restock" | "recharger" => {
                if let Ok(mut g) = self.inner.lock() {
                    g.empty_since_tick = None;
                    g.pending_qa_refill = Some(player.uuid());
                }
                Ok("Rechargement des 4 lignes Nef et des 4 coffres catalogue (92 items) en cours…".into())
            }
            _ => Err("Actions Showroom : rebuild · refill · sky <0..5>".into()),
        }
    }

    /// Zone 5: Isolated Economy Test Bench (`status`, `reset`, `list`, `buy`, `drone`, `contract`).
    pub fn handle_eco_bench_action(&self, actor: &str, action: &str) -> Result<String, String> {
        let mut g = self.inner.lock().unwrap();
        let parts: Vec<&str> = action.split_whitespace().collect();
        let cmd = parts.first().copied().unwrap_or("status").to_ascii_lowercase();
        match cmd.as_str() {
            "status" => Ok(format!(
                "[Banc Éco Isolé] Crédits mock: {} · Taxes 5% collectées: {} · Annonces AH: {} · Drones: {} · Contrats: {} (0 lien prod)",
                g.eco_bench.mock_credits,
                g.eco_bench.tax_collected,
                g.eco_bench.listings.len(),
                g.eco_bench.drones_dispatched,
                g.eco_bench.contracts_completed,
            )),
            "reset" => {
                g.eco_bench = EconomyTestBench::default();
                Ok("[Banc Éco Isolé] Réinitialisé à 100 000 crédits mock.".into())
            }
            "list" => {
                let item = parts.get(1).copied().unwrap_or("baf2:nova_coupler");
                let price = parts.get(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(1_000);
                let rec = g.eco_bench.list_item(actor, item, 1, price);
                Ok(format!(
                    "[Banc Éco · AH Mock] Annonce #{} créée : 1x {} pour {} crédits (taxe 5% estimée = {}).",
                    rec.id,
                    rec.item_id,
                    rec.price,
                    ((rec.price as f64) * MOCK_AH_TAX_RATE).round() as u64
                ))
            }
            "buy" => {
                let id = parts
                    .get(1)
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| g.eco_bench.listings.iter().rev().find(|l| !l.sold).map(|l| l.id))
                    .ok_or_else(|| "Aucune annonce mock disponible à acheter.".to_owned())?;
                let (net, tax) = g.eco_bench.buy_listing(id)?;
                Ok(format!(
                    "[Banc Éco · AH Mock] Annonce #{id} achetée — vendeur +{net}, taxe 5% = {tax}, solde mock = {}.",
                    g.eco_bench.mock_credits
                ))
            }
            "drone" => {
                let cnt = parts.get(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(10);
                let (total, watts) = g.eco_bench.dispatch_drones(cnt);
                Ok(format!(
                    "[Banc Éco · Drones Mock] +{cnt} drones expédiés (total {total}, coût énergétique estimé {watts} W)."
                ))
            }
            "contract" => {
                let (total, reward) = g.eco_bench.complete_contract();
                Ok(format!(
                    "[Banc Éco · Contrat Mock] Contrat #{total} livré (+{reward} crédits mock, solde = {}).",
                    g.eco_bench.mock_credits
                ))
            }
            _ => Err("Actions Banc Éco : status · reset · list [item] [prix] · buy [id] · drone [n] · contract".into()),
        }
    }

    /// Local Admin Lab simulation controls (`pause`, `resume`, `step <n>`, `catchup <hours>`).
    pub fn handle_sim_control(&self, staff: &StaffRuntime, action: &str) -> Result<String, String> {
        let parts: Vec<&str> = action.split_whitespace().collect();
        let cmd = parts.first().copied().unwrap_or("status").to_ascii_lowercase();
        let (msg, sync_paused) = {
            let mut g = self.inner.lock().unwrap();
            match cmd.as_str() {
                "pause" => {
                    g.sim_paused = true;
                    (
                        "[Admin Lab Sim] Simulation locale EN PAUSE (aucun impact sur les îles joueurs).".to_owned(),
                        Some(true),
                    )
                }
                "resume" | "play" => {
                    g.sim_paused = false;
                    g.low_tps_streak = 0;
                    ("[Admin Lab Sim] Simulation locale REPRISE.".to_owned(), Some(false))
                }
                "step" => {
                    let n = parts.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(20).clamp(1, 200);
                    g.sim_paused = true;
                    g.sim_step_budget = g.sim_step_budget.saturating_add(n);
                    (
                        format!("[Admin Lab Sim] Avance pas-à-pas de +{n} ticks programmée."),
                        Some(true),
                    )
                }
                "catchup" => {
                    let hrs = parts.get(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(4).clamp(1, 24);
                    let res = multiplayer::compute_safe_offline_catchup(hrs * 3600, 1_000.0, 50_000.0, 120.0, 95);
                    (
                        format!(
                            "[Admin Lab Sim · Catchup {hrs}h] Plafonné à {}s (max 8h) · énergie gagnée +{:.0} W (total {:.0} W) · chaleur réacteur clampée à {}%.",
                            res.effective_secs, res.energy_gained, res.final_power, res.reactor_heat_clamped
                        ),
                        None,
                    )
                }
                "power" => {
                    g.infinite_power = !g.infinite_power;
                    (
                        format!(
                            "[Admin Lab Sim] Alimentation infinie Zone 1 : {}.",
                            if g.infinite_power { "ACTIVÉE" } else { "DÉSACTIVÉE" }
                        ),
                        None,
                    )
                }
                _ => (
                    format!(
                        "[Admin Lab Sim] pause={} · step_budget={} · infinite_power={}",
                        g.sim_paused, g.sim_step_budget, g.infinite_power
                    ),
                    None,
                ),
            }
        };
        // Lock `staff.inner` strictly AFTER dropping `self.inner` (consistent lock ordering!)
        if let Some(paused) = sync_paused
            && let Ok(mut sg) = staff.inner.lock()
        {
            sg.lab_sim_paused = paused;
        }
        Ok(msg)
    }

    /// Periodic tick maintenance: completes pending arrivals, ticket-backed presets & clones once
    /// `DIM_ADMIN_LAB` opens, enforces 5-min empty auto-unload (`0` cost at rest), auto-pauses if
    /// server TPS `< 16` for 5s, expires 24h clones and guest invites, and mirrors gauges.
    pub fn tick(
        &self,
        host: &mut dyn ServerHost,
        db: Option<&WorldDb>,
        _history: Option<&IslandHistoryDb>,
        staff: &StaffRuntime,
        current_tick: u64,
        server_tps: f64,
    ) {
        let is_open = host.runtime_levels().is_open(DIM_ADMIN_LAB);

        // 0. Fail-closed Anti-Escape Safety Sweep: if any player flagged `in_admin_lab` ended up
        //    outside `DIM_ADMIN_LAB` (e.g. via external teleport/respawn), immediately wipe Lab items!
        if let Some(db) = db {
            let escapees: Vec<PlayerRef> = host
                .players()
                .server_players()
                .into_iter()
                .filter(|&p| {
                    staff.is_in_admin_lab(p.uuid())
                        && crate::player_dim_id(&*host, p) != DIM_ADMIN_LAB
                })
                .collect();
            for p in escapees {
                let _ = self.leave_lab(host, db, staff, p);
            }
        }

        // 1. Complete pending arrivals, ticket-backed Sandbox presets & ticket-backed Bug Clones
        if is_open && let Some(lab_level) = host.level(DIM_ADMIN_LAB) {
            let arrivals: Vec<PendingLabArrival> = {
                let Ok(mut g) = self.inner.lock() else {
                    return;
                };
                std::mem::take(&mut g.pending_arrivals)
            };
            for arrival in arrivals {
                if let Some(p) = host.player(arrival.uuid) {
                    self.teleport_into_open_lab_at(
                        host,
                        staff,
                        p,
                        arrival.zone,
                        arrival.custom_target,
                        arrival.resumed,
                    );
                }
            }

            // 1b. Step ticket-backed Zone 1 Sandbox presets (wait until all 5x5 chunks are Ready!)
            self.step_pending_presets(host, lab_level, db, staff);

            // 1c. Step ticket-backed Zone 2 Bug Clones (wait until snapshot chunks are Ready!)
            self.step_pending_clones(host, lab_level, staff);
        }

        // 2. Count players currently inside `DIM_ADMIN_LAB`
        let players_in_lab: Vec<PlayerRef> = host
            .players()
            .server_players()
            .into_iter()
            .filter(|&p| crate::player_dim_id(&*host, p) == DIM_ADMIN_LAB)
            .collect();
        let lab_count = players_in_lab.len();

        // 3. Mirror live lab gauges into `StaffRuntime` (exposed in Prometheus & `StaffHudState`)
        if let Ok(mut sg) = staff.inner.lock() {
            sg.lab_open = is_open;
            sg.lab_players = lab_count;
        }

        // 3b. Broadcast any DPS dummy hit feedback to players inside `DIM_ADMIN_LAB`
        let dummy_msgs: Vec<String> = self
            .inner
            .lock()
            .ok()
            .map(|mut g| g.pending_dummy_msgs.drain(..).collect())
            .unwrap_or_default();
        for msg in dummy_msgs {
            for &p in &players_in_lab {
                let _ = p.tell(host, Text::literal(msg.clone()));
            }
        }

        if !is_open {
            return;
        }

        // 4. Auto-expire temporary guest invitations & 24h bug clones
        let now = unix_now();
        let expired_guests: Vec<u128> = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            let list: Vec<u128> = g
                .guest_invites
                .values()
                .filter(|inv| inv.expires_at <= now)
                .map(|inv| inv.guest_uuid)
                .collect();
            for uid in &list {
                g.guest_invites.remove(uid);
            }
            g.active_clones.retain(|_, c| c.expires_at > now);
            list
        };
        if let Some(db) = db {
            for uid in expired_guests {
                if let Some(p) = host.player(uid) {
                    let _ = p.tell(
                        host,
                        Text::literal("[Admin Lab] Votre invitation temporaire a expiré — retour en survie."),
                    );
                    let _ = staff.exit_staff_mode(host, db, p, false);
                }
            }
        }

        // 5. Auto-pause Lab sim if server TPS < 16.0 for 5s
        let mut trigger_tps_pause = false;
        let mut should_unload = false;
        if let Ok(mut g) = self.inner.lock() {
            let busy = !g.pending_arrivals.is_empty()
                || !g.pending_presets.is_empty()
                || !g.pending_clones.is_empty()
                || g.pending_qa_complex.is_some();
            if lab_count > 0 || busy {
                g.empty_since_tick = None;
                if lab_count > 0 && server_tps < ADMIN_LAB_LOW_TPS_THRESHOLD && !g.sim_paused {
                    g.low_tps_streak += 1;
                    if g.low_tps_streak >= ADMIN_LAB_LOW_TPS_TICKS {
                        g.sim_paused = true;
                        trigger_tps_pause = true;
                    }
                } else {
                    g.low_tps_streak = 0;
                }
            } else {
                let empty_since = *g.empty_since_tick.get_or_insert(current_tick);
                if current_tick.saturating_sub(empty_since) >= ADMIN_LAB_EMPTY_UNLOAD_TICKS {
                    should_unload = true;
                }
            }
        }

        if trigger_tps_pause {
            if let Ok(mut sg) = staff.inner.lock() {
                sg.lab_sim_paused = true;
            }
            for p in &players_in_lab {
                let _ = p.tell(
                    host,
                    Text::literal("[Admin Lab · Garde TPS] TPS serveur < 16 pendant 5s — simulation du Lab mise en pause automatiquement."),
                );
            }
        }

        // 6. Auto-unload after 5 min at 0 players (`0` CPU/RAM cost at rest!)
        if should_unload {
            let _ = host.commands().run_command(&format!(
                "execute in {DIM_ADMIN_LAB} run kill @e[type=minecraft:item_display]"
            ));
            let _ = host.commands().run_command(&format!(
                "execute in {DIM_ADMIN_LAB} run kill @e[type=minecraft:block_display]"
            ));
            let mut old_sim = self
                .inner
                .lock()
                .ok()
                .map(|mut g| std::mem::take(&mut g.lab_sim));
            if let Some(ref mut sim) = old_sim {
                sim.clear(host);
            }
            match host.runtime_levels().unload(DIM_ADMIN_LAB) {
                Ok(()) => {
                    log::info!("baf2_engine: auto-unloaded empty Admin Lab dimension '{DIM_ADMIN_LAB}' after 5m idle");
                    if let Ok(mut g) = self.inner.lock() {
                        g.open_requested = false;
                        g.empty_since_tick = None;
                        g.dummy_entity_id = None;
                        g.qa_complex_stamped = false;
                        g.pending_qa_entity_purge = true;
                    }
                    if let Ok(mut sg) = staff.inner.lock() {
                        sg.lab_open = false;
                        sg.lab_players = 0;
                    }
                }
                Err(e) => log::debug!("baf2_engine: Admin Lab unload deferred: {e:?}"),
            }
        }
    }

    /// Drives the strictly isolated on-demand Zone 4 QA Complex stamping, chest refills, and
    /// Nef Industrielle simulation strictly while `baf2_engine:admin_lab` is the active ticking
    /// level (`0` CPU when empty or paused).
    pub fn tick_lab_level(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        staff: &StaffRuntime,
    ) {
        // 1. Step ticket-backed Zone 4 QA Complex stamping while `DIM_ADMIN_LAB` is the active level!
        self.step_pending_qa_complex(host, level, staff);

        // 2. Process any queued chest refill (`Recharger 4 lignes`) while `DIM_ADMIN_LAB` is active!
        if let Some(uid) = self
            .inner
            .lock()
            .ok()
            .and_then(|mut g| g.pending_qa_refill.take())
        {
            let stocked = crate::admin_lab_qa::refill_qa_chests(host, level);
            if let Some(p) = host.player(uid) {
                let message = match stocked {
                    Ok(n) => format!("[Admin Lab · Zone 4] Stocks vérifiés. 512 objets par entrée, 4 sorties vides et {n} objets au catalogue."),
                    Err(pos) => format!("[Admin Lab · Zone 4] Recharge annulée, vérifiez le coffre en {pos:?}."),
                };
                let _ = p.tell(host, Text::literal(message));
            }
        }

        let players_in_lab: Vec<(u128, [f64; 3])> = host
            .players()
            .server_players()
            .into_iter()
            .filter(|&p| crate::player_dim_id(&*host, p) == DIM_ADMIN_LAB)
            .filter_map(|p| EntityRef::from(p).position(&*host).map(|pos| (p.uuid(), pos)))
            .collect();
        if players_in_lab.is_empty() {
            return;
        }
        let player_positions: Vec<[f64; 3]> = players_in_lab.iter().map(|(_, p)| *p).collect();

        // 2b. Purge any persisted zombie `minecraft:item_display` entities from disk strictly
        //     while `DIM_ADMIN_LAB` is the active ticking level in place!
        let need_purge = self
            .inner
            .lock()
            .ok()
            .is_some_and(|g| g.pending_qa_entity_purge);
        if need_purge {
            let mut old_sim = self
                .inner
                .lock()
                .ok()
                .map(|mut g| {
                    g.pending_qa_entity_purge = false;
                    std::mem::take(&mut g.lab_sim)
                })
                .unwrap_or_default();
            let purged = old_sim.clear_in_level(host, level);
            if purged > 0 {
                log::info!(
                    "baf2_engine: purged {purged} persisted zombie item_display(s) in Admin Lab Zone 4"
                );
            }
        }

        // 2c. Keep `lab_zone` accurate and auto-arm Zone 4 QA simulation whenever any Staff/guest
        //     walks, flies, or reconnects directly inside Zone 4 bounds (even if resumed as Hub!).
        let mut any_in_qa = false;
        for &(uid, pos) in &players_in_lab {
            if crate::admin_lab_qa::is_in_qa_zone(pos) {
                any_in_qa = true;
                if let Ok(mut sg) = staff.inner.lock()
                    && let Some(sess) = sg.sessions.get_mut(&uid)
                    && sess.lab_zone != Some(AdminLabZone::QaShowroom)
                {
                    sess.lab_zone = Some(AdminLabZone::QaShowroom);
                }
            }
        }
        if any_in_qa {
            let need_arm = self
                .inner
                .lock()
                .ok()
                .is_some_and(|g| !g.qa_complex_stamped && g.pending_qa_complex.is_none());
            if need_arm {
                if crate::admin_lab_qa::all_nef_lines_ready(&*host, level) {
                    let purged = crate::admin_lab_qa::purge_qa_belt_displays(host, level);
                    if let Ok(mut g) = self.inner.lock() {
                        g.qa_complex_stamped = true;
                        g.pending_qa_entity_purge = false;
                        g.lab_sim = crate::admin_lab_qa::AdminLabSim::default();
                    }
                    log::info!(
                        "baf2_engine: auto-armed existing Admin Lab Zone 4 Nef simulation (purged {purged} stale item_display(s))"
                    );
                } else if let Ok(mut g) = self.inner.lock() {
                    g.pending_qa_complex = Some(PendingQaComplexJob {
                        notify_player: None,
                        teleport_on_done: false,
                        tickets: Vec::new(),
                        requested: false,
                    });
                }
            }
        }

        let (mut sim, infinite_power) = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            if !g.qa_complex_stamped {
                return;
            }
            if g.sim_paused {
                if g.sim_step_budget == 0 {
                    return;
                }
                g.sim_step_budget -= 1;
            }
            (std::mem::take(&mut g.lab_sim), g.infinite_power)
        };
        sim.tick(host, level, &player_positions, infinite_power);
        if let Ok(mut g) = self.inner.lock() {
            g.lab_sim = sim;
        }
    }

    fn step_pending_qa_complex(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        staff: &StaffRuntime,
    ) {
        let Some(mut job) = self
            .inner
            .lock()
            .ok()
            .and_then(|mut g| g.pending_qa_complex.take())
        else {
            return;
        };
        let Some(&ctrl) = crate::TICKET_CONTROLLER.get() else {
            if let Ok(mut g) = self.inner.lock() {
                g.pending_qa_complex = Some(job);
            }
            return;
        };
        if !job.requested {
            let (min_cx, max_cx, min_cz, max_cz) = crate::admin_lab_qa::QA_CHUNK_BOUNDS;
            for cx in min_cx..=max_cx {
                for cz in min_cz..=max_cz {
                    if let Some(t) = level.request_chunk(host, [cx, cz], ctrl, true) {
                        job.tickets.push(t);
                    }
                }
            }
            job.requested = true;
        }
        let (x0, x1, z0, z1) = crate::admin_lab_qa::QA_CHUNK_BOUNDS;
        let expected = ((x1 - x0 + 1) * (z1 - z0 + 1)) as usize;
        if job.tickets.len() != expected || job.tickets.iter().any(|t| {
            matches!(t.state(host), None | Some(ChunkTicketState::Absent))
        }) {
            for t in job.tickets.drain(..) {
                let _ = t.release(host);
            }
            if let Some(p) = job.notify_player.and_then(|id| host.player(id)) {
                let _ = p.tell(host, Text::literal("[Admin Lab] Chunks indisponibles, construction annulée."));
            }
            return;
        }
        if !job.tickets.iter().all(|t| matches!(t.state(host), Some(ChunkTicketState::Ready))) {
            if let Ok(mut g) = self.inner.lock() {
                g.pending_qa_complex = Some(job);
            }
            return;
        }
        let mut old_sim = self
            .inner
            .lock()
            .ok()
            .map(|mut g| std::mem::take(&mut g.lab_sim))
            .unwrap_or_default();
        let purged = old_sim.clear_in_level(host, level);
        let stats = crate::admin_lab_qa::stamp_qa_complex(host, level);
        for t in job.tickets.drain(..) {
            let _ = t.release(host);
        }
        let ready = stats.blocks_displayed == QA_SHOWROOM_BLOCKS.len()
            && stats.items_stocked == crate::admin_lab_qa::QA_SHOWROOM_ITEMS.len()
            && stats.nef_lines == crate::admin_lab_qa::NEF_LINES.len();
        if let Ok(mut g) = self.inner.lock() {
            g.qa_complex_stamped = ready;
            g.pending_qa_entity_purge = false;
            g.lab_sim = crate::admin_lab_qa::AdminLabSim::default();
        }
        log::info!(
            "baf2_engine: Admin Lab Zone 4 QA ready={ready} ({} blocks, {} items, {} assembled Nef lines, purged {purged} stale item_display(s))",
            stats.blocks_displayed,
            stats.items_stocked,
            stats.nef_lines
        );
        if let Some(uid) = job.notify_player
            && let Some(p) = host.player(uid)
            && staff.is_in_admin_lab(uid)
        {
            if ready && job.teleport_on_done {
                let _ = EntityRef::from(p).teleport_to_level(
                    host,
                    DIM_ADMIN_LAB,
                    AdminLabZone::QaShowroom.spawn_pos(),
                    Some([0.0, 8.0]),
                );
                if let Ok(mut sg) = staff.inner.lock()
                    && let Some(sess) = sg.sessions.get_mut(&uid)
                {
                    sess.lab_zone = Some(AdminLabZone::QaShowroom);
                }
                staff.enforce_staff_abilities(host, p);
            }
            let _ = p.tell(
                host,
                Text::literal(format!(
                    "[Admin Lab · Zone 4] {} · {} blocs, {} objets de catalogue et {} lignes assemblées.",
                    if ready { "Complexe prêt" } else { "Complexe incomplet" },
                    stats.blocks_displayed, stats.items_stocked, stats.nef_lines
                )),
            );
        }
    }

    fn step_pending_presets(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        db: Option<&WorldDb>,
        staff: &StaffRuntime,
    ) {
        let mut jobs = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            if g.pending_presets.is_empty() {
                return;
            }
            std::mem::take(&mut g.pending_presets)
        };
        let Some(&ctrl) = crate::TICKET_CONTROLLER.get() else {
            return;
        };
        let origin = [0, 64, 256];
        let mut remaining = Vec::new();
        for mut job in jobs.drain(..) {
            if !job.requested {
                // Request 5x5 chunks around Zone 1 (`[-2..=2, 14..=18]`) so ALL preset blocks land on loaded chunks
                for cx in -2..=2 {
                    for cz in 14..=18 {
                        if let Some(t) = level.request_chunk(host, [cx, cz], ctrl, true) {
                            job.tickets.push(t);
                        }
                    }
                }
                job.requested = true;
            }
            let ready = job.tickets.iter().all(|t| {
                matches!(
                    t.state(&*host),
                    Some(ChunkTicketState::Ready | ChunkTicketState::Absent)
                )
            });
            if !ready {
                remaining.push(job);
                continue;
            }
            let msg = match job.preset.as_str() {
                "ALL" | "SHOWCASE" => {
                    world_gen::provision_all_sandbox_at(host, level, origin);
                    "Preset ALL (Usine Complète T15 + Réacteur + Collider + Star Forge) généré en Zone 1 !".to_owned()
                }
                preset => {
                    let (tier, name) = match preset {
                        "T1" | "1" => (1, "Starter Thermique"),
                        "T5" | "5" => (5, "Forge Stellaire"),
                        "T10" | "10" => (10, "Cœur Stellaire"),
                        _ => (MAX_CORE_TIER, "Cœur Nova"),
                    };
                    if world_gen::provision_island_at_origin(host, level, origin)
                        && world_gen::plan_growth(host, level, origin, tier, |_| false)
                            .is_some_and(|g| g.shape == tier && g.commit(host, level))
                    {
                        format!("Preset T{tier} ({name}) généré en Zone 1.")
                    } else {
                        format!("Preset T{tier} incomplet, vérifiez la Zone 1.")
                    }
                }
            };
            for t in job.tickets.drain(..) {
                let _ = t.release(host);
            }
            let uuid_str = crate::format_uuid_dashed(job.player_uuid);
            let inf = self.inner.lock().map(|g| g.infinite_power).unwrap_or(false);
            if let Some(db) = db {
                let _ = db.upsert_admin_plot(
                    "lab_zone1_main",
                    &uuid_str,
                    "Zone 1 Sandbox",
                    &job.preset,
                    0,
                    256,
                    inf,
                );
            }
            if let Some(p) = host.player(job.player_uuid)
                && staff.is_in_admin_lab(job.player_uuid)
            {
                let _ = EntityRef::from(p).teleport_to_level(
                    host,
                    DIM_ADMIN_LAB,
                    AdminLabZone::Sandbox.spawn_pos(),
                    Some([180.0, 0.0]),
                );
                staff.enforce_staff_abilities(host, p);
                let _ = p.tell(host, Text::literal(format!("[Admin Lab · Zone 1] {msg}")));
            }
        }
        if !remaining.is_empty()
            && let Ok(mut g) = self.inner.lock()
        {
            g.pending_presets.extend(remaining);
        }
    }

    fn step_pending_clones(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        staff: &StaffRuntime,
    ) {
        let mut jobs = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            if g.pending_clones.is_empty() {
                return;
            }
            std::mem::take(&mut g.pending_clones)
        };
        let Some(&ctrl) = crate::TICKET_CONTROLLER.get() else {
            return;
        };
        let mut remaining = Vec::new();
        for mut job in jobs.drain(..) {
            let origin = clone_slot_origin(job.slot_index);
            if !job.requested {
                let mut chunks: HashSet<[i32; 2]> = HashSet::new();
                // Always include the central 3x3 pad chunks
                let ocx = origin[0].div_euclid(16);
                let ocz = origin[2].div_euclid(16);
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        chunks.insert([ocx + dx, ocz + dz]);
                    }
                }
                if let Some(snap) = job.voxel_snap.as_ref() {
                    for run in &snap.runs {
                        let wx = origin[0] + run.dx as i32;
                        let wz = origin[2] + run.dz as i32;
                        chunks.insert([wx.div_euclid(16), wz.div_euclid(16)]);
                    }
                }
                for cp in chunks {
                    if let Some(t) = level.request_chunk(host, cp, ctrl, true) {
                        job.tickets.push(t);
                    }
                }
                job.requested = true;
            }
            let ready = job.tickets.iter().all(|t| {
                matches!(
                    t.state(&*host),
                    Some(ChunkTicketState::Ready | ChunkTicketState::Absent)
                )
            });
            if !ready {
                remaining.push(job);
                continue;
            }
            let placed = job
                .voxel_snap
                .as_ref()
                .map(|snap| stamp_voxel_snapshot_at(host, level, origin, snap))
                .unwrap_or(0);
            for t in job.tickets.drain(..) {
                let _ = t.release(host);
            }
            let now = unix_now();
            if let Ok(mut g) = self.inner.lock() {
                g.active_clones.insert(
                    job.slot_index,
                    BugCloneSlot {
                        slot_index: job.slot_index,
                        source_island_id: job.island_id.clone(),
                        snapshot_id: job.snapshot_id,
                        cloned_by: job.actor.clone(),
                        created_at: now,
                        expires_at: now + BUG_CLONE_TTL_SECS,
                        block_count: placed,
                    },
                );
            }
            log::info!(
                "baf2_engine: completed Admin Lab clone for '{}' -> clone_{} ({placed} blocks) by {}",
                job.island_id,
                job.slot_index,
                job.actor
            );
            if let Some(uid) = job.teleport_player
                && let Some(p) = host.player(uid)
                && staff.is_in_admin_lab(uid)
            {
                let spawn = [
                    origin[0] as f64 + 0.5,
                    origin[1] as f64 + 2.0,
                    origin[2] as f64 + 0.5,
                ];
                let _ = EntityRef::from(p).teleport_to_level(host, DIM_ADMIN_LAB, spawn, Some([180.0, 0.0]));
                staff.enforce_staff_abilities(host, p);
                let _ = p.tell(
                    host,
                    Text::literal(format!(
                        "[Admin Lab · Zone 2] Île '{}' clonée sur clone_{} ({placed} blocs, purge auto 24h).",
                        job.island_id, job.slot_index
                    )),
                );
            }
        }
        if !remaining.is_empty()
            && let Ok(mut g) = self.inner.lock()
        {
            g.pending_clones.extend(remaining);
        }
    }
}

fn load_voxel_snapshot_for_clone(
    db: &WorldDb,
    history: Option<&IslandHistoryDb>,
    island_id: &str,
    snapshot_id: Option<i64>,
) -> Result<island_store::IslandVoxelSnapshot, String> {
    let voxel_blob = if let Some(sid) = snapshot_id {
        let hist = history.ok_or_else(|| "island_history.sqlite indisponible".to_owned())?;
        let snap = hist
            .load_snapshot(sid)?
            .ok_or_else(|| format!("Snapshot #{sid} introuvable"))?;
        snap.voxel_blob
    } else {
        db.load_island_voxel_blob(island_id)?
            .ok_or_else(|| format!("Aucun blob voxel enregistré pour l'île '{island_id}'"))?
    };
    island_store::decode_voxel_snapshot_gzip(&voxel_blob)
}

fn place_lab_block(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state_str: &str) -> bool {
    let Some(bs) = host.block_state_id(state_str) else {
        return false;
    };
    level
        .set_block(
            host,
            pos,
            bs,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
        )
        .is_ok()
}

fn build_flat_pad(
    host: &mut dyn ServerHost,
    level: LevelRef,
    origin: [i32; 3],
    radius: i32,
    floor: &str,
    border: &str,
) {
    let [ox, oy, oz] = origin;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let blk = if dx.abs() == radius || dz.abs() == radius {
                border
            } else {
                floor
            };
            place_lab_block(host, level, [ox + dx, oy, oz + dz], blk);
            for dy in 1..=6 {
                place_lab_block(host, level, [ox + dx, oy + dy, oz + dz], "minecraft:air");
            }
        }
    }
}

fn provision_combat_arena(host: &mut dyn ServerHost, level: LevelRef) {
    build_flat_pad(
        host,
        level,
        [256, 64, 0],
        16,
        "minecraft:polished_deepslate",
        "minecraft:red_concrete",
    );
    for i in -16..=16 {
        place_lab_block(host, level, [256 + i, 65, -16], "minecraft:deepslate_brick_wall");
        place_lab_block(host, level, [256 + i, 65, 16], "minecraft:deepslate_brick_wall");
        place_lab_block(host, level, [256 - 16, 65, i], "minecraft:deepslate_brick_wall");
        place_lab_block(host, level, [256 + 16, 65, i], "minecraft:deepslate_brick_wall");
    }
    for (dx, dz) in [(-15, -15), (15, -15), (-15, 15), (15, 15)] {
        place_lab_block(host, level, [256 + dx, 65, dz], "baf2:glow_lamp");
    }
}

fn stamp_voxel_snapshot_at(
    host: &mut dyn ServerHost,
    level: LevelRef,
    origin: [i32; 3],
    snap: &island_store::IslandVoxelSnapshot,
) -> u32 {
    let mut placed = 0u32;
    let mut resolved: Vec<Option<mod_api::BlockState>> = Vec::with_capacity(snap.palette.len());
    for state_str in &snap.palette {
        resolved.push(host.block_state_id(state_str));
    }
    for run in &snap.runs {
        let Some(Some(bs)) = resolved.get(run.block_idx as usize) else {
            continue;
        };
        for step in 0..(run.height as i32) {
            let pos = [
                origin[0] + run.dx as i32,
                run.y as i32 + step,
                origin[2] + run.dz as i32,
            ];
            if level
                .set_block(
                    host,
                    pos,
                    *bs,
                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                )
                .is_ok()
            {
                placed += 1;
            }
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_slot_origins_are_chunk_aligned_and_disjoint_from_all_zones() {
        let mut seen = HashSet::new();
        for idx in 0..MAX_BUG_CLONE_SLOTS {
            let [x, y, z] = clone_slot_origin(idx);
            assert_eq!(y, 64);
            assert_eq!(z, -256);
            assert_eq!(x.rem_euclid(16), 0, "must be chunk aligned");
            assert_ne!([x, z], [-256, -256], "must not collide with Zone 5 Eco Bench");
            assert_ne!([x, z], [0, 0], "must not collide with Hub Lab");
            assert!(seen.insert([x, z]), "duplicate clone slot origin");
        }
    }

    #[test]
    fn arena_bounds_match_physical_walls_and_chunk_overlap_helper() {
        assert!(is_pos_in_arena([256, 65, 0]));
        assert!(is_pos_in_arena([240, 65, -16]));
        assert!(is_pos_in_arena([272, 65, 16]));
        assert!(!is_pos_in_arena([239, 65, 0]));
        assert!(!is_pos_in_arena([273, 65, 0]));
        assert!(chunk_overlaps_rect(0, 0, -10, 10, -10, 10));
        assert!(chunk_overlaps_rect(-16, -16, -10, 10, -10, 10));
        assert!(!chunk_overlaps_rect(16, 0, -10, 10, -10, 10));
    }

    #[test]
    fn isolated_economy_bench_applies_5pct_tax_and_tracks_drones_and_contracts() {
        let mut bench = EconomyTestBench::default();
        let rec = bench.list_item("AdminTest", "baf2:nova_coupler", 1, 2_000);
        let (net, tax) = bench.buy_listing(rec.id).unwrap();
        assert_eq!(tax, 100);
        assert_eq!(net, 1_900);
        assert_eq!(bench.mock_credits, 98_000);
        assert_eq!(bench.tax_collected, 100);
        assert!(bench.buy_listing(rec.id).is_err(), "cannot buy sold listing twice");

        let (drones, watts) = bench.dispatch_drones(10);
        assert_eq!(drones, 10);
        assert_eq!(watts, 450);

        let (contracts, reward) = bench.complete_contract();
        assert_eq!(contracts, 1);
        assert_eq!(reward, 2_500);
        assert_eq!(bench.mock_credits, 100_500);
    }

    #[test]
    fn admin_plots_table_persists_in_world_db() {
        let dir = std::env::temp_dir().join(format!("baf2-admin-lab-test-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("baf2-world.sqlite")).unwrap();
        db.upsert_admin_plot("lab_zone1_main", "00000000-0000-4000-8000-000000000001", "Zone 1", "ALL", 0, 256, true)
            .unwrap();
        let rows = db.list_admin_plots().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "lab_zone1_main");
        assert_eq!(rows[0].2, "ALL");
        assert!(rows[0].5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_showroom_catalog_and_solar_pop_presets_are_valid() {
        // Ten columns and at most eleven rows fit on the 49 by 49 floor.
        assert!(QA_SHOWROOM_BLOCKS.len() <= 110);
        assert!(QA_SHOWROOM_BLOCKS.contains(&"baf2:workshop_light"));
        assert!(!QA_SHOWROOM_BLOCKS.contains(&"baf2:reactor_casing"));
        assert!(!QA_SHOWROOM_BLOCKS.contains(&"baf2:reactor_rod"));
        assert!(QA_SHOWROOM_BLOCKS.contains(&"baf2:reactor_frame"));
        assert!(QA_SHOWROOM_BLOCKS.contains(&"baf2:fuel_rod"));
        assert_eq!(SOLAR_POP_TIMES.len(), 6);
        assert_eq!(SOLAR_POP_TIMES[0].1, 23_468);
        assert_eq!(SOLAR_POP_TIMES[1].1, 6_000);
    }
}
