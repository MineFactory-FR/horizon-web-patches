//! Minefactory — 15 Core Tiers, Charge Rate & Hold,
//! 22 Automated Machines, 3 Coupler Levels, 30 Assembler Recipes, Mob Farm Tiers,
//! Sky Tap Loot Tables, and Deposit/Ore Mappings (100% Forensic Ground Truth).

#[derive(Clone, Copy, Debug)]
pub struct CoreChargeItemSpec {
    pub item_id: &'static str,
    pub per_min: u32,
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct CoreTierSpec {
    pub tier: u32,
    pub code: &'static str,
    pub name: &'static str,
    pub max_machines: usize,
    pub max_belts: usize,
    pub max_storage: usize,
    pub requirements: &'static [(&'static str, u32)],
    pub charge_seconds: u32,
    pub charge_power_per_s: u32,
    pub charge_items: &'static [CoreChargeItemSpec],
    pub new_deposits: &'static [(&'static str, [i32; 2])],
    pub reward_items: &'static [(&'static str, u32)],
    pub gear_perk: &'static str,
}

/// ALL 15 Minefactory Homestead Core Tiers (T1-T5, Starwright S1-S5, Atomic A1-A5).
pub const CORE_TIERS: &[CoreTierSpec] = &[
    CoreTierSpec {
        tier: 1,
        code: "1",
        name: "Tier 1: Burner",
        max_machines: 16,
        max_belts: 64,
        max_storage: 64,
        requirements: &[],
        charge_seconds: 0,
        charge_power_per_s: 0,
        charge_items: &[],
        new_deposits: &[],
        reward_items: &[],
        gear_perk: "",
    },
    CoreTierSpec {
        tier: 2,
        code: "2",
        name: "Tier 2: Current",
        max_machines: 40,
        max_belts: 256,
        max_storage: 80,
        requirements: &[
            ("minecraft:iron_ingot", 40),
            ("minecraft:glass", 12),
            ("minecraft:copper_ingot", 10),
        ],
        charge_seconds: 0,
        charge_power_per_s: 0,
        charge_items: &[],
        new_deposits: &[("baf2:copper_deposit", [-14, 4])],
        reward_items: &[("baf2:deposit_seed_copper", 1)],
        gear_perk: "",
    },
    CoreTierSpec {
        tier: 3,
        code: "3",
        name: "Tier 3: Precision",
        max_machines: 80,
        max_belts: 384,
        max_storage: 96,
        requirements: &[
            ("baf2:motor", 8),
            ("baf2:copper_wire", 32),
            ("baf2:iron_plate", 32),
            ("minecraft:gold_ingot", 4),
            ("baf2:relay_coil", 2),
        ],
        charge_seconds: 0,
        charge_power_per_s: 0,
        charge_items: &[],
        new_deposits: &[
            ("baf2:gold_deposit", [16, -14]),
            ("baf2:coal_deposit", [-20, 10]),
        ],
        reward_items: &[
            ("baf2:deposit_seed_gold", 1),
            ("baf2:deposit_seed_coal", 1),
        ],
        gear_perk: "",
    },
    CoreTierSpec {
        tier: 4,
        code: "4",
        name: "Tier 4: Voltaic",
        max_machines: 140,
        max_belts: 512,
        max_storage: 140,
        requirements: &[
            ("baf2:logic_board", 12),
            ("baf2:steel_bar", 48),
            ("baf2:motor", 16),
            ("baf2:raw_voltite", 8),
            ("minecraft:diamond", 2),
        ],
        charge_seconds: 0,
        charge_power_per_s: 0,
        charge_items: &[],
        new_deposits: &[
            ("baf2:iron_deposit", [-22, -20]),
            ("baf2:voltite_deposit", [26, 12]),
        ],
        reward_items: &[("baf2:deposit_seed_voltite", 1)],
        gear_perk: "",
    },
    CoreTierSpec {
        tier: 5,
        code: "5",
        name: "Tier 5: Starwright",
        max_machines: 220,
        max_belts: 768,
        max_storage: 220,
        requirements: &[
            ("baf2:voltite_cell", 12),
            ("baf2:logic_board", 16),
            ("baf2:machine_hull", 8),
            ("baf2:steel_bar", 128),
            ("baf2:moonstone", 4),
            ("minecraft:diamond", 4),
        ],
        charge_seconds: 0,
        charge_power_per_s: 0,
        charge_items: &[],
        new_deposits: &[
            ("baf2:copper_deposit", [30, 22]),
            ("baf2:stone_deposit", [-36, 8]),
        ],
        reward_items: &[],
        gear_perk: "",
    },
    CoreTierSpec {
        tier: 6,
        code: "S1",
        name: "Stage 1: First Light",
        max_machines: 248,
        max_belts: 912,
        max_storage: 248,
        requirements: &[
            ("baf2:star_alloy", 8),
            ("baf2:machine_hull", 20),
            ("baf2:comet_core", 1),
        ],
        charge_seconds: 90,
        charge_power_per_s: 0,
        charge_items: &[CoreChargeItemSpec {
            item_id: "baf2:steel_bar",
            per_min: 60,
        }],
        new_deposits: &[],
        reward_items: &[],
        gear_perk: "Barrier holds 60",
    },
    CoreTierSpec {
        tier: 7,
        code: "S2",
        name: "Stage 2: Crystal",
        max_machines: 280,
        max_belts: 1072,
        max_storage: 280,
        requirements: &[
            ("baf2:star_alloy", 12),
            ("minecraft:diamond", 6),
            ("baf2:voltite_cell", 32),
            ("baf2:comet_core", 1),
        ],
        charge_seconds: 90,
        charge_power_per_s: 0,
        charge_items: &[
            CoreChargeItemSpec {
                item_id: "baf2:iron_plate",
                per_min: 60,
            },
            CoreChargeItemSpec {
                item_id: "baf2:copper_wire",
                per_min: 120,
            },
        ],
        new_deposits: &[("baf2:gold_deposit", [-8, 44])],
        reward_items: &[],
        gear_perk: "Arc Caster pierces 2 creatures",
    },
    CoreTierSpec {
        tier: 8,
        code: "S3",
        name: "Stage 3: Gilded",
        max_machines: 316,
        max_belts: 1248,
        max_storage: 316,
        requirements: &[
            ("baf2:star_alloy", 16),
            ("baf2:logic_board", 48),
            ("baf2:motor", 32),
            ("baf2:comet_core", 2),
        ],
        charge_seconds: 120,
        charge_power_per_s: 0,
        charge_items: &[CoreChargeItemSpec {
            item_id: "baf2:logic_board",
            per_min: 20,
        }],
        new_deposits: &[],
        reward_items: &[],
        gear_perk: "Arc Caster does 45 damage",
    },
    CoreTierSpec {
        tier: 9,
        code: "S4",
        name: "Stage 4: Charged",
        max_machines: 356,
        max_belts: 1440,
        max_storage: 356,
        requirements: &[
            ("baf2:star_alloy", 24),
            ("minecraft:diamond", 12),
            ("baf2:moonstone", 8),
            ("baf2:comet_core", 2),
        ],
        charge_seconds: 120,
        charge_power_per_s: 200,
        charge_items: &[CoreChargeItemSpec {
            item_id: "baf2:voltite_cell",
            per_min: 20,
        }],
        new_deposits: &[],
        reward_items: &[],
        gear_perk: "Barrier holds 80 & refills 2x faster",
    },
    CoreTierSpec {
        tier: 10,
        code: "S5",
        name: "Stage 5: Star Core",
        max_machines: 400,
        max_belts: 1648,
        max_storage: 400,
        requirements: &[
            ("baf2:star_alloy", 32),
            ("baf2:voltite_cell", 64),
            ("baf2:machine_hull", 20),
            ("baf2:comet_core", 3),
        ],
        charge_seconds: 120,
        charge_power_per_s: 300,
        charge_items: &[
            CoreChargeItemSpec {
                item_id: "baf2:star_alloy",
                per_min: 10,
            },
            CoreChargeItemSpec {
                item_id: "baf2:voltite_cell",
                per_min: 10,
            },
            CoreChargeItemSpec {
                item_id: "baf2:steel_bar",
                per_min: 60,
            },
        ],
        new_deposits: &[],
        reward_items: &[],
        gear_perk: "Arc Caster chains to a 2nd creature",
    },
    CoreTierSpec {
        tier: 11,
        code: "A1",
        name: "Atomic 1: Isotope",
        max_machines: 448,
        max_belts: 1872,
        max_storage: 448,
        requirements: &[
            ("baf2:uranium_grit", 256),
            ("baf2:star_alloy", 8),
            ("baf2:comet_core", 3),
            ("minecraft:glass", 16),
        ],
        charge_seconds: 180,
        charge_power_per_s: 200,
        charge_items: &[
            CoreChargeItemSpec {
                item_id: "baf2:uranium_grit",
                per_min: 24,
            },
            CoreChargeItemSpec {
                item_id: "baf2:star_alloy",
                per_min: 4,
            },
        ],
        new_deposits: &[
            ("baf2:uranium_deposit", [45, 44]),
            ("baf2:uranium_deposit", [-44, -45]),
        ],
        reward_items: &[],
        gear_perk: "Arc Caster does 50 damage",
    },
    CoreTierSpec {
        tier: 12,
        code: "A2",
        name: "Atomic 2: Fission",
        max_machines: 500,
        max_belts: 2112,
        max_storage: 500,
        requirements: &[
            ("baf2:uranium_pellet", 16),
            ("baf2:heat_exchanger", 8),
            ("baf2:star_alloy", 16),
            ("baf2:comet_core", 2),
        ],
        charge_seconds: 120,
        charge_power_per_s: 300,
        charge_items: &[CoreChargeItemSpec {
            item_id: "baf2:uranium_pellet",
            per_min: 6,
        }],
        new_deposits: &[("baf2:uranium_deposit", [0, 62])],
        reward_items: &[
            ("baf2:reactor_frame", 16),
            ("baf2:reactor_glass", 8),
            ("baf2:reactor_port", 3),
        ],
        gear_perk: "Barrier holds 90",
    },
    CoreTierSpec {
        tier: 13,
        code: "A3",
        name: "Atomic 3: Critical",
        max_machines: 556,
        max_belts: 2368,
        max_storage: 556,
        requirements: &[
            ("baf2:uranium_pellet", 24),
            ("baf2:spent_pellet", 8),
            ("baf2:star_alloy", 24),
            ("baf2:comet_core", 3),
        ],
        charge_seconds: 120,
        charge_power_per_s: 2000,
        charge_items: &[CoreChargeItemSpec {
            item_id: "baf2:uranium_pellet",
            per_min: 4,
        }],
        new_deposits: &[("baf2:uranium_deposit", [66, 0])],
        reward_items: &[],
        gear_perk: "Arc Caster does 55 damage",
    },
    CoreTierSpec {
        tier: 14,
        code: "A4",
        name: "Atomic 4: Collider",
        max_machines: 616,
        max_belts: 2640,
        max_storage: 616,
        requirements: &[
            ("baf2:plutonium_pellet", 2),
            ("baf2:battery_cell", 4),
            ("baf2:star_alloy", 16),
            ("baf2:glow_dust", 16),
            ("baf2:comet_core", 3),
        ],
        charge_seconds: 120,
        charge_power_per_s: 10000,
        charge_items: &[CoreChargeItemSpec {
            item_id: "baf2:glow_dust",
            per_min: 4,
        }],
        new_deposits: &[("baf2:uranium_deposit", [53, -53])],
        reward_items: &[],
        gear_perk: "Barrier holds 100",
    },
    CoreTierSpec {
        tier: 15,
        code: "A5",
        name: "Atomic 5: Nova Core",
        max_machines: 680,
        max_belts: 2928,
        max_storage: 680,
        requirements: &[
            ("baf2:nova_matter", 8),
            ("baf2:uranium_pellet", 32),
            ("baf2:plutonium_pellet", 6),
            ("baf2:comet_core", 3),
        ],
        charge_seconds: 120,
        charge_power_per_s: 10000,
        charge_items: &[
            CoreChargeItemSpec {
                item_id: "baf2:spent_pellet",
                per_min: 4,
            },
            CoreChargeItemSpec {
                item_id: "baf2:plutonium_pellet",
                per_min: 1,
            },
        ],
        new_deposits: &[],
        reward_items: &[("baf2:deposit_seed_uranium", 1)],
        gear_perk: "Barrier refills faster (20/s)",
    },
];

pub fn core_tier_spec(tier: u32) -> &'static CoreTierSpec {
    let idx = (tier.saturating_sub(1) as usize).min(CORE_TIERS.len() - 1);
    &CORE_TIERS[idx]
}

/// Returns `true` for personal equipment, tools, weapons, armor, and utility gadgets that every
/// online co-op member should receive individually on quest/tier rewards (`D-BETA-05`), as
/// opposed to shared factory materials, machines, trophies, or Nova Matter (1x per island!).
pub fn is_personal_gear_reward(item_id: &str) -> bool {
    item_id.ends_with("_pickaxe")
        || item_id.ends_with("_axe")
        || item_id.ends_with("_shovel")
        || item_id.ends_with("_sword")
        || item_id.ends_with("_blade")
        || item_id.ends_with("_hammer")
        || item_id.ends_with("_helmet")
        || item_id.ends_with("_chestplate")
        || item_id.ends_with("_leggings")
        || item_id.ends_with("_boots")
        || item_id.ends_with("_gauntlets")
        || matches!(
            item_id,
            "baf2:sky_pack"
                | "baf2:jetpack"
                | "baf2:nova_jetpack"
                | "baf2:arc_caster"
                | "baf2:pull_charm"
                | "baf2:ore_lens"
                | "baf2:homing_beacon"
                | "baf2:pocket_terminal"
                | "baf2:wrench"
                | "baf2:nova_wrench"
                | "baf2:vein_breaker"
                | "baf2:starbore_drill"
                | "baf2:nova_multitool"
                | "baf2:mob_cage"
        )
}

pub fn deposit_to_raw_ore(block_id: &str) -> Option<&'static str> {
    match block_id {
        "baf2:stone_deposit" => Some("minecraft:cobblestone"),
        "baf2:coal_deposit" => Some("minecraft:coal"),
        "baf2:iron_deposit" => Some("minecraft:raw_iron"),
        "baf2:copper_deposit" => Some("minecraft:raw_copper"),
        "baf2:gold_deposit" => Some("minecraft:raw_gold"),
        "baf2:voltite_deposit" => Some("baf2:raw_voltite"),
        "baf2:uranium_deposit" => Some("baf2:raw_uranium"),
        _ => None,
    }
}

pub fn deposit_to_seed(block_id: &str) -> Option<&'static str> {
    match block_id {
        "baf2:stone_deposit" => Some("baf2:deposit_seed_stone"),
        "baf2:coal_deposit" => Some("baf2:deposit_seed_coal"),
        "baf2:iron_deposit" => Some("baf2:deposit_seed_iron"),
        "baf2:copper_deposit" => Some("baf2:deposit_seed_copper"),
        "baf2:gold_deposit" => Some("baf2:deposit_seed_gold"),
        "baf2:voltite_deposit" => Some("baf2:deposit_seed_voltite"),
        "baf2:uranium_deposit" => Some("baf2:deposit_seed_uranium"),
        _ => None,
    }
}

pub fn seed_to_deposit(item_id: &str) -> Option<&'static str> {
    match item_id {
        "baf2:deposit_seed_stone" => Some("baf2:stone_deposit"),
        "baf2:deposit_seed_coal" => Some("baf2:coal_deposit"),
        "baf2:deposit_seed_iron" => Some("baf2:iron_deposit"),
        "baf2:deposit_seed_copper" => Some("baf2:copper_deposit"),
        "baf2:deposit_seed_gold" => Some("baf2:gold_deposit"),
        "baf2:deposit_seed_voltite" => Some("baf2:voltite_deposit"),
        "baf2:deposit_seed_uranium" => Some("baf2:uranium_deposit"),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn ore_block_to_seed(block_id: &str) -> Option<&'static str> {
    match block_id {
        "minecraft:coal_ore" | "minecraft:deepslate_coal_ore" => Some("baf2:deposit_seed_coal"),
        "minecraft:iron_ore" | "minecraft:deepslate_iron_ore" => Some("baf2:deposit_seed_iron"),
        "minecraft:copper_ore" | "minecraft:deepslate_copper_ore" => {
            Some("baf2:deposit_seed_copper")
        }
        "minecraft:gold_ore" | "minecraft:deepslate_gold_ore" => Some("baf2:deposit_seed_gold"),
        "baf2:voltite_ore" => Some("baf2:deposit_seed_voltite"),
        "baf2:uranium_ore" => Some("baf2:deposit_seed_uranium"),
        _ => None,
    }
}

pub fn is_deposit_block(block_id: &str) -> bool {
    deposit_to_raw_ore(block_id).is_some()
}

pub fn is_belt_block(block_id: &str) -> bool {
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

/// Storage of the base game a machine, a belt or a loader puts items into and takes them from.
pub fn is_chest_block(block_id: &str) -> bool {
    matches!(
        block_id,
        "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:barrel"
    )
}

/// Storage that takes items as fast as they come, where a belt takes them one behind the other.
pub fn is_storage_block(block_id: &str) -> bool {
    is_chest_block(block_id) || matches!(block_id, "baf2:storage_silo" | "baf2:dense_silo")
}

pub fn is_loader_block(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:belt_loader" | "baf2:fast_loader" | "baf2:express_loader"
    )
}

#[allow(dead_code)]
pub fn is_directional_baf2_block(block_id: &str) -> bool {
    is_belt_block(block_id)
        || matches!(
            block_id,
            "baf2:burner_drill"
                | "baf2:electric_drill"
                | "baf2:deep_drill"
                | "baf2:sky_tap"
                | "baf2:crusher"
                | "baf2:shatter_mill"
                | "baf2:smelter"
                | "baf2:alloy_kiln"
                | "baf2:press"
                | "baf2:wire_mill"
                | "baf2:assembler"
                | "baf2:crystal_vat"
                | "baf2:centrifuge"
                | "baf2:synthesizer"
                | "baf2:mob_farm"
                | "baf2:recycler"
                | "baf2:tree_cutter"
                | "baf2:crop_harvester"
                | "baf2:condenser"
                | "baf2:coolant_mixer"
                | "baf2:forge_hopper"
                | "baf2:collider"
                | "baf2:laser"
                | "baf2:wireless_terminal"
                | "baf2:water_pump"
                | "baf2:reactor_port"
                | "baf2:reactor_blueprint"
                | "baf2:generator"
                | "baf2:volt_engine"
        )
}

/// Machines a `Power Coupler` / `Advanced Coupler` / `Nova Coupler` fits. A Burner Drill gives way
/// to the Electric Drill instead, and a Tree Cutter always burns fuel.
pub fn is_electrifiable_machine(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:crusher"
            | "baf2:smelter"
            | "baf2:alloy_kiln"
            | "baf2:condenser"
            | "baf2:coolant_mixer"
            | "baf2:water_pump"
    )
}

/// Coupler level specs: returns `(level, speed_divisor, power_per_s)`.
pub fn coupler_spec_for_item(item_id: &str) -> Option<(u8, u32, f64)> {
    match item_id {
        "baf2:power_coupler" => Some((1, 2, 8.0)),
        "baf2:advanced_coupler" => Some((2, 4, 32.0)),
        "baf2:nova_coupler" => Some((3, 8, 128.0)),
        _ => None,
    }
}

pub fn coupler_item_for_level(level: u8) -> Option<&'static str> {
    match level {
        1 => Some("baf2:power_coupler"),
        2 => Some("baf2:advanced_coupler"),
        3 => Some("baf2:nova_coupler"),
        _ => None,
    }
}

pub fn coupler_divisor_and_power(level: u8) -> (u32, f64) {
    let power = match level {
        1 => 8.0,
        2 => 32.0,
        3 => 128.0,
        _ => 0.0,
    };
    (horizon_baf2_proto::coupler_multiplier(level), power)
}

/// Any vanilla log, whatever its wood.
pub fn is_log_item(item_id: &str) -> bool {
    item_id.starts_with("minecraft:") && item_id.ends_with("_log")
}

/// Any vanilla planks, whatever their wood.
pub fn is_planks_item(item_id: &str) -> bool {
    item_id.starts_with("minecraft:") && item_id.ends_with("_planks")
}

/// Generator and Volt Engine fuel: `(burn_ticks, power_per_s)`. One Coal burns 32 s in a Generator
/// (640 power), one Voltite Cell 120 s in a Volt Engine (12,000 power). Each burns nothing else.
///
/// The wiki importer reads the quoted ids of these arms.
pub fn fuel_ticks_for_item(item_id: &str) -> Option<(u32, f64)> {
    match item_id {
        "minecraft:coal" | "minecraft:charcoal" => Some((640, 20.0)),
        "baf2:voltite_cell" => Some((2400, 100.0)),
        _ => None,
    }
}

/// Ticks one Tree Cutter cut takes on fuel (4 s); each cut removes one log.
pub const TREE_CUT_TICKS: u32 = 80;

/// Ticks and power of one pass of a Crop Harvester (2 s, 8 power a second).
pub const CROP_HARVEST_TICKS: u32 = 40;
pub const CROP_HARVEST_POWER_PER_OP: u32 = 16;

/// Ticks one Raw Uranium takes under any drill (15 a minute).
pub const URANIUM_DRILL_TICKS: u32 = 80;

/// Ticks per ore and power per ore of a drill. A Burner Drill burns fuel instead.
pub fn drill_spec(block_id: &str) -> (u32, u32) {
    match block_id {
        "baf2:deep_drill" => (20, 24),
        "baf2:electric_drill" => (40, 16),
        _ => (80, 0),
    }
}

/// Items a Belt Loader moves a second: what a Conveyor Belt carries, then what an Express Belt
/// does. An Express Loader is twice as fast again, straight into a machine or a Silo.
pub fn loader_items_per_s(block_id: &str) -> f32 {
    match block_id {
        "baf2:express_loader" => 24.0,
        "baf2:fast_loader" => 12.0,
        _ => 4.0,
    }
}

/// Fuel items a burner machine keeps for itself. A drill on a Coal Deposit and a Tree Cutter set
/// aside this many of what they make, and a burner passes anything above it to the machine in front.
pub const FUEL_KEEP: u32 = 4;

/// Burn ticks of one fuel item in a burner machine (Burner Drill, Tree Cutter, Smelter, Crusher).
/// A burner spends 20 a second, and only while it works, so one Coal or Charcoal (640) pays for
/// 8 ores drilled, crushed or alloyed, 8 logs cut, or 16 items smelted. A log is a quarter of
/// that and planks a quarter of a log: crafting never makes fuel. Sticks are not fuel.
///
/// The wiki importer reads the quoted ids of these arms, so the woods the game grows are named
/// before the arm that takes any other wood.
pub fn burner_fuel_ticks(item_id: &str) -> Option<u32> {
    match item_id {
        "minecraft:coal" | "minecraft:charcoal" => Some(640),
        "minecraft:oak_log" | "minecraft:birch_log" | "minecraft:spruce_log" => Some(160),
        id if is_log_item(id) => Some(160),
        "minecraft:oak_planks" | "minecraft:birch_planks" | "minecraft:spruce_planks" => Some(40),
        id if is_planks_item(id) => Some(40),
        _ => None,
    }
}

/// Burn ticks of `item_id` in the machine `block_id`, or None when that machine does not burn it.
/// The Generator and the Alloy Kiln take Coal and Charcoal only, the Volt Engine Voltite Cells only.
pub fn machine_fuel_ticks(block_id: &str, item_id: &str) -> Option<u32> {
    let is_coal = matches!(item_id, "minecraft:coal" | "minecraft:charcoal");
    let generator_ticks = || fuel_ticks_for_item(item_id).map(|(ticks, _)| ticks);
    match block_id {
        "baf2:volt_engine" => (item_id == "baf2:voltite_cell").then(generator_ticks).flatten(),
        "baf2:generator" => is_coal.then(generator_ticks).flatten(),
        "baf2:alloy_kiln" => is_coal.then(|| burner_fuel_ticks(item_id)).flatten(),
        _ => burner_fuel_ticks(item_id),
    }
}

/// Maps a native Caged Mob or Spawner Block item in Mob Farm slot 0 to its exact mob name.
pub fn mob_name_for_cage_item(item_id: &str) -> Option<&'static str> {
    match item_id {
        "baf2:caged_cow" => Some("Cow"),
        "baf2:caged_pig" => Some("Pig"),
        "baf2:caged_sheep" => Some("Sheep"),
        "baf2:caged_draugr_zombie" => Some("Draugr Zombie"),
        "baf2:caged_draugr_skeleton" => Some("Draugr Skeleton"),
        "baf2:caged_cave_golem" => Some("Cave Golem"),
        "baf2:caged_magma_golem" => Some("Magma Golem"),
        "baf2:spawner_block" => Some("Draugr Zombie"),
        _ => None,
    }
}

/// Exact input stack consumption per operation (`2` Iron Grit for Alloy Kiln, `4` Coal for Press, etc.).
pub fn processor_input_cost(machine_id: &str, input_item: &str) -> u32 {
    match (machine_id, input_item) {
        ("baf2:alloy_kiln", "baf2:iron_grit") => 2,
        ("baf2:smelter", "minecraft:oak_log" | "minecraft:birch_log" | "minecraft:spruce_log") => 4,
        ("baf2:smelter", id) if is_log_item(id) => 4,
        ("baf2:smelter", "minecraft:wheat") => 2,
        ("baf2:press", "minecraft:coal") => 4,
        ("baf2:crystal_vat", "minecraft:coal") => 24,
        ("baf2:crystal_vat", "baf2:voltite_dust") => 12,
        ("baf2:centrifuge", "baf2:uranium_grit") => 12,
        ("baf2:centrifuge", "baf2:spent_pellet" | "baf2:nuclear_waste") => 4,
        _ => 1,
    }
}

/// Secondary bonus drop chance (`0..=100` percent) on Crusher / Shatter Mill.
pub fn processor_bonus_drop(machine_id: &str, input_item: &str) -> Option<(&'static str, u32)> {
    if !matches!(machine_id, "baf2:crusher" | "baf2:shatter_mill") {
        return None;
    }
    match input_item {
        "minecraft:raw_iron" => Some(("baf2:gold_grit", 5)),
        "minecraft:raw_copper" => Some(("baf2:iron_grit", 10)),
        _ => None,
    }
}

/// Recycler `Deposit Seed` output.
pub fn recycler_seed_output(item_id: &str) -> Option<(&'static str, u32)> {
    match item_id {
        "baf2:deposit_seed_coal" => Some(("minecraft:coal", 8)),
        "baf2:deposit_seed_iron" => Some(("minecraft:raw_iron", 8)),
        "baf2:deposit_seed_copper" => Some(("minecraft:raw_copper", 8)),
        "baf2:deposit_seed_gold" => Some(("minecraft:raw_gold", 6)),
        "baf2:deposit_seed_voltite" => Some(("baf2:raw_voltite", 4)),
        "baf2:deposit_seed_uranium" => Some(("baf2:raw_uranium", 4)),
        "baf2:deposit_seed_stone" => Some(("minecraft:cobblestone", 8)),
        _ => None,
    }
}

/// One line of the Recycler's Machine Parts table: `(item, count, weight, from_tier, until_tier,
/// later)`. The line is in the draw from Core tier `from_tier` up to and including `until_tier`
/// (0 = for good), and from `later.0` on it weighs `later.1` instead.
type RecyclerRow = (&'static str, u32, u32, u32, u32, Option<(u32, u32)>);

/// What 1 Machine Parts can turn into. Early lines fade out as the Core climbs, so late Machine
/// Parts give Voltite, Moonstone and Comet Shards rather than Iron.
pub const RECYCLER_MACHINE_PARTS: &[RecyclerRow] = &[
    ("baf2:relay_coil", 1, 25, 1, 2, None),
    ("minecraft:iron_ingot", 4, 12, 1, 0, Some((3, 2))),
    ("minecraft:copper_ingot", 4, 14, 1, 0, Some((3, 2))),
    ("baf2:copper_wire", 6, 12, 2, 0, Some((3, 2))),
    ("baf2:iron_plate", 3, 12, 2, 0, Some((3, 2))),
    ("minecraft:gold_ingot", 2, 10, 2, 0, Some((3, 2))),
    ("baf2:motor", 1, 8, 2, 0, Some((3, 2))),
    ("baf2:deposit_seed_copper", 1, 4, 2, 0, Some((3, 6))),
    ("baf2:steel_bar", 2, 2, 3, 0, None),
    ("baf2:logic_board", 1, 6, 3, 0, None),
    ("baf2:raw_voltite", 2, 10, 3, 0, Some((4, 3))),
    ("baf2:machine_hull", 1, 4, 3, 0, None),
    ("minecraft:diamond", 1, 6, 3, 0, None),
    ("baf2:deposit_seed_gold", 1, 6, 3, 0, None),
    ("baf2:deposit_seed_voltite", 1, 6, 4, 0, None),
    ("baf2:voltite_cell", 1, 4, 4, 0, None),
    ("baf2:dusk_moss", 1, 6, 4, 0, None),
    ("baf2:moonstone", 1, 12, 4, 0, Some((5, 6))),
    ("baf2:comet_shard", 2, 12, 5, 0, None),
];

/// Weight of a Machine Parts line at Core tier `tier`, 0 when it is not in the draw.
fn recycler_row_weight(row: &RecyclerRow, tier: u32) -> u32 {
    let &(_, _, weight, from_tier, until_tier, later) = row;
    if tier < from_tier || (until_tier > 0 && tier > until_tier) {
        return 0;
    }
    match later {
        Some((later_tier, later_weight)) if tier >= later_tier => later_weight,
        _ => weight,
    }
}

/// Spreads a tick or a position over the whole `u64` range before a weighted draw.
fn scramble(seed: u64) -> u64 {
    seed.wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407)
        >> 33
}

/// A percentage drawn from `seed`: below 5 five times in a hundred.
pub fn percent_roll(seed: u64) -> u32 {
    (scramble(seed) % 100) as u32
}

/// What 1 Machine Parts gives at Core tier `tier`. `coil_due` is true when the last Machine Parts
/// gave no Relay Coil: as long as the Core still needs coils (Tiers 1 and 2), every second one is
/// a Relay Coil at the latest.
pub fn recycler_roll_machine_parts(seed: u64, tier: u32, coil_due: bool) -> (&'static str, u32) {
    let tier = tier.max(1);
    if coil_due && recycler_row_weight(&RECYCLER_MACHINE_PARTS[0], tier) > 0 {
        return ("baf2:relay_coil", 1);
    }
    let total: u32 = RECYCLER_MACHINE_PARTS.iter().map(|r| recycler_row_weight(r, tier)).sum();
    let mut roll = (scramble(seed) % u64::from(total.max(1))) as u32;
    for row in RECYCLER_MACHINE_PARTS {
        let weight = recycler_row_weight(row, tier);
        if roll < weight {
            return (row.0, row.1);
        }
        roll -= weight;
    }
    ("minecraft:iron_ingot", 4)
}

/// Ticks and power of one Sky Tap operation (12 s, 6 power a second).
pub const SKY_TAP_TICKS: u32 = 240;
pub const SKY_TAP_POWER_PER_OP: u32 = 72;

/// What a Sky Tap pulls down, in ten-thousandths: Voltite and Gold, rarely a Diamond, and from
/// Core Tier 5 a Comet Shard or Dusk Moss once in 400.
pub fn sky_tap_roll(seed: u64, tier: u32) -> &'static str {
    const EARLY: &[(&str, u32)] = &[
        ("baf2:raw_voltite", 5_500),
        ("minecraft:raw_gold", 4_300),
        ("minecraft:diamond", 200),
    ];
    const LATE: &[(&str, u32)] = &[
        ("baf2:raw_voltite", 5_450),
        ("minecraft:raw_gold", 4_300),
        ("minecraft:diamond", 200),
        ("baf2:comet_shard", 25),
        ("baf2:dusk_moss", 25),
    ];
    let mut roll = (scramble(seed) % 10_000) as u32;
    for &(item, weight) in if tier >= 5 { LATE } else { EARLY } {
        if roll < weight {
            return item;
        }
        roll -= weight;
    }
    "baf2:raw_voltite"
}

/// Core tier from which the machines take the atomic recipes (Atomic 1).
pub const ATOMIC_TIER: u32 = horizon_baf2_proto::ATOMIC_PROCESSING_TIER;

/// Power a machine spends in one half-second step (10 ticks) on an operation of `base_ticks`
/// that costs `power_per_op` in all.
pub fn power_per_step(power_per_op: u32, base_ticks: u32) -> f64 {
    f64::from(power_per_op) * 10.0 / f64::from(base_ticks.max(1))
}

/// Plant a Synthesizer grows until its owner picks another.
pub const DEFAULT_SYNTH_PLANT: &str = "baf2:dusk_moss";

/// Water a second a Centrifuge or a Synthesizer draws while it works (24 and 12 per operation).
pub const PROCESS_WATER_PER_S: u32 = 2;

/// Water a second one Coolant Mixer turns into as much Cryo (144 per operation).
pub const MIXER_WATER_PER_S: u32 = 12;

/// Power a Coolant Mixer draws a second while it makes Cryo (720 per operation of 12 s).
pub const MIXER_POWER_PER_S: f64 = 60.0;

/// Ticks one Biomass lasts in a Coolant Mixer (12 s).
pub const MIXER_OP_TICKS: u32 = 240;

/// Minefactory machine processing recipes.
/// Returns `(output_item, output_count, base_ticks_at_20tps, power_per_op)`. `target` is what the
/// machine was set to make (an Assembler's product, a Synthesizer's plant); `tier` is the island's
/// Core tier, as Biomass, Graphite and Glow Dust recipes open at [`ATOMIC_TIER`].
pub fn processor_recipe(
    machine_id: &str,
    input_item: &str,
    target: Option<&str>,
    water_connected: bool,
    tier: u32,
) -> Option<(&'static str, u32, u32, u32)> {
    let atomic = tier >= ATOMIC_TIER;
    match machine_id {
        "baf2:crusher" => match input_item {
            // opMs = 4000ms = 80 ticks
            "minecraft:raw_iron" => Some(("baf2:iron_grit", 2, 80, 0)),
            "minecraft:raw_copper" => Some(("baf2:copper_grit", 2, 80, 0)),
            "minecraft:raw_gold" => Some(("baf2:gold_grit", 2, 80, 0)),
            "baf2:raw_voltite" => Some(("baf2:voltite_dust", 2, 80, 0)),
            "baf2:raw_uranium" => Some(("baf2:uranium_grit", 2, 80, 0)),
            "minecraft:cobblestone" | "minecraft:stone" | "minecraft:gravel" | "minecraft:mossy_cobblestone" => {
                Some(("minecraft:sand", 1, 80, 0))
            }
            "baf2:moonstone" => Some(("baf2:moonstone_dust", 4, 80, 0)),
            "baf2:uranium_glass" | "baf2:spent_pellet" | "baf2:nuclear_waste" if atomic => {
                Some(("baf2:glow_dust", 1, 80, 0))
            }
            "minecraft:beef" | "minecraft:porkchop" | "minecraft:mutton" | "minecraft:chicken" => {
                Some(("baf2:biomass", 2, 80, 0))
            }
            "minecraft:bone" if atomic => Some(("baf2:biomass", 2, 80, 0)),
            // Before Atomic 1 a Crusher grinds Wheat Seeds into Fertiliser, after it into Biomass.
            "minecraft:wheat_seeds" if !atomic => Some(("baf2:fertiliser", 1, 80, 0)),
            id if atomic
                && (id == "minecraft:wheat"
                    || id == "minecraft:wheat_seeds"
                    || id == "minecraft:apple"
                    || id == "minecraft:rotten_flesh"
                    || horizon_baf2_proto::SYNTHESIZER_PLANTS.contains(&id)) =>
            {
                Some(("baf2:biomass", 1, 80, 0))
            }
            _ => None,
        },
        "baf2:shatter_mill" => match input_item {
            // opMs = 1000ms = 20 ticks, powerPerOp = 24
            "minecraft:raw_iron" => Some(("baf2:iron_grit", 3, 20, 24)),
            "minecraft:raw_copper" => Some(("baf2:copper_grit", 3, 20, 24)),
            "minecraft:raw_gold" => Some(("baf2:gold_grit", 3, 20, 24)),
            "baf2:raw_voltite" => Some(("baf2:voltite_dust", 3, 20, 24)),
            "baf2:raw_uranium" => Some(("baf2:uranium_grit", 3, 20, 24)),
            "minecraft:cobblestone" | "minecraft:stone" | "minecraft:gravel" | "minecraft:mossy_cobblestone" => {
                Some(("minecraft:sand", 2, 20, 24))
            }
            "baf2:moonstone" => Some(("baf2:moonstone_dust", 6, 20, 24)),
            "baf2:uranium_glass" | "baf2:spent_pellet" | "baf2:nuclear_waste" if atomic => {
                Some(("baf2:glow_dust", 1, 20, 24))
            }
            "minecraft:beef" | "minecraft:porkchop" | "minecraft:mutton" | "minecraft:chicken" => {
                Some(("baf2:biomass", 2, 20, 24))
            }
            "minecraft:bone" if atomic => Some(("baf2:biomass", 2, 20, 24)),
            id if atomic
                && (id == "minecraft:wheat"
                    || id == "minecraft:wheat_seeds"
                    || id == "minecraft:apple"
                    || is_log_item(id)
                    || id == "minecraft:rotten_flesh"
                    || horizon_baf2_proto::SYNTHESIZER_PLANTS.contains(&id)) =>
            {
                Some(("baf2:biomass", 1, 20, 24))
            }
            _ => None,
        },
        "baf2:smelter" => match input_item {
            // opMs = 2000ms = 40 ticks
            "minecraft:raw_iron" | "baf2:iron_grit" => Some(("minecraft:iron_ingot", 1, 40, 0)),
            "minecraft:raw_copper" | "baf2:copper_grit" => {
                Some(("minecraft:copper_ingot", 1, 40, 0))
            }
            "minecraft:raw_gold" | "baf2:gold_grit" => Some(("minecraft:gold_ingot", 1, 40, 0)),
            "minecraft:sand" => Some(("minecraft:glass", 1, 40, 0)),
            "minecraft:cobblestone" => Some(("minecraft:stone", 1, 40, 0)),
            "minecraft:oak_log" | "minecraft:birch_log" | "minecraft:spruce_log" => {
                Some(("minecraft:charcoal", 1, 40, 0))
            }
            id if is_log_item(id) => Some(("minecraft:charcoal", 1, 40, 0)),
            "minecraft:wheat" => Some(("minecraft:bread", 1, 40, 0)),
            "baf2:biomass" if atomic => Some(("baf2:fertiliser", 2, 40, 0)),
            "minecraft:beef" => Some(("minecraft:cooked_beef", 1, 40, 0)),
            "minecraft:porkchop" => Some(("minecraft:cooked_porkchop", 1, 40, 0)),
            "minecraft:mutton" => Some(("minecraft:cooked_mutton", 1, 40, 0)),
            "minecraft:chicken" => Some(("minecraft:cooked_chicken", 1, 40, 0)),
            _ => None,
        },
        "baf2:alloy_kiln" => match input_item {
            // opMs = 4000ms = 80 ticks
            "baf2:iron_grit" => Some(("baf2:steel_bar", 1, 80, 0)),
            _ => None,
        },
        "baf2:press" => match input_item {
            // opMs = 3000ms = 60 ticks, powerPerOp = 24 (8 W/s)
            "minecraft:iron_ingot" => Some(("baf2:iron_plate", 1, 60, 24)),
            "minecraft:gold_ingot" => Some(("baf2:gold_plate", 1, 60, 24)),
            "minecraft:coal" if atomic => Some(("baf2:graphite", 1, 60, 24)),
            _ => None,
        },
        "baf2:wire_mill" => match input_item {
            // opMs = 3000ms = 60 ticks, powerPerOp = 24 (8 W/s)
            "minecraft:copper_ingot" => Some(("baf2:copper_wire", 3, 60, 24)),
            _ => None,
        },
        "baf2:crystal_vat" => match input_item {
            // opMs = 12000ms = 240 ticks, powerPerOp = 1200 (100 W/s)
            "minecraft:coal" => Some(("minecraft:diamond", 1, 240, 1200)),
            "baf2:voltite_dust" => Some(("baf2:moonstone", 1, 240, 1200)),
            _ => None,
        },
        "baf2:centrifuge" => {
            // opMs = 12000ms = 240 ticks, powerPerOp = 600 (50 W/s), requires 24 Water (2/s)
            if !water_connected {
                return None;
            }
            match input_item {
                "baf2:uranium_grit" => Some(("baf2:uranium_pellet", 1, 240, 600)),
                "baf2:spent_pellet" | "baf2:nuclear_waste" => {
                    Some(("baf2:plutonium_pellet", 1, 240, 600))
                }
                _ => None,
            }
        }
        "baf2:synthesizer" => {
            // opMs = 6000ms = 120 ticks, powerPerOp = 120 (20 W/s), requires 12 Water (2/s)
            if !water_connected || input_item != "baf2:biomass" {
                return None;
            }
            let wanted = target.unwrap_or(DEFAULT_SYNTH_PLANT);
            let plant = horizon_baf2_proto::SYNTHESIZER_PLANTS.iter().copied().find(|&p| p == wanted)?;
            Some((plant, 1, 120, 120))
        }
        // A mixer emits fluid in run_coolant_mixer, never an item stack.
        "baf2:coolant_mixer" => None,
        "baf2:recycler" => {
            // opMs = 6000ms = 120 ticks, powerPerOp = 48 (8 W/s)
            if let Some((out, cnt)) = recycler_seed_output(input_item) {
                return Some((out, cnt, 120, 48));
            }
            if input_item == "baf2:machine_parts" {
                return Some(("baf2:relay_coil", 1, 120, 48));
            }
            // Nothing else goes in: a Recycler that took stone would make Iron out of nothing.
            None
        }
        "baf2:assembler" => {
            // opMs = 6000ms = 120 ticks, powerPerOp = 48 (8 W/s) — ALL 30 verbatim EP recipes!
            let target = target.unwrap_or("baf2:motor");
            match (target, input_item) {
                ("baf2:conveyor_belt", "minecraft:iron_ingot") => {
                    Some(("baf2:conveyor_belt", 4, 120, 48))
                }
                ("baf2:motor", "baf2:iron_plate" | "baf2:copper_wire" | "minecraft:iron_ingot") => {
                    Some(("baf2:motor", 1, 120, 48))
                }
                ("baf2:splitter", "baf2:conveyor_belt" | "baf2:iron_plate") => {
                    Some(("baf2:splitter", 2, 120, 48))
                }
                ("baf2:belt_lift", "baf2:conveyor_belt" | "baf2:iron_plate") => {
                    Some(("baf2:belt_lift", 2, 120, 48))
                }
                ("baf2:belt_drop", "baf2:conveyor_belt" | "baf2:iron_plate") => {
                    Some(("baf2:belt_drop", 2, 120, 48))
                }
                ("baf2:logic_board", "baf2:gold_plate" | "baf2:copper_wire" | "minecraft:glass") => {
                    Some(("baf2:logic_board", 1, 120, 48))
                }
                ("baf2:machine_hull", "baf2:steel_bar" | "baf2:iron_plate") => {
                    Some(("baf2:machine_hull", 1, 120, 48))
                }
                ("baf2:power_coupler", "baf2:logic_board" | "baf2:copper_wire" | "baf2:iron_plate") => {
                    Some(("baf2:power_coupler", 1, 120, 48))
                }
                ("baf2:sorting_gate", "baf2:iron_plate" | "baf2:copper_wire") => {
                    Some(("baf2:sorting_gate", 2, 120, 48))
                }
                ("baf2:belt_loader", "baf2:iron_plate" | "baf2:motor") => {
                    Some(("baf2:belt_loader", 1, 120, 48))
                }
                ("baf2:voltite_cell", "baf2:voltite_dust" | "baf2:steel_bar" | "baf2:copper_wire") => {
                    Some(("baf2:voltite_cell", 1, 120, 48))
                }
                ("baf2:fast_belt", "baf2:conveyor_belt" | "baf2:motor" | "baf2:steel_bar") => {
                    Some(("baf2:fast_belt", 4, 120, 48))
                }
                ("baf2:star_alloy", "baf2:moonstone_dust" | "baf2:steel_bar" | "baf2:voltite_cell") => {
                    Some(("baf2:star_alloy", 1, 120, 48))
                }
                ("baf2:comet_core", "baf2:comet_shard") => Some(("baf2:comet_core", 1, 120, 48)),
                ("baf2:belt_tunnel", "baf2:conveyor_belt" | "baf2:steel_bar" | "baf2:machine_hull") => {
                    Some(("baf2:belt_tunnel", 2, 120, 48))
                }
                ("baf2:starframe", "baf2:star_alloy" | "baf2:machine_hull") => {
                    Some(("baf2:starframe", 1, 120, 48))
                }
                ("baf2:fluid_pipe", "baf2:iron_plate" | "minecraft:glass") => {
                    Some(("baf2:fluid_pipe", 8, 120, 48))
                }
                ("baf2:fluid_tank", "minecraft:glass" | "baf2:iron_plate" | "baf2:steel_bar") => {
                    Some(("baf2:fluid_tank", 1, 120, 48))
                }
                ("baf2:heat_exchanger", "baf2:copper_wire" | "baf2:iron_plate" | "minecraft:glass") => {
                    Some(("baf2:heat_exchanger", 1, 120, 48))
                }
                ("baf2:containment_plate", "baf2:steel_bar" | "baf2:star_alloy") => {
                    Some(("baf2:containment_plate", 2, 120, 48))
                }
                ("baf2:battery_cell", "baf2:voltite_cell" | "baf2:containment_plate" | "baf2:logic_board") => {
                    Some(("baf2:battery_cell", 1, 120, 48))
                }
                ("baf2:graphite_block", "baf2:graphite") => {
                    Some(("baf2:graphite_block", 1, 120, 48))
                }
                ("baf2:fuel_rod", "baf2:uranium_pellet" | "baf2:graphite" | "baf2:steel_bar") => {
                    Some(("baf2:fuel_rod", 1, 120, 48))
                }
                ("baf2:coolant_channel", "baf2:heat_exchanger" | "baf2:steel_bar") => {
                    Some(("baf2:coolant_channel", 1, 120, 48))
                }
                ("baf2:reactor_frame", "baf2:containment_plate" | "baf2:steel_bar") => {
                    Some(("baf2:reactor_frame", 4, 120, 48))
                }
                ("baf2:reactor_glass", "minecraft:glass" | "baf2:steel_bar") => {
                    Some(("baf2:reactor_glass", 4, 120, 48))
                }
                ("baf2:reactor_port", "baf2:containment_plate" | "baf2:motor" | "baf2:logic_board") => {
                    Some(("baf2:reactor_port", 1, 120, 48))
                }
                ("baf2:advanced_coupler", "baf2:power_coupler" | "baf2:star_alloy" | "baf2:logic_board") => {
                    Some(("baf2:advanced_coupler", 1, 120, 48))
                }
                ("baf2:focus_lens", "minecraft:diamond" | "baf2:moonstone" | "minecraft:glass" | "baf2:glow_dust") => {
                    Some(("baf2:focus_lens", 1, 120, 48))
                }
                ("baf2:nova_coupler", "baf2:nova_matter" | "baf2:star_alloy" | "baf2:logic_board") => {
                    Some(("baf2:nova_coupler", 1, 120, 48))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

// The Forge orders and the French quest texts are read by the wiki import, whose image only gets
// this file and `baf2-proto/src/lib.rs`: keep them here.

/// One part of an order: `first` in the first order that asks for it, `step` more in each order
/// of the same kind after that, never above `most`.
#[derive(Clone, Copy, Debug)]
pub struct ForgePart {
    pub item: &'static str,
    pub first: u32,
    pub step: u32,
    pub most: u32,
}

const fn part(item: &'static str, first: u32, step: u32, most: u32) -> ForgePart {
    ForgePart { item, first, step, most }
}

/// What Star orders ask for.
pub const STAR_PARTS: &[ForgePart] = &[
    part("baf2:star_alloy", 8, 4, 48),
    part("baf2:logic_board", 14, 5, 64),
    part("baf2:comet_core", 1, 1, 2),
];

/// What the first Matter order asks for: parts of a reactor line, and one Nova Matter.
pub const FIRST_MATTER_PARTS: &[ForgePart] = &[
    part("baf2:plutonium_pellet", 16, 0, 16),
    part("baf2:glow_dust", 16, 0, 16),
    part("baf2:nova_matter", 1, 0, 1),
];

/// What every other Matter order asks for.
pub const MATTER_PARTS: &[ForgePart] = &[
    part("baf2:heat_exchanger", 40, 20, 140),
    part("baf2:battery_cell", 12, 4, 36),
    part("baf2:glow_dust", 40, 20, 140),
    part("baf2:nova_matter", 1, 0, 1),
];

/// What Star orders pay, in turn. No Nova Matter: before the Collider makes some, only a Matter
/// order may pay it.
pub const STAR_REWARDS: &[(&str, u32)] = &[
    ("baf2:deposit_seed_gold", 2),
    ("baf2:comet_core", 2),
    ("baf2:deposit_seed_voltite", 2),
    ("baf2:comet_core", 3),
];

/// What the first Matter order pays.
pub const FIRST_MATTER_REWARD: (&str, u32) = ("baf2:nova_matter", 2);
/// What a Matter order pays, save the first and every [`MATTER_JACKPOT_EVERY`]th.
pub const MATTER_REWARD: (&str, u32) = ("baf2:deposit_seed_uranium", 1);
/// Every fifth Matter order pays [`MATTER_JACKPOT`].
pub const MATTER_JACKPOT_EVERY: u32 = 5;
pub const MATTER_JACKPOT: &[(&str, u32)] = &[("baf2:nova_matter", 6), ("baf2:comet_core", 1)];

/// French title and objective of a quest.
pub(crate) fn quest_fr(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        "t1_drills" => ("Foreuses sur Charbon et Fer", "Fabriquez un Établi à Machines puis placez des foreuses sur vos gisements de Charbon et de Fer."),
        "t1_first_line" => ("Votre première chaîne", "Une Fonderie transforme automatiquement le Fer brut en lingots, plus vite que votre Fourneau."),
        "t1_double_bars" => ("Doubler vos lingots", "Un Broyeur divise chaque minerai en deux avant la Fonderie : vous obtenez deux fois plus de lingots."),
        "t1_feed_core" => ("Alimenter le Cœur", "Le Cœur d'Île agrandit votre île et débloque de nouvelles machines dès que vous lui livrez ses prérequis."),
        "t1_never_runs_out" => ("Autonomie en combustible", "Reliez par convoyeur votre foreuse à Charbon à votre foreuse à Fer : elle s'alimente seule, puis passe le Charbon en trop aux machines placées devant elle."),
        "t1_glass" => ("Du verre pour le Cœur", "Le Cœur réclame du Verre : broyez de la Pierre en Sable, puis faites fondre le Sable."),
        "t1_way_home" => ("Un chemin de retour", "Une Balise de Rappel vous ramène sur votre île depuis le Wild : fabriquez-en une avant votre première descente."),
        "t1_copper_wilds" => ("Le Cuivre du Wild", "Le Cœur demande des lingots de Cuivre ; pour l'instant, le cuivre ne se trouve que dans le Wild en contrebas : frappez-y le minerai de cuivre avec une pioche pour du Cuivre brut, puis fondez 4 lingots."),
        "t1_core_t2" => ("Améliorer le Cœur au Palier 2", "Palier 2 : île agrandie, Gisement de Cuivre, électricité, tréfileuse et presse, Établi à Pièces et Marteau de Fer (minage 3×3)."),
        "t2_copper_line" => ("Une ligne de Cuivre", "Le Palier 2 vous offre un Gisement de Cuivre : montez une chaîne dédiée pour un flux continu."),
        "t2_power_up" => ("Mise sous tension", "Posez un Générateur et donnez-lui du Charbon : Tréfileuses, Presses et Recycleurs tournent grâce au courant qu'il produit."),
        "t2_wire_plates" => ("Fils et Plaques", "Posez une Tréfileuse et une Presse pour le Fil de Cuivre et les Plaques de Fer du Palier 3, puis fabriquez un Moteur Électrique à l'Établi à Pièces."),
        "t2_ruins" => ("Les coffres du Wild", "Obtenez une bobine relais ou atteignez le palier 3. Le recycleur extrait les bobines des pièces de machine trouvées dans les coffres du Wild."),
        "t2_route_belts" => ("Aiguiller vos convoyeurs", "Un Répartiteur divise un convoyeur vers deux destinations : Charbon vers le Générateur, lingots de Fer vers la Presse."),
        "t2_core_t3" => ("Améliorer le Cœur au Palier 3", "Palier 3 : île agrandie, Gisement d'Or, Acier, Foreuses Électriques, Assembleur Automatique et Cartes Logiques."),
        "t3_gold_logic" => ("Chaîne d'Or et Cartes Logiques", "Obtenez une carte logique ou atteignez le palier 4. Pressez des lingots d’or pour fabriquer les plaques de la carte."),
        "t3_power_upgrades" => ("Surcadencement électrique", "Un Coupleur Électrique fait tourner une machine à combustible sur le courant, deux fois plus vite, mais elle ne transmet plus de Charbon : équipez la Fonderie de votre ligne de fer, puis son Broyeur."),
        "t3_steel" => ("Production d'Acier", "Posez un Four à Alliage à côté de la Fonderie de votre ligne de fer et tirez un premier Lingot d'Acier de la Poudre de Fer : le Palier 4 en demande beaucoup."),
        "t3_electric_drill" => ("Une Foreuse Électrique", "Posez une Foreuse Électrique, deux fois plus rapide grâce au courant, et un Panneau Solaire, qui en produit gratuitement."),
        "t3_auto_craft" => ("Fabrication automatique", "Un Assembleur fabrique tout seul : réglez-en un sur le Moteur Électrique et arrêtez de les faire à la main."),
        "t3_deep_wilds" => ("Au loin dans le Wild", "Fabriquez un Briseur de Filon, le premier outil qui récolte la Voltite, puis rapportez de la Voltite Brute des Monts Fendus, loin dans le Wild."),
        "t3_core_t4" => ("Améliorer le Cœur au Palier 4", "Palier 4 : île agrandie, Voltite, Moteur Voltite, Extracteurs Célestes, chaîne profonde et Jetpack Céleste."),
        "t4_voltite" => ("Énergie Voltite", "Les Cellules de Voltite concentrent une immense énergie, raffinée à partir de votre nouveau gisement de Voltite : posez-y une foreuse."),
        "t4_volt_engine" => ("Le Moteur Voltite", "Faites brûler une Cellule Voltite dans un Moteur Voltite, bien plus puissant qu'un Générateur, et posez un Accumulateur de Charge pour garder plus de courant."),
        "t4_sky_tap" => ("Un Extracteur Céleste", "Posé au-dessus du vide, au bord de votre île, un Extracteur Céleste remonte Voltite brute, Or brut et Diamants."),
        "t4_deep_line" => ("La chaîne profonde", "Posez une Foreuse Profonde, un Concasseur Avancé et un Convoyeur Rapide : le fer sort bien plus vite, et le Palier 5 réclame beaucoup d'Acier."),
        "t4_moonstone" => ("Pierre de Lune", "Obtenez une lentille à minerai ou une pierre de lune, ou atteignez le palier 5. La lentille repère les diamants des Monts Fendus."),
        "t4_core_t5" => ("Améliorer le Cœur au Palier 5", "Palier 5 : île agrandie, Cuve Cristalline, Alliage Stellaire, comètes et Foreuse Stellaire."),
        "t5_starbore" => ("La Foreuse Stellaire", "La Foreuse Stellaire récolte d'un coup tous les affleurements du même type autour de celui que vous frappez, en triple : forgez-la en Alliage Stellaire."),
        "t5_star_alloy" => ("Alliage Stellaire", "Chaque stade Stellaire demande de l'Alliage Stellaire : automatisez sa production dans un Assembleur."),
        "t5_crystal_vat" => ("La Cuve Cristalline", "Une Cuve Cristalline fait pousser Pierre de Lune et Diamants chez vous, sans avoir à redescendre miner."),
        "t5_comet" => ("Intercepter une Comète", "Obtenez un cœur de comète ou atteignez le palier 6. La foreuse stellaire récolte les éclats de comète du Champ d’Impact."),
        "t5_reach_s1" => ("Atteindre le Stade Stellaire 1", "Stade Stellaire 1 : île agrandie, Tunnel de Convoyeur et premier anneau sur la flèche du Cœur."),
        "s1_vat_diamonds" => ("Diamants en cuve", "Le Stade 2 demande des Diamants : alimentez une seconde Cuve Cristalline en Charbon pendant que la première cultive la Pierre de Lune."),
        "s1_three_presses" => ("Trois Presses en parallèle", "La Charge du Stade 2 exige 60 Plaques de Fer/min : répartissez un convoyeur sur 3 Presses avec une ligne de fils à côté."),
        "s1_reach_s2" => ("Atteindre le Stade Stellaire 2", "Stade 2 : île agrandie, second Gisement d'Or, Trophée de Fer et nouvel anneau sur la flèche."),
        "s2_second_gold" => ("Une seconde chaîne d'Or", "Le Stade 3 exige de nombreuses Cartes Logiques : doublez votre production de Plaques d'Or avec une foreuse sur un second Gisement d'Or."),
        "s2_row_benches" => ("Batterie d'Assembleurs", "La Charge du Stade 3 réclame 20 Cartes Logiques/min : deux Assembleurs réglés sur les Cartes Logiques, sur un convoyeur mixte, assurent le débit."),
        "s2_reach_s3" => ("Atteindre le Stade Stellaire 3", "Stade 3 : île plus vaste pour vos machines, Trophée d'Or et nouvel anneau sur la flèche."),
        "s3_engines_cells" => ("Moteurs sur Cellules", "La Charge du Stade 4 consomme du courant chaque seconde : gardez 2 Moteurs Voltite allumés, avec un Assembleur réglé sur les Cellules Voltite."),
        "s3_cell_buffer" => ("Tampon de Cellules", "La Charge du Stade 4 prend 20 Cellules Voltite par minute : gardez-en 20 dans un Silo et laissez un Extracteur de Convoyeur alimenter le Cœur."),
        "s3_reach_s4" => ("Atteindre le Stade Stellaire 4", "Stade 4 : île plus vaste, Trophée de Diamant et nouvel anneau sur la flèche."),
        "s4_three_lines" => ("Trois lignes en simultané", "La Charge du Stade 5 demande trois ressources acheminées par convoyeur en parallèle, plus l'alimentation électrique."),
        "s4_power_budget" => ("Un seul budget énergétique", "Trois lignes et une Charge partagent le même réseau : dimensionnez le stockage pour tenir la Charge jusqu'à sa moitié."),
        "s4_reach_s5" => ("Atteindre le Stade Stellaire 5", "Stade 5, Cœur Stellaire : dernier anneau de la flèche, Trophée de Pierre de Lune et activation de la Forge Stellaire."),
        "s5_star_forge" => ("La Forge Stellaire", "Le Cœur Stellaire allume la Forge Stellaire : remplissez sa première commande à la Trémie de Forge. Chaque commande est plus grosse que la précédente, et rapporte."),
        "s5_isotope_comet" => ("La Comète Isotopique", "Obtenez de l’uranium brut ou une graine de gisement d’uranium. Briser un cœur de comète isotopique compte aussi. Utilisez la foreuse stellaire au Champ d’Impact."),
        "s5_uranium_line" => ("Une chaîne d'Uranium", "Obtenez de la poudre d’uranium ou atteignez le palier 11. Plantez la graine, forez le gisement et broyez l’uranium brut."),
        "s5_reach_a1" => ("Atteindre Atomique 1", "Atomique 1 (Isotope) : Établi Atomique, Batteries, deux Gisements d'Uranium et île agrandie."),
        "a1_pellet_line" => ("La chaîne de Pastilles", "Obtenez une pastille d’uranium ou atteignez le palier 12. Centrifugez la poudre d’uranium avec de l’eau pour alimenter le réacteur."),
        "a1_reach_a2" => ("Atteindre Atomique 2", "Atomique 2 (Fission) : Réacteur nucléaire, Jetpack, Fermes à Mobs, nouveau Gisement d'Uranium et île agrandie."),
        "a2_energy_store" => ("Stockage haute capacité", "Construisez une Batterie pour garder le courant de votre futur réacteur : 8 Cellules de Batterie en cube, 2 par côté."),
        "a2_build_reactor" => ("Construire un Réacteur", "Assemblez un réacteur bloc par bloc : une fois sa coque fermée, avec un port et du combustible à l'intérieur, il est prêt à transformer Pastilles d'Uranium et eau en électricité massive."),
        "a2_reactor_online" => ("Réacteur en ligne", "Récupérez une pastille usée, évacuez-la par convoyeur ou atteignez le palier 13. Le réacteur a besoin d’eau et de combustible."),
        "a2_reach_a3" => ("Atteindre Atomique 3", "Atomique 3 (Critique) : Overdrive, Convoyeurs Express, Silo Dense, Coupleur Avancé, Gisement d'Uranium et île agrandie."),
        "a3_bigger_reactor" => ("Un plus grand Réacteur", "Agrandissez votre réacteur pour dépasser 12 000 ⚡/s, suffisant pour la Charge d'Atomique 4."),
        "a3_cryo_coolant" => ("Cryo-Réfrigérant", "Mélangez Eau et Biomasse en Cryo-Réfrigérant et faites tourner votre réacteur avec : il en boit 5× moins, et ses Canaux de Refroidissement refroidissent 2× mieux."),
        "a3_reach_a4" => ("Atteindre Atomique 4", "Atomique 4 (Collisionneur) : Collisionneur et Lasers, Terminal Sans Fil, Gisement d'Uranium et île agrandie."),
        "a4_collider" => ("Le Collisionneur", "Obtenez de la matière Nova ou atteignez le palier 15. Dirigez les lasers vers le collisionneur pour la produire."),
        "a4_more_lasers" => ("Plus de Lasers", "Chaque Laser supplémentaire accélère la synthèse de Matière Nova : avec les 4, une unité sort chaque minute."),
        "a4_reach_a5" => ("Atteindre Atomique 5", "Atomique 5 (Cœur Nova) : équipement Nova, Coupleur Nova, Graine d'Uranium et sommet de la Flèche Atomique."),
        "a5_nova_gear" => ("Équipement Nova", "Forgez l'équipement Nova ultime et testez-le : votre première commande de Matière à la Trémie de Forge coûte 1 Matière Nova et en rapporte 2."),
        "a5_first_matter" => ("Première commande de Matière", "Remplissez une commande de Matière : Pastilles de Plutonium et Poudre Luminescente par convoyeur dans la Trémie de Forge, Matière Nova remise à la main. Elle rapporte le Trophée Nova et 2 Matières Nova."),
        "sq_wood_on_tap" => ("Bois à volonté", "Posez un Coupe-Arbre dos à un arbre ou une pousse : il coupe tronc par tronc et replante automatiquement."),
        "sq_up_a_level" => ("Prendre de la hauteur", "Élévateurs et Descentes de Convoyeur déplacent vos objets sur plusieurs étages pour économiser de la place."),
        "sq_grow_deposit" => ("Cultiver un gisement", "Les Graines de Gisement trouvées dans le Wild font pousser de nouveaux gisements infinis sur votre île."),
        "sq_small_harvest" => ("Une petite récolte", "Plantez du blé dans le champ de 3×3 derrière une Moissonneuse Auto : elle coupe le blé mûr pour vous, et une Fonderie cuit 2 Blés en Pain."),
        "sq_bulk_storage" => ("Stockage de masse", "Un Silo de Stockage garde jusqu'à 4 096 unités d'un même objet, bien plus qu'un coffre : posez-en un, avec un Extracteur de Convoyeur pour alimenter une machine."),
        "sq_armed_deep" => ("Armé pour les profondeurs", "Le Lanceur d'Arc touche les créatures jusqu'à 20 blocs avec le courant de votre île : essayez-le sur l'une d'elles."),
        "sq_old_works" => ("Les Anciennes Forges", "La Cité-Forge se dresse dans le Marais des Forges : battez les gardiens d'un de ses coffres, puis ouvrez-le pour ses Pièces de Machine."),
        "sq_grow_voltite" => ("Cultiver la Voltite", "Une Graine de Voltite crée un gisement inépuisable directement sur votre île."),
        "sq_there_and_back" => ("Aller-retour express", "Utilisez la Balise Aller-Retour dans le Wild pour rentrer chez vous, puis une seconde fois : elle vous ramène exactement au même endroit."),
        "sq_pull_charm" => ("Charme d'Attraction", "Le Charme d'Attraction aspire automatiquement les objets au sol tant qu'il reste dans votre barre rapide."),
        "sq_comet_shards" => ("Éclats de Comète", "8 Éclats de Comète assemblent un Cœur de Comète, sans avoir à capturer une comète entière."),
        "sq_suit_up" => ("Armure énergétique", "Une armure alimentée par votre île : la Barrière du Plastron absorbe les coups dans le Wild."),
        "sq_crossing" => ("Croisement de lignes", "Un Tunnel de Convoyeur fait passer une ligne sous jusqu'à 4 blocs pour croiser deux circuits proprement."),
        "sq_synthesizer" => ("Le Synthétiseur", "Un Synthétiseur fait pousser des plantes avec de la Biomasse, de l'eau et du courant : choisissez-en une et laissez-le la produire."),
        "sq_hands_off" => ("Évacuation automatique", "Laissez les convoyeurs évacuer les Pastilles Usées de votre réacteur sans jamais les retirer à la main."),
        "sq_lift_off" => ("Décollage", "Volez 10 secondes en tout avec un Jetpack : gardez-le en main et continuez de l'utiliser pour monter."),
        "sq_mob_farming" => ("Ferme à créatures", "Mettez une créature du Wild en cage, placez-la dans une Ferme à Créatures et récoltez ses butins avec le courant de votre île."),
        "sq_overdrive" => ("Mode Overdrive", "Poussez un réacteur au-delà de ses limites pendant une minute : plus de puissance, plus de chaleur."),
        "sq_express_lines" => ("Lignes Express", "Les Convoyeurs Express transportent 12 objets par seconde, soit 3× la vitesse d'un convoyeur standard."),
        "sq_dense_storage" => ("Stockage dense", "Un Silo Dense garde jusqu'à 131 072 unités d'un même objet : 32 Silos de Stockage en un seul bloc."),
        "sq_wireless_storage" => ("Stockage sans fil", "Un Terminal Sans Fil montre tout ce que contiennent les Silos de votre île : prenez-y quelque chose."),
        "sq_call_comet" => ("Appeler une Comète", "Une Balise de Comète fait tomber une Comète Isotopique gardée près de vous dans le Wild à la demande."),
        "sq_full_plate" => ("Armure complète", "Réunissez casque, plastron, jambières, bottes et gantelets Voltplate ou Nova. Les gantelets restent dans le sac. Les quatre autres pièces se portent."),
        "sq_one_tool" => ("L'outil unique", "Un seul outil polyvalent pour la pierre, le bois et la terre : gardez-le toujours en main."),
        "sq_nova_speed" => ("Vitesse Nova", "Un Coupleur Nova fait tourner une Fonderie ou un Four à Alliage 8× plus vite pour 128 ⚡/s : installez-en un."),
        "sq_silos_to_go" => ("Silos de poche", "Un Terminal de Poche puise dans les Silos de votre île où que vous soyez : prenez-y quelque chose."),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BURNER_DRILL_OP_TICKS: u32 = 80;
    const SMELT_TICKS: u32 = 40;

    #[test]
    fn one_coal_pays_for_eight_drilled_ores_and_sixteen_smelts() {
        let coal = burner_fuel_ticks("minecraft:coal").unwrap();
        assert_eq!(coal / BURNER_DRILL_OP_TICKS, 8);
        assert_eq!(coal / SMELT_TICKS, 16);
        assert_eq!(coal / TREE_CUT_TICKS, 8);
        assert_eq!(burner_fuel_ticks("minecraft:charcoal"), Some(coal));
    }

    #[test]
    fn crafting_wood_never_makes_fuel() {
        let log = burner_fuel_ticks("minecraft:oak_log").unwrap();
        let planks = burner_fuel_ticks("minecraft:oak_planks").unwrap();
        // 1 log -> 4 planks.
        assert!(4 * planks <= log, "4 planks out-burn their log");
        assert_eq!(burner_fuel_ticks("minecraft:stick"), None);
        // 4 logs smelt into 1 Charcoal: never worth more than the logs burnt as they are.
        let charcoal = burner_fuel_ticks("minecraft:charcoal").unwrap();
        assert!(charcoal <= 4 * log);
        assert_eq!(processor_input_cost("baf2:smelter", "minecraft:oak_log"), 4);
    }

    #[test]
    fn a_log_cut_costs_less_fuel_than_the_log_gives() {
        // A cutter fed its own logs keeps half of them: wood is renewable, at the pace trees grow.
        let log = burner_fuel_ticks("minecraft:spruce_log").unwrap();
        assert_eq!(log / TREE_CUT_TICKS, 2);
    }

    #[test]
    fn each_machine_burns_only_its_own_fuels() {
        assert_eq!(machine_fuel_ticks("baf2:generator", "minecraft:coal"), Some(640));
        for refused in ["minecraft:oak_log", "minecraft:oak_planks", "baf2:graphite", "baf2:voltite_cell", "baf2:uranium_pellet"] {
            assert_eq!(machine_fuel_ticks("baf2:generator", refused), None, "{refused}");
            assert_eq!(machine_fuel_ticks("baf2:alloy_kiln", refused), None, "{refused}");
        }
        assert_eq!(machine_fuel_ticks("baf2:volt_engine", "baf2:voltite_cell"), Some(2400));
        assert_eq!(machine_fuel_ticks("baf2:volt_engine", "minecraft:coal"), None);
        assert_eq!(machine_fuel_ticks("baf2:alloy_kiln", "minecraft:charcoal"), Some(640));
        assert_eq!(machine_fuel_ticks("baf2:burner_drill", "minecraft:coal"), Some(640));
        assert_eq!(machine_fuel_ticks("baf2:burner_drill", "baf2:graphite"), None);
        assert_eq!(machine_fuel_ticks("baf2:tree_cutter", "minecraft:oak_planks"), Some(40));
        assert_eq!(machine_fuel_ticks("baf2:smelter", "minecraft:dark_oak_log"), Some(160));
        assert_eq!(machine_fuel_ticks("baf2:smelter", "minecraft:cobblestone"), None);
    }

    #[test]
    fn a_coal_makes_640_power_and_a_cell_12_000() {
        let power = |item| fuel_ticks_for_item(item).map(|(ticks, per_s)| f64::from(ticks) / 20.0 * per_s);
        assert_eq!(power("minecraft:coal"), Some(640.0));
        assert_eq!(power("baf2:voltite_cell"), Some(12_000.0));
    }

    #[test]
    fn power_is_paid_per_operation_not_per_second() {
        // (machine, input, target, power a second)
        for (machine, input, per_s) in [
            ("baf2:press", "minecraft:iron_ingot", 8.0),
            ("baf2:wire_mill", "minecraft:copper_ingot", 8.0),
            ("baf2:shatter_mill", "minecraft:raw_iron", 24.0),
            ("baf2:crystal_vat", "minecraft:coal", 100.0),
            ("baf2:centrifuge", "baf2:uranium_grit", 50.0),
            ("baf2:synthesizer", "baf2:biomass", 20.0),
            ("baf2:recycler", "baf2:machine_parts", 8.0),
        ] {
            let (_, _, ticks, per_op) = processor_recipe(machine, input, None, true, 15).unwrap();
            assert_eq!(power_per_step(per_op, ticks) * 2.0, per_s, "{machine}");
        }
    }

    #[test]
    fn a_recycler_takes_machine_parts_and_seeds_only() {
        let made = |input| processor_recipe("baf2:recycler", input, None, false, 5).map(|r| (r.0, r.1));
        assert_eq!(made("baf2:deposit_seed_coal"), Some(("minecraft:coal", 8)));
        assert!(made("baf2:machine_parts").is_some());
        for other in ["minecraft:cobblestone", "minecraft:stone", "baf2:conveyor_belt", "minecraft:dirt"] {
            assert_eq!(made(other), None, "{other}");
        }
    }

    #[test]
    fn atomic_recipes_wait_for_atomic_1() {
        for (machine, input) in [
            ("baf2:crusher", "minecraft:apple"),
            ("baf2:shatter_mill", "minecraft:oak_log"),
            ("baf2:crusher", "baf2:spent_pellet"),
            ("baf2:smelter", "baf2:biomass"),
            ("baf2:press", "minecraft:coal"),
        ] {
            assert!(processor_recipe(machine, input, None, false, ATOMIC_TIER - 1).is_none(), "{machine} {input}");
            assert!(processor_recipe(machine, input, None, false, ATOMIC_TIER).is_some(), "{machine} {input}");
        }
        let seeds = |tier| processor_recipe("baf2:crusher", "minecraft:wheat_seeds", None, false, tier).map(|r| r.0);
        assert_eq!(seeds(1), Some("baf2:fertiliser"));
        assert_eq!(seeds(ATOMIC_TIER), Some("baf2:biomass"));
    }

    #[test]
    fn recipe_drawer_matches_the_processor_at_all_fifteen_tiers() {
        use horizon_baf2_proto::{machine_accordion_sections, machine_row_min_tier, visible_row};
        for id in [
            "crusher",
            "shatter_mill",
            "smelter",
            "wire_mill",
            "press",
            "alloy_kiln",
            "crystal_vat",
            "centrifuge",
            "recycler",
        ] {
            let machine = format!("baf2:{id}");
            for row in machine_accordion_sections(&machine).iter().flat_map(|s| s.rows) {
                if row.in_item == "baf2:machine_parts" {
                    continue;
                } // Random draw.
                for tier in 1..=15 {
                    let shown = visible_row(row, tier);
                    let visible = tier >= machine_row_min_tier(&shown);
                    for input in std::iter::once(row.in_item).chain(row.in_alt) {
                        let actual = processor_recipe(&machine, input, None, true, tier);
                        assert_eq!(visible, actual.is_some(), "{id} {input} T{tier}");
                        if let Some((item, count, _, _)) = actual {
                            assert_eq!((shown.out_item, shown.out_count), (item, count), "{id} {input} T{tier}");
                            assert_eq!(shown.in_count, processor_input_cost(&machine, input));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_synthesizer_grows_one_plant_from_one_biomass() {
        let grown = |input, target| processor_recipe("baf2:synthesizer", input, target, true, 11).map(|r| (r.0, r.1));
        assert_eq!(grown("baf2:biomass", None), Some((DEFAULT_SYNTH_PLANT, 1)));
        assert_eq!(grown("baf2:biomass", Some("minecraft:poppy")), Some(("minecraft:poppy", 1)));
        assert_eq!(grown("minecraft:poppy", Some("minecraft:poppy")), None, "a plant never doubles itself");
        assert_eq!(processor_recipe("baf2:synthesizer", "baf2:biomass", None, false, 11), None);
    }

    #[test]
    fn machine_parts_follow_the_core_tier() {
        let seen = |tier: u32| -> std::collections::BTreeSet<&'static str> {
            (0..20_000u64).map(|s| recycler_roll_machine_parts(s, tier, false).0).collect()
        };
        assert_eq!(
            seen(1),
            ["baf2:relay_coil", "minecraft:copper_ingot", "minecraft:iron_ingot"].into_iter().collect()
        );
        assert!(!seen(3).contains("baf2:relay_coil"));
        assert!(!seen(4).contains("baf2:comet_shard"));
        assert_eq!(seen(5).len(), RECYCLER_MACHINE_PARTS.len() - 1);
        // A coil is due after a miss, and only while the Core still asks for coils.
        for seed in 0..100 {
            assert_eq!(recycler_roll_machine_parts(seed, 2, true), ("baf2:relay_coil", 1));
            assert_ne!(recycler_roll_machine_parts(seed, 3, true).0, "baf2:relay_coil");
        }
    }

    #[test]
    fn the_sky_tap_follows_its_table() {
        const DRAWS: u64 = 200_000;
        let share = |tier: u32, item: &str| {
            (0..DRAWS).filter(|&s| sky_tap_roll(s, tier) == item).count() as f64 / DRAWS as f64
        };
        assert!((share(4, "baf2:raw_voltite") - 0.55).abs() < 0.01);
        assert!((share(4, "minecraft:raw_gold") - 0.43).abs() < 0.01);
        assert!((share(4, "minecraft:diamond") - 0.02).abs() < 0.005);
        assert_eq!(share(4, "baf2:comet_shard"), 0.0);
        assert!(share(5, "baf2:comet_shard") > 0.0);
    }
}
