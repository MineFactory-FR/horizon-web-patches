//! What happens in the Wild by itself (`docs/WORLDS.md`, D-28): storms, falling stars and supply
//! drops. Nothing here is stored: an event that was running when the server stopped is gone,
//! and the blocks a star or a drop left stay until the cycle ends, like the rest of the map.
//!
//! A storm darkens the sky, strikes lightning around the players (and the Struck Tree, every
//! time) and makes the roaming creatures restless. A falling star lands near one player and
//! leaves ore to harvest. A supply drop lands on open ground, is told to everyone in the Wild
//! and is kept by an ambush; its chest holds a share for each player, like every chest.

use mod_api::{BlockUpdateFlags, PlayerRef, ServerHost, SoundSource};

use crate::wilds_plan::{Plan, SiteKind, biome_tier};
use crate::wilds_places::wind;

const SECOND: u64 = 20;
const MINUTE: u64 = 60 * SECOND;
/// A storm lasts this long.
const STORM_TICKS: u64 = 4 * MINUTE;
/// Between two storms, between two falling stars and between two supply drops: at least and
/// at most this long.
const STORM_GAP: [u64; 2] = [14 * MINUTE, 26 * MINUTE];
const STAR_GAP: [u64; 2] = [5 * MINUTE, 11 * MINUTE];
const DROP_GAP: [u64; 2] = [12 * MINUTE, 20 * MINUTE];
/// A star is seen falling for this long before it lands.
const STAR_FALL_TICKS: u64 = 6 * SECOND;
/// A star lands between these distances from the player it falls for.
const STAR_NEAR: f64 = 28.0;
const STAR_FAR: f64 = 60.0;
/// The chest of a supply drop is set down once a player is this close: its chunk is loaded then.
const DROP_PLACE_RADIUS: f64 = 64.0;
/// The ambush of a supply drop wakes when a player comes this close.
const DROP_AMBUSH_RADIUS: f64 = 12.0;
/// The chest of a supply drop: an expedition chest, which takes no key.
const DROP_CHEST: &str = "baf2:wilds_chest_2";
/// Supply drops that wait for their players at once.
const DROP_MAX: usize = 3;

struct Storm {
    until: u64,
}

struct Star {
    at: [i32; 3],
    lands: u64,
    biome: u8,
}

struct Drop {
    pos: [i32; 3],
    biome: u8,
    placed: bool,
    kept: bool,
}

#[derive(Default)]
pub struct WildsEvents {
    seed: i64,
    rng: u64,
    storm: Option<Storm>,
    next_storm: u64,
    next_star: u64,
    next_drop: u64,
    stars: Vec<Star>,
    drops: Vec<Drop>,
    ambushes: Vec<(u8, [i32; 3])>,
}

/// What a falling star leaves, by the tier of the biome it lands in: iron and gold near the
/// middle of the map, Voltite and diamond further out, comet ore at the edge.
pub fn star_ore(tier: u8) -> [&'static str; 3] {
    match tier {
        0 | 1 => ["minecraft:iron_ore", "minecraft:iron_ore", "minecraft:coal_ore"],
        2 => ["minecraft:iron_ore", "minecraft:gold_ore", "minecraft:copper_ore"],
        3 => ["minecraft:gold_ore", "minecraft:gold_ore", "minecraft:diamond_ore"],
        4 => ["baf2:voltite_ore", "baf2:voltite_ore", "minecraft:diamond_ore"],
        _ => ["baf2:comet_ore", "baf2:comet_ore", "baf2:comet_ore"],
    }
}

impl WildsEvents {
    /// Whether a storm is over the Wild: the roaming creatures are twice as many.
    pub fn storming(&self) -> bool {
        self.storm.is_some()
    }

    /// The ambushes the events woke since the last call: the biome and where.
    pub fn take_ambushes(&mut self) -> Vec<(u8, [i32; 3])> {
        std::mem::take(&mut self.ambushes)
    }

    fn roll(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.rng;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }

    fn after(&mut self, tick: u64, gap: [u64; 2]) -> u64 {
        tick + gap[0] + self.roll() % (gap[1] - gap[0]).max(1)
    }

    /// One pass, once a second. `players` are the players in the Wild's active dimension `dim`
    /// with where they stand and whether they have landed. Returns what to tell whom.
    pub fn tick(
        &mut self,
        host: &mut dyn ServerHost,
        dim: &str,
        seed: i64,
        tick: u64,
        players: &[(PlayerRef, [f64; 3], bool)],
    ) -> Vec<(u128, String)> {
        let mut notes = Vec::new();
        if self.seed != seed || self.next_storm == 0 {
            // A new cycle: a new sky, and nothing left of the events of the old map.
            *self = Self { seed, rng: (seed as u64) ^ tick.rotate_left(17), ..Self::default() };
            self.next_storm = self.after(tick, [6 * MINUTE, 14 * MINUTE]);
            self.next_star = self.after(tick, [2 * MINUTE, 5 * MINUTE]);
            self.next_drop = self.after(tick, [6 * MINUTE, 12 * MINUTE]);
        }
        let Some(level) = host.level(dim) else {
            return notes;
        };
        let settled: Vec<(PlayerRef, [f64; 3])> = players.iter().filter(|(_, _, s)| *s).map(|(p, at, _)| (*p, *at)).collect();
        if settled.is_empty() {
            // Nobody to see anything: the next events wait for the players.
            self.next_storm = self.next_storm.max(tick + MINUTE);
            self.next_star = self.next_star.max(tick + MINUTE);
            self.next_drop = self.next_drop.max(tick + 2 * MINUTE);
            if self.storm.take().is_some() {
                level.set_weather(host, 12_000, 0, false, false);
            }
            return notes;
        }
        let plan = Plan::get(seed);

        // ------------------------------------------------------------------------- storm
        if self.storm.as_ref().is_some_and(|storm| tick >= storm.until) {
            self.storm = None;
            level.set_weather(host, 12_000, 0, false, false);
            self.next_storm = self.after(tick, STORM_GAP);
            for (player, _) in &settled {
                notes.push((player.uuid(), "L'orage s'éloigne du Wild.".to_owned()));
            }
        } else if self.storm.is_none() && tick >= self.next_storm {
            self.storm = Some(Storm { until: tick + STORM_TICKS });
            level.set_weather(host, 0, STORM_TICKS as i32, true, true);
            for (player, _) in &settled {
                notes.push((player.uuid(), "Un orage éclate sur le Wild : la foudre tombe et les créatures s'agitent.".to_owned()));
            }
        }
        if self.storm.is_some() {
            // A bolt near one player in three each second, never on anyone: it is only seen.
            for (_, at) in &settled {
                let roll = self.roll();
                if !roll.is_multiple_of(3) {
                    continue;
                }
                let angle = ((roll >> 8) % 360) as f64;
                let far = 14.0 + ((roll >> 20) % 30) as f64;
                let (x, z) = ((at[0] + angle.to_radians().cos() * far).floor() as i32, (at[2] + angle.to_radians().sin() * far).floor() as i32);
                let y = plan.height(x, z) + 1;
                level.strike_lightning(host, [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5], true);
            }
            // The Struck Tree takes its bolt whenever someone is near enough to see it.
            if tick.is_multiple_of(4 * SECOND)
                && let Some(tree) = plan.sites.iter().find(|s| s.kind == (SiteKind::Wonder { biome: 0, part: 0 }))
                && settled.iter().any(|(_, at)| (at[0] - f64::from(tree.x)).hypot(at[2] - f64::from(tree.z)) < 160.0)
            {
                level.strike_lightning(host, [f64::from(tree.x) + 2.5, f64::from(tree.level + 58), f64::from(tree.z) + 0.5], true);
            }
        }

        // ------------------------------------------------------------------- falling star
        if tick >= self.next_star {
            self.next_star = self.after(tick, STAR_GAP);
            let roll = self.roll();
            let (_, at) = settled[(roll % settled.len() as u64) as usize];
            let angle = ((roll >> 8) % 360) as f64;
            let far = STAR_NEAR + ((roll >> 20) % 1000) as f64 / 1000.0 * (STAR_FAR - STAR_NEAR);
            let (x, z) = ((at[0] + angle.to_radians().cos() * far).floor() as i32, (at[2] + angle.to_radians().sin() * far).floor() as i32);
            let free = plan.sites_near(x, z).all(|s| s.distance(x, z) > 8.0);
            let ground = plan.height(x, z);
            if free && ground > crate::wilds_terrain::SEA && (f64::from(ground) - at[1]).abs() < 24.0 {
                self.stars.push(Star { at: [x, ground, z], lands: tick + STAR_FALL_TICKS, biome: plan.biome(x, z) });
                for (player, pat) in &settled {
                    let (dx, dz) = (f64::from(x) - pat[0], f64::from(z) - pat[2]);
                    if dx.hypot(dz) < 200.0 {
                        notes.push((
                            player.uuid(),
                            format!("Une étoile filante tombe {} : {} blocs. Elle laisse du minerai.", wind(dx, dz), dx.hypot(dz).round() as i64),
                        ));
                        let _ = player.play_sound(host, "minecraft:entity.firework_rocket.launch", SoundSource::Ambient, 0.9, 0.5);
                    }
                }
            }
        }
        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
        let mut landed = Vec::new();
        for (i, star) in self.stars.iter().enumerate() {
            let [x, y, z] = star.at;
            let centre = [f64::from(x) + 0.5, f64::from(y) + 1.0, f64::from(z) + 0.5];
            if tick < star.lands {
                // Its trail comes down the sky.
                let left = (star.lands - tick) as f64 / STAR_FALL_TICKS as f64;
                let high = [centre[0] + left * 30.0, centre[1] + left * 90.0, centre[2] + left * 12.0];
                crate::spawn_particle_far(host, level, |p| p.flame, high, [0.6, 0.6, 0.6], 0.02, 40);
                crate::spawn_particle_far(host, level, |p| p.large_smoke, high, [1.0, 1.0, 1.0], 0.01, 20);
                continue;
            }
            // P0-13: Only consume the falling star once its blocks actually write (`Ok(true)`)
            // inside `level_tick_post` (if chunk isn't loaded yet, wait until a player nears or expire).
            let ore = star_ore(biome_tier(star.biome));
            let cells = [([0, 0, 0], ore[0]), ([1, 0, 0], ore[1]), ([0, 0, 1], "minecraft:magma_block"), ([0, 1, 0], ore[2]), ([-1, 0, 0], "minecraft:magma_block")];
            let mut wrote_any = false;
            for (offset, block) in cells {
                if let Some(state) = host.block_state_id(block)
                    && matches!(
                        level.set_block(host, [x + offset[0], y + offset[1], z + offset[2]], state, flags),
                        Ok(true)
                    )
                {
                    wrote_any = true;
                }
            }
            if wrote_any || tick.saturating_sub(star.lands) > 1200 {
                landed.push(i);
                if wrote_any {
                    level.strike_lightning(host, centre, true);
                    level.play_sound(host, "minecraft:entity.generic.explode", centre, SoundSource::Ambient, 2.5, 0.7);
                    crate::spawn_particle_far(host, level, |p| p.large_smoke, centre, [1.5, 1.0, 1.5], 0.05, 60);
                    crate::spawn_particle_far(host, level, |p| p.flame, centre, [1.2, 0.8, 1.2], 0.08, 60);
                }
            }
        }
        for i in landed.into_iter().rev() {
            self.stars.swap_remove(i);
        }

        // -------------------------------------------------------------------- supply drop
        if tick >= self.next_drop {
            self.next_drop = self.after(tick, DROP_GAP);
            let roll = self.roll();
            let [x, y, z] = plan.landing(roll);
            if self.drops.len() >= DROP_MAX {
                self.drops.remove(0);
            }
            self.drops.push(Drop { pos: [x, y, z], biome: plan.biome(x, z), placed: false, kept: false });
            for (player, pat) in &settled {
                let (dx, dz) = (f64::from(x) - pat[0], f64::from(z) - pat[2]);
                notes.push((
                    player.uuid(),
                    format!("Largage de ravitaillement en x {x}, z {z} : {} blocs {}. Un coffre pour chacun, et il est gardé.", dx.hypot(dz).round() as i64, wind(dx, dz)),
                ));
                let _ = player.play_sound(host, "minecraft:block.bell.use", SoundSource::Ambient, 0.9, 0.6);
            }
        }
        for drop in &mut self.drops {
            let [x, y, z] = drop.pos;
            let closest = settled
                .iter()
                .map(|(_, at)| (at[0] - f64::from(x) - 0.5).hypot(at[2] - f64::from(z) - 0.5))
                .min_by(f64::total_cmp)
                .unwrap_or(f64::MAX);
            if !drop.placed
                && closest <= DROP_PLACE_RADIUS
                && let Some(chest) = host.block_state_id(DROP_CHEST)
            {
                drop.placed = matches!(level.set_block(host, [x, y, z], chest, flags), Ok(true));
            }
            if drop.placed && closest <= 96.0 {
                // A column of light over the chest, seen from afar.
                for step in 0..6 {
                    let at = [f64::from(x) + 0.5, f64::from(y) + 2.0 + f64::from(step) * 6.0, f64::from(z) + 0.5];
                    crate::spawn_particle_far(host, level, |p| p.happy_villager, at, [0.15, 2.5, 0.15], 0.0, 8);
                }
            }
            if drop.placed && !drop.kept && closest <= DROP_AMBUSH_RADIUS {
                drop.kept = true;
                self.ambushes.push((drop.biome, [x + 1, y, z + 1]));
            }
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_falling_star_leaves_ore_the_harvest_knows_and_the_tier_can_use() {
        for tier in 0..=5u8 {
            for ore in star_ore(tier) {
                assert!(crate::wilds_harvest::node_def(ore).is_some(), "{ore} gives nothing");
            }
        }
        // Near the middle of the map a star asks for no more than the starter kit's pickaxe.
        for ore in star_ore(1) {
            assert!(crate::wilds_harvest::tool_missing(ore, "minecraft:iron_pickaxe").is_none());
        }
        assert!(crate::wilds_expedition::chest_key(2).is_none(), "the chest of a supply drop takes no key");
        assert!(DROP_CHEST.ends_with("_2"));
    }

    #[test]
    fn the_events_of_a_cycle_do_not_come_all_at_once() {
        let mut events = WildsEvents { rng: 7, ..WildsEvents::default() };
        for _ in 0..200 {
            let storm = events.after(1000, STORM_GAP);
            assert!((1000 + STORM_GAP[0]..1000 + STORM_GAP[1]).contains(&storm));
            let star = events.after(0, STAR_GAP);
            assert!((STAR_GAP[0]..STAR_GAP[1]).contains(&star));
        }
        assert!(STAR_GAP[1] < DROP_GAP[1] && DROP_GAP[1] < STORM_GAP[1]);
    }
}
