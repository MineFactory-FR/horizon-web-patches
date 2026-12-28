//! Admin Lab Zone 4 — Unified Procedural QA Complex (`Émail Essentiel` + `Symbiose` + `Graine T15`).
//!
//! Replaces the old bare flat Zone 4 grid at `[-256, 64, 0]` with a complete, 100 % procedural
//! visual & functional QA facility strictly contained inside a single `192×192` cell (`SlotCoord(-1, 0)`):
//! 1. **Galerie Showroom (`39 × 47`, `dx ∈ -19..=19`, `dz ∈ -23..=+23`)**:
//!    - Spruce/copper/glass gallery with `baf2:workshop_light` central aisle, hanging lanterns, and planters.
//!    - Flagship Émail Essentiel machines up front (`dz = -16`), all **100** non-core BAF2 blocks on pedestals,
//!      plus the assembled **Tier 15 Graine de lumière** monument (`homestead_core`, `core_plinth`, `core_pylon`,
//!      `core_spire`) crowning the north axis (`dz = +21`) — covering **104/104 BAF2 blocks**.
//!    - **4 Catalog Chests** at entry (`dz = -19`, `dx ∈ {-7, -4, +4, +7}`) pre-filled with all **92 BAF2 items**
//!      in alphabetical catalog order (`23` items per chest).
//! 2. **Nef Industrielle (`41 × 38`, `dx ∈ -20..=+20`, `dz ∈ +23..=+62`)**:
//!    - Faithful steel/timber/copper vaulted industrial hall (`baf2:workshop_*`, skylights, mineral markers).
//!    - **4 Live 25-block Symbiose Production Lines** (`dz = 37, 43, 49, 55`):
//!      - Iron (`express_belt`): `iron_grit` → `smelter` (coupled Lv2) → `press` → `iron_plate`
//!      - Copper (`fast_belt`): `copper_grit` → `smelter` (coupled Lv2) → `wire_mill` → `copper_wire`
//!      - Glass (`conveyor_belt`): `stone` → `crusher` (coupled Lv2) → `smelter` (coupled Lv2) → `glass`
//!      - Gold (`express_belt`): `gold_grit` → `smelter` (coupled Lv2) → `press` → `gold_plate`
//!    - **58 `baf2:solar_panel`** (`dz = 59..=60`) under open sky + **13 `baf2:battery_cell`** (`dz = 29`).
//! 3. **Strictly Isolated On-Demand Simulation (`AdminLabSim`)**:
//!    - Runs ONLY inside `baf2_engine:admin_lab` when `>= 1` player is in the Lab and `!sim_paused`.
//!    - Uses its own `BeltNetwork` + local machine progress/power maps — ZERO link to survival islands/economy.
//!    - Cleared completely on Lab unload (`0` CPU / `0` RAM at rest).

use crate::admin_lab::QA_SHOWROOM_BLOCKS;
use crate::belts::{BeltHandoff, BeltNetwork, BeltTiles};
use crate::{native_slots, recipes, world_gen};
use horizon_baf2_proto::{DIM_ADMIN_LAB, MAX_CORE_TIER, MachineActivity as Activity};
use mod_api::{BlockUpdateFlags, HostTransaction, ITEMS, LevelRef, ServerHost};
use std::collections::HashMap;

pub const QA_ORIGIN: [i32; 3] = [-256, 64, 0];
pub const QA_MIN_X: i32 = QA_ORIGIN[0] - 20; // -276
pub const QA_MAX_X: i32 = QA_ORIGIN[0] + 20; // -236
pub const QA_MIN_Z: i32 = QA_ORIGIN[2] - 23; // -23
pub const QA_MAX_Z: i32 = QA_ORIGIN[2] + 62; // +62

/// Inclusive chunk bounds `(min_cx, max_cx, min_cz, max_cz)` covering the entire Zone 4 QA Complex (24 chunks).
pub const QA_CHUNK_BOUNDS: (i32, i32, i32, i32) = (
    QA_MIN_X.div_euclid(16),
    QA_MAX_X.div_euclid(16),
    QA_MIN_Z.div_euclid(16),
    QA_MAX_Z.div_euclid(16),
);

/// Central focal point of the Tier 15 Graine de lumière showcase at the north end of the Galerie.
pub const QA_GRAINE_ORIGIN: [i32; 3] = [QA_ORIGIN[0], QA_ORIGIN[1], QA_ORIGIN[2] + 21];

/// X offsets for the 4 entry Catalog Chests (`dz = -19`, `y = 65`), 23 BAF2 items per chest.
pub const CATALOG_CHEST_DX: [i32; 4] = [-7, -4, 4, 7];
pub const CATALOG_CHEST_DZ: i32 = -19;

/// Flagship Émail Essentiel machines displayed in the front row (`dz = -16`) of the Galerie.
const FLAGSHIP_BLOCKS: &[&str] = &[
    "baf2:press",
    "baf2:burner_drill",
    "baf2:electric_drill",
    "baf2:deep_drill",
    "baf2:crusher",
    "baf2:conveyor_belt",
    "baf2:fast_belt",
    "baf2:express_belt",
    "baf2:belt_loader",
    "baf2:express_loader",
];

/// Complete sorted catalog of all **92** non-block BAF2 items (`23 × 4` chests).
pub const QA_SHOWROOM_ITEMS: &[&str] = &[
    "baf2:advanced_coupler",
    "baf2:arc_caster",
    "baf2:atomic_bomb",
    "baf2:biomass",
    "baf2:caged_cave_golem",
    "baf2:caged_cow",
    "baf2:caged_draugr_skeleton",
    "baf2:caged_draugr_zombie",
    "baf2:caged_magma_golem",
    "baf2:caged_pig",
    "baf2:caged_sheep",
    "baf2:comet_beacon",
    "baf2:comet_core",
    "baf2:comet_shard",
    "baf2:containment_plate",
    "baf2:copper_grit",
    "baf2:copper_wire",
    "baf2:cryo_cell",
    "baf2:deposit_seed_coal",
    "baf2:deposit_seed_copper",
    "baf2:deposit_seed_gold",
    "baf2:deposit_seed_iron",
    "baf2:deposit_seed_stone",
    "baf2:deposit_seed_uranium",
    "baf2:deposit_seed_voltite",
    "baf2:dusk_moss",
    "baf2:fertiliser",
    "baf2:focus_lens",
    "baf2:glow_dust",
    "baf2:gold_grit",
    "baf2:gold_plate",
    "baf2:graphite",
    "baf2:graphite_rod",
    "baf2:heat_exchanger",
    "baf2:homing_beacon",
    "baf2:iron_grit",
    "baf2:iron_hammer",
    "baf2:iron_plate",
    "baf2:isotope_shard",
    "baf2:jetpack",
    "baf2:logic_board",
    "baf2:machine_hull",
    "baf2:machine_parts",
    "baf2:mob_cage",
    "baf2:moonstone",
    "baf2:moonstone_dust",
    "baf2:motor",
    "baf2:nova_blade",
    "baf2:nova_bomb",
    "baf2:nova_boots",
    "baf2:nova_chestplate",
    "baf2:nova_core",
    "baf2:nova_coupler",
    "baf2:nova_gauntlets",
    "baf2:nova_helmet",
    "baf2:nova_jetpack",
    "baf2:nova_leggings",
    "baf2:nova_matter",
    "baf2:nova_multitool",
    "baf2:nova_wrench",
    "baf2:nuclear_waste",
    "baf2:ore_lens",
    "baf2:plutonium_pellet",
    "baf2:pocket_terminal",
    "baf2:power_coupler",
    "baf2:pull_charm",
    "baf2:quantum_core",
    "baf2:raw_uranium",
    "baf2:raw_voltite",
    "baf2:recall_beacon",
    "baf2:relay_coil",
    "baf2:sky_pack",
    "baf2:spent_pellet",
    "baf2:star_alloy",
    "baf2:starbore_drill",
    "baf2:starframe",
    "baf2:steel_bar",
    "baf2:uranium_fuel_rod",
    "baf2:uranium_grit",
    "baf2:uranium_pellet",
    "baf2:vein_breaker",
    "baf2:voltite_cell",
    "baf2:voltite_dust",
    "baf2:voltplate_boots",
    "baf2:voltplate_chestplate",
    "baf2:voltplate_gauntlets",
    "baf2:voltplate_helmet",
    "baf2:voltplate_leggings",
    "baf2:wilds_key_iron",
    "baf2:wilds_key_star",
    "baf2:wilds_key_volt",
    "baf2:wrench",
];

#[derive(Clone, Copy, Debug)]
pub struct NefLineSpec {
    pub z_off: i32,
    pub belt_id: &'static str,
    pub loader_id: &'static str,
    pub input_item: &'static str,
    pub marker_deposit: &'static str,
    pub m1_id: &'static str,
    pub m2_id: &'static str,
}

/// All 4 live 25-block production lines (`dx = -13..=+11`) inside the Nef Industrielle.
pub const NEF_LINES: [NefLineSpec; 4] = [
    NefLineSpec {
        z_off: 37,
        belt_id: "baf2:express_belt",
        loader_id: "baf2:express_loader",
        input_item: "baf2:iron_grit",
        marker_deposit: "baf2:iron_deposit",
        m1_id: "baf2:smelter",
        m2_id: "baf2:press",
    },
    NefLineSpec {
        z_off: 43,
        belt_id: "baf2:fast_belt",
        loader_id: "baf2:fast_loader",
        input_item: "baf2:copper_grit",
        marker_deposit: "baf2:copper_deposit",
        m1_id: "baf2:smelter",
        m2_id: "baf2:wire_mill",
    },
    NefLineSpec {
        z_off: 49,
        belt_id: "baf2:conveyor_belt",
        loader_id: "baf2:belt_loader",
        input_item: "minecraft:stone",
        marker_deposit: "baf2:stone_deposit",
        m1_id: "baf2:crusher",
        m2_id: "baf2:smelter",
    },
    NefLineSpec {
        z_off: 55,
        belt_id: "baf2:express_belt",
        loader_id: "baf2:express_loader",
        input_item: "baf2:gold_grit",
        marker_deposit: "baf2:gold_deposit",
        m1_id: "baf2:smelter",
        m2_id: "baf2:press",
    },
];

const PEDESTAL_COLS: [i32; 10] = [-4, -7, -10, -13, -16, 4, 7, 10, 13, 16];
const LAB_POWER_CAP: f64 = 13.0 * 4_000.0; // 13 battery cells = 52 kW
const LAB_SOLAR_PER_PANEL: f64 = 12.5; // accelerated laboratory supply per half second

/// Ordered list of the 100 non-core BAF2 blocks placed on pedestals in the Galerie Showroom.
/// The 4 dedicated Core monument blocks (`homestead_core`, `core_plinth`, `core_pylon`, `core_spire`)
/// are displayed assembled in full Tier 15 Graine de lumière glory at [`QA_GRAINE_ORIGIN`].
pub fn galerie_pedestal_blocks() -> Vec<&'static str> {
    let mut ordered: Vec<&'static str> = Vec::with_capacity(100);
    for &id in FLAGSHIP_BLOCKS {
        if QA_SHOWROOM_BLOCKS.contains(&id) && !ordered.contains(&id) {
            ordered.push(id);
        }
    }
    for &id in QA_SHOWROOM_BLOCKS {
        if !horizon_baf2_proto::is_core_monument_block(id) && !ordered.contains(&id) {
            ordered.push(id);
        }
    }
    ordered
}

#[derive(Clone, Copy, Debug, Default)]
pub struct QaComplexStats {
    pub blocks_displayed: usize,
    pub items_stocked: usize,
    pub nef_lines: usize,
}

fn put(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state_str: &str) -> bool {
    let full = if state_str.contains(':') {
        state_str.to_owned()
    } else {
        format!("minecraft:{state_str}")
    };
    let Some(bs) = host.block_state_id(&full) else {
        log::warn!("baf2 admin_lab_qa: unknown block state '{full}' at {pos:?}");
        return false;
    };
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::KNOWN_SHAPE
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    level.set_block(host, pos, bs, flags).is_ok() && level.block_state(host, pos) == Some(bs)
}

fn fill(
    host: &mut dyn ServerHost,
    level: LevelRef,
    a: [i32; 3],
    b: [i32; 3],
    state_str: &str,
) {
    let full = if state_str.contains(':') {
        state_str.to_owned()
    } else {
        format!("minecraft:{state_str}")
    };
    let Some(bs) = host.block_state_id(&full) else {
        log::warn!("baf2 admin_lab_qa: unknown fill block state '{full}'");
        return;
    };
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::KNOWN_SHAPE
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    let (z0, z1) = (a[2].min(b[2]), a[2].max(b[2]));
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                let _ = level.set_block(host, [x, y, z], bs, flags);
            }
        }
    }
}

fn place_chest(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    let Some(bs) =
        host.block_state_id("minecraft:chest[facing=north,type=single,waterlogged=false]")
    else {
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

/// One transaction for the whole fixture. Only the twelve original single
/// chests participate. Never create a missing chest over somebody's build.
pub fn refill_qa_chests(host: &mut dyn ServerHost, level: LevelRef) -> Result<usize, [i32; 3]> {
    let [ox, oy, oz] = QA_ORIGIN;
    let mut plans = Vec::new();
    for (&dx, ids) in CATALOG_CHEST_DX.iter().zip(QA_SHOWROOM_ITEMS.chunks(23)) {
        plans.push((
            [ox + dx, oy + 1, oz + CATALOG_CHEST_DZ],
            ids.iter().map(|&id| (id, 1)).collect::<Vec<_>>(),
        ));
    }
    for line in NEF_LINES {
        plans.push((
            [ox - 13, oy + 1, oz + line.z_off],
            vec![(line.input_item, 64); 8],
        ));
        plans.push(([ox + 11, oy + 1, oz + line.z_off], Vec::new()));
    }
    for &(pos, _) in &plans {
        if level
            .block(host, pos)
            .is_none_or(|k| k.id(host) != "minecraft:chest")
            || level.block_property(host, pos, "type").as_deref() != Some("single")
            || level
                .capability(host, &ITEMS, pos, None)
                .is_none_or(|c| c.size(host) != 27)
        {
            return Err(pos);
        }
    }
    host.transaction(|host, tx| {
        for (pos, slots) in plans {
            let cap = level.capability(host, &ITEMS, pos, None).ok_or(pos)?;
            for i in 0..27 {
                let amount = cap.amount(host, i);
                if amount != 0 {
                    let res = cap.resource(host, i).ok_or(pos)?;
                    if cap.extract(host, tx, i, &res, amount) != amount {
                        return Err(pos);
                    }
                }
            }
            for &(id, n) in &slots {
                let stack = crate::make_stack(host, id, 1).ok_or(pos)?;
                let res = mod_api::ItemResource::of(&stack);
                if cap.insert_any(host, tx, &res, n) != n {
                    return Err(pos);
                }
            }
            for i in 0..27 {
                let got = cap.amount(host, i);
                let valid = match slots.get(i) {
                    None => got == 0,
                    Some(&(id, n)) => {
                        got == n
                            && cap
                                .resource(host, i)
                                .is_some_and(|r| r.item().id(host) == id)
                    }
                };
                if !valid {
                    return Err(pos);
                }
            }
        }
        Ok(QA_SHOWROOM_ITEMS.len())
    })
}

pub fn is_in_qa_zone(pos: [f64; 3]) -> bool {
    let min_x = f64::from(QA_MIN_X - 16);
    let max_x = f64::from(QA_MAX_X + 16);
    let min_z = f64::from(QA_MIN_Z - 16);
    let max_z = f64::from(QA_MAX_Z + 16);
    pos[0] >= min_x && pos[0] <= max_x && pos[2] >= min_z && pos[2] <= max_z
}

pub fn all_nef_lines_ready(host: &dyn ServerHost, level: LevelRef) -> bool {
    NEF_LINES.iter().all(|l| line_ready(host, level, l))
}

/// Discards every `minecraft:item_display` entity inside the Zone 4 QA Complex volume.
/// Must be called while `baf2_engine:admin_lab` is the active ticking level so Horizon
/// resolves and deletes any persisted zombie displays saved to disk before a restart/unload.
pub fn purge_qa_belt_displays(host: &mut dyn ServerHost, level: LevelRef) -> usize {
    let min = [
        f64::from(QA_MIN_X - 4),
        f64::from(QA_ORIGIN[1] - 2),
        f64::from(QA_MIN_Z - 4),
    ];
    let max = [
        f64::from(QA_MAX_X + 5),
        f64::from(QA_ORIGIN[1] + 18),
        f64::from(QA_MAX_Z + 5),
    ];
    let mut removed = 0usize;
    if let Some(ents) = level.entities_in(&*host, min, max) {
        for e in ents {
            if e.kind(&*host).is_some_and(|k| {
                matches!(k.id(&*host).as_str(), "minecraft:item_display" | "minecraft:block_display")
            }) {
                let _ = e.discard(host);
                removed += 1;
            }
        }
    }
    removed
}

fn line_ready(host: &dyn ServerHost, level: LevelRef, line: &NefLineSpec) -> bool {
    let [ox, oy, oz] = QA_ORIGIN;
    (-13..=11).all(|dx| {
        let p = [ox + dx, oy + 1, oz + line.z_off];
        let id = match dx {
            -13 | 11 => "minecraft:chest",
            -12 | -6 | 3 => line.loader_id,
            -7 => line.m1_id,
            2 => line.m2_id,
            _ => line.belt_id,
        };
        level.block(host, p).is_some_and(|k| k.id(host) == id)
            && (if recipes::is_belt_block(id) {
                level.block_property(host, p, "facing").as_deref() == Some("east")
            } else {
                host.block_entity(level, p).is_some()
            })
    })
}

// The caller holds all 24 chunk tickets. Prepare the 56,416 blocks in one
// native edit, without neighbour updates, item drops or per-block packets.
fn volume_runs() -> Vec<mod_api::BlockRun> {
    let mut runs = Vec::with_capacity(3 * 41 * 86);
    for x in QA_MIN_X..=QA_MAX_X {
        for z in QA_MIN_Z..=QA_MAX_Z {
            for (block, dy, height) in [(0, 1, 14), (1, -1, 1), (2, 0, 1)] {
                runs.push(mod_api::BlockRun {
                    x,
                    z,
                    y: QA_ORIGIN[1] + dy,
                    height,
                    surface: None,
                    block,
                    only: None,
                });
            }
        }
    }
    runs
}

fn prepare_volume(host: &mut dyn ServerHost) -> bool {
    let Some(palette) = [
        "minecraft:air",
        "minecraft:polished_deepslate",
        "minecraft:smooth_stone",
    ]
    .into_iter()
    .map(|s| host.block_state_id(s))
    .collect::<Option<Vec<_>>>() else {
        return false;
    };
    let edit = mod_api::BlockEdit {
        palette,
        filters: Vec::new(),
        runs: volume_runs(),
    };
    host.edit_blocks(DIM_ADMIN_LAB, &edit).is_ok()
}

/// Stamps the complete Zone 4 QA Complex (Galerie Showroom + 104 blocks + 4 chests / 92 items +
/// Tier 15 Graine de lumière showcase + Nef Industrielle + 4 live production lines + 58 solars +
/// 13 battery cells) onto already-loaded chunks of `baf2_engine:admin_lab`.
pub fn stamp_qa_complex(host: &mut dyn ServerHost, level: LevelRef) -> QaComplexStats {
    let [ox, oy, oz] = QA_ORIGIN;
    let pt = |dx: i32, dy: i32, dz: i32| [ox + dx, oy + dy, oz + dz];

    if !prepare_volume(host) {
        log::warn!("Admin Lab could not prepare the showroom floor");
        return QaComplexStats::default();
    }

    // =========================================================================
    // PART 1 — GALERIE SHOWROOM (`39 × 47`, `dx ∈ -19..=19`, `dz ∈ -23..=+23`)
    // =========================================================================
    for x in [-19, 19] {
        let sign = if x > 0 { 1 } else { -1 };
        fill(host, level, pt(x, 1, -23), pt(x, 1, 23), "polished_deepslate");
        fill(host, level, pt(x, 2, -23), pt(x, 2, 23), "glass_pane");
        fill(
            host,
            level,
            pt(x, 6, -23),
            pt(x, 6, 23),
            "stripped_spruce_log[axis=z]",
        );
        fill(
            host,
            level,
            pt(sign * 17, 6, -23),
            pt(sign * 17, 6, 23),
            "waxed_oxidized_cut_copper",
        );
        for z in [-22, -15, -7, 1, 9, 17, 22] {
            fill(host, level, pt(x, 1, z), pt(x, 6, z), "stripped_spruce_log");
            fill(
                host,
                level,
                pt(x.min(sign * 14), 6, z),
                pt(x.max(sign * 14), 6, z),
                "stripped_spruce_log[axis=x]",
            );
            put(host, level, pt(sign * 14, 5, z), "lantern[hanging=true]");
            put(host, level, pt(sign * 18, 1, z), "spruce_planks");
            put(
                host,
                level,
                pt(sign * 18, 2, z),
                "azalea_leaves[persistent=true]",
            );
        }
    }
    // Central lit copper aisle rails (`dx = ±2`)
    for x in [-2, 2] {
        fill(
            host,
            level,
            pt(x, 0, -23),
            pt(x, 0, 23),
            "waxed_oxidized_cut_copper",
        );
        for z in (-22..=22).step_by(4) {
            put(host, level, pt(x, 0, z), "baf2:workshop_light");
        }
    }
    // South wall (`dz = -23`) closed; North wall (`dz = +23`) has wide open portal (`dx ∈ -5..=+5`) to Nef!
    fill(host, level, pt(-19, 1, -23), pt(19, 1, -23), "polished_deepslate");
    fill(host, level, pt(-18, 2, -23), pt(18, 2, -23), "glass_pane");
    for x in (-18..=18).step_by(6) {
        put(host, level, pt(x, 2, -23), "lantern");
    }
    for (x0, x1) in [(-19, -6), (6, 19)] {
        fill(host, level, pt(x0, 1, 23), pt(x1, 1, 23), "polished_deepslate");
        fill(host, level, pt(x0, 2, 23), pt(x1, 2, 23), "glass_pane");
    }
    for x in [-18, -12, -6, 6, 12, 18] {
        put(host, level, pt(x, 2, 23), "lantern");
    }

    // 10 display bays (`dz = -16..=+20` step 4)
    for z in (-16..=20).step_by(4) {
        for x in [-16, 4] {
            fill(host, level, pt(x, 0, z), pt(x + 12, 0, z), "spruce_planks");
            fill(
                host,
                level,
                pt(x, 0, z + 1),
                pt(x + 12, 0, z + 1),
                "smooth_sandstone",
            );
            for j in 0..5 {
                put(host, level, pt(x + j * 3, 0, z), "polished_andesite");
            }
        }
    }

    // Place 100 non-core BAF2 blocks on pedestals (flagships up front at `dz = -16`)
    let pedestals = galerie_pedestal_blocks();
    let mut blocks_displayed = 0usize;
    for (i, &block_id) in pedestals.iter().enumerate() {
        let col_x = PEDESTAL_COLS[i % 10];
        let row_z = -16 + ((i as i32) / 10) * 4;
        if put(host, level, pt(col_x, 1, row_z), block_id) {
            blocks_displayed += 1;
        }
    }

    // Place Tier 15 Graine de lumière Showcase Monument on the central axis (`dz = +21`)
    // Displays all 4 dedicated Core monument blocks (`homestead_core`, `core_plinth`, `core_pylon`, `core_spire`)!
    let mut core_ok = true;
    for ([dx, dy, dz], state_str) in world_gen::core_monument_layout(MAX_CORE_TIER) {
        let p = [
            QA_GRAINE_ORIGIN[0] + dx,
            QA_GRAINE_ORIGIN[1] + dy,
            QA_GRAINE_ORIGIN[2] + dz,
        ];
        if !put(host, level, p, &state_str) {
            core_ok = false;
        }
    }
    if core_ok {
        blocks_displayed += 4;
    }

    // 4 Entry Catalog Chests (`dz = -19`)
    for &dx in &CATALOG_CHEST_DX {
        place_chest(host, level, pt(dx, 1, CATALOG_CHEST_DZ));
    }

    // =========================================================================
    // PART 2 — NEF INDUSTRIELLE (`41 × 38`, `dx ∈ -20..=+20`, `dz ∈ +23..=+62`)
    // =========================================================================
    let fer = "polished_deepslate";
    let metal = "baf2:workshop_pillar";
    let croix = "baf2:workshop_brace";
    let plancher = "baf2:workshop_floor";
    let chene = "stripped_spruce_log";
    let fonte = "polished_blackstone";
    let latte = "spruce_planks";
    let laiton = "waxed_cut_copper";
    let sauge = "waxed_weathered_cut_copper";
    let blanc = "smooth_sandstone";
    let vitre = "glass";
    let grille = "baf2:workshop_grate";
    let alerte = "baf2:workshop_stripes";
    let lumiere = "baf2:workshop_light";

    // Entry walkway joining Galerie (`dz = 23`) to Nef (`dz = 26..30`)
    fill(host, level, pt(-6, 0, 23), pt(6, 0, 27), plancher);
    fill(host, level, pt(-5, 0, 23), pt(5, 0, 30), blanc);

    for i in [-1, 1] {
        fill(host, level, pt(i * 6, 0, 23), pt(i * 6, 0, 31), laiton);
        fill(host, level, pt(i * 15, 0, 25), pt(i * 17, 0, 62), latte);
        fill(host, level, pt(i * 14, 0, 25), pt(i * 14, 0, 62), fer);
        fill(host, level, pt(i * 19, 1, 26), pt(i * 19, 2, 58), fer);
        fill(host, level, pt(i * 19, 3, 26), pt(i * 19, 7, 58), vitre);
        fill(host, level, pt(i * 19, 8, 26), pt(i * 19, 8, 58), latte);
        fill(host, level, pt(i * 19, 9, 26), pt(i * 19, 9, 58), sauge);
        fill(
            host,
            level,
            pt(i * 16, 8, 26),
            pt(i * 18, 8, 58),
            "waxed_weathered_cut_copper_slab",
        );
        fill(
            host,
            level,
            pt(i * 15, 9, 26),
            pt(i * 15, 9, 58),
            "waxed_cut_copper_slab",
        );
        fill(host, level, pt(i * 9, 10, 26), pt(i * 9, 10, 58), fer);

        for z in [26, 34, 40, 46, 52, 58] {
            fill(host, level, pt(i * 18, 1, z), pt(i * 18, 8, z), metal);
            fill(host, level, pt(i * 19, 1, z), pt(i * 19, 8, z), chene);
            for y in [1, 7] {
                put(host, level, pt(i * 18, y, z), laiton);
            }
            put(host, level, pt(i * 17, 7, z), croix);
            put(host, level, pt(i * 16, 8, z), fer);
            put(host, level, pt(i * 17, 6, z), lumiere);
            put(host, level, pt(i * 18, 2, z), fonte);
            fill(
                host,
                level,
                pt(i * 12, 9, z),
                pt(i * 10, 9, z),
                "stripped_spruce_log[axis=x]",
            );
            fill(
                host,
                level,
                pt(i * 14, 8, z),
                pt(i * 12, 8, z),
                "stripped_spruce_log[axis=x]",
            );
            for (tx, ty) in [
                (15, 8),
                (12, 9),
                (9, 9),
                (8, 10),
                (7, 10),
                (6, 10),
                (6, 11),
                (5, 11),
                (4, 11),
                (3, 11),
                (3, 12),
                (2, 12),
                (1, 12),
                (0, 12),
            ] {
                put(
                    host,
                    level,
                    pt(i * tx, ty, z),
                    if matches!(tx, 3 | 9 | 15) { laiton } else { fer },
                );
            }
            fill(host, level, pt(i * 12, 6, z), pt(i * 13, 6, z), fer);
            put(host, level, pt(i * 12, 7, z), metal);
            put(host, level, pt(i * 12, 8, z), sauge);
            put(host, level, pt(i * 13, 5, z), "baf2:glow_lamp");
            fill(host, level, pt(i * 5, 8, z), pt(i * 5, 10, z), "iron_chain");
            put(host, level, pt(i * 5, 7, z), "lantern[hanging=true]");
        }
        for z in [31, 37, 43, 49, 55] {
            fill(host, level, pt(i * 19, 3, z), pt(i * 19, 6, z), metal);
            put(host, level, pt(i * 18, 2, z), "baf2:workshop_vent");
        }
        for x in 10..15 {
            fill(
                host,
                level,
                pt(i * x, 10, 26),
                pt(i * x, 10, 58),
                if x == 10 || x == 14 {
                    sauge
                } else {
                    "light_gray_stained_glass"
                },
            );
        }
    }

    // Gables (`dz = 26, 58`) & glazed central ridge (`y = oy + 13`)
    for z in [26, 58] {
        for s in [-1, 1] {
            fill(host, level, pt(s * 7, 1, z), pt(s * 18, 2, z), fer);
            fill(host, level, pt(s * 7, 3, z), pt(s * 17, 7, z), vitre);
            for x in [7, 11, 15] {
                fill(host, level, pt(s * x, 1, z), pt(s * x, 8, z), chene);
                put(host, level, pt(s * x, 3, z), laiton);
            }
            fill(host, level, pt(s * 7, 8, z), pt(s * 17, 8, z), fer);
            put(
                host,
                level,
                pt(s * 7, 4, if z == 58 { z - 1 } else { z + 1 }),
                "baf2:glow_lamp",
            );
            fill(host, level, pt(s * 4, 10, z), pt(s * 7, 10, z), fer);
        }
        fill(host, level, pt(-7, 8, z), pt(7, 8, z), fer);
        put(host, level, pt(0, 8, z), "baf2:glow_lamp");
        put(host, level, pt(0, 9, z), laiton);
    }
    fill(host, level, pt(-2, 13, 26), pt(2, 13, 58), vitre);
    fill(host, level, pt(0, 13, 26), pt(0, 13, 58), sauge);

    // Floor markings, end lamps & mineral legend markers for each of the 4 lines
    for line in NEF_LINES {
        let z = line.z_off;
        fill(host, level, pt(-13, 0, z), pt(11, 0, z), plancher);
        fill(
            host,
            level,
            pt(-13, 0, z - 1),
            pt(11, 0, z - 1),
            "polished_andesite",
        );
        fill(
            host,
            level,
            pt(-13, 0, z + 1),
            pt(11, 0, z + 1),
            "polished_andesite",
        );
        fill(host, level, pt(-13, 0, z - 2), pt(11, 0, z - 2), blanc);
        fill(host, level, pt(-13, 0, z + 2), pt(11, 0, z + 2), blanc);
        fill(
            host,
            level,
            pt(-13, 0, z - 3),
            pt(11, 0, z - 3),
            "stone_bricks",
        );
        for x in [-13, -7, 2, 11] {
            put(host, level, pt(x, 0, z - 1), alerte);
            put(host, level, pt(x, 0, z + 1), grille);
        }
        for x in [-15, 13] {
            put(host, level, pt(x, 0, z), "baf2:glow_lamp");
            put(host, level, pt(x, 0, z - 1), sauge);
            put(host, level, pt(x, 0, z + 1), sauge);
        }
        for x in [-14, 12] {
            put(host, level, pt(x, 1, z), fer);
            put(host, level, pt(x, 2, z), sauge);
            put(host, level, pt(x, 3, z), "lantern");
        }
        for x in [-17, 16] {
            put(host, level, pt(x, 1, z), plancher);
            put(host, level, pt(x, 2, z), line.marker_deposit);
            put(host, level, pt(x, 3, z), "smooth_stone_slab");
        }
    }

    // Entry planters, lantern piers, battery plinth & overhead workshop luminaires
    for z in [27, 31, 33] {
        fill(host, level, pt(-12, 0, z), pt(12, 0, z), "stone_bricks");
    }
    for x in [-17, -9, 9, 17] {
        for z in [27, 32] {
            put(host, level, pt(x, 1, z), "spruce_planks");
            put(host, level, pt(x, 2, z), "azalea_leaves[persistent=true]");
            put(host, level, pt(x, 3, z), "flowering_azalea");
        }
    }
    for x in [-5, 5] {
        for z in [24, 26, 32] {
            put(host, level, pt(x, 1, z), fer);
            put(host, level, pt(x, 2, z), "lantern");
        }
    }
    for x in -13..13 {
        put(
            host,
            level,
            pt(x, 0, 29),
            if x % 2 == 0 { sauge } else { fer },
        );
    }
    for x in [-11, -3, 3, 11] {
        for z in [36, 42, 48, 54] {
            put(host, level, pt(x, 4, z + 2), lumiere);
            fill(
                host,
                level,
                pt(x, 5, z + 2),
                pt(x, 7, z + 2),
                "iron_chain",
            );
            fill(
                host,
                level,
                pt(x, 8, z + 1),
                pt(x, 8, z + 3),
                "waxed_weathered_cut_copper_slab",
            );
            fill(host, level, pt(x, 8, z + 4), pt(x, 10, z + 4), fer);
        }
    }
    for s in [-1, 1] {
        fill(host, level, pt(s * 3, 11, 26), pt(s * 3, 11, 58), laiton);
        fill(host, level, pt(s * 6, 11, 26), pt(s * 6, 11, 58), sauge);
        fill(
            host,
            level,
            pt(s * 7, 10, 26),
            pt(s * 8, 10, 58),
            "light_gray_stained_glass",
        );
        fill(
            host,
            level,
            pt(s * 4, 11, 26),
            pt(s * 5, 11, 58),
            "light_gray_stained_glass",
        );
        fill(host, level, pt(s * 15, 10, 26), pt(s * 15, 10, 58), fer);
        fill(
            host,
            level,
            pt(s * 16, 9, 26),
            pt(s * 18, 9, 58),
            "light_gray_stained_glass",
        );
        for z in [26, 34, 40, 46, 52, 58] {
            put(host, level, pt(s * 6, 10, z), fer);
            put(host, level, pt(s * 5, 11, z), fer);
            put(host, level, pt(s * 3, 11, z), fer);
            put(host, level, pt(s * 5, 7, z), "lantern[hanging=true]");
        }
    }

    // =========================================================================
    // PART 3 — 4 LIVE PRODUCTION LINES, 58 SOLAR PANELS & 13 BATTERY CELLS
    // =========================================================================
    for line in NEF_LINES {
        let z = line.z_off;
        for dx in -13..=11 {
            let p = pt(dx, 1, z);
            match dx {
                -13 | 11 => {
                    place_chest(host, level, p);
                }
                -12 | -6 | 3 => {
                    put(host, level, p, &format!("{}[facing=east]", line.loader_id));
                }
                -7 => {
                    put(
                        host,
                        level,
                        p,
                        &format!("{}[activity=idle,facing=north]", line.m1_id),
                    );
                    let _ = native_slots::ensure_machine_block_entity_ready(
                        host,
                        level,
                        p,
                        line.m1_id,
                    );
                }
                2 => {
                    put(
                        host,
                        level,
                        p,
                        &format!("{}[activity=idle,facing=north]", line.m2_id),
                    );
                    let _ = native_slots::ensure_machine_block_entity_ready(
                        host,
                        level,
                        p,
                        line.m2_id,
                    );
                }
                _ => {
                    put(
                        host,
                        level,
                        p,
                        &format!("{}[facing=east,turn=straight]", line.belt_id),
                    );
                }
            }
        }
        // Refresh `_run` connected belt shapes immediately so interior arrows hide cleanly!
        for dx in -11..=10 {
            if !matches!(dx, -7 | -6 | 2 | 3) {
                crate::sync_belt_shape(host, level, pt(dx, 1, z), None);
            }
        }
    }

    let mut power_ready = true;
    // 58 Solar Panels outside the glazed north gable (`dz = 59, 60`, `dx = -14..=+14`)
    for z in [59, 60] {
        for dx in -14..=14 {
            power_ready &= put(host, level, pt(dx, 1, z), "baf2:solar_panel");
        }
    }
    // 13 Battery Cells (`dz = 29`, `dx = -12..=+12 step 2`)
    for dx in (-12..=12).step_by(2) {
        power_ready &= put(
            host,
            level,
            pt(dx, 1, 29),
            "baf2:battery_cell[activity=high]",
        );
    }

    let items_stocked = refill_qa_chests(host, level).unwrap_or_else(|pos| {
        log::warn!("Incomplete QA chest fixture at {pos:?}");
        0
    });
    QaComplexStats {
        blocks_displayed,
        items_stocked,
        nef_lines: if power_ready && items_stocked == QA_SHOWROOM_ITEMS.len() {
            NEF_LINES.iter().filter(|l| line_ready(host, level, l)).count()
        } else {
            0
        },
    }
}

/// Strictly isolated on-demand live simulation for `baf2_engine:admin_lab` Zone 4 Nef Industrielle.
/// Never touches `FactoryRuntime`, survival islands, or player economy; cleared completely on unload.
pub struct AdminLabSim {
    pub belts: BeltNetwork,
    pub machine_anim: crate::machine_anim::MachineAnimController,
    loader_credit: HashMap<[i32; 3], f32>,
    progress_ticks: HashMap<[i32; 3], u32>,
    visuals: HashMap<[i32; 3], Activity>,
    power_stored: f64,
    tick_counter: u64,
}

impl Default for AdminLabSim {
    fn default() -> Self {
        Self {
            belts: BeltNetwork::default(),
            machine_anim: crate::machine_anim::MachineAnimController::default(),
            loader_credit: HashMap::new(),
            progress_ticks: HashMap::new(),
            visuals: HashMap::new(),
            power_stored: LAB_POWER_CAP,
            tick_counter: 0,
        }
    }
}

impl AdminLabSim {
    /// Discards all live belt display entities and resets simulation state (`0` RAM/CPU at rest).
    pub fn clear(&mut self, host: &mut dyn ServerHost) {
        let positions: Vec<[i32; 3]> = self.belts.lanes.keys().copied().collect();
        for pos in positions {
            let _ = self.belts.clear_tile(host, pos);
        }
        self.machine_anim.clear_all(host);
        self.loader_credit.clear();
        self.progress_ticks.clear();
        self.visuals.clear();
        self.power_stored = LAB_POWER_CAP;
        self.tick_counter = 0;
    }

    /// Clears tracked belt lanes AND purges every persisted/orphaned `minecraft:item_display`
    /// in Zone 4 while `baf2_engine:admin_lab` is the active level in place.
    pub fn clear_in_level(&mut self, host: &mut dyn ServerHost, level: LevelRef) -> usize {
        self.clear(host);
        purge_qa_belt_displays(host, level)
    }

    fn sync_visual(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        id: &str,
        facing: Option<&str>,
        activity: Activity,
    ) {
        if self.visuals.get(&pos) == Some(&activity) {
            return;
        }
        let val = match activity {
            Activity::Idle => "idle",
            Activity::Running => "running",
            Activity::NoPower => "power",
            Activity::NoInput => "input",
            Activity::OutputFull => "full_output",
            Activity::Low => "low",
            Activity::Mid => "mid",
            Activity::High => "high",
            Activity::Full => "full",
            _ => "idle",
        };
        let state_str = match facing {
            Some(f) => format!("{id}[activity={val},facing={f}]"),
            None => format!("{id}[activity={val}]"),
        };
        if let Some(bs) = host.block_state_id(&state_str)
            && level
                .set_block(
                    host,
                    pos,
                    bs,
                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
                )
                .is_ok()
        {
            self.visuals.insert(pos, activity);
        }
    }

    /// Advances the 4 Nef production lines by 1 server tick inside `DIM_ADMIN_LAB`.
    /// Called ONLY when `>= 1` player is in `DIM_ADMIN_LAB` and Lab simulation is active.
    pub fn tick(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        players: &[[f64; 3]],
        infinite_power: bool,
    ) {
        self.tick_counter = self.tick_counter.wrapping_add(1);
        let tick = self.tick_counter;
        let [ox, oy, oz] = QA_ORIGIN;

        // 1. Belts + Loaders at 20 Hz (every tick, matching `teleport_duration = 1`)
        {
            let mut tiles = BeltTiles::new();
            self.belts.step(
                host,
                level,
                &mut tiles,
                |_| true,
                |host: &mut dyn ServerHost, dst_pos: [i32; 3], dst_id: &str, _: &str, item_id: &str| {
                    if recipes::is_chest_block(dst_id) {
                        if crate::insert_into_chest(host, level, dst_pos, item_id, 1) > 0 {
                            BeltHandoff::Absorbed
                        } else {
                            BeltHandoff::Blocked
                        }
                    } else if native_slots::slot_layout(dst_id).is_some() {
                        let _ = native_slots::ensure_machine_block_entity_ready(
                            host, level, dst_pos, dst_id,
                        );
                        // Thermal machines in the Nef are coupled Lv2 (`electrified = true`).
                        if native_slots::try_insert_belt_item(
                            host,
                            level,
                            dst_pos,
                            dst_id,
                            item_id,
                            true,
                            None,
                            false,
                            MAX_CORE_TIER,
                        ) {
                            BeltHandoff::Absorbed
                        } else {
                            BeltHandoff::Blocked
                        }
                    } else {
                        BeltHandoff::Blocked
                    }
                },
            );

            // Step all 12 Nef loaders (`dx ∈ {-12, -6, +3}` across the 4 lines)
            for line in NEF_LINES {
                let z = oz + line.z_off;
                let per_step = recipes::loader_items_per_s(line.loader_id) / 20.0;
                for ldx in [-12, -6, 3] {
                    let gpos = [ox + ldx, oy + 1, z];
                    if level
                        .block(&*host, gpos)
                        .is_none_or(|k| k.id(&*host) != line.loader_id)
                        || level.block_property(host, gpos, "facing").as_deref() != Some("east")
                    {
                        continue;
                    }
                    let back = [gpos[0] - 1, gpos[1], gpos[2]];
                    let fwd = [gpos[0] + 1, gpos[1], gpos[2]];
                    let mut credit = self.loader_credit.get(&gpos).copied().unwrap_or(0.0);
                    credit = (credit + per_step).min(1.0 + per_step);
                    while credit >= 1.0 {
                        enum Src {
                            Chest(usize, mod_api::ItemResource),
                            Machine(String),
                        }
                        let mut cand: Option<(String, Src)> = None;
                        if let Some(bk) = level.block(&*host, back) {
                            let bid = bk.id(&*host);
                            if recipes::is_chest_block(&bid)
                                && let Some(cap) = level.capability(host, &ITEMS, back, None)
                            {
                                let sz = cap.size(host);
                                for idx in 0..sz {
                                    if cap.amount(host, idx) > 0
                                        && let Some(res) = cap.resource(host, idx)
                                        && crate::belts::can_transport(res.as_stack())
                                    {
                                        cand =
                                            Some((res.item().id(&*host), Src::Chest(idx, res)));
                                        break;
                                    }
                                }
                            } else if native_slots::slot_layout(&bid).is_some()
                                && let Some((oid, _)) =
                                    native_slots::peek_first_output(&*host, level, back, &bid)
                            {
                                cand = Some((oid, Src::Machine(bid)));
                            }
                        }
                        let Some((item_id, src)) = cand else {
                            break;
                        };
                        let fwd_is_belt = level
                            .block(&*host, fwd)
                            .is_some_and(|k| recipes::is_belt_block(&k.id(&*host)));
                        let moved = host.transaction(|host, tx| {
                            match src {
                                Src::Chest(idx, res) => {
                                    let cap = level.capability(host, &ITEMS, back, None).ok_or(())?;
                                    if cap.extract(host, tx, idx, &res, 1) != 1 {
                                        return Err(());
                                    }
                                }
                                Src::Machine(bid) => {
                                    if native_slots::try_pull_one_output(host, level, back, &bid).as_deref()
                                        != Some(item_id.as_str())
                                    {
                                        return Err(());
                                    }
                                }
                            }
                            let direct = !fwd_is_belt
                                && !self.belts.lanes.contains_key(&gpos)
                                && crate::insert_into_chest(host, level, fwd, &item_id, 1) > 0;
                            (direct || self.belts.try_insert_packed(host, gpos, &item_id, "east"))
                                .then_some(())
                                .ok_or(())
                        });
                        if moved.is_err() {
                            break;
                        }
                        credit -= 1.0;
                    }
                    self.loader_credit.insert(gpos, credit);
                }
            }

            self.belts
                .sync_displays_in_dim(host, level, DIM_ADMIN_LAB, players, tiles, |_| true);
        }

        // 2. Solar/Battery Power + 8 Nef Machines at 2 Hz (every 10 ticks)
        if tick.is_multiple_of(10) {
            let capacity = (-12..=12)
                .step_by(2)
                .filter(|dx| {
                    level
                        .block(host, [ox + dx, oy + 1, oz + 29])
                        .is_some_and(|k| k.id(host) == "baf2:battery_cell")
                })
                .count() as f64
                * 4_000.0;
            if infinite_power {
                self.power_stored = capacity;
            } else {
                let panels = [59, 60]
                    .into_iter()
                    .flat_map(|z| (-14..=14).map(move |x| (x, z)))
                    .filter(|&(x, z)| {
                        let p = [ox + x, oy + 1, oz + z];
                        level
                            .block(host, p)
                            .is_some_and(|k| k.id(host) == "baf2:solar_panel")
                            && level.can_see_sky(host, [p[0], p[1] + 1, p[2]]) == Some(true)
                    })
                    .count();
                self.power_stored = (self.power_stored + panels as f64 * LAB_SOLAR_PER_PANEL).min(capacity);
            }
            let bat_act = crate::machine_visuals::charge(self.power_stored, capacity);
            for dx in (-12..=12).step_by(2) {
                let p = [ox + dx, oy + 1, oz + 29];
                if level
                    .block(&*host, p)
                    .is_some_and(|k| k.id(&*host) == "baf2:battery_cell")
                {
                    self.sync_visual(host, level, p, "baf2:battery_cell", None, bat_act);
                }
            }

            for line in NEF_LINES {
                let z = oz + line.z_off;
                for (mdx, mid) in [(-7, line.m1_id), (2, line.m2_id)] {
                    let pos = [ox + mdx, oy + 1, z];
                    if level
                        .block(&*host, pos)
                        .is_none_or(|k| k.id(&*host) != mid)
                    {
                        continue;
                    }
                    let _ = native_slots::ensure_machine_block_entity_ready(host, level, pos, mid);
                    let Some((in_item, _)) = native_slots::first_input_item(&*host, level, pos, mid)
                    else {
                        self.progress_ticks.remove(&pos);
                        self.sync_visual(host, level, pos, mid, Some("north"), Activity::NoInput);
                        continue;
                    };
                    let Some((out_item, out_count, op_ticks, base_power)) =
                        recipes::processor_recipe(mid, &in_item, None, false, MAX_CORE_TIER)
                    else {
                        self.progress_ticks.remove(&pos);
                        self.sync_visual(host, level, pos, mid, Some("north"), Activity::NoInput);
                        continue;
                    };
                    if !native_slots::outputs_can_accept(
                        &*host, level, pos, mid, out_item, out_count,
                    ) {
                        self.sync_visual(host, level, pos, mid, Some("north"), Activity::OutputFull);
                        continue;
                    }
                    // Thermal machines (`smelter`, `crusher`) are coupled Lv2 (`advanced_coupler`):
                    // 2× processing speed, 20 W/op from the solar/battery bank, 0 coal needed.
                    let coupled = matches!(mid, "baf2:smelter" | "baf2:crusher");
                    let power_cost = f64::from(if coupled { 20 } else { base_power.max(16) });
                    let step_ticks = if coupled { 20u32 } else { 10u32 };
                    let step_power = power_cost * (f64::from(step_ticks) / f64::from(op_ticks.max(1)));
                    if !infinite_power && self.power_stored < step_power {
                        self.sync_visual(host, level, pos, mid, Some("north"), Activity::NoPower);
                        continue;
                    }
                    if !infinite_power {
                        self.power_stored = (self.power_stored - step_power).max(0.0);
                    }
                    let new_prog = {
                        let prog = self.progress_ticks.entry(pos).or_insert(0);
                        *prog += step_ticks;
                        *prog
                    };
                    if new_prog >= op_ticks {
                        if let Some(prog) = self.progress_ticks.get_mut(&pos) {
                            *prog -= op_ticks;
                        }
                        if native_slots::consume_from_inputs(host, level, pos, mid, &in_item, 1) {
                            let _ = native_slots::try_push_output(
                                host, level, pos, mid, out_item, out_count,
                            );
                        }
                        let next_act = match native_slots::first_input_item(&*host, level, pos, mid) {
                            None => {
                                self.progress_ticks.remove(&pos);
                                Activity::NoInput
                            }
                            Some((next_in, _)) => match recipes::processor_recipe(
                                mid,
                                &next_in,
                                None,
                                false,
                                MAX_CORE_TIER,
                            ) {
                                Some((next_out, next_cnt, _, _)) => {
                                    if native_slots::outputs_can_accept(
                                        &*host, level, pos, mid, next_out, next_cnt,
                                    ) {
                                        Activity::Running
                                    } else {
                                        self.progress_ticks.remove(&pos);
                                        Activity::OutputFull
                                    }
                                }
                                None => {
                                    self.progress_ticks.remove(&pos);
                                    Activity::NoInput
                                }
                            },
                        };
                        self.sync_visual(host, level, pos, mid, Some("north"), next_act);
                    } else {
                        self.sync_visual(host, level, pos, mid, Some("north"), Activity::Running);
                    }
                }
            }
        }

        // 3. 20 Hz synchronized 3D Nef machine animations (Press hydraulic die head, Wire Mill, Crusher)
        {
            let sub_tick = (tick % 10) as u32;
            let mut specs: Vec<([i32; 3], &'static str, Activity, f32, Option<String>, Option<String>)> =
                Vec::new();
            for line in NEF_LINES {
                let z = oz + line.z_off;
                for (mdx, mid) in [(-7, line.m1_id), (2, line.m2_id)] {
                    if !crate::machine_anim::is_animated_machine(mid) {
                        continue;
                    }
                    let pos = [ox + mdx, oy + 1, z];
                    let act = self.visuals.get(&pos).copied().unwrap_or(Activity::Idle);
                    if !matches!(act, Activity::Running | Activity::OutputFull) {
                        continue;
                    }
                    let coupled = matches!(mid, "baf2:smelter" | "baf2:crusher");
                    let step = if coupled { 20u32 } else { 10u32 };
                    let prog = self.progress_ticks.get(&pos).copied().unwrap_or(0);
                    let in_item = native_slots::first_input_item(&*host, level, pos, mid).map(|(i, _)| i);
                    let (out_item, op_ticks) = in_item
                        .as_deref()
                        .and_then(|inp| recipes::processor_recipe(mid, inp, None, false, MAX_CORE_TIER))
                        .map(|(out, _, ticks, _)| (Some(out.to_owned()), ticks))
                        .unwrap_or_else(|| {
                            let out = native_slots::peek_first_output(&*host, level, pos, mid).map(|(i, _)| i);
                            (out, 60)
                        });
                    let phase = crate::machine_anim::cycle_phase(prog, op_ticks, step, sub_tick);
                    specs.push((pos, mid, act, phase, in_item, out_item));
                }
            }
            let inputs: Vec<crate::machine_anim::MachineAnimInput<'_>> = specs
                .iter()
                .map(|(pos, mid, act, phase, in_it, out_it)| crate::machine_anim::MachineAnimInput {
                    pos: *pos,
                    block_id: mid,
                    block_facing: "north",
                    flow_facing: "east",
                    activity: *act,
                    phase: *phase,
                    input_item: in_it.as_deref(),
                    output_item: out_it.as_deref(),
                })
                .collect();
            self.machine_anim
                .sync_dim(host, level, DIM_ADMIN_LAB, players, &inputs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island_store::SlotCoord;
    use std::collections::HashSet;

    #[test]
    fn native_edit_only_prepares_the_ticketed_lab_volume_once() {
        let mut cells = std::collections::HashSet::new();
        for r in volume_runs() {
            assert!((QA_MIN_X..=QA_MAX_X).contains(&r.x));
            assert!((QA_MIN_Z..=QA_MAX_Z).contains(&r.z));
            for dy in 0..r.height {
                let y = r.y + dy as i32;
                assert!(cells.insert([r.x, y, r.z]));
                assert_eq!(
                    r.block,
                    match y - QA_ORIGIN[1] {
                        -1 => 1,
                        0 => 2,
                        1..=14 => 0,
                        _ => panic!("write beyond showroom"),
                    }
                );
            }
        }
        assert_eq!(cells.len(), 41 * 86 * 16);
    }

    #[test]
    fn qa_complex_covers_all_104_blocks_and_92_items_inside_one_slot() {
        let pedestals = galerie_pedestal_blocks();
        assert_eq!(pedestals.len(), 100, "10x10 Galerie bays hold 100 non-core blocks");
        let unique_blocks: HashSet<&str> = pedestals.iter().copied().collect();
        assert_eq!(unique_blocks.len(), 100);
        // The 4 Core monument blocks live in the assembled Tier 15 Graine de lumière at QA_GRAINE_ORIGIN
        let graine_blocks: HashSet<String> = world_gen::core_monument_layout(MAX_CORE_TIER)
            .into_iter()
            .map(|(_, s)| s.split('[').next().unwrap_or(&s).to_owned())
            .collect();
        for core_id in [
            "baf2:homestead_core",
            "baf2:core_plinth",
            "baf2:core_pylon",
            "baf2:core_spire",
        ] {
            assert!(!unique_blocks.contains(core_id));
            assert!(graine_blocks.contains(core_id));
        }
        assert_eq!(unique_blocks.len() + 4, QA_SHOWROOM_BLOCKS.len());
        assert_eq!(QA_SHOWROOM_BLOCKS.len(), 104);

        // Exact 92 non-block BAF2 items fit cleanly in 4 × 23 catalog chests
        assert_eq!(QA_SHOWROOM_ITEMS.len(), 92);
        let unique_items: HashSet<&str> = QA_SHOWROOM_ITEMS.iter().copied().collect();
        assert_eq!(unique_items.len(), 92);
        assert_eq!(CATALOG_CHEST_DX.len() * 23, QA_SHOWROOM_ITEMS.len());

        // Entire QA Complex (Galerie + Graine T15 + Nef Industrielle + Solars) sits strictly inside
        // ONE single 192x192 SlotCoord so `border_guard::same_slot_xz` never clips any Nef belt!
        let anchor_slot = SlotCoord::from_world_xz(QA_ORIGIN[0], QA_ORIGIN[2]);
        for x in [QA_MIN_X, QA_ORIGIN[0], QA_MAX_X] {
            for z in [QA_MIN_Z, 0, QA_GRAINE_ORIGIN[2], QA_MAX_Z] {
                assert_eq!(
                    SlotCoord::from_world_xz(x, z),
                    anchor_slot,
                    "QA Complex point ({x}, {z}) crossed SlotCoord boundary!"
                );
            }
        }
        // Verify all 4 Nef line recipes exist in production `recipes::processor_recipe`
        for line in NEF_LINES {
            let (mid_out, _, _, _) =
                recipes::processor_recipe(line.m1_id, line.input_item, None, false, MAX_CORE_TIER)
                    .expect("Nef stage 1 recipe must exist");
            let (_, _, _, _) =
                recipes::processor_recipe(line.m2_id, mid_out, None, false, MAX_CORE_TIER)
                    .expect("Nef stage 2 recipe must exist");
        }
    }
}
