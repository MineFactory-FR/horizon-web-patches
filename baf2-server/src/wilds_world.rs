//! The worlds of the server: the Hub, the transit void and the Wild (`ADR-0010`).
//!
//! The Wild is one continuous `1536×1536` world, new at every cycle (`docs/WORLDS.md`, D-22):
//! [`crate::wilds_plan::Plan`] draws its biomes, its relief, its places and its seven wonders
//! from the seed of the cycle, [`crate::wilds_compose::compose`] turns that plan into the blocks
//! of a chunk, and the generator here only copies them into the engine.
//!
//! The same plan answers the server at run time: the biome of a position, the height of the
//! ground, where a player lands, and which place stands where.

use std::sync::Arc;

use horizon_baf2_proto::{DIM_HUB, DIM_WILDS_TRANSIT, WILDS_BIOMES, WILDS_HALF_SIZE};
use mod_api::{
    BiomeSource, BiomeSourceKind, BlockKey, BlockState, ChunkAccess, ChunkGenerator, DimensionSettings,
    Registrar, RuntimeGenerator, RuntimeLevel, ServerHost,
};

use crate::wilds_compose::{ChunkBlocks, HEIGHT, compose};
use crate::wilds_kit::{self as kit, Class};
use crate::wilds_plan::Plan;

pub const GEN_VOID_ID: &str = "baf2_engine:void_gen";
pub const GEN_HUB_ID: &str = "baf2_engine:hub_gen";
pub const GEN_WILDS_ID: &str = "baf2_engine:wilds_gen";
pub const BIOME_SOURCE_WILDS_ID: &str = "baf2_engine:wilds_biomes";
pub const DIM_HUB_TEMPLATE: &str = "baf2_engine:hub_template";
pub const DIM_WILDS_TRANSIT_TEMPLATE: &str = "baf2_engine:wilds_transit_template";

/// The block of every code of [`kit::SPECS`], resolved once at startup.
#[derive(Clone)]
struct WildsPalette {
    keys: Arc<[BlockKey]>,
}

impl WildsPalette {
    fn from_registrar(r: &mut dyn Registrar) -> Self {
        Self { keys: kit::SPECS.iter().map(|spec| r.block_key(spec.id)).collect() }
    }
}

/// Pre-resolved `BlockKey` palette for the dedicated Community Hub Plaza (`baf2_engine:hub`, Hub v1).
#[derive(Clone, Copy)]
struct HubBlockKeys {
    polished_deepslate: BlockKey,
    deepslate_bricks: BlockKey,
    deepslate_brick_wall: BlockKey,
    quartz_block: BlockKey,
    smooth_stone: BlockKey,
    polished_andesite: BlockKey,
    copper_block: BlockKey,
    cut_copper: BlockKey,
    gold_block: BlockKey,
    iron_block: BlockKey,
    sea_lantern: BlockKey,
    stone: BlockKey,
    diorite_wall: BlockKey,
    lantern: BlockKey,
    beacon: BlockKey,
    homestead_core: BlockKey,
    drop_pad: BlockKey,
    wireless_terminal: BlockKey,
    crafting_table: BlockKey,
    iron_trophy: BlockKey,
    gold_trophy: BlockKey,
    diamond_trophy: BlockKey,
    nova_trophy: BlockKey,
}

impl HubBlockKeys {
    fn from_registrar(r: &mut dyn Registrar) -> Self {
        Self {
            polished_deepslate: r.block_key("minecraft:polished_deepslate"),
            deepslate_bricks: r.block_key("minecraft:deepslate_bricks"),
            deepslate_brick_wall: r.block_key("minecraft:deepslate_brick_wall"),
            quartz_block: r.block_key("minecraft:quartz_block"),
            smooth_stone: r.block_key("minecraft:smooth_stone"),
            polished_andesite: r.block_key("minecraft:polished_andesite"),
            copper_block: r.block_key("minecraft:copper_block"),
            cut_copper: r.block_key("minecraft:cut_copper"),
            gold_block: r.block_key("minecraft:gold_block"),
            iron_block: r.block_key("minecraft:iron_block"),
            sea_lantern: r.block_key("minecraft:sea_lantern"),
            stone: r.block_key("minecraft:stone"),
            diorite_wall: r.block_key("minecraft:diorite_wall"),
            lantern: r.block_key("minecraft:lantern"),
            beacon: r.block_key("minecraft:beacon"),
            homestead_core: r.block_key("baf2:homestead_core"),
            drop_pad: r.block_key("baf2:drop_pad"),
            wireless_terminal: r.block_key("baf2:wireless_terminal"),
            crafting_table: r.block_key("minecraft:crafting_table"),
            iron_trophy: r.block_key("baf2:iron_trophy"),
            gold_trophy: r.block_key("baf2:gold_trophy"),
            diamond_trophy: r.block_key("baf2:diamond_trophy"),
            nova_trophy: r.block_key("baf2:nova_trophy"),
        }
    }
}

/// Registers all custom dimensions, chunk generators, and biome sources at startup (`Hooks::register`).
pub fn register_world_types(registrar: &mut dyn Registrar) {
    let palette = WildsPalette::from_registrar(registrar);
    let hub_keys = HubBlockKeys::from_registrar(registrar);
    registrar.register_biome_source("wilds_biomes", WildsBiomeSource);
    registrar.register_chunk_generator("void_gen", VoidChunkGenerator);
    registrar.register_chunk_generator("hub_gen", HubChunkGenerator { keys: hub_keys });
    registrar.register_chunk_generator("wilds_gen", WildsChunkGenerator { palette });

    // 1. Template for dedicated protected Community Hub dimension (`baf2_engine:hub`)
    registrar.register_dimension(
        "hub_template",
        DimensionSettings {
            min_y: 0,
            height: 256,
            logical_height: 256,
            has_skylight: true,
            has_ceiling: false,
            generator: GEN_HUB_ID.to_owned(),
            biome: "minecraft:plains".to_owned(),
            biome_source: BiomeSourceKind::Fixed,
            has_fixed_time: true,
            skybox: "overworld".to_owned(),
            sky_light_level: 15.0,
            sea_level: Some(62),
            bed_can_sleep: "never".to_owned(),
            bed_can_set_spawn: "never".to_owned(),
            sky_color: Some("#78a7ff".to_owned()),
            fog_color: Some("#c0d8ff".to_owned()),
            day_cycle: "overworld".to_owned(),
            ..DimensionSettings::default()
        },
    );

    // 2. Template for cosmic reset transit dimension (`baf2_engine:wilds_transit`)
    registrar.register_dimension(
        "wilds_transit_template",
        DimensionSettings {
            min_y: 0,
            height: 256,
            logical_height: 256,
            has_skylight: false,
            has_ceiling: false,
            generator: GEN_VOID_ID.to_owned(),
            biome: "minecraft:the_end".to_owned(),
            biome_source: BiomeSourceKind::Fixed,
            has_fixed_time: true,
            ambient_light: 0.35,
            skybox: "end".to_owned(),
            sky_light_level: 10.0,
            sea_level: Some(62),
            bed_can_sleep: "never".to_owned(),
            bed_can_set_spawn: "never".to_owned(),
            sky_color: Some("#0c142a".to_owned()),
            fog_color: Some("#1d2b53".to_owned()),
            day_cycle: "end".to_owned(),
            ..DimensionSettings::default()
        },
    );

    // 3. Template dimension type for ping-pong runtime `The Wilds` instances (`wilds_a` <-> `wilds_b`)
    registrar.register_dimension(
        "wilds",
        DimensionSettings {
            min_y: 0,
            height: 256,
            logical_height: 256,
            has_skylight: true,
            has_ceiling: false,
            generator: GEN_WILDS_ID.to_owned(),
            mod_biome_source: Some(BIOME_SOURCE_WILDS_ID.to_owned()),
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

/// Opens the permanent runtime dimensions (`baf2_engine:hub` and `baf2_engine:wilds_transit`)
/// backed by their registered templates so `host.level(...)` and cross-dimension teleports are
/// always live immediately after boot.
pub fn open_static_runtime_dimensions(host: &mut dyn ServerHost) {
    if !host.runtime_levels().is_open(DIM_HUB) {
        let req = RuntimeLevel::new(
            DIM_HUB_TEMPLATE,
            RuntimeGenerator::Mod(GEN_HUB_ID.to_owned()),
            1,
        );
        match host.runtime_levels().open(DIM_HUB, req) {
            Ok(_) => log::info!("baf2_engine: queued opening Map Hub '{DIM_HUB}'"),
            Err(e) => log::warn!("baf2_engine: failed to open '{DIM_HUB}': {e:?}"),
        }
    }
    if !host.runtime_levels().is_open(DIM_WILDS_TRANSIT) {
        let req = RuntimeLevel::new(DIM_WILDS_TRANSIT_TEMPLATE, RuntimeGenerator::Void, 2);
        match host.runtime_levels().open(DIM_WILDS_TRANSIT, req) {
            Ok(_) => log::info!("baf2_engine: queued opening Transit dimension '{DIM_WILDS_TRANSIT}'"),
            Err(e) => log::warn!("baf2_engine: failed to open '{DIM_WILDS_TRANSIT}': {e:?}"),
        }
    }
}

/// Procedural generator for `baf2_engine:hub` (Hub v1 Launch):
/// Builds the Solar-Industrial 33×33 octagonal Community Hub Plaza strictly inside chunks
/// `[-1..=1, -1..=1]` with zero chunk tickets and pure void everywhere else:
/// - **Center `(0, 0)`**: Welcome Homestead Core monument + unobstructed spawn deck at `(0.5, 65.5, 4.5)`
/// - **North (`z = -10..-12`)**: 3-step physical Top-10 Industrial Podium (`#1 Nova`, `#2 Diamond`, `#3 Gold`)
/// - **South (`z = 10..12`)**: Monumental The Wilds Portal Archway + live Drop Pad
/// - **West (`x = -8`)**: Logistics & Factory Station (Wireless Terminal, Crafting Table, Drop Pad)
/// - **East (`x = +8`)**: Return-Island & Community Beacon Pad flanked by trophies
pub struct HubChunkGenerator {
    keys: HubBlockKeys,
}

impl ChunkGenerator for HubChunkGenerator {
    fn build_terrain(&self, chunk: &mut dyn ChunkAccess) {
        let cp = chunk.pos();
        if !(-1..=1).contains(&cp.x) || !(-1..=1).contains(&cp.z) {
            return;
        }
        let oy = horizon_baf2_proto::ISLAND_SURFACE_Y;
        let k = self.keys;
        let deepslate = chunk.state(k.polished_deepslate);
        let ds_bricks = chunk.state(k.deepslate_bricks);
        let ds_wall = chunk.state(k.deepslate_brick_wall);
        let quartz = chunk.state(k.quartz_block);
        let smooth = chunk.state(k.smooth_stone);
        let andesite = chunk.state(k.polished_andesite);
        let copper = chunk.state(k.copper_block);
        let cut_copper = chunk.state(k.cut_copper);
        let gold = chunk.state(k.gold_block);
        let iron = chunk.state(k.iron_block);
        let lantern_blk = chunk.state(k.sea_lantern);
        let stone = chunk.state(k.stone);
        let wall = chunk.state(k.diorite_wall);
        let lantern = chunk.state(k.lantern);
        let beacon = chunk.state(k.beacon);
        let homestead_core = chunk.state(k.homestead_core);
        let drop_pad = chunk.state(k.drop_pad);
        let wireless_terminal = chunk.state(k.wireless_terminal);
        let crafting_table = chunk.state(k.crafting_table);
        let iron_trophy = chunk.state(k.iron_trophy);
        let gold_trophy = chunk.state(k.gold_trophy);
        let diamond_trophy = chunk.state(k.diamond_trophy);
        let nova_trophy = chunk.state(k.nova_trophy);

        let base_x = cp.x * 16;
        let base_z = cp.z * 16;

        for lx in 0..16i32 {
            let x = base_x + lx;
            if x.abs() > 16 {
                continue;
            }
            for lz in 0..16i32 {
                let z = base_z + lz;
                if z.abs() > 16 || x.abs() + z.abs() > 26 {
                    continue;
                }
                let edge = x.abs() == 16 || z.abs() == 16 || x.abs() + z.abs() >= 25;
                let on_avenue = x.abs() <= 1 || z.abs() <= 1;
                let avenue_trim = (x.abs() == 2 && z.abs() > 4 && z.abs() < 14)
                    || (z.abs() == 2 && x.abs() > 4 && x.abs() < 14);
                let in_podium_bay = (-5..=5).contains(&x) && (-13..=-8).contains(&z);
                let in_wilds_bay = (-3..=3).contains(&x) && (9..=13).contains(&z);
                let in_west_bay = (-10..=-6).contains(&x) && (-3..=3).contains(&z);
                let in_east_bay = (6..=10).contains(&x) && (-3..=3).contains(&z);

                let top = if edge {
                    deepslate
                } else if (x, z) == (0, 0) || matches!((x.abs(), z.abs()), (4, 4) | (3, 10) | (8, 3)) {
                    lantern_blk
                } else if (x, z) == (8, 0) {
                    beacon
                } else if x.abs() <= 4 && z.abs() <= 4 {
                    if x.abs() == 3 && z.abs() == 3 {
                        cut_copper
                    } else if (x + z).rem_euclid(2) == 0 {
                        quartz
                    } else {
                        smooth
                    }
                } else if in_podium_bay {
                    if z == -12 && x.abs() <= 4 {
                        ds_bricks
                    } else if x.abs() == 5 || z == -8 {
                        cut_copper
                    } else {
                        deepslate
                    }
                } else if in_wilds_bay {
                    if (x, z) == (0, 11) || (x, z) == (0, 12) {
                        lantern_blk
                    } else if x.abs() == 3 {
                        cut_copper
                    } else {
                        ds_bricks
                    }
                } else if in_west_bay || in_east_bay {
                    if x.abs() == 10 || x.abs() == 6 || z.abs() == 3 {
                        cut_copper
                    } else {
                        quartz
                    }
                } else if avenue_trim {
                    cut_copper
                } else if on_avenue {
                    andesite
                } else if (x * 5 + z * 7).rem_euclid(19) == 0 {
                    lantern_blk
                } else {
                    smooth
                };

                chunk.set_block([x, oy, z], top);
                // Provide 3×3 iron base directly beneath the East Community Beacon so it shines cleanly
                let sub = if (7..=9).contains(&x) && (-1..=1).contains(&z) {
                    iron
                } else {
                    deepslate
                };
                chunk.set_block([x, oy - 1, z], sub);
                if x.abs() <= 12 && z.abs() <= 12 {
                    chunk.set_block([x, oy - 2, z], stone);
                }

                // Low anti-fall outer parapet with panoramic openings at the 4 cardinal avenues
                if edge && x.abs() > 3 && z.abs() > 3 && (x + z).rem_euclid(2) == 0 {
                    chunk.set_block([x, oy + 1, z], ds_wall);
                }

                // 8 Solar-Industrial illuminated perimeter colonnade pillars
                if matches!(
                    (x, z),
                    (-11, -11)
                        | (11, -11)
                        | (-11, 11)
                        | (11, 11)
                        | (-14, 0)
                        | (14, 0)
                        | (0, -14)
                        | (0, 14)
                ) {
                    chunk.set_block([x, oy + 1, z], deepslate);
                    chunk.set_block([x, oy + 2, z], wall);
                    chunk.set_block([x, oy + 3, z], cut_copper);
                    chunk.set_block([x, oy + 4, z], lantern);
                }

                // North Wing: Raised Top-10 Industrial Podium backdrop & 3 stepped plinths
                if z == -12 && x.abs() <= 4 {
                    chunk.set_block([x, oy + 1, z], ds_bricks);
                    if x.abs() == 4 {
                        chunk.set_block([x, oy + 2, z], wall);
                        chunk.set_block([x, oy + 3, z], lantern);
                    }
                }
                match (x, z) {
                    // #1 Center Podium (2-high Gold + Nova Trophy)
                    (0, -10) => {
                        chunk.set_block([x, oy + 1, z], gold);
                        chunk.set_block([x, oy + 2, z], gold);
                        chunk.set_block([x, oy + 3, z], nova_trophy);
                    }
                    // #2 Left Podium (1-high Iron + Diamond Trophy)
                    (-3, -10) => {
                        chunk.set_block([x, oy + 1, z], iron);
                        chunk.set_block([x, oy + 2, z], diamond_trophy);
                    }
                    // #3 Right Podium (1-high Copper + Gold Trophy)
                    (3, -10) => {
                        chunk.set_block([x, oy + 1, z], copper);
                        chunk.set_block([x, oy + 2, z], gold_trophy);
                    }
                    _ => {}
                }

                // South Wing: Monumental The Wilds Portal Archway (`z = 12`, `x = -2..=2`)
                if z == 12 && x.abs() == 2 {
                    chunk.set_block([x, oy + 1, z], deepslate);
                    chunk.set_block([x, oy + 2, z], cut_copper);
                    chunk.set_block([x, oy + 3, z], deepslate);
                    chunk.set_block([x, oy + 4, z], cut_copper);
                    chunk.set_block([x, oy + 5, z], lantern);
                } else if z == 12 && x.abs() <= 1 {
                    chunk.set_block([x, oy + 4, z], if x == 0 { lantern_blk } else { deepslate });
                }

                // Central Welcome Core & Functional Hub Stations (all public read-only safe)
                let special = match (x, z) {
                    (0, 0) => Some(homestead_core),
                    (0, 10) => Some(drop_pad),
                    (-8, 0) => Some(wireless_terminal),
                    (-8, -2) => Some(crafting_table),
                    (-8, 2) => Some(drop_pad),
                    (8, -2) | (8, 2) => Some(iron_trophy),
                    _ => None,
                };
                if let Some(st) = special {
                    chunk.set_block([x, oy + 1, z], st);
                }
            }
        }
    }
}

/// Pure void generator for `baf2_engine:wilds_transit`.
pub struct VoidChunkGenerator;

impl ChunkGenerator for VoidChunkGenerator {
    fn build_terrain(&self, _chunk: &mut dyn ChunkAccess) {
        // Pure air — Hub plaza is built explicitly around (0, 64, 0) once.
    }
}

/// The Minecraft biome of each biome of the Wild: it tints the sky, the fog, the grass and the
/// water as a player walks from one to the next.
pub struct WildsBiomeSource;

impl BiomeSource for WildsBiomeSource {
    fn possible_biomes(&self) -> Vec<String> {
        vec![
            "minecraft:forest".to_owned(),          // 0: Bois du Foudroyé
            "minecraft:desert".to_owned(),          // 1: Mer de Sel
            "minecraft:stony_peaks".to_owned(),     // 2: Monts Fendus (PvP)
            "minecraft:swamp".to_owned(),           // 3: Marais des Forges
            "minecraft:badlands".to_owned(),        // 4: Terres Ocres
            "minecraft:eroded_badlands".to_owned(), // 5: Plateau des Cendres (PvP)
            "minecraft:end_highlands".to_owned(),   // 6: Champ d'Impact (PvP)
        ]
    }

    fn noise_biome(&self, quart: [i32; 3], seed: i64) -> u16 {
        u16::from(wilds_biome_at(quart[0] << 2, quart[2] << 2, seed))
    }
}

/// The biome of a position of the Wild of `seed`.
pub fn wilds_biome_at(x: i32, z: i32, seed: i64) -> u8 {
    Plan::get(seed).biome(x, z)
}

/// The height of the ground of the Wild of `seed`: the top solid block of the column, places
/// left aside.
pub fn wilds_surface_height(x: i32, z: i32, seed: i64) -> i32 {
    Plan::get(seed).height(x, z)
}

/// Where a player lands in the Wild of `seed` (D-23): one of its landing spots, drawn by
/// `roll`, in a quiet biome and away from every place, and never one of `seen`, those they had
/// in this cycle ([`Plan::fresh_landing`]). Adds it to `seen`. Returns the feet position, the
/// height of the ground there and the biome.
pub fn wilds_landing(roll: u64, seed: i64, seen: &mut Vec<[i32; 2]>) -> ([f64; 3], i32, u8) {
    let plan = Plan::get(seed);
    let column = plan.fresh_landing(roll, seen).or_else(|| {
        // They saw them all: over again, still not where they landed last.
        seen.drain(..seen.len().saturating_sub(1));
        plan.fresh_landing(roll, seen)
    });
    let [x, y, z] = match column {
        Some([x, z]) => {
            seen.push([x, z]);
            [x, plan.height(x, z) + 1, z]
        }
        None => plan.landing(roll),
    };
    ([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5], y - 1, plan.biome(x, z))
}

/// Where a player is put back in the Wild of `seed` when their own place cannot be given back
/// (they fell under the map, or the map was redrawn since): the landing of `biome_index`, and
/// a landing of another biome when that one has none, as the dangerous biomes do (D-23). Always
/// the same place for the same biome and seed. Returns the feet position and the height of the
/// ground there.
pub fn wilds_anchor_landing_pos(biome_index: u8, seed: i64) -> ([f64; 3], i32) {
    let plan = Plan::get(seed);
    let [x, y, z] = plan.landing_in(biome_index).unwrap_or_else(|| plan.landing(u64::from(biome_index)));
    ([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5], y - 1)
}

#[inline]
pub(crate) fn hash_u64(x: i32, y: i32, z: i32, seed: i64) -> u64 {
    let mut h = (seed as u64)
        ^ (i64::from(x) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (i64::from(y) as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (i64::from(z) as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}


/// The generator of the Wild: it copies what [`compose`] drew into the chunk.
pub struct WildsChunkGenerator {
    palette: WildsPalette,
}

impl ChunkGenerator for WildsChunkGenerator {
    fn build_terrain(&self, chunk: &mut dyn ChunkAccess) {
        let cp = chunk.pos();
        let (bx, bz) = (cp.x * 16, cp.z * 16);
        // Outside the world and its rim: the void, at no cost.
        let limit = WILDS_HALF_SIZE + 16;
        if bx > limit || bx + 15 < -limit || bz > limit || bz + 15 < -limit {
            return;
        }
        let plan = Plan::get(chunk.seed());
        let blocks: ChunkBlocks = compose(&plan, cp.x, cp.z);

        // The blocks that join their neighbours carry the sides they join.
        let joins: std::collections::HashMap<u32, u8> = blocks.joins.iter().copied().collect();
        let mut states: [Option<BlockState>; 256] = [None; 256];
        let mut joined: std::collections::HashMap<(u8, u8), BlockState> = std::collections::HashMap::new();
        for lx in 0..16 {
            for lz in 0..16 {
                let base = ChunkBlocks::index(lx, 0, lz);
                for y in 0..HEIGHT {
                    let index = base + y as usize;
                    let code = blocks.cells[index];
                    if code == 0 {
                        continue;
                    }
                    let Some(spec) = kit::SPECS.get(usize::from(code)) else { continue };
                    let key = self.palette.keys[usize::from(code)];
                    let state = if spec.class == Class::Connect {
                        let mask = joins.get(&(index as u32)).copied().unwrap_or(0);
                        *joined.entry((code, mask)).or_insert_with(|| chunk.state_with(key, &join_properties(spec.id, mask)))
                    } else {
                        *states[usize::from(code)].get_or_insert_with(|| {
                            if spec.props.is_empty() { chunk.state(key) } else { chunk.state_with(key, spec.props) }
                        })
                    };
                    chunk.set_block([bx + lx, y, bz + lz], state);
                }
            }
        }
    }
}

/// The properties of a fence, of bars or of a low wall that joins the sides of `mask` (bits for
/// north, east, south and west).
fn join_properties(id: &str, mask: u8) -> [(&'static str, &'static str); 5] {
    let wall = id.ends_with("_wall");
    let side = |bit: u8| match (mask & (1 << bit) != 0, wall) {
        (true, true) => "low",
        (false, true) => "none",
        (true, false) => "true",
        (false, false) => "false",
    };
    // A wall keeps its post unless it runs straight through; fences and bars have none to set.
    let straight = mask == 0b0101 || mask == 0b1010;
    let last = if wall { ("up", if straight { "false" } else { "true" }) } else { ("waterlogged", "false") };
    [("north", side(0)), ("east", side(1)), ("south", side(2)), ("west", side(3)), last]
}

/// Returns the static `WildsBiomeDef` for any `biome_index` (`0..=6`).
pub fn wilds_biome_def(biome_index: u8) -> &'static horizon_baf2_proto::WildsBiomeDef {
    WILDS_BIOMES
        .iter()
        .find(|b| b.index == biome_index)
        .unwrap_or(&WILDS_BIOMES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landing_is_on_the_ground_of_a_quiet_biome_and_changes_with_the_roll() {
        let seed = 987_654_321_i64;
        let mut seen = std::collections::HashSet::new();
        for roll in 0..40u64 {
            let (pos, ground, biome) = wilds_landing(roll.wrapping_mul(0x9E37_79B9_7F4A_7C15), seed, &mut Vec::new());
            let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
            assert_eq!(ground, wilds_surface_height(x, z, seed), "a landing is not on the ground");
            assert_eq!(pos[1], f64::from(ground + 1));
            assert_eq!(biome, wilds_biome_at(x, z, seed));
            assert!(!horizon_baf2_proto::wilds_biome_is_pvp(biome), "a player landed in a PvP biome");
            seen.insert((x, z));
        }
        assert!(seen.len() >= 12, "only {} landing spots in 40 draws", seen.len());
    }

    #[test]
    fn a_wall_joins_low_and_a_fence_joins_true() {
        assert_eq!(join_properties("minecraft:cobblestone_wall", 0b0101)[0], ("north", "low"));
        assert_eq!(join_properties("minecraft:cobblestone_wall", 0b0101)[4], ("up", "false"));
        assert_eq!(join_properties("minecraft:oak_fence", 0b0010)[1], ("east", "true"));
        assert_eq!(join_properties("minecraft:iron_bars", 0)[3], ("west", "false"));
    }
}
