//! Construction kit of the Wild (`docs/WORLDS.md`, D-22 to D-28).
//!
//! Three things, all without the engine so that every place of the Wild is built, drawn and
//! checked in a unit test:
//! - the *palette*: every block the Wild's generator may set, under a one-byte code;
//! - the [`Canvas`]: a small box of those codes a place is built in, then stamped in the world;
//! - the [`Mark`]s a place leaves for the server: its chests, guards, animals, levers and traps.

/// How a block of the palette behaves for a player who walks in the place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Nothing there.
    Air,
    /// A full obstacle one can stand on.
    Solid,
    /// No obstacle: a plant, a torch, a rail, a web.
    Deco,
    /// Water: one swims through it.
    Fluid,
    /// Lava: no way through, and nothing to stand on.
    Hazard,
    /// A fence, bars or a low wall: it joins its neighbours and one cannot step over it.
    Connect,
    /// Climbed, not walked through.
    Ladder,
    /// Half a block: one walks up it without jumping.
    Slab,
}

/// One block of the palette: what the engine sets, and how the previews draw it.
pub struct Spec {
    pub id: &'static str,
    pub props: &'static [(&'static str, &'static str)],
    /// Rough colour, for the pictures the tests draw.
    #[cfg(test)]
    pub rgb: u32,
    pub class: Class,
}

/// The cell of a [`Canvas`] that leaves the terrain as it is.
pub const KEEP: u8 = 0;
/// The cell of a [`Canvas`] that removes the terrain.
pub const AIR: u8 = 1;

macro_rules! palette {
    ($($name:ident: $id:literal, $props:expr, $rgb:literal, $class:ident;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms, dead_code)]
        #[repr(u8)]
        enum Index { KEEP_ = 0, AIR_ = 1, $($name,)* }
        // A palette is a vocabulary: a place may come to use any of its blocks.
        $(#[allow(dead_code)] pub const $name: u8 = Index::$name as u8;)*
        /// Every block of the palette, by code.
        pub static SPECS: &[Spec] = &[
            Spec { id: "minecraft:air", props: &[], #[cfg(test)] rgb: 0, class: Class::Air },
            Spec { id: "minecraft:air", props: &[], #[cfg(test)] rgb: 0, class: Class::Air },
            $(Spec { id: $id, props: &$props, #[cfg(test)] rgb: $rgb, class: Class::$class },)*
        ];
    };
}

const NONE: [(&str, &str); 0] = [];

palette! {
    // ---- ground
    BEDROCK: "minecraft:bedrock", NONE, 0x303030, Solid;
    STONE: "minecraft:stone", NONE, 0x7d7d7d, Solid;
    COBBLE: "minecraft:cobblestone", NONE, 0x737373, Solid;
    MOSSY_COBBLE: "minecraft:mossy_cobblestone", NONE, 0x62785a, Solid;
    ANDESITE: "minecraft:andesite", NONE, 0x88888a, Solid;
    DIORITE: "minecraft:diorite", NONE, 0xbdbcbd, Solid;
    GRANITE: "minecraft:granite", NONE, 0x956756, Solid;
    DEEPSLATE: "minecraft:deepslate", NONE, 0x505054, Solid;
    COBBLED_DEEPSLATE: "minecraft:cobbled_deepslate", NONE, 0x4d4d51, Solid;
    TUFF: "minecraft:tuff", NONE, 0x6c6d66, Solid;
    CALCITE: "minecraft:calcite", NONE, 0xdfe0dc, Solid;
    DRIPSTONE: "minecraft:dripstone_block", NONE, 0x866b5c, Solid;
    GRAVEL: "minecraft:gravel", NONE, 0x837f7e, Solid;
    DIRT: "minecraft:dirt", NONE, 0x866043, Solid;
    COARSE_DIRT: "minecraft:coarse_dirt", NONE, 0x77553b, Solid;
    ROOTED_DIRT: "minecraft:rooted_dirt", NONE, 0x906750, Solid;
    PODZOL: "minecraft:podzol", NONE, 0x5b3f18, Solid;
    GRASS: "minecraft:grass_block", NONE, 0x6aa84f, Solid;
    MOSS: "minecraft:moss_block", NONE, 0x596d2d, Solid;
    MUD: "minecraft:mud", NONE, 0x3c393c, Solid;
    PACKED_MUD: "minecraft:packed_mud", NONE, 0x8e6a4f, Solid;
    CLAY: "minecraft:clay", NONE, 0xa0a6b3, Solid;
    SAND: "minecraft:sand", NONE, 0xdbcfa3, Solid;
    RED_SAND: "minecraft:red_sand", NONE, 0xbe6621, Solid;
    SANDSTONE: "minecraft:sandstone", NONE, 0xd8cb9b, Solid;
    SMOOTH_SANDSTONE: "minecraft:smooth_sandstone", NONE, 0xdfd6aa, Solid;
    RED_SANDSTONE: "minecraft:red_sandstone", NONE, 0xba631d, Solid;
    TERRACOTTA: "minecraft:terracotta", NONE, 0x985e43, Solid;
    WHITE_TERRACOTTA: "minecraft:white_terracotta", NONE, 0xd1b2a1, Solid;
    ORANGE_TERRACOTTA: "minecraft:orange_terracotta", NONE, 0xa15325, Solid;
    YELLOW_TERRACOTTA: "minecraft:yellow_terracotta", NONE, 0xba8523, Solid;
    RED_TERRACOTTA: "minecraft:red_terracotta", NONE, 0x8f3d2e, Solid;
    BROWN_TERRACOTTA: "minecraft:brown_terracotta", NONE, 0x4d3323, Solid;
    LIGHT_GRAY_TERRACOTTA: "minecraft:light_gray_terracotta", NONE, 0x876a61, Solid;
    SNOW: "minecraft:snow_block", NONE, 0xf9fefe, Solid;
    PACKED_ICE: "minecraft:packed_ice", NONE, 0x8db4fa, Solid;
    BLUE_ICE: "minecraft:blue_ice", NONE, 0x74a7fd, Solid;
    BASALT: "minecraft:basalt", NONE, 0x49484e, Solid;
    SMOOTH_BASALT: "minecraft:smooth_basalt", NONE, 0x48484e, Solid;
    BLACKSTONE: "minecraft:blackstone", NONE, 0x2a2329, Solid;
    MAGMA: "minecraft:magma_block", NONE, 0x8e3f1f, Solid;
    OBSIDIAN: "minecraft:obsidian", NONE, 0x0f0a18, Solid;
    CRYING_OBSIDIAN: "minecraft:crying_obsidian", NONE, 0x200a3c, Solid;
    NETHERRACK: "minecraft:netherrack", NONE, 0x612626, Solid;
    END_STONE: "minecraft:end_stone", NONE, 0xdbde9e, Solid;
    END_BRICKS: "minecraft:end_stone_bricks", NONE, 0xdae0a2, Solid;
    PURPUR: "minecraft:purpur_block", NONE, 0xa97da9, Solid;
    AMETHYST: "minecraft:amethyst_block", NONE, 0x8561c2, Solid;
    QUARTZ: "minecraft:quartz_block", NONE, 0xebe5de, Solid;
    BONE: "minecraft:bone_block", NONE, 0xd1ceb3, Solid;
    WATER: "minecraft:water", NONE, 0x3f76e4, Fluid;
    LAVA: "minecraft:lava", NONE, 0xe06a10, Hazard;
    // ---- built stone
    STONE_BRICKS: "minecraft:stone_bricks", NONE, 0x7a797a, Solid;
    MOSSY_BRICKS: "minecraft:mossy_stone_bricks", NONE, 0x737969, Solid;
    CRACKED_BRICKS: "minecraft:cracked_stone_bricks", NONE, 0x767576, Solid;
    CHISELED_BRICKS: "minecraft:chiseled_stone_bricks", NONE, 0x777677, Solid;
    SMOOTH_STONE: "minecraft:smooth_stone", NONE, 0x9e9e9e, Solid;
    POLISHED_ANDESITE: "minecraft:polished_andesite", NONE, 0x848786, Solid;
    DEEPSLATE_BRICKS: "minecraft:deepslate_bricks", NONE, 0x464647, Solid;
    DEEPSLATE_TILES: "minecraft:deepslate_tiles", NONE, 0x363637, Solid;
    POLISHED_DEEPSLATE: "minecraft:polished_deepslate", NONE, 0x484849, Solid;
    POLISHED_BLACKSTONE: "minecraft:polished_blackstone", NONE, 0x353038, Solid;
    BLACKSTONE_BRICKS: "minecraft:polished_blackstone_bricks", NONE, 0x302a31, Solid;
    GILDED_BLACKSTONE: "minecraft:gilded_blackstone", NONE, 0x372a26, Solid;
    BRICKS: "minecraft:bricks", NONE, 0x966153, Solid;
    MUD_BRICKS: "minecraft:mud_bricks", NONE, 0x89674f, Solid;
    CUT_SANDSTONE: "minecraft:cut_sandstone", NONE, 0xd9cea0, Solid;
    TUFF_BRICKS: "minecraft:tuff_bricks", NONE, 0x62665f, Solid;
    STONE_SLAB: "minecraft:stone_brick_slab", NONE, 0x7a797a, Slab;
    SMOOTH_SLAB: "minecraft:smooth_stone_slab", NONE, 0x9e9e9e, Slab;
    DEEPSLATE_SLAB: "minecraft:deepslate_brick_slab", NONE, 0x464647, Slab;
    COBBLE_WALL: "minecraft:cobblestone_wall", NONE, 0x737373, Connect;
    // ---- metal, glass, light
    IRON_BLOCK: "minecraft:iron_block", NONE, 0xdcdcdc, Solid;
    GOLD_BLOCK: "minecraft:gold_block", NONE, 0xf6d03d, Solid;
    COPPER_BLOCK: "minecraft:copper_block", NONE, 0xc06b50, Solid;
    CUT_COPPER: "minecraft:cut_copper", NONE, 0xbf6a50, Solid;
    EXPOSED_COPPER: "minecraft:exposed_copper", NONE, 0xa17d67, Solid;
    WEATHERED_COPPER: "minecraft:weathered_copper", NONE, 0x6c996e, Solid;
    OXIDIZED_COPPER: "minecraft:oxidized_copper", NONE, 0x52a284, Solid;
    COAL_BLOCK: "minecraft:coal_block", NONE, 0x101010, Solid;
    RAW_IRON_BLOCK: "minecraft:raw_iron_block", NONE, 0xa6876b, Solid;
    IRON_BARS: "minecraft:iron_bars", NONE, 0x888a88, Connect;
    GLASS: "minecraft:glass", NONE, 0xc0e8f0, Solid;
    TINTED_GLASS: "minecraft:tinted_glass", NONE, 0x2c262f, Solid;
    LANTERN: "minecraft:lantern", NONE, 0xf2c15c, Deco;
    HANGING_LANTERN: "minecraft:lantern", [("hanging", "true")], 0xf2c15c, Deco;
    SOUL_LANTERN: "minecraft:soul_lantern", NONE, 0x4fd0e0, Deco;
    TORCH: "minecraft:torch", NONE, 0xffd860, Deco;
    GLOWSTONE: "minecraft:glowstone", NONE, 0xab8354, Solid;
    SEA_LANTERN: "minecraft:sea_lantern", NONE, 0xacc8be, Solid;
    SHROOMLIGHT: "minecraft:shroomlight", NONE, 0xf09246, Solid;
    FROGLIGHT: "minecraft:ochre_froglight", NONE, 0xf7e8a3, Solid;
    REDSTONE_LAMP: "minecraft:redstone_lamp", NONE, 0x5f381e, Solid;
    REDSTONE_BLOCK: "minecraft:redstone_block", NONE, 0xaf1805, Solid;
    // ---- wood
    OAK_LOG: "minecraft:oak_log", NONE, 0x6d5532, Solid;
    SPRUCE_LOG: "minecraft:spruce_log", NONE, 0x3a2510, Solid;
    DARK_OAK_LOG: "minecraft:dark_oak_log", NONE, 0x3c2e1a, Solid;
    DARK_OAK_LOG_X: "minecraft:dark_oak_log", [("axis", "x")], 0x3c2e1a, Solid;
    DARK_OAK_LOG_Z: "minecraft:dark_oak_log", [("axis", "z")], 0x3c2e1a, Solid;
    MANGROVE_LOG: "minecraft:mangrove_log", NONE, 0x544229, Solid;
    MANGROVE_ROOTS: "minecraft:mangrove_roots", NONE, 0x4a3b26, Solid;
    STRIPPED_OAK: "minecraft:stripped_oak_log", NONE, 0xb19056, Solid;
    STRIPPED_OAK_X: "minecraft:stripped_oak_log", [("axis", "x")], 0xb19056, Solid;
    STRIPPED_OAK_Z: "minecraft:stripped_oak_log", [("axis", "z")], 0xb19056, Solid;
    STRIPPED_DARK_OAK: "minecraft:stripped_dark_oak_log", NONE, 0x604c31, Solid;
    OAK_PLANKS: "minecraft:oak_planks", NONE, 0xa2824e, Solid;
    SPRUCE_PLANKS: "minecraft:spruce_planks", NONE, 0x725430, Solid;
    DARK_OAK_PLANKS: "minecraft:dark_oak_planks", NONE, 0x422b14, Solid;
    OAK_SLAB: "minecraft:oak_slab", NONE, 0xa2824e, Slab;
    SPRUCE_SLAB: "minecraft:spruce_slab", NONE, 0x725430, Slab;
    OAK_FENCE: "minecraft:oak_fence", NONE, 0xa2824e, Connect;
    SPRUCE_FENCE: "minecraft:spruce_fence", NONE, 0x725430, Connect;
    DARK_OAK_FENCE: "minecraft:dark_oak_fence", NONE, 0x422b14, Connect;
    LADDER_N: "minecraft:ladder", [("facing", "north")], 0x8f6d3a, Ladder;
    LADDER_E: "minecraft:ladder", [("facing", "east")], 0x8f6d3a, Ladder;
    LADDER_S: "minecraft:ladder", [("facing", "south")], 0x8f6d3a, Ladder;
    LADDER_W: "minecraft:ladder", [("facing", "west")], 0x8f6d3a, Ladder;
    OAK_LEAVES: "minecraft:oak_leaves", [("persistent", "true")], 0x3c7a28, Solid;
    SPRUCE_LEAVES: "minecraft:spruce_leaves", [("persistent", "true")], 0x2e522e, Solid;
    DARK_OAK_LEAVES: "minecraft:dark_oak_leaves", [("persistent", "true")], 0x2a5a1e, Solid;
    MANGROVE_LEAVES: "minecraft:mangrove_leaves", [("persistent", "true")], 0x4a7a22, Solid;
    AZALEA_LEAVES: "minecraft:flowering_azalea_leaves", [("persistent", "true")], 0x6a7c3c, Solid;
    BOOKSHELF: "minecraft:bookshelf", NONE, 0x755e3b, Solid;
    CRAFTING_TABLE: "minecraft:crafting_table", NONE, 0x805a32, Solid;
    SMITHING_TABLE: "minecraft:smithing_table", NONE, 0x393a46, Solid;
    CARTOGRAPHY_TABLE: "minecraft:cartography_table", NONE, 0x675743, Solid;
    COMPOSTER: "minecraft:composter", NONE, 0x70461e, Solid;
    HAY: "minecraft:hay_block", NONE, 0xa68b0c, Solid;
    // ---- colours
    WHITE_WOOL: "minecraft:white_wool", NONE, 0xeaeced, Solid;
    RED_WOOL: "minecraft:red_wool", NONE, 0xa12722, Solid;
    YELLOW_WOOL: "minecraft:yellow_wool", NONE, 0xf9c627, Solid;
    BLUE_WOOL: "minecraft:blue_wool", NONE, 0x35399d, Solid;
    GREEN_WOOL: "minecraft:green_wool", NONE, 0x546d1b, Solid;
    BROWN_WOOL: "minecraft:brown_wool", NONE, 0x724728, Solid;
    WHITE_CONCRETE: "minecraft:white_concrete", NONE, 0xcfd5d6, Solid;
    GRAY_CONCRETE: "minecraft:gray_concrete", NONE, 0x36393d, Solid;
    LIGHT_GRAY_CONCRETE: "minecraft:light_gray_concrete", NONE, 0x7d7d73, Solid;
    BLACK_CONCRETE: "minecraft:black_concrete", NONE, 0x080a0f, Solid;
    RED_CONCRETE: "minecraft:red_concrete", NONE, 0x8e2020, Solid;
    ORANGE_CONCRETE: "minecraft:orange_concrete", NONE, 0xe06100, Solid;
    YELLOW_CONCRETE: "minecraft:yellow_concrete", NONE, 0xf1af15, Solid;
    GREEN_CONCRETE: "minecraft:green_concrete", NONE, 0x495b24, Solid;
    BLUE_CONCRETE: "minecraft:blue_concrete", NONE, 0x2c2e8f, Solid;
    CYAN_CONCRETE: "minecraft:cyan_concrete", NONE, 0x157788, Solid;
    // ---- plants and small things
    SHORT_GRASS: "minecraft:short_grass", NONE, 0x7cbd6b, Deco;
    FERN: "minecraft:fern", NONE, 0x6cab5a, Deco;
    DEAD_BUSH: "minecraft:dead_bush", NONE, 0x6b4f29, Deco;
    POPPY: "minecraft:poppy", NONE, 0xd03020, Deco;
    DANDELION: "minecraft:dandelion", NONE, 0xf0d030, Deco;
    CORNFLOWER: "minecraft:cornflower", NONE, 0x466aeb, Deco;
    BROWN_MUSHROOM: "minecraft:brown_mushroom", NONE, 0x99745c, Deco;
    RED_MUSHROOM: "minecraft:red_mushroom", NONE, 0xd82a2a, Deco;
    RED_MUSHROOM_BLOCK: "minecraft:red_mushroom_block", NONE, 0xc82e2d, Solid;
    BROWN_MUSHROOM_BLOCK: "minecraft:brown_mushroom_block", NONE, 0x957051, Solid;
    MUSHROOM_STEM: "minecraft:mushroom_stem", NONE, 0xcbc4b9, Solid;
    CACTUS: "minecraft:cactus", NONE, 0x58812d, Solid;
    PUMPKIN: "minecraft:pumpkin", NONE, 0xc67618, Solid;
    MELON: "minecraft:melon", NONE, 0x72921e, Solid;
    LILY_PAD: "minecraft:lily_pad", NONE, 0x208030, Deco;
    FARMLAND: "minecraft:farmland", [("moisture", "7")], 0x513219, Solid;
    WHEAT: "minecraft:wheat", [("age", "7")], 0xdcbb65, Deco;
    CARROTS: "minecraft:carrots", [("age", "7")], 0xe08a20, Deco;
    POTATOES: "minecraft:potatoes", [("age", "7")], 0x8ac050, Deco;
    COBWEB: "minecraft:cobweb", NONE, 0xe4e9ea, Deco;
    RAIL_NS: "minecraft:rail", [("shape", "north_south")], 0x7a6a55, Deco;
    RAIL_EW: "minecraft:rail", [("shape", "east_west")], 0x7a6a55, Deco;
    LEVER: "minecraft:lever", [("face", "floor"), ("facing", "north")], 0x6a553a, Deco;
    AMETHYST_CLUSTER: "minecraft:amethyst_cluster", NONE, 0xa67ce0, Deco;
    // ---- resources (the nodes of `wilds_harvest`)
    COAL_ORE: "minecraft:coal_ore", NONE, 0x3a3a3a, Solid;
    IRON_ORE: "minecraft:iron_ore", NONE, 0xd8af93, Solid;
    COPPER_ORE: "minecraft:copper_ore", NONE, 0xe0734d, Solid;
    GOLD_ORE: "minecraft:gold_ore", NONE, 0xfcee4b, Solid;
    DIAMOND_ORE: "minecraft:diamond_ore", NONE, 0x4aedd9, Solid;
    VOLTITE_ORE: "baf2:voltite_ore", NONE, 0x40c8ff, Solid;
    URANIUM_ORE: "baf2:uranium_ore", NONE, 0x7cff3a, Solid;
    COMET_ORE: "baf2:comet_ore", NONE, 0xb060ff, Solid;
    COMET_HEART: "baf2:comet_heart", NONE, 0xff70e0, Solid;
    ISOTOPE_COMET: "baf2:isotope_comet_block", NONE, 0x9cffc0, Solid;
    DUSK_MOSS_STONE: "baf2:dusk_moss_stone", NONE, 0x4a6a7a, Solid;
    // ---- the Wild's own blocks
    CHEST_1: "baf2:wilds_chest_1", NONE, 0xb07a30, Solid;
    CHEST_2: "baf2:wilds_chest_2", NONE, 0xc8c8d0, Solid;
    CHEST_3: "baf2:wilds_chest_3", NONE, 0xffc830, Solid;
    CHEST_4: "baf2:wilds_chest_4", NONE, 0x30d8ff, Solid;
    CHEST_5: "baf2:wilds_chest_5", NONE, 0xff50ff, Solid;
    TABLET: "baf2:wilds_tablet", NONE, 0x70e0b0, Solid;
    DROP_PAD: "baf2:drop_pad", NONE, 0x20ffa0, Solid;
}

/// The chest block of a rank, from 1 to 5.
pub const fn chest_block(rank: u8) -> u8 {
    match rank {
        0 | 1 => CHEST_1,
        2 => CHEST_2,
        3 => CHEST_3,
        4 => CHEST_4,
        _ => CHEST_5,
    }
}

/// The rank of a chest block of the palette, if it is one.
#[cfg(test)]
pub const fn chest_rank(block: u8) -> Option<u8> {
    match block {
        CHEST_1 => Some(1),
        CHEST_2 => Some(2),
        CHEST_3 => Some(3),
        CHEST_4 => Some(4),
        CHEST_5 => Some(5),
        _ => None,
    }
}

/// The block that replaces `block` when its place is turned a quarter clockwise (seen from
/// above, north towards east).
pub const fn turned(block: u8) -> u8 {
    match block {
        LADDER_N => LADDER_E,
        LADDER_E => LADDER_S,
        LADDER_S => LADDER_W,
        LADDER_W => LADDER_N,
        DARK_OAK_LOG_X => DARK_OAK_LOG_Z,
        DARK_OAK_LOG_Z => DARK_OAK_LOG_X,
        STRIPPED_OAK_X => STRIPPED_OAK_Z,
        STRIPPED_OAK_Z => STRIPPED_OAK_X,
        RAIL_NS => RAIL_EW,
        RAIL_EW => RAIL_NS,
        other => other,
    }
}

pub fn class_of(block: u8) -> Class {
    SPECS.get(block as usize).map_or(Class::Solid, |s| s.class)
}

// ------------------------------------------------------------------------------------ chance

/// The generator every place is drawn with: the one the map of the biomes is drawn with.
pub use horizon_baf2_proto::wilds_map::{Rng, mix};

// ------------------------------------------------------------------------------------- marks

/// The animals of the Wild's farms and pastures.
pub const ANIMALS: [&str; 5] =
    ["minecraft:cow", "minecraft:sheep", "minecraft:pig", "minecraft:chicken", "minecraft:rabbit"];

/// What a place tells the server about one of its cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// A chest of this rank stands here (the canvas sets the block too).
    Chest { rank: u8 },
    /// A creature of the biome keeps this spot.
    Guard,
    /// A stronger creature keeps this spot.
    Elite,
    /// The master of the place.
    Boss,
    /// A peaceful animal lives here: an index in [`ANIMALS`].
    Animal { kind: u8 },
    /// A lever that opens the gate of the same number.
    Lever { gate: u8 },
    /// One block of a gate: it is removed while the gate is open.
    Gate { gate: u8 },
    /// Stepping here wakes an ambush.
    Trap,
    /// A stone that tells something when it is clicked.
    Tablet,
    /// Where one walks into the place: the checks start from here.
    Entrance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub kind: MarkKind,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

// ------------------------------------------------------------------------------------ canvas

/// A box of palette codes a place is built in. `x` runs east, `z` south, `y` up; the cell
/// `(x, ground, z)` is the first one above the ground the place stands on.
#[derive(Clone)]
pub struct Canvas {
    pub sx: i32,
    pub sy: i32,
    pub sz: i32,
    pub ground: i32,
    /// The ground of each column where the land is not flat (empty when it is).
    heights: Vec<i16>,
    cells: Vec<u8>,
    pub marks: Vec<Mark>,
}

impl Canvas {
    pub fn new(sx: i32, sy: i32, sz: i32, ground: i32) -> Self {
        Self { sx, sy, sz, ground, heights: Vec::new(), cells: vec![KEEP; (sx * sy * sz) as usize], marks: Vec::new() }
    }

    /// The first cell above the ground of a column.
    #[inline]
    pub fn ground_at(&self, x: i32, z: i32) -> i32 {
        if self.heights.is_empty() || x < 0 || z < 0 || x >= self.sx || z >= self.sz {
            self.ground
        } else {
            i32::from(self.heights[(x * self.sz + z) as usize])
        }
    }

    /// Tells the canvas where the land of a column really lies, when it is not flat.
    pub fn set_ground(&mut self, x: i32, z: i32, y: i32) {
        if x < 0 || z < 0 || x >= self.sx || z >= self.sz {
            return;
        }
        if self.heights.is_empty() {
            self.heights = vec![self.ground as i16; (self.sx * self.sz) as usize];
        }
        self.heights[(x * self.sz + z) as usize] = y.clamp(0, self.sy) as i16;
    }

    #[inline]
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        if x < 0 || y < 0 || z < 0 || x >= self.sx || y >= self.sy || z >= self.sz {
            None
        } else {
            Some(((x * self.sz + z) * self.sy + y) as usize)
        }
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        self.index(x, y, z).map_or(KEEP, |i| self.cells[i])
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, z: i32, block: u8) {
        if let Some(i) = self.index(x, y, z) {
            self.cells[i] = block;
        }
    }

    /// The cells of one column, from the bottom up.
    #[inline]
    pub fn column(&self, x: i32, z: i32) -> &[u8] {
        let start = ((x * self.sz + z) * self.sy) as usize;
        &self.cells[start..start + self.sy as usize]
    }

    /// What stands in a cell once the canvas is in the world: a kept cell is rock under the
    /// ground and air above it.
    pub fn class_at(&self, x: i32, y: i32, z: i32) -> Class {
        match self.get(x, y, z) {
            KEEP => {
                if y < self.ground_at(x, z) { Class::Solid } else { Class::Air }
            }
            block => class_of(block),
        }
    }

    pub fn mark(&mut self, kind: MarkKind, x: i32, y: i32, z: i32) {
        self.marks.push(Mark { kind, x, y, z });
    }

    /// Sets a chest of `rank` and marks it.
    pub fn chest(&mut self, x: i32, y: i32, z: i32, rank: u8) {
        self.set(x, y, z, chest_block(rank));
        self.mark(MarkKind::Chest { rank }, x, y, z);
    }

    /// A box, both corners included.
    pub fn fill(&mut self, a: [i32; 3], b: [i32; 3], block: u8) {
        for x in a[0].min(b[0])..=a[0].max(b[0]) {
            for z in a[2].min(b[2])..=a[2].max(b[2]) {
                for y in a[1].min(b[1])..=a[1].max(b[1]) {
                    self.set(x, y, z, block);
                }
            }
        }
    }

    /// The four walls of a box, without floor or ceiling.
    pub fn walls(&mut self, a: [i32; 3], b: [i32; 3], block: u8) {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (z0, z1) = (a[2].min(b[2]), a[2].max(b[2]));
        self.fill([x0, a[1], z0], [x1, b[1], z0], block);
        self.fill([x0, a[1], z1], [x1, b[1], z1], block);
        self.fill([x0, a[1], z0], [x0, b[1], z1], block);
        self.fill([x1, a[1], z0], [x1, b[1], z1], block);
    }

    /// A room: walls, floor and ceiling of `block`, air inside.
    pub fn room(&mut self, a: [i32; 3], b: [i32; 3], block: u8) {
        self.fill(a, b, block);
        self.fill([a[0] + 1, a[1] + 1, a[2] + 1], [b[0] - 1, b[1] - 1, b[2] - 1], AIR);
    }

    /// A flat disc.
    pub fn disc(&mut self, cx: i32, y: i32, cz: i32, r: f32, block: u8) {
        let n = r.ceil() as i32;
        for dx in -n..=n {
            for dz in -n..=n {
                if ((dx * dx + dz * dz) as f32) <= r * r + 0.3 {
                    self.set(cx + dx, y, cz + dz, block);
                }
            }
        }
    }

    /// A full upright cylinder.
    pub fn cylinder(&mut self, cx: i32, y0: i32, y1: i32, cz: i32, r: f32, block: u8) {
        for y in y0..=y1 {
            self.disc(cx, y, cz, r, block);
        }
    }

    /// The wall of an upright tube, one block thick.
    pub fn tube_wall(&mut self, cx: i32, y0: i32, y1: i32, cz: i32, r: f32, block: u8) {
        let n = r.ceil() as i32 + 1;
        for dx in -n..=n {
            for dz in -n..=n {
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d <= r + 0.5 && d > r - 0.6 {
                    for y in y0..=y1 {
                        self.set(cx + dx, y, cz + dz, block);
                    }
                }
            }
        }
    }

    /// A ball, flattened or stretched by its three radii.
    pub fn blob(&mut self, c: [i32; 3], r: [f32; 3], block: u8) {
        let (nx, ny, nz) = (r[0].ceil() as i32, r[1].ceil() as i32, r[2].ceil() as i32);
        for dx in -nx..=nx {
            for dz in -nz..=nz {
                for dy in -ny..=ny {
                    let q = (dx as f32 / r[0]).powi(2) + (dy as f32 / r[1]).powi(2) + (dz as f32 / r[2]).powi(2);
                    if q <= 1.0 {
                        self.set(c[0] + dx, c[1] + dy, c[2] + dz, block);
                    }
                }
            }
        }
    }

    pub fn ball(&mut self, c: [i32; 3], r: f32, block: u8) {
        self.blob(c, [r, r, r], block);
    }

    /// A thick line from `a` to `b`: a tunnel when `block` is air, a beam or a branch otherwise.
    pub fn stroke(&mut self, a: [i32; 3], b: [i32; 3], r: f32, block: u8) {
        let d = [(b[0] - a[0]) as f32, (b[1] - a[1]) as f32, (b[2] - a[2]) as f32];
        let steps = d[0].abs().max(d[1].abs()).max(d[2].abs()).max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = [
                (a[0] as f32 + d[0] * t).round() as i32,
                (a[1] as f32 + d[1] * t).round() as i32,
                (a[2] as f32 + d[2] * t).round() as i32,
            ];
            if r <= 0.5 {
                self.set(p[0], p[1], p[2], block);
            } else {
                self.ball(p, r, block);
            }
        }
    }

    /// A corridor from `a` to `b` (feet level), `width` wide and `height` high, with a floor of
    /// `floor` under it when one is given. It goes along `x` then along `z`, and climbs or
    /// descends one block at a time, so that it is always walkable.
    pub fn corridor(&mut self, a: [i32; 3], b: [i32; 3], width: i32, height: i32, floor: Option<u8>) {
        let half = (width - 1) / 2;
        let mut p = a;
        let total = (b[0] - a[0]).abs() + (b[2] - a[2]).abs();
        let mut done = 0;
        loop {
            let along_x = p[0] != b[0];
            // A full square at both ends and at the turn, a slice across the way elsewhere:
            // every slice then has one floor level.
            let square = done == 0 || (p[0] == b[0] && p[2] == b[2]) || (p[0] == b[0] && p[2] == a[2] && a[0] != b[0]);
            for w in -half..=(width - 1 - half) {
                for v in -half..=(width - 1 - half) {
                    if !square && v != 0 {
                        continue;
                    }
                    let (x, z) = if along_x { (p[0] + v, p[2] + w) } else { (p[0] + w, p[2] + v) };
                    self.fill([x, p[1], z], [x, p[1] + height - 1, z], AIR);
                    if let Some(block) = floor {
                        self.set(x, p[1] - 1, z, block);
                    }
                }
            }
            if p[0] == b[0] && p[2] == b[2] {
                break;
            }
            if p[0] != b[0] {
                p[0] += (b[0] - p[0]).signum();
            } else {
                p[2] += (b[2] - p[2]).signum();
            }
            done += 1;
            // Spread the height difference along the way, one block per step at most.
            let want = a[1] + ((b[1] - a[1]) as f32 * done as f32 / total.max(1) as f32).round() as i32;
            p[1] += (want - p[1]).signum();
        }
    }

    /// Replaces `from` by `to` in a box, on one cell in `1 / chance`.
    pub fn sprinkle(&mut self, a: [i32; 3], b: [i32; 3], from: u8, to: u8, chance: f32, rng: &mut Rng) {
        for x in a[0]..=b[0] {
            for z in a[2]..=b[2] {
                for y in a[1]..=b[1] {
                    if self.get(x, y, z) == from && rng.chance(chance) {
                        self.set(x, y, z, to);
                    }
                }
            }
        }
    }

    /// Wears the whole place down: built blocks of `blocks` age into `aged`, and the upper
    /// part of what stands above the ground crumbles.
    pub fn ruin(&mut self, blocks: &[u8], aged: &[u8], age: f32, crumble: f32, rng: &mut Rng) {
        for x in 0..self.sx {
            for z in 0..self.sz {
                // The top built block of the column falls first, then maybe the one under it.
                let mut top = self.sy - 1;
                while top >= self.ground && !blocks.contains(&self.get(x, top, z)) {
                    top -= 1;
                }
                let mut y = top;
                while y >= self.ground + 2 && rng.chance(crumble) {
                    if blocks.contains(&self.get(x, y, z)) {
                        self.set(x, y, z, AIR);
                    }
                    y -= 1;
                }
                for y in 0..self.sy {
                    if blocks.contains(&self.get(x, y, z)) && rng.chance(age) {
                        let block = rng.pick(aged);
                        self.set(x, y, z, block);
                    }
                }
            }
        }
    }

    /// Whether a cell is rock a vein may sit in: kept terrain under the ground, or one of
    /// `hosts`.
    fn hosts_ore(&self, x: i32, y: i32, z: i32, hosts: &[u8]) -> bool {
        match self.get(x, y, z) {
            KEEP => y < self.ground_at(x, z) - 1 && self.index(x, y, z).is_some(),
            block => hosts.contains(&block),
        }
    }

    fn touches_air(&self, x: i32, y: i32, z: i32) -> bool {
        const SIDES: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
        SIDES.iter().any(|d| {
            let (nx, ny, nz) = (x + d[0], y + d[1], z + d[2]);
            let block = self.get(nx, ny, nz);
            // Open air above the land counts as well as a carved cell.
            block == AIR || (block == KEEP && ny >= self.ground_at(nx, nz)) || (block != KEEP && class_of(block) == Class::Deco)
        })
    }

    /// Grows a vein of `ore` from `(x, y, z)` along the faces of rock that give on air, so that
    /// every block of it can be seen and reached. Returns how many blocks it set.
    pub fn vein(&mut self, at: [i32; 3], ore: u8, size: u32, hosts: &[u8], rng: &mut Rng) -> u32 {
        let mut set = 0;
        let mut p = at;
        let mut tries = size * 12;
        while set < size && tries > 0 {
            tries -= 1;
            if self.hosts_ore(p[0], p[1], p[2], hosts) && self.touches_air(p[0], p[1], p[2]) {
                self.set(p[0], p[1], p[2], ore);
                set += 1;
            }
            let axis = rng.below(3) as usize;
            let step = if rng.chance(0.5) { 1 } else { -1 };
            let mut q = p;
            q[axis] += step;
            let block = self.get(q[0], q[1], q[2]);
            if block == ore || (self.hosts_ore(q[0], q[1], q[2], hosts) && self.touches_air(q[0], q[1], q[2])) {
                p = q;
            }
        }
        set
    }

    /// Scatters `count` veins of `ore` on the rock faces of a box. Returns the blocks set.
    pub fn veins(&mut self, a: [i32; 3], b: [i32; 3], ore: u8, count: u32, size: u32, hosts: &[u8], rng: &mut Rng) -> u32 {
        let mut set = 0;
        let mut placed = 0;
        let mut tries = count * 60;
        while placed < count && tries > 0 {
            tries -= 1;
            let p = [rng.range(a[0], b[0]), rng.range(a[1], b[1]), rng.range(a[2], b[2])];
            if self.hosts_ore(p[0], p[1], p[2], hosts) && self.touches_air(p[0], p[1], p[2]) {
                let n = rng.range((size as i32 / 2).max(1), size as i32) as u32;
                set += self.vein(p, ore, n, hosts, rng);
                placed += 1;
            }
        }
        set
    }

    /// How many cells hold `block`.
    #[cfg(test)]
    pub fn count(&self, block: u8) -> usize {
        self.cells.iter().filter(|&&c| c == block).count()
    }

    /// The same place turned `quarters` quarter turns clockwise (seen from above).
    pub fn turned(&self, quarters: u8) -> Canvas {
        let mut out = self.clone();
        for _ in 0..(quarters % 4) {
            let from = out;
            let mut to = Canvas::new(from.sz, from.sy, from.sx, from.ground);
            for x in 0..from.sx {
                for z in 0..from.sz {
                    for y in 0..from.sy {
                        to.set(from.sz - 1 - z, y, x, turned(from.get(x, y, z)));
                    }
                    if !from.heights.is_empty() {
                        to.set_ground(from.sz - 1 - z, x, from.ground_at(x, z));
                    }
                }
            }
            to.marks = from.marks.iter().map(|m| Mark { kind: m.kind, x: from.sz - 1 - m.z, y: m.y, z: m.x }).collect();
            out = to;
        }
        out
    }

}

// ---------------------------------------------------------------------- walking the place
//
// The tests walk every place of several maps the way a player does, so that no chest, lever or
// tablet is ever out of reach and no chest is a trap with no way back. The game does not need
// this: it is not compiled into it.
#[cfg(test)]
impl Canvas {

    /// What stands in a cell for a walker: as [`Canvas::class_at`], with the gates of `gates`
    /// closed unless their number is in `open`.
    fn class_for_walker(&self, p: [i32; 3], gates: &std::collections::HashMap<[i32; 3], u8>, open: &[u8]) -> Class {
        match gates.get(&p) {
            Some(gate) if open.contains(gate) => Class::Air,
            Some(_) => Class::Solid,
            None => self.class_at(p[0], p[1], p[2]),
        }
    }

    fn passable(&self, p: [i32; 3], gates: &std::collections::HashMap<[i32; 3], u8>, open: &[u8]) -> bool {
        matches!(self.class_for_walker(p, gates, open), Class::Air | Class::Deco | Class::Ladder | Class::Fluid)
    }

    fn stands(&self, p: [i32; 3], gates: &std::collections::HashMap<[i32; 3], u8>, open: &[u8]) -> bool {
        let [x, y, z] = p;
        if !self.passable(p, gates, open) || !self.passable([x, y + 1, z], gates, open) {
            return false;
        }
        if matches!(self.class_for_walker(p, gates, open), Class::Ladder | Class::Fluid) {
            return true;
        }
        matches!(
            self.class_for_walker([x, y - 1, z], gates, open),
            Class::Solid | Class::Connect | Class::Slab | Class::Ladder
        )
    }

    /// Every cell a player can stand in, walking in from the [`MarkKind::Entrance`] marks:
    /// steps of one block up, drops of three at most, ladders and water climbed. A lever one
    /// reaches opens its gate. Returns one flag per cell, in the order of the cells.
    pub fn reachable(&self) -> Vec<bool> {
        let starts: Vec<[i32; 3]> = self.marks.iter().filter(|m| m.kind == MarkKind::Entrance).map(|m| [m.x, m.y, m.z]).collect();
        self.reachable_from(&starts)
    }

    /// As [`Canvas::reachable`], walking in from `starts` (each may be a little above its floor).
    pub fn reachable_from(&self, starts: &[[i32; 3]]) -> Vec<bool> {
        self.walk(starts, &[]).0
    }

    /// The walk itself: the cells reached from `starts` with the gates `opened` already open,
    /// and every gate open at the end.
    fn walk(&self, starts: &[[i32; 3]], opened: &[u8]) -> (Vec<bool>, Vec<u8>) {
        let gates: std::collections::HashMap<[i32; 3], u8> = self
            .marks
            .iter()
            .filter_map(|m| match m.kind {
                MarkKind::Gate { gate } => Some(([m.x, m.y, m.z], gate)),
                _ => None,
            })
            .collect();
        let mut open: Vec<u8> = opened.to_vec();
        loop {
            let mut seen = vec![false; self.cells.len()];
            let mut queue: Vec<[i32; 3]> = Vec::new();
            for m in starts {
                // A start may be given a little above its floor.
                for dy in 0..4 {
                    let p = [m[0], m[1] - dy, m[2]];
                    if self.stands(p, &gates, &open) {
                        if let Some(i) = self.index(p[0], p[1], p[2])
                            && !seen[i]
                        {
                            seen[i] = true;
                            queue.push(p);
                        }
                        break;
                    }
                }
            }
            while let Some([x, y, z]) = queue.pop() {
                let visit = |p: [i32; 3], seen: &mut Vec<bool>, queue: &mut Vec<[i32; 3]>| {
                    if let Some(i) = self.index(p[0], p[1], p[2])
                        && !seen[i]
                        && self.stands(p, &gates, &open)
                    {
                        seen[i] = true;
                        queue.push(p);
                    }
                };
                let climbs = |p: [i32; 3]| matches!(self.class_for_walker(p, &gates, &open), Class::Ladder | Class::Fluid);
                if climbs([x, y, z]) || climbs([x, y - 1, z]) || climbs([x, y + 1, z]) {
                    visit([x, y + 1, z], &mut seen, &mut queue);
                    visit([x, y - 1, z], &mut seen, &mut queue);
                }
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, nz) = (x + dx, z + dz);
                    visit([nx, y, nz], &mut seen, &mut queue);
                    // A step up needs room above the head before the jump.
                    if self.passable([x, y + 2, z], &gates, &open) {
                        visit([nx, y + 1, nz], &mut seen, &mut queue);
                    }
                    // A drop needs the neighbour column free down to the landing.
                    for down in 1..=3 {
                        if !self.passable([nx, y - down + 1, nz], &gates, &open)
                            || !self.passable([nx, y - down + 2, nz], &gates, &open)
                        {
                            break;
                        }
                        if self.stands([nx, y - down, nz], &gates, &open) {
                            visit([nx, y - down, nz], &mut seen, &mut queue);
                            break;
                        }
                    }
                }
            }
            // Levers within reach of a visited cell open their gates; then walk again.
            let mut opened = false;
            for m in &self.marks {
                if let MarkKind::Lever { gate } = m.kind
                    && !open.contains(&gate)
                    && self.near_seen(&seen, m, 4)
                {
                    open.push(gate);
                    opened = true;
                }
            }
            if !opened {
                return (seen, open);
            }
        }
    }

    fn near_seen(&self, seen: &[bool], m: &Mark, reach: i32) -> bool {
        for dx in -reach..=reach {
            for dz in -reach..=reach {
                for dy in -reach..=reach {
                    if dx * dx + dy * dy + dz * dz <= reach * reach
                        && self.index(m.x + dx, m.y + dy, m.z + dz).is_some_and(|i| seen[i])
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The marks of chests, levers and tablets nobody can walk up to. Empty for a sound place.
    pub fn unreachable_marks(&self) -> Vec<Mark> {
        let seen = self.reachable();
        self.marks
            .iter()
            .filter(|m| matches!(m.kind, MarkKind::Chest { .. } | MarkKind::Lever { .. } | MarkKind::Tablet))
            .filter(|m| !self.near_seen(&seen, m, 4))
            .copied()
            .collect()
    }
}

#[cfg(test)]
impl Canvas {
    /// The chests one can walk to but not walk back from: a pit with no way out. Empty for a
    /// sound place. A gate opened on the way in stays open on the way out: the server keeps it
    /// open while a player is in the place.
    pub fn no_way_back(&self) -> Vec<Mark> {
        let starts: Vec<[i32; 3]> = self.marks.iter().filter(|m| m.kind == MarkKind::Entrance).map(|m| [m.x, m.y, m.z]).collect();
        let (seen, open) = self.walk(&starts, &[]);
        let entrances: Vec<&Mark> = self.marks.iter().filter(|m| m.kind == MarkKind::Entrance).collect();
        let mut lost = Vec::new();
        for m in self.marks.iter().filter(|m| matches!(m.kind, MarkKind::Chest { .. })) {
            // Where one stands to open it.
            let mut stand = None;
            'search: for reach in 1..=4i32 {
                for dx in -reach..=reach {
                    for dz in -reach..=reach {
                        for dy in -reach..=reach {
                            if self.index(m.x + dx, m.y + dy, m.z + dz).is_some_and(|i| seen[i]) {
                                stand = Some([m.x + dx, m.y + dy, m.z + dz]);
                                break 'search;
                            }
                        }
                    }
                }
            }
            let Some(stand) = stand else { continue };
            let back = self.walk(&[stand], &open).0;
            let home = entrances.iter().any(|e| (0..4).any(|dy| self.index(e.x, e.y - dy, e.z).is_some_and(|i| back[i])));
            if !home {
                lost.push(*m);
            }
        }
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_has_one_code_per_block_and_fits_in_a_byte() {
        assert!(SPECS.len() <= 256);
        assert_eq!(SPECS[STONE as usize].id, "minecraft:stone");
        assert_eq!(SPECS[DROP_PAD as usize].id, "baf2:drop_pad");
        for rank in 1..=5 {
            assert_eq!(chest_rank(chest_block(rank)), Some(rank));
        }
        // Four quarter turns bring every block back.
        for block in 0..SPECS.len() as u8 {
            assert_eq!(turned(turned(turned(turned(block)))), block);
        }
    }

    #[test]
    fn a_turned_place_keeps_its_blocks_and_its_marks_on_them() {
        let mut c = Canvas::new(5, 4, 9, 1);
        c.fill([0, 0, 0], [4, 0, 8], STONE_BRICKS);
        c.chest(1, 1, 7, 3);
        c.set(2, 1, 2, LADDER_N);
        for quarters in 0..4 {
            let t = c.turned(quarters);
            assert_eq!(t.count(STONE_BRICKS), c.count(STONE_BRICKS));
            let chest = t.marks[0];
            assert_eq!(t.get(chest.x, chest.y, chest.z), CHEST_3);
        }
        assert_eq!(c.turned(1).count(LADDER_E), 1);
    }

    #[test]
    fn a_chest_behind_a_gate_needs_its_lever_within_reach() {
        let mut c = Canvas::new(12, 6, 5, 1);
        c.fill([0, 0, 0], [11, 0, 4], STONE_BRICKS);
        c.fill([6, 1, 0], [6, 4, 4], STONE_BRICKS);
        c.set(6, 1, 2, IRON_BARS);
        c.set(6, 2, 2, IRON_BARS);
        c.mark(MarkKind::Gate { gate: 0 }, 6, 1, 2);
        c.mark(MarkKind::Gate { gate: 0 }, 6, 2, 2);
        c.chest(10, 1, 2, 2);
        c.mark(MarkKind::Entrance, 1, 1, 2);
        assert_eq!(c.unreachable_marks().len(), 1, "the gate is closed and has no lever");
        c.set(3, 1, 1, LEVER);
        c.mark(MarkKind::Lever { gate: 0 }, 3, 1, 1);
        assert!(c.unreachable_marks().is_empty());
    }

    #[test]
    fn veins_sit_on_faces_one_can_see() {
        let mut c = Canvas::new(20, 12, 20, 10);
        c.stroke([3, 4, 10], [16, 4, 10], 2.0, AIR);
        let mut rng = Rng::new(7);
        let set = c.veins([0, 0, 0], [19, 9, 19], IRON_ORE, 4, 6, &[], &mut rng);
        assert!(set >= 4, "{set}");
        for x in 0..20 {
            for y in 0..12 {
                for z in 0..20 {
                    if c.get(x, y, z) == IRON_ORE {
                        assert!(c.touches_air(x, y, z));
                    }
                }
            }
        }
    }
}
