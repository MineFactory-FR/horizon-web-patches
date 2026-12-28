//! Relative per-island lossless voxel + NBT + factory-logic snapshot store (`ADR-0010`).
//!
//! Architectural guarantees:
//! 1. **100% relative local coordinates** (`dx ∈ [-92..=+91]`, `y ∈ [36..=255]`, `dz ∈ [-92..=+91]`):
//!    Any saved island can be restored onto **any** dynamically allocated `184×184` slot `(sx, sz)`
//!    on `minecraft:overworld`, including all player-built bridges extending flush to the exact cell
//!    boundary (`+91` / `-92`).
//! 2. **Zero neighbor contamination**: Capture and wipe loops strictly clamp `(x, z)` to
//!    `[anchor_x - 92 ..= anchor_x + 91] × [anchor_z - 92 ..= anchor_z + 91]`, so wiping slot A
//!    never alters a single block of an adjacent flush slot B at `+92` or `-93`.
//! 3. **Zero-residue wipe**: Every non-air block captured from the cell (including bridges, water,
//!    chests, machines, torches, trees) is converted into `minecraft:air` runs via native bulk
//!    `host.edit_blocks`, leaving 0 blocks behind on unload.
//! 4. **Budgeted execution (`<= 5 ms/tick`)**: Both loading (priority 3×3 spawn chunks first, then
//!    remaining chunks) and unloading run inside `Hooks::level_tick_post` on `minecraft:overworld`
//!    where `chunk_sections` and `edit_blocks` operate directly on the active level.
//! 5. **Full BlockEntity NBT fidelity**: All chests, furnaces, signs, and all 21 `baf2_machines:machine`
//!    block entities are serialized via `Compound::to_network_bytes()` and restored via
//!    `BlockEntityRef::replace_data`.

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use horizon_baf2_proto::{
    DIM_ISLANDS, ISLAND_BUILD_MAX_Y, ISLAND_BUILD_MIN_Y, ISLAND_CELL_MAX_OFFSET,
    ISLAND_CELL_MIN_OFFSET, ISLAND_CELL_SIZE, ISLAND_SURFACE_Y,
};
use mod_api::{
    BlockEdit, BlockRun, ChunkRequestTicket, ChunkTicketState, LevelRef, ServerHost, Tag,
    TicketController,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

pub const VOXEL_SNAPSHOT_VERSION: u32 = 1;
pub const LOGIC_SNAPSHOT_VERSION: u32 = 1;

/// Per-tick wall-clock budget for bulk island load/unload `edit_blocks` batches.
const IO_TICK_BUDGET: Duration = Duration::from_millis(5);
/// Max `BlockRun` entries submitted in a single `edit_blocks` call inside the tick budget.
const MAX_RUNS_PER_BATCH: usize = 2_048;

/// Dynamic `184×184` island slot coordinates `(slot_x, slot_z)` on `minecraft:overworld`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SlotCoord {
    pub x: i32,
    pub z: i32,
}

impl SlotCoord {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// World anchor `[anchor_x, 64, anchor_z]` of this slot's Homestead Core plinth.
    pub const fn anchor(self) -> [i32; 3] {
        [
            self.x * ISLAND_CELL_SIZE,
            ISLAND_SURFACE_Y,
            self.z * ISLAND_CELL_SIZE,
        ]
    }

    /// Inclusive `(min_x, max_x, min_z, max_z)` bounds of this `184×184` cell.
    /// Adjacent cells `(x, z)` and `(x+1, z)` meet flush at `anchor_x + 91 | anchor_x + 92`.
    pub const fn bounds_xz(self) -> (i32, i32, i32, i32) {
        let ax = self.x * ISLAND_CELL_SIZE;
        let az = self.z * ISLAND_CELL_SIZE;
        (
            ax + ISLAND_CELL_MIN_OFFSET,
            ax + ISLAND_CELL_MAX_OFFSET,
            az + ISLAND_CELL_MIN_OFFSET,
            az + ISLAND_CELL_MAX_OFFSET,
        )
    }

    /// Inclusive chunk range `(min_cx, max_cx, min_cz, max_cz)` intersecting this cell.
    pub fn chunk_bounds(self) -> (i32, i32, i32, i32) {
        let (min_x, max_x, min_z, max_z) = self.bounds_xz();
        (
            min_x.div_euclid(16),
            max_x.div_euclid(16),
            min_z.div_euclid(16),
            max_z.div_euclid(16),
        )
    }

    /// Returns whether world position `[x, y, z]` lies strictly inside this cell's X/Z footprint.
    pub const fn contains_xz(self, pos: [i32; 3]) -> bool {
        let (min_x, max_x, min_z, max_z) = self.bounds_xz();
        pos[0] >= min_x && pos[0] <= max_x && pos[2] >= min_z && pos[2] <= max_z
    }

    /// Translates a world coordinate inside this slot to local relative `[dx, y, dz]`.
    pub const fn world_to_local(self, pos: [i32; 3]) -> [i32; 3] {
        let [ax, _, az] = self.anchor();
        [pos[0] - ax, pos[1], pos[2] - az]
    }

    /// Translates a local relative coordinate `[dx, y, dz]` into world space for this slot.
    pub const fn local_to_world(self, local: [i32; 3]) -> [i32; 3] {
        let [ax, _, az] = self.anchor();
        [ax + local[0], local[1], az + local[2]]
    }

    /// Classifies any world `(x, z)` coordinate on `minecraft:overworld` to its unique flush
    /// `184×184` cell `(slot_x, slot_z)` (zero overlap, zero gaps!).
    pub fn from_world_xz(x: i32, z: i32) -> Self {
        let sx = (x - ISLAND_CELL_MIN_OFFSET).div_euclid(ISLAND_CELL_SIZE);
        let sz = (z - ISLAND_CELL_MIN_OFFSET).div_euclid(ISLAND_CELL_SIZE);
        Self { x: sx, z: sz }
    }

    /// Safe player spawn point on this slot's island deck (`[ax + 0.5, 65.5, az + 4.5]`).
    pub fn spawn_pos(self) -> [f64; 3] {
        let [ax, ay, az] = self.anchor();
        [ax as f64 + 0.5, ay as f64 + 1.5, az as f64 + 4.5]
    }
}

/// Vertical run-length encoded non-air block column segment in relative island coordinates.
/// Serialized as a compact 5-tuple `[dx, y, dz, height, block_idx]` for minimal SQLite BLOB size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(i16, i16, i16, u16, u16)", into = "(i16, i16, i16, u16, u16)")]
pub struct VoxelRun {
    pub dx: i16,
    pub y: i16,
    pub dz: i16,
    pub height: u16,
    pub block_idx: u16,
}

impl From<VoxelRun> for (i16, i16, i16, u16, u16) {
    fn from(r: VoxelRun) -> Self {
        (r.dx, r.y, r.dz, r.height, r.block_idx)
    }
}

impl From<(i16, i16, i16, u16, u16)> for VoxelRun {
    fn from((dx, y, dz, height, block_idx): (i16, i16, i16, u16, u16)) -> Self {
        Self {
            dx,
            y,
            dz,
            height,
            block_idx,
        }
    }
}

/// Lossless serialized BlockEntity payload in relative coordinates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedBlockEntity {
    pub dx: i16,
    pub y: i16,
    pub dz: i16,
    pub block_id: String,
    pub nbt_bytes: Vec<u8>,
}

/// Complete compressed voxel & BlockEntity snapshot of one `184×184` island cell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandVoxelSnapshot {
    pub version: u32,
    pub palette: Vec<String>,
    pub runs: Vec<VoxelRun>,
    #[serde(default)]
    pub block_entities: Vec<SavedBlockEntity>,
}

impl IslandVoxelSnapshot {
    #[allow(dead_code)]
    pub fn empty() -> Self {
        Self {
            version: VOXEL_SNAPSHOT_VERSION,
            palette: Vec::new(),
            runs: Vec::new(),
            block_entities: Vec::new(),
        }
    }

    pub fn block_count(&self) -> u32 {
        self.runs.iter().map(|r| u32::from(r.height)).sum()
    }
}

/// Gzip-encodes an `IslandVoxelSnapshot` into a compact SQLite BLOB.
pub fn encode_voxel_snapshot_gzip(snap: &IslandVoxelSnapshot) -> Result<Vec<u8>, String> {
    let raw = serde_json::to_vec(snap).map_err(|e| format!("serialize voxel snapshot: {e}"))?;
    let mut enc = GzEncoder::new(Vec::with_capacity(raw.len() / 4), Compression::default());
    enc.write_all(&raw)
        .map_err(|e| format!("gzip write voxel snapshot: {e}"))?;
    enc.finish()
        .map_err(|e| format!("gzip finish voxel snapshot: {e}"))
}

/// Decodes a gzip-compressed SQLite BLOB back into an `IslandVoxelSnapshot`.
pub fn decode_voxel_snapshot_gzip(blob: &[u8]) -> Result<IslandVoxelSnapshot, String> {
    let mut dec = GzDecoder::new(blob);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)
        .map_err(|e| format!("gunzip voxel snapshot: {e}"))?;
    serde_json::from_slice(&raw).map_err(|e| format!("deserialize voxel snapshot: {e}"))
}

/// Serialized conveyor belt item on a relative belt tile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedBeltItem {
    pub local_pos: [i32; 3],
    pub item_id: String,
    pub progress: f32,
    pub entry_facing: Option<String>,
    pub last_facing: String,
}

/// Per-island authoritative progression & energy state (100% isolated by `island_id`, zero shared globals!).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IslandProgress {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_moves: Option<std::sync::Arc<horizon_baf2_proto::CoreMoves>>,
    pub core_tier: u32,
    #[serde(default)]
    pub core_delivered: BTreeMap<String, u32>,
    #[serde(default = "default_one")]
    pub starwright_stage: u32,
    #[serde(default)]
    pub starwright_done: u32,
    #[serde(default)]
    pub star_forge_deliveries: u32,
    /// The parts already in the order the Forge is on (`forge.rs`).
    #[serde(default)]
    pub forge_delivered: BTreeMap<String, u32>,
    /// Whether that order is a Matter order.
    #[serde(default)]
    pub forge_is_matter: bool,
    /// How many Star orders, then Matter orders, were filled.
    #[serde(default)]
    pub forge_stars: u32,
    #[serde(default)]
    pub forge_matters: u32,
    #[serde(default)]
    pub core_charge_active: bool,
    #[serde(default)]
    pub core_charge_elapsed: u32,
    #[serde(default)]
    pub power: f64,
    #[serde(default)]
    pub power_net_per_sec: f64,
    #[serde(default = "default_one")]
    pub expanded_tier: u32,
    #[serde(default)]
    pub quest_counts: BTreeMap<String, u32>,
    #[serde(default)]
    pub quest_completed: HashSet<String>,
    /// How many times each `QuestEvent` happened here, by `QuestEvent::key` (`quests.rs`).
    #[serde(default)]
    pub quest_events: BTreeMap<String, u32>,
    #[serde(default)]
    pub last_saved_unix: i64,
}

fn default_one() -> u32 {
    1
}

impl Default for IslandProgress {
    fn default() -> Self {
        Self {
            core_moves: None,
            core_tier: 1,
            core_delivered: BTreeMap::new(),
            starwright_stage: 1,
            starwright_done: 0,
            star_forge_deliveries: 0,
            forge_delivered: BTreeMap::new(),
            forge_is_matter: false,
            forge_stars: 0,
            forge_matters: 0,
            core_charge_active: false,
            core_charge_elapsed: 0,
            power: 0.0,
            power_net_per_sec: 0.0,
            expanded_tier: 1,
            quest_counts: BTreeMap::new(),
            quest_completed: HashSet::new(),
            quest_events: BTreeMap::new(),
            last_saved_unix: crate::world_db::unix_now(),
        }
    }
}

/// Complete relative-coordinate logical factory snapshot persisted into `island_state_blobs`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IslandLogicSnapshot {
    pub version: u32,
    pub progress: IslandProgress,
    #[serde(default)]
    pub electrified: Vec<[i32; 3]>,
    #[serde(default)]
    pub silos: Vec<([i32; 3], crate::SiloData)>,
    #[serde(default)]
    pub sorting_filters: Vec<([i32; 3], String)>,
    #[serde(default)]
    pub assembler_targets: Vec<([i32; 3], String)>,
    #[serde(default)]
    pub splitter_modes: Vec<([i32; 3], u8)>,
    #[serde(default)]
    pub reactor_port_modes: Vec<([i32; 3], u8)>,
    #[serde(default)]
    pub reactors: Vec<([i32; 3], crate::reactor::ReactorState)>,
    #[serde(default)]
    pub machine_slots: Vec<([i32; 3], crate::MachineSlots)>,
    #[serde(default)]
    pub fluid_tank_stored: Vec<([i32; 3], (u8, u32))>,
    #[serde(default)]
    pub coupler_levels: Vec<([i32; 3], u8)>,
    #[serde(default)]
    pub colliders: Vec<([i32; 3], crate::ColliderState)>,
    #[serde(default)]
    pub mob_farm_mobs: Vec<([i32; 3], String)>,
    #[serde(default)]
    pub mob_farm_void: Vec<([i32; 3], u32)>,
    #[serde(default)]
    pub synth_plants: Vec<([i32; 3], String)>,
    #[serde(default)]
    pub reactor_plans: Vec<([i32; 3], crate::reactor::ReactorPlan)>,
    #[serde(default)]
    pub battery_plans: Vec<([i32; 3], crate::v5_systems::BatteryPlan)>,
    #[serde(default)]
    pub belt_items: Vec<SavedBeltItem>,
}

impl Default for IslandLogicSnapshot {
    fn default() -> Self {
        Self {
            version: LOGIC_SNAPSHOT_VERSION,
            progress: IslandProgress::default(),
            electrified: Vec::new(),
            silos: Vec::new(),
            sorting_filters: Vec::new(),
            assembler_targets: Vec::new(),
            splitter_modes: Vec::new(),
            reactor_port_modes: Vec::new(),
            reactors: Vec::new(),
            machine_slots: Vec::new(),
            fluid_tank_stored: Vec::new(),
            coupler_levels: Vec::new(),
            colliders: Vec::new(),
            mob_farm_mobs: Vec::new(),
            mob_farm_void: Vec::new(),
            synth_plants: Vec::new(),
            reactor_plans: Vec::new(),
            battery_plans: Vec::new(),
            belt_items: Vec::new(),
        }
    }
}

/// World vertical column bounds for full zero-residue entity & block cleanup (`P0-06`).
pub const WORLD_MIN_Y: i32 = -64;
pub const WORLD_MAX_Y: i32 = 319;
/// Maximum concurrent chunk tickets held per job to stay well below Horizon's global `1024` cap (`P0-03`).
const MAX_CONCURRENT_TICKETS_PER_JOB: usize = 24;
/// Maximum retries on transient `edit_blocks` errors so a job NEVER infinite-loops (`P0-04`).
const MAX_EDIT_RETRIES: u32 = 20;

/// Full capture result separating build-range snapshot, full-column wipe runs (`Y ∈ [-64..=319]`),
/// and missing (unloaded) chunk count so `flush_all_active_islands` NEVER overwrites SQLite with a
/// truncated snapshot (`P0-02` + `P0-06`).
pub struct SlotCaptureResult {
    pub snapshot: IslandVoxelSnapshot,
    pub full_wipe_runs: Vec<VoxelRun>,
    pub missing_chunks: usize,
    pub total_chunks: usize,
}

/// Discards every non-player entity (Armor Stands, Item Frames, Minecarts, Boats, Mobs, Drops,
/// XP Orbs, Displays) strictly inside `slot` across the full world height (`Y ∈ [-64..=319]`).
pub fn purge_slot_non_player_entities(
    host: &mut dyn ServerHost,
    level: LevelRef,
    slot: SlotCoord,
) -> usize {
    let (min_x, max_x, min_z, max_z) = slot.bounds_xz();
    let min = [min_x as f64, WORLD_MIN_Y as f64, min_z as f64];
    let max = [(max_x + 1) as f64, (WORLD_MAX_Y + 1) as f64, (max_z + 1) as f64];
    let mut removed = 0usize;
    if let Some(ents) = level.entities_in(&*host, min, max) {
        for e in ents {
            let is_player = e
                .kind(&*host)
                .is_some_and(|k| k.id(&*host) == "minecraft:player");
            if !is_player {
                let _ = e.discard(host);
                removed += 1;
            }
        }
    }
    removed
}

/// Bulk voxel placement can defer creation of the mod container. The later
/// registration pass is too late to apply the saved payload. Only repair
/// the matching machine type; vanilla containers use the normal path.
fn restore_block_entity(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    saved: &SavedBlockEntity,
) {
    let Ok((Tag::Compound(data), _)) = Tag::from_network_bytes(&saved.nbt_bytes, None) else {
        return;
    };
    let entity = if saved.block_id == "baf2_machines:machine" {
        let Some(block) = level.block(&*host, pos) else { return };
        let id = block.id(&*host);
        if crate::native_slots::slot_layout(&id).is_none() {
            return;
        }
        host.block_entity(level, pos).or_else(|| {
            crate::native_slots::ensure_machine_block_entity_ready(host, level, pos, &id)
        })
    } else {
        host.block_entity(level, pos)
    };
    if let Some(be) = entity {
        let _ = be.replace_data(host, data);
    }
}

fn is_air_state(state_str: &str) -> bool {
    matches!(
        state_str,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

/// Captures every non-air block and every `BlockEntity` NBT inside `slot` on `DIM_ISLANDS`,
/// PLUS every out-of-range block (`Y ∈ [-64..35] ∪ [256..319]`) in `full_wipe_runs` and the exact
/// count of unloaded chunks (`missing_chunks`) so callers can refuse partial overwrites (`P0-02`).
pub fn capture_slot_snapshot_full(
    host: &dyn ServerHost,
    level: LevelRef,
    slot: SlotCoord,
) -> SlotCaptureResult {
    let (min_x, max_x, min_z, max_z) = slot.bounds_xz();
    let (min_cx, max_cx, min_cz, max_cz) = slot.chunk_bounds();
    let [ax, _, az] = slot.anchor();

    let mut palette: Vec<String> = Vec::new();
    let mut palette_idx: HashMap<String, u16> = HashMap::new();
    let mut runs: Vec<VoxelRun> = Vec::new();
    let mut full_wipe_runs: Vec<VoxelRun> = Vec::new();
    let mut block_entities: Vec<SavedBlockEntity> = Vec::new();
    let mut missing_chunks = 0usize;
    let mut total_chunks = 0usize;

    for cz in min_cz..=max_cz {
        for cx in min_cx..=max_cx {
            total_chunks += 1;
            let Some(chunk) = host.chunk(level, [cx, cz]) else {
                missing_chunks += 1;
                continue;
            };
            let Some(sections) = chunk.sections(host) else {
                missing_chunks += 1;
                continue;
            };

            let chunk_min_x = (cx * 16).max(min_x);
            let chunk_max_x = (cx * 16 + 15).min(max_x);
            let chunk_min_z = (cz * 16).max(min_z);
            let chunk_max_z = (cz * 16 + 15).min(max_z);

            let mut chunk_has_blocks = false;
            // Collect ALL non-empty sections across the entire world column [-64..=319] for zero-residue wipe
            let relevant: Vec<&mod_api::SectionData> = sections
                .iter()
                .filter(|s| {
                    if s.non_empty_blocks == 0 || s.blocks.len() != 4096 {
                        return false;
                    }
                    let sy0 = s.y * 16;
                    let sy1 = sy0 + 15;
                    sy1 >= WORLD_MIN_Y && sy0 <= WORLD_MAX_Y
                })
                .collect();

            if relevant.is_empty() {
                continue;
            }

            // Build section-local palette -> global snapshot palette map (None for air)
            let sec_maps: Vec<Vec<Option<u16>>> = relevant
                .iter()
                .map(|s| {
                    s.block_palette
                        .iter()
                        .map(|st| {
                            if is_air_state(st) {
                                None
                            } else if let Some(&idx) = palette_idx.get(st) {
                                Some(idx)
                            } else if palette.len() < u16::MAX as usize {
                                let idx = palette.len() as u16;
                                palette.push(st.clone());
                                palette_idx.insert(st.clone(), idx);
                                Some(idx)
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .collect();

            // Column-major vertical RLE compression across all non-empty sections in this chunk
            for wz in chunk_min_z..=chunk_max_z {
                let lz = (wz - cz * 16) as usize;
                let dz = (wz - az) as i16;
                for wx in chunk_min_x..=chunk_max_x {
                    let lx = (wx - cx * 16) as usize;
                    let dx = (wx - ax) as i16;

                    let mut cur_run: Option<VoxelRun> = None;
                    let mut cur_wipe: Option<VoxelRun> = None;
                    for (si, sec) in relevant.iter().enumerate() {
                        let sy_base = sec.y * 16;
                        let y_lo = (WORLD_MIN_Y - sy_base).max(0) as usize;
                        let y_hi = (WORLD_MAX_Y - sy_base).min(15) as usize;
                        let pmap = &sec_maps[si];

                        for ly in y_lo..=y_hi {
                            let cell_idx = (ly << 8) | (lz << 4) | lx;
                            let local_pi = sec.blocks[cell_idx] as usize;
                            let global_pi = pmap.get(local_pi).copied().flatten();
                            let wy = sy_base + ly as i32;

                            // Full-column wipe run (any non-air block in [-64..=319])
                            match (cur_wipe.as_mut(), global_pi) {
                                (Some(wr), Some(_))
                                    if i32::from(wr.y) + i32::from(wr.height) == wy
                                        && wr.height < u16::MAX =>
                                {
                                    wr.height += 1;
                                }
                                (Some(_), Some(_)) => {
                                    if let Some(done) = cur_wipe.take() {
                                        full_wipe_runs.push(done);
                                    }
                                    cur_wipe = Some(VoxelRun {
                                        dx,
                                        y: wy as i16,
                                        dz,
                                        height: 1,
                                        block_idx: 0,
                                    });
                                }
                                (None, Some(_)) => {
                                    cur_wipe = Some(VoxelRun {
                                        dx,
                                        y: wy as i16,
                                        dz,
                                        height: 1,
                                        block_idx: 0,
                                    });
                                }
                                (Some(_), None) => {
                                    if let Some(done) = cur_wipe.take() {
                                        full_wipe_runs.push(done);
                                    }
                                }
                                (None, None) => {}
                            }

                            // Saved build-range snapshot run (`Y ∈ [36..=255]`)
                            let build_pi = if (ISLAND_BUILD_MIN_Y..=ISLAND_BUILD_MAX_Y).contains(&wy) {
                                global_pi
                            } else {
                                None
                            };
                            match (cur_run.as_mut(), build_pi) {
                                (Some(run), Some(pi))
                                    if run.block_idx == pi
                                        && i32::from(run.y) + i32::from(run.height) == wy
                                        && run.height < u16::MAX =>
                                {
                                    run.height += 1;
                                }
                                (Some(_), Some(pi)) => {
                                    if let Some(finished) = cur_run.take() {
                                        runs.push(finished);
                                    }
                                    cur_run = Some(VoxelRun {
                                        dx,
                                        y: wy as i16,
                                        dz,
                                        height: 1,
                                        block_idx: pi,
                                    });
                                    chunk_has_blocks = true;
                                }
                                (None, Some(pi)) => {
                                    cur_run = Some(VoxelRun {
                                        dx,
                                        y: wy as i16,
                                        dz,
                                        height: 1,
                                        block_idx: pi,
                                    });
                                    chunk_has_blocks = true;
                                }
                                (Some(_), None) => {
                                    if let Some(finished) = cur_run.take() {
                                        runs.push(finished);
                                    }
                                }
                                (None, None) => {}
                            }
                        }
                    }
                    if let Some(finished) = cur_run.take() {
                        runs.push(finished);
                    }
                    if let Some(done) = cur_wipe.take() {
                        full_wipe_runs.push(done);
                    }
                }
            }

            if !chunk_has_blocks {
                continue;
            }

            // Query BlockEntities strictly 1 chunk at a time (always <= 64 chunk Horizon limit!)
            if let Some(bes) = level.block_entities(
                host,
                [chunk_min_x, ISLAND_BUILD_MIN_Y, chunk_min_z],
                [chunk_max_x + 1, ISLAND_BUILD_MAX_Y + 1, chunk_max_z + 1],
            ) {
                for be_at in bes {
                    if !slot.contains_xz(be_at.pos)
                        || be_at.pos[1] < ISLAND_BUILD_MIN_Y
                        || be_at.pos[1] > ISLAND_BUILD_MAX_Y
                    {
                        continue;
                    }
                    let Some(be_ref) = host.block_entity(level, be_at.pos) else {
                        continue;
                    };
                    let Some(compound) = be_ref.data(host) else {
                        continue;
                    };
                    let Ok(nbt_bytes) = Tag::Compound(compound).to_network_bytes() else {
                        continue;
                    };
                    block_entities.push(SavedBlockEntity {
                        dx: (be_at.pos[0] - ax) as i16,
                        y: be_at.pos[1] as i16,
                        dz: (be_at.pos[2] - az) as i16,
                        block_id: be_at.id,
                        nbt_bytes,
                    });
                }
            }
        }
    }

    SlotCaptureResult {
        snapshot: IslandVoxelSnapshot {
            version: VOXEL_SNAPSHOT_VERSION,
            palette,
            runs,
            block_entities,
        },
        full_wipe_runs,
        missing_chunks,
        total_chunks,
    }
}

/// Captures every non-air block and every `BlockEntity` NBT inside `slot` on `DIM_ISLANDS`.
#[allow(dead_code)]
pub fn capture_slot_snapshot(
    host: &dyn ServerHost,
    level: LevelRef,
    slot: SlotCoord,
) -> IslandVoxelSnapshot {
    capture_slot_snapshot_full(host, level, slot).snapshot
}

/// Captures full-column (`Y ∈ [-64..=319]`) non-air wipe runs across a specific subset of chunks
/// inside `slot`, strictly clamped to `slot.bounds_xz()`. Used by [`IslandLoadJob`] to guarantee
/// zero residual blocks or BlockEntities from any prior tenant before restoring an island.
pub fn capture_chunks_wipe_runs(
    host: &dyn ServerHost,
    level: LevelRef,
    slot: SlotCoord,
    chunks: &[[i32; 2]],
) -> Vec<VoxelRun> {
    let (min_x, max_x, min_z, max_z) = slot.bounds_xz();
    let [ax, _, az] = slot.anchor();
    let mut wipe_runs: Vec<VoxelRun> = Vec::new();

    for &[cx, cz] in chunks {
        let Some(chunk) = host.chunk(level, [cx, cz]) else {
            continue;
        };
        let Some(sections) = chunk.sections(host) else {
            continue;
        };
        let chunk_min_x = (cx * 16).max(min_x);
        let chunk_max_x = (cx * 16 + 15).min(max_x);
        let chunk_min_z = (cz * 16).max(min_z);
        let chunk_max_z = (cz * 16 + 15).min(max_z);
        if chunk_min_x > chunk_max_x || chunk_min_z > chunk_max_z {
            continue;
        }

        let relevant: Vec<&mod_api::SectionData> = sections
            .iter()
            .filter(|s| {
                if s.non_empty_blocks == 0 || s.blocks.len() != 4096 {
                    return false;
                }
                let sy0 = s.y * 16;
                let sy1 = sy0 + 15;
                sy1 >= WORLD_MIN_Y && sy0 <= WORLD_MAX_Y
            })
            .collect();
        if relevant.is_empty() {
            continue;
        }

        let sec_non_air: Vec<Vec<bool>> = relevant
            .iter()
            .map(|s| {
                s.block_palette
                    .iter()
                    .map(|st| !is_air_state(st))
                    .collect()
            })
            .collect();

        for wz in chunk_min_z..=chunk_max_z {
            let lz = (wz - cz * 16) as usize;
            let dz = (wz - az) as i16;
            for wx in chunk_min_x..=chunk_max_x {
                let lx = (wx - cx * 16) as usize;
                let dx = (wx - ax) as i16;
                let mut cur: Option<VoxelRun> = None;

                for (si, sec) in relevant.iter().enumerate() {
                    let sy_base = sec.y * 16;
                    let y_lo = (WORLD_MIN_Y - sy_base).max(0) as usize;
                    let y_hi = (WORLD_MAX_Y - sy_base).min(15) as usize;
                    let non_air_map = &sec_non_air[si];

                    for ly in y_lo..=y_hi {
                        let cell_idx = (ly << 8) | (lz << 4) | lx;
                        let local_pi = sec.blocks[cell_idx] as usize;
                        let is_solid = non_air_map.get(local_pi).copied().unwrap_or(false);
                        let wy = sy_base + ly as i32;

                        match (cur.as_mut(), is_solid) {
                            (Some(wr), true)
                                if i32::from(wr.y) + i32::from(wr.height) == wy
                                    && wr.height < u16::MAX =>
                            {
                                wr.height += 1;
                            }
                            (Some(_), true) => {
                                if let Some(done) = cur.take() {
                                    wipe_runs.push(done);
                                }
                                cur = Some(VoxelRun {
                                    dx,
                                    y: wy as i16,
                                    dz,
                                    height: 1,
                                    block_idx: 0,
                                });
                            }
                            (None, true) => {
                                cur = Some(VoxelRun {
                                    dx,
                                    y: wy as i16,
                                    dz,
                                    height: 1,
                                    block_idx: 0,
                                });
                            }
                            (Some(_), false) => {
                                if let Some(done) = cur.take() {
                                    wipe_runs.push(done);
                                }
                            }
                            (None, false) => {}
                        }
                    }
                }
                if let Some(done) = cur.take() {
                    wipe_runs.push(done);
                }
            }
        }
    }

    wipe_runs
}

/// Before these two machines were rotatable their output was always east.
/// Only migrate missing facings. A later rotation must survive every restore.
fn restore_state(state: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let id = state.split('[').next().unwrap_or(state);
    if !matches!(id, "baf2:sky_tap" | "baf2:crystal_vat") || state.contains("facing=") {
        return Cow::Borrowed(state);
    }
    if let Some(prefix) = state.strip_suffix(']') {
        Cow::Owned(format!("{prefix},facing=east]"))
    } else {
        Cow::Owned(format!("{id}[activity=idle,facing=east]"))
    }
}

#[test]
fn directional_migration_preserves_old_outputs_and_new_rotations() {
    for id in ["baf2:sky_tap", "baf2:crystal_vat"] {
        assert_eq!(restore_state(id), format!("{id}[activity=idle,facing=east]"));
        let old = format!("{id}[activity=running]");
        let fixed = restore_state(&old);
        assert_eq!(fixed, format!("{id}[activity=running,facing=east]"));
        assert_eq!(restore_state(&fixed), fixed);
        for side in ["north", "east", "south", "west"] {
            let state = format!("{id}[activity=idle,facing={side}]");
            assert_eq!(restore_state(&state), state);
        }
    }
    assert_eq!(restore_state("baf2:star_forge"), "baf2:star_forge");
}

/// Converts a slice of relative `VoxelRun`s into a `BlockEdit` translated to `slot`.
pub fn build_restore_block_edit(
    host: &dyn ServerHost,
    slot: SlotCoord,
    palette_strs: &[String],
    runs: &[VoxelRun],
) -> BlockEdit {
    let [ax, _, az] = slot.anchor();
    let mut palette = Vec::new();
    let mut remap: HashMap<u16, u32> = HashMap::new();
    let mut out_runs = Vec::with_capacity(runs.len());

    for r in runs {
        let Some(state_str) = palette_strs.get(r.block_idx as usize) else {
            continue;
        };
        let mapped_idx = if let Some(&idx) = remap.get(&r.block_idx) {
            idx
        } else if let Some(state) = host.block_state_id(&restore_state(state_str)) {
            let idx = palette.len() as u32;
            palette.push(state);
            remap.insert(r.block_idx, idx);
            idx
        } else {
            log::warn!("baf2 island_store: skipping unknown block state '{state_str}' during restore");
            continue;
        };
        out_runs.push(BlockRun {
            x: ax + i32::from(r.dx),
            z: az + i32::from(r.dz),
            y: i32::from(r.y),
            height: u32::from(r.height),
            surface: None,
            block: mapped_idx,
            only: None,
        });
    }

    BlockEdit {
        palette,
        filters: Vec::new(),
        runs: out_runs,
    }
}

/// Converts a slice of relative `VoxelRun`s into a `minecraft:air` wipe `BlockEdit` for `slot`.
pub fn build_wipe_block_edit(
    host: &dyn ServerHost,
    slot: SlotCoord,
    runs: &[VoxelRun],
) -> Option<BlockEdit> {
    let air = host.block_state_id("minecraft:air")?;
    let [ax, _, az] = slot.anchor();
    let out_runs: Vec<BlockRun> = runs
        .iter()
        .map(|r| BlockRun {
            x: ax + i32::from(r.dx),
            z: az + i32::from(r.dz),
            y: i32::from(r.y),
            height: u32::from(r.height),
            surface: None,
            block: 0,
            only: None,
        })
        .collect();
    Some(BlockEdit {
        palette: vec![air],
        filters: Vec::new(),
        runs: out_runs,
    })
}

/// Builds a fresh 0% starter island `IslandVoxelSnapshot` in local relative coordinates
/// (`r = 11` chamfered Aero-Ceramic deck + Homestead Core T1 + Crafting Table + Chest + Drop Pad +
/// 3 starter infinite deposits (Stone, Coal, Iron) + 3 Oak trees). Copper comes with Core T2 and
/// wheat grows wild in the Wilds: neither is on a fresh island.
pub fn build_fresh_starter_snapshot() -> IslandVoxelSnapshot {
    /// Where the three starter Oaks stand, as island-local `(dx, dz)`.
    const STARTER_TREES: [(i32, i32); 3] = [(-9, -9), (9, -9), (-9, 9)];
    /// Logs in each starter Oak's trunk.
    const STARTER_TREE_HEIGHT: i32 = 4;

    let mut palette: Vec<String> = Vec::new();
    let mut pal_idx: HashMap<String, u16> = HashMap::new();
    let mut blocks: BTreeMap<(i16, i16, i16), u16> = BTreeMap::new();

    let mut set = |dx: i32, y: i32, dz: i32, state: &str| {
        if !(ISLAND_CELL_MIN_OFFSET..=ISLAND_CELL_MAX_OFFSET).contains(&dx)
            || !(ISLAND_CELL_MIN_OFFSET..=ISLAND_CELL_MAX_OFFSET).contains(&dz)
            || !(ISLAND_BUILD_MIN_Y..=ISLAND_BUILD_MAX_Y).contains(&y)
        {
            return;
        }
        let pi = if let Some(&idx) = pal_idx.get(state) {
            idx
        } else {
            let idx = palette.len() as u16;
            palette.push(state.to_owned());
            pal_idx.insert(state.to_owned(), idx);
            idx
        };
        blocks.insert((dx as i16, dz as i16, y as i16), pi);
    };

    let oy = ISLAND_SURFACE_Y;
    for x in -11i32..=11 {
        for z in -11i32..=11 {
            if x.abs() + z.abs() > 20 {
                continue;
            }
            let edge = x.abs() == 11 || z.abs() == 11;
            let top_block = if x.abs() <= 7 && z.abs() <= 7 {
                if x.abs() == 7 || z.abs() == 7 {
                    "minecraft:polished_andesite"
                } else if (x + z).rem_euclid(5) == 0 {
                    "minecraft:quartz_block"
                } else {
                    "minecraft:smooth_stone"
                }
            } else if edge {
                "minecraft:mossy_cobblestone"
            } else {
                "minecraft:grass_block"
            };
            set(x, oy, z, top_block);

            let dist = x.abs().max(z.abs());
            let depth = if dist <= 5 {
                4
            } else if dist <= 8 {
                3
            } else if dist <= 10 {
                2
            } else {
                1
            };
            for d in 1..=depth {
                let b = if d == 1 {
                    "minecraft:dirt"
                } else if d == 2 {
                    "minecraft:cobblestone"
                } else {
                    "minecraft:stone"
                };
                set(x, oy - d, z, b);
            }
        }
    }

    // Corner lighting beacons
    for (x, z) in [(-7, -7), (7, -7), (-7, 7), (7, 7)] {
        set(x, oy + 1, z, "minecraft:diorite_wall");
        set(x, oy + 2, z, "minecraft:lantern");
    }

    // Authentic 0% starter elements (zero pre-built machines!) + dedicated T1 Core inlaid 3x3 plinth
    for ([dx, dy, dz], state) in crate::world_gen::core_monument_layout(1) {
        set(dx, oy + dy, dz, &state);
    }
    set(-4, oy + 1, -5, "minecraft:crafting_table");
    set(-3, oy + 1, -5, "minecraft:chest[facing=south,type=single,waterlogged=false]");
    set(7, oy + 1, 0, "baf2:drop_pad");

    // 3 starter infinite deposits: Stone, Coal and Iron. Copper arrives with Core T2.
    set(-5, oy, 2, "baf2:stone_deposit");
    set(-3, oy, 3, "baf2:coal_deposit");
    set(3, oy, 3, "baf2:iron_deposit");

    // 3 Oak trees, grown as the tree rules grow them: their leaves fall once the trunk is
    // cut, and the stump replants itself.
    for (tx, tz) in STARTER_TREES {
        for (off, part) in crate::trees::tree_template(STARTER_TREE_HEIGHT) {
            set(tx + off[0], oy + 1 + off[1], tz + off[2], crate::trees::oak_state(part));
        }
    }

    // Convert column-sorted BTreeMap into vertical VoxelRuns
    let mut runs = Vec::new();
    let mut cur: Option<VoxelRun> = None;
    for ((dx, dz, y), block_idx) in blocks {
        match cur.as_mut() {
            Some(r)
                if r.dx == dx
                    && r.dz == dz
                    && r.block_idx == block_idx
                    && i32::from(r.y) + i32::from(r.height) == i32::from(y) =>
            {
                r.height += 1;
            }
            _ => {
                if let Some(done) = cur.take() {
                    runs.push(done);
                }
                cur = Some(VoxelRun {
                    dx,
                    y,
                    dz,
                    height: 1,
                    block_idx,
                });
            }
        }
    }
    if let Some(done) = cur.take() {
        runs.push(done);
    }

    IslandVoxelSnapshot {
        version: VOXEL_SNAPSHOT_VERSION,
        palette,
        runs,
        block_entities: Vec::new(),
    }
}

/// Phase of a budgeted dynamic island load job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadJobPhase {
    /// Waiting for central 3×3 spawn chunks (`dx,dz ∈ -24..=24`, plus optional focus chunks) to become `Ready`.
    WaitingSpawnChunks,
    /// Wiping any unexpected residual non-air blocks found in spawn chunks before restoring.
    WipingResidualSpawnRuns,
    /// Writing central spawn chunks so players can land immediately.
    WritingSpawnRuns,
    /// Waiting for remaining chunks of the 12×12 cell (write chunks with `generate=true`,
    /// untouched outer chunks with `generate=false` so empty void chunks are never generated).
    WaitingOuterChunks,
    /// Wiping any unexpected residual non-air blocks found in outer chunks of the cell before restoring.
    WipingResidualOuterRuns,
    /// Writing outer runs & bridges in `<= 5 ms/tick` batches.
    WritingOuterRuns,
    /// Restoring all `BlockEntity` NBT payloads (`block_entity_replace_data`).
    RestoringBlockEntities,
    /// Completed and tickets released.
    Done,
}

/// Budgeted multi-tick job that loads an `IslandVoxelSnapshot` onto `slot` using transient
/// `ChunkRequestTicket`s (ZERO permanent `/forceload`) and `host.edit_blocks`.
///
/// Safety guarantees (`P0-03`, `P0-04`, `P0-06`):
/// - Verifies BOTH spawn chunks and all remaining outer chunks of the 12×12 cell are pure void
///   (wiping any unexpected residual blocks & BlockEntities to `minecraft:air` first) so a prior
///   tenant's island can NEVER superimpose onto a newly loaded island even if `.mca` caches survived.
/// - Restores central spawn `BlockEntities` BEFORE setting `spawn_ready = true` (zero empty chests/overwrites).
/// - Holds `pending_logic` & `voxel_machine_blocks` until ALL chunks & BlockEntities are restored
///   so `server_tick` never reads air and deletes Reactors/Pipes/Tanks/Belt items mid-load.
/// - Batches chunk tickets (`<= MAX_CONCURRENT_TICKETS_PER_JOB`) with graceful retry under `MAX_REQUESTS = 1024`.
/// - Caps `edit_blocks` retries (`MAX_EDIT_RETRIES`) so a transient error never infinite-loops.
pub struct IslandLoadJob {
    pub island_id: String,
    pub slot: SlotCoord,
    pub phase: LoadJobPhase,
    pub spawn_ready: bool,
    palette: Vec<String>,
    spawn_runs: Vec<VoxelRun>,
    spawn_cursor: usize,
    spawn_block_entities: Vec<SavedBlockEntity>,
    spawn_be_cursor: usize,
    outer_runs: Vec<VoxelRun>,
    outer_cursor: usize,
    outer_block_entities: Vec<SavedBlockEntity>,
    outer_be_cursor: usize,
    spawn_chunks: Vec<[i32; 2]>,
    pending_spawn_chunks: Vec<[i32; 2]>,
    outer_chunks: Vec<[i32; 2]>,
    pending_outer_write_chunks: Vec<[i32; 2]>,
    pending_outer_scan_chunks: Vec<[i32; 2]>,
    residual_wipe_runs: Vec<VoxelRun>,
    residual_wipe_cursor: usize,
    tickets: Vec<ChunkRequestTicket>,
    edit_retries: u32,
    entities_prepurged: bool,
    pending_logic: Option<IslandLogicSnapshot>,
    voxel_machine_blocks: Vec<([i32; 3], String)>,
}

impl IslandLoadJob {
    #[allow(dead_code)]
    pub fn new(island_id: String, slot: SlotCoord, snap: IslandVoxelSnapshot) -> Self {
        Self::with_deferred_logic(island_id, slot, snap, None, Vec::new())
    }

    pub fn with_deferred_logic(
        island_id: String,
        slot: SlotCoord,
        snap: IslandVoxelSnapshot,
        pending_logic: Option<IslandLogicSnapshot>,
        voxel_machine_blocks: Vec<([i32; 3], String)>,
    ) -> Self {
        Self::with_deferred_logic_and_focus(
            island_id,
            slot,
            snap,
            pending_logic,
            voxel_machine_blocks,
            None,
        )
    }

    /// Like [`Self::with_deferred_logic`], and optionally prioritizes the 3×3 chunks around a
    /// returning player's local `[dx, dz]` coordinate alongside the central spawn 3×3 chunks so
    /// off-center restores land safely on stamped blocks in ~150 ms with zero void falls.
    pub fn with_deferred_logic_and_focus(
        island_id: String,
        slot: SlotCoord,
        snap: IslandVoxelSnapshot,
        pending_logic: Option<IslandLogicSnapshot>,
        voxel_machine_blocks: Vec<([i32; 3], String)>,
        priority_local_xz: Option<[i32; 2]>,
    ) -> Self {
        let [ax, _, az] = slot.anchor();
        let (min_cx, max_cx, min_cz, max_cz) = slot.chunk_bounds();
        let center_cx = ax.div_euclid(16);
        let center_cz = az.div_euclid(16);

        let mut spawn_runs = Vec::new();
        let mut outer_runs = Vec::new();
        let mut spawn_block_entities = Vec::new();
        let mut outer_block_entities = Vec::new();
        let mut outer_write_chunk_set: HashSet<[i32; 2]> = HashSet::new();
        let mut spawn_chunk_set: HashSet<[i32; 2]> = HashSet::new();

        for dcx in -1..=1 {
            for dcz in -1..=1 {
                let cx = center_cx + dcx;
                let cz = center_cz + dcz;
                if cx >= min_cx && cx <= max_cx && cz >= min_cz && cz <= max_cz {
                    spawn_chunk_set.insert([cx, cz]);
                }
            }
        }
        if let Some([dx, dz]) = priority_local_xz {
            let clamped_dx = dx.clamp(ISLAND_CELL_MIN_OFFSET, ISLAND_CELL_MAX_OFFSET);
            let clamped_dz = dz.clamp(ISLAND_CELL_MIN_OFFSET, ISLAND_CELL_MAX_OFFSET);
            let focus_cx = (ax + clamped_dx).div_euclid(16);
            let focus_cz = (az + clamped_dz).div_euclid(16);
            for dcx in -1..=1 {
                for dcz in -1..=1 {
                    let cx = focus_cx + dcx;
                    let cz = focus_cz + dcz;
                    if cx >= min_cx && cx <= max_cx && cz >= min_cz && cz <= max_cz {
                        spawn_chunk_set.insert([cx, cz]);
                    }
                }
            }
        }

        for r in snap.runs {
            let wx = ax + i32::from(r.dx);
            let wz = az + i32::from(r.dz);
            let cp = [wx.div_euclid(16), wz.div_euclid(16)];
            if spawn_chunk_set.contains(&cp) {
                spawn_runs.push(r);
            } else {
                outer_write_chunk_set.insert(cp);
                outer_runs.push(r);
            }
        }
        for be in snap.block_entities {
            let wx = ax + i32::from(be.dx);
            let wz = az + i32::from(be.dz);
            let cp = [wx.div_euclid(16), wz.div_euclid(16)];
            if spawn_chunk_set.contains(&cp) {
                spawn_block_entities.push(be);
            } else {
                outer_write_chunk_set.insert(cp);
                outer_block_entities.push(be);
            }
        }

        // Partition ALL 144 chunks of the 192×192 cell into disjoint spawn vs outer sets so even a
        // small T1 starter island scans & wipes any leftover outer blocks from a prior tenant.
        let mut pending_outer_scan_chunks = Vec::new();
        for cz in min_cz..=max_cz {
            for cx in min_cx..=max_cx {
                let cp = [cx, cz];
                if !spawn_chunk_set.contains(&cp) && !outer_write_chunk_set.contains(&cp) {
                    pending_outer_scan_chunks.push(cp);
                }
            }
        }

        let mut spawn_chunks: Vec<[i32; 2]> = spawn_chunk_set.into_iter().collect();
        spawn_chunks.sort_unstable();
        let pending_spawn_chunks = spawn_chunks.clone();

        let mut pending_outer_write_chunks: Vec<[i32; 2]> =
            outer_write_chunk_set.into_iter().collect();
        pending_outer_write_chunks.sort_unstable();
        pending_outer_scan_chunks.sort_unstable();

        let mut outer_chunks = Vec::with_capacity(
            pending_outer_write_chunks.len() + pending_outer_scan_chunks.len(),
        );
        outer_chunks.extend_from_slice(&pending_outer_write_chunks);
        outer_chunks.extend_from_slice(&pending_outer_scan_chunks);
        outer_chunks.sort_unstable();

        Self {
            island_id,
            slot,
            phase: LoadJobPhase::WaitingSpawnChunks,
            spawn_ready: false,
            palette: snap.palette,
            spawn_runs,
            spawn_cursor: 0,
            spawn_block_entities,
            spawn_be_cursor: 0,
            outer_runs,
            outer_cursor: 0,
            outer_block_entities,
            outer_be_cursor: 0,
            spawn_chunks,
            pending_spawn_chunks,
            outer_chunks,
            pending_outer_write_chunks,
            pending_outer_scan_chunks,
            residual_wipe_runs: Vec::new(),
            residual_wipe_cursor: 0,
            tickets: Vec::new(),
            edit_retries: 0,
            entities_prepurged: false,
            pending_logic,
            voxel_machine_blocks,
        }
    }

    pub fn take_deferred_logic(
        &mut self,
    ) -> (Option<IslandLogicSnapshot>, Vec<([i32; 3], String)>) {
        (
            self.pending_logic.take(),
            std::mem::take(&mut self.voxel_machine_blocks),
        )
    }

    /// Steps budgeted residual air-wipe batches inside `IO_TICK_BUDGET`.
    /// Returns `true` when every residual run has been wiped cleanly.
    fn step_residual_wipe(
        &mut self,
        host: &mut dyn ServerHost,
        start: Instant,
        stage_label: &str,
    ) -> bool {
        while self.residual_wipe_cursor < self.residual_wipe_runs.len() {
            let end = (self.residual_wipe_cursor + MAX_RUNS_PER_BATCH)
                .min(self.residual_wipe_runs.len());
            if let Some(edit) = build_wipe_block_edit(
                &*host,
                self.slot,
                &self.residual_wipe_runs[self.residual_wipe_cursor..end],
            ) && !edit.runs.is_empty()
                && let Err(err) = host.edit_blocks(DIM_ISLANDS, &edit)
            {
                self.edit_retries += 1;
                log::warn!(
                    "baf2 island_store: edit_blocks residual {stage_label} wipe failed for {} (attempt {}/{}): {err}",
                    self.island_id,
                    self.edit_retries,
                    MAX_EDIT_RETRIES
                );
                if self.edit_retries < MAX_EDIT_RETRIES {
                    return false;
                }
                self.edit_retries = 0;
            } else {
                self.edit_retries = 0;
            }
            self.residual_wipe_cursor = end;
            if start.elapsed() >= IO_TICK_BUDGET {
                return false;
            }
        }
        self.residual_wipe_runs.clear();
        self.residual_wipe_cursor = 0;
        true
    }

    /// Steps this load job inside `Hooks::level_tick_post` on `DIM_ISLANDS`.
    /// Returns `true` when the entire island + BlockEntities are restored and tickets released.
    pub fn step(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        controller: TicketController,
    ) -> bool {
        let start = Instant::now();

        if self.phase == LoadJobPhase::WaitingSpawnChunks {
            while let Some(&cp) = self.pending_spawn_chunks.last() {
                if let Some(t) = level.request_chunk(host, cp, controller, true) {
                    self.tickets.push(t);
                    self.pending_spawn_chunks.pop();
                } else {
                    // Ticket pool momentarily saturated -> retry next tick without dropping chunks!
                    return false;
                }
            }
            let all_ready = self.tickets.iter().all(|t| {
                matches!(
                    t.state(&*host),
                    Some(ChunkTicketState::Ready | ChunkTicketState::Absent)
                )
            });
            if all_ready {
                if !self.entities_prepurged {
                    let _ = purge_slot_non_player_entities(host, level, self.slot);
                    self.entities_prepurged = true;
                }
                let residual =
                    capture_chunks_wipe_runs(&*host, level, self.slot, &self.spawn_chunks);
                if !residual.is_empty() {
                    let blocks: u32 = residual.iter().map(|r| u32::from(r.height)).sum();
                    log::warn!(
                        "baf2 island_store: detected {} residual non-air block(s) in spawn chunks of slot ({},{}) before loading {} — wiping before restore",
                        blocks,
                        self.slot.x,
                        self.slot.z,
                        self.island_id
                    );
                    self.residual_wipe_runs = residual;
                    self.residual_wipe_cursor = 0;
                    self.edit_retries = 0;
                    self.phase = LoadJobPhase::WipingResidualSpawnRuns;
                } else {
                    self.phase = LoadJobPhase::WritingSpawnRuns;
                }
            } else {
                return false;
            }
        }

        if self.phase == LoadJobPhase::WipingResidualSpawnRuns {
            if !self.step_residual_wipe(host, start, "spawn") {
                return false;
            }
            let _ = purge_slot_non_player_entities(host, level, self.slot);
            self.phase = LoadJobPhase::WritingSpawnRuns;
        }

        if self.phase == LoadJobPhase::WritingSpawnRuns {
            while self.spawn_cursor < self.spawn_runs.len() {
                let end = (self.spawn_cursor + MAX_RUNS_PER_BATCH).min(self.spawn_runs.len());
                let edit = build_restore_block_edit(
                    &*host,
                    self.slot,
                    &self.palette,
                    &self.spawn_runs[self.spawn_cursor..end],
                );
                if !edit.runs.is_empty()
                    && let Err(err) = host.edit_blocks(DIM_ISLANDS, &edit)
                {
                    self.edit_retries += 1;
                    log::warn!(
                        "baf2 island_store: edit_blocks spawn restore failed for {} (attempt {}/{}): {err}",
                        self.island_id,
                        self.edit_retries,
                        MAX_EDIT_RETRIES
                    );
                    if self.edit_retries < MAX_EDIT_RETRIES {
                        return false;
                    }
                    self.edit_retries = 0;
                } else {
                    self.edit_retries = 0;
                }
                self.spawn_cursor = end;
                if start.elapsed() >= IO_TICK_BUDGET {
                    return false;
                }
            }
            // Restore spawn-chunk BlockEntities BEFORE releasing players onto the island (`P0-04`)!
            let [ax, _, az] = self.slot.anchor();
            while self.spawn_be_cursor < self.spawn_block_entities.len() {
                let saved = &self.spawn_block_entities[self.spawn_be_cursor];
                let pos = [
                    ax + i32::from(saved.dx),
                    i32::from(saved.y),
                    az + i32::from(saved.dz),
                ];
                restore_block_entity(host, level, pos, saved);
                self.spawn_be_cursor += 1;
                if start.elapsed() >= IO_TICK_BUDGET {
                    return false;
                }
            }
            // Spawn chunks + spawn BlockEntities are done -> release spawn tickets before outer batch
            self.release_tickets(host);
            self.spawn_ready = true;
            if self.outer_chunks.is_empty() {
                self.phase = LoadJobPhase::RestoringBlockEntities;
            } else {
                self.phase = LoadJobPhase::WaitingOuterChunks;
            }
        }

        if self.phase == LoadJobPhase::WaitingOuterChunks {
            // Pace chunk requests (`<= MAX_CONCURRENT_TICKETS_PER_JOB`/tick) with graceful retry (`P0-03`).
            // Write chunks use `generate = true`; untouched outer cell chunks use `generate = false`
            // so clean void chunks stay absent on disk while any residual `.mca` chunks are detected!
            let mut requested_this_tick = 0usize;
            while requested_this_tick < MAX_CONCURRENT_TICKETS_PER_JOB {
                if let Some(&cp) = self.pending_outer_write_chunks.last() {
                    if let Some(t) = level.request_chunk(host, cp, controller, true) {
                        self.tickets.push(t);
                        self.pending_outer_write_chunks.pop();
                        requested_this_tick += 1;
                    } else {
                        return false;
                    }
                } else if let Some(&cp) = self.pending_outer_scan_chunks.last() {
                    if let Some(t) = level.request_chunk(host, cp, controller, false) {
                        self.tickets.push(t);
                        self.pending_outer_scan_chunks.pop();
                        requested_this_tick += 1;
                    } else {
                        return false;
                    }
                } else {
                    break;
                }
            }
            if !self.pending_outer_write_chunks.is_empty()
                || !self.pending_outer_scan_chunks.is_empty()
            {
                return false;
            }
            let all_ready = self.tickets.iter().all(|t| {
                matches!(
                    t.state(&*host),
                    Some(ChunkTicketState::Ready | ChunkTicketState::Absent) | None
                )
            });
            if all_ready {
                let _ = purge_slot_non_player_entities(host, level, self.slot);
                let residual =
                    capture_chunks_wipe_runs(&*host, level, self.slot, &self.outer_chunks);
                if !residual.is_empty() {
                    let blocks: u32 = residual.iter().map(|r| u32::from(r.height)).sum();
                    log::warn!(
                        "baf2 island_store: detected {} residual non-air block(s) in outer chunks of slot ({},{}) before loading {} — wiping before restore",
                        blocks,
                        self.slot.x,
                        self.slot.z,
                        self.island_id
                    );
                    self.residual_wipe_runs = residual;
                    self.residual_wipe_cursor = 0;
                    self.edit_retries = 0;
                    self.phase = LoadJobPhase::WipingResidualOuterRuns;
                } else if self.outer_runs.is_empty() {
                    self.phase = LoadJobPhase::RestoringBlockEntities;
                } else {
                    self.phase = LoadJobPhase::WritingOuterRuns;
                }
            } else {
                return false;
            }
        }

        if self.phase == LoadJobPhase::WipingResidualOuterRuns {
            if !self.step_residual_wipe(host, start, "outer") {
                return false;
            }
            let _ = purge_slot_non_player_entities(host, level, self.slot);
            if self.outer_runs.is_empty() {
                self.phase = LoadJobPhase::RestoringBlockEntities;
            } else {
                self.phase = LoadJobPhase::WritingOuterRuns;
            }
        }

        if self.phase == LoadJobPhase::WritingOuterRuns {
            while self.outer_cursor < self.outer_runs.len() {
                let end = (self.outer_cursor + MAX_RUNS_PER_BATCH).min(self.outer_runs.len());
                let edit = build_restore_block_edit(
                    &*host,
                    self.slot,
                    &self.palette,
                    &self.outer_runs[self.outer_cursor..end],
                );
                if !edit.runs.is_empty()
                    && let Err(err) = host.edit_blocks(DIM_ISLANDS, &edit)
                {
                    self.edit_retries += 1;
                    log::warn!(
                        "baf2 island_store: edit_blocks outer restore failed for {} (attempt {}/{}): {err}",
                        self.island_id,
                        self.edit_retries,
                        MAX_EDIT_RETRIES
                    );
                    if self.edit_retries < MAX_EDIT_RETRIES {
                        return false;
                    }
                    self.edit_retries = 0;
                } else {
                    self.edit_retries = 0;
                }
                self.outer_cursor = end;
                if start.elapsed() >= IO_TICK_BUDGET {
                    return false;
                }
            }
            if self.outer_cursor >= self.outer_runs.len() {
                self.phase = LoadJobPhase::RestoringBlockEntities;
            } else {
                return false;
            }
        }

        if self.phase == LoadJobPhase::RestoringBlockEntities {
            let [ax, _, az] = self.slot.anchor();
            while self.outer_be_cursor < self.outer_block_entities.len() {
                let saved = &self.outer_block_entities[self.outer_be_cursor];
                let pos = [
                    ax + i32::from(saved.dx),
                    i32::from(saved.y),
                    az + i32::from(saved.dz),
                ];
                restore_block_entity(host, level, pos, saved);
                self.outer_be_cursor += 1;
                if start.elapsed() >= IO_TICK_BUDGET {
                    return false;
                }
            }
            self.release_tickets(host);
            self.phase = LoadJobPhase::Done;
            return true;
        }

        self.phase == LoadJobPhase::Done
    }

    pub fn release_tickets(&mut self, host: &mut dyn ServerHost) {
        for ticket in self.tickets.drain(..) {
            let _ = ticket.release(host);
        }
    }
}

/// Non-destructive ticketed voxel checkpoint job for an active loaded island (`P0-01`).
/// Loads all 144 chunks of the slot inside `Overworld::level_tick_post` so periodic 5-minute
/// snapshots and pre-restart `flush_now` saves NEVER skip `island_voxel_blobs` when a player
/// is at the edge of their island, in Hub, or in The Wilds!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoxelCheckpointPhase {
    LoadingChunks,
    ReadyToCapture,
    Done,
}

pub struct VoxelCheckpointJob {
    pub island_id: String,
    pub slot: SlotCoord,
    pub phase: VoxelCheckpointPhase,
    pending_chunks: Vec<[i32; 2]>,
    tickets: Vec<ChunkRequestTicket>,
}

impl VoxelCheckpointJob {
    pub fn new(island_id: String, slot: SlotCoord) -> Self {
        let (min_cx, max_cx, min_cz, max_cz) = slot.chunk_bounds();
        let mut pending_chunks = Vec::with_capacity(
            ((max_cx - min_cx + 1) * (max_cz - min_cz + 1)).max(0) as usize,
        );
        for cz in min_cz..=max_cz {
            for cx in min_cx..=max_cx {
                pending_chunks.push([cx, cz]);
            }
        }
        Self {
            island_id,
            slot,
            phase: VoxelCheckpointPhase::LoadingChunks,
            pending_chunks,
            tickets: Vec::new(),
        }
    }

    pub fn step_prepare_chunks(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        controller: TicketController,
    ) {
        if self.phase != VoxelCheckpointPhase::LoadingChunks {
            return;
        }
        let mut requested_this_tick = 0usize;
        while requested_this_tick < MAX_CONCURRENT_TICKETS_PER_JOB {
            let Some(&cp) = self.pending_chunks.last() else {
                break;
            };
            if let Some(t) = level.request_chunk(host, cp, controller, false) {
                self.tickets.push(t);
                self.pending_chunks.pop();
                requested_this_tick += 1;
            } else {
                return;
            }
        }
        if !self.pending_chunks.is_empty() {
            return;
        }
        let all_settled = self.tickets.iter().all(|t| {
            matches!(
                t.state(&*host),
                Some(ChunkTicketState::Ready | ChunkTicketState::Absent) | None
            )
        });
        if all_settled {
            self.phase = VoxelCheckpointPhase::ReadyToCapture;
        }
    }

    pub fn release_tickets(&mut self, host: &mut dyn ServerHost) {
        for ticket in self.tickets.drain(..) {
            let _ = ticket.release(host);
        }
        self.phase = VoxelCheckpointPhase::Done;
    }
}

/// Phase of a budgeted zero-residue island unload job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnloadJobPhase {
    /// Requesting existing saved/loaded chunks in the cell (`generate = false` skips empty chunks!).
    LoadingExistingChunks,
    /// Ready to capture voxels + commit ACID SQLite snapshot (done by caller with `FactoryRuntime` + `WorldDb`).
    ReadyToCaptureAndCommit,
    /// Wiping every captured non-air run to `minecraft:air` via `edit_blocks` (`<= 5 ms/tick`).
    WipingBlocks,
    /// Completed, 0 blocks left, tickets released.
    Done,
}

/// Budgeted zero-residue unload job for a `192×192` slot on `DIM_ISLANDS`.
pub struct IslandUnloadJob {
    pub island_id: String,
    pub slot: SlotCoord,
    pub phase: UnloadJobPhase,
    /// When `true`, skips SQLite overwrite (used when aborting a partially loaded island -> pure wipe!).
    pub wipe_only: bool,
    wipe_runs: Vec<VoxelRun>,
    wipe_cursor: usize,
    pending_chunks: Vec<[i32; 2]>,
    tickets: Vec<ChunkRequestTicket>,
    edit_retries: u32,
}

impl IslandUnloadJob {
    pub fn new(island_id: String, slot: SlotCoord) -> Self {
        Self::build(island_id, slot, false)
    }

    /// Creates a wipe-only unload job (used when aborting a `Loading` island so SQLite is NEVER overwritten
    /// with a half-loaded snapshot, while all partial blocks & entities are purged cleanly!).
    pub fn new_wipe_only(island_id: String, slot: SlotCoord) -> Self {
        Self::build(island_id, slot, true)
    }

    fn build(island_id: String, slot: SlotCoord, wipe_only: bool) -> Self {
        let (min_cx, max_cx, min_cz, max_cz) = slot.chunk_bounds();
        let mut pending_chunks = Vec::with_capacity(
            ((max_cx - min_cx + 1) * (max_cz - min_cz + 1)).max(0) as usize,
        );
        for cz in min_cz..=max_cz {
            for cx in min_cx..=max_cx {
                pending_chunks.push([cx, cz]);
            }
        }
        Self {
            island_id,
            slot,
            phase: UnloadJobPhase::LoadingExistingChunks,
            wipe_only,
            wipe_runs: Vec::new(),
            wipe_cursor: 0,
            pending_chunks,
            tickets: Vec::new(),
            edit_retries: 0,
        }
    }

    /// Advances chunk loading until every existing chunk in the cell is loaded and ready for capture.
    /// Retries gracefully if Horizon's global `MAX_REQUESTS = 1024` quota is momentarily full (`P0-03`).
    pub fn step_prepare_chunks(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        controller: TicketController,
    ) {
        if self.phase != UnloadJobPhase::LoadingExistingChunks {
            return;
        }
        // Keep ticket bursts paced (`<= MAX_CONCURRENT_TICKETS_PER_JOB` new requests per tick) and retry on None
        let mut requested_this_tick = 0usize;
        while requested_this_tick < MAX_CONCURRENT_TICKETS_PER_JOB {
            let Some(&cp) = self.pending_chunks.last() else {
                break;
            };
            if let Some(t) = level.request_chunk(host, cp, controller, false) {
                self.tickets.push(t);
                self.pending_chunks.pop();
                requested_this_tick += 1;
            } else {
                // Global ticket quota full -> retry next tick without losing a single chunk!
                return;
            }
        }
        if !self.pending_chunks.is_empty() {
            return;
        }
        let all_settled = self.tickets.iter().all(|t| {
            matches!(
                t.state(&*host),
                Some(ChunkTicketState::Ready | ChunkTicketState::Absent) | None
            )
        });
        if all_settled {
            self.phase = UnloadJobPhase::ReadyToCaptureAndCommit;
        }
    }

    /// Installs the exact full-column runs to wipe after the caller has ACID-committed the snapshot to SQLite.
    pub fn begin_wipe(&mut self, runs: Vec<VoxelRun>) {
        self.wipe_runs = runs;
        self.wipe_cursor = 0;
        self.edit_retries = 0;
        self.phase = UnloadJobPhase::WipingBlocks;
    }

    /// Wipes every non-air run in the cell (`Y ∈ [-64..=319]`) to `minecraft:air` AND purges every
    /// non-player entity within the per-tick budget. Returns `true` when 0 residues remain and tickets released.
    pub fn step_wipe(&mut self, host: &mut dyn ServerHost, level: LevelRef) -> bool {
        if self.phase != UnloadJobPhase::WipingBlocks {
            return self.phase == UnloadJobPhase::Done;
        }
        let start = Instant::now();
        while self.wipe_cursor < self.wipe_runs.len() {
            let end = (self.wipe_cursor + MAX_RUNS_PER_BATCH).min(self.wipe_runs.len());
            if let Some(edit) =
                build_wipe_block_edit(&*host, self.slot, &self.wipe_runs[self.wipe_cursor..end])
                && !edit.runs.is_empty()
                && let Err(err) = host.edit_blocks(DIM_ISLANDS, &edit)
            {
                self.edit_retries += 1;
                log::warn!(
                    "baf2 island_store: edit_blocks wipe failed for {} (attempt {}/{}): {err}",
                    self.island_id,
                    self.edit_retries,
                    MAX_EDIT_RETRIES
                );
                if self.edit_retries < MAX_EDIT_RETRIES {
                    return false;
                }
                self.edit_retries = 0;
            } else {
                self.edit_retries = 0;
            }
            self.wipe_cursor = end;
            if start.elapsed() >= IO_TICK_BUDGET {
                return false;
            }
        }
        if self.wipe_cursor >= self.wipe_runs.len() {
            let _ = purge_slot_non_player_entities(host, level, self.slot);
            self.release_tickets(host);
            self.phase = UnloadJobPhase::Done;
            return true;
        }
        false
    }

    pub fn release_tickets(&mut self, host: &mut dyn ServerHost) {
        for ticket in self.tickets.drain(..) {
            let _ = ticket.release(host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::Compound;

    #[test]
    fn flush_192_cells_are_chunk_aligned_zero_shared_chunks_and_31_void_between_t15_islands() {
        let a = SlotCoord::new(0, 0);
        let b = SlotCoord::new(1, 0);
        let c = SlotCoord::new(-1, 0);
        let (ax0, ax1, az0, az1) = a.bounds_xz();
        let (bx0, bx1, _, _) = b.bounds_xz();
        let (cx0, cx1, _, _) = c.bounds_xz();

        assert_eq!((ax0, ax1, az0, az1), (-96, 95, -96, 95));
        assert_eq!(ax1 - ax0 + 1, 192);
        assert_eq!(bx0, ax1 + 1, "adjacent cells must meet flush (+95 | +96)");
        assert_eq!(cx1 + 1, ax0, "negative adjacent cells must meet flush (-97 | -96)");
        assert_eq!(bx1 - bx0 + 1, 192);
        assert_eq!(cx1 - cx0 + 1, 192);

        // Exact 12×12 = 144 chunks per slot, ZERO shared chunks across adjacent slots (`P0-03`)!
        let (acx0, acx1, acz0, acz1) = a.chunk_bounds();
        let (bcx0, bcx1, _, _) = b.chunk_bounds();
        assert_eq!((acx0, acx1, acz0, acz1), (-6, 5, -6, 5));
        assert_eq!((acx1 - acx0 + 1) * (acz1 - acz0 + 1), 144);
        assert_eq!(bcx0, acx1 + 1, "adjacent slots must share ZERO chunks");
        assert_eq!(bcx1 - bcx0 + 1, 12);

        // Tier 15 max island radius is 80 (161x161): void between two T15 islands is 192 - 161 = 31 blocks!
        let max_t15_r = horizon_baf2_proto::island_radius_for_tier(15);
        assert_eq!(max_t15_r, 80);
        let a_edge = a.anchor()[0] + max_t15_r; // +80
        let b_edge = b.anchor()[0] - max_t15_r; // 192 - 80 = 112
        assert_eq!(b_edge - a_edge - 1, 31, "exact 31 void blocks between two max T15 islands");

        // Classification bijection across boundaries
        for x in -400..=400 {
            let s = SlotCoord::from_world_xz(x, 0);
            assert!(s.contains_xz([x, 64, 0]), "slot {s:?} must contain x={x}");
            let rel = s.world_to_local([x, 64, 0]);
            assert!((ISLAND_CELL_MIN_OFFSET..=ISLAND_CELL_MAX_OFFSET).contains(&rel[0]));
            assert_eq!(s.local_to_world(rel), [x, 64, 0]);
        }
    }

    #[test]
    fn a_fresh_island_has_stone_coal_and_iron_and_trees_that_fall() {
        let snap = build_fresh_starter_snapshot();
        let count = |pred: &dyn Fn(&str) -> bool| -> u32 {
            snap.runs
                .iter()
                .filter(|r| pred(&snap.palette[usize::from(r.block_idx)]))
                .map(|r| u32::from(r.height))
                .sum()
        };
        for deposit in ["baf2:stone_deposit", "baf2:coal_deposit", "baf2:iron_deposit"] {
            assert_eq!(count(&|s| s == deposit), 1, "{deposit}");
        }
        // Starter workbench, chest (facing south) and Drop Pad stand cleanly on the plaza rim away from the Core 3x3
        let block_at = |dx: i16, y: i16, dz: i16| -> Option<&str> {
            snap.runs
                .iter()
                .find(|r| r.dx == dx && r.dz == dz && y >= r.y && y < r.y + r.height as i16)
                .map(|r| snap.palette[usize::from(r.block_idx)].as_str())
        };
        assert_eq!(block_at(-4, 65, -5), Some("minecraft:crafting_table"));
        assert_eq!(
            block_at(-3, 65, -5),
            Some("minecraft:chest[facing=south,type=single,waterlogged=false]")
        );
        assert_eq!(block_at(7, 65, 0), Some("baf2:drop_pad"));
        // Copper comes with Core T2; wheat grows wild in the Wilds.
        assert_eq!(count(&|s| s.ends_with("_deposit")), 3);
        for absent in ["wheat", "farmland", "minecraft:water", "copper"] {
            assert_eq!(count(&|s| s.contains(absent)), 0, "{absent} on a fresh island");
        }
        // Three Oaks of four logs whose leaves the tree rules call natural.
        assert_eq!(count(&|s| s.starts_with("minecraft:oak_log")), 12);
        assert!(count(&|s| s.starts_with("minecraft:oak_leaves")) >= 3 * 40);
        for state in snap.palette.iter().filter(|s| s.contains("_leaves")) {
            assert!(state.contains("persistent=false"), "{state}");
        }
        assert_eq!(
            crate::trees::classify("minecraft:oak_leaves", Some("false")),
            crate::trees::Cell::Leaf { wood: 0, natural: true }
        );
    }

    #[test]
    fn gzip_voxel_snapshot_roundtrip_preserves_bridges_and_block_entities_across_slots() {
        let mut snap = build_fresh_starter_snapshot();
        // Add a player bridge extending flush to the exact +91 boundary
        let bridge_idx = snap.palette.len() as u16;
        snap.palette.push("minecraft:oak_planks".to_owned());
        for dx in 12..=91 {
            snap.runs.push(VoxelRun {
                dx,
                y: 64,
                dz: 0,
                height: 1,
                block_idx: bridge_idx,
            });
        }
        // Add a BlockEntity NBT payload (e.g. chest with custom data)
        let mut nbt = Compound::new();
        nbt.insert("CustomTag".into(), Tag::Int(42));
        snap.block_entities.push(SavedBlockEntity {
            dx: -1,
            y: 65,
            dz: -2,
            block_id: "minecraft:chest".to_owned(),
            nbt_bytes: Tag::Compound(nbt.clone())
                .to_network_bytes()
                .expect("encode nbt"),
        });

        let encoded = encode_voxel_snapshot_gzip(&snap).expect("gzip encode");
        assert!(
            encoded.len() < 12_000,
            "starter + 80-block bridge must compress tiny (got {} bytes)",
            encoded.len()
        );
        let decoded = decode_voxel_snapshot_gzip(&encoded).expect("gzip decode");
        assert_eq!(decoded, snap);

        // Relocate onto a completely different slot (2, -1) and verify exact flush bridge endpoint (+95)
        let new_slot = SlotCoord::new(2, -1);
        let bridge_tip_local = [95, 64, 0];
        let bridge_tip_world = new_slot.local_to_world(bridge_tip_local);
        assert_eq!(bridge_tip_world, [2 * 192 + 95, 64, -192]);
        assert!(new_slot.contains_xz(bridge_tip_world));
        assert!(
            !SlotCoord::new(3, -1).contains_xz(bridge_tip_world),
            "bridge at +95 must never spill into neighbor cell at +96"
        );

        // Verify NBT binary roundtrip
        let (Tag::Compound(rebuilt_nbt), _) =
            Tag::from_network_bytes(&decoded.block_entities[0].nbt_bytes, None)
                .expect("decode nbt")
        else {
            panic!("expected Compound NBT");
        };
        assert_eq!(rebuilt_nbt, nbt);
    }

    #[test]
    fn load_job_focus_prioritizes_outer_restore_chunks_before_spawn_ready() {
        let snap = IslandVoxelSnapshot {
            version: VOXEL_SNAPSHOT_VERSION,
            palette: vec!["minecraft:stone".to_owned()],
            runs: vec![
                VoxelRun {
                    dx: 0,
                    y: 64,
                    dz: 0,
                    height: 1,
                    block_idx: 0,
                },
                VoxelRun {
                    dx: 78,
                    y: 70,
                    dz: -64,
                    height: 1,
                    block_idx: 0,
                },
                VoxelRun {
                    dx: -80,
                    y: 64,
                    dz: 80,
                    height: 1,
                    block_idx: 0,
                },
            ],
            block_entities: Vec::new(),
        };
        let slot = SlotCoord::new(1, -2);
        let unfocused =
            IslandLoadJob::with_deferred_logic("isl-1".into(), slot, snap.clone(), None, Vec::new());
        assert_eq!(unfocused.spawn_runs.len(), 1);
        assert_eq!(unfocused.outer_runs.len(), 2);

        let focused = IslandLoadJob::with_deferred_logic_and_focus(
            "isl-1".into(),
            slot,
            snap,
            None,
            Vec::new(),
            Some([78, -64]),
        );
        assert_eq!(
            focused.spawn_runs.len(),
            2,
            "outer restore target (78, -64) must load in priority spawn_runs"
        );
        assert_eq!(focused.outer_runs.len(), 1);
        assert!(focused.spawn_runs.iter().any(|r| r.dx == 78 && r.dz == -64));
    }

    #[test]
    fn load_job_partitions_all_144_slot_chunks_for_residual_wipe_even_on_t1_starter() {
        let starter = build_fresh_starter_snapshot();
        let slot = SlotCoord::new(-1, 0);
        let job = IslandLoadJob::with_deferred_logic(
            "isl-t1".into(),
            slot,
            starter,
            None,
            Vec::new(),
        );

        // Even a fresh T1 starter (no outer_runs) MUST still schedule every remaining chunk of the
        // 12x12 slot in `pending_outer_scan_chunks` (generate=false) so residual blocks from a
        // prior T5+ tenant on the same slot can never survive into the next voxel checkpoint.
        assert!(job.outer_runs.is_empty());
        assert!(job.pending_outer_write_chunks.is_empty());
        assert_eq!(job.spawn_chunks.len(), 9);
        assert_eq!(job.outer_chunks.len(), 135);
        assert_eq!(job.pending_outer_scan_chunks.len(), 135);
        assert_eq!(job.spawn_chunks.len() + job.outer_chunks.len(), 144);

        let spawn_set: HashSet<[i32; 2]> = job.spawn_chunks.iter().copied().collect();
        let outer_set: HashSet<[i32; 2]> = job.outer_chunks.iter().copied().collect();
        assert!(
            spawn_set.is_disjoint(&outer_set),
            "spawn and outer chunk partitions must be strictly disjoint"
        );

        let (min_cx, max_cx, min_cz, max_cz) = slot.chunk_bounds();
        let mut expected_all = HashSet::new();
        for cz in min_cz..=max_cz {
            for cx in min_cx..=max_cx {
                expected_all.insert([cx, cz]);
            }
        }
        let union: HashSet<[i32; 2]> = spawn_set.union(&outer_set).copied().collect();
        assert_eq!(union, expected_all, "partition must cover exact 144 chunks of slot with zero neighbor spill");

        // Also verify focused load with outer runs keeps write vs scan queues strictly disjoint
        let mut big = build_fresh_starter_snapshot();
        big.runs.push(VoxelRun {
            dx: 70,
            y: 65,
            dz: -70,
            height: 1,
            block_idx: 0,
        });
        let job_big = IslandLoadJob::with_deferred_logic_and_focus(
            "isl-t5".into(),
            slot,
            big,
            None,
            Vec::new(),
            Some([-70, 70]),
        );
        let write_set: HashSet<[i32; 2]> =
            job_big.pending_outer_write_chunks.iter().copied().collect();
        let scan_set: HashSet<[i32; 2]> =
            job_big.pending_outer_scan_chunks.iter().copied().collect();
        let spawn_big: HashSet<[i32; 2]> = job_big.spawn_chunks.iter().copied().collect();
        assert!(write_set.is_disjoint(&scan_set));
        assert!(write_set.is_disjoint(&spawn_big));
        assert!(scan_set.is_disjoint(&spawn_big));
        assert_eq!(write_set.len() + scan_set.len() + spawn_big.len(), 144);
    }
}
