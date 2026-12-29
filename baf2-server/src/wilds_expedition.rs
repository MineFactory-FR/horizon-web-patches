//! What an expedition in the Wild gives and what stands in its way: the chests of its places,
//! the creatures of each biome, the masters of its wonders, the animals of its farms, and the
//! expedition streak (`docs/WORLDS.md`, 6.3, 6.5, 6.8 and D-25 to D-27).
//!
//! Everything a biome gives is what the Core tier it is made for asks next
//! ([`crate::wilds_plan::biome_tier`]), so a walk in the Wild moves the island forward.
//! Std only: the tables are tested without the game.

use std::collections::HashMap;

use crate::wilds_plan::biome_tier as wilds_biome_tier;

/// One line of a chest or of a creature's loot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loot {
    pub item: &'static str,
    pub count: u32,
    /// Whether the expedition streak raises the count.
    pub scales: bool,
}

const fn fixed(item: &'static str, count: u32) -> Loot {
    Loot { item, count, scales: false }
}

const fn scaled(item: &'static str, count: u32) -> Loot {
    Loot { item, count, scales: true }
}

/// What the chests of a tier hold: two common resources, an uncommon one, a rare one.
struct TierLoot {
    common: [Loot; 2],
    uncommon: Loot,
    rare: Loot,
}

/// By Core tier the biome is made for, from Tier 1. Each line is something the next Core
/// upgrade or its machines ask for.
const TIER_LOOT: [TierLoot; 5] = [
    // Tier 1, towards Tier 2: iron, glass and copper.
    TierLoot {
        common: [scaled("minecraft:raw_iron", 6), scaled("minecraft:coal", 6)],
        uncommon: scaled("minecraft:raw_copper", 5),
        rare: fixed("minecraft:glass", 4),
    },
    // Tier 2, towards Tier 3: wire, plates, gold and Relay Coils.
    TierLoot {
        common: [scaled("minecraft:raw_iron", 8), scaled("minecraft:raw_copper", 8)],
        uncommon: scaled("minecraft:raw_gold", 2),
        rare: fixed("baf2:relay_coil", 1),
    },
    // Tier 3, towards Tier 4: steel, Logic Boards and diamonds.
    TierLoot {
        common: [scaled("minecraft:raw_copper", 10), scaled("minecraft:raw_gold", 3)],
        uncommon: scaled("minecraft:coal", 12),
        rare: fixed("minecraft:diamond", 1),
    },
    // Tier 4, towards Tier 5: Voltite and diamonds.
    TierLoot {
        common: [scaled("baf2:raw_voltite", 3), scaled("minecraft:raw_gold", 4)],
        uncommon: fixed("minecraft:diamond", 1),
        rare: fixed("baf2:logic_board", 2),
    },
    // Tier 5 and beyond: Uranium, Voltite and diamonds.
    TierLoot {
        common: [scaled("baf2:raw_uranium", 2), scaled("baf2:raw_voltite", 4)],
        uncommon: fixed("minecraft:diamond", 2),
        rare: fixed("baf2:machine_hull", 1),
    },
];

fn tier_loot(biome: u8) -> &'static TierLoot {
    &TIER_LOOT[usize::from(wilds_biome_tier(biome).clamp(1, 5)) - 1]
}

/// The Deposit Seed the vaults of a biome keep: the resource its Core tier runs short of.
pub const fn vault_seed(biome: u8) -> &'static str {
    match biome {
        0 => "baf2:deposit_seed_coal",
        1 => "baf2:deposit_seed_copper",
        3 => "baf2:deposit_seed_iron",
        4 => "baf2:deposit_seed_gold",
        2 => "baf2:deposit_seed_voltite",
        _ => "baf2:deposit_seed_uranium",
    }
}

/// The lamp blocks found in the chests of a biome, to light an island at night: warm ones in the
/// green and burnt lands, pale ones in the wet, cold and comet ones. No bench makes them.
pub const fn lamps(biome: u8) -> &'static str {
    match biome {
        0 | 4 | 5 => "minecraft:glowstone",
        _ => "minecraft:sea_lantern",
    }
}

/// How many ranks of chests the Wild has, from 1 (`docs/WORLDS.md`, D-25).
pub const CHEST_RANKS: u8 = 5;

/// What a chest of each rank is called.
pub const CHEST_NAMES: [&str; CHEST_RANKS as usize] =
    ["Coffre de fortune", "Coffre d'expédition", "Coffre blindé", "Coffre voltaïque", "Coffre stellaire"];

/// The name of the chest of `rank`.
pub fn chest_name(rank: u8) -> &'static str {
    CHEST_NAMES[usize::from(rank.clamp(1, CHEST_RANKS)) - 1]
}

/// The item that opens a chest of `rank`, when it takes one, and what it is called. A player
/// uses one up the first time they open that chest in a cycle.
pub const fn chest_key(rank: u8) -> Option<(&'static str, &'static str)> {
    match rank {
        3 => Some(("baf2:wilds_key_iron", "Clé de fer")),
        4 => Some(("baf2:wilds_key_volt", "Passe voltaïque")),
        5 => Some(("baf2:wilds_key_star", "Sceau stellaire")),
        _ => None,
    }
}

/// Machine Parts in a chest of each rank: what the quests `t2_ruins` and `sq_old_works` count on.
pub const CHEST_MACHINE_PARTS: [u32; CHEST_RANKS as usize] = [1, 2, 4, 6, 8];

/// What a chest of `rank` holds in `biome` for one player, before the streak: the roll is the
/// player's own for that chest, so two players do not find the same thing. A chest of a higher
/// rank holds more of what the biome's tier asks, then what no lower chest holds; one chest in
/// five also holds the key of the rank above.
pub fn chest_loot(rank: u8, biome: u8, roll: u64) -> Vec<Loot> {
    let tier = tier_loot(biome);
    let rank = rank.clamp(1, CHEST_RANKS);
    let times = |loot: Loot, n: u32| Loot { count: loot.count * n, ..loot };
    let chance = |shift: u32, percent: u64| (roll >> shift) % 100 < percent;
    let parts = fixed("baf2:machine_parts", CHEST_MACHINE_PARTS[usize::from(rank) - 1]);
    let mut loot = match rank {
        1 => vec![tier.common[(roll % 2) as usize], parts, fixed("minecraft:coal", 4)],
        2 => vec![tier.common[0], tier.common[1], parts, tier.uncommon],
        3 => vec![times(tier.common[0], 2), tier.common[1], parts, tier.uncommon, tier.rare],
        4 => vec![times(tier.common[0], 2), times(tier.common[1], 2), parts, times(tier.uncommon, 2), tier.rare, fixed(vault_seed(biome), 1)],
        _ => vec![
            times(tier.common[0], 3),
            times(tier.common[1], 3),
            parts,
            times(tier.uncommon, 3),
            times(tier.rare, 2),
            fixed(vault_seed(biome), 2),
            fixed("baf2:machine_hull", 1),
        ],
    };
    if rank == 1 && chance(8, 40) {
        loot.push(tier.common[((roll + 1) % 2) as usize]);
    }
    if rank == 2 && chance(8, 35) {
        loot.push(tier.rare);
    }
    if rank == 3 && chance(8, 50) {
        loot.push(fixed(vault_seed(biome), 1));
    }
    if chance(24, 45) {
        loot.push(fixed(lamps(biome), 4 * u32::from(rank)));
    }
    if chance(16, 20)
        && let Some((key, _)) = chest_key(rank + 1)
    {
        loot.push(fixed(key, 1));
    }
    loot
}

/// The slots of a chest window of three rows the lines of a loot lie in, scattered by the roll
/// and never twice the same.
pub fn chest_slots(lines: usize, roll: u64) -> Vec<usize> {
    let mut free: Vec<usize> = (0..27).collect();
    let mut state = roll | 1;
    (0..lines.min(27))
        .map(|_| {
            state = state.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23) ^ 0xC2B2_AE3D_27D4_EB4F;
            free.swap_remove((state % free.len() as u64) as usize)
        })
        .collect()
}

/// How much more the lines that scale give at a streak, in percent (shared with the HUD).
pub use horizon_baf2_proto::wilds_streak_bonus_percent as streak_bonus_percent;

/// The count of one loot line for a player at `streak`.
pub fn loot_count(loot: Loot, streak: u32) -> u32 {
    if loot.scales {
        (loot.count * (100 + streak_bonus_percent(streak))).div_ceil(100)
    } else {
        loot.count
    }
}

/// A creature of the Wild: a base-game creature with its own name, strength and gear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Creature {
    pub name: &'static str,
    /// What its elite is called.
    pub elite_name: &'static str,
    /// The base-game creature it is made from.
    pub kind: &'static str,
    pub health: f64,
    pub damage: f64,
    /// Worn on the head: also what keeps the undead from burning in daylight.
    pub helmet: Option<&'static str>,
    pub hand: Option<&'static str>,
}

/// The health and damage of an elite, against the creature it is made from.
pub const ELITE_HEALTH: f64 = 2.2;
pub const ELITE_DAMAGE: f64 = 1.4;

const fn creature(
    name: &'static str,
    elite_name: &'static str,
    kind: &'static str,
    health: f64,
    damage: f64,
    helmet: Option<&'static str>,
    hand: Option<&'static str>,
) -> Creature {
    Creature { name, elite_name, kind, health, damage, helmet, hand }
}

/// The creatures of each biome, the common one first. Stronger from the quiet biomes outwards.
const BESTIARY: [&[Creature]; 7] = [
    // 0: Bois du Foudroyé
    &[
        creature("Rôdeur des bois", "Veneur des bois", "minecraft:zombie", 16.0, 2.0, Some("minecraft:leather_helmet"), None),
        creature("Tisseuse des bois", "Veneur des bois", "minecraft:spider", 14.0, 2.0, None, None),
    ],
    // 1: Mer de Sel
    &[
        creature("Momie de sel", "Capitaine des épaves", "minecraft:husk", 22.0, 3.0, None, None),
        creature("Pillard des épaves", "Capitaine des épaves", "minecraft:skeleton", 18.0, 2.5, Some("minecraft:chainmail_helmet"), Some("minecraft:bow")),
    ],
    // 2: Monts Fendus
    &[
        creature("Pillard des cimes", "Seigneur des cimes", "minecraft:vindicator", 32.0, 6.0, None, Some("minecraft:iron_axe")),
        creature("Arbalétrier des cimes", "Seigneur des cimes", "minecraft:pillager", 26.0, 4.0, None, Some("minecraft:crossbow")),
    ],
    // 3: Marais des Forges
    &[
        creature("Forgeron errant", "Maître-fondeur", "minecraft:zombie", 24.0, 3.5, Some("minecraft:iron_helmet"), Some("minecraft:stone_sword")),
        creature("Guetteur des forges", "Maître-fondeur", "minecraft:skeleton", 20.0, 3.0, Some("minecraft:chainmail_helmet"), Some("minecraft:bow")),
        creature("Vase vivante", "Maître-fondeur", "minecraft:slime", 16.0, 3.0, None, None),
        creature("Sorcière des marais", "Maître-fondeur", "minecraft:witch", 26.0, 3.0, None, None),
    ],
    // 4: Terres Ocres
    &[
        creature("Mineur perdu", "Contremaître", "minecraft:husk", 28.0, 4.5, None, Some("minecraft:iron_pickaxe")),
        creature("Tireur de la fosse", "Contremaître", "minecraft:skeleton", 22.0, 3.5, Some("minecraft:iron_helmet"), Some("minecraft:bow")),
        creature("Araignée des galeries", "Contremaître", "minecraft:cave_spider", 14.0, 3.0, None, None),
    ],
    // 5: Plateau des Cendres
    &[
        creature("Cendreux", "Seigneur des cendres", "minecraft:wither_skeleton", 36.0, 7.0, None, Some("minecraft:stone_sword")),
        creature("Braise vive", "Seigneur des cendres", "minecraft:husk", 34.0, 6.5, Some("minecraft:golden_helmet"), None),
        creature("Cube de magma", "Seigneur des cendres", "minecraft:magma_cube", 24.0, 6.0, None, None),
    ],
    // 6: Champ d'Impact
    &[
        creature("Veilleur d'impact", "Héraut de la comète", "minecraft:husk", 38.0, 7.5, Some("minecraft:iron_helmet"), Some("minecraft:iron_sword")),
        creature("Traqueur givré", "Héraut de la comète", "minecraft:stray", 30.0, 5.0, Some("minecraft:iron_helmet"), Some("minecraft:bow")),
    ],
];

/// The master of a place: one creature, taller and far stronger than the others of its biome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boss {
    pub creature: Creature,
    /// How many times taller than the creature it is made from.
    pub scale: f64,
}

/// The masters of the seven wonders, by biome.
const WONDER_BOSSES: [Boss; 7] = [
    Boss { creature: creature("Le Foudroyé", "Le Foudroyé", "minecraft:zombie", 110.0, 5.0, Some("minecraft:leather_helmet"), Some("minecraft:wooden_axe")), scale: 1.7 },
    Boss { creature: creature("Capitaine du Cargo", "Capitaine du Cargo", "minecraft:husk", 150.0, 6.0, Some("minecraft:chainmail_helmet"), Some("minecraft:iron_sword")), scale: 1.7 },
    Boss { creature: creature("Le Péager", "Le Péager", "minecraft:vindicator", 260.0, 10.0, None, Some("minecraft:iron_axe")), scale: 1.8 },
    Boss { creature: creature("Maître de Forge", "Maître de Forge", "minecraft:wither_skeleton", 180.0, 7.0, Some("minecraft:iron_helmet"), Some("minecraft:iron_axe")), scale: 1.6 },
    Boss { creature: creature("Le Contremaître", "Le Contremaître", "minecraft:husk", 220.0, 8.0, Some("minecraft:golden_helmet"), Some("minecraft:iron_pickaxe")), scale: 1.9 },
    Boss { creature: creature("Forgeron du Cratère", "Forgeron du Cratère", "minecraft:wither_skeleton", 320.0, 11.0, Some("minecraft:golden_helmet"), Some("minecraft:iron_axe")), scale: 2.0 },
    Boss { creature: creature("Gardien du Cœur", "Gardien du Cœur", "minecraft:husk", 360.0, 12.0, Some("minecraft:diamond_helmet"), Some("minecraft:diamond_sword")), scale: 2.0 },
];

/// The master of a place of `biome`: the one of its wonder, or a lesser one for a bunker.
pub fn boss_of(biome: u8, wonder: bool) -> Boss {
    let index = usize::from(biome).min(WONDER_BOSSES.len() - 1);
    if wonder {
        return WONDER_BOSSES[index];
    }
    let base = creatures_of(biome)[0];
    Boss {
        creature: Creature { name: "Gardien du bunker", elite_name: "Gardien du bunker", health: base.health * 4.0, damage: base.damage * 1.5, ..base },
        scale: 1.4,
    }
}

/// What the master of a place leaves to the player who beats it: a lot of what the biome's tier
/// asks, a Deposit Seed, and one time in three the key of the best chest of its biome.
pub fn boss_loot(biome: u8, wonder: bool, roll: u64) -> Vec<Loot> {
    let tier = tier_loot(biome);
    let mut loot = vec![
        fixed("baf2:machine_parts", if wonder { 8 } else { 4 }),
        fixed(tier.common[0].item, tier.common[0].count * 2),
        tier.rare,
    ];
    if wonder {
        loot.push(fixed(vault_seed(biome), 1));
    }
    let best = (crate::wilds_sites::rank(wilds_biome_tier(biome), 2)).min(CHEST_RANKS);
    if roll % 100 < 34
        && let Some((key, _)) = chest_key(best)
    {
        loot.push(fixed(key, 1));
    }
    loot
}

/// What an animal of the Wild's farms gives when it is tended (`docs/WORLDS.md`, D-26): hit or
/// clicked, it gives this and is not hurt, a set number of times per player and per cycle.
pub struct AnimalYield {
    pub name: &'static str,
    pub drops: &'static [(&'static str, u32)],
}

/// By animal, in the order of [`crate::wilds_kit::ANIMALS`].
pub const ANIMAL_YIELDS: [AnimalYield; 5] = [
    AnimalYield { name: "Vache", drops: &[("minecraft:leather", 1), ("minecraft:beef", 1)] },
    AnimalYield { name: "Mouton", drops: &[("minecraft:white_wool", 2), ("minecraft:mutton", 1)] },
    AnimalYield { name: "Cochon", drops: &[("minecraft:porkchop", 2)] },
    AnimalYield { name: "Poule", drops: &[("minecraft:feather", 2), ("minecraft:egg", 1)] },
    AnimalYield { name: "Lapin", drops: &[("minecraft:rabbit_hide", 1), ("minecraft:rabbit", 1)] },
];

/// How many times one player tends one animal per cycle.
pub const ANIMAL_CHARGES: u8 = 3;

/// The creatures of `biome`, the common one first.
pub fn creatures_of(biome: u8) -> &'static [Creature] {
    BESTIARY[usize::from(biome).min(BESTIARY.len() - 1)]
}

/// The creature a roll picks in `biome`: the common one two times in three.
pub fn pick_creature(biome: u8, roll: u64) -> Creature {
    let list = creatures_of(biome);
    if list.len() > 1 && roll.is_multiple_of(3) { list[1 + (roll / 3) as usize % (list.len() - 1)] } else { list[0] }
}

/// What a creature of `biome` leaves to the player who kills it, for a roll: one resource of
/// the biome's tier, and sometimes a Machine Parts. An elite always leaves both, doubled.
pub fn creature_loot(biome: u8, elite: bool, roll: u64) -> Vec<Loot> {
    let tier = tier_loot(biome);
    let resource = tier.common[(roll % 2) as usize].item;
    if elite {
        return vec![fixed(resource, 4), fixed("baf2:machine_parts", 2)];
    }
    let mut loot = Vec::new();
    if (roll >> 8) % 100 < 55 {
        loot.push(fixed(resource, 1));
    }
    if (roll >> 16) % 100 < 6 + 3 * u64::from(wilds_biome_tier(biome)) {
        loot.push(fixed("baf2:machine_parts", 1));
    }
    loot
}

/// Creatures a player is paid for per cycle. Past it a kill leaves nothing: what the Wild
/// gives is counted per player (`docs/WORLDS.md`, D-10), creatures included.
pub const KILL_LOOT_PER_CYCLE: u32 = 60;
/// Upper bound on persisted expedition streaks so long-lived worlds stay bounded in memory & SQLite.
pub const MAX_TRACKED_STREAKS: usize = 4096;

/// Creatures that roam near one player outside the monuments, by biome: more where PvP is on.
pub const fn ambient_budget(biome: u8) -> usize {
    match biome {
        0 => 1,
        1 | 3 | 4 => 2,
        _ => 3,
    }
}

/// The expedition streaks and the kills each player was paid for this cycle.
///
/// A streak is the chests a player opened in the Wild since their last death there. It lasts
/// from one cycle to the next and is the only thing a death in the Wild costs (Q-12).
#[derive(Default, Debug, PartialEq)]
pub struct ExpeditionBook {
    cycle_seed: i64,
    streaks: HashMap<u128, u32>,
    kills: HashMap<u128, u32>,
    unsaved: bool,
}

impl ExpeditionBook {
    /// A new cycle pays kills again. The streaks stay (zero entries pruned and capped).
    pub fn begin_cycle(&mut self, seed: i64) {
        if self.cycle_seed != seed {
            self.cycle_seed = seed;
            self.unsaved |= !self.kills.is_empty();
            self.kills.clear();
            self.prune_streaks(MAX_TRACKED_STREAKS);
        }
    }

    /// Removes zero-streak entries and bounds `streaks` to `max_entries` (keeping highest streaks).
    pub fn prune_streaks(&mut self, max_entries: usize) {
        let before = self.streaks.len();
        self.streaks.retain(|_, v| *v > 0);
        if self.streaks.len() > max_entries {
            let mut entries: Vec<(u128, u32)> = self.streaks.iter().map(|(&k, &v)| (k, v)).collect();
            entries.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            entries.truncate(max_entries);
            self.streaks = entries.into_iter().collect();
        }
        if self.streaks.len() != before {
            self.unsaved = true;
        }
    }

    /// Removes a deleted/expired player's expedition state from the book.
    #[allow(dead_code)]
    pub fn remove_player(&mut self, player: u128) {
        let removed_s = self.streaks.remove(&player).is_some();
        let removed_k = self.kills.remove(&player).is_some();
        self.unsaved |= removed_s || removed_k;
    }

    pub fn streak(&self, player: u128) -> u32 {
        self.streaks.get(&player).copied().unwrap_or(0)
    }

    /// One more chest opened. Returns the new streak.
    pub fn chest_opened(&mut self, player: u128) -> u32 {
        let streak = self.streaks.entry(player).or_insert(0);
        *streak = streak.saturating_add(1);
        let val = *streak;
        if self.streaks.len() > MAX_TRACKED_STREAKS {
            self.prune_streaks(MAX_TRACKED_STREAKS);
        }
        self.unsaved = true;
        val
    }

    /// The player died in the Wild. Returns the streak they lost.
    pub fn died(&mut self, player: u128) -> u32 {
        let lost = self.streaks.remove(&player).unwrap_or(0);
        self.unsaved |= lost > 0;
        lost
    }

    /// Whether this kill is still paid this cycle; counts it when it is.
    pub fn pay_kill(&mut self, player: u128) -> bool {
        let kills = self.kills.entry(player).or_insert(0);
        if *kills >= KILL_LOOT_PER_CYCLE {
            return false;
        }
        *kills += 1;
        self.unsaved = true;
        true
    }

    pub fn unsaved(&self) -> bool {
        self.unsaved
    }

    pub fn mark_saved(&mut self) {
        self.unsaved = false;
    }

    /// Merges a Guest's expedition streak (taking max so progress is never lost and never doubled)
    /// and cycle paid-kill count (capped at `KILL_LOOT_PER_CYCLE`) into `target`, pruning the dead Guest key.
    pub fn merge_player(&mut self, from: u128, to: u128) {
        if from == to {
            return;
        }
        let mut changed = false;
        if let Some(from_streak) = self.streaks.remove(&from) {
            let dst = self.streaks.entry(to).or_insert(0);
            *dst = (*dst).max(from_streak);
            changed = true;
        }
        if let Some(from_kills) = self.kills.remove(&from) {
            let dst = self.kills.entry(to).or_insert(0);
            *dst = dst.saturating_add(from_kills).min(KILL_LOOT_PER_CYCLE);
            changed = true;
        }
        if changed {
            self.unsaved = true;
        }
    }

    /// The book as text, saved with the world: `v1 <seed>`, then `s <player> <streak>` and
    /// `k <player> <kills>` lines.
    pub fn to_text(&self) -> String {
        let mut out = format!("v1 {}\n", self.cycle_seed);
        let mut lines: Vec<String> = self
            .streaks
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(p, n)| format!("s {p:032x} {n}"))
            .chain(self.kills.iter().map(|(p, n)| format!("k {p:032x} {n}")))
            .collect();
        lines.sort_unstable();
        out.push_str(&lines.join("\n"));
        out
    }

    /// Reads a saved book. A text that is not one gives an empty book.
    pub fn from_text(text: &str) -> Self {
        let mut book = Self::default();
        let mut lines = text.lines();
        let Some(seed) = lines.next().and_then(|l| l.strip_prefix("v1 ")).and_then(|s| s.trim().parse().ok()) else {
            return book;
        };
        book.cycle_seed = seed;
        for line in lines {
            let mut parts = line.split_whitespace();
            let (Some(tag), Some(player), Some(count)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let (Ok(player), Ok(count)) = (u128::from_str_radix(player, 16), count.parse::<u32>()) else {
                continue;
            };
            match tag {
                "s" if count > 0 => {
                    book.streaks.insert(player, count);
                }
                "k" if count > 0 => {
                    book.kills.insert(player, count.min(KILL_LOOT_PER_CYCLE));
                }
                _ => {}
            }
        }
        book
    }
}

/// Told to a player who opens a chest they have emptied this cycle.
pub const MSG_CHEST_EMPTY: &str = "Coffre vidé : il se remplira au prochain cycle des Wilds.";

/// Told to a player who opens a chest while creatures still keep it.
pub fn chest_sealed_message(guards: usize) -> String {
    if guards == 1 {
        "Coffre gardé : il reste 1 gardien à vaincre tout près.".to_owned()
    } else {
        format!("Coffre gardé : il reste {guards} gardiens à vaincre tout près.")
    }
}

/// Told to a player who opens a chest without the item it takes.
pub fn chest_locked_message(rank: u8) -> String {
    match chest_key(rank) {
        Some((_, key)) => format!("{} : il faut un objet « {key} ».", chest_name(rank)),
        None => String::new(),
    }
}

/// What the block of a chest says under its name. `baf2-ui` clips that line at 34 characters.
pub fn chest_look_line(rank: u8, unlocked: bool, emptied: bool) -> String {
    if emptied {
        return "Vidé pour ce cycle".to_owned();
    }
    match chest_key(rank) {
        Some((_, key)) if !unlocked => format!("Demande : {key}"),
        _ => "Clic droit pour l'ouvrir".to_owned(),
    }
}

/// Told to a player who dies in the Wild with a streak.
pub fn streak_lost_message(lost: u32) -> String {
    format!("Série d'expédition perdue ({lost}) : le butin repart de la base.")
}

/// The line shown when a chest is opened for the first time in a cycle: its name, then the
/// streak it adds to. The streak is left out when the line would not fit above the hotbar.
pub fn chest_message(rank: u8, streak: u32) -> String {
    let base = format!("{} ouvert", chest_name(rank));
    let full = format!("{base} · série {streak} (+{} %)", streak_bonus_percent(streak));
    if full.chars().count() <= crate::wilds_harvest::TOAST_MAX_CHARS { full } else { base }
}

/// The line shown after an animal is tended: what it gave and how many times are left.
pub fn animal_message(gained: &[(String, u32)], left: u8) -> String {
    let gained: Vec<String> = gained.iter().map(|(name, n)| format!("+{n} {name}")).collect();
    let base = gained.join(", ");
    let full = match left {
        0 => format!("{base} · plus rien ce cycle"),
        n => format!("{base} · encore {n} fois ce cycle"),
    };
    if full.chars().count() <= crate::wilds_harvest::TOAST_MAX_CHARS { full } else { base }
}

/// Told to a player who tends an animal that has nothing left for them this cycle.
pub const MSG_ANIMAL_EMPTY: &str = "Cet animal n'a plus rien pour toi avant le prochain cycle.";

/// Legacy directional helper kept for unit coverage; the live Wilds HUD uses `monument_name` +
/// `monument_target` and renders a 60 FPS vector compass arrow instead of written directions.
#[allow(dead_code)]
pub fn place_hint(name: &str, dx: f64, dz: f64, yaw: f32) -> String {
    let distance = dx.hypot(dz).round() as i64;
    if distance <= 12 {
        return format!("{name} : ici");
    }
    // The bearing of the monument, as the game counts yaw: 0 to +z, 90 to -x.
    let bearing = (-dx).atan2(dz).to_degrees();
    let turn = (bearing - f64::from(yaw)).rem_euclid(360.0);
    let way = match turn {
        t if !(22.5..337.5).contains(&t) => "devant",
        t if t < 67.5 => "dev. dr.",
        t if t < 112.5 => "à droite",
        t if t < 157.5 => "arr. dr.",
        t if t < 202.5 => "derrière",
        t if t < 247.5 => "arr. g.",
        t if t < 292.5 => "à gauche",
        _ => "dev. g.",
    };
    format!("{name} : {distance} m, {way}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The longest hint the Wild's badge shows whole (`baf2-ui` clips it there).
    const HINT_MAX_CHARS: usize = 34;
    const RECIPES_SRC: &str = include_str!("recipes.rs");
    const HARVEST_SRC: &str = include_str!("wilds_harvest.rs");

    fn known_item(id: &str) -> bool {
        let quoted = format!("\"{id}\"");
        RECIPES_SRC.contains(&quoted) || HARVEST_SRC.contains(&quoted) || (0..7).any(|biome| lamps(biome) == id)
    }

    #[test]
    fn every_loot_line_is_an_item_the_game_knows() {
        let key = |item: &str| (3..=CHEST_RANKS).any(|rank| chest_key(rank).is_some_and(|(id, _)| id == item));
        for biome in 0..7u8 {
            for rank in 1..=CHEST_RANKS {
                for roll in 0..200u64 {
                    let loot = chest_loot(rank, biome, roll.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    assert!(loot.len() >= 3 && loot.len() <= 9, "a chest of {} lines", loot.len());
                    for line in loot {
                        assert!(line.count > 0 && line.count <= 64, "{} x{}", line.item, line.count);
                        assert!(key(line.item) || known_item(line.item), "{} is not an item of the game", line.item);
                    }
                }
            }
            for roll in 0..400u64 {
                let roll = roll.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                for line in creature_loot(biome, roll % 7 == 0, roll).into_iter().chain(boss_loot(biome, roll % 2 == 0, roll)) {
                    assert!(key(line.item) || known_item(line.item), "{} is not an item of the game", line.item);
                }
            }
        }
    }

    #[test]
    fn a_higher_chest_holds_more_and_only_the_last_three_take_a_key() {
        assert_eq!(chest_key(1), None);
        assert_eq!(chest_key(2), None);
        // The client and the recipes read the same chests and keys from the shared crate.
        for rank in 1..=CHEST_RANKS {
            assert_eq!(chest_key(rank).map(|(id, _)| id), horizon_baf2_proto::wilds_chest_key(rank));
            let block = crate::wilds_kit::SPECS[usize::from(crate::wilds_kit::chest_block(rank))].id;
            assert_eq!(horizon_baf2_proto::wilds_chest_rank(block), Some(rank));
        }
        assert_eq!(crate::wilds_kit::SPECS[usize::from(crate::wilds_kit::TABLET)].id, horizon_baf2_proto::WILDS_TABLET_BLOCK);
        for rank in 3..=CHEST_RANKS {
            let (key, name) = chest_key(rank).unwrap();
            assert!(key.starts_with("baf2:wilds_key_"));
            assert!(chest_locked_message(rank).contains(name));
            assert!(chest_locked_message(rank).chars().count() <= crate::wilds_harvest::TOAST_MAX_CHARS);
            assert!(chest_look_line(rank, false, false).chars().count() <= 34);
        }
        let worth = |rank: u8, biome: u8| -> u32 {
            (0..50u64).map(|r| chest_loot(rank, biome, r * 7919).iter().map(|l| l.count).sum::<u32>()).sum()
        };
        for biome in 0..7u8 {
            for rank in 1..CHEST_RANKS {
                assert!(worth(rank, biome) < worth(rank + 1, biome), "rank {rank} of biome {biome}");
            }
            // Every chest holds Machine Parts: `t2_ruins` sends players to any of them.
            for rank in 1..=CHEST_RANKS {
                assert!(chest_loot(rank, biome, 3).iter().any(|l| l.item == "baf2:machine_parts"));
            }
            // `sq_old_works`: the armoured chests hold at least 4 Machine Parts, the two best ones a seed.
            assert!(chest_loot(4, biome, 3).iter().any(|l| l.item.starts_with("baf2:deposit_seed_")));
            assert!(crate::recipes::recycler_seed_output(vault_seed(biome)).is_some(), "the seed of biome {biome}");
        }
        // The key of the rank above is found one time in five, never the key of the chest itself.
        let found = (0..1000u64).filter(|r| chest_loot(2, 0, r << 16).iter().any(|l| l.item == "baf2:wilds_key_iron")).count();
        assert!((150..=250).contains(&found), "{found} keys in 1000 chests");
        assert!((0..1000u64).all(|r| chest_loot(5, 6, r << 16).iter().all(|l| !l.item.starts_with("baf2:wilds_key_"))));
        // Tier 3 asks for Relay Coils: the Tier 2 biomes hold some. The outer biomes hold Voltite and Uranium.
        for biome in [1u8, 3] {
            assert!(chest_loot(3, biome, 0).iter().any(|l| l.item == "baf2:relay_coil"));
        }
        assert!(chest_loot(1, 2, 0).iter().any(|l| l.item == "baf2:raw_voltite" || l.item == "minecraft:raw_gold"));
        assert!(chest_loot(2, 5, 0).iter().any(|l| l.item == "baf2:raw_uranium"));
    }

    #[test]
    fn the_lines_of_a_chest_lie_in_different_slots() {
        for roll in 0..300u64 {
            let slots = chest_slots(9, roll.wrapping_mul(0xD6E8_FEB8_6659_FD93));
            let mut seen = slots.clone();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), 9);
            assert!(slots.iter().all(|s| *s < 27));
        }
        assert_ne!(chest_slots(5, 1), chest_slots(5, 2));
    }

    #[test]
    fn a_master_is_far_stronger_than_the_creatures_of_its_biome() {
        for biome in 0..7u8 {
            let common = creatures_of(biome)[0];
            for wonder in [true, false] {
                let boss = boss_of(biome, wonder);
                assert!(boss.creature.health >= common.health * 3.0, "the master of biome {biome}");
                assert!(boss.scale > 1.2 && boss.scale <= 2.0);
                assert!(boss.creature.name.chars().count() <= 22);
                assert!(!boss_loot(biome, wonder, 5).is_empty());
            }
        }
        assert_eq!(ANIMAL_YIELDS.len(), crate::wilds_kit::ANIMALS.len());
        assert!(animal_message(&[("Leather".to_owned(), 1)], 2).contains("encore 2 fois"));
        assert!(MSG_ANIMAL_EMPTY.chars().count() <= crate::wilds_harvest::TOAST_MAX_CHARS);
        assert!(MSG_CHEST_EMPTY.chars().count() <= crate::wilds_harvest::TOAST_MAX_CHARS);
        assert!(chest_sealed_message(3).chars().count() <= crate::wilds_harvest::TOAST_MAX_CHARS);
    }

    #[test]
    fn the_streak_raises_the_loot_up_to_twice_and_a_death_ends_it() {
        let line = scaled("minecraft:raw_iron", 6);
        assert_eq!(loot_count(line, 0), 6);
        assert_eq!(loot_count(line, 1), 7);
        assert_eq!(loot_count(line, 10), 12);
        assert_eq!(loot_count(line, 50), 12);
        assert_eq!(loot_count(fixed("baf2:machine_parts", 6), 10), 6);

        let mut book = ExpeditionBook::default();
        book.begin_cycle(7);
        assert_eq!(book.chest_opened(1), 1);
        assert_eq!(book.chest_opened(1), 2);
        assert_eq!(book.chest_opened(2), 1);
        // A new cycle keeps the streak.
        book.begin_cycle(8);
        assert_eq!(book.streak(1), 2);
        assert_eq!(book.died(1), 2);
        assert_eq!(book.streak(1), 0);
        assert_eq!(book.died(1), 0);
        assert_eq!(book.streak(2), 1);
    }

    #[test]
    fn kills_are_paid_a_set_number_of_times_per_cycle() {
        let mut book = ExpeditionBook::default();
        book.begin_cycle(1);
        for _ in 0..KILL_LOOT_PER_CYCLE {
            assert!(book.pay_kill(9));
        }
        assert!(!book.pay_kill(9));
        assert!(book.pay_kill(10));
        book.begin_cycle(2);
        assert!(book.pay_kill(9));
    }

    #[test]
    fn the_book_survives_a_restart() {
        let mut book = ExpeditionBook::default();
        book.begin_cycle(-42);
        book.chest_opened(0xABCD);
        book.chest_opened(0xABCD);
        book.pay_kill(0xABCD);
        book.pay_kill(77);
        let mut read = ExpeditionBook::from_text(&book.to_text());
        assert!(!read.unsaved());
        book.mark_saved();
        assert_eq!(read, book);
        assert_eq!(read.streak(0xABCD), 2);
        read.begin_cycle(-42);
        assert_eq!(read.kills.get(&77), Some(&1));
        assert_eq!(ExpeditionBook::from_text("nonsense"), ExpeditionBook::default());
    }

    #[test]
    fn creatures_get_stronger_outwards_and_none_burns_in_daylight() {
        let strength = |biome: u8| creatures_of(biome)[0].health * creatures_of(biome)[0].damage;
        assert!(strength(0) < strength(1) && strength(1) < strength(4) && strength(4) < strength(2));
        assert!(strength(2) < strength(5) && strength(5) < strength(6));
        for biome in 0..7u8 {
            assert!(ambient_budget(biome) >= 1);
            for c in creatures_of(biome) {
                let burns = matches!(c.kind, "minecraft:zombie" | "minecraft:skeleton" | "minecraft:stray");
                assert!(!burns || c.helmet.is_some(), "{} would burn in daylight", c.name);
                assert!(c.name.chars().count() <= 22 && c.elite_name.chars().count() <= 22);
            }
            for roll in 0..30u64 {
                assert!(creatures_of(biome).contains(&pick_creature(biome, roll)));
            }
        }
    }

    #[test]
    fn every_line_shown_fits_where_it_is_shown() {
        let max = crate::wilds_harvest::TOAST_MAX_CHARS;
        assert!(streak_lost_message(4_000).chars().count() <= max + 8);
        for rank in 1..=CHEST_RANKS {
            assert!(chest_message(rank, 10).chars().count() <= max);
            assert!(chest_name(rank).chars().count() <= 24, "the title of a chest window");
            for (unlocked, emptied) in [(false, false), (true, false), (true, true)] {
                assert!(chest_look_line(rank, unlocked, emptied).chars().count() <= 34);
            }
        }
        assert_eq!(chest_message(2, 3), "Coffre d'expédition ouvert · série 3 (+30 %)");
        for kind in crate::wilds_plan::SiteKind::ALL {
            // Three digits of distance, every way round.
            for yaw in (0..360).step_by(15) {
                let hint = place_hint(kind.short(), 150.0, 150.0, yaw as f32);
                assert!(hint.chars().count() <= HINT_MAX_CHARS, "clipped by the badge: {hint}");
            }
        }
    }

    #[test]
    fn the_hint_points_the_way_from_where_the_player_looks() {
        // Yaw 0 looks to +z, yaw 90 to -x, as the game counts.
        assert_eq!(place_hint("Mine", 0.0, 80.0, 0.0), "Mine : 80 m, devant");
        assert_eq!(place_hint("Mine", 0.0, -80.0, 0.0), "Mine : 80 m, derrière");
        assert_eq!(place_hint("Mine", -80.0, 0.0, 0.0), "Mine : 80 m, à droite");
        assert_eq!(place_hint("Mine", 80.0, 0.0, 0.0), "Mine : 80 m, à gauche");
        assert_eq!(place_hint("Mine", -80.0, 0.0, 90.0), "Mine : 80 m, devant");
        assert_eq!(place_hint("Mine", 3.0, 4.0, 0.0), "Mine : ici");
    }

    #[test]
    fn merge_player_preserves_higher_streak_and_sums_kills() {
        let mut book = ExpeditionBook::default();
        book.begin_cycle(55);
        for _ in 0..5 {
            book.chest_opened(1);
        }
        for _ in 0..4 {
            book.pay_kill(1);
        }
        for _ in 0..2 {
            book.chest_opened(2);
        }
        for _ in 0..3 {
            book.pay_kill(2);
        }
        book.mark_saved();

        book.merge_player(1, 2);
        assert!(book.unsaved());
        assert_eq!(book.streak(1), 0);
        assert_eq!(book.streak(2), 5);
        assert_eq!(book.kills.get(&1), None);
        assert_eq!(book.kills.get(&2), Some(&7));
    }

    #[test]
    fn prune_streaks_drops_zeros_and_keeps_highest_within_cap() {
        let mut book = ExpeditionBook::from_text("v1 9\ns 00000000000000000000000000000001 0\ns 00000000000000000000000000000002 4\n");
        assert_eq!(book.streaks.len(), 1);
        assert_eq!(book.streak(2), 4);
        book.streaks.insert(10, 0);
        book.streaks.insert(11, 1);
        book.streaks.insert(12, 9);
        book.streaks.insert(13, 3);
        book.prune_streaks(2);
        assert_eq!(book.streaks.len(), 2);
        assert_eq!(book.streak(12), 9);
        assert_eq!(book.streak(2), 4);
        assert_eq!(book.streak(11), 0);
        book.remove_player(12);
        assert_eq!(book.streak(12), 0);
    }
}
