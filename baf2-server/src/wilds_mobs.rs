//! The creatures of the Wild: the keepers of its places, the masters of its wonders, the animals
//! of its farms and the creatures that roam.
//!
//! Nothing here is stored (`docs/WORLDS.md`, 6.5). A place says where its creatures stand
//! ([`crate::wilds_kit::MarkKind`]); one takes its post while a player is near and is taken away
//! when nobody is. A roaming creature belongs to the player it appeared for and is taken away
//! when that player leaves. The base game spawns nothing in any world (`gamerule spawn_mobs
//! false`): every creature of the Wild comes from this director, within a fixed budget per
//! player and a cap for the whole Wild.

use std::collections::HashMap;

use horizon_baf2_proto::WildsMarkerKind;
use mod_api::{
    BossBarColor, BossBarRef, Compound, EntityRef, EquipmentSlot, GameMode, Host, ItemStack, LevelRef, PlayerRef, ServerHost, Text,
};

use crate::wilds_expedition::{self, Creature, ELITE_DAMAGE, ELITE_HEALTH};
use crate::wilds_kit::{ANIMALS, MarkKind};
use crate::wilds_plan::Plan;
use crate::wilds_world::hash_u64;

/// The director runs once in this many ticks.
pub const DIRECTOR_TICKS: u64 = 20;
/// A creature takes its post when a player comes this close to it.
const POST_RADIUS: f64 = 36.0;
/// The creatures of a place are taken away when no player has been this close to the place
/// for [`LEAVE_TICKS`].
const LEAVE_MARGIN: f64 = 56.0;
const LEAVE_TICKS: u64 = 400;
/// A beaten keeper comes back after this long, a beaten master after longer: the next visitor
/// finds the place quiet for a while, then kept again.
const KEEPER_RETURN_TICKS: u64 = 6_000;
const BOSS_RETURN_TICKS: u64 = 18_000;
/// A beaten creature does not come back under the eyes of a player this close.
const RETURN_CLEARANCE: f64 = 20.0;
/// A creature goes for a player this close.
const AGGRO_RADIUS: f64 = 16.0;
/// A roaming creature appears between these distances from its player.
const ROAM_NEAR: f64 = 16.0;
const ROAM_FAR: f64 = 26.0;
/// A roaming creature is taken away past this distance from its player.
const ROAM_LEAVE: f64 = 56.0;
/// No roaming creature appears this close to a place.
const PLACE_CLEARANCE: i32 = 6;
/// One second in this many, a player short of roaming creatures gets one.
const ROAM_ODDS: u64 = 6;
/// Creatures in the whole Wild, partitioned by role so roamers NEVER starve keepers/bosses (`P0-14`).
const WILD_CAP: usize = 110;
const KEEPER_CAP: usize = 70;
const ANIMAL_CAP: usize = 25;
const ROAM_CAP: usize = 45;
/// The master's bar is shown to the players this close to it.
const BOSS_BAR_RADIUS: f64 = 40.0;
/// The tag every creature of the director carries.
pub const WILD_TAG: &str = "baf2_wild";
/// What the ids of the masters' bars start with.
const BOSS_BAR_PREFIX: &str = "baf2:wild_boss_";

/// What a creature of the director is there for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Roamer,
    /// Woken by a trap.
    Ambush,
    Guard,
    Elite,
    /// The master of a place: of a wonder, or of a lesser place.
    Boss { wonder: bool },
    /// A peaceful animal: an index in [`ANIMALS`].
    Animal { kind: u8 },
}

impl Role {
    fn hostile(self) -> bool {
        !matches!(self, Role::Animal { .. })
    }

    fn keeper(self) -> bool {
        matches!(self, Role::Guard | Role::Elite | Role::Boss { .. })
    }
}

struct Tracked {
    biome: u8,
    role: Role,
    name: &'static str,
    /// The place it keeps and the number of its post there, for a creature of a place.
    post: Option<(u16, usize)>,
    /// Where its post is, or where it appeared.
    at: [i32; 3],
    /// The player it appeared for, for a roaming creature.
    owner: Option<u128>,
}

/// A creature of the Wild that just died.
pub struct Fallen {
    pub biome: u8,
    pub role: Role,
    pub name: &'static str,
}

#[derive(Default)]
pub struct WildsMobs {
    /// The cycle and the dimension the creatures below live in.
    seed: i64,
    dim: String,
    tracked: HashMap<u32, Tracked>,
    /// When the creature of a post fell: it comes back later.
    fallen: HashMap<(u16, usize), u64>,
    /// The last tick a player was near each place that has creatures out.
    last_near: HashMap<u16, u64>,
    bars: HashMap<u32, BossBarRef>,
    /// The bars a server that stopped left behind are taken away once.
    swept: bool,
}

impl WildsMobs {
    /// Total currently tracked creatures managed by the Wilds director (keepers, bosses, roamers, animals).
    pub fn tracked_count(&self) -> usize {
        self.tracked.len()
    }

    /// Returns live tracked Wilds creatures within `max_dist` blocks of `center` for the local
    /// Wilds minimap, prioritized by Boss > Elite > Hostile > Farm Animal.
    pub fn minimap_mobs(
        &self,
        host: &dyn Host,
        center: [f64; 3],
        max_dist: f64,
    ) -> Vec<([i32; 3], WildsMarkerKind)> {
        let mut items: Vec<(u8, f64, [i32; 3], WildsMarkerKind)> = Vec::new();
        for (&id, t) in &self.tracked {
            let Some(pos) = host.entity(id).and_then(|e| e.position(host)) else {
                continue;
            };
            let dist = (pos[0] - center[0]).hypot(pos[2] - center[2]);
            if dist > max_dist {
                continue;
            }
            let (prio, kind) = match t.role {
                Role::Boss { .. } => (0, WildsMarkerKind::MobBoss),
                Role::Elite => (1, WildsMarkerKind::MobElite),
                Role::Guard | Role::Roamer | Role::Ambush => (2, WildsMarkerKind::MobHostile),
                Role::Animal { .. } => (3, WildsMarkerKind::MobAnimal),
            };
            items.push((
                prio,
                dist,
                [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32],
                kind,
            ));
        }
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        items.into_iter().map(|(_, _, pos, kind)| (pos, kind)).collect()
    }

    /// The keepers still standing whose post is within `radius` blocks of `pos`.
    pub fn keepers_near(&self, pos: [i32; 3], radius: i32) -> usize {
        self.tracked
            .values()
            .filter(|t| t.role.keeper() && t.post.is_some())
            .filter(|t| (0..3).all(|i| (t.at[i] - pos[i]).abs() <= radius))
            .count()
    }

    /// Authoritative site-plan keeper check (`P0-14`): counts every Guard/Elite/Boss post within
    /// `radius` of `pos` on the current site whose keeper is NOT recorded in `self.fallen`!
    /// Guarantees R3-R5 chests NEVER unseal early if keepers haven't spawned yet or hit cap.
    pub fn unfallen_keepers_near(&self, seed: i64, pos: [i32; 3], radius: i32) -> usize {
        let plan = Plan::get(seed);
        let Some(site) = plan.site_at(pos[0], pos[2]) else {
            return 0;
        };
        plan.marks(site.id)
            .into_iter()
            .enumerate()
            .filter(|(post, mark)| {
                matches!(mark.kind, MarkKind::Guard | MarkKind::Elite | MarkKind::Boss)
                    && (0..3).all(|i| (mark.pos[i] - pos[i]).abs() <= radius)
                    && !self.fallen.contains_key(&(site.id, *post))
            })
            .count()
    }

    fn count_role_group(&self, group: u8) -> usize {
        self.tracked
            .values()
            .filter(|t| match group {
                0 => t.role.keeper(),
                1 => matches!(t.role, Role::Animal { .. }),
                _ => matches!(t.role, Role::Roamer | Role::Ambush),
            })
            .count()
    }

    /// Evicts the farthest `Role::Roamer` from all active players so priority keepers/bosses
    /// ALWAYS have room under `WILD_CAP` (`P0-14`).
    fn evict_farthest_roamer(
        &mut self,
        host: &mut dyn ServerHost,
        players: &[(PlayerRef, [f64; 3], bool)],
    ) -> bool {
        let victim = self
            .tracked
            .iter()
            .filter(|(_, t)| t.role == Role::Roamer)
            .map(|(&id, t)| {
                let at = host
                    .entity(id)
                    .and_then(|e| e.position(&*host))
                    .unwrap_or([f64::from(t.at[0]), f64::from(t.at[1]), f64::from(t.at[2])]);
                let min_d = players
                    .iter()
                    .map(|(_, pat, _)| (pat[0] - at[0]).hypot(pat[2] - at[2]))
                    .min_by(f64::total_cmp)
                    .unwrap_or(f64::MAX);
                (id, min_d)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id);
        if let Some(id) = victim {
            self.remove(host, id);
            true
        } else {
            false
        }
    }

    /// Sweeps any orphaned `WILD_TAG` entities saved to disk from a prior server run around active
    /// players (`P0-15`: eliminates unkillable/duplicate bosses and killable ghost farm animals!).
    fn sweep_orphan_wild_entities(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        players: &[(PlayerRef, [f64; 3], bool)],
    ) {
        let mut to_discard: Vec<EntityRef> = Vec::new();
        for &(_, at, _) in players {
            let min = [at[0] - 52.0, at[1] - 32.0, at[2] - 52.0];
            let max = [at[0] + 52.0, at[1] + 32.0, at[2] + 52.0];
            if let Some(ents) = level.entities_in(&*host, min, max) {
                for ent in ents {
                    let eid = ent.id();
                    if self.tracked.contains_key(&eid) {
                        continue;
                    }
                    if ent
                        .tags(&*host)
                        .is_some_and(|tags| tags.iter().any(|t| t == WILD_TAG))
                    {
                        to_discard.push(ent);
                    }
                }
            }
        }
        for ent in to_discard {
            let _ = ent.discard(host);
        }
    }

    /// Takes the masters' bars away from the players who left the Wild. The director itself only
    /// runs while the Wild ticks, which it no longer does once its last player is gone.
    pub fn hide_bars_from_absent(&self, host: &mut dyn ServerHost) {
        for bar in self.bars.values() {
            for player in bar.players(&*host).unwrap_or_default() {
                if crate::player_dim_id(&*host, player) != self.dim {
                    bar.remove_player(host, player);
                }
            }
        }
    }

    /// The animal `entity` is, with the post that names it in the harvest book.
    pub fn animal(&self, entity: u32) -> Option<(u8, [i32; 3])> {
        let t = self.tracked.get(&entity)?;
        match t.role {
            Role::Animal { kind } => Some((kind, t.at)),
            _ => None,
        }
    }

    /// Returns `true` iff `entity` is a tracked Wilds Boss (`D-BETA-06` shared contributor loot).
    pub fn is_boss(&self, entity: u32) -> bool {
        self.tracked
            .get(&entity)
            .is_some_and(|t| matches!(t.role, Role::Boss { .. }))
    }

    /// Returns `(biome, role, has_boss_bar)` if `entity` is a tracked creature of the Wilds.
    pub fn inspect(&self, entity: u32) -> Option<(u8, Role, bool)> {
        let t = self.tracked.get(&entity)?;
        Some((t.biome, t.role, self.bars.contains_key(&entity)))
    }

    /// A living thing died: says what it was when it was a creature of the Wild.
    pub fn on_death(&mut self, host: &mut dyn ServerHost, entity: u32, tick: u64) -> Option<Fallen> {
        let t = self.tracked.remove(&entity)?;
        if let Some(post) = t.post {
            self.fallen.insert(post, tick);
        }
        if let Some(bar) = self.bars.remove(&entity) {
            bar.remove(host);
        }
        Some(Fallen { biome: t.biome, role: t.role, name: t.name })
    }

    /// One pass of the director. `players` are the players in the Wild's active dimension
    /// `dim`, with where they stand; `settled` says whether a player has landed (no creature
    /// appears for one still falling in). `restless` is set while a storm is over the Wild.
    pub fn tick(
        &mut self,
        host: &mut dyn ServerHost,
        dim: &str,
        seed: i64,
        tick: u64,
        players: &[(PlayerRef, [f64; 3], bool)],
        restless: bool,
    ) {
        if !self.swept {
            self.swept = true;
            for bar in host.boss_bars() {
                if bar.id(&*host).is_some_and(|id| id.starts_with(BOSS_BAR_PREFIX)) {
                    bar.remove(host);
                }
            }
        }
        // A new cycle is a new world: the creatures of the old one went with it.
        if self.seed != seed || self.dim != dim {
            self.seed = seed;
            self.dim = dim.to_owned();
            self.tracked.clear();
            self.fallen.clear();
            self.last_near.clear();
            for (_, bar) in self.bars.drain() {
                bar.remove(host);
            }
        }
        // Creatures that are gone without having died (the game unloaded or removed them).
        self.tracked.retain(|&id, _| host.entity(id).is_some_and(|e| e.position(&*host).is_some()));
        let gone: Vec<u32> = self.bars.keys().copied().filter(|id| !self.tracked.contains_key(id)).collect();
        for id in gone {
            if let Some(bar) = self.bars.remove(&id) {
                bar.remove(host);
            }
        }
        if players.is_empty() && self.tracked.is_empty() {
            return;
        }
        let Some(level) = host.level(dim) else {
            return;
        };
        // P0-15: Periodically sweep any legacy/orphaned `WILD_TAG` entities around players.
        if (tick / DIRECTOR_TICKS).is_multiple_of(5) {
            self.sweep_orphan_wild_entities(host, level, players);
        }
        let plan = Plan::get(seed);

        // The creatures of the places: posted near players, taken away once everybody left.
        for site in &plan.sites {
            let reach = f64::from(site.reach());
            let near = players
                .iter()
                .any(|(_, at, _)| (at[0] - f64::from(site.x)).hypot(at[2] - f64::from(site.z)) <= reach + LEAVE_MARGIN);
            if !near {
                if self.last_near.get(&site.id).is_some_and(|last| tick.saturating_sub(*last) > LEAVE_TICKS) {
                    self.last_near.remove(&site.id);
                    self.dismiss(host, |t| t.post.is_some_and(|(id, _)| id == site.id));
                }
                continue;
            }
            self.last_near.insert(site.id, tick);
            for (post, mark) in plan.marks(site.id).into_iter().enumerate() {
                let role = match mark.kind {
                    MarkKind::Guard => Role::Guard,
                    MarkKind::Elite => Role::Elite,
                    MarkKind::Boss => Role::Boss { wonder: site.kind.is_wonder() },
                    MarkKind::Animal { kind } => Role::Animal { kind },
                    _ => continue,
                };
                if self.tracked.values().any(|t| t.post == Some((site.id, post))) {
                    continue;
                }
                // P0-14: Enforce partitioned caps + evict farthest roamer when a keeper/boss needs room!
                let is_animal = matches!(role, Role::Animal { .. });
                if is_animal {
                    if self.count_role_group(1) >= ANIMAL_CAP || self.tracked.len() >= WILD_CAP {
                        continue;
                    }
                } else {
                    if self.count_role_group(0) >= KEEPER_CAP {
                        continue;
                    }
                    if self.tracked.len() >= WILD_CAP && !self.evict_farthest_roamer(host, players) {
                        continue;
                    }
                }
                let closest = players
                    .iter()
                    .filter(|(_, _, settled)| *settled)
                    .map(|(_, at, _)| distance(*at, mark.pos))
                    .min_by(f64::total_cmp)
                    .unwrap_or(f64::MAX);
                if closest > POST_RADIUS {
                    continue;
                }
                if let Some(fell) = self.fallen.get(&(site.id, post)).copied() {
                    let wait = match role {
                        Role::Boss { .. } => BOSS_RETURN_TICKS,
                        _ => KEEPER_RETURN_TICKS,
                    };
                    if tick.saturating_sub(fell) < wait || closest < RETURN_CLEARANCE {
                        continue;
                    }
                    self.fallen.remove(&(site.id, post));
                }
                let Some(stand) = post_stand(mark.pos, |p| level.block(&*host, p).map(|b| b.id(&*host) == "minecraft:air")) else {
                    continue;
                };
                let roll = hash_u64(i32::from(site.id), post as i32, 0, seed ^ 0x4755_4152_4453);
                let (id, name, leash) = match role {
                    Role::Animal { kind } => {
                        let kind = usize::from(kind).min(ANIMALS.len() - 1);
                        (spawn_animal(host, dim, ANIMALS[kind], stand), wilds_expedition::ANIMAL_YIELDS[kind].name, 6)
                    }
                    Role::Boss { wonder } => {
                        let boss = wilds_expedition::boss_of(site.biome, wonder);
                        (spawn(host, dim, boss.creature, 1.0, 1.0, boss.scale, true, stand), boss.creature.name, 14)
                    }
                    Role::Elite => {
                        let creature = wilds_expedition::pick_creature(site.biome, 1);
                        (spawn(host, dim, creature, ELITE_HEALTH, ELITE_DAMAGE, 1.15, true, stand), creature.elite_name, 12)
                    }
                    _ => {
                        let creature = wilds_expedition::pick_creature(site.biome, roll);
                        (spawn(host, dim, creature, 1.0, 1.0, 1.0, false, stand), creature.name, 10)
                    }
                };
                let Some(id) = id else {
                    continue;
                };
                if let Some(mob) = host.entity(id).and_then(|e| host.mob(e)) {
                    mob.restrict_to(host, stand, leash);
                }
                if matches!(role, Role::Boss { .. })
                    && let Ok(Some(bar)) = host.create_boss_bar(&format!("{BOSS_BAR_PREFIX}{id}"), Text::literal(name))
                {
                    bar.set_color(host, BossBarColor::Red);
                    bar.set_max(host, 100);
                    bar.set_value(host, 100);
                    self.bars.insert(id, bar);
                }
                self.tracked.insert(id, Tracked { biome: site.biome, role, name, post: Some((site.id, post)), at: mark.pos, owner: None });
            }
        }

        // Roaming creatures and ambushes: taken away when their player is gone or far.
        let positions: HashMap<u128, [f64; 3]> = players.iter().map(|(p, at, _)| (p.uuid(), *at)).collect();
        let stray: Vec<u32> = self
            .tracked
            .iter()
            .filter(|(id, t)| {
                if t.post.is_some() {
                    return false;
                }
                let at = host.entity(**id).and_then(|e| e.position(&*host));
                match t.owner {
                    Some(owner) => positions
                        .get(&owner)
                        .zip(at)
                        .is_none_or(|(player, at)| (at[0] - player[0]).hypot(at[2] - player[2]) > ROAM_LEAVE),
                    None => at.is_none_or(|at| {
                        players.iter().all(|(_, player, _)| (at[0] - player[0]).hypot(at[2] - player[2]) > ROAM_LEAVE)
                    }),
                }
            })
            .map(|(id, _)| *id)
            .collect();
        for id in stray {
            self.remove(host, id);
        }
        let staff = crate::shared_staff();
        let is_targetable_player = |host: &dyn ServerHost, p: PlayerRef| -> bool {
            if staff.is_mob_immune_staff(p.uuid()) {
                return false;
            }
            !matches!(
                p.game_mode(host),
                Some(GameMode::Creative | GameMode::Spectator)
            )
        };
        for (index, (player, at, settled)) in players.iter().enumerate() {
            if !settled
                || !is_targetable_player(&*host, *player)
                || self.tracked.len() >= WILD_CAP
                || self.count_role_group(2) >= ROAM_CAP
            {
                continue;
            }
            let uuid = player.uuid();
            let roll = hash_u64(index as i32, (tick / DIRECTOR_TICKS) as i32, uuid as i32, seed ^ 0x524F_414D);
            if !roll.is_multiple_of(ROAM_ODDS) {
                continue;
            }
            let (px, pz) = (at[0].floor() as i32, at[2].floor() as i32);
            let biome = plan.biome(px, pz);
            let mine = self.tracked.values().filter(|t| t.owner == Some(uuid)).count();
            // A storm makes the roaming creatures twice as many.
            if mine >= wilds_expedition::ambient_budget(biome) * if restless { 2 } else { 1 } {
                continue;
            }
            // Somewhere around the player, on open ground of the same biome, outside every place.
            let angle = ((roll >> 8) % 360) as f64;
            let far = ROAM_NEAR + ((roll >> 20) % 1000) as f64 / 1000.0 * (ROAM_FAR - ROAM_NEAR);
            let (x, z) = (
                (at[0] + angle.to_radians().cos() * far).floor() as i32,
                (at[2] + angle.to_radians().sin() * far).floor() as i32,
            );
            let in_place = plan.sites_near(x, z).any(|s| {
                (x - s.x).abs() <= s.half[0] + PLACE_CLEARANCE && (z - s.z).abs() <= s.half[1] + PLACE_CLEARANCE
            });
            if in_place || plan.biome(x, z) != biome {
                continue;
            }
            let y = plan.height(x, z) + 1;
            if !is_open(&*host, level, [x, y, z]) || (f64::from(y) - at[1]).abs() > 12.0 {
                continue;
            }
            let creature = wilds_expedition::pick_creature(biome, roll >> 32);
            if let Some(id) = spawn(host, dim, creature, 1.0, 1.0, 1.0, false, [x, y, z]) {
                self.tracked
                    .insert(id, Tracked { biome, role: Role::Roamer, name: creature.name, post: None, at: [x, y, z], owner: Some(uuid) });
            }
        }

        // Every hostile creature goes for the nearest targetable player in reach, drops aggro on
        // `/staff` / Creative / Spectator players immediately, and a master shows its bar.
        for (&id, t) in &self.tracked {
            if !t.role.hostile() {
                continue;
            }
            let Some(ent) = host.entity(id) else {
                continue;
            };
            let Some(at) = ent.position(&*host) else {
                continue;
            };
            if let Some(mob) = host.mob(ent) {
                let current_target_immune = mob
                    .target(&*host)
                    .is_some_and(|tgt| staff.is_entity_mob_immune(tgt.entity().id()));
                if current_target_immune {
                    mob.set_target(host, None);
                }
                if mob.target(&*host).is_none() {
                    let nearest = players
                        .iter()
                        .filter(|(p, _, settled)| *settled && is_targetable_player(&*host, *p))
                        .map(|(p, pat, _)| (*p, (pat[0] - at[0]).hypot(pat[2] - at[2]), (pat[1] - at[1]).abs()))
                        .filter(|(_, d, dy)| *d <= AGGRO_RADIUS && *dy <= 10.0)
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if let Some((player, _, _)) = nearest
                        && let Some(target) = host.living(EntityRef::from(player))
                    {
                        mob.set_target(host, Some(target));
                    }
                }
            }
            if let Some(bar) = self.bars.get(&id).copied() {
                if let Some(living) = host.living(ent) {
                    let (health, max) = (living.health(&*host).unwrap_or(0.0), living.max_health(&*host).unwrap_or(1.0));
                    bar.set_value(host, ((health / max.max(1.0)) * 100.0).ceil() as i32);
                }
                let watching: Vec<u128> = bar.players(&*host).unwrap_or_default().into_iter().map(|p| p.uuid()).collect();
                for (player, pat, _) in players {
                    let close = distance(*pat, [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32]) <= BOSS_BAR_RADIUS;
                    match (close, watching.contains(&player.uuid())) {
                        (true, false) => {
                            bar.add_player(host, *player);
                        }
                        (false, true) => {
                            bar.remove_player(host, *player);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// A trap woke an ambush: creatures of `biome` rise around `at`, for whoever is there.
    pub fn ambush(&mut self, host: &mut dyn ServerHost, dim: &str, seed: i64, biome: u8, at: [i32; 3]) -> usize {
        let Some(level) = host.level(dim) else {
            return 0;
        };
        let mut risen = 0;
        for (i, (dx, dz)) in [(2, 0), (-2, 1), (0, -2), (1, 2), (-1, -2)].into_iter().enumerate() {
            if risen >= 3 || self.tracked.len() >= WILD_CAP {
                break;
            }
            let pos = [at[0] + dx, at[1], at[2] + dz];
            if !is_open(&*host, level, pos) {
                continue;
            }
            let roll = hash_u64(at[0] + i as i32, at[1], at[2], seed ^ 0x5452_4150);
            let creature = wilds_expedition::pick_creature(biome, roll);
            if let Some(id) = spawn(host, dim, creature, 1.0, 1.0, 1.0, false, pos) {
                self.tracked.insert(id, Tracked { biome, role: Role::Ambush, name: creature.name, post: None, at: pos, owner: None });
                risen += 1;
            }
        }
        risen
    }

    fn dismiss(&mut self, host: &mut dyn ServerHost, which: impl Fn(&Tracked) -> bool) {
        let ids: Vec<u32> = self.tracked.iter().filter(|(_, t)| which(t)).map(|(id, _)| *id).collect();
        for id in ids {
            self.remove(host, id);
        }
    }

    fn remove(&mut self, host: &mut dyn ServerHost, id: u32) {
        self.tracked.remove(&id);
        if let Some(bar) = self.bars.remove(&id) {
            bar.remove(host);
        }
        if let Some(ent) = host.entity(id) {
            ent.discard(host);
        }
    }
}

fn distance(at: [f64; 3], pos: [i32; 3]) -> f64 {
    let d = [at[0] - f64::from(pos[0]) - 0.5, at[1] - f64::from(pos[1]), at[2] - f64::from(pos[2]) - 0.5];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// How far from its post a creature may stand when something fills the post itself.
const POST_SLACK: i32 = 3;

/// Where the creature of the post `at` stands: the post, or the nearest place with room for it
/// and a floor when a rail, a torch or a piece of the decor is on the post. `air` says whether a
/// block is air, and nothing when it is not loaded. A post nobody could take would keep the
/// chests of its place sealed for a whole cycle.
fn post_stand(at: [i32; 3], air: impl Fn([i32; 3]) -> Option<bool>) -> Option<[i32; 3]> {
    let room = |[x, y, z]: [i32; 3]| air([x, y, z]) == Some(true) && air([x, y + 1, z]) == Some(true);
    if room(at) {
        return Some(at);
    }
    let mut around: Vec<[i32; 3]> = Vec::new();
    for dx in -POST_SLACK..=POST_SLACK {
        for dy in -1..=1 {
            for dz in -POST_SLACK..=POST_SLACK {
                around.push([dx, dy, dz]);
            }
        }
    }
    // The same floor first, then the nearest.
    around.sort_by_key(|[dx, dy, dz]| (dy.abs(), dx * dx + dz * dz));
    around
        .into_iter()
        .map(|[dx, dy, dz]| [at[0] + dx, at[1] + dy, at[2] + dz])
        .find(|&[x, y, z]| room([x, y, z]) && air([x, y - 1, z]) == Some(false))
}

/// Whether a creature can stand in the block `pos`: it and the one above are air.
fn is_open(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    [pos, [pos[0], pos[1] + 1, pos[2]]]
        .iter()
        .all(|p| level.block(host, *p).is_some_and(|b| b.id(host) == "minecraft:air"))
}

fn stack_of(host: &dyn Host, id: &str) -> Option<ItemStack> {
    crate::make_stack(host, id, 1)
}

/// Creates one creature in the block `pos` of `dim`, with its name, strength, size and gear.
/// `named` shows its name above it.
#[allow(clippy::too_many_arguments)]
fn spawn(
    host: &mut dyn ServerHost,
    dim: &str,
    creature: Creature,
    health: f64,
    damage: f64,
    scale: f64,
    named: bool,
    pos: [i32; 3],
) -> Option<u32> {
    let kind = if host.entity_type_exists(creature.kind) { creature.kind } else { "minecraft:zombie" };
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]), f64::from(pos[2]) + 0.5];
    let id = host.summon(dim, kind, at, Compound::new())?;
    let ent = host.entity(id)?;
    let _ = ent.set_saved(host, false);
    ent.add_tag(host, WILD_TAG);
    let name = if named { creature.elite_name } else { creature.name };
    let _ = ent.set_custom_name(host, Some(Text::literal(name)));
    ent.set_custom_name_visible(host, named);
    if let Some(living) = host.living(ent) {
        let (health, damage) = (creature.health * health, creature.damage * damage);
        living.set_attribute_base(host, "minecraft:max_health", health);
        living.set_attribute_base(host, "minecraft:attack_damage", damage);
        if (scale - 1.0).abs() > f64::EPSILON {
            living.set_attribute_base(host, "minecraft:scale", scale);
        }
        living.set_health(host, health as f32);
        if let Some(helmet) = creature.helmet.and_then(|h| stack_of(&*host, h)) {
            let _ = living.set_equipment(host, EquipmentSlot::Head, Some(helmet));
        }
        if let Some(hand) = creature.hand.and_then(|h| stack_of(&*host, h)) {
            let _ = living.set_equipment(host, EquipmentSlot::MainHand, Some(hand));
        }
    }
    Some(id)
}

/// Creates one animal of a farm in the block `pos` of `dim`.
fn spawn_animal(host: &mut dyn ServerHost, dim: &str, kind: &str, pos: [i32; 3]) -> Option<u32> {
    if !host.entity_type_exists(kind) {
        return None;
    }
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]), f64::from(pos[2]) + 0.5];
    let id = host.summon(dim, kind, at, Compound::new())?;
    if let Some(ent) = host.entity(id) {
        let _ = ent.set_saved(host, false);
        ent.add_tag(host, WILD_TAG);
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_creature_of_a_place_finds_room_at_its_post() {
        for seed in [1i64, 2, 3, 7_628_271_971_767_618_529] {
            let plan = Plan::new(seed);
            let mut chunks: HashMap<(i32, i32), crate::wilds_compose::ChunkBlocks> = HashMap::new();
            for site in &plan.sites {
                for mark in plan.marks(site.id) {
                    if !matches!(mark.kind, MarkKind::Guard | MarkKind::Elite | MarkKind::Boss | MarkKind::Animal { .. }) {
                        continue;
                    }
                    for x in [mark.pos[0] - POST_SLACK, mark.pos[0] + POST_SLACK] {
                        for z in [mark.pos[2] - POST_SLACK, mark.pos[2] + POST_SLACK] {
                            let key = (x.div_euclid(16), z.div_euclid(16));
                            chunks.entry(key).or_insert_with(|| crate::wilds_compose::compose(&plan, key.0, key.1));
                        }
                    }
                    let stand = post_stand(mark.pos, |[x, y, z]| {
                        chunks.get(&(x.div_euclid(16), z.div_euclid(16))).map(|c| c.get(x.rem_euclid(16), y, z.rem_euclid(16)) == 0)
                    });
                    assert!(stand.is_some(), "seed {seed}: no room for {:?} of {:?} at {:?}", mark.kind, site.kind, mark.pos);
                }
            }
        }
    }

    #[test]
    fn partitioned_caps_and_unfallen_keepers_seal_chests_before_spawn() {
        const {
            assert!(KEEPER_CAP + ANIMAL_CAP <= WILD_CAP);
            assert!(ROAM_CAP < WILD_CAP);
        }
        let seed = 12_345_i64;
        let plan = Plan::get(seed);
        let mut mobs = WildsMobs::default();
        // Find any site with at least one keeper mark and verify `unfallen_keepers_near` seals it
        // even when `tracked` is completely empty!
        let mut checked = false;
        for site in &plan.sites {
            let marks = plan.marks(site.id);
            if let Some((post_idx, keeper)) = marks
                .iter()
                .enumerate()
                .find(|(_, m)| matches!(m.kind, MarkKind::Guard | MarkKind::Elite | MarkKind::Boss))
            {
                assert!(
                    mobs.unfallen_keepers_near(seed, keeper.pos, 14) >= 1,
                    "unfallen keeper must seal chest even before mob spawns (P0-14)"
                );
                // Mark all keepers near that position as fallen -> unfallen count drops to 0
                for (i, m) in marks.iter().enumerate() {
                    if matches!(m.kind, MarkKind::Guard | MarkKind::Elite | MarkKind::Boss) {
                        mobs.fallen.insert((site.id, i), 100);
                    }
                }
                assert_eq!(mobs.unfallen_keepers_near(seed, keeper.pos, 14), 0);
                let _ = post_idx;
                checked = true;
                break;
            }
        }
        assert!(checked, "expected at least one site with keepers in Wilds plan");
    }
}
