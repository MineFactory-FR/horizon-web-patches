//! Machine menus, slot layouts, block categories, themes and WAILA metadata.

use serde::{Deserialize, Serialize};
use crate::*;

/// Native Horizon content menu IDs declared inside `baf2.hmod` v5.0.0.
/// Each slot-bearing machine block binds its exact native `BlockEntity` container menu!
pub const MENU_BURNER_5: &str = "baf2:m_burner_5";
pub const MENU_ELEC_4: &str = "baf2:m_elec_4";
pub const MENU_ASSEMBLER_7: &str = "baf2:m_assembler_7";
pub const MENU_MOB_7: &str = "baf2:m_mob_7";
pub const MENU_DRILL_3: &str = "baf2:m_drill_3";
pub const MENU_DRILL_BURNER_4: &str = "baf2:m_drill_burner_4";
pub const MENU_GEN_1: &str = "baf2:m_gen_1";
pub const MENU_PANEL: &str = "baf2:panel";

/// All 7 native Horizon BlockEntity container menu IDs registered for BAF2 machines.
pub const ALL_MACHINE_MENUS: &[&str] = &[
    MENU_BURNER_5,
    MENU_ELEC_4,
    MENU_ASSEMBLER_7,
    MENU_MOB_7,
    MENU_DRILL_3,
    MENU_DRILL_BURNER_4,
    MENU_GEN_1,
];

pub fn is_baf2_machine_menu(menu_id: &str) -> bool {
    ALL_MACHINE_MENUS.contains(&menu_id)
}

/// Native client UI mod id (used for pure `ModScreen` modals with zero inventory clutter).
pub const BAF2_UI_MOD_ID: &str = "baf2_ui";

/// Shared both-side native mod declaring `baf2_machines:machine` `BlockEntityType` + `ModContainer`
/// for all 21 slot-bearing BAF2 machines (compiled identically into server & WebGPU client).
pub const BAF2_MACHINES_MOD_ID: &str = "baf2_machines";
pub const BAF2_MACHINES_VERSION: &str = "5.1.0";

/// Native Horizon `ModContainer` specification for each of the 21 slot-bearing BAF2 machines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachineContainerSpec {
    pub block_id: &'static str,
    pub menu_id: &'static str,
    pub slots: usize,
    pub inputs: &'static [usize],
    pub outputs: &'static [usize],
}

/// All 21 slot-bearing BAF2 machine block IDs backed by `baf2_machines:machine`.
pub const ALL_SLOT_MACHINE_BLOCKS: &[&str] = &[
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
    "baf2:crop_harvester",
    "baf2:assembler",
    "baf2:mob_farm",
    "baf2:electric_drill",
    "baf2:deep_drill",
    "baf2:sky_tap",
    "baf2:burner_drill",
    "baf2:tree_cutter",
    "baf2:generator",
    "baf2:volt_engine",
    "baf2:coolant_mixer",
];

/// Exact 1:1 native container specs for all 21 slot-bearing machines (matches `baf2.hmod` `menu/*.json`).
pub const ALL_MACHINE_CONTAINER_SPECS: &[MachineContainerSpec] = &[
    // 3 Burner Processors (slot 0 = input, slot 1 = fuel, slots 2..5 = outputs)
    MachineContainerSpec { block_id: "baf2:smelter", menu_id: MENU_BURNER_5, slots: 5, inputs: &[0, 1], outputs: &[2, 3, 4] },
    MachineContainerSpec { block_id: "baf2:crusher", menu_id: MENU_BURNER_5, slots: 5, inputs: &[0, 1], outputs: &[2, 3, 4] },
    MachineContainerSpec { block_id: "baf2:alloy_kiln", menu_id: MENU_BURNER_5, slots: 5, inputs: &[0, 1], outputs: &[2, 3, 4] },
    // 8 Electric Processors / Farm / Synthesizer (slot 0 = input/plant/fertiliser, slots 1..4 = outputs)
    MachineContainerSpec { block_id: "baf2:wire_mill", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:press", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:shatter_mill", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:crystal_vat", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:recycler", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:centrifuge", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:synthesizer", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:crop_harvester", menu_id: MENU_ELEC_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    // Assembler (slots 0..4 = 4 inputs, slots 4..7 = 3 outputs)
    MachineContainerSpec { block_id: "baf2:assembler", menu_id: MENU_ASSEMBLER_7, slots: 7, inputs: &[0, 1, 2, 3], outputs: &[4, 5, 6] },
    // Mob Farm (slot 0 = cage, slots 1..7 = 6 drops)
    MachineContainerSpec { block_id: "baf2:mob_farm", menu_id: MENU_MOB_7, slots: 7, inputs: &[0], outputs: &[1, 2, 3, 4, 5, 6] },
    // 3 Electric Drills / Sky Tap (slots 0..3 = 3 outputs)
    MachineContainerSpec { block_id: "baf2:electric_drill", menu_id: MENU_DRILL_3, slots: 3, inputs: &[], outputs: &[0, 1, 2] },
    MachineContainerSpec { block_id: "baf2:deep_drill", menu_id: MENU_DRILL_3, slots: 3, inputs: &[], outputs: &[0, 1, 2] },
    MachineContainerSpec { block_id: "baf2:sky_tap", menu_id: MENU_DRILL_3, slots: 3, inputs: &[], outputs: &[0, 1, 2] },
    // 2 Burner Extractors (slot 0 = fuel, slots 1..4 = 3 outputs)
    MachineContainerSpec { block_id: "baf2:burner_drill", menu_id: MENU_DRILL_BURNER_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    MachineContainerSpec { block_id: "baf2:tree_cutter", menu_id: MENU_DRILL_BURNER_4, slots: 4, inputs: &[0], outputs: &[1, 2, 3] },
    // 3 Single-Input Fuel/Biomass Generators (slot 0 = input/fuel)
    MachineContainerSpec { block_id: "baf2:generator", menu_id: MENU_GEN_1, slots: 1, inputs: &[0], outputs: &[] },
    MachineContainerSpec { block_id: "baf2:volt_engine", menu_id: MENU_GEN_1, slots: 1, inputs: &[0], outputs: &[] },
    MachineContainerSpec { block_id: "baf2:coolant_mixer", menu_id: MENU_GEN_1, slots: 1, inputs: &[0], outputs: &[] },
];

/// The slot a machine burns its fuel from. With a Coupler fitted, it shows the lightning bolt.
pub fn fuel_slot_of(block_id: &str) -> Option<usize> {
    match block_id {
        "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln" => Some(1),
        "baf2:burner_drill" | "baf2:tree_cutter" => Some(0),
        _ => None,
    }
}

/// True when slot `slot` of a machine with a Coupler takes no `item_id`: its fuel slot is out of
/// use, and Coal it does not process has nothing to do among its ingredients either.
pub fn coupled_slot_refuses(block_id: &str, slot: usize, item_id: &str) -> bool {
    if block_id == "baf2:coolant_mixer" && slot == 0 {
        return !matches!(item_id, "baf2:biomass" | "minecraft:air" | "");
    }
    let is_coal = matches!(item_id, "minecraft:coal" | "minecraft:charcoal");
    fuel_slot_of(block_id).is_some_and(|fuel| {
        slot == fuel || (is_coal && crate::machine_rows_taking(block_id, item_id).next().is_none())
    })
}

/// Exact native container slot coordinates `(x, y, is_output)` for each of the 7 vertical
/// native Minecraft-style `176x196` (+ `152px` attached right drawer) machine menus.
/// Single Source of Truth shared by `BlockEntityPart::screen`, `MenuPart::menu_screen`, and `machines.rs` rendering.
pub fn slot_coords_for_menu(menu_id: &str) -> &'static [(f32, f32, bool)] {
    match menu_id {
        MENU_BURNER_5 => &[
            (46.0, 26.0, false),
            (46.0, 62.0, false),
            (102.0, 45.0, true),
            (120.0, 45.0, true),
            (138.0, 45.0, true),
        ],
        MENU_ELEC_4 => &[
            (46.0, 45.0, false),
            (102.0, 45.0, true),
            (120.0, 45.0, true),
            (138.0, 45.0, true),
        ],
        MENU_ASSEMBLER_7 => &[
            (32.0, 35.0, false),
            (50.0, 35.0, false),
            (32.0, 53.0, false),
            (50.0, 53.0, false),
            (102.0, 45.0, true),
            (120.0, 45.0, true),
            (138.0, 45.0, true),
        ],
        MENU_MOB_7 => &[
            (32.0, 45.0, false),
            (88.0, 35.0, true),
            (106.0, 35.0, true),
            (124.0, 35.0, true),
            (88.0, 53.0, true),
            (106.0, 53.0, true),
            (124.0, 53.0, true),
        ],
        MENU_DRILL_3 => &[
            (94.0, 45.0, true),
            (112.0, 45.0, true),
            (130.0, 45.0, true),
        ],
        MENU_DRILL_BURNER_4 => &[
            (46.0, 45.0, false),
            (102.0, 45.0, true),
            (120.0, 45.0, true),
            (138.0, 45.0, true),
        ],
        MENU_GEN_1 => &[(79.0, 45.0, false)],
        _ => &[],
    }
}

/// Pure `ModScreen` modal kinds opened cleanly without any Minecraft inventory grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModalKind {
    #[default]
    None,
    IslandPower,
    WaterNetwork,
    Reactor,
    Battery,
    Bench,
    WirelessTerminal,
    Quests,
    Islands,
    Condenser,
    HomesteadCore,
    Collider,
    StarForge,
    Silo,
    SortingGate,
    DropPad,
    Achievements,
    /// The in-game journal of player-facing patch notes (`patch_notes`).
    PatchNotes,
    /// Native social & moderation Player Profile modal opened by clicking a player name in chat
    /// or running `/profile <player>` (includes RBAC-gated Staff/Admin tab for Mod/Admin).
    PlayerProfile,
    /// Role-filtered in-game Staff & Admin Lab control panel (`ADR-0018`, strictly hidden from players).
    AdminPanel,
}

/// Core modded utility/factory tools a player never loses, even where a death costs what they
/// carry: Wrench, Recall/Homing Beacon, Ore Lens, Blueprints, Multitool. No world costs anything
/// today (`ADR-0015`, D-04: a death in the Wild drops nothing); the list is kept for the PvP world
/// with stakes (`docs/WORLDS.md`, D-05).
pub fn is_soulbound_modded_tool(item_id: &str) -> bool {
    matches!(
        item_id,
        "baf2:wrench"
            | "baf2:nova_wrench"
            | "baf2:recall_beacon"
            | "baf2:homing_beacon"
            | "baf2:ore_lens"
            | "baf2:nova_multitool"
            | "baf2:reactor_blueprint"
            | "baf2:pull_charm"
            | "baf2:sky_pack"
            | "baf2:starbore_drill"
            | "baf2:vein_breaker"
            | "baf2:iron_hammer"
    )
}

/// Functional block category driving the native Swiss Braun panel layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockCategory {
    #[default]
    Generic,
    Drill,
    Processor,
    Assembler,
    Generator,
    PowerStorage,
    ChargingPad,
    FarmMachine,
    Bench,
    CraftingTable,
    Core,
    StarForge,
    Silo,
    Belt,
    Splitter,
    SortingGate,
    Logistics,
    Fluid,
    ReactorCore,
    ReactorPart,
    DropPad,
    Deposit,
    Battery,
    Collider,
    Terminal,
    MobFarm,
    Trophy,
    Vanilla,
}

/// Per-machine left-pane theme colors for Minefactory UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachinePaneTheme {
    pub bg: u32,
    pub edge: u32,
    pub slot: u32,
}

/// Per-machine pane colors for Minefactory machines.
pub fn machine_pane_theme(block_id: &str) -> Option<MachinePaneTheme> {
    let (bg, edge, slot) = match block_id {
        "baf2:burner_drill" => (0xFF634427, 0xFF3A2716, 0xFF82603F),
        "baf2:electric_drill" => (0xFF34515C, 0xFF1B2F37, 0xFF4F7280),
        "baf2:crusher" => (0xFF4A4845, 0xFF2B2A28, 0xFF6C6A66),
        "baf2:smelter" => (0xFF73372C, 0xFF451A14, 0xFF935346),
        "baf2:alloy_kiln" => (0xFF4A465E, 0xFF2A2737, 0xFF6A6484),
        "baf2:generator" => (0xFF57491F, 0xFF33290B, 0xFF786532),
        "baf2:press" => (0xFF3A4F77, 0xFF212D45, 0xFF566E9B),
        "baf2:wire_mill" => (0xFF684424, 0xFF3E240F, 0xFF8B603B),
        "baf2:assembler" => (0xFF39543C, 0xFF1D3120, 0xFF527355),
        "baf2:tree_cutter" => (0xFF515A2C, 0xFF2C3413, 0xFF6D7840),
        "baf2:volt_engine" => (0xFF3B3067, 0xFF221A3D, 0xFF57488D),
        "baf2:deep_drill" => (0xFF35305B, 0xFF1E1A36, 0xFF504880),
        "baf2:shatter_mill" => (0xFF483F61, 0xFF29233A, 0xFF675A85),
        "baf2:sky_tap" => (0xFF24506A, 0xFF132D3D, 0xFF3D6F8C),
        "baf2:crystal_vat" => (0xFF543168, 0xFF311A3E, 0xFF764A8F),
        "baf2:recycler" => (0xFF3A5130, 0xFF202F1A, 0xFF547147),
        "baf2:crop_harvester" => (0xFF524A32, 0xFF2E2A1C, 0xFF726849),
        "baf2:condenser"
        | "baf2:water_pump"
        | "baf2:centrifuge"
        | "baf2:synthesizer"
        | "baf2:coolant_mixer"
        | "baf2:mob_farm" => (0xFF303A63, 0xFF1D2540, 0xFF465385),
        _ => return None,
    };
    Some(MachinePaneTheme { bg, edge, slot })
}

/// Per-bench color theme for Minefactory crafting benches.
pub fn bench_pane_theme(bench_id: &str) -> (u32, u32, &'static str) {
    match bench_id {
        "baf2:machine_bench" => (0xFF4F5E73, 0xFF2F3A4A, "Machine Bench"),
        "baf2:parts_bench" => (0xFF99552B, 0xFF582D18, "Parts Bench"),
        "baf2:tool_bench" => (0xFF60458B, 0xFF32244C, "Tool Bench"),
        "baf2:atomic_bench" => (0xFF303A63, 0xFF1D2540, "Atomic Bench"),
        _ => (0xFF303A63, 0xFF1D2540, "Hand Crafting"),
    }
}

/// Rated flow, before the fitted coupler. A pump needs water touching a face.
pub const CONDENSER_FLOW: u32 = 6;
pub const WATER_PUMP_FLOW: u32 = 24;
pub const WATER_MAKER_POWER: u32 = 30;

pub fn water_maker_rate(id: &str, touches_water: bool, level: u8) -> u32 {
    let base = match id {
        "baf2:condenser" => CONDENSER_FLOW,
        "baf2:water_pump" if touches_water => WATER_PUMP_FLOW,
        _ => return 0,
    };
    base * coupler_multiplier(level)
}

pub fn coupler_multiplier(level: u8) -> u32 {
    match level {
        1..=3 => 1 << level,
        _ => 1,
    }
}

/// Returns `true` for the central Homestead Core and its dedicated non-craftable monument blocks
/// (`core_plinth`, `core_pylon`, `core_spire`) that evolve together from Tier 1 to Atomic 5.
pub fn is_core_monument_block(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:homestead_core" | "baf2:core_plinth" | "baf2:core_pylon" | "baf2:core_spire"
    )
}

/// Natural-language WAILA description for every Minefactory block.
pub fn waila_description(block_id: &str) -> &'static str {
    match block_id {
        "baf2:spawner_block" | "baf2:reactor_core" => "Legacy block. No crafting recipe.",
        "baf2:voltite_block" => "Nine units of Voltite Dust.",
        "baf2:scaffolding" => "Build a raised walkway.",
        "baf2:iron_trophy"
        | "baf2:gold_trophy"
        | "baf2:diamond_trophy"
        | "baf2:moonstone_trophy"
        | "baf2:nova_trophy" => "Display this trophy on your island.",
        "baf2:voltite_ore" => "Mine with a Vein Breaker.",
        "baf2:dusk_moss_stone" => "Use an iron pickaxe or better.",
        "baf2:comet_heart"
        | "baf2:comet_ore"
        | "baf2:isotope_comet_block"
        | "baf2:isotope_comet_heart"
        | "baf2:uranium_ore" => "Mine with a Starbore Drill.",
        "baf2:voltite_deposit" => "Place a drill on top for Raw Voltite.",
        "baf2:uranium_deposit" => "Place a drill on top for Raw Uranium.",
        "baf2:gold_deposit" => "Place a drill on top for Raw Gold.",
        "baf2:copper_deposit" => "Place a drill on top for Raw Copper.",
        "baf2:iron_deposit" => "Place a drill on top for Raw Iron.",
        "baf2:stone_deposit" => "Place a drill on top for Cobblestone.",
        "baf2:coal_deposit" => "Place a drill on top for Coal.",
        "baf2:homestead_core" => "The heart of your island. Bring it what it needs to grow your island.",
        "baf2:core_plinth" => "Inlaid energy plinth of the Homestead Core. Right-click to open the Core.",
        "baf2:core_pylon" => "Containment pylon of the Homestead Core. Right-click to open the Core.",
        "baf2:core_spire" => "Energy spire of the Homestead Core. Right-click to open the Core.",
        "baf2:machine_bench" => "Crafts automated drills, belts, processors and endgame machines.",
        "baf2:parts_bench" => "Crafts mechanical and electronic components for advanced machines.",
        "baf2:tool_bench" => "Crafts factory tools, beacons, jetpacks, weapons and armor.",
        "baf2:atomic_bench" => "Crafts nuclear reactor parts, Battery Cells and atomic explosives.",
        "baf2:burner_drill" => "Mines the deposit beneath it. Burns Coal, Charcoal or Logs: 1 Coal digs 8 ores.",
        "baf2:electric_drill" => "Electric drill (2s/ore, 8 W/s). Mines the deposit beneath it.",
        "baf2:deep_drill" => "High-speed drill (1s/ore, 24 W/s). Mines the deposit beneath it.",
        "baf2:sky_tap" => "Pulls Raw Voltite, Gold and Diamonds from the sky (12s, 6 W/s). Works over the void only.",
        "baf2:crusher" => "Crushes raw ores into 2x Grit (+bonus). Accepts Power Couplers.",
        "baf2:shatter_mill" => "High-speed mill (1s, 24 W/s) yielding 3x Grit from raw ores.",
        "baf2:smelter" => "Smelts ores/grit into bars, sand into glass. Accepts Power Couplers.",
        "baf2:alloy_kiln" => "Refines 2 Iron Grit into Steel Bar. Accepts Power Couplers.",
        "baf2:press" => "Presses bars into Plates and 4 Coal into Graphite (3s, 8 W/s).",
        "baf2:wire_mill" => "Draws Copper Bar into 3 Copper Wire (3s, 8 W/s).",
        "baf2:assembler" => "Automatically crafts a taught component from 4 input slots (6s, 8 W/s).",
        "baf2:crystal_vat" => "Grows Diamonds (24 Coal) and Moonstone (12 Voltite Dust) (100 W/s).",
        "baf2:generator" => "Burns Coal or Charcoal to generate +20 W/s for your island grid.",
        "baf2:volt_engine" => "Burns Voltite Cells to generate +100 W/s for your island grid.",
        "baf2:solar_panel" => "Generates clean power (+4/s by day, +2/s at night). Click to open Island power.",
        "baf2:charge_vault" => "Stores +8,000 island electrical power. Click to open Island power.",
        "baf2:charging_pad" => "Recharges Sky Pack, Jetpack, Barrier and repairs worn factory gear using island power while you stand on it. Click to open Island power.",
        "baf2:battery_cell" => "Form a 2x2x2 to 12x12x12 cube for massive grid energy storage.",
        "baf2:condenser" => "Makes 6 water/s anywhere. Uses 30 W/s on demand, free on a formed reactor coolant line. Accepts couplers.",
        "baf2:water_pump" => "Pumps 24 water/s with water touching any face. Uses 30 W/s on demand, free on a formed reactor coolant line. Accepts couplers.",
        "baf2:fluid_pipe" => "Carries Water or Cryo Coolant between makers, tanks and users.",
        "baf2:fluid_tank" => "Stores up to 2,000 units of Water or Cryo Coolant on a pipe network.",
        "baf2:centrifuge" => "Enriches Uranium Grit -> Pellet and Spent Pellet -> Plutonium (50 W/s, 2 H2O/s).",
        "baf2:synthesizer" => "Grows the plant you pick, one per Biomass, with Power (20 W/s) and Water (2/s).",
        "baf2:coolant_mixer" => "Biomass + Water → liquid Cryo. Connect a tank or reactor. No cells.",
        "baf2:mob_farm" => "Generates drops from a Caged creature. Toggle Keep/Void per drop.",
        "baf2:collider" => "Fires 1-4 Lasers (3 blocks away) to forge 16 Star Alloy + 4 Glow Dust -> Nova Matter.",
        "baf2:laser" => "Aim at a Particle Collider (1-3 blocks) for up to 8,000 Focus/s (5k W/s).",
        "baf2:wireless_terminal" => "Search, take and store items across every Storage Silo on your island.",
        "baf2:storage_silo" => "Bulk single-item storage (4,096 capacity) with belt I/O.",
        "baf2:dense_silo" => "High-density bulk storage (131,072 capacity) with belt I/O.",
        "baf2:conveyor_belt" => "Moves 4 items/s along the arrow direction.",
        "baf2:fast_belt" => "High-speed Tier 4 conveyor belt (8 items/s).",
        "baf2:express_belt" => "Ultra-fast Atomic Tier 3 conveyor belt (12 items/s).",
        "baf2:belt_lift" => "Carries belt items upward by one block.",
        "baf2:belt_drop" => "Drops belt items downward cleanly onto lower tracks.",
        "baf2:belt_loader" => "Extracts items from behind onto the belt ahead (4 items/s).",
        "baf2:fast_loader" => "High-speed extractor (12 items/s).",
        "baf2:express_loader" => "Ultra-fast extractor (24 items/s into machines and Silos).",
        "baf2:belt_tunnel" => "Shielded underground/bridge conveyor pass-through.",
        "baf2:splitter" => "Splits incoming items evenly across exits. Wrench cycles mode.",
        "baf2:sorting_gate" => "Routes matching filtered items to the side exit.",
        "baf2:reactor_frame" => "Outer edge casing for a 4x4x4 to 12x12x12 Nuclear Reactor.",
        "baf2:reactor_glass" => "Reinforced transparent wall/cap for a Nuclear Reactor.",
        "baf2:reactor_port" => "Connects belts & pipes to a Reactor. Wrench cycles Fuel in / Waste out / Water or Cryo in / Power out.",
        "baf2:reactor_blueprint" => "Interactive Nuclear Reactor controller & build guide.",
        "baf2:fuel_rod" => "Fission Fuel Rod (600 W/s base, +50% per adjacent Rod or Graphite).",
        "baf2:uranium_block" => "Compact refined Uranium block (9 Uranium Ingots) for storage and high-tier recipes.",
        "baf2:graphite_block" => "Neutron moderator: boosts adjacent Fuel Rods (+50% each) & energy/pellet.",
        "baf2:coolant_channel" => "Absorbs 1,200 W/s of heat when adjacent to at least one Fuel Rod.",
        "baf2:reactor_slag" => "Melted nuclear core residue. Break to rebuild the reactor.",
        "baf2:drop_pad" => "Drops you into the Wild, at a new spot each time. In the Wild, a Return Relay takes you home.",
        "baf2:wilds_chest_1" | "baf2:wilds_chest_2" => "A chest of the Wild: right-click to open it and take what you want.",
        "baf2:wilds_chest_3" | "baf2:wilds_chest_4" | "baf2:wilds_chest_5" => "A locked chest of the Wild: its key is used up.",
        "baf2:wilds_tablet" => "A tablet of the Wild: right-click to read it.",
        "baf2:star_forge" | "baf2:forge_hopper" => "Endless Star Forge: deliver components to raise Forge Rank & Gear Power.",
        "baf2:tree_cutter" => "Cuts the tree behind it log by log, then the stump replants itself. 1 Coal cuts 8 logs.",
        "baf2:crop_harvester" => "Harvests the 3x3 wheat field behind it (8 W/s). Fertiliser doubles growth.",
        "baf2:recycler" => "Turns Machine Parts into random items, better ones at later tiers. Also takes Deposit Seeds.",
        "baf2:uranium_glass" => "Radiant glowing glass crafted from Uranium.",
        "baf2:glow_lamp" => "High-output industrial atomic lamp.",
        "baf2:workshop_floor" => "Riveted floor for workshop aisles.",
        "baf2:workshop_pillar" => "Vertical support with reinforced ends.",
        "baf2:workshop_brace" => "Cross braces for industrial walls.",
        "baf2:workshop_grate" => "Solid footing with a view of the line below.",
        "baf2:workshop_stripes" => "Marks a hazard or a crossing. No sensor.",
        "baf2:workshop_light" => "Lights the workshop without drawing island power.",
        "baf2:workshop_vent" => "Decorative vent. Does not cool reactors.",
        "baf2:workshop_glass" => "Observation glass. Use Reactor Glass for reactor walls.",
        _ => "",
    }
}

/// Single Source of Truth for public read-only interactive blocks on protected maps
/// (Hub public terminals/core/crafting bench; in the Wild the Drop Pad, the chests, the tablets
/// and the levers of its places).
pub fn is_public_ui_block_in_map(current_map: &str, block_id: &str) -> bool {
    match current_map {
        "hub" => {
            is_core_monument_block(block_id)
                || matches!(
                    block_id,
                    "baf2:drop_pad" | "baf2:wireless_terminal" | "minecraft:crafting_table"
                )
        }
        "wilds" => {
            block_id == "baf2:drop_pad"
                || wilds_chest_rank(block_id).is_some()
                || block_id == WILDS_TABLET_BLOCK
                || block_id == "minecraft:lever"
        }
        _ => false,
    }
}

/// Human-friendly Minefactory item/block name.
pub fn pretty_item_name(id: &str) -> String {
    match id {
        "minecraft:iron_ingot" => return "Iron Bar".into(),
        "minecraft:copper_ingot" => return "Copper Bar".into(),
        "minecraft:gold_ingot" => return "Gold Bar".into(),
        "minecraft:cobblestone" => return "Messy Stone".into(),
        "minecraft:oak_log" => return "Maple Log".into(),
        "minecraft:oak_planks" => return "Maple Wood Planks".into(),
        "minecraft:cooked_beef" => return "Steak".into(),
        "minecraft:cooked_chicken" => return "Cooked Venison".into(),
        "baf2:deposit_seed_coal" => return "Deposit Seed (Coal)".into(),
        "baf2:deposit_seed_iron" => return "Deposit Seed (Iron)".into(),
        "baf2:deposit_seed_copper" => return "Deposit Seed (Copper)".into(),
        "baf2:deposit_seed_gold" => return "Deposit Seed (Gold)".into(),
        "baf2:deposit_seed_voltite" => return "Deposit Seed (Voltite)".into(),
        "baf2:deposit_seed_uranium" => return "Deposit Seed (Uranium)".into(),
        "baf2:deposit_seed_stone" => return "Deposit Seed (Stone)".into(),
        _ => {}
    }
    let bare = id.split(':').nth(1).unwrap_or(id);
    bare.split('_')
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Functional category classification for every `baf2:*` block.
pub fn classify_block(block_id: &str) -> BlockCategory {
    match block_id {
        "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill" | "baf2:sky_tap" => {
            BlockCategory::Drill
        }
        "baf2:crusher"
        | "baf2:shatter_mill"
        | "baf2:smelter"
        | "baf2:alloy_kiln"
        | "baf2:wire_mill"
        | "baf2:press"
        | "baf2:recycler"
        | "baf2:crystal_vat"
        | "baf2:centrifuge"
        | "baf2:synthesizer"
        | "baf2:coolant_mixer" => BlockCategory::Processor,
        "baf2:collider" => BlockCategory::Collider,
        "baf2:assembler" => BlockCategory::Assembler,
        "baf2:generator" | "baf2:solar_panel" | "baf2:volt_engine" => BlockCategory::Generator,
        "baf2:charge_vault" => BlockCategory::PowerStorage,
        "baf2:battery_cell" => BlockCategory::Battery,
        "baf2:charging_pad" => BlockCategory::ChargingPad,
        "baf2:tree_cutter" | "baf2:crop_harvester" => BlockCategory::FarmMachine,
        "baf2:mob_farm" => BlockCategory::MobFarm,
        "baf2:wireless_terminal" => BlockCategory::Terminal,
        "baf2:machine_bench"
        | "baf2:parts_bench"
        | "baf2:tool_bench"
        | "baf2:atomic_bench" => BlockCategory::Bench,
        "minecraft:crafting_table" => BlockCategory::CraftingTable,
        "baf2:homestead_core"
        | "baf2:core_plinth"
        | "baf2:core_pylon"
        | "baf2:core_spire" => BlockCategory::Core,
        "baf2:star_forge" | "baf2:forge_hopper" => BlockCategory::StarForge,
        "baf2:storage_silo" | "baf2:dense_silo" => BlockCategory::Silo,
        "baf2:conveyor_belt" | "baf2:fast_belt" | "baf2:express_belt" => BlockCategory::Belt,
        "baf2:splitter" => BlockCategory::Splitter,
        "baf2:sorting_gate" => BlockCategory::SortingGate,
        "baf2:belt_lift"
        | "baf2:belt_drop"
        | "baf2:belt_loader"
        | "baf2:fast_loader"
        | "baf2:express_loader"
        | "baf2:belt_tunnel" => BlockCategory::Logistics,
        "baf2:water_pump" | "baf2:condenser" | "baf2:fluid_pipe" | "baf2:fluid_tank" => {
            BlockCategory::Fluid
        }
        "baf2:reactor_core" => BlockCategory::ReactorCore,
        "baf2:reactor_frame"
        | "baf2:reactor_glass"
        | "baf2:reactor_port"
        | "baf2:reactor_blueprint"
        | "baf2:graphite_block"
        | "baf2:fuel_rod"
        | "baf2:coolant_channel"
        | "baf2:uranium_block"
        | "baf2:reactor_slag" => BlockCategory::ReactorPart,
        "baf2:iron_trophy"
        | "baf2:gold_trophy"
        | "baf2:diamond_trophy"
        | "baf2:moonstone_trophy"
        | "baf2:nova_trophy" => BlockCategory::Trophy,
        "baf2:drop_pad" => BlockCategory::DropPad,
        id if id.ends_with("_deposit")
            || id.ends_with("_ore")
            || id == "baf2:dusk_moss_stone"
            || id == "baf2:isotope_comet_block"
            || id == "baf2:isotope_comet_heart"
            || id == "baf2:comet_heart" =>
        {
            BlockCategory::Deposit
        }
        id if id.starts_with("minecraft:") => BlockCategory::Vanilla,
        _ => BlockCategory::Generic,
    }
}

/// Whether clicking this block opens a native Minefactory UI (either a real native `BlockEntity` container
/// for the 21 slot-bearing machines, or a pure `ModScreen` modal for non-slot interfaces).
/// Machine/modal UI routing rules:
/// - `charge_vault`, `charging_pad`, `solar_panel` all open the unified `Island power` modal.
/// - ZERO UI on belts, splitters, loaders, tunnels, deposits, lasers, trophies, glass, lamps, interior reactor blocks.
pub fn block_has_ui(block_id: &str) -> bool {
    machine_menu_for_block(block_id).is_some() || modal_kind_for_block(block_id) != ModalKind::None
}

/// Exact native Horizon `BlockEntity` container menu ID for the 21 slot-bearing machines.
pub fn machine_menu_for_block(block_id: &str) -> Option<&'static str> {
    match block_id {
        "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln" => Some(MENU_BURNER_5),
        "baf2:wire_mill"
        | "baf2:press"
        | "baf2:shatter_mill"
        | "baf2:crystal_vat"
        | "baf2:recycler"
        | "baf2:centrifuge"
        | "baf2:synthesizer"
        | "baf2:crop_harvester" => Some(MENU_ELEC_4),
        "baf2:assembler" => Some(MENU_ASSEMBLER_7),
        "baf2:mob_farm" => Some(MENU_MOB_7),
        "baf2:electric_drill" | "baf2:deep_drill" | "baf2:sky_tap" => Some(MENU_DRILL_3),
        "baf2:burner_drill" | "baf2:tree_cutter" => Some(MENU_DRILL_BURNER_4),
        "baf2:generator" | "baf2:volt_engine" | "baf2:coolant_mixer" => Some(MENU_GEN_1),
        _ => None,
    }
}

/// Exact pure `ModScreen` modal opened when right-clicking a non-slot interactive block.
pub fn modal_kind_for_block(block_id: &str) -> ModalKind {
    match block_id {
        "baf2:charge_vault" | "baf2:charging_pad" | "baf2:solar_panel" => ModalKind::IslandPower,
        "baf2:fluid_pipe" | "baf2:fluid_tank" | "baf2:water_pump" => ModalKind::WaterNetwork,
        "baf2:condenser" => ModalKind::Condenser,
        "baf2:reactor_frame"
        | "baf2:reactor_glass"
        | "baf2:reactor_port"
        | "baf2:reactor_blueprint" => ModalKind::Reactor,
        "baf2:battery_cell" => ModalKind::Battery,
        "minecraft:crafting_table"
        | "baf2:machine_bench"
        | "baf2:parts_bench"
        | "baf2:tool_bench"
        | "baf2:atomic_bench" => ModalKind::Bench,
        "baf2:wireless_terminal" => ModalKind::WirelessTerminal,
        "baf2:homestead_core"
        | "baf2:core_plinth"
        | "baf2:core_pylon"
        | "baf2:core_spire" => ModalKind::HomesteadCore,
        "baf2:collider" => ModalKind::Collider,
        "baf2:star_forge" | "baf2:forge_hopper" => ModalKind::StarForge,
        "baf2:storage_silo" | "baf2:dense_silo" => ModalKind::Silo,
        "baf2:sorting_gate" => ModalKind::SortingGate,
        "baf2:drop_pad" => ModalKind::DropPad,
        _ => ModalKind::None,
    }
}


#[cfg(test)]
mod water_tests {
    use super::*;

    #[test]
    fn only_a_pump_needs_adjacent_water_and_couplers_scale_both() {
        for (level, scale) in [(0, 1), (1, 2), (2, 4), (3, 8), (255, 1)] {
            assert_eq!(water_maker_rate("baf2:condenser", false, level), 6 * scale);
            assert_eq!(water_maker_rate("baf2:water_pump", true, level), 24 * scale);
            assert_eq!(water_maker_rate("baf2:water_pump", false, level), 0);
            assert_eq!(water_maker_rate("baf2:fluid_tank", true, level), 0);
        }
        for (id, flow) in [("baf2:condenser", CONDENSER_FLOW), ("baf2:water_pump", WATER_PUMP_FLOW)] {
            assert!(waila_description(id).contains(&format!("{flow} water/s")));
            assert!(waila_description(id).contains(&format!("{WATER_MAKER_POWER} W/s")));
        }
    }

    #[test]
    fn port_rotation_matches_the_four_registered_modes() {
        for (mode, key) in ["input", "output", "coolant", "power"].into_iter().enumerate() {
            assert_eq!(crate::reactor_port_mode_key(mode as u8), key);
            assert_eq!(crate::reactor_port_mode_key(mode as u8 + 4), key);
        }
        assert!(waila_description("baf2:reactor_port").contains("Fuel in / Waste out / Water or Cryo in / Power out"));
    }
}
