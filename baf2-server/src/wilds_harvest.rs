//! Harvesting in the Wild (`docs/WORLDS.md`, decision D-10).
//!
//! Nothing is broken or placed in the Wild. A resource block there is a *node*: finishing a dig
//! on it gives its resource and leaves the block where it is. Each player may harvest a node a
//! set number of times per Wild cycle; the count is kept per player, so nobody empties a node
//! for the others and nobody races for it.
//!
//! This module only says what a node gives and keeps the per-player count. It reads no world
//! and no inventory, so its tests run without the engine.

use std::collections::{HashMap, HashSet};

/// What one kind of resource block gives when it is harvested in the Wild.
pub struct NodeDef {
    /// Items for one harvest, before the tool's multiplier.
    pub drops: &'static [(&'static str, u32)],
    /// Harvests one player gets from one block during one Wild cycle.
    pub charges: u8,
    /// An extra item that one block in `n` carries: `(item, n)`. A player gets it with their
    /// first harvest of that block in the cycle.
    pub carried: Option<(&'static str, u64)>,
    /// Counts for the "rare ore" achievement.
    pub rare: bool,
    /// The block a player sees in place of this one once they have emptied it for the cycle:
    /// the rock without its ore, the trunk without its bark, the field just sown. The world
    /// keeps the real block, and the other players still see it.
    pub emptied: &'static str,
}

/// Bare rock, shown in place of an emptied ore of the upper biomes.
const ROCK: &str = "minecraft:cobblestone";
/// Bare dark rock, shown in place of an emptied ore of the far biomes and of comet blocks.
const DARK_ROCK: &str = "minecraft:cobbled_deepslate";

const fn node(drops: &'static [(&'static str, u32)], charges: u8, emptied: &'static str) -> NodeDef {
    NodeDef { drops, charges, carried: None, rare: false, emptied }
}

const fn rare_node(drops: &'static [(&'static str, u32)], charges: u8, emptied: &'static str) -> NodeDef {
    NodeDef { drops, charges, carried: None, rare: true, emptied }
}

static COAL: NodeDef = node(&[("minecraft:coal", 1)], 4, ROCK);
static IRON: NodeDef = node(&[("minecraft:raw_iron", 1)], 4, ROCK);
static COPPER: NodeDef = node(&[("minecraft:raw_copper", 1)], 4, ROCK);
static GOLD: NodeDef = rare_node(&[("minecraft:raw_gold", 1)], 3, ROCK);
static DIAMOND: NodeDef = rare_node(&[("minecraft:diamond", 1)], 2, ROCK);
static VOLTITE: NodeDef = NodeDef {
    drops: &[("baf2:raw_voltite", 2)],
    charges: 3,
    carried: Some(("baf2:deposit_seed_voltite", 5)),
    rare: true,
    emptied: DARK_ROCK,
};
static URANIUM: NodeDef = NodeDef {
    drops: &[("baf2:raw_uranium", 2)],
    charges: 3,
    carried: Some(("baf2:deposit_seed_uranium", 5)),
    rare: true,
    emptied: DARK_ROCK,
};
static COMET_ORE: NodeDef = node(&[("baf2:comet_shard", 2)], 2, DARK_ROCK);
static COMET_HEART: NodeDef = node(&[("baf2:comet_shard", 4)], 1, DARK_ROCK);
static ISOTOPE_COMET: NodeDef = node(&[("baf2:isotope_shard", 2), ("baf2:comet_shard", 1)], 2, DARK_ROCK);
static ISOTOPE_HEART: NodeDef = node(&[("baf2:raw_uranium", 4)], 1, DARK_ROCK);
static DUSK_MOSS: NodeDef = node(&[("baf2:dusk_moss", 2)], 2, ROCK);
static OAK: NodeDef = NodeDef {
    drops: &[("minecraft:oak_log", 1)],
    charges: 2,
    carried: Some(("minecraft:oak_sapling", 4)),
    rare: false,
    emptied: "minecraft:stripped_oak_log",
};
static SPRUCE: NodeDef = NodeDef {
    drops: &[("minecraft:spruce_log", 1)],
    charges: 2,
    carried: Some(("minecraft:spruce_sapling", 4)),
    rare: false,
    emptied: "minecraft:stripped_spruce_log",
};
static WHEAT: NodeDef = node(&[("minecraft:wheat", 1), ("minecraft:wheat_seeds", 2)], 1, "minecraft:wheat");

/// Harvests one player gets per cycle from a deposit block standing in the Wild (none grows
/// there by itself any more: an event or an administrator may put one). What it gives is `recipes::deposit_to_raw_ore`.
pub const DEPOSIT_CHARGES: u8 = 8;

/// Every block the Wild's generator and events place that gives something, deposits aside.
static NODES: &[(&str, &NodeDef)] = &[
    ("minecraft:coal_ore", &COAL),
    ("minecraft:iron_ore", &IRON),
    ("minecraft:copper_ore", &COPPER),
    ("minecraft:gold_ore", &GOLD),
    ("minecraft:diamond_ore", &DIAMOND),
    ("baf2:voltite_ore", &VOLTITE),
    ("baf2:uranium_ore", &URANIUM),
    ("baf2:comet_ore", &COMET_ORE),
    ("baf2:comet_heart", &COMET_HEART),
    ("baf2:isotope_comet_block", &ISOTOPE_COMET),
    ("baf2:isotope_comet_heart", &ISOTOPE_HEART),
    ("baf2:dusk_moss_stone", &DUSK_MOSS),
    ("minecraft:oak_log", &OAK),
    ("minecraft:spruce_log", &SPRUCE),
    ("minecraft:wheat", &WHEAT),
];

/// What `block_id` gives when harvested in the Wild, or `None` when it is plain terrain.
pub fn node_def(block_id: &str) -> Option<&'static NodeDef> {
    NODES.iter().find(|(id, _)| *id == block_id).map(|(_, def)| *def)
}

/// How much more a harvest gives with this item in hand.
pub fn tool_multiplier(held_id: &str) -> u32 {
    match held_id {
        "baf2:nova_multitool" => 4,
        "baf2:starbore_drill" => 3,
        "baf2:vein_breaker" | "baf2:iron_hammer" => 2,
        _ => 1,
    }
}

/// How far around the block hit a tool also harvests blocks of the same kind, in blocks along
/// the ground: 0 for a tool that takes one block at a time. Outcrops stand a few blocks apart,
/// so a short reach takes a tree trunk or a patch of moss and a long one several outcrops.
pub fn tool_reach(held_id: &str) -> i32 {
    match held_id {
        "baf2:nova_multitool" => 8,
        "baf2:starbore_drill" => 6,
        "baf2:vein_breaker" => 3,
        _ => 0,
    }
}

/// The tools that harvest the Wild, weakest first (`docs/WORLDS.md`, D-24): a node asks for
/// one of them and gives nothing to a weaker one. What opens a kind of ore is a tool the
/// player builds, never the tier of their Core.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tool {
    /// Anything, the bare hand included: trunks and plants.
    Hand,
    /// Any pickaxe.
    Pickaxe,
    /// A pickaxe of iron or better.
    IronPickaxe,
    IronHammer,
    VeinBreaker,
    StarboreDrill,
}

impl Tool {
    /// What the tool is called in "Il faut ... pour ce filon".
    pub const fn asked(self) -> &'static str {
        match self {
            Tool::Hand => "",
            Tool::Pickaxe => "une pioche",
            Tool::IronPickaxe => "une pioche en fer",
            Tool::IronHammer => "un Iron Hammer",
            Tool::VeinBreaker => "un Vein Breaker",
            Tool::StarboreDrill => "une Starbore Drill",
        }
    }

    /// The same, for the line under a block's name ("Demande : ...").
    pub const fn label(self) -> &'static str {
        match self {
            Tool::Hand => "",
            Tool::Pickaxe => "Pioche",
            Tool::IronPickaxe => "Pioche en fer",
            Tool::IronHammer => "Iron Hammer",
            Tool::VeinBreaker => "Vein Breaker",
            Tool::StarboreDrill => "Starbore Drill",
        }
    }
}

/// The strongest tool the item in hand stands for. A stronger tool does all a weaker one does.
pub fn tool_of(held_id: &str) -> Tool {
    match held_id {
        "baf2:nova_multitool" | "baf2:starbore_drill" => Tool::StarboreDrill,
        "baf2:vein_breaker" => Tool::VeinBreaker,
        "baf2:iron_hammer" => Tool::IronHammer,
        "minecraft:iron_pickaxe" | "minecraft:diamond_pickaxe" | "minecraft:netherite_pickaxe" => Tool::IronPickaxe,
        id if id.ends_with("_pickaxe") => Tool::Pickaxe,
        _ => Tool::Hand,
    }
}

/// The tool a block of the Wild asks for. Deposits and blocks that give nothing ask for none.
pub fn tool_for(block_id: &str) -> Tool {
    match block_id {
        "minecraft:coal_ore" | "minecraft:copper_ore" => Tool::Pickaxe,
        "minecraft:iron_ore" | "baf2:dusk_moss_stone" => Tool::IronPickaxe,
        "minecraft:gold_ore" => Tool::IronHammer,
        "minecraft:diamond_ore" | "baf2:voltite_ore" => Tool::VeinBreaker,
        "baf2:uranium_ore" | "baf2:comet_ore" | "baf2:comet_heart" | "baf2:isotope_comet_block" | "baf2:isotope_comet_heart" => {
            Tool::StarboreDrill
        }
        _ => Tool::Hand,
    }
}

/// The tool `block_id` asks for when the item in hand is too weak for it.
pub fn tool_missing(block_id: &str, held_id: &str) -> Option<Tool> {
    let need = tool_for(block_id);
    (tool_of(held_id) < need).then_some(need)
}

/// Told to a player who hits a node with a tool too weak for it.
pub fn tool_missing_message(need: Tool) -> String {
    format!("Il faut {} pour ce filon.", need.asked())
}

/// How far up and down a tool's reach goes, whatever its reach along the ground.
pub const TOOL_REACH_HEIGHT: i32 = 3;

/// Whether the block at `pos` is one of the `one_in` that carry their kind's extra item this
/// cycle. The same for every player, and different after each regeneration of the Wild.
pub fn carries_extra(pos: [i32; 3], wilds_seed: i64, one_in: u64) -> bool {
    if one_in <= 1 {
        return true;
    }
    let mut h = (wilds_seed as u64) ^ 0xA076_1D64_78BD_642F;
    for c in pos {
        h = (h ^ (c as i64 as u64)).wrapping_mul(0xE703_7ED1_A0B4_28DB);
        h ^= h >> 32;
    }
    h.is_multiple_of(one_in)
}

/// One harvest that went through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    /// Harvests this player still has on the block this cycle.
    pub left: u8,
    /// This player's first harvest of the block this cycle.
    pub first: bool,
}

/// How many times each player has harvested each block of the Wild during the current cycle.
///
/// Keyed by player, never by connection, so leaving and coming back does not recharge anything.
/// The server saves it with the world ([`HarvestBook::to_text`]), so a restart inside a cycle
/// does not recharge anything either.
#[derive(Default, Debug, PartialEq)]
pub struct HarvestBook {
    /// The Wild seed the counts below belong to.
    cycle_seed: i64,
    used: HashMap<u128, HashMap<[i32; 3], u8>>,
    seeds_taken: HashMap<u128, HashSet<[i32; 3]>>,
    /// The nodes each player has emptied, with the block they are shown in their place.
    emptied: HashMap<u128, HashMap<[i32; 3], &'static str>>,
    /// Something changed since the last [`HarvestBook::mark_saved`].
    unsaved: bool,
}

impl HarvestBook {
    /// Forgets every count when the Wild has regenerated since the last call.
    pub fn begin_cycle(&mut self, wilds_seed: i64) {
        if self.cycle_seed != wilds_seed {
            self.cycle_seed = wilds_seed;
            self.used.clear();
            self.seeds_taken.clear();
            self.emptied.clear();
            self.unsaved = true;
        }
    }

    /// Harvests `player` still has on the block at `pos`, which allows `charges` per cycle.
    pub fn left(&self, player: u128, pos: [i32; 3], charges: u8) -> u8 {
        let used = self
            .used
            .get(&player)
            .and_then(|m| m.get(&pos))
            .copied()
            .unwrap_or(0);
        charges.saturating_sub(used)
    }

    /// Counts one harvest of the block at `pos` by `player`, or answers `None` when the player
    /// has none left on it this cycle.
    pub fn take(&mut self, player: u128, pos: [i32; 3], charges: u8) -> Option<Taken> {
        let used = self.used.entry(player).or_default().entry(pos).or_insert(0);
        if *used >= charges {
            return None;
        }
        let first = *used == 0;
        *used += 1;
        self.unsaved = true;
        Some(Taken { left: charges - *used, first })
    }

    /// Whether `player` may take the Deposit Seed of the deposit at `pos`: once per cycle.
    pub fn take_seed(&mut self, player: u128, pos: [i32; 3]) -> bool {
        let taken = self.seeds_taken.entry(player).or_default().insert(pos);
        self.unsaved |= taken;
        taken
    }

    /// Gives `player` their harvests back on the block at `pos`: a new block was put there
    /// for them (a comet they called).
    pub fn recharge(&mut self, player: u128, pos: [i32; 3]) {
        if let Some(m) = self.used.get_mut(&player) {
            self.unsaved |= m.remove(&pos).is_some();
        }
        if let Some(m) = self.emptied.get_mut(&player) {
            self.unsaved |= m.remove(&pos).is_some();
        }
    }

    /// Remembers that `player` emptied the node at `pos`, and which block they see there now.
    pub fn set_emptied(&mut self, player: u128, pos: [i32; 3], look: &'static str) {
        self.unsaved |= self.emptied.entry(player).or_default().insert(pos, look) != Some(look);
    }

    /// The block `player` sees at `pos` in place of a node they emptied, if they emptied it.
    pub fn emptied_look(&self, player: u128, pos: [i32; 3]) -> Option<&'static str> {
        self.emptied.get(&player).and_then(|m| m.get(&pos)).copied()
    }

    /// The nodes `player` emptied within `radius` blocks of `center` along the ground, with the
    /// block shown in place of each.
    pub fn emptied_near(&self, player: u128, center: [i32; 3], radius: i32) -> Vec<([i32; 3], &'static str)> {
        let Some(m) = self.emptied.get(&player) else {
            return Vec::new();
        };
        m.iter()
            .filter(|(p, _)| (p[0] - center[0]).abs() <= radius && (p[2] - center[2]).abs() <= radius)
            .map(|(p, look)| (*p, *look))
            .collect()
    }

    /// Whether something changed since the book was last written out.
    pub fn unsaved(&self) -> bool {
        self.unsaved
    }

    /// The text of [`HarvestBook::to_text`] is safely kept: nothing is unsaved any more.
    pub fn mark_saved(&mut self) {
        self.unsaved = false;
    }

    /// Merges a Guest player's cycle harvest counters and emptied nodes into `target` so logging
    /// into an existing account never lets a player re-loot the same cycle (`P0-03`/`P1`).
    pub fn merge_player(&mut self, from: u128, to: u128) {
        if from == to {
            return;
        }
        let mut changed = false;
        if let Some(used_from) = self.used.remove(&from) {
            let dst = self.used.entry(to).or_default();
            for (pos, cnt) in used_from {
                let cur = dst.entry(pos).or_insert(0);
                *cur = (*cur).max(cnt);
            }
            changed = true;
        }
        if let Some(seeds_from) = self.seeds_taken.remove(&from) {
            let dst = self.seeds_taken.entry(to).or_default();
            dst.extend(seeds_from);
            changed = true;
        }
        if let Some(emptied_from) = self.emptied.remove(&from) {
            let dst = self.emptied.entry(to).or_default();
            for (pos, look) in emptied_from {
                dst.entry(pos).or_insert(look);
            }
            changed = true;
        }
        if changed {
            self.unsaved = true;
        }
    }

    /// The book as text, to be kept with the world. One line for the cycle, then one line per
    /// count: `u` a number of harvests, `s` a seed taken, `e` an emptied node.
    pub fn to_text(&self) -> String {
        let mut lines = vec![format!("v1 {}", self.cycle_seed)];
        for (player, m) in &self.used {
            for (p, used) in m {
                lines.push(format!("u {player:x} {} {} {} {used}", p[0], p[1], p[2]));
            }
        }
        for (player, set) in &self.seeds_taken {
            for p in set {
                lines.push(format!("s {player:x} {} {} {}", p[0], p[1], p[2]));
            }
        }
        for (player, m) in &self.emptied {
            for (p, look) in m {
                lines.push(format!("e {player:x} {} {} {} {look}", p[0], p[1], p[2]));
            }
        }
        lines[1..].sort_unstable();
        lines.join("\n")
    }

    /// The book a server wrote with [`HarvestBook::to_text`], when it belongs to the cycle of
    /// `wilds_seed`; an empty book of that cycle otherwise (another cycle, or text that cannot
    /// be read). A line that cannot be read is left out: at worst a node is given back.
    pub fn from_text(text: &str, wilds_seed: i64) -> Self {
        let mut book = Self { cycle_seed: wilds_seed, ..Self::default() };
        let mut lines = text.lines();
        if lines.next() != Some(format!("v1 {wilds_seed}").as_str()) {
            return book;
        }
        for line in lines {
            let f: Vec<&str> = line.split(' ').collect();
            let (Some(kind), Some(player)) = (f.first(), f.get(1).and_then(|s| u128::from_str_radix(s, 16).ok()))
            else {
                continue;
            };
            let coord = |i: usize| f.get(i).and_then(|s| s.parse::<i32>().ok());
            let (Some(x), Some(y), Some(z)) = (coord(2), coord(3), coord(4)) else {
                continue;
            };
            let pos = [x, y, z];
            match (*kind, f.get(5)) {
                ("u", Some(used)) => {
                    if let Ok(used) = used.parse::<u8>() {
                        book.used.entry(player).or_default().insert(pos, used);
                    }
                }
                ("s", None) => {
                    book.seeds_taken.entry(player).or_default().insert(pos);
                }
                ("e", Some(look)) => {
                    if let Some(look) = known_look(look) {
                        book.emptied.entry(player).or_default().insert(pos, look);
                    }
                }
                _ => {}
            }
        }
        book
    }
}

/// The `emptied` block of a node, by its name: a saved book names it, a running one points at it.
fn known_look(name: &str) -> Option<&'static str> {
    NODES.iter().map(|(_, def)| def.emptied).find(|look| *look == name)
}

/// The roll that decides what a creature killed in the Wild leaves.
pub fn kill_roll(entity: u32, tick: u64, wilds_seed: i64) -> u64 {
    let mut h = (wilds_seed as u64) ^ 0x8EBC_6AF0_9C88_C6E3 ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h = (h ^ u64::from(entity)).wrapping_mul(0xE703_7ED1_A0B4_28DB);
    h ^ (h >> 29)
}

/// The longest line the client shows above the hotbar without clipping it (`baf2-ui` clips a
/// status line at 62 characters over the world and at 60 over a screen).
pub const TOAST_MAX_CHARS: usize = 60;

/// Told to a player who hits a node they have emptied for this cycle.
pub const MSG_NODE_EMPTY: &str = horizon_baf2_proto::WILDS_NODE_EMPTY_HINT;

/// What the block a player looks at says under its name in the Wild: the harvests it still
/// holds for them this cycle, out of `charges`. `baf2-ui` clips that line at 34 characters.
pub fn look_line(left: u8, charges: u8) -> String {
    if left == 0 {
        "Épuisé jusqu'au prochain cycle".to_owned()
    } else {
        format!("Récolte : encore {left}/{charges} ce cycle")
    }
}

/// Harvests the Wild block `block_id` allows each player per cycle, when it is one that gives
/// something: a node of the table, or a deposit of a Drop Pad plaza.
pub fn charges_of(block_id: &str) -> Option<u8> {
    node_def(block_id)
        .map(|def| def.charges)
        .or_else(|| crate::recipes::is_deposit_block(block_id).then_some(DEPOSIT_CHARGES))
}

/// Told to a player who crouches on a deposit whose seed they already took this cycle.
pub const MSG_SEED_TAKEN: &str = "Graine déjà prise : une autre au prochain cycle des Wilds.";

/// The line shown after a harvest: what was gained (display name and count, in the order given),
/// then where the node stands. `blocks` is how many blocks gave something; `hit` is the harvests
/// left on the block that was hit and how many it allows per cycle. The node's state is said in
/// full when the line fits in [`TOAST_MAX_CHARS`], in short otherwise, and left out last.
pub fn harvest_message(gained: &[(String, u32)], blocks: u32, hit: Option<(u8, u8)>) -> String {
    let gained: Vec<String> = gained.iter().map(|(name, n)| format!("+{n} {name}")).collect();
    let gained = gained.join(" · ");
    let states: [String; 2] = if blocks > 1 {
        [format!("{blocks} blocs récoltés"), format!("{blocks} blocs")]
    } else {
        match hit {
            Some((left, charges)) if left > 0 => {
                [format!("encore {left}/{charges} ici"), format!("encore {left}/{charges}")]
            }
            _ => ["épuisé jusqu'au prochain cycle".to_owned(), "épuisé".to_owned()],
        }
    };
    states
        .iter()
        .map(|state| format!("{gained} · {state}"))
        .find(|line| line.chars().count() <= TOAST_MAX_CHARS)
        .unwrap_or(gained)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: u128 = 1;
    const BOB: u128 = 2;
    const POS: [i32; 3] = [120, 71, -40];

    #[test]
    fn every_node_block_gives_something() {
        for (block, _) in NODES {
            let def = node_def(block).unwrap_or_else(|| panic!("{block} has no node definition"));
            assert!(def.charges >= 1, "{block} can never be harvested");
            assert!(!def.drops.is_empty(), "{block} gives nothing");
            for (item, count) in def.drops {
                assert!(!item.is_empty() && *count >= 1, "{block} has an empty drop");
            }
            if let Some((item, one_in)) = def.carried {
                assert!(!item.is_empty() && one_in >= 1, "{block} carries an invalid extra");
            }
        }
        assert!(node_def("minecraft:stone").is_none());
        assert!(node_def("minecraft:grass_block").is_none());
        assert!(node_def("baf2:drop_pad").is_none());
    }

    #[test]
    fn node_blocks_are_listed_once() {
        let unique: HashSet<&str> = NODES.iter().map(|(id, _)| *id).collect();
        assert_eq!(unique.len(), NODES.len());
    }

    #[test]
    fn a_node_gives_its_charges_then_nothing() {
        let mut book = HarvestBook::default();
        book.begin_cycle(7);
        assert_eq!(book.left(ALICE, POS, 3), 3);
        assert_eq!(book.take(ALICE, POS, 3), Some(Taken { left: 2, first: true }));
        assert_eq!(book.take(ALICE, POS, 3), Some(Taken { left: 1, first: false }));
        assert_eq!(book.take(ALICE, POS, 3), Some(Taken { left: 0, first: false }));
        assert_eq!(book.take(ALICE, POS, 3), None);
        assert_eq!(book.left(ALICE, POS, 3), 0);
    }

    #[test]
    fn one_player_never_empties_a_node_for_another() {
        let mut book = HarvestBook::default();
        book.begin_cycle(7);
        while book.take(ALICE, POS, 4).is_some() {}
        assert_eq!(book.left(BOB, POS, 4), 4);
        assert_eq!(book.take(BOB, POS, 4), Some(Taken { left: 3, first: true }));
    }

    #[test]
    fn nodes_are_counted_one_by_one() {
        let mut book = HarvestBook::default();
        book.begin_cycle(7);
        while book.take(ALICE, POS, 2).is_some() {}
        let next = [POS[0] + 1, POS[1], POS[2]];
        assert_eq!(book.take(ALICE, next, 2), Some(Taken { left: 1, first: true }));
    }

    #[test]
    fn a_new_cycle_gives_every_node_back_and_the_same_cycle_does_not() {
        let mut book = HarvestBook::default();
        book.begin_cycle(7);
        while book.take(ALICE, POS, 2).is_some() {}
        assert!(book.take_seed(ALICE, POS));
        book.begin_cycle(7);
        assert_eq!(book.left(ALICE, POS, 2), 0);
        assert!(!book.take_seed(ALICE, POS));
        book.begin_cycle(8);
        assert_eq!(book.left(ALICE, POS, 2), 2);
        assert!(book.take_seed(ALICE, POS));
    }

    #[test]
    fn a_deposit_gives_its_seed_once_per_player() {
        let mut book = HarvestBook::default();
        book.begin_cycle(7);
        assert!(book.take_seed(ALICE, POS));
        assert!(!book.take_seed(ALICE, POS));
        assert!(book.take_seed(BOB, POS));
    }

    #[test]
    fn the_heart_of_a_called_comet_can_be_reached_and_gives_raw_uranium() {
        let heart = [40, 70, -12];
        let blocks = crate::called_comet_blocks(heart);
        assert_eq!(blocks[0], (heart, "baf2:isotope_comet_heart"));
        for (at, id) in blocks {
            // A harvested block stays in place: only the ground side of the heart may be closed.
            assert!(at == heart || at[1] < heart[1], "{at:?} closes the heart in");
            assert!(node_def(id).is_some(), "{id} gives nothing");
            assert_eq!(tool_missing(id, "baf2:starbore_drill"), None);
        }
        let given = node_def("baf2:isotope_comet_heart").unwrap().drops;
        assert!(given.iter().any(|(item, _)| *item == "baf2:raw_uranium"));
    }

    #[test]
    fn a_called_comet_can_be_harvested_again_by_its_caller_only() {
        let mut book = HarvestBook::default();
        book.begin_cycle(7);
        assert!(book.take(ALICE, POS, 1).is_some());
        assert!(book.take(BOB, POS, 1).is_some());
        book.recharge(ALICE, POS);
        assert_eq!(book.left(ALICE, POS, 1), 1);
        assert_eq!(book.left(BOB, POS, 1), 0);
    }

    #[test]
    fn better_tools_give_more_and_reach_further() {
        assert_eq!(tool_multiplier("minecraft:iron_pickaxe"), 1);
        assert_eq!(tool_multiplier(""), 1);
        assert!(tool_multiplier("baf2:vein_breaker") > tool_multiplier("minecraft:iron_pickaxe"));
        assert!(tool_multiplier("baf2:starbore_drill") > tool_multiplier("baf2:vein_breaker"));
        assert!(tool_multiplier("baf2:nova_multitool") > tool_multiplier("baf2:starbore_drill"));
        assert_eq!(tool_reach("minecraft:iron_pickaxe"), 0);
        assert_eq!(tool_reach("baf2:iron_hammer"), 0);
        assert!(tool_reach("baf2:starbore_drill") > tool_reach("baf2:vein_breaker"));
        assert!(tool_reach("baf2:nova_multitool") > tool_reach("baf2:starbore_drill"));
    }

    #[test]
    fn about_one_block_in_n_carries_the_extra_and_it_moves_each_cycle() {
        let count = |seed: i64| {
            (0..4000)
                .filter(|i| carries_extra([i % 97, 64 + i % 5, i / 13], seed, 5))
                .count()
        };
        let a = count(1234);
        assert!((600..=1000).contains(&a), "expected about 800 of 4000, got {a}");
        let same = (0..4000)
            .filter(|i| {
                let p = [i % 97, 64 + i % 5, i / 13];
                carries_extra(p, 1234, 5) == carries_extra(p, 99_999, 5)
            })
            .count();
        assert!(same < 3600, "the extra should not sit on the same blocks every cycle");
        assert!(carries_extra(POS, 1234, 1));
        assert!(carries_extra(POS, 1234, 0));
    }

    #[test]
    fn the_client_may_dig_exactly_the_blocks_that_give_something() {
        let shared: HashSet<&str> = horizon_baf2_proto::WILDS_HARVEST_BLOCKS.iter().copied().collect();
        assert_eq!(shared.len(), horizon_baf2_proto::WILDS_HARVEST_BLOCKS.len(), "a block is listed twice");
        for (block, _) in NODES {
            assert!(shared.contains(block), "{block} gives something but the client may not dig it");
        }
        for block in &shared {
            assert!(
                node_def(block).is_some() || crate::recipes::is_deposit_block(block),
                "{block} is listed for the client but gives nothing"
            );
        }
        let deposits = shared.iter().filter(|b| crate::recipes::is_deposit_block(b)).count();
        assert_eq!(deposits + NODES.len(), shared.len());
        assert_eq!(deposits, 7, "a deposit is missing from the shared list");
    }

    #[test]
    fn an_emptied_node_never_looks_like_a_node_except_a_field() {
        for (block, def) in NODES {
            if *block == "minecraft:wheat" {
                // A field just sown is the same block, younger.
                assert_eq!(def.emptied, "minecraft:wheat");
            } else {
                assert!(node_def(def.emptied).is_none(), "{block} would look harvestable once emptied");
                assert!(!crate::recipes::is_deposit_block(def.emptied));
            }
        }
    }

    #[test]
    fn the_book_survives_a_restart_inside_its_cycle_only() {
        let mut book = HarvestBook::default();
        book.begin_cycle(77);
        assert!(book.take(ALICE, POS, 2).is_some());
        assert!(book.take(ALICE, POS, 2).is_some());
        book.set_emptied(ALICE, POS, OAK.emptied);
        assert!(book.take(BOB, [1, -2, 3], 4).is_some());
        assert!(book.take_seed(BOB, [9, 9, 9]));
        assert!(book.unsaved());
        let text = book.to_text();
        book.mark_saved();
        assert!(!book.unsaved());

        let mut back = HarvestBook::from_text(&text, 77);
        assert!(!back.unsaved(), "a book just read has nothing to write");
        assert_eq!(back.left(ALICE, POS, 2), 0);
        assert_eq!(back.emptied_look(ALICE, POS), Some("minecraft:stripped_oak_log"));
        assert_eq!(back.left(BOB, [1, -2, 3], 4), 3);
        assert!(!back.take_seed(BOB, [9, 9, 9]), "the seed was already taken before the restart");
        assert_eq!(back.to_text(), text);

        // Another cycle, or text that cannot be read: nothing is kept.
        let other = HarvestBook::from_text(&text, 78);
        assert_eq!(other.left(ALICE, POS, 2), 2);
        assert_eq!(other.emptied_look(ALICE, POS), None);
        assert_eq!(HarvestBook::from_text("garbage", 77).left(ALICE, POS, 2), 2);
        let partly = HarvestBook::from_text("v1 77\nu zz 1 2 3 1\nu 1 78 71 -40 x\ne 1 120 71 -40 minecraft:tnt\nu 2 1 -2 3 1", 77);
        assert_eq!(partly.left(BOB, [1, -2, 3], 4), 3);
        assert_eq!(partly.emptied_look(ALICE, POS), None);
    }

    #[test]
    fn emptied_nodes_are_listed_around_a_player_and_forgotten_with_the_cycle() {
        let mut book = HarvestBook::default();
        book.begin_cycle(5);
        book.set_emptied(ALICE, [10, 70, 10], ROCK);
        book.set_emptied(ALICE, [300, 70, 10], ROCK);
        book.set_emptied(BOB, [11, 70, 10], DARK_ROCK);
        assert_eq!(book.emptied_near(ALICE, [0, 64, 0], 64), vec![([10, 70, 10], ROCK)]);
        assert_eq!(book.emptied_near(ALICE, [0, 64, 0], 400).len(), 2);
        book.recharge(ALICE, [10, 70, 10]);
        assert!(book.emptied_near(ALICE, [0, 64, 0], 64).is_empty());
        book.begin_cycle(6);
        assert!(book.emptied_near(BOB, [0, 64, 0], 64).is_empty());
    }

    #[test]
    fn the_line_under_a_block_looked_at_is_shown_whole() {
        for block in horizon_baf2_proto::WILDS_HARVEST_BLOCKS {
            let charges = charges_of(block).unwrap_or_else(|| panic!("{block} gives nothing"));
            for left in 0..=charges {
                let line = look_line(left, charges);
                assert!(line.chars().count() <= 34, "clipped by the client: {line}");
            }
        }
        assert_eq!(charges_of("minecraft:stone"), None);
        assert_eq!(look_line(0, 4), "Épuisé jusqu'au prochain cycle");
        assert_eq!(look_line(3, 4), "Récolte : encore 3/4 ce cycle");
    }

    fn fits(line: &str) -> bool {
        line.chars().count() <= TOAST_MAX_CHARS
    }

    #[test]
    fn every_line_told_in_the_wild_is_shown_whole() {
        for line in [
            MSG_NODE_EMPTY,
            MSG_SEED_TAKEN,
            crate::multiplayer::WILDS_NO_EDIT_REASON,
            crate::multiplayer::DEATH_KEEPS_ALL_MSG,
        ] {
            assert!(fits(line), "{} characters, clipped by the client: {line}", line.chars().count());
        }
    }

    /// What a node gives at once at most: its drops and its carried extra, with the best tool.
    fn gained(def: &NodeDef, blocks: u32) -> Vec<(String, u32)> {
        let name = horizon_baf2_proto::pretty_item_name;
        let mut out: Vec<(String, u32)> =
            def.drops.iter().map(|(item, n)| (name(item), n * 4 * blocks)).collect();
        if let Some((extra, _)) = def.carried {
            out.push((name(extra), blocks));
        }
        out
    }

    #[test]
    fn a_harvest_line_is_shown_whole_for_every_node() {
        for (block, def) in NODES {
            for (blocks, hit) in [(1, Some((0, def.charges))), (1, Some((1, def.charges))), (400, None)] {
                let line = harvest_message(&gained(def, blocks), blocks, hit);
                assert!(fits(&line), "{block}: {} characters: {line}", line.chars().count());
                assert!(line.starts_with('+'), "{block}: {line}");
            }
        }
    }

    #[test]
    fn a_harvest_line_says_where_the_node_stands_when_there_is_room() {
        let coal = [("Coal".to_owned(), 1)];
        assert_eq!(harvest_message(&coal, 1, Some((3, 4))), "+1 Coal · encore 3/4 ici");
        assert_eq!(harvest_message(&coal, 1, Some((0, 4))), "+1 Coal · épuisé jusqu'au prochain cycle");
        assert_eq!(harvest_message(&coal, 12, Some((0, 4))), "+1 Coal · 12 blocs récoltés");
        // Too long with the full state: the short one is said instead.
        let long = [("Isotope Shard Of The Comet".to_owned(), 8), ("Comet Shard".to_owned(), 4)];
        assert_eq!(
            harvest_message(&long, 1, Some((0, 2))),
            "+8 Isotope Shard Of The Comet · +4 Comet Shard · épuisé"
        );
    }
    #[test]
    fn each_ore_asks_for_a_tool_the_player_can_build_before_it() {
        use Tool::*;
        // The starter kit's iron pickaxe opens the first ores and nothing more.
        assert_eq!(tool_missing("minecraft:coal_ore", "minecraft:iron_pickaxe"), None);
        assert_eq!(tool_missing("minecraft:iron_ore", "minecraft:iron_pickaxe"), None);
        assert_eq!(tool_missing("minecraft:iron_ore", "minecraft:stone_pickaxe"), Some(IronPickaxe));
        assert_eq!(tool_missing("minecraft:coal_ore", ""), Some(Pickaxe));
        assert_eq!(tool_missing("minecraft:gold_ore", "minecraft:iron_pickaxe"), Some(IronHammer));
        assert_eq!(tool_missing("minecraft:gold_ore", "baf2:iron_hammer"), None);
        assert_eq!(tool_missing("baf2:voltite_ore", "baf2:iron_hammer"), Some(VeinBreaker));
        assert_eq!(tool_missing("minecraft:diamond_ore", "baf2:vein_breaker"), None);
        assert_eq!(tool_missing("baf2:uranium_ore", "baf2:vein_breaker"), Some(StarboreDrill));
        assert_eq!(tool_missing("baf2:isotope_comet_heart", "baf2:starbore_drill"), None);
        assert_eq!(tool_missing("baf2:comet_ore", "baf2:nova_multitool"), None);
        // Trunks and plants ask for nothing, and a stronger tool does all a weaker one does.
        for id in ["minecraft:oak_log", "minecraft:spruce_log", "minecraft:wheat", "minecraft:stone"] {
            assert_eq!(tool_missing(id, ""), None);
        }
        for (id, _) in NODES {
            assert_eq!(tool_missing(id, "baf2:nova_multitool"), None, "{id}");
            let need = tool_for(id);
            assert!(tool_missing_message(need).chars().count() <= TOAST_MAX_CHARS);
            assert!(format!("Demande : {}", need.label()).chars().count() <= 34);
        }
        // What a tool is made of never asks for the tool itself: the Iron Hammer is iron, the
        // Vein Breaker steel, motors and a Logic Board (gold, which the hammer opens), the
        // Starbore Star Alloy (Voltite and Moonstone, which the Vein Breaker opens).
        assert!(tool_for("minecraft:iron_ore") < IronHammer);
        assert!(tool_for("minecraft:gold_ore") < VeinBreaker);
        assert!(tool_for("baf2:voltite_ore") < StarboreDrill);
    }

    #[test]
    fn merge_player_transfers_harvest_state_without_allowing_reharvest() {
        let mut book = HarvestBook::default();
        book.begin_cycle(99);
        assert!(book.take(ALICE, POS, 2).is_some());
        assert!(book.take(ALICE, POS, 2).is_some());
        book.set_emptied(ALICE, POS, OAK.emptied);
        assert!(book.take_seed(ALICE, [5, 64, 5]));
        book.mark_saved();

        book.merge_player(ALICE, BOB);
        assert!(book.unsaved());
        assert_eq!(book.left(BOB, POS, 2), 0);
        assert_eq!(book.emptied_look(BOB, POS), Some(OAK.emptied));
        assert!(!book.take_seed(BOB, [5, 64, 5]));
        assert_eq!(book.left(ALICE, POS, 2), 2);
    }
}
