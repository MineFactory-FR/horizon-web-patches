//! Bench recipes, machine accordion rows, assembler targets and item intro tiers.

/// All 36 Synthesizer flora plants (`synthesizer.png` 6x6 grid).
pub const SYNTHESIZER_PLANTS: &[&str] = &[
    "minecraft:dandelion",
    "minecraft:poppy",
    "minecraft:red_tulip",
    "minecraft:pink_tulip",
    "minecraft:white_tulip",
    "minecraft:orange_tulip",
    "minecraft:oxeye_daisy",
    "minecraft:blue_orchid",
    "minecraft:cornflower",
    "minecraft:allium",
    "minecraft:lily_of_the_valley",
    "minecraft:azure_bluet",
    "minecraft:wither_rose",
    "minecraft:short_grass",
    "minecraft:sugar_cane",
    "minecraft:fern",
    "minecraft:warped_roots",
    "minecraft:kelp",
    "minecraft:wheat_seeds",
    "minecraft:sunflower",
    "minecraft:dead_bush",
    "minecraft:cactus",
    "minecraft:red_mushroom",
    "minecraft:brown_mushroom",
    "minecraft:vine",
    "minecraft:bamboo",
    "minecraft:oak_sapling",
    "minecraft:spruce_sapling",
    "minecraft:birch_sapling",
    "minecraft:jungle_sapling",
    "minecraft:acacia_sapling",
    "minecraft:dark_oak_sapling",
    "minecraft:cherry_sapling",
    "minecraft:mangrove_propagule",
    "minecraft:crimson_fungus",
    "baf2:dusk_moss",
];

/// One visual row inside a machine's right-hand collapsible recipe accordion.
#[derive(Clone, Copy, Debug)]
pub struct MachineAccordionRow {
    pub in_item: &'static str,
    pub in_alt: Option<&'static str>,
    pub in_count: u32,
    pub extra_note: &'static str,
    pub out_item: &'static str,
    pub out_count: u32,
    pub out_label: &'static str,
    pub bonus_text: &'static str,
    pub bonus_item: Option<&'static str>,
    pub footnote: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct MachineAccordionSection {
    pub header: &'static str,
    pub rows: &'static [MachineAccordionRow],
}

const R_SMELTER: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "baf2:iron_grit", in_alt: Some("minecraft:raw_iron"), in_count: 1, extra_note: "", out_item: "minecraft:iron_ingot", out_count: 1, out_label: "Iron Bar", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:copper_grit", in_alt: Some("minecraft:raw_copper"), in_count: 1, extra_note: "", out_item: "minecraft:copper_ingot", out_count: 1, out_label: "Copper Bar", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:gold_grit", in_alt: Some("minecraft:raw_gold"), in_count: 1, extra_note: "", out_item: "minecraft:gold_ingot", out_count: 1, out_label: "Gold Bar", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:sand", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:glass", out_count: 1, out_label: "Glass", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:cobblestone", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:stone", out_count: 1, out_label: "Stone", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:oak_log", in_alt: None, in_count: 4, extra_note: "+logs", out_item: "minecraft:charcoal", out_count: 1, out_label: "Charcoal", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:wheat", in_alt: None, in_count: 2, extra_note: "", out_item: "minecraft:bread", out_count: 1, out_label: "Bread", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:porkchop", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:cooked_porkchop", out_count: 1, out_label: "Cooked Porkchop", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:beef", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:cooked_beef", out_count: 1, out_label: "Steak", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:mutton", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:cooked_mutton", out_count: 1, out_label: "Cooked Mutton", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:chicken", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:cooked_chicken", out_count: 1, out_label: "Cooked Venison", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:biomass", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:fertiliser", out_count: 2, out_label: "Fertiliser", bonus_text: "", bonus_item: None, footnote: "" },
];

const R_CRUSHER: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "minecraft:raw_iron", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:iron_grit", out_count: 2, out_label: "Iron Grit", bonus_text: "+5%", bonus_item: Some("baf2:gold_grit"), footnote: "" },
    MachineAccordionRow { in_item: "minecraft:raw_copper", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:copper_grit", out_count: 2, out_label: "Copper Grit", bonus_text: "+10%", bonus_item: Some("baf2:iron_grit"), footnote: "" },
    MachineAccordionRow { in_item: "minecraft:raw_gold", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:gold_grit", out_count: 2, out_label: "Gold Grit", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:cobblestone", in_alt: Some("minecraft:stone"), in_count: 1, extra_note: "", out_item: "minecraft:sand", out_count: 1, out_label: "Sand", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:raw_voltite", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:voltite_dust", out_count: 2, out_label: "Voltite Dust", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:porkchop", in_alt: None, in_count: 1, extra_note: "+4 more", out_item: "baf2:biomass", out_count: 2, out_label: "Biomass", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:wheat", in_alt: None, in_count: 1, extra_note: "+flora", out_item: "baf2:biomass", out_count: 1, out_label: "Biomass", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:moonstone", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:moonstone_dust", out_count: 4, out_label: "Moonstone Dust", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:raw_uranium", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:uranium_grit", out_count: 2, out_label: "Uranium Grit", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:uranium_glass", in_alt: Some("baf2:spent_pellet"), in_count: 1, extra_note: "", out_item: "baf2:glow_dust", out_count: 1, out_label: "Glow Dust", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:wheat_seeds", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:fertiliser", out_count: 1, out_label: "Fertiliser", bonus_text: "", bonus_item: None, footnote: "From Atomic 1 it gives Biomass instead" },
];

const R_SHATTER: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "minecraft:raw_iron", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:iron_grit", out_count: 3, out_label: "Iron Grit", bonus_text: "+5%", bonus_item: Some("baf2:gold_grit"), footnote: "" },
    MachineAccordionRow { in_item: "minecraft:raw_copper", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:copper_grit", out_count: 3, out_label: "Copper Grit", bonus_text: "+10%", bonus_item: Some("baf2:iron_grit"), footnote: "" },
    MachineAccordionRow { in_item: "minecraft:raw_gold", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:gold_grit", out_count: 3, out_label: "Gold Grit", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:raw_voltite", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:voltite_dust", out_count: 3, out_label: "Voltite Dust", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:cobblestone", in_alt: Some("minecraft:stone"), in_count: 1, extra_note: "", out_item: "minecraft:sand", out_count: 2, out_label: "Sand", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:porkchop", in_alt: None, in_count: 1, extra_note: "+4 more", out_item: "baf2:biomass", out_count: 2, out_label: "Biomass", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:wheat", in_alt: None, in_count: 1, extra_note: "+26 more", out_item: "baf2:biomass", out_count: 1, out_label: "Biomass", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:moonstone", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:moonstone_dust", out_count: 6, out_label: "Moonstone Dust", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:raw_uranium", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:uranium_grit", out_count: 3, out_label: "Uranium Grit", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:uranium_glass", in_alt: Some("baf2:spent_pellet"), in_count: 1, extra_note: "", out_item: "baf2:glow_dust", out_count: 1, out_label: "Glow Dust", bonus_text: "", bonus_item: None, footnote: "" },
];

const R_ALLOY: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "baf2:iron_grit", in_alt: None, in_count: 2, extra_note: "", out_item: "baf2:steel_bar", out_count: 1, out_label: "Steel Bar", bonus_text: "", bonus_item: None, footnote: "" },
];

const R_WIRE: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "minecraft:copper_ingot", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:copper_wire", out_count: 3, out_label: "Copper Wire", bonus_text: "", bonus_item: None, footnote: "" },
];

const R_PRESS: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "minecraft:iron_ingot", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:iron_plate", out_count: 1, out_label: "Iron Plate", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:gold_ingot", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:gold_plate", out_count: 1, out_label: "Gold Plate", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "minecraft:coal", in_alt: None, in_count: 4, extra_note: "", out_item: "baf2:graphite", out_count: 1, out_label: "Graphite", bonus_text: "", bonus_item: None, footnote: "" },
];

const R_VAT: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "minecraft:coal", in_alt: None, in_count: 24, extra_note: "", out_item: "minecraft:diamond", out_count: 1, out_label: "Diamond", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:voltite_dust", in_alt: None, in_count: 12, extra_note: "", out_item: "baf2:moonstone", out_count: 1, out_label: "Moonstone", bonus_text: "", bonus_item: None, footnote: "" },
];

const R_CENTRIFUGE: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "baf2:uranium_grit", in_alt: None, in_count: 12, extra_note: "", out_item: "baf2:uranium_pellet", out_count: 1, out_label: "Uranium Pellet", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:spent_pellet", in_alt: None, in_count: 4, extra_note: "", out_item: "baf2:plutonium_pellet", out_count: 1, out_label: "Plutonium Pellet", bonus_text: "", bonus_item: None, footnote: "" },
];

const R_DRILL: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "baf2:coal_deposit", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:coal", out_count: 1, out_label: "Coal", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:iron_deposit", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:raw_iron", out_count: 1, out_label: "Raw Iron", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:stone_deposit", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:cobblestone", out_count: 1, out_label: "Messy Stone", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:copper_deposit", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:raw_copper", out_count: 1, out_label: "Raw Copper", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:gold_deposit", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:raw_gold", out_count: 1, out_label: "Raw Gold", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:voltite_deposit", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:raw_voltite", out_count: 1, out_label: "Raw Voltite", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:uranium_deposit", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:raw_uranium", out_count: 1, out_label: "Raw Uranium", bonus_text: "", bonus_item: None, footnote: "15/min under any drill" },
];

const R_SKY_TAP: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "baf2:sky_tap", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:raw_voltite", out_count: 1, out_label: "Raw Voltite", bonus_text: "55%", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:sky_tap", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:raw_gold", out_count: 1, out_label: "Raw Gold", bonus_text: "43%", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:sky_tap", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:diamond", out_count: 1, out_label: "Diamond", bonus_text: "2%", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:sky_tap", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:comet_shard", out_count: 1, out_label: "Comet Shard", bonus_text: "0.25%", bonus_item: None, footnote: "From Core tier 5" },
    MachineAccordionRow { in_item: "baf2:sky_tap", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:dusk_moss", out_count: 1, out_label: "Dusk Moss", bonus_text: "0.25%", bonus_item: None, footnote: "From Core tier 5" },
];

const R_TREE: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "minecraft:oak_sapling", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:oak_log", out_count: 1, out_label: "Any tree's logs", bonus_text: "", bonus_item: Some("minecraft:apple"), footnote: "Plant a sapling on dirt behind it: it grows in about a minute. Falling leaves give saplings and apples" },
];

const R_CROP: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "minecraft:wheat_seeds", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:wheat", out_count: 1, out_label: "Wheat and a seed", bonus_text: "", bonus_item: Some("minecraft:wheat_seeds"), footnote: "Each ripe wheat: Wheat and a seed" },
    MachineAccordionRow { in_item: "baf2:fertiliser", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:fertiliser", out_count: 1, out_label: "2x regrowth", bonus_text: "", bonus_item: None, footnote: "With Fertiliser, harvested crops grow back twice as fast" },
];

const R_RECYCLER_PARTS: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:relay_coil", out_count: 1, out_label: "Relay Coil", bonus_text: "26%", bonus_item: None, footnote: "Only at Core tiers 1 and 2" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:iron_ingot", out_count: 4, out_label: "Iron Bar", bonus_text: "3%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:copper_ingot", out_count: 4, out_label: "Copper Bar", bonus_text: "3%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:copper_wire", out_count: 6, out_label: "Copper Wire", bonus_text: "3%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:iron_plate", out_count: 3, out_label: "Iron Plate", bonus_text: "3%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:gold_ingot", out_count: 2, out_label: "Gold Bar", bonus_text: "3%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:motor", out_count: 1, out_label: "Motor", bonus_text: "3%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:deposit_seed_copper", out_count: 1, out_label: "Deposit Seed (Copper)", bonus_text: "8%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:steel_bar", out_count: 2, out_label: "Steel Bar", bonus_text: "3%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:logic_board", out_count: 1, out_label: "Logic Board", bonus_text: "8%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:raw_voltite", out_count: 2, out_label: "Raw Voltite", bonus_text: "4%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:machine_hull", out_count: 1, out_label: "Machine Hull", bonus_text: "5%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:diamond", out_count: 1, out_label: "Diamond", bonus_text: "8%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:deposit_seed_gold", out_count: 1, out_label: "Deposit Seed (Gold)", bonus_text: "8%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:deposit_seed_voltite", out_count: 1, out_label: "Deposit Seed (Voltite)", bonus_text: "8%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:voltite_cell", out_count: 1, out_label: "Voltite Cell", bonus_text: "5%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:dusk_moss", out_count: 1, out_label: "Dusk Moss", bonus_text: "8%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:moonstone", out_count: 1, out_label: "Moonstone", bonus_text: "8%", bonus_item: None, footnote: "Odds from Core tier 5" },
    MachineAccordionRow { in_item: "baf2:machine_parts", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:comet_shard", out_count: 2, out_label: "Comet Shard", bonus_text: "15%", bonus_item: None, footnote: "Odds from Core tier 5" },
];

const R_RECYCLER_SEEDS: &[MachineAccordionRow] = &[
    MachineAccordionRow { in_item: "baf2:deposit_seed_stone", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:cobblestone", out_count: 8, out_label: "Cobblestone", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:deposit_seed_coal", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:coal", out_count: 8, out_label: "Coal", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:deposit_seed_iron", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:raw_iron", out_count: 8, out_label: "Raw Iron", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:deposit_seed_copper", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:raw_copper", out_count: 8, out_label: "Raw Copper", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:deposit_seed_gold", in_alt: None, in_count: 1, extra_note: "", out_item: "minecraft:raw_gold", out_count: 6, out_label: "Raw Gold", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:deposit_seed_voltite", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:raw_voltite", out_count: 4, out_label: "Raw Voltite", bonus_text: "", bonus_item: None, footnote: "" },
    MachineAccordionRow { in_item: "baf2:deposit_seed_uranium", in_alt: None, in_count: 1, extra_note: "", out_item: "baf2:raw_uranium", out_count: 4, out_label: "Raw Uranium", bonus_text: "", bonus_item: None, footnote: "" },
];

/// What a Mob Farm does with a caged mob: `(tier, power_per_s, drops)`. A drop's place in the list
/// is its bit in the Keep/Void mask, so the window and the simulation both read this one table.
pub fn mob_farm_spec(mob_name: &str) -> (u8, f64, &'static [&'static str]) {
    match mob_name {
        "Cow" => (1, 20.0, &["minecraft:beef", "minecraft:leather"]),
        "Pig" => (1, 20.0, &["minecraft:porkchop", "baf2:biomass"]),
        "Sheep" => (1, 20.0, &["minecraft:mutton", "minecraft:white_wool"]),
        "Draugr Zombie" => (2, 60.0, &["minecraft:rotten_flesh", "baf2:biomass", "minecraft:iron_ingot"]),
        "Draugr Skeleton" => (2, 60.0, &["minecraft:bone", "baf2:biomass", "minecraft:arrow"]),
        "Cave Golem" => (3, 120.0, &["minecraft:raw_iron", "minecraft:raw_gold", "baf2:raw_voltite"]),
        "Magma Golem" => (3, 120.0, &["minecraft:coal", "baf2:raw_voltite", "minecraft:diamond"]),
        _ => (1, 20.0, &["minecraft:beef", "baf2:biomass"]),
    }
}

/// Collapsible right-hand accordion sections for every Minefactory machine.
pub fn machine_accordion_sections(block_id: &str) -> &'static [MachineAccordionSection] {
    match block_id {
        "baf2:smelter" => &[MachineAccordionSection { header: "Recipes · 2 s each (12)", rows: R_SMELTER }],
        "baf2:crusher" => &[MachineAccordionSection { header: "Recipes · 4 s each (11)", rows: R_CRUSHER }],
        "baf2:shatter_mill" => &[MachineAccordionSection { header: "Recipes · 1 s each (10)", rows: R_SHATTER }],
        "baf2:alloy_kiln" => &[MachineAccordionSection { header: "Recipes · 4 s each (1)", rows: R_ALLOY }],
        "baf2:wire_mill" => &[MachineAccordionSection { header: "Recipes · 3 s each (1)", rows: R_WIRE }],
        "baf2:press" => &[MachineAccordionSection { header: "Recipes · 3 s each (3)", rows: R_PRESS }],
        "baf2:crystal_vat" => &[MachineAccordionSection { header: "Recipes · 12 s each (2)", rows: R_VAT }],
        "baf2:centrifuge" => &[MachineAccordionSection { header: "Recipes · 12 s each (2)", rows: R_CENTRIFUGE }],
        "baf2:burner_drill" => &[MachineAccordionSection { header: "Digs the deposit under it · 4 s each (7)", rows: R_DRILL }],
        "baf2:electric_drill" => &[MachineAccordionSection { header: "Digs the deposit under it · 2 s each (7)", rows: R_DRILL }],
        "baf2:deep_drill" => &[MachineAccordionSection { header: "Digs the deposit under it · 1 s each (7)", rows: R_DRILL }],
        "baf2:sky_tap" => &[MachineAccordionSection { header: "Pulls from open sky · 12 s each (5)", rows: R_SKY_TAP }],
        "baf2:tree_cutter" => &[MachineAccordionSection { header: "Cuts the tree behind it, then replants it · 4 s a cut (1)", rows: R_TREE }],
        "baf2:crop_harvester" => &[MachineAccordionSection { header: "Harvests the 3x3 behind it when ripe (2)", rows: R_CROP }],
        "baf2:recycler" => &[
            MachineAccordionSection { header: "1 Machine Parts -> one of these · 6 s each (19)", rows: R_RECYCLER_PARTS },
            MachineAccordionSection { header: "Tap it holding a Deposit Seed to load one · 6 s each (6)", rows: R_RECYCLER_SEEDS },
        ],
        _ => &[],
    }
}

/// The recipe rows of a machine that take `item`, with their place in its window.
pub fn machine_rows_taking<'a>(
    block_id: &str,
    item: &'a str,
) -> impl Iterator<Item = (usize, &'static MachineAccordionRow)> + 'a {
    machine_accordion_sections(block_id)
        .iter()
        .flat_map(|section| section.rows.iter())
        .enumerate()
        .filter(move |(_, row)| row.in_item == item || row.in_alt == Some(item))
}

/// Every machine recipe table, for rules that have to look across machines.
pub const MACHINE_ROW_TABLES: &[&[MachineAccordionRow]] = &[
    R_SMELTER, R_CRUSHER, R_SHATTER, R_ALLOY, R_WIRE, R_PRESS, R_VAT, R_CENTRIFUGE, R_DRILL,
    R_SKY_TAP, R_TREE, R_CROP, R_RECYCLER_PARTS, R_RECYCLER_SEEDS,
];

/// Core tier at which the game first puts `item` in front of the player. In order: the main
/// quest that first asks for it, the earliest bench or Assembler recipe that makes or uses it,
/// and for a raw material no bench mentions (Raw Voltite, Gold Grit, a deposit) the first thing a
/// machine makes from it. Items nothing gates (food, stone, wood) are known from Tier 1.
pub fn item_intro_tier(item: &str) -> u32 {
    known_intro_tier(item, 4).unwrap_or(1)
}

fn known_intro_tier(item: &str, depth: u32) -> Option<u32> {
    // Main quests: Moonstone and Diamonds are asked for at Tier 4, the Isotope Comet drops
    // Raw Uranium at Starwright 5 (10), the reactor gives its first Spent Pellet at Atomic 2 (12).
    let told = match item {
        "baf2:moonstone" | "minecraft:diamond" => Some(4),
        "baf2:raw_uranium" | "baf2:uranium_grit" => Some(10),
        "baf2:spent_pellet" => Some(12),
        _ => None,
    };
    let shown = BENCH_RECIPES
        .iter()
        .filter(|r| r.output_item == item || r.ingredients.iter().any(|(i, _)| *i == item))
        .map(|r| r.min_tier)
        .chain(ASSEMBLER_TARGET_SPECS.iter().filter(|(t, _)| *t == item).map(|(_, tier)| *tier))
        .min();
    if let Some(tier) = told.into_iter().chain(shown).min() {
        return Some(tier.max(1));
    }
    if depth == 0 {
        return None;
    }
    MACHINE_ROW_TABLES
        .iter()
        .flat_map(|rows| rows.iter())
        .filter(|r| r.in_item == item && r.out_item != item)
        .filter_map(|r| known_intro_tier(r.out_item, depth - 1))
        .min()
}

/// Tier of the atomic processor recipes, shared with the server.
pub const ATOMIC_PROCESSING_TIER: u32 = 11;

/// The drawer describes what this machine can process, even if an ingredient is
/// normally discovered later. A rare by-product cannot gate the primary recipe.
/// Keep discovery hints for variable loot tables, deposits and farm previews.
pub fn machine_row_min_tier(row: &MachineAccordionRow) -> u32 {
    match (row.in_item, row.out_item) {
        ("minecraft:wheat", "baf2:biomass")
        | ("baf2:biomass", "baf2:fertiliser")
        | ("minecraft:coal", "baf2:graphite")
        | ("baf2:uranium_glass", "baf2:glow_dust") => ATOMIC_PROCESSING_TIER,
        ("baf2:machine_parts" | "baf2:sky_tap" | "minecraft:oak_sapling", _)
        | ("minecraft:wheat_seeds", "minecraft:wheat")
        | ("baf2:fertiliser", "baf2:fertiliser") => item_intro_tier(row.out_item),
        (id, _) if id.ends_with("_deposit") => item_intro_tier(row.out_item),
        _ => 1,
    }
}

/// Core tier that unlocks an Assembler target ([`ASSEMBLER_TARGET_SPECS`]); unknown targets are never unlocked.
pub fn assembler_target_min_tier(target: &str) -> u32 {
    ASSEMBLER_TARGET_SPECS
        .iter()
        .find(|(id, _)| *id == target)
        .map_or(u32::MAX, |(_, tier)| *tier)
}

/// Minefactory bench recipe definition shared by Server & Client UI.
#[derive(Clone, Copy, Debug)]
pub struct BenchRecipe {
    pub id: &'static str,
    pub bench: &'static str,
    pub tab: &'static str,
    pub output_item: &'static str,
    pub output_count: u32,
    pub label: &'static str,
    pub ingredients: &'static [(&'static str, u32)],
    pub min_tier: u32,
}

/// How many times one press of a bench button may run its recipe: a whole inventory of its input.
pub const MAX_CRAFT_TIMES: u32 = 36 * 64;

/// Complete Minefactory Bench Recipe Catalog:
/// - 35 Machine Bench recipes (30 verbatim + 5 fluid/nuclear utility)
/// - 10 Parts Bench recipes (8 verbatim + 2 nuclear parts)
/// - 15 Tool Bench recipes (15 verbatim tools + Voltplate armor)
/// - 14 Atomic Bench recipes (4 verbatim + Reactor Core + Fuel + Collider + Nova Armor)
pub const BENCH_RECIPES: &[BenchRecipe] = &[
    // ==================== DIRECT CRAFTING TABLE (NO 3x3 GRID / NO GREEN BOOK) ====================
    BenchRecipe {
        id: "ct_oak_planks",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "minecraft:oak_planks",
        output_count: 4,
        label: "Oak Planks",
        ingredients: &[("minecraft:oak_log", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_stick",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "minecraft:stick",
        output_count: 4,
        label: "Stick",
        ingredients: &[("minecraft:oak_planks", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_furnace",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "minecraft:furnace",
        output_count: 1,
        label: "Furnace",
        ingredients: &[("minecraft:cobblestone", 8)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_chest",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "minecraft:chest",
        output_count: 1,
        label: "Chest",
        ingredients: &[("minecraft:oak_planks", 8)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_glass",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "minecraft:glass",
        output_count: 4,
        label: "Glass",
        ingredients: &[("minecraft:cobblestone", 2), ("minecraft:coal", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_torch",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "minecraft:torch",
        output_count: 4,
        label: "Torch",
        ingredients: &[("minecraft:coal", 1), ("minecraft:stick", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_lantern",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "minecraft:lantern",
        output_count: 2,
        label: "Lantern",
        ingredients: &[("minecraft:torch", 2), ("minecraft:iron_ingot", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_scaffolding",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "baf2:scaffolding",
        output_count: 10,
        label: "Scaffolding",
        ingredients: &[("minecraft:iron_ingot", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_conveyor_belt",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "baf2:conveyor_belt",
        output_count: 4,
        label: "Conveyor Belt",
        ingredients: &[("minecraft:iron_ingot", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_machine_bench",
        bench: "minecraft:crafting_table",
        tab: "Etablis",
        output_item: "baf2:machine_bench",
        output_count: 1,
        label: "Machine Bench",
        ingredients: &[("minecraft:cobblestone", 3), ("minecraft:oak_planks", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_parts_bench",
        bench: "minecraft:crafting_table",
        tab: "Etablis",
        output_item: "baf2:parts_bench",
        output_count: 1,
        label: "Parts Bench",
        ingredients: &[("minecraft:iron_ingot", 2), ("minecraft:oak_planks", 2)],
        min_tier: 2,
    },
    BenchRecipe {
        id: "ct_tool_bench",
        bench: "minecraft:crafting_table",
        tab: "Etablis",
        output_item: "baf2:tool_bench",
        output_count: 1,
        label: "Tool Bench",
        ingredients: &[("minecraft:iron_ingot", 3), ("minecraft:oak_planks", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_wooden_pickaxe",
        bench: "minecraft:crafting_table",
        tab: "Outils",
        output_item: "minecraft:wooden_pickaxe",
        output_count: 1,
        label: "Wooden Pickaxe",
        ingredients: &[("minecraft:oak_planks", 3), ("minecraft:stick", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_stone_pickaxe",
        bench: "minecraft:crafting_table",
        tab: "Outils",
        output_item: "minecraft:stone_pickaxe",
        output_count: 1,
        label: "Stone Pickaxe",
        ingredients: &[("minecraft:cobblestone", 3), ("minecraft:stick", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_stone_axe",
        bench: "minecraft:crafting_table",
        tab: "Outils",
        output_item: "minecraft:stone_axe",
        output_count: 1,
        label: "Stone Axe",
        ingredients: &[("minecraft:cobblestone", 3), ("minecraft:stick", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_iron_pickaxe",
        bench: "minecraft:crafting_table",
        tab: "Outils",
        output_item: "minecraft:iron_pickaxe",
        output_count: 1,
        label: "Iron Pickaxe",
        ingredients: &[("minecraft:iron_ingot", 3), ("minecraft:stick", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_wooden_hoe",
        bench: "minecraft:crafting_table",
        tab: "Outils",
        output_item: "minecraft:wooden_hoe",
        output_count: 1,
        label: "Wooden Hoe",
        ingredients: &[("minecraft:oak_planks", 2), ("minecraft:stick", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_wrench",
        bench: "minecraft:crafting_table",
        tab: "Outils",
        output_item: "baf2:wrench",
        output_count: 1,
        label: "Wrench",
        ingredients: &[("minecraft:iron_ingot", 3)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "ct_fluid_pipe",
        bench: "minecraft:crafting_table",
        tab: "Base",
        output_item: "baf2:fluid_pipe",
        output_count: 8,
        label: "Fluid Pipe",
        ingredients: &[("baf2:iron_plate", 2), ("minecraft:glass", 1)],
        min_tier: 11,
    },
    BenchRecipe {
        id: "ct_atomic_bench",
        bench: "minecraft:crafting_table",
        tab: "Etablis",
        output_item: "baf2:atomic_bench",
        output_count: 1,
        label: "Atomic Bench",
        ingredients: &[
            ("baf2:machine_hull", 2),
            ("baf2:logic_board", 4),
            ("baf2:star_alloy", 2),
        ],
        min_tier: 11,
    },
    BenchRecipe {
        id: "ct_voltite_block",
        bench: "minecraft:crafting_table",
        tab: "Blocs",
        output_item: "baf2:voltite_block",
        output_count: 1,
        label: "Voltite Block",
        ingredients: &[("baf2:voltite_dust", 9)],
        min_tier: 4,
    },
    BenchRecipe {
        id: "ct_uranium_block",
        bench: "minecraft:crafting_table",
        tab: "Blocs",
        output_item: "baf2:uranium_block",
        output_count: 1,
        label: "Uranium Block",
        ingredients: &[("baf2:uranium_pellet", 4), ("baf2:containment_plate", 1)],
        min_tier: 12,
    },
    BenchRecipe {
        id: "ct_graphite_block",
        bench: "minecraft:crafting_table",
        tab: "Blocs",
        output_item: "baf2:graphite_block",
        output_count: 1,
        label: "Graphite Block",
        ingredients: &[("baf2:graphite", 4)],
        min_tier: 12,
    },
    // ==================== MACHINE BENCH ====================
    BenchRecipe {
        id: "burner_drill",
        bench: "baf2:machine_bench",
        tab: "Extraction",
        output_item: "baf2:burner_drill",
        output_count: 1,
        label: "Burner Drill",
        ingredients: &[
            ("minecraft:cobblestone", 8),
            ("minecraft:oak_log", 2),
            ("minecraft:coal", 2),
        ],
        min_tier: 1,
    },
    BenchRecipe {
        id: "crusher",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:crusher",
        output_count: 1,
        label: "Crusher",
        ingredients: &[("minecraft:cobblestone", 8), ("minecraft:iron_ingot", 4)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "smelter",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:smelter",
        output_count: 1,
        label: "Smelter",
        ingredients: &[("minecraft:furnace", 1), ("minecraft:iron_ingot", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "conveyor_belt",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:conveyor_belt",
        output_count: 4,
        label: "Conveyor Belt",
        ingredients: &[("minecraft:iron_ingot", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "tree_cutter",
        bench: "baf2:machine_bench",
        tab: "Ferme",
        output_item: "baf2:tree_cutter",
        output_count: 1,
        label: "Tree Cutter",
        ingredients: &[
            ("minecraft:stone_axe", 1),
            ("minecraft:cobblestone", 8),
            ("minecraft:iron_ingot", 2),
        ],
        min_tier: 1,
    },
    BenchRecipe {
        id: "generator",
        bench: "baf2:machine_bench",
        tab: "Energie",
        output_item: "baf2:generator",
        output_count: 1,
        label: "Generator",
        ingredients: &[
            ("minecraft:furnace", 1),
            ("minecraft:iron_ingot", 6),
            ("minecraft:copper_ingot", 4),
        ],
        min_tier: 2,
    },
    BenchRecipe {
        id: "wire_mill",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:wire_mill",
        output_count: 1,
        label: "Wire Mill",
        ingredients: &[
            ("minecraft:cobblestone", 8),
            ("minecraft:iron_ingot", 6),
            ("minecraft:copper_ingot", 4),
        ],
        min_tier: 2,
    },
    BenchRecipe {
        id: "press",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:press",
        output_count: 1,
        label: "Press",
        ingredients: &[
            ("minecraft:cobblestone", 8),
            ("minecraft:iron_ingot", 10),
            ("minecraft:copper_ingot", 2),
        ],
        min_tier: 2,
    },
    BenchRecipe {
        id: "splitter",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:splitter",
        output_count: 2,
        label: "Splitter",
        ingredients: &[("baf2:conveyor_belt", 2), ("baf2:iron_plate", 1)],
        min_tier: 2,
    },
    BenchRecipe {
        id: "recycler",
        bench: "baf2:machine_bench",
        tab: "Ferme",
        output_item: "baf2:recycler",
        output_count: 1,
        label: "Recycler",
        ingredients: &[
            ("minecraft:cobblestone", 8),
            ("minecraft:iron_ingot", 4),
            ("minecraft:copper_ingot", 2),
        ],
        min_tier: 2,
    },
    BenchRecipe {
        id: "belt_lift",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:belt_lift",
        output_count: 2,
        label: "Belt Lift",
        ingredients: &[("baf2:conveyor_belt", 2), ("baf2:iron_plate", 2)],
        min_tier: 2,
    },
    BenchRecipe {
        id: "belt_drop",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:belt_drop",
        output_count: 2,
        label: "Belt Drop",
        ingredients: &[("baf2:conveyor_belt", 2), ("baf2:iron_plate", 1)],
        min_tier: 2,
    },
    BenchRecipe {
        id: "crop_harvester",
        bench: "baf2:machine_bench",
        tab: "Ferme",
        output_item: "baf2:crop_harvester",
        output_count: 1,
        label: "Crop Harvester",
        ingredients: &[
            ("minecraft:wooden_hoe", 1),
            ("baf2:motor", 1),
            ("minecraft:iron_ingot", 6),
        ],
        min_tier: 2,
    },
    BenchRecipe {
        id: "alloy_kiln",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:alloy_kiln",
        output_count: 1,
        label: "Alloy Kiln",
        ingredients: &[
            ("minecraft:furnace", 1),
            ("baf2:iron_plate", 8),
            ("minecraft:copper_ingot", 4),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "electric_drill",
        bench: "baf2:machine_bench",
        tab: "Extraction",
        output_item: "baf2:electric_drill",
        output_count: 1,
        label: "Electric Drill",
        ingredients: &[
            ("baf2:burner_drill", 1),
            ("baf2:machine_hull", 1),
            ("baf2:motor", 2),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "assembler",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:assembler",
        output_count: 1,
        label: "Assembler",
        ingredients: &[
            ("baf2:parts_bench", 1),
            ("baf2:machine_hull", 1),
            ("baf2:motor", 2),
            ("baf2:logic_board", 2),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "sorting_gate",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:sorting_gate",
        output_count: 2,
        label: "Sorting Gate",
        ingredients: &[("baf2:iron_plate", 2), ("baf2:copper_wire", 4)],
        min_tier: 3,
    },
    BenchRecipe {
        id: "belt_loader",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:belt_loader",
        output_count: 1,
        label: "Belt Loader",
        ingredients: &[("baf2:iron_plate", 2), ("baf2:motor", 1)],
        min_tier: 3,
    },
    BenchRecipe {
        id: "storage_silo",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:storage_silo",
        output_count: 1,
        label: "Storage Silo",
        ingredients: &[
            ("baf2:iron_plate", 8),
            ("baf2:steel_bar", 4),
            ("minecraft:glass", 4),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "solar_panel",
        bench: "baf2:machine_bench",
        tab: "Energie",
        output_item: "baf2:solar_panel",
        output_count: 1,
        label: "Solar Panel",
        ingredients: &[
            ("baf2:iron_plate", 2),
            ("baf2:copper_wire", 3),
            ("minecraft:glass", 3),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "charge_vault",
        bench: "baf2:machine_bench",
        tab: "Energie",
        output_item: "baf2:charge_vault",
        output_count: 1,
        label: "Charge Vault",
        ingredients: &[
            ("baf2:logic_board", 2),
            ("baf2:copper_wire", 8),
            ("baf2:steel_bar", 4),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "volt_engine",
        bench: "baf2:machine_bench",
        tab: "Energie",
        output_item: "baf2:volt_engine",
        output_count: 1,
        label: "Volt Engine",
        ingredients: &[
            ("baf2:generator", 1),
            ("baf2:machine_hull", 1),
            ("baf2:logic_board", 4),
            ("baf2:voltite_cell", 2),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "deep_drill",
        bench: "baf2:machine_bench",
        tab: "Extraction",
        output_item: "baf2:deep_drill",
        output_count: 1,
        label: "Deep Drill",
        ingredients: &[
            ("baf2:electric_drill", 1),
            ("baf2:machine_hull", 1),
            ("baf2:voltite_cell", 2),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "shatter_mill",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:shatter_mill",
        output_count: 1,
        label: "Shatter Mill",
        ingredients: &[
            ("baf2:crusher", 1),
            ("baf2:machine_hull", 1),
            ("baf2:voltite_cell", 2),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "sky_tap",
        bench: "baf2:machine_bench",
        tab: "Extraction",
        output_item: "baf2:sky_tap",
        output_count: 1,
        label: "Sky Tap",
        ingredients: &[
            ("baf2:machine_hull", 1),
            ("baf2:motor", 4),
            ("baf2:logic_board", 4),
            ("baf2:voltite_cell", 2),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "fast_belt",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:fast_belt",
        output_count: 4,
        label: "Fast Belt",
        ingredients: &[
            ("baf2:conveyor_belt", 4),
            ("baf2:motor", 1),
            ("baf2:steel_bar", 1),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "charging_pad",
        bench: "baf2:machine_bench",
        tab: "Energie",
        output_item: "baf2:charging_pad",
        output_count: 1,
        label: "Charging Pad",
        ingredients: &[
            ("baf2:machine_hull", 1),
            ("baf2:logic_board", 2),
            ("baf2:voltite_cell", 1),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "crystal_vat",
        bench: "baf2:machine_bench",
        tab: "Usinage",
        output_item: "baf2:crystal_vat",
        output_count: 1,
        label: "Crystal Vat",
        ingredients: &[
            ("baf2:machine_hull", 2),
            ("baf2:star_alloy", 4),
            ("baf2:logic_board", 4),
        ],
        min_tier: 5,
    },
    BenchRecipe {
        id: "belt_tunnel",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:belt_tunnel",
        output_count: 2,
        label: "Belt Tunnel",
        ingredients: &[
            ("baf2:conveyor_belt", 2),
            ("baf2:steel_bar", 4),
            ("baf2:machine_hull", 1),
        ],
        min_tier: 6,
    },
    BenchRecipe {
        id: "forge_hopper",
        bench: "baf2:machine_bench",
        tab: "Endgame",
        output_item: "baf2:forge_hopper",
        output_count: 1,
        label: "Forge Hopper",
        ingredients: &[
            ("baf2:star_alloy", 4),
            ("baf2:machine_hull", 4),
            ("baf2:starframe", 2),
        ],
        min_tier: 10,
    },
    BenchRecipe {
        id: "water_pump",
        bench: "baf2:machine_bench",
        tab: "Fluides",
        output_item: "baf2:water_pump",
        output_count: 1,
        label: "Water Pump",
        ingredients: &[
            ("baf2:iron_plate", 2),
            ("baf2:motor", 1),
            ("minecraft:copper_ingot", 2),
        ],
        min_tier: 11,
    },
    BenchRecipe {
        id: "fluid_pipe",
        bench: "baf2:machine_bench",
        tab: "Fluides",
        output_item: "baf2:fluid_pipe",
        output_count: 8,
        label: "Fluid Pipe",
        ingredients: &[("baf2:iron_plate", 2), ("minecraft:glass", 1)],
        min_tier: 11,
    },
    BenchRecipe {
        id: "fluid_tank",
        bench: "baf2:machine_bench",
        tab: "Fluides",
        output_item: "baf2:fluid_tank",
        output_count: 1,
        label: "Fluid Tank",
        ingredients: &[("minecraft:glass", 4), ("baf2:iron_plate", 2), ("baf2:steel_bar", 1)],
        min_tier: 11,
    },
    BenchRecipe {
        id: "centrifuge",
        bench: "baf2:machine_bench",
        tab: "Fluides",
        output_item: "baf2:centrifuge",
        output_count: 1,
        label: "Centrifuge",
        ingredients: &[
            ("baf2:machine_hull", 2),
            ("baf2:motor", 2),
            ("baf2:steel_bar", 4),
            ("baf2:logic_board", 2),
        ],
        min_tier: 11,
    },
    BenchRecipe {
        id: "coolant_mixer",
        bench: "baf2:machine_bench",
        tab: "Fluides",
        output_item: "baf2:coolant_mixer",
        output_count: 1,
        label: "Coolant Mixer",
        ingredients: &[
            ("baf2:machine_hull", 2),
            ("minecraft:glass", 4),
            ("baf2:motor", 2),
            ("baf2:logic_board", 2),
        ],
        min_tier: 13,
    },
    // ==================== PARTS BENCH ====================
    BenchRecipe {
        id: "motor",
        bench: "baf2:parts_bench",
        tab: "Composants",
        output_item: "baf2:motor",
        output_count: 1,
        label: "Motor",
        ingredients: &[
            ("baf2:iron_plate", 2),
            ("baf2:copper_wire", 6),
            ("minecraft:iron_ingot", 1),
        ],
        min_tier: 2,
    },
    BenchRecipe {
        id: "logic_board",
        bench: "baf2:parts_bench",
        tab: "Composants",
        output_item: "baf2:logic_board",
        output_count: 1,
        label: "Logic Board",
        ingredients: &[
            ("baf2:gold_plate", 1),
            ("baf2:copper_wire", 6),
            ("minecraft:glass", 1),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "machine_hull",
        bench: "baf2:parts_bench",
        tab: "Composants",
        output_item: "baf2:machine_hull",
        output_count: 1,
        label: "Machine Hull",
        ingredients: &[("baf2:steel_bar", 4), ("baf2:iron_plate", 2)],
        min_tier: 3,
    },
    BenchRecipe {
        id: "power_coupler",
        bench: "baf2:parts_bench",
        tab: "Composants",
        output_item: "baf2:power_coupler",
        output_count: 1,
        label: "Power Coupler",
        ingredients: &[
            ("baf2:logic_board", 1),
            ("baf2:copper_wire", 4),
            ("baf2:iron_plate", 2),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "voltite_cell",
        bench: "baf2:parts_bench",
        tab: "Energie",
        output_item: "baf2:voltite_cell",
        output_count: 1,
        label: "Voltite Cell",
        ingredients: &[
            ("baf2:voltite_dust", 2),
            ("baf2:steel_bar", 1),
            ("baf2:copper_wire", 4),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "star_alloy",
        bench: "baf2:parts_bench",
        tab: "Stellaire",
        output_item: "baf2:star_alloy",
        output_count: 1,
        label: "Star Alloy",
        ingredients: &[
            ("baf2:moonstone_dust", 1),
            ("baf2:steel_bar", 2),
            ("baf2:voltite_cell", 1),
        ],
        min_tier: 5,
    },
    BenchRecipe {
        id: "comet_core",
        bench: "baf2:parts_bench",
        tab: "Stellaire",
        output_item: "baf2:comet_core",
        output_count: 1,
        label: "Comet Core",
        ingredients: &[("baf2:comet_shard", 8)],
        min_tier: 5,
    },
    BenchRecipe {
        id: "starframe",
        bench: "baf2:parts_bench",
        tab: "Stellaire",
        output_item: "baf2:starframe",
        output_count: 1,
        label: "Starframe",
        ingredients: &[("baf2:star_alloy", 4), ("baf2:machine_hull", 2)],
        min_tier: 10,
    },
    BenchRecipe {
        id: "containment_plate",
        bench: "baf2:parts_bench",
        tab: "Atomique",
        output_item: "baf2:containment_plate",
        output_count: 2,
        label: "Containment Plate",
        ingredients: &[("baf2:steel_bar", 2), ("baf2:star_alloy", 1)],
        min_tier: 11,
    },
    BenchRecipe {
        id: "graphite_rod",
        bench: "baf2:parts_bench",
        tab: "Atomique",
        output_item: "baf2:graphite_rod",
        output_count: 1,
        label: "Graphite Rod",
        ingredients: &[("baf2:graphite", 4), ("baf2:steel_bar", 2)],
        min_tier: 12,
    },
    // ==================== TOOL BENCH (15 VERBATIM) ====================
    BenchRecipe {
        id: "recall_beacon",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:recall_beacon",
        output_count: 1,
        label: "Recall Beacon",
        ingredients: &[("minecraft:oak_log", 2), ("minecraft:iron_ingot", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "wrench",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:wrench",
        output_count: 1,
        label: "Wrench",
        ingredients: &[("minecraft:iron_ingot", 3)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "iron_hammer",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:iron_hammer",
        output_count: 1,
        label: "Iron Hammer",
        ingredients: &[("minecraft:oak_log", 2), ("minecraft:iron_ingot", 6)],
        min_tier: 2,
    },
    // The keys of the locked chests of the Wild (`docs/WORLDS.md`, D-25): also found there.
    BenchRecipe {
        id: "wilds_key_iron",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:wilds_key_iron",
        output_count: 1,
        label: "Clé de fer",
        ingredients: &[("baf2:iron_plate", 2), ("minecraft:gold_ingot", 1)],
        min_tier: 2,
    },
    BenchRecipe {
        id: "wilds_key_volt",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:wilds_key_volt",
        output_count: 1,
        label: "Passe voltaïque",
        ingredients: &[("baf2:logic_board", 1), ("baf2:steel_bar", 2), ("baf2:gold_plate", 1)],
        min_tier: 3,
    },
    BenchRecipe {
        id: "wilds_key_star",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:wilds_key_star",
        output_count: 1,
        label: "Sceau stellaire",
        ingredients: &[("baf2:star_alloy", 1), ("baf2:voltite_cell", 1), ("minecraft:diamond", 1)],
        min_tier: 5,
    },
    BenchRecipe {
        id: "ore_lens",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:ore_lens",
        output_count: 1,
        label: "Ore Lens",
        ingredients: &[
            ("minecraft:glass", 1),
            ("baf2:logic_board", 1),
            ("baf2:copper_wire", 2),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "vein_breaker",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:vein_breaker",
        output_count: 1,
        label: "Vein Breaker",
        ingredients: &[
            ("baf2:steel_bar", 2),
            ("baf2:motor", 2),
            ("baf2:logic_board", 1),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "arc_caster",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:arc_caster",
        output_count: 1,
        label: "Arc Caster",
        ingredients: &[
            ("baf2:steel_bar", 2),
            ("baf2:logic_board", 1),
            ("baf2:motor", 1),
            ("minecraft:glass", 1),
        ],
        min_tier: 3,
    },
    BenchRecipe {
        id: "homing_beacon",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:homing_beacon",
        output_count: 1,
        label: "Homing Beacon",
        ingredients: &[
            ("baf2:recall_beacon", 1),
            ("baf2:logic_board", 1),
            ("minecraft:gold_ingot", 2),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "pull_charm",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:pull_charm",
        output_count: 1,
        label: "Pull Charm",
        ingredients: &[
            ("baf2:iron_plate", 2),
            ("baf2:copper_wire", 4),
            ("baf2:logic_board", 1),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "sky_pack",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:sky_pack",
        output_count: 1,
        label: "Sky Pack",
        ingredients: &[
            ("baf2:steel_bar", 4),
            ("baf2:motor", 2),
            ("baf2:voltite_cell", 2),
            ("baf2:logic_board", 1),
        ],
        min_tier: 4,
    },
    BenchRecipe {
        id: "starbore_drill",
        bench: "baf2:tool_bench",
        tab: "Outils",
        output_item: "baf2:starbore_drill",
        output_count: 1,
        label: "Starbore Drill",
        ingredients: &[
            ("baf2:iron_hammer", 1),
            ("baf2:vein_breaker", 1),
            ("baf2:star_alloy", 4),
            ("baf2:voltite_cell", 2),
        ],
        min_tier: 5,
    },
    BenchRecipe {
        id: "voltplate_helmet",
        bench: "baf2:tool_bench",
        tab: "Armure",
        output_item: "baf2:voltplate_helmet",
        output_count: 1,
        label: "Voltplate Helmet",
        ingredients: &[
            ("baf2:steel_bar", 5),
            ("minecraft:glass", 1),
            ("baf2:voltite_cell", 1),
        ],
        min_tier: 5,
    },
    BenchRecipe {
        id: "voltplate_chestplate",
        bench: "baf2:tool_bench",
        tab: "Armure",
        output_item: "baf2:voltplate_chestplate",
        output_count: 1,
        label: "Voltplate Chestplate",
        ingredients: &[
            ("baf2:steel_bar", 8),
            ("baf2:logic_board", 1),
            ("baf2:star_alloy", 1),
            ("baf2:voltite_cell", 2),
        ],
        min_tier: 5,
    },
    BenchRecipe {
        id: "voltplate_gauntlets",
        bench: "baf2:tool_bench",
        tab: "Armure",
        output_item: "baf2:voltplate_gauntlets",
        output_count: 1,
        label: "Voltplate Gauntlets",
        ingredients: &[
            ("baf2:steel_bar", 4),
            ("baf2:motor", 1),
            ("baf2:voltite_cell", 1),
        ],
        min_tier: 5,
    },
    BenchRecipe {
        id: "voltplate_leggings",
        bench: "baf2:tool_bench",
        tab: "Armure",
        output_item: "baf2:voltplate_leggings",
        output_count: 1,
        label: "Voltplate Leggings",
        ingredients: &[
            ("baf2:steel_bar", 7),
            ("baf2:motor", 2),
            ("baf2:voltite_cell", 1),
        ],
        min_tier: 5,
    },
    BenchRecipe {
        id: "voltplate_boots",
        bench: "baf2:tool_bench",
        tab: "Armure",
        output_item: "baf2:voltplate_boots",
        output_count: 1,
        label: "Voltplate Boots",
        ingredients: &[
            ("baf2:steel_bar", 4),
            ("baf2:motor", 1),
            ("baf2:voltite_cell", 1),
        ],
        min_tier: 5,
    },
    // ==================== ATOMIC BENCH (14 RECIPES) ====================
    BenchRecipe {
        id: "battery_cell",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:battery_cell",
        output_count: 1,
        label: "Battery Cell",
        ingredients: &[
            ("baf2:voltite_cell", 1),
            ("baf2:containment_plate", 1),
            ("baf2:logic_board", 1),
        ],
        min_tier: 11,
    },
    BenchRecipe {
        id: "reactor_frame",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:reactor_frame",
        output_count: 4,
        label: "Reactor Frame",
        ingredients: &[("baf2:containment_plate", 1), ("baf2:steel_bar", 1)],
        min_tier: 12,
    },
    BenchRecipe {
        id: "reactor_glass",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:reactor_glass",
        output_count: 4,
        label: "Reactor Glass",
        ingredients: &[("minecraft:glass", 2), ("baf2:steel_bar", 1)],
        min_tier: 12,
    },
    BenchRecipe {
        id: "reactor_port",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:reactor_port",
        output_count: 1,
        label: "Reactor Port",
        ingredients: &[
            ("baf2:containment_plate", 2),
            ("baf2:motor", 1),
            ("baf2:logic_board", 1),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "graphite_block",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:graphite_block",
        output_count: 1,
        label: "Graphite Block",
        ingredients: &[("baf2:graphite", 4)],
        min_tier: 12,
    },
    BenchRecipe {
        id: "uranium_block",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:uranium_block",
        output_count: 1,
        label: "Uranium Block",
        ingredients: &[
            ("baf2:uranium_pellet", 4),
            ("baf2:containment_plate", 1),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "uranium_fuel_rod",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:uranium_fuel_rod",
        output_count: 1,
        label: "Uranium Fuel Rod",
        ingredients: &[
            ("baf2:uranium_pellet", 4),
            ("baf2:containment_plate", 2),
            ("baf2:graphite_rod", 1),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "atomic_bomb",
        bench: "baf2:atomic_bench",
        tab: "Endgame",
        output_item: "baf2:atomic_bomb",
        output_count: 1,
        label: "Atomic Bomb",
        ingredients: &[
            ("baf2:uranium_pellet", 4),
            ("baf2:containment_plate", 2),
            ("baf2:logic_board", 1),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "nova_helmet",
        bench: "baf2:atomic_bench",
        tab: "Nova",
        output_item: "baf2:nova_helmet",
        output_count: 1,
        label: "Nova Helmet",
        ingredients: &[
            ("baf2:voltplate_helmet", 1),
            ("baf2:isotope_shard", 2),
            ("baf2:nova_matter", 1),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "nova_chestplate",
        bench: "baf2:atomic_bench",
        tab: "Nova",
        output_item: "baf2:nova_chestplate",
        output_count: 1,
        label: "Nova Chestplate",
        ingredients: &[
            ("baf2:voltplate_chestplate", 1),
            ("baf2:isotope_shard", 4),
            ("baf2:nova_matter", 2),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "nova_gauntlets",
        bench: "baf2:atomic_bench",
        tab: "Nova",
        output_item: "baf2:nova_gauntlets",
        output_count: 1,
        label: "Nova Gauntlets",
        ingredients: &[
            ("baf2:voltplate_gauntlets", 1),
            ("baf2:isotope_shard", 2),
            ("baf2:nova_matter", 1),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "nova_leggings",
        bench: "baf2:atomic_bench",
        tab: "Nova",
        output_item: "baf2:nova_leggings",
        output_count: 1,
        label: "Nova Leggings",
        ingredients: &[
            ("baf2:voltplate_leggings", 1),
            ("baf2:isotope_shard", 3),
            ("baf2:nova_matter", 1),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "nova_boots",
        bench: "baf2:atomic_bench",
        tab: "Nova",
        output_item: "baf2:nova_boots",
        output_count: 1,
        label: "Nova Boots",
        ingredients: &[
            ("baf2:voltplate_boots", 1),
            ("baf2:nova_matter", 2),
            ("baf2:star_alloy", 4),
        ],
        min_tier: 15,
    },
    // ==================== MINEFACTORY TIERS 1..15 BENCH RECIPES ====================
    // Machine Bench — Atomic & Endgame Machines
    BenchRecipe {
        id: "condenser",
        bench: "baf2:machine_bench",
        tab: "Fluides",
        output_item: "baf2:condenser",
        output_count: 1,
        label: "Condenser",
        ingredients: &[
            ("baf2:machine_hull", 1),
            ("baf2:iron_plate", 4),
            ("minecraft:glass", 4),
            ("baf2:motor", 1),
        ],
        min_tier: 11,
    },
    BenchRecipe {
        id: "synthesizer",
        bench: "baf2:machine_bench",
        tab: "Atomique",
        output_item: "baf2:synthesizer",
        output_count: 1,
        label: "Synthesizer",
        ingredients: &[
            ("baf2:machine_hull", 1),
            ("baf2:logic_board", 2),
            ("minecraft:glass", 4),
            ("baf2:heat_exchanger", 1),
        ],
        min_tier: 11,
    },
    BenchRecipe {
        id: "mob_farm",
        bench: "baf2:machine_bench",
        tab: "Atomique",
        output_item: "baf2:mob_farm",
        output_count: 1,
        label: "Mob Farm",
        ingredients: &[
            ("baf2:machine_hull", 2),
            ("baf2:containment_plate", 4),
            ("baf2:logic_board", 2),
            ("baf2:star_alloy", 2),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "express_belt",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:express_belt",
        output_count: 4,
        label: "Express Belt",
        ingredients: &[
            ("baf2:fast_belt", 4),
            ("baf2:star_alloy", 1),
            ("baf2:motor", 1),
        ],
        min_tier: 13,
    },
    BenchRecipe {
        id: "fast_loader",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:fast_loader",
        output_count: 1,
        label: "Fast Belt Loader",
        ingredients: &[
            ("baf2:belt_loader", 1),
            ("baf2:motor", 1),
            ("baf2:logic_board", 1),
        ],
        min_tier: 13,
    },
    BenchRecipe {
        id: "express_loader",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:express_loader",
        output_count: 1,
        label: "Express Belt Loader",
        ingredients: &[
            ("baf2:fast_loader", 1),
            ("baf2:star_alloy", 2),
            ("baf2:logic_board", 1),
        ],
        min_tier: 13,
    },
    BenchRecipe {
        id: "dense_silo",
        bench: "baf2:machine_bench",
        tab: "Logistique",
        output_item: "baf2:dense_silo",
        output_count: 1,
        label: "Dense Silo",
        ingredients: &[
            ("baf2:storage_silo", 2),
            ("baf2:containment_plate", 4),
            ("baf2:star_alloy", 2),
        ],
        min_tier: 13,
    },
    BenchRecipe {
        id: "uranium_glass",
        bench: "baf2:machine_bench",
        tab: "Atomique",
        output_item: "baf2:uranium_glass",
        output_count: 4,
        label: "Uranium Glass",
        ingredients: &[("minecraft:glass", 4), ("baf2:uranium_grit", 2)],
        min_tier: 13,
    },
    BenchRecipe {
        id: "glow_lamp",
        bench: "baf2:machine_bench",
        tab: "Atomique",
        output_item: "baf2:glow_lamp",
        output_count: 2,
        label: "Glow Lamp",
        ingredients: &[("minecraft:glass", 2), ("baf2:glow_dust", 1), ("baf2:steel_bar", 1)],
        min_tier: 13,
    },
    BenchRecipe {
        id: "mb_collider",
        bench: "baf2:machine_bench",
        tab: "Endgame",
        output_item: "baf2:collider",
        output_count: 1,
        label: "Collider",
        ingredients: &[
            ("baf2:starframe", 4),
            ("baf2:containment_plate", 4),
            ("baf2:focus_lens", 2),
            ("baf2:comet_core", 2),
        ],
        min_tier: 14,
    },
    BenchRecipe {
        id: "laser",
        bench: "baf2:machine_bench",
        tab: "Endgame",
        output_item: "baf2:laser",
        output_count: 1,
        label: "Laser",
        ingredients: &[
            ("baf2:focus_lens", 1),
            ("baf2:star_alloy", 4),
            ("baf2:containment_plate", 2),
            ("baf2:logic_board", 2),
        ],
        min_tier: 14,
    },
    BenchRecipe {
        id: "wireless_terminal",
        bench: "baf2:machine_bench",
        tab: "Endgame",
        output_item: "baf2:wireless_terminal",
        output_count: 1,
        label: "Wireless Terminal",
        ingredients: &[
            ("baf2:logic_board", 4),
            ("baf2:star_alloy", 4),
            ("baf2:focus_lens", 1),
            ("baf2:machine_hull", 1),
        ],
        min_tier: 14,
    },
    // Parts Bench — Atomic Parts & Couplers
    BenchRecipe {
        id: "heat_exchanger",
        bench: "baf2:parts_bench",
        tab: "Atomique",
        output_item: "baf2:heat_exchanger",
        output_count: 1,
        label: "Heat Exchanger",
        ingredients: &[
            ("baf2:copper_wire", 4),
            ("baf2:iron_plate", 2),
            ("minecraft:glass", 1),
        ],
        min_tier: 11,
    },
    BenchRecipe {
        id: "advanced_coupler",
        bench: "baf2:parts_bench",
        tab: "Atomique",
        output_item: "baf2:advanced_coupler",
        output_count: 1,
        label: "Advanced Coupler",
        ingredients: &[
            ("baf2:power_coupler", 1),
            ("baf2:star_alloy", 1),
            ("baf2:logic_board", 2),
        ],
        min_tier: 13,
    },
    BenchRecipe {
        id: "focus_lens",
        bench: "baf2:parts_bench",
        tab: "Endgame",
        output_item: "baf2:focus_lens",
        output_count: 1,
        label: "Focus Lens",
        ingredients: &[
            ("minecraft:diamond", 3),
            ("baf2:moonstone", 2),
            ("minecraft:glass", 2),
            ("baf2:glow_dust", 1),
        ],
        min_tier: 14,
    },
    BenchRecipe {
        id: "nova_coupler",
        bench: "baf2:parts_bench",
        tab: "Nova",
        output_item: "baf2:nova_coupler",
        output_count: 1,
        label: "Nova Coupler",
        ingredients: &[
            ("baf2:nova_matter", 1),
            ("baf2:star_alloy", 2),
            ("baf2:logic_board", 1),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "relay_coil",
        bench: "baf2:parts_bench",
        tab: "Composants",
        output_item: "baf2:relay_coil",
        output_count: 1,
        label: "Relay Coil",
        ingredients: &[
            ("baf2:copper_wire", 8),
            ("baf2:iron_plate", 2),
            ("minecraft:gold_ingot", 1),
        ],
        min_tier: 2,
    },
    // Tool Bench — Atomic & Nova Tools/Gear
    BenchRecipe {
        id: "tb_jetpack",
        bench: "baf2:tool_bench",
        tab: "Atomique",
        output_item: "baf2:jetpack",
        output_count: 1,
        label: "Jetpack",
        ingredients: &[
            ("baf2:sky_pack", 1),
            ("baf2:star_alloy", 4),
            ("baf2:containment_plate", 2),
            ("baf2:voltite_cell", 2),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "mob_cage",
        bench: "baf2:tool_bench",
        tab: "Atomique",
        output_item: "baf2:mob_cage",
        output_count: 1,
        label: "Mob Cage",
        ingredients: &[("baf2:steel_bar", 4), ("baf2:iron_plate", 2)],
        min_tier: 12,
    },
    BenchRecipe {
        id: "comet_beacon",
        bench: "baf2:tool_bench",
        tab: "Endgame",
        output_item: "baf2:comet_beacon",
        output_count: 1,
        label: "Comet Beacon",
        ingredients: &[
            ("baf2:star_alloy", 4),
            ("baf2:focus_lens", 1),
            ("baf2:glow_dust", 2),
        ],
        min_tier: 14,
    },
    BenchRecipe {
        id: "nova_blade",
        bench: "baf2:tool_bench",
        tab: "Nova",
        output_item: "baf2:nova_blade",
        output_count: 1,
        label: "Nova Blade",
        ingredients: &[
            ("baf2:nova_matter", 2),
            ("baf2:star_alloy", 4),
            ("baf2:focus_lens", 1),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "nova_jetpack",
        bench: "baf2:tool_bench",
        tab: "Nova",
        output_item: "baf2:nova_jetpack",
        output_count: 1,
        label: "Nova Jetpack",
        ingredients: &[
            ("baf2:jetpack", 1),
            ("baf2:nova_matter", 2),
            ("baf2:starframe", 2),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "nova_multitool",
        bench: "baf2:tool_bench",
        tab: "Nova",
        output_item: "baf2:nova_multitool",
        output_count: 1,
        label: "Nova Multitool",
        ingredients: &[
            ("baf2:starbore_drill", 1),
            ("baf2:nova_matter", 2),
            ("baf2:star_alloy", 4),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "pocket_terminal",
        bench: "baf2:tool_bench",
        tab: "Nova",
        output_item: "baf2:pocket_terminal",
        output_count: 1,
        label: "Pocket Terminal",
        ingredients: &[
            ("baf2:wireless_terminal", 1),
            ("baf2:nova_matter", 1),
            ("baf2:logic_board", 2),
        ],
        min_tier: 15,
    },
    BenchRecipe {
        id: "nova_wrench",
        bench: "baf2:tool_bench",
        tab: "Nova",
        output_item: "baf2:nova_wrench",
        output_count: 1,
        label: "Nova Wrench",
        ingredients: &[
            ("baf2:wrench", 1),
            ("baf2:nova_matter", 1),
            ("baf2:star_alloy", 2),
        ],
        min_tier: 15,
    },
    // Atomic Bench — Minefactory Nuclear Interior & Explosives
    BenchRecipe {
        id: "fuel_rod",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:fuel_rod",
        output_count: 1,
        label: "Fuel Rod",
        ingredients: &[
            ("baf2:uranium_pellet", 1),
            ("baf2:graphite", 1),
            ("baf2:steel_bar", 2),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "coolant_channel",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:coolant_channel",
        output_count: 1,
        label: "Coolant Channel",
        ingredients: &[("baf2:heat_exchanger", 1), ("baf2:steel_bar", 1)],
        min_tier: 12,
    },
    BenchRecipe {
        id: "reactor_blueprint",
        bench: "baf2:atomic_bench",
        tab: "Reacteur",
        output_item: "baf2:reactor_blueprint",
        output_count: 1,
        label: "Reactor Blueprint",
        ingredients: &[
            ("baf2:reactor_frame", 2),
            ("baf2:logic_board", 2),
            ("baf2:containment_plate", 2),
        ],
        min_tier: 12,
    },
    BenchRecipe {
        id: "nova_bomb",
        bench: "baf2:atomic_bench",
        tab: "Nova",
        output_item: "baf2:nova_bomb",
        output_count: 1,
        label: "Nova Bomb",
        ingredients: &[
            ("baf2:atomic_bomb", 1),
            ("baf2:nova_matter", 2),
            ("baf2:plutonium_pellet", 2),
        ],
        min_tier: 15,
    },
    // Construction kit, deliberately outside the automated assembler target list.
    BenchRecipe {
        id: "workshop_floor",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_floor",
        output_count: 8,
        label: "Riveted Floor",
        ingredients: &[("minecraft:iron_ingot", 1), ("minecraft:cobblestone", 4)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "workshop_pillar",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_pillar",
        output_count: 4,
        label: "Iron Pillar",
        ingredients: &[("minecraft:iron_ingot", 2), ("minecraft:cobblestone", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "workshop_brace",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_brace",
        output_count: 4,
        label: "Cross Brace",
        ingredients: &[("minecraft:iron_ingot", 1), ("minecraft:oak_planks", 4)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "workshop_grate",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_grate",
        output_count: 4,
        label: "Walkway Grating",
        ingredients: &[("minecraft:iron_ingot", 2)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "workshop_stripes",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_stripes",
        output_count: 8,
        label: "Hazard Stripes",
        ingredients: &[("minecraft:coal", 1), ("minecraft:cobblestone", 4), ("minecraft:iron_ingot", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "workshop_light",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_light",
        output_count: 2,
        label: "Workshop Light",
        ingredients: &[("minecraft:torch", 2), ("minecraft:glass", 1), ("minecraft:iron_ingot", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "workshop_vent",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_vent",
        output_count: 4,
        label: "Service Vent",
        ingredients: &[("minecraft:iron_ingot", 2), ("minecraft:cobblestone", 1)],
        min_tier: 1,
    },
    BenchRecipe {
        id: "workshop_glass",
        bench: "baf2:machine_bench",
        tab: "Atelier",
        output_item: "baf2:workshop_glass",
        output_count: 4,
        label: "Framed Glass",
        ingredients: &[("minecraft:glass", 4), ("minecraft:iron_ingot", 1)],
        min_tier: 1,
    },
    // Simple Tool Bench repair recipes (1 worn piece + 1 tier ingot/alloy; placed AFTER craft recipes
    // so `BENCH_RECIPES.iter().find(|r| r.output_item == id)` always resolves the primary craft recipe!)
    BenchRecipe {
        id: "repair_iron_hammer",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:iron_hammer",
        output_count: 1,
        label: "Réparer Marteau en Fer",
        ingredients: &[("baf2:iron_hammer", 1), ("minecraft:iron_ingot", 1)],
        min_tier: 2,
    },
    BenchRecipe {
        id: "repair_vein_breaker",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:vein_breaker",
        output_count: 1,
        label: "Réparer Briseur de Filon",
        ingredients: &[("baf2:vein_breaker", 1), ("baf2:steel_bar", 1)],
        min_tier: 3,
    },
    BenchRecipe {
        id: "repair_voltplate_helmet",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:voltplate_helmet",
        output_count: 1,
        label: "Réparer Casque Voltplate",
        ingredients: &[("baf2:voltplate_helmet", 1), ("baf2:voltite_cell", 1)],
        min_tier: 4,
    },
    BenchRecipe {
        id: "repair_voltplate_chestplate",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:voltplate_chestplate",
        output_count: 1,
        label: "Réparer Plastron Voltplate",
        ingredients: &[("baf2:voltplate_chestplate", 1), ("baf2:voltite_cell", 1)],
        min_tier: 4,
    },
    BenchRecipe {
        id: "repair_voltplate_leggings",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:voltplate_leggings",
        output_count: 1,
        label: "Réparer Jambières Voltplate",
        ingredients: &[("baf2:voltplate_leggings", 1), ("baf2:voltite_cell", 1)],
        min_tier: 4,
    },
    BenchRecipe {
        id: "repair_voltplate_boots",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:voltplate_boots",
        output_count: 1,
        label: "Réparer Bottes Voltplate",
        ingredients: &[("baf2:voltplate_boots", 1), ("baf2:voltite_cell", 1)],
        min_tier: 4,
    },
    BenchRecipe {
        id: "repair_starbore_drill",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:starbore_drill",
        output_count: 1,
        label: "Réparer Foreuse Stellaire",
        ingredients: &[("baf2:starbore_drill", 1), ("baf2:star_alloy", 1)],
        min_tier: 5,
    },
    BenchRecipe {
        id: "repair_nova_multitool",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:nova_multitool",
        output_count: 1,
        label: "Réparer Multi-Outil Nova",
        ingredients: &[("baf2:nova_multitool", 1), ("baf2:star_alloy", 1)],
        min_tier: 15,
    },
    BenchRecipe {
        id: "repair_nova_blade",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:nova_blade",
        output_count: 1,
        label: "Réparer Lame Nova",
        ingredients: &[("baf2:nova_blade", 1), ("baf2:star_alloy", 1)],
        min_tier: 15,
    },
    BenchRecipe {
        id: "repair_nova_helmet",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:nova_helmet",
        output_count: 1,
        label: "Réparer Casque Nova",
        ingredients: &[("baf2:nova_helmet", 1), ("baf2:star_alloy", 1)],
        min_tier: 15,
    },
    BenchRecipe {
        id: "repair_nova_chestplate",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:nova_chestplate",
        output_count: 1,
        label: "Réparer Plastron Nova",
        ingredients: &[("baf2:nova_chestplate", 1), ("baf2:star_alloy", 1)],
        min_tier: 15,
    },
    BenchRecipe {
        id: "repair_nova_leggings",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:nova_leggings",
        output_count: 1,
        label: "Réparer Jambières Nova",
        ingredients: &[("baf2:nova_leggings", 1), ("baf2:star_alloy", 1)],
        min_tier: 15,
    },
    BenchRecipe {
        id: "repair_nova_boots",
        bench: "baf2:tool_bench",
        tab: "Réparation",
        output_item: "baf2:nova_boots",
        output_count: 1,
        label: "Réparer Bottes Nova",
        ingredients: &[("baf2:nova_boots", 1), ("baf2:star_alloy", 1)],
        min_tier: 15,
    },
];

pub fn recipes_for_bench(bench_id: &str) -> Vec<&'static BenchRecipe> {
    BENCH_RECIPES.iter().filter(|r| r.bench == bench_id).collect()
}

pub fn recipes_for_bench_unlocked(bench_id: &str, max_tier: u32) -> Vec<&'static BenchRecipe> {
    let cap = max_tier.max(1);
    BENCH_RECIPES
        .iter()
        .filter(|r| r.bench == bench_id && r.min_tier <= cap)
        .collect()
}

pub fn locked_recipe_summary(bench_id: &str, max_tier: u32) -> (usize, Option<u32>) {
    let cap = max_tier.max(1);
    let mut count = 0usize;
    let mut next_tier: Option<u32> = None;
    for r in BENCH_RECIPES.iter().filter(|r| r.bench == bench_id && r.min_tier > cap) {
        count += 1;
        next_tier = Some(match next_tier {
            Some(cur) => cur.min(r.min_tier),
            None => r.min_tier,
        });
    }
    (count, next_tier)
}

pub fn find_recipe(bench_id: &str, recipe_id: &str) -> Option<&'static BenchRecipe> {
    BENCH_RECIPES
        .iter()
        .find(|r| r.bench == bench_id && r.id == recipe_id)
}

/// All 30 Minefactory Assembler target recipes with exact tier unlocks (`1..=15`).
pub const ASSEMBLER_TARGET_SPECS: &[(&str, u32)] = &[
    ("baf2:conveyor_belt", 1),
    ("baf2:motor", 2),
    ("baf2:splitter", 2),
    ("baf2:belt_lift", 2),
    ("baf2:belt_drop", 2),
    ("baf2:logic_board", 3),
    ("baf2:machine_hull", 3),
    ("baf2:power_coupler", 3),
    ("baf2:sorting_gate", 3),
    ("baf2:belt_loader", 3),
    ("baf2:voltite_cell", 4),
    ("baf2:fast_belt", 4),
    ("baf2:star_alloy", 5),
    ("baf2:comet_core", 5),
    ("baf2:belt_tunnel", 6),
    ("baf2:starframe", 10),
    ("baf2:fluid_pipe", 11),
    ("baf2:fluid_tank", 11),
    ("baf2:heat_exchanger", 11),
    ("baf2:containment_plate", 11),
    ("baf2:battery_cell", 11),
    ("baf2:graphite_block", 12),
    ("baf2:fuel_rod", 12),
    ("baf2:coolant_channel", 12),
    ("baf2:reactor_frame", 12),
    ("baf2:reactor_glass", 12),
    ("baf2:reactor_port", 12),
    ("baf2:advanced_coupler", 13),
    ("baf2:focus_lens", 14),
    ("baf2:nova_coupler", 15),
];

pub fn assembler_targets_unlocked(max_tier: u32) -> Vec<&'static str> {
    let cap = max_tier.max(1);
    ASSEMBLER_TARGET_SPECS
        .iter()
        .filter(|&&(_, t)| t <= cap)
        .map(|&(id, _)| id)
        .collect()
}

/// All 30 Minefactory Assembler targets.
pub const ASSEMBLER_TARGETS: &[&str] = &[
    "baf2:conveyor_belt",
    "baf2:motor",
    "baf2:splitter",
    "baf2:belt_lift",
    "baf2:belt_drop",
    "baf2:logic_board",
    "baf2:machine_hull",
    "baf2:power_coupler",
    "baf2:sorting_gate",
    "baf2:belt_loader",
    "baf2:voltite_cell",
    "baf2:fast_belt",
    "baf2:star_alloy",
    "baf2:comet_core",
    "baf2:belt_tunnel",
    "baf2:starframe",
    "baf2:fluid_pipe",
    "baf2:fluid_tank",
    "baf2:heat_exchanger",
    "baf2:containment_plate",
    "baf2:battery_cell",
    "baf2:graphite_block",
    "baf2:fuel_rod",
    "baf2:coolant_channel",
    "baf2:reactor_frame",
    "baf2:reactor_glass",
    "baf2:reactor_port",
    "baf2:advanced_coupler",
    "baf2:focus_lens",
    "baf2:nova_coupler",
];

/// Curated quick-pick filter items for the Sorting Gate panel.
pub const SORTING_FILTER_PRESETS: &[&str] = &[
    "minecraft:raw_iron",
    "minecraft:raw_copper",
    "minecraft:raw_gold",
    "minecraft:coal",
    "minecraft:cobblestone",
    "minecraft:iron_ingot",
    "minecraft:copper_ingot",
    "minecraft:gold_ingot",
    "baf2:iron_grit",
    "baf2:copper_grit",
    "baf2:gold_grit",
    "baf2:iron_plate",
    "baf2:gold_plate",
    "baf2:copper_wire",
    "baf2:steel_bar",
    "baf2:motor",
    "baf2:logic_board",
    "baf2:voltite_dust",
    "baf2:uranium_pellet",
    "baf2:comet_shard",
];


/// The crusher changes product at Atomic 1. Both the grid and the guide read the same row.
pub fn visible_row(row: &MachineAccordionRow, tier: u32) -> MachineAccordionRow {
    if tier >= ATOMIC_PROCESSING_TIER && row.in_item == "minecraft:wheat_seeds" && row.out_item == "baf2:fertiliser" {
        MachineAccordionRow {
            out_item: "baf2:biomass",
            out_label: "Biomass",
            footnote: "Fertiliser before Atomic 1",
            ..*row
        }
    } else {
        *row
    }
}

#[test]
fn guide_matches_seed_processing() {
    let seeds = R_CRUSHER.iter().find(|r| r.in_item == "minecraft:wheat_seeds").unwrap();
    assert_eq!(visible_row(seeds, 10).out_item, "baf2:fertiliser");
    assert_eq!(visible_row(seeds, 11).out_item, "baf2:biomass");
    let row = R_RECYCLER_SEEDS.iter().find(|r| r.in_item == "baf2:deposit_seed_stone").unwrap();
    assert_eq!((row.out_item, row.out_count), ("minecraft:cobblestone", 8));
}
