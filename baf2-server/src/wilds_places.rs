//! What the places of the Wild remember during a cycle: what each player took from each chest,
//! which gates stand open, which traps were sprung, and what the tablets say
//! (`docs/WORLDS.md`, D-25 and D-28).
//!
//! A chest is not a crate that pays once: it opens a window with what it holds for that player,
//! and the player takes what they want, now or later in the cycle. What they took is kept per
//! player and per chest, with the world, so leaving and coming back gives nothing twice.
//! Std only: tested without the game.

use std::collections::HashMap;

use crate::wilds_expedition::{self, Loot};
use crate::wilds_plan::{Plan, SiteKind};

/// The roll of one player for one chest of one cycle: what they find in it and where.
pub fn chest_roll(seed: i64, pos: [i32; 3], player: u128) -> u64 {
    let mut h = (seed as u64) ^ 0xC0FF_EE00_5EED_1E55 ^ (player as u64) ^ ((player >> 64) as u64).rotate_left(29);
    for c in pos {
        h = (h ^ (c as i64 as u64)).wrapping_mul(0xE703_7ED1_A0B4_28DB);
        h ^= h >> 31;
    }
    h
}

/// One stack of a chest, as one player finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChestLine {
    pub item: &'static str,
    pub count: u32,
    /// The slot of the chest's window it lies in.
    pub slot: usize,
}

/// What the chest of `rank` at `pos` holds for `player` this cycle, opened at `streak`.
pub fn chest_lines(seed: i64, pos: [i32; 3], player: u128, rank: u8, biome: u8, streak: u32) -> Vec<ChestLine> {
    let roll = chest_roll(seed, pos, player);
    let loot: Vec<Loot> = wilds_expedition::chest_loot(rank, biome, roll);
    let slots = wilds_expedition::chest_slots(loot.len(), roll >> 7);
    loot.into_iter()
        .zip(slots)
        .map(|(line, slot)| ChestLine { item: line.item, count: wilds_expedition::loot_count(line, streak).min(64), slot })
        .collect()
}

/// What one player did with one chest this cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChestState {
    /// The lines taken, one bit each.
    pub taken: u32,
    /// The expedition streak the chest was opened at: it sets the counts once and for all.
    pub streak: u32,
}

impl ChestState {
    pub fn emptied(self, lines: usize) -> bool {
        (0..lines.min(32)).all(|i| self.taken & (1 << i) != 0)
    }
}

/// The chests each player opened during the current cycle of the Wild, and what they took.
#[derive(Default, Debug, PartialEq)]
pub struct ChestBook {
    cycle_seed: i64,
    chests: HashMap<u128, HashMap<[i32; 3], ChestState>>,
    unsaved: bool,
}

impl ChestBook {
    /// Forgets everything when the Wild has regenerated since the last call.
    pub fn begin_cycle(&mut self, seed: i64) {
        if self.cycle_seed != seed {
            self.cycle_seed = seed;
            self.unsaved |= !self.chests.is_empty();
            self.chests.clear();
        }
    }

    /// What `player` did with the chest at `pos`, or `None` when they never opened it.
    pub fn state(&self, player: u128, pos: [i32; 3]) -> Option<ChestState> {
        self.chests.get(&player).and_then(|m| m.get(&pos)).copied()
    }

    /// `player` opens the chest at `pos` for the first time this cycle, at `streak`.
    pub fn open(&mut self, player: u128, pos: [i32; 3], streak: u32) {
        self.chests.entry(player).or_default().entry(pos).or_insert(ChestState { taken: 0, streak });
        self.unsaved = true;
    }

    /// `player` takes the line `line` of the chest at `pos`. False when they already had, or
    /// never opened the chest.
    pub fn take(&mut self, player: u128, pos: [i32; 3], line: usize) -> bool {
        let Some(state) = self.chests.get_mut(&player).and_then(|m| m.get_mut(&pos)) else {
            return false;
        };
        if line >= 32 || state.taken & (1 << line) != 0 {
            return false;
        }
        state.taken |= 1 << line;
        self.unsaved = true;
        true
    }

    pub fn unsaved(&self) -> bool {
        self.unsaved
    }

    pub fn mark_saved(&mut self) {
        self.unsaved = false;
    }

    /// Unions a Guest player's opened chests into `target` on account merge so already-looted
    /// chests cannot be opened a second time in the same cycle.
    pub fn merge_player(&mut self, from: u128, to: u128) {
        if from == to {
            return;
        }
        if let Some(chests_from) = self.chests.remove(&from) {
            let dst = self.chests.entry(to).or_default();
            for (pos, st) in chests_from {
                dst.entry(pos)
                    .and_modify(|cur| {
                        cur.taken |= st.taken;
                        cur.streak = cur.streak.max(st.streak);
                    })
                    .or_insert(st);
            }
            self.unsaved = true;
        }
    }

    /// The book as text, saved with the world: `v1 <seed>`, then one line per chest opened:
    /// `<player> <x> <y> <z> <taken> <streak>`.
    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = self
            .chests
            .iter()
            .flat_map(|(player, m)| {
                m.iter().map(move |(p, s)| format!("{player:032x} {} {} {} {} {}", p[0], p[1], p[2], s.taken, s.streak))
            })
            .collect();
        lines.sort_unstable();
        format!("v1 {}\n{}", self.cycle_seed, lines.join("\n"))
    }

    /// Reads a saved book when it belongs to the cycle of `seed`; an empty book of that cycle
    /// otherwise. A line that cannot be read is left out: at worst a chest is given back.
    pub fn from_text(text: &str, seed: i64) -> Self {
        let mut book = Self { cycle_seed: seed, ..Self::default() };
        let mut lines = text.lines();
        if lines.next() != Some(format!("v1 {seed}").as_str()) {
            return book;
        }
        for line in lines {
            let f: Vec<&str> = line.split(' ').collect();
            let (Some(player), Some(x), Some(y), Some(z), Some(taken), Some(streak)) = (
                f.first().and_then(|s| u128::from_str_radix(s, 16).ok()),
                f.get(1).and_then(|s| s.parse::<i32>().ok()),
                f.get(2).and_then(|s| s.parse::<i32>().ok()),
                f.get(3).and_then(|s| s.parse::<i32>().ok()),
                f.get(4).and_then(|s| s.parse::<u32>().ok()),
                f.get(5).and_then(|s| s.parse::<u32>().ok()),
            ) else {
                continue;
            };
            book.chests.entry(player).or_default().insert([x, y, z], ChestState { taken, streak });
        }
        book
    }
}

/// The chest window a player has open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenChest {
    pub window: i32,
    pub pos: [i32; 3],
    pub rank: u8,
    pub biome: u8,
}

/// How long a gate stays open once nobody is left in its place, in ticks (30 s).
pub const GATE_CLOSE_TICKS: u64 = 600;
/// A trap that was sprung sleeps this long before it can be sprung again (10 min).
pub const TRAP_SLEEP_TICKS: u64 = 12_000;
/// A player this close to a trap springs it, in blocks along the ground and in height.
pub const TRAP_REACH: [f64; 2] = [1.6, 2.5];
/// The Wild's badge names a place a player is this close to, in blocks.
pub const PLACE_HINT_RADIUS: f32 = 96.0;

/// The eight winds, from the bearing of a place as the map shows it (north is -z).
pub fn wind(dx: f64, dz: f64) -> &'static str {
    let turn = dx.atan2(-dz).to_degrees().rem_euclid(360.0);
    ["au nord", "au nord-est", "à l'est", "au sud-est", "au sud", "au sud-ouest", "à l'ouest", "au nord-ouest"]
        [(((turn + 22.5) / 45.0) as usize) % 8]
}

/// What the old workers left written, when a tablet does not point anywhere.
const TABLET_LINES: [&str; 20] = [
    "« Jour 212. Le convoyeur tourne encore. Plus personne ne sait ce qu'il transporte. »",
    "« Ne creusez pas ici. Ne posez rien non plus. Le sol s'en souvient. »",
    "« Le contremaître dit que la comète était prévue. Le contremaître ment très bien. »",
    "« Tout ce qui tombe ici se relève au cycle suivant. Nous aussi, apparemment. »",
    "« Si vous lisez ceci, c'est que le coffre d'à côté est déjà vide. Désolé. »",
    "« Rappel : les leviers ouvrent des grilles. Les grilles ne s'ouvrent pas à coups de pioche. »",
    "« Trois clés, trois coffres. Le fer, la volte, l'étoile. Le reste n'est que de la patience. »",
    "« On a nourri les vaches. Elles donnent encore. Ne leur faites pas de mal, elles n'y sont pour rien. »",
    "« La fosse descend en spirale. Les regrets aussi. »",
    "« L'arbre a pris la foudre sept fois. Il en redemande à chaque orage. »",
    "« Le cargo n'a jamais vu la mer. C'est la mer qui est partie. »",
    "« Ils ont bâti un pont pour ne pas descendre. Puis le pont est tombé. »",
    "« Une forge dans un volcan : aucune facture de charbon, quelques soucis d'assurance. »",
    "« Quand le ciel gronde, les rôdeurs sortent. Quand une étoile tombe, courez vers elle, pas l'inverse. »",
    "« Un marteau pour l'or. Un brise-veine pour la voltite. Une foreuse pour ce qui vient du ciel. »",
    "« Les relais ramènent chez soi. Ceux qui les ont posés ne sont jamais rentrés. »",
    "« Le sel conserve tout, sauf les bonnes décisions. »",
    "« Avis au personnel : le niveau 2 de la mine est fermé jusqu'à nouvel éboulement. »",
    "« Quelqu'un a compté les cycles sur ce mur. Puis le mur s'est régénéré. »",
    "« Il y a un nid tout en haut. N'y montez que si vous savez redescendre. »",
];

/// What the tablet at `pos` says, plus the pointed site `(site_id, kind, [x, y, z])` when it
/// gives directions — allowing 1-click `[📍 Suivre]` waypoints and Wonder discovery on the minimap.
pub fn tablet_hint(plan: &Plan, pos: [i32; 3]) -> (String, Option<(u16, SiteKind, [i32; 3])>) {
    let roll = chest_roll(plan.seed, pos, 0x007A_B1E7);
    let here = plan.site_at(pos[0], pos[2]).map(|s| s.id);
    if roll.is_multiple_of(2) {
        let wonders = roll.is_multiple_of(4);
        let target = plan.nearest(pos[0], pos[2], |s| {
            Some(s.id) != here
                && match s.kind {
                    SiteKind::Wonder { part, .. } => wonders && part == 0,
                    SiteKind::Relay => false,
                    _ => !wonders,
                }
        });
        if let Some((site, distance)) = target {
            let way = wind(f64::from(site.x - pos[0]), f64::from(site.z - pos[2]));
            let far = ((distance / 10.0).round() * 10.0) as i32;
            return (
                format!("« Pour qui cherche {} : {far} blocs {way}. »", site.kind.name()),
                Some((site.id, site.kind, [site.x, site.level + 2, site.z])),
            );
        }
    }
    (
        TABLET_LINES[((roll >> 8) % TABLET_LINES.len() as u64) as usize].to_owned(),
        None,
    )
}

/// What the tablet at `pos` says: one time in two the way to a wonder or to another kind of
/// place, otherwise a line the old workers left. The same for everyone during a cycle.
#[cfg_attr(not(test), allow(dead_code))]
pub fn tablet_text(plan: &Plan, pos: [i32; 3]) -> String {
    tablet_hint(plan, pos).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chest_gives_each_line_once_and_remembers_it_across_a_restart() {
        let mut book = ChestBook::default();
        book.begin_cycle(11);
        let pos = [10, 64, -20];
        assert_eq!(book.state(1, pos), None);
        assert!(!book.take(1, pos, 0), "nothing is taken from a chest that was never opened");
        book.open(1, pos, 4);
        assert!(book.take(1, pos, 0));
        assert!(!book.take(1, pos, 0));
        assert!(book.take(1, pos, 2));
        // Opening again changes nothing: the streak of the first opening stays.
        book.open(1, pos, 9);
        assert_eq!(book.state(1, pos), Some(ChestState { taken: 0b101, streak: 4 }));
        assert!(!book.state(1, pos).unwrap().emptied(3));
        assert!(book.take(1, pos, 1));
        assert!(book.state(1, pos).unwrap().emptied(3));
        // Another player has their own chest.
        assert_eq!(book.state(2, pos), None);

        let read = ChestBook::from_text(&book.to_text(), 11);
        assert_eq!(read.state(1, pos), book.state(1, pos));
        assert!(!read.unsaved());
        assert_eq!(ChestBook::from_text(&book.to_text(), 12).state(1, pos), None);
        assert_eq!(ChestBook::from_text("nonsense", 11), ChestBook { cycle_seed: 11, ..ChestBook::default() });
        book.begin_cycle(12);
        assert_eq!(book.state(1, pos), None);
    }

    #[test]
    fn two_players_do_not_find_the_same_thing_and_one_finds_the_same_twice() {
        let pos = [5, 70, 9];
        let a = chest_lines(3, pos, 100, 2, 0, 0);
        assert_eq!(a, chest_lines(3, pos, 100, 2, 0, 0));
        let differs = (101..140u128).any(|p| chest_lines(3, pos, p, 2, 0, 0) != a);
        assert!(differs, "every player finds the same chest");
        // A streak raises the lines that scale and no line passes one stack.
        let base: u32 = chest_lines(3, pos, 100, 5, 6, 0).iter().map(|l| l.count).sum();
        let streak: u32 = chest_lines(3, pos, 100, 5, 6, 10).iter().map(|l| l.count).sum();
        assert!(streak > base);
        for rank in 1..=5 {
            for l in chest_lines(3, pos, 100, rank, 5, 10) {
                assert!(l.count >= 1 && l.count <= 64 && l.slot < 27);
            }
        }
    }

    #[test]
    fn a_tablet_says_something_short_and_points_the_right_way() {
        assert_eq!(wind(0.0, -50.0), "au nord");
        assert_eq!(wind(50.0, 0.0), "à l'est");
        assert_eq!(wind(0.0, 50.0), "au sud");
        assert_eq!(wind(-50.0, -50.0), "au nord-ouest");
        let plan = Plan::get(5);
        let mut pointing = 0;
        for i in 0..200 {
            let text = tablet_text(&plan, [i * 7 - 700, 70, 300 - i * 3]);
            assert!(text.chars().count() <= 110, "too long for the chat: {text}");
            pointing += u32::from(text.contains("blocs"));
        }
        assert!((60..=140).contains(&pointing), "{pointing} tablets in 200 point somewhere");
    }

    #[test]
    fn merge_player_transfers_opened_chests_and_blocks_reloot() {
        let mut book = ChestBook::default();
        book.begin_cycle(21);
        let pos = [14, 70, -8];
        book.open(1, pos, 3);
        assert!(book.take(1, pos, 0));
        assert!(book.take(1, pos, 2));
        book.open(2, pos, 5);
        assert!(book.take(2, pos, 1));
        book.mark_saved();

        book.merge_player(1, 2);
        assert!(book.unsaved());
        assert_eq!(book.state(1, pos), None);
        assert_eq!(book.state(2, pos), Some(ChestState { taken: 0b111, streak: 5 }));
    }
}
