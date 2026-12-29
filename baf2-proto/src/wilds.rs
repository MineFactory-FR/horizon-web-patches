//! The Wilds dimension constants, harvest/chest definitions, cycles and biome tables.

use serde::{Deserialize, Serialize};
use crate::*;

/// Whether `dim_id` is an active runtime instance of `The Wilds`.
pub fn is_wilds_dimension(dim_id: &str) -> bool {
    matches!(dim_id, DIM_WILDS_A | DIM_WILDS_B | DIM_WILDS_TEMPLATE)
}

/// The blocks that give something when they are hit in the Wild, where nothing is broken or
/// placed (`docs/WORLDS.md`, D-10). The server decides what each gives and how many times
/// (`baf2-server/src/wilds_harvest.rs`); the client reads this list to know which blocks it may
/// dig there, so that it never shows a block breaking that the server will keep.
pub const WILDS_HARVEST_BLOCKS: &[&str] = &[
    "minecraft:coal_ore",
    "minecraft:iron_ore",
    "minecraft:copper_ore",
    "minecraft:gold_ore",
    "minecraft:diamond_ore",
    "baf2:voltite_ore",
    "baf2:uranium_ore",
    "baf2:comet_ore",
    "baf2:comet_heart",
    "baf2:isotope_comet_block",
    "baf2:isotope_comet_heart",
    "baf2:dusk_moss_stone",
    "minecraft:oak_log",
    "minecraft:spruce_log",
    "minecraft:wheat",
    "baf2:stone_deposit",
    "baf2:coal_deposit",
    "baf2:iron_deposit",
    "baf2:copper_deposit",
    "baf2:gold_deposit",
    "baf2:voltite_deposit",
    "baf2:uranium_deposit",
];

/// The chests of the Wild, by rank from 1 (`docs/WORLDS.md`, D-25). A click opens one: it shows
/// this player's share, and they take what they want from it. Each player opens each chest once
/// per cycle.
pub const WILDS_CHEST_BLOCKS: [&str; 5] = [
    "baf2:wilds_chest_1",
    "baf2:wilds_chest_2",
    "baf2:wilds_chest_3",
    "baf2:wilds_chest_4",
    "baf2:wilds_chest_5",
];

/// The keys of the chests of rank 3, 4 and 5: opening one uses up its key. They are found in
/// the chests of the rank below, dropped by the masters of the wonders, or made at the Tool Bench.
pub const WILDS_CHEST_KEYS: [&str; 3] = ["baf2:wilds_key_iron", "baf2:wilds_key_volt", "baf2:wilds_key_star"];

/// A tablet of the Wild: a click reads it. Some tell where a wonder stands this cycle.
pub const WILDS_TABLET_BLOCK: &str = "baf2:wilds_tablet";

/// The rank of the chest of the Wild `block_id` is, from 1.
pub fn wilds_chest_rank(block_id: &str) -> Option<u8> {
    WILDS_CHEST_BLOCKS.iter().position(|id| *id == block_id).map(|i| i as u8 + 1)
}

/// The key the chest of `rank` takes, if it takes one.
pub fn wilds_chest_key(rank: u8) -> Option<&'static str> {
    WILDS_CHEST_KEYS.get(usize::from(rank).checked_sub(3)?).copied()
}

/// What a player is told when they try to break or place a block in the Wild: by the server
/// when it refuses the action, and by the client when it does not even start a dig the server
/// would refuse. Short enough to be shown whole above the hotbar (60 characters).
pub const WILDS_NO_EDIT_HINT: &str = "Wilds : ni casse ni pose. Frappe filons, troncs et plantes.";

/// What a player is told when they hit a chest of the Wild: it opens with a click.
pub const WILDS_CHEST_CLICK_HINT: &str = "Clic droit pour ouvrir ce coffre.";

/// What a player is told when they hit a block of the Wild they have emptied for this cycle: by
/// the server when the hit reaches it, and by the client when the block already shows emptied.
pub const WILDS_NODE_EMPTY_HINT: &str = "Épuisé : revient au prochain cycle des Wilds.";

/// Whether hitting `block_id` in the Wild gives something.
pub fn is_wilds_harvest_block(block_id: &str) -> bool {
    WILDS_HARVEST_BLOCKS.contains(&block_id)
}

/// Returns the dynamic server view distance for any dimension ID (`ADR-0010`).
pub fn dynamic_view_distance_for_dimension(dim_id: &str) -> i32 {
    if dim_id == DIM_HUB {
        VIEW_DIST_HUB
    } else if dim_id == DIM_WILDS_TRANSIT {
        VIEW_DIST_TRANSIT
    } else if is_wilds_dimension(dim_id) {
        VIEW_DIST_WILDS
    } else {
        VIEW_DIST_ISLANDS
    }
}

/// How many low bits of a Wild seed count the cycles of its season. The other bits name the
/// season. Every cycle has its own map (`docs/WORLDS.md`, D-22): the whole seed draws it, so
/// that two cycles never share their relief, their biomes or their places.
pub const WILDS_CYCLE_BITS: u32 = 16;
const WILDS_CYCLE_MASK: i64 = (1 << WILDS_CYCLE_BITS) - 1;

/// The part of a Wild seed that names its season: the same for every cycle of the season.
pub const fn wilds_season_bits(seed: i64) -> i64 {
    seed & !WILDS_CYCLE_MASK
}

/// The number of the cycle inside its season, from 0.
pub const fn wilds_cycle_number(seed: i64) -> u32 {
    (seed & WILDS_CYCLE_MASK) as u32
}

/// The seed of the cycle that follows `seed` in the same season: a new map.
pub const fn wilds_next_cycle_seed(seed: i64) -> i64 {
    wilds_season_bits(seed) | ((seed + 1) & WILDS_CYCLE_MASK)
}

/// The seed of the first cycle of a new season, from any random number.
pub const fn wilds_season_seed(random: i64) -> i64 {
    wilds_season_bits(random)
}

/// The Core tier a biome of the Wild is made for: what its chests hold and how strong its
/// creatures are. Nothing closes a biome to a lower tier: its ores ask for a tool, its best
/// chests for a key.
pub const fn wilds_biome_tier(biome_index: u8) -> u8 {
    match biome_index {
        0 => 1,
        1 | 3 => 2,
        4 => 3,
        2 => 4,
        _ => 5,
    }
}

/// The expedition streak stops raising the loot of the Wild past this many chests.
pub const WILDS_STREAK_CAP: u32 = 10;

/// How much more the chests of the Wild give at `streak`, in percent: ten more per chest opened
/// since the player's last death in the Wild, up to twice the base.
pub const fn wilds_streak_bonus_percent(streak: u32) -> u32 {
    (if streak > WILDS_STREAK_CAP { WILDS_STREAK_CAP } else { streak }) * 10
}

/// The biome of a position of the Wild of `seed`, from 0 to 6 (see [`WILDS_BIOMES`]). The map is
/// drawn again at every cycle, so the answer holds for that cycle's seed only. This draws the
/// map each time: whoever asks for many columns keeps a [`wilds_map::BiomeMap`] instead.
pub fn wilds_biome_index_at(x: i32, z: i32, seed: i64) -> u8 {
    wilds_map::BiomeMap::draw(seed).0.biome(x, z)
}

/// Whether PvP and fall damage are enabled in Wilds biome `biome_index`.
pub fn wilds_biome_is_pvp(biome_index: u8) -> bool {
    PVP_WILDS_BIOME_INDICES.contains(&biome_index)
}

/// Loot/resource item icon badge shown in the native Wilds biome transition overlay.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WildsLootChip {
    pub item_id: String,
    pub label: String,
}

/// Category of a dynamic marker displayed on the native Wilds minimap (`baf2-ui/src/wilds_minimap.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WildsMarkerKind {
    #[default]
    Site,
    Wonder,
    Relay,
    Chest,
    Resource,
    MobHostile,
    MobElite,
    MobBoss,
    MobAnimal,
    PlayerSafe,
    PlayerPvp,
    ShootingStar,
    SupplyDrop,
    Comet,
    Death,
}

/// Compact dynamic marker rendered on the native Wilds minimap.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WildsMinimapMarker {
    pub x: i32,
    pub z: i32,
    pub kind: WildsMarkerKind,
    /// Optional Minecraft/BAF2 item id rendered as a miniature icon (e.g. nearby harvestable ore).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub item_id: String,
    /// Optional short label for major points of interest.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// Whether this marker is also rendered in Global Dezoom (`1536×1536`) mode.
    #[serde(default)]
    pub global: bool,
}

/// Kind of active Wilds waypoint (3D GPU beacon + HUD compass arrow + minimap ping).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WildsWaypointKind {
    #[default]
    Death,
    SupplyDrop,
    ShootingStar,
    Wonder,
    Site,
}

/// Single active Wilds waypoint (rendered exclusively inside The Wilds).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WildsWaypointSync {
    pub kind: WildsWaypointKind,
    pub target: [f64; 3],
    pub label: String,
    pub accent_argb: u32,
}

/// Terrain fill color (ARGB) for each of the 7 Wilds biomes on the native minimap.
/// Chosen for instant visual separation between calm inner zones and PvP outer biomes.
pub const fn wilds_biome_map_color(biome_index: u8) -> u32 {
    match biome_index {
        0 => 0xFF2B6F42, // Bois du Foudroyé — deep forest green
        1 => 0xFFC7A86A, // Mer de Sel — warm salt sand
        2 => 0xFF285F78, // Monts Fendus (PvP) — alpine slate blue
        3 => 0xFF3A675D, // Marais des Forges — forge teal
        4 => 0xFF9C5E35, // Terres Ocres — terracotta ochre
        5 => 0xFF6B3135, // Plateau des Cendres (PvP) — volcanic ash red
        _ => 0xFF563B7A, // Champ d'Impact (PvP) — cosmic crater violet
    }
}

/// Signature item IDs displayed over each biome's centroid in Global Dezoom minimap mode.
/// Uses crisp ingot/refined silhouettes (`iron_ingot`, `copper_ingot`, `gold_ingot`) rather than
/// noisy ore blocks or vanilla raw lumps for instant readability at miniature icon scale.
pub const fn wilds_biome_key_items(biome_index: u8) -> &'static [&'static str] {
    match biome_index {
        0 => &["minecraft:oak_log", "minecraft:iron_ingot"],
        1 => &["minecraft:copper_ingot", "baf2:machine_parts"],
        2 => &["baf2:raw_voltite", "minecraft:diamond"],
        3 => &["baf2:dusk_moss", "minecraft:iron_ingot"],
        4 => &["minecraft:gold_ingot", "minecraft:copper_ingot"],
        5 => &["baf2:raw_uranium", "baf2:raw_voltite"],
        _ => &["baf2:comet_shard", "baf2:raw_uranium"],
    }
}

/// Normalizes any ore block or raw vanilla metal item ID into its clean ingot/refined sprite for
/// Wilds minimap rendering (both local radar resource markers and Dezoom biome badges).
pub fn wilds_minimap_display_item(item_id: &str) -> &str {
    match item_id {
        "minecraft:iron_ore" | "minecraft:deepslate_iron_ore" | "minecraft:raw_iron" => {
            "minecraft:iron_ingot"
        }
        "minecraft:copper_ore" | "minecraft:deepslate_copper_ore" | "minecraft:raw_copper" => {
            "minecraft:copper_ingot"
        }
        "minecraft:gold_ore"
        | "minecraft:deepslate_gold_ore"
        | "minecraft:nether_gold_ore"
        | "minecraft:raw_gold" => "minecraft:gold_ingot",
        "minecraft:coal_ore" | "minecraft:deepslate_coal_ore" => "minecraft:coal",
        "minecraft:diamond_ore" | "minecraft:deepslate_diamond_ore" => "minecraft:diamond",
        "minecraft:emerald_ore" | "minecraft:deepslate_emerald_ore" => "minecraft:emerald",
        "minecraft:redstone_ore" | "minecraft:deepslate_redstone_ore" => "minecraft:redstone",
        "minecraft:lapis_ore" | "minecraft:deepslate_lapis_ore" => "minecraft:lapis_lazuli",
        "minecraft:nether_quartz_ore" => "minecraft:quartz",
        "minecraft:ancient_debris" => "minecraft:netherite_ingot",
        "baf2:voltite_ore" => "baf2:raw_voltite",
        "baf2:uranium_ore" => "baf2:raw_uranium",
        "baf2:comet_ore" => "baf2:comet_shard",
        "baf2:dusk_moss_stone" => "baf2:dusk_moss",
        other => other,
    }
}

/// Authoritative Wilds HUD, minimap markers, active waypoint & cinematic biome-transition banner.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WildsHudSnapshot {
    pub in_wilds: bool,
    pub biome_index: u8,
    pub biome_name: String,
    pub benefits: String,
    pub pvp_enabled: bool,
    pub accent_argb: u32,
    #[serde(default)]
    pub loot_items: Vec<WildsLootChip>,
    /// Incremented monotonically on every debounced biome transition -> triggers ~4s cinematic banner.
    pub transition_seq: u32,
    /// Seconds remaining until the next 3-hour automatic Wilds regeneration.
    pub reset_in_secs: u32,
    /// Where the nearest monument is, as a line ready to show ("Ruines : 84 m, devant"). Empty
    /// when none is near.
    #[serde(default)]
    pub monument_hint: String,
    /// The player's expedition streak: caches opened in the Wild since their last death there.
    #[serde(default)]
    pub streak: u32,
    /// Active cycle seed so the client builds and caches the 1536×1536 `BiomeMap` locally once per 3h cycle.
    #[serde(default)]
    pub wilds_seed: i64,
    /// Core tier served by the current biome (`1..=5`).
    #[serde(default)]
    pub biome_tier: u8,
    /// Compact dynamic markers for the native Wilds minimap (local radar + global events/relays/wonders).
    #[serde(default)]
    pub minimap_markers: Vec<WildsMinimapMarker>,
    /// Single active Wilds waypoint (death, pinned supply drop, shooting star, or tablet wonder).
    #[serde(default)]
    pub active_waypoint: Option<WildsWaypointSync>,
    /// Persisted player Wilds minimap display mode (`0 = Compact/Réduite` default, `1 = Normal`, `2 = Dezoom`).
    #[serde(default)]
    pub minimap_mode: u8,
    /// Name of the nearest Wilds monument within radar range (empty when none is near).
    #[serde(default)]
    pub monument_name: String,
    /// World `[x, z]` block coordinates of the nearest Wilds monument for 60 FPS client compass arrow.
    #[serde(default)]
    pub monument_target: Option<[i32; 2]>,
}

/// Immersive 3-4s reset transition overlay shown while inside `baf2_engine:wilds_transit`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WildsTransitSnapshot {
    pub active: bool,
    pub headline: String,
    pub subtitle: String,
    pub progress: f32,
    pub returning_biome: String,
}

/// Active extraction channel progress bar (e.g. 3s `/home` channel in PvP ON Wilds).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelBarSnapshot {
    pub label: String,
    pub progress: f32,
    pub remaining_tenths: u8,
}

/// One biome of the Wild. Where it lies changes with every cycle (`docs/WORLDS.md`, D-22);
/// what it holds does not.
#[derive(Clone, Copy, Debug)]
pub struct WildsBiomeDef {
    pub index: u8,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub accent_argb: u32,
    /// The wonder that stands in it, somewhere new each cycle.
    pub wonder: &'static str,
    pub pvp_enabled: bool,
    pub benefits: &'static str,
    pub loot_items: &'static [(&'static str, &'static str)],
}

pub const WILDS_BIOMES: &[WildsBiomeDef] = &[
    WildsBiomeDef {
        index: 0,
        name: "Bois du Foudroyé",
        subtitle: "Bois, charbon, fer, cuivre",
        accent_argb: 0xFF2E9A54,
        wonder: "L'Arbre Foudroyé",
        pvp_enabled: false,
        benefits: "Zone calme · Bois, charbon, fer, fermes et blé",
        loot_items: &[
            ("minecraft:oak_log", "Bois"),
            ("minecraft:coal", "Charbon"),
            ("minecraft:raw_iron", "Fer"),
            ("minecraft:raw_copper", "Cuivre"),
            ("minecraft:wheat_seeds", "Graines de blé"),
        ],
    },
    WildsBiomeDef {
        index: 1,
        name: "Mer de Sel",
        subtitle: "Cuivre, fer, épaves",
        accent_argb: 0xFFD98A2B,
        wonder: "Le Cargo Échoué",
        pvp_enabled: false,
        benefits: "Zone calme · Cuivre en abondance, fer, épaves",
        loot_items: &[
            ("minecraft:raw_copper", "Cuivre"),
            ("minecraft:raw_iron", "Fer"),
            ("minecraft:coal", "Charbon"),
            ("baf2:machine_parts", "Pièces Méca"),
        ],
    },
    WildsBiomeDef {
        index: 2,
        name: "Monts Fendus",
        subtitle: "Voltite, or, diamant",
        accent_argb: 0xFF1F93B3,
        wonder: "Le Pont Brisé",
        pvp_enabled: true,
        benefits: "PvP · Voltite et diamant au Briseur de Filon, or",
        loot_items: &[
            ("baf2:raw_voltite", "Voltite"),
            ("minecraft:raw_gold", "Or"),
            ("minecraft:diamond", "Diamant"),
            ("minecraft:raw_iron", "Fer"),
        ],
    },
    WildsBiomeDef {
        index: 3,
        name: "Marais des Forges",
        subtitle: "Fer, cuivre, Mousse, or",
        accent_argb: 0xFF4F8F77,
        wonder: "La Cité-Forge",
        pvp_enabled: false,
        benefits: "Zone calme · Fer, cuivre, Mousse Crépusculaire, or",
        loot_items: &[
            ("minecraft:raw_iron", "Fer"),
            ("minecraft:raw_copper", "Cuivre"),
            ("baf2:dusk_moss", "Mousse Crépusculaire"),
            ("minecraft:raw_gold", "Or"),
        ],
    },
    WildsBiomeDef {
        index: 4,
        name: "Terres Ocres",
        subtitle: "Cuivre, fer, charbon, or",
        accent_argb: 0xFFB86B3B,
        wonder: "La Grande Fosse",
        pvp_enabled: false,
        benefits: "Zone calme · Mines profondes, or au Marteau 3×3",
        loot_items: &[
            ("minecraft:raw_copper", "Cuivre"),
            ("minecraft:raw_iron", "Fer"),
            ("minecraft:coal", "Charbon"),
            ("minecraft:raw_gold", "Or"),
        ],
    },
    WildsBiomeDef {
        index: 5,
        name: "Plateau des Cendres",
        subtitle: "Uranium, Voltite, diamant",
        accent_argb: 0xFFEE6F6F,
        wonder: "La Forge du Cratère",
        pvp_enabled: true,
        benefits: "PvP · Uranium à la Foreuse Stellaire, Voltite, lave",
        loot_items: &[
            ("baf2:raw_uranium", "Uranium"),
            ("baf2:raw_voltite", "Voltite"),
            ("minecraft:raw_gold", "Or"),
            ("minecraft:diamond", "Diamant"),
        ],
    },
    WildsBiomeDef {
        index: 6,
        name: "Champ d'Impact",
        subtitle: "Comète, Uranium, Voltite",
        accent_argb: 0xFFB98CF0,
        wonder: "Le Cœur de Comète",
        pvp_enabled: true,
        benefits: "PvP · Comète et Uranium à la Foreuse Stellaire",
        loot_items: &[
            ("baf2:comet_shard", "Éclat Comète"),
            ("baf2:isotope_shard", "Éclat Isotope"),
            ("baf2:raw_uranium", "Uranium"),
            ("baf2:raw_voltite", "Voltite"),
        ],
    },
];

