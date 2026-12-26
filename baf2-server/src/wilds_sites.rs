//! The places scattered over the Wild (`docs/WORLDS.md`, D-23, D-25, D-26): relays, caves,
//! abandoned mines, crevasses, camps, watchtowers, farms, shrines, wrecks and bunkers.
//!
//! Each one is built in a [`Canvas`] from the seed of its site, in the colours of its biome,
//! and leaves marks for the server: chests, guards, animals, levers, gates and traps. The tests
//! walk every place of several maps to check that each chest and lever can be reached.

use std::f32::consts::TAU;
use crate::wilds_kit::{self as k, AIR, Canvas, KEEP, MarkKind, Rng};
use crate::wilds_plan::{Site, SiteKind, biome_tier, pick_ore};
use crate::wilds_terrain as t;

/// The materials a biome builds with.
#[derive(Clone, Copy)]
pub struct Style {
    pub wall: u8,
    pub aged: [u8; 2],
    pub floor: u8,
    pub pillar: u8,
    pub plank: u8,
    pub log: u8,
    pub fence: u8,
    pub slab: u8,
    pub cloth: u8,
    pub light: u8,
    /// The rock of the biome, for what is rebuilt in a cut.
    pub rock: u8,
}

pub const fn style(biome: u8) -> Style {
    match biome {
        t::GROVE => Style { wall: k::STONE_BRICKS, aged: [k::MOSSY_BRICKS, k::CRACKED_BRICKS], floor: k::COBBLE, pillar: k::STRIPPED_OAK, plank: k::OAK_PLANKS, log: k::STRIPPED_OAK, fence: k::OAK_FENCE, slab: k::OAK_SLAB, cloth: k::GREEN_WOOL, light: k::LANTERN, rock: k::STONE },
        t::SALT => Style { wall: k::CUT_SANDSTONE, aged: [k::SANDSTONE, k::SMOOTH_SANDSTONE], floor: k::SMOOTH_SANDSTONE, pillar: k::QUARTZ, plank: k::OAK_PLANKS, log: k::STRIPPED_OAK, fence: k::OAK_FENCE, slab: k::OAK_SLAB, cloth: k::WHITE_WOOL, light: k::LANTERN, rock: k::SANDSTONE },
        t::MARSH => Style { wall: k::MUD_BRICKS, aged: [k::PACKED_MUD, k::MOSSY_COBBLE], floor: k::PACKED_MUD, pillar: k::MANGROVE_LOG, plank: k::DARK_OAK_PLANKS, log: k::MANGROVE_LOG, fence: k::DARK_OAK_FENCE, slab: k::SPRUCE_SLAB, cloth: k::BROWN_WOOL, light: k::LANTERN, rock: k::STONE },
        t::OCHRE => Style { wall: k::BRICKS, aged: [k::TERRACOTTA, k::GRANITE], floor: k::RED_SANDSTONE, pillar: k::STRIPPED_OAK, plank: k::SPRUCE_PLANKS, log: k::STRIPPED_OAK, fence: k::SPRUCE_FENCE, slab: k::SPRUCE_SLAB, cloth: k::YELLOW_WOOL, light: k::LANTERN, rock: k::TERRACOTTA },
        t::PEAKS => Style { wall: k::DEEPSLATE_BRICKS, aged: [k::COBBLED_DEEPSLATE, k::TUFF_BRICKS], floor: k::POLISHED_ANDESITE, pillar: k::POLISHED_DEEPSLATE, plank: k::SPRUCE_PLANKS, log: k::SPRUCE_LOG, fence: k::SPRUCE_FENCE, slab: k::SPRUCE_SLAB, cloth: k::BLUE_WOOL, light: k::SOUL_LANTERN, rock: k::STONE },
        t::ASH => Style { wall: k::BLACKSTONE_BRICKS, aged: [k::POLISHED_BLACKSTONE, k::GILDED_BLACKSTONE], floor: k::POLISHED_BLACKSTONE, pillar: k::POLISHED_DEEPSLATE, plank: k::DARK_OAK_PLANKS, log: k::DARK_OAK_LOG, fence: k::DARK_OAK_FENCE, slab: k::DEEPSLATE_SLAB, cloth: k::RED_WOOL, light: k::LANTERN, rock: k::BLACKSTONE },
        _ => Style { wall: k::END_BRICKS, aged: [k::PURPUR, k::END_STONE], floor: k::END_BRICKS, pillar: k::PURPUR, plank: k::DARK_OAK_PLANKS, log: k::DARK_OAK_LOG, fence: k::DARK_OAK_FENCE, slab: k::SMOOTH_SLAB, cloth: k::BLUE_WOOL, light: k::SOUL_LANTERN, rock: k::END_STONE },
    }
}

/// The rank of a chest of a place in a biome of `tier`: an ordinary one, or `bonus` better.
pub const fn rank(tier: u8, bonus: u8) -> u8 {
    let base = match tier {
        0..=2 => 1,
        3 => 2,
        _ => 3,
    };
    let r = base + bonus;
    if r > 5 { 5 } else { r }
}

/// What a builder knows about the place it builds.
pub struct Ctx<'a> {
    pub biome: u8,
    pub tier: u8,
    pub rng: Rng,
    /// The top block of the ground of a column of the world.
    pub ground: &'a dyn Fn(i32, i32) -> i32,
    pub site: &'a Site,
    pub style: Style,
}

impl Ctx<'_> {
    /// Where a column of the canvas (before it is turned) lies in the world.
    pub fn world(&self, c: &Canvas, x: i32, z: i32) -> (i32, i32) {
        let (mut x, mut z, mut sx, mut sz) = (x, z, c.sx, c.sz);
        for _ in 0..self.site.quarter % 4 {
            (x, z) = (sz - 1 - z, x);
            std::mem::swap(&mut sx, &mut sz);
        }
        (self.site.x - sx / 2 + x, self.site.z - sz / 2 + z)
    }

    /// Gives the canvas the real land of its site, for the places built on a relief.
    pub fn lay_ground(&self, c: &mut Canvas) {
        for x in 0..c.sx {
            for z in 0..c.sz {
                let (wx, wz) = self.world(c, x, z);
                let h = (self.ground)(wx, wz);
                c.set_ground(x, z, h - self.site.level + c.ground);
            }
        }
    }
}

/// Builds the blocks of a place.
pub fn build(site: &Site, seed: u64, ground: &dyn Fn(i32, i32) -> i32) -> Canvas {
    let mut cx = Ctx { biome: site.biome, tier: biome_tier(site.biome), rng: Rng::new(seed), ground, site, style: style(site.biome) };
    match site.kind {
        SiteKind::Wonder { .. } => crate::wilds_wonders::build(&mut cx),
        SiteKind::Relay => relay(&mut cx),
        SiteKind::Cave => cave(&mut cx),
        SiteKind::Mine => mine(&mut cx),
        SiteKind::Crevasse => crevasse(&mut cx),
        SiteKind::Camp => camp(&mut cx),
        SiteKind::Tower => tower(&mut cx),
        SiteKind::Farm => farm(&mut cx),
        SiteKind::Shrine => shrine(&mut cx),
        SiteKind::Wreck => wreck(&mut cx),
        SiteKind::Bunker => bunker(&mut cx),
    }
}

/// The first free cell above the floor of a carved column, looking down from `from`.
pub fn floor_under(c: &Canvas, x: i32, from: i32, z: i32) -> Option<i32> {
    let mut y = from;
    if c.get(x, y, z) != AIR {
        return None;
    }
    while y > 1 && c.get(x, y - 1, z) == AIR {
        y -= 1;
    }
    Some(y)
}

/// A light on a post.
pub fn lamp_post(c: &mut Canvas, x: i32, y: i32, z: i32, st: &Style) {
    c.fill([x, y, z], [x, y + 1, z], st.fence);
    c.set(x, y + 2, z, st.light);
}

/// A small tent: five by five, open on one side.
pub fn tent(c: &mut Canvas, x: i32, y: i32, z: i32, cloth: u8) {
    for i in 0..5 {
        for w in 0..5i32 {
            let h = 2 - (w - 2).abs();
            c.set(x + w, y + h, z + i, cloth);
            if i == 4 {
                c.fill([x + w, y, z + i], [x + w, y + h, z + i], cloth);
            }
        }
    }
    c.set(x + 2, y, z + 2, k::WHITE_WOOL);
}

/// A few crates and sacks.
pub fn stores(c: &mut Canvas, x: i32, y: i32, z: i32, rng: &mut Rng) {
    let of = [k::COMPOSTER, k::HAY, k::CRAFTING_TABLE, k::SPRUCE_PLANKS, k::OAK_PLANKS];
    c.set(x, y, z, rng.pick(&of));
    c.set(x + 1, y, z, rng.pick(&of));
    if rng.chance(0.6) {
        c.set(x, y + 1, z, rng.pick(&of));
    }
}

// ------------------------------------------------------------------------------------- relay

/// A Drop Pad on a dais, under a mast one sees from far: the way home.
fn relay(cx: &mut Ctx) -> Canvas {
    let st = cx.style;
    let mut c = Canvas::new(9, 18, 9, 1);
    c.disc(4, 0, 4, 4.3, st.floor);
    c.disc(4, 0, 4, 2.3, k::SMOOTH_STONE);
    // On the dais, as on an island: set in the floor, the thin pad lies at the bottom of a hole.
    c.set(4, 1, 4, k::DROP_PAD);
    for (x, z) in [(1, 1), (7, 1), (1, 7), (7, 7)] {
        c.fill([x, 1, z], [x, 2, z], st.pillar);
        c.set(x, 3, z, k::SEA_LANTERN);
    }
    c.fill([4, 1, 8], [4, 13, 8], st.pillar);
    c.set(4, 14, 8, k::SEA_LANTERN);
    c.fill([4, 11, 6], [4, 13, 7], k::GREEN_WOOL);
    c.mark(MarkKind::Entrance, 4, 1, 0);
    c
}

// -------------------------------------------------------------------------------------- camp

/// A palisade, tents around a fire, a lookout and the camp's chest.
fn camp(cx: &mut Ctx) -> Canvas {
    let st = cx.style;
    let rng = &mut cx.rng;
    let mut c = Canvas::new(29, 14, 29, 1);
    let m = 14;
    // The palisade, with a gate to the north and a breach somewhere.
    let breach = rng.unit() * TAU;
    for step in 0..180 {
        let a = step as f32 / 180.0 * TAU;
        let (x, z) = (m + (12.6 * a.cos()).round() as i32, m + (12.6 * a.sin()).round() as i32);
        let gate = (x - m).abs() <= 1 && z < m;
        let gap = (a - breach).abs() < 0.22;
        if !gate && !gap {
            let tall = 3 + (rng.below(2) as i32);
            c.fill([x, 1, z], [x, tall, z], k::SPRUCE_LOG);
        }
    }
    c.fill([m - 2, 1, 1], [m - 2, 4, 1], st.log);
    c.fill([m + 2, 1, 1], [m + 2, 4, 1], st.log);
    c.fill([m - 2, 5, 1], [m + 2, 5, 1], st.plank);
    c.set(m, 4, 1, st.light);
    // The fire.
    c.disc(m, 0, m, 2.2, k::COARSE_DIRT);
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        c.set(m + dx, 1, m + dz, k::COBBLE);
    }
    c.set(m, 0, m, k::NETHERRACK);
    c.set(m, 1, m, k::MAGMA);
    // Tents around it.
    tent(&mut c, 4, 1, 8, st.cloth);
    tent(&mut c, 20, 1, 8, st.cloth);
    tent(&mut c, 12, 1, 19, k::WHITE_WOOL);
    stores(&mut c, 8, 1, 17, rng);
    stores(&mut c, 19, 1, 16, rng);
    // The lookout: a platform on four posts, with a ladder.
    for (x, z) in [(20, 19), (23, 19), (20, 22), (23, 22)] {
        c.fill([x, 1, z], [x, 5, z], st.log);
    }
    c.fill([20, 5, 19], [23, 5, 22], st.plank);
    c.fill([21, 1, 18], [21, 5, 18], k::LADDER_N);
    c.set(21, 5, 19, AIR);
    c.fill([20, 6, 22], [23, 6, 22], st.fence);
    lamp_post(&mut c, 7, 1, 5, &st);
    lamp_post(&mut c, 21, 1, 5, &st);
    // The chest in the back tent, kept by the camp's chief.
    c.chest(14, 1, 22, rank(cx.tier, 0));
    c.mark(MarkKind::Elite, 14, 1, 17);
    for (x, z) in [(11, 12), (17, 12), (14, 6), (9, 15)] {
        c.mark(MarkKind::Guard, x, 1, z);
    }
    c.mark(MarkKind::Guard, 22, 6, 20);
    c.mark(MarkKind::Entrance, m, 1, 0);
    c
}

// ------------------------------------------------------------------------------------- tower

/// A round watchtower with a barred door: its lever is behind it.
fn tower(cx: &mut Ctx) -> Canvas {
    let st = cx.style;
    let floors = cx.rng.range(2, 3);
    let top = 1 + floors * 6;
    let mut c = Canvas::new(15, top + 6, 15, 1);
    let m = 7;
    c.disc(m, 0, m, 6.4, st.floor);
    c.tube_wall(m, 1, top, m, 5.0, st.wall);
    for f in 1..=floors {
        let y = f * 6;
        c.disc(m, y, m, 4.4, st.plank);
        c.set(m, y, m + 4, AIR);
        // Narrow windows on each floor.
        for (x, z) in [(m - 5, m), (m + 5, m), (m, m - 5)] {
            c.fill([x, y - 3, z], [x, y - 2, z], AIR);
        }
    }
    c.fill([m, 1, m + 4], [m, top, m + 4], k::LADDER_N);
    // The top: a stone floor with battlements.
    c.disc(m, top, m, 5.4, st.wall);
    c.set(m, top, m + 4, k::LADDER_N);
    for step in 0..32 {
        let a = step as f32 / 32.0 * TAU;
        if step % 2 == 0 {
            c.set(m + (5.2 * a.cos()).round() as i32, top + 1, m + (5.2 * a.sin()).round() as i32, st.wall);
        }
    }
    c.ruin(&[st.wall], &st.aged, 0.3, 0.05, &mut cx.rng);
    // Keep the ladder's wall and the roof under the chest whole.
    c.fill([m, 1, m + 5], [m, top, m + 5], st.wall);
    c.disc(m, top, m, 3.0, st.wall);
    c.set(m, top, m + 4, k::LADDER_N);
    // The barred door, to the north, and its lever at the back.
    for y in 1..=2 {
        c.set(m, y, m - 5, k::IRON_BARS);
        c.mark(MarkKind::Gate { gate: 0 }, m, y, m - 5);
    }
    c.set(m, 1, m + 7, k::LEVER);
    c.mark(MarkKind::Lever { gate: 0 }, m, 1, m + 7);
    c.set(m, 4, m - 3, st.light);
    c.set(m - 3, 1, m, k::HAY);
    c.chest(m, top + 1, m, rank(cx.tier, 1));
    c.mark(MarkKind::Elite, m - 2, top + 1, m);
    c.mark(MarkKind::Guard, m, 1, m);
    c.mark(MarkKind::Guard, m, 7, m - 2);
    c.mark(MarkKind::Entrance, m, 1, 0);
    c
}

// -------------------------------------------------------------------------------------- farm

/// A barn, two pens of animals, fields and a well: nothing hostile lives here.
fn farm(cx: &mut Ctx) -> Canvas {
    let st = cx.style;
    let rng = &mut cx.rng;
    let mut c = Canvas::new(39, 12, 33, 1);
    // The barn.
    c.fill([2, 0, 2], [12, 0, 10], st.plank);
    c.walls([2, 1, 2], [12, 4, 10], st.plank);
    for (x, z) in [(2, 2), (12, 2), (2, 10), (12, 10)] {
        c.fill([x, 1, z], [x, 5, z], st.log);
    }
    c.fill([1, 5, 1], [13, 5, 11], st.slab);
    c.fill([3, 6, 3], [11, 6, 9], st.plank);
    c.fill([5, 7, 5], [9, 7, 7], st.slab);
    c.fill([6, 1, 10], [8, 3, 10], AIR);
    c.fill([3, 1, 3], [4, 2, 5], k::HAY);
    c.fill([10, 1, 3], [11, 1, 4], k::HAY);
    c.set(7, 4, 6, k::HANGING_LANTERN);
    c.chest(11, 1, 8, 1);
    // Two pens, each with a stile of hay to climb over the fence.
    let animals = [rng.below(3) as u8, 1 + rng.below(2) as u8];
    for (i, x0) in [16, 27].into_iter().enumerate() {
        c.walls([x0, 1, 2], [x0 + 9, 1, 11], st.fence);
        c.set(x0 + 4, 1, 12, k::HAY);
        c.set(x0 + 4, 1, 10, k::HAY);
        c.set(x0 + 1, 1, 3, k::COMPOSTER);
        c.set(x0 + 8, 1, 3, k::HAY);
        for (dx, dz) in [(3, 4), (6, 6), (4, 8)] {
            c.mark(MarkKind::Animal { kind: animals[i] }, x0 + dx, 1, 2 + dz);
        }
    }
    // The fields, watered by a ditch.
    for x in 4..=12 {
        for z in 16..=30 {
            if x == 8 {
                c.set(x, 0, z, k::WATER);
            } else {
                c.set(x, 0, z, k::FARMLAND);
                c.set(x, 1, z, if x < 8 { k::WHEAT } else if z < 23 { k::CARROTS } else { k::POTATOES });
            }
        }
    }
    for _ in 0..7 {
        let (x, z) = (rng.range(17, 24), rng.range(17, 29));
        c.set(x, 1, z, if rng.chance(0.5) { k::PUMPKIN } else { k::MELON });
    }
    // A scarecrow among the pumpkins.
    c.fill([21, 1, 23], [21, 2, 23], st.fence);
    c.set(21, 3, 23, k::PUMPKIN);
    c.set(20, 2, 23, k::HAY);
    c.set(22, 2, 23, k::HAY);
    // The well.
    c.fill([30, 0, 20], [32, 1, 22], k::COBBLE);
    c.set(31, 1, 21, k::WATER);
    c.set(31, 0, 21, k::WATER);
    for (x, z) in [(30, 20), (32, 20), (30, 22), (32, 22)] {
        c.fill([x, 2, z], [x, 3, z], st.fence);
    }
    c.fill([30, 4, 20], [32, 4, 22], st.slab);
    lamp_post(&mut c, 15, 1, 14, &st);
    lamp_post(&mut c, 27, 1, 14, &st);
    // Hens and pigs roam the yard.
    for (x, z) in [(28, 26), (33, 27), (31, 29)] {
        c.mark(MarkKind::Animal { kind: 3 }, x, 1, z);
    }
    for (x, z) in [(14, 20), (15, 26)] {
        c.mark(MarkKind::Animal { kind: 2 }, x, 1, z);
    }
    c.mark(MarkKind::Entrance, 19, 1, 14);
    c
}

// ------------------------------------------------------------------------------------ shrine

/// A ring of standing stones around an altar, over a crypt closed by a gate.
fn shrine(cx: &mut Ctx) -> Canvas {
    let st = cx.style;
    let g = 9;
    let mut c = Canvas::new(21, g + 9, 21, g);
    let m = 10;
    c.disc(m, g - 1, m, 9.2, st.floor);
    c.disc(m, g - 1, m, 3.4, k::CHISELED_BRICKS);
    for i in 0..6 {
        let a = i as f32 * 1.047 + 0.52;
        let (x, z) = (m + (7.0 * a.cos()).round() as i32, m + (7.0 * a.sin()).round() as i32);
        let tall = cx.rng.range(2, 6);
        c.fill([x, g, z], [x, g + tall, z], st.pillar);
        if tall >= 5 {
            c.set(x, g + tall + 1, z, st.light);
        }
    }
    // The altar and its stone.
    c.fill([m - 1, g, m - 1], [m + 1, g, m + 1], k::SMOOTH_STONE);
    c.set(m, g + 1, m, k::TABLET);
    c.mark(MarkKind::Tablet, m, g + 1, m);
    // The crypt.
    c.room([5, 1, 5], [15, 6, 15], st.wall);
    c.sprinkle([5, 1, 5], [15, 6, 15], st.wall, st.aged[0], 0.25, &mut cx.rng);
    // The stairs: down from the edge of the ring, then into the crypt through its gate.
    c.corridor([3, g, 18], [10, 2, 18], 1, 3, Some(st.floor));
    c.corridor([10, 2, 18], [10, 2, 14], 1, 3, Some(st.floor));
    for y in 2..=3 {
        c.set(m, y, 15, k::IRON_BARS);
        c.mark(MarkKind::Gate { gate: 0 }, m, y, 15);
    }
    c.set(m, 4, 15, st.wall);
    c.set(16, g, 4, k::LEVER);
    c.mark(MarkKind::Lever { gate: 0 }, 16, g, 4);
    for (x, z) in [(6, 6), (14, 6), (6, 14), (14, 14)] {
        c.set(x, 2, z, k::SOUL_LANTERN);
    }
    c.fill([7, 2, 9], [7, 2, 11], k::SMOOTH_STONE);
    c.fill([13, 2, 9], [13, 2, 11], k::SMOOTH_STONE);
    c.chest(m, 2, 6, rank(cx.tier, 1));
    c.set(8, 2, 6, k::TABLET);
    c.mark(MarkKind::Tablet, 8, 2, 6);
    c.mark(MarkKind::Elite, m, 2, 9);
    c.mark(MarkKind::Trap, m, 2, 12);
    c.mark(MarkKind::Entrance, 2, g, 18);
    c
}

// ------------------------------------------------------------------------------------- wreck

/// A cargo drone broken in two, its load thrown around.
fn wreck(cx: &mut Ctx) -> Canvas {
    let rng = &mut cx.rng;
    let g = 3;
    let mut c = Canvas::new(33, 16, 21, g);
    let (cy, cz) = (g + 2, 10);
    // Scorched ground.
    for _ in 0..70 {
        let (x, z) = (rng.range(2, 30), rng.range(3, 17));
        c.set(x, g - 1, z, rng.pick(&[k::COAL_BLOCK, k::COARSE_DIRT, k::BLACKSTONE, k::GRAVEL]));
    }
    // The hull: a tube along `x`, open where it broke.
    for x in 5..=27 {
        if (15..=17).contains(&x) {
            continue;
        }
        for dy in -4i32..=4 {
            for dz in -4i32..=4 {
                let d = ((dy * dy + dz * dz) as f32).sqrt();
                if d <= 3.9 {
                    let shell = d > 2.9;
                    let block = if !shell { AIR } else if (x + dz) % 5 == 0 { k::LIGHT_GRAY_CONCRETE } else { k::IRON_BLOCK };
                    c.set(x, cy + dy, cz + dz, block);
                }
            }
        }
        // A deck to walk on.
        c.fill([x, g - 1, cz - 2], [x, g - 1, cz + 2], k::GRAY_CONCRETE);
    }
    // The nose and its windows, the tail and its fin.
    c.ball([28, cy, cz], 3.4, k::IRON_BLOCK);
    c.ball([28, cy, cz], 2.4, AIR);
    c.fill([30, cy, cz - 1], [30, cy + 1, cz + 1], k::GLASS);
    c.fill([5, cy - 3, cz - 3], [5, cy + 3, cz + 3], k::IRON_BLOCK);
    c.fill([5, cy + 4, cz], [8, cy + 8, cz], k::RED_CONCRETE);
    c.fill([10, cy, cz - 9], [14, cy, cz - 4], k::IRON_BLOCK);
    c.fill([10, cy, cz + 4], [13, cy, cz + 7], k::IRON_BLOCK);
    for _ in 0..14 {
        let (x, z) = (rng.range(12, 22), rng.range(2, 18));
        if c.get(x, g, z) == KEEP {
            c.set(x, g, z, rng.pick(&[k::IRON_BLOCK, k::IRON_BARS, k::COAL_BLOCK, k::MAGMA]));
        }
    }
    c.fill([15, g, cz - 2], [17, g + 3, cz + 2], AIR);
    c.set(9, g + 3, cz, k::REDSTONE_LAMP);
    c.set(24, g + 4, cz, k::SEA_LANTERN);
    c.chest(7, g, cz, rank(cx.tier, if cx.biome == t::IMPACT { 1 } else { 0 }));
    // A container thrown clear, open on one side.
    c.fill([20, g, 15], [25, g + 2, 18], k::ORANGE_CONCRETE);
    c.fill([21, g, 15], [24, g + 1, 17], AIR);
    c.chest(24, g, 17, rank(cx.tier, 0));
    c.mark(MarkKind::Guard, 16, g, 5);
    c.mark(MarkKind::Guard, 22, g, 13);
    c.mark(MarkKind::Elite, 12, g, cz);
    c.mark(MarkKind::Entrance, 16, g, 1);
    c
}

// -------------------------------------------------------------------------------------- cave

/// Carves a gallery one can walk both ways, from the feet position `a` to the feet position
/// `b`: three blocks wide, its floor one step at a time. Returns the feet positions along it.
pub fn gallery(c: &mut Canvas, a: [i32; 3], b: [i32; 3], rock: u8) -> Vec<[i32; 3]> {
    let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
    let n = dx.abs() + dz.abs();
    // Level at both ends for a few steps, so that the ways out of one room do not cut each
    // other's floor; the slope lies in between.
    let flat = ((n - (b[1] - a[1]).abs()) / 2).clamp(0, 4);
    let mut path = Vec::with_capacity(n as usize + 1);
    let (mut x, mut z, mut ex, mut ez) = (a[0], a[2], 0, 0);
    for i in 0..=n {
        let along = ((i - flat) as f32 / (n - 2 * flat).max(1) as f32).clamp(0.0, 1.0);
        let y = a[1] + ((b[1] - a[1]) as f32 * along).round() as i32;
        path.push([x, y, z]);
        if i < n {
            let along_x = ez >= dz.abs() || (ex < dx.abs() && (ex + 1) * dz.abs() <= (ez + 1) * dx.abs());
            if along_x {
                x += dx.signum();
                ex += 1;
            } else {
                z += dz.signum();
                ez += 1;
            }
        }
    }
    for &[x, y, z] in &path {
        for ox in -1..=1 {
            for oz in -1..=1 {
                let top = if ox != 0 && oz != 0 { 2 } else { 3 };
                c.fill([x + ox, y, z + oz], [x + ox, y + top, z + oz], AIR);
            }
        }
    }
    // The floor last, where the gallery crosses a void: a ramp of rock down to what is below.
    for &[x, y, z] in &path {
        for ox in -1..=1 {
            for oz in -1..=1 {
                let mut fy = y - 1;
                while fy > 0 && y - fy <= 8 && c.class_at(x + ox, fy, z + oz) == k::Class::Air {
                    c.set(x + ox, fy, z + oz, rock);
                    fy -= 1;
                }
            }
        }
    }
    path
}

/// Carves a room with a flat floor under a rough dome; `at` is the feet position at its centre.
pub fn dome(c: &mut Canvas, at: [i32; 3], r: [f32; 3], rng: &mut Rng) {
    for dx in -(r[0] as i32) - 1..=r[0] as i32 + 1 {
        for dz in -(r[2] as i32) - 1..=r[2] as i32 + 1 {
            let rough = 1.0 + (rng.unit() - 0.5) * 0.3;
            for dy in 0..=r[1] as i32 + 1 {
                let d = (dx as f32 / r[0]).powi(2) + (dy as f32 / r[1]).powi(2) + (dz as f32 / r[2]).powi(2);
                if d <= rough {
                    c.set(at[0] + dx, at[1] + dy, at[2] + dz, AIR);
                }
            }
        }
    }
}

/// A cave: a mouth under an arch of rock, then rooms and galleries with ore in their walls.
fn cave(cx: &mut Ctx) -> Canvas {
    let biome = cx.biome;
    let st = cx.style;
    let rng = &mut cx.rng;
    let g = 30;
    let mut c = Canvas::new(49, g + 9, 49, g);
    let m = 24;
    // Rooms are feet positions at the centre of their floor. The first lies down a ramp from
    // the mouth; each other one hangs from a room already there.
    let a = rng.unit() * TAU;
    let mouth = [m, g, m];
    let first = [m + (15.0 * a.cos()) as i32, g - 6, m + (15.0 * a.sin()) as i32];
    let mut rooms: Vec<([i32; 3], [f32; 3])> = vec![(first, [rng.range(4, 6) as f32, 3.4, rng.range(4, 6) as f32])];
    let mut ways: Vec<([i32; 3], [i32; 3])> = vec![(mouth, first)];
    let wanted = rng.range(4, 6);
    let mut tries = 0;
    while (rooms.len() as i32) < wanted && tries < 400 {
        tries += 1;
        let from = rooms[rng.below(rooms.len() as u32) as usize].0;
        let a = rng.unit() * TAU;
        let far = rng.range(13, 18) as f32;
        let (dx, dz) = ((far * a.cos()) as i32, (far * a.sin()) as i32);
        let steps = dx.abs() + dz.abs();
        let to = [from[0] + dx, from[1] + rng.range(-6, 1).max(8 - steps), from[2] + dz];
        let r = [rng.range(4, 7) as f32, rng.range(3, 5) as f32, rng.range(4, 7) as f32];
        let inside = to[0] - r[0] as i32 >= 4 && to[0] + r[0] as i32 <= 44 && to[2] - r[2] as i32 >= 4 && to[2] + r[2] as i32 <= 44;
        let depth_ok = to[1] >= 3 && to[1] + r[1] as i32 <= g - 7;
        let apart = rooms.iter().all(|(o, _)| (o[0] - to[0]).abs() + (o[2] - to[2]).abs() > 10);
        // Not under the mouth.
        let clear = (to[0] - m).abs().max((to[2] - m).abs()) > 10;
        // Well apart from the other ways out of the same room, and not across any other way.
        let turn = |end: [i32; 3]| {
            let (ux, uz) = ((end[0] - from[0]) as f32, (end[2] - from[2]) as f32);
            let cos = (ux * dx as f32 + uz * dz as f32) / ((ux * ux + uz * uz).sqrt() * ((dx * dx + dz * dz) as f32).sqrt()).max(0.001);
            cos < 0.45
        };
        let spread = ways.iter().all(|(wa, wb)| (*wa != from || turn(*wb)) && (*wb != from || turn(*wa)));
        let crossing = ways.iter().filter(|(wa, wb)| *wa != from && *wb != from).any(|(wa, wb)| {
            (0..=12).any(|i| {
                let t = i as f32 / 12.0;
                let p = [from[0] as f32 + dx as f32 * t, from[2] as f32 + dz as f32 * t];
                (0..=12).any(|j| {
                    let u = j as f32 / 12.0;
                    let q = [wa[0] as f32 + (wb[0] - wa[0]) as f32 * u, wa[2] as f32 + (wb[2] - wa[2]) as f32 * u];
                    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() < 7.0
                })
            })
        });
        if inside && depth_ok && apart && clear && spread && !crossing {
            ways.push((from, to));
            rooms.push((to, r));
        }
    }
    for (at, r) in &rooms {
        dome(&mut c, *at, *r, rng);
    }
    // The arch over the mouth, across the way in.
    let (px, pz) = ((-4.0 * a_sin(first, mouth)).round() as i32, (4.0 * a_cos(first, mouth)).round() as i32);
    c.blob([m + px, g + 1, m + pz], [1.8, 3.4, 1.8], st.rock);
    c.blob([m - px, g + 1, m - pz], [1.8, 3.4, 1.8], st.rock);
    c.stroke([m + px, g + 4, m + pz], [m - px, g + 4, m - pz], 1.3, st.rock);
    let mut paths = Vec::new();
    for (from, to) in &ways {
        paths.push(gallery(&mut c, *from, *to, st.rock));
    }
    c.set(m + px / 2, g + 3, m + pz / 2, k::HANGING_LANTERN);

    // Ore in the walls, then what lives in the rooms.
    for i in 0..rng.range(9, 12) {
        let ore = pick_ore(biome, rng);
        // In the wall of a room, or along a gallery below the first ramp.
        let (lo, hi) = if i % 3 != 2 || paths.len() < 2 {
            let (at, r) = rooms[rng.below(rooms.len() as u32) as usize];
            ([at[0] - r[0] as i32 - 1, at[1] - 1, at[2] - r[2] as i32 - 1], [at[0] + r[0] as i32 + 1, at[1] + r[1] as i32 + 1, at[2] + r[2] as i32 + 1])
        } else {
            let path = &paths[rng.range(1, paths.len() as i32 - 1) as usize];
            let p = path[rng.below(path.len() as u32) as usize];
            ([p[0] - 2, p[1] - 1, p[2] - 2], [p[0] + 2, p[1] + 4, p[2] + 2])
        };
        c.veins(lo, hi, ore, 1, 6, &[], rng);
    }
    let deepest = rooms.iter().enumerate().skip(1).min_by_key(|(_, (at, _))| at[1]).map_or(0, |(i, _)| i);
    for (i, (at, r)) in rooms.iter().enumerate() {
        for _ in 0..3 {
            let (x, z) = (at[0] + rng.range(-(r[0] as i32) + 1, r[0] as i32 - 1), at[2] + rng.range(-(r[2] as i32) + 1, r[2] as i32 - 1));
            if let Some(y) = floor_under(&c, x, at[1] + 1, z) {
                match biome {
                    t::ASH => c.set(x, y - 1, z, k::MAGMA),
                    t::IMPACT => c.set(x, y, z, k::AMETHYST_CLUSTER),
                    _ => c.set(x, y, z, k::TORCH),
                }
            }
        }
        // Stone teeth along the edge of the room.
        for _ in 0..5 {
            let a = rng.unit() * TAU;
            let (x, z) = (at[0] + ((r[0] - 1.0) * a.cos()) as i32, at[2] + ((r[2] - 1.0) * a.sin()) as i32);
            let on_a_way = paths.iter().flatten().any(|p| (p[0] - x).abs() <= 2 && (p[2] - z).abs() <= 2);
            if let (false, Some(y)) = (on_a_way, floor_under(&c, x, at[1] + 1, z)) {
                c.fill([x, y, z], [x, y + rng.range(0, 2), z], k::DRIPSTONE);
            }
        }
        if let Some(y) = floor_under(&c, at[0], at[1] + 1, at[2]) {
            if i == deepest {
                c.mark(MarkKind::Elite, at[0], y, at[2]);
            } else {
                c.mark(MarkKind::Guard, at[0], y, at[2]);
            }
        }
    }
    // The chest in the deepest room, off the way in; a pool in the first one.
    let (at, _) = rooms[deepest];
    for (dx, dz) in [(2, 2), (-2, 2), (2, -2), (-2, -2), (3, 0), (0, 3)] {
        let (x, z) = (at[0] + dx, at[2] + dz);
        let on_a_way = paths.iter().flatten().any(|p| (p[0] - x).abs() <= 1 && (p[2] - z).abs() <= 1);
        if let (false, Some(y)) = (on_a_way, floor_under(&c, x, at[1] + 1, z)) {
            c.chest(x, y, z, rank(cx.tier, 1));
            break;
        }
    }
    let (at, r) = rooms[0];
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            let (x, z) = (at[0] + dx + (r[0] as i32 - 3), at[2] + dz);
            if dx * dx + dz * dz <= 4 && c.get(x, at[1], z) == AIR && c.class_at(x, at[1] - 1, z) == k::Class::Solid && c.class_at(x, at[1] - 2, z) == k::Class::Solid {
                let lake = if biome == t::ASH { k::LAVA } else { k::WATER };
                let dry = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|(ox, oz)| c.class_at(x + ox, at[1] - 1, z + oz) != k::Class::Air);
                if dry && lake == k::WATER {
                    c.set(x, at[1] - 1, z, lake);
                }
            }
        }
    }
    if paths.len() > 2 {
        let mid = paths[2][paths[2].len() / 2];
        c.mark(MarkKind::Trap, mid[0], mid[1], mid[2]);
    }
    c.mark(MarkKind::Entrance, m, g, m);
    c
}

/// The sine and cosine of the flat direction from `from` to `to`.
fn a_sin(to: [i32; 3], from: [i32; 3]) -> f32 {
    let (dx, dz) = ((to[0] - from[0]) as f32, (to[2] - from[2]) as f32);
    dz / (dx * dx + dz * dz).sqrt().max(1.0)
}

fn a_cos(to: [i32; 3], from: [i32; 3]) -> f32 {
    let (dx, dz) = ((to[0] - from[0]) as f32, (to[2] - from[2]) as f32);
    dx / (dx * dx + dz * dz).sqrt().max(1.0)
}

// -------------------------------------------------------------------------------------- mine

/// Timber frames along a gallery, with a rail and a light now and then.
fn timbering(c: &mut Canvas, from: [i32; 3], to: [i32; 3], st: &Style, rails: bool, rng: &mut Rng) {
    let along_x = from[2] == to[2];
    let n = if along_x { (to[0] - from[0]).abs() } else { (to[2] - from[2]).abs() };
    for i in 0..=n {
        let t = i as f32 / n.max(1) as f32;
        let x = from[0] + ((to[0] - from[0]) as f32 * t).round() as i32;
        let z = from[2] + ((to[2] - from[2]) as f32 * t).round() as i32;
        let Some(y) = floor_under(c, x, from[1].max(to[1]) + 1, z) else { continue };
        if rails && rng.chance(0.85) {
            c.set(x, y, z, if along_x { k::RAIL_EW } else { k::RAIL_NS });
        }
        if i % 4 == 2 {
            let (sx, sz) = if along_x { (0, 1) } else { (1, 0) };
            for side in [-1, 1] {
                let (px, pz) = (x + sx * side, z + sz * side);
                if c.get(px, y, pz) == AIR {
                    c.fill([px, y, pz], [px, y + 1, pz], st.log);
                }
            }
            c.fill([x - sx, y + 2, z - sz], [x + sx, y + 2, z + sz], st.plank);
            if i % 8 == 2 {
                c.set(x, y + 1, z, k::HANGING_LANTERN);
            } else if rng.chance(0.3) {
                c.set(x, y + 1, z, k::COBWEB);
            }
        }
    }
}

/// An abandoned mine: an adit, two levels of timbered galleries, rails, rich veins.
fn mine(cx: &mut Ctx) -> Canvas {
    let biome = cx.biome;
    let st = cx.style;
    let rng = &mut cx.rng;
    let g = 26;
    let mut c = Canvas::new(41, g + 10, 57, g);
    let (y1, y2) = (g - 10, g - 18);
    // The galleries, as feet positions: the adit, the first level, the ramp, the second level.
    let galleries: [([i32; 3], [i32; 3]); 7] = [
        ([20, g, 28], [20, y1, 8]),
        ([4, y1, 8], [36, y1, 8]),
        ([8, y1, 8], [8, y1, 30]),
        ([32, y1, 8], [32, y1, 24]),
        ([8, y1, 30], [8, y2, 46]),
        ([8, y2, 46], [34, y2, 46]),
        ([24, y2, 46], [24, y2, 34]),
    ];
    for (from, to) in galleries {
        c.corridor(from, to, 3, 3, None);
    }
    // Ore first, on bare walls; the timber comes after.
    for _ in 0..rng.range(11, 14) {
        let ore = pick_ore(biome, rng);
        c.veins([2, y2 - 1, 2], [38, y1 + 3, 54], ore, 1, 6, &[], rng);
    }
    for (i, (from, to)) in galleries.into_iter().enumerate() {
        timbering(&mut c, from, to, &st, i == 1 || i == 5, rng);
    }
    // The portal on the surface, a small headframe and what the miners left.
    for x in [18, 22] {
        c.fill([x, g, 27], [x, g + 3, 27], st.log);
    }
    c.fill([18, g + 4, 27], [22, g + 4, 27], st.plank);
    c.set(20, g + 3, 27, k::HANGING_LANTERN);
    for (x, z) in [(24, 31), (27, 31), (24, 34), (27, 34)] {
        c.fill([x, g, z], [x, g + 6, z], st.log);
    }
    c.fill([24, g + 6, 31], [27, g + 6, 34], st.plank);
    c.fill([25, g + 7, 32], [26, g + 8, 33], k::IRON_BARS);
    stores(&mut c, 14, g, 31, rng);
    c.set(15, g, 33, k::RAW_IRON_BLOCK);
    c.set(13, g, 24, k::TABLET);
    c.mark(MarkKind::Tablet, 13, g, 24);
    // A fall of rock at the end of the first level.
    c.fill([3, y1, 7], [5, y1 + 1, 7], k::GRAVEL);
    c.fill([3, y1, 9], [4, y1, 9], k::COBBLE);
    c.chest(35, y1, 9, rank(cx.tier, 0));
    c.chest(24, y2, 34, rank(cx.tier, 1));
    c.mark(MarkKind::Elite, 24, y2, 38);
    for (x, y, z) in [(14, y1, 8), (32, y1, 20), (8, y1, 22), (26, y2, 46)] {
        c.mark(MarkKind::Guard, x, y, z);
    }
    c.mark(MarkKind::Trap, 8, y2, 44);
    c.mark(MarkKind::Entrance, 20, g, 30);
    c
}

// ---------------------------------------------------------------------------------- crevasse

/// A crack in the ground: a ramp down at one end, ore all along its walls.
fn crevasse(cx: &mut Ctx) -> Canvas {
    let biome = cx.biome;
    let st = cx.style;
    let rng = &mut cx.rng;
    let g = 17;
    let depth = 13;
    let mut c = Canvas::new(21, g + 6, 65, g);
    let phase = rng.unit() * TAU;
    let centre = |z: i32| 10 + (3.0 * (z as f32 / 9.0 + phase).sin()).round() as i32;
    for z in 3..=60 {
        let down = if z < 24 { (z - 3) * depth / 20 } else { depth };
        let top_half = 3.0 + (z as f32 / 5.0 + phase).cos();
        for d in 0..=down {
            let half = (top_half * (1.0 - 0.5 * d as f32 / depth as f32) + 0.7).round() as i32;
            for x in centre(z) - half..=centre(z) + half {
                c.set(x, g - d, z, AIR);
            }
        }
        // Keep the cut open above the ground too, in case the land rises around it.
        for x in centre(z) - 1..=centre(z) + 1 {
            c.fill([x, g, z], [x, g + 3, z], AIR);
        }
    }
    // A span of rock left across the crack.
    let z = 38;
    c.fill([centre(z) - 6, g - 2, z - 1], [centre(z) + 6, g - 1, z + 1], st.rock);
    for _ in 0..rng.range(9, 12) {
        let ore = pick_ore(biome, rng);
        c.veins([1, g - depth, 4], [19, g - 2, 60], ore, 1, 6, &[], rng);
    }
    for z in (26..58).step_by(8) {
        let x = centre(z);
        if let Some(y) = floor_under(&c, x, g - 3, z) {
            let block = if biome == t::ASH { k::MAGMA } else if biome == t::IMPACT { k::CRYING_OBSIDIAN } else { k::TORCH };
            if block == k::TORCH {
                c.set(x + 1, y, z, block);
            } else {
                c.set(x + 1, y - 1, z, block);
            }
        }
    }
    // Old bones at the bottom, and the chest at the far end.
    let end = 58;
    if let Some(y) = floor_under(&c, centre(end), g - 3, end) {
        c.chest(centre(end), y, end, rank(cx.tier, 0));
        c.set(centre(end - 3), y, end - 3, k::BONE);
        c.set(centre(end - 4) + 1, y, end - 4, k::BONE);
    }
    for z in [30, 46] {
        if let Some(y) = floor_under(&c, centre(z), g - 3, z) {
            c.mark(MarkKind::Guard, centre(z), y, z);
        }
    }
    c.mark(MarkKind::Entrance, centre(3), g, 2);
    c
}

// ------------------------------------------------------------------------------------ bunker

/// A hatch on the surface, and under it a hall, a generator room and a vault with two gates.
fn bunker(cx: &mut Ctx) -> Canvas {
    let rng = &mut cx.rng;
    let g = 16;
    let yb = g - 8;
    let wall = k::GRAY_CONCRETE;
    let mut c = Canvas::new(35, g + 8, 35, g);
    // The rooms below.
    c.room([5, yb - 1, 21], [31, yb + 4, 33], wall);
    c.room([5, yb - 1, 5], [15, yb + 4, 17], wall);
    c.room([18, yb - 1, 5], [26, yb + 4, 15], wall);
    c.sprinkle([5, yb - 1, 5], [31, yb + 4, 33], wall, k::LIGHT_GRAY_CONCRETE, 0.18, rng);
    // The hatch house and the stairs down.
    c.fill([14, g - 1, 14], [20, g - 1, 20], k::SMOOTH_STONE);
    c.walls([14, g, 14], [20, g + 3, 20], wall);
    c.fill([14, g + 4, 14], [20, g + 4, 20], k::SMOOTH_STONE);
    c.corridor([17, g, 18], [29, yb, 18], 1, 3, Some(k::SMOOTH_STONE));
    c.corridor([29, yb, 18], [29, yb, 23], 1, 3, Some(k::SMOOTH_STONE));
    c.corridor([10, yb, 16], [10, yb, 22], 1, 3, Some(k::SMOOTH_STONE));
    c.corridor([22, yb, 14], [22, yb, 22], 1, 3, Some(k::SMOOTH_STONE));
    // The door of the house and its lever behind it; the gate of the vault and its lever in
    // the generator room.
    for y in g..=g + 1 {
        c.set(17, y, 14, k::IRON_BARS);
        c.mark(MarkKind::Gate { gate: 0 }, 17, y, 14);
    }
    c.set(17, g, 22, k::LEVER);
    c.mark(MarkKind::Lever { gate: 0 }, 17, g, 22);
    for y in yb..=yb + 2 {
        c.set(22, y, 15, k::IRON_BARS);
        c.mark(MarkKind::Gate { gate: 1 }, 22, y, 15);
    }
    c.set(7, yb, 7, k::LEVER);
    c.mark(MarkKind::Lever { gate: 1 }, 7, yb, 7);
    c.set(17, g + 3, 17, k::REDSTONE_LAMP);
    // The hall: pillars, lights in the ceiling, a terminal.
    for x in [10, 18, 26] {
        for z in [24, 30] {
            c.fill([x, yb, z], [x, yb + 3, z], k::POLISHED_DEEPSLATE);
        }
        c.set(x, yb + 4, 27, k::SEA_LANTERN);
    }
    c.set(7, yb, 27, k::TABLET);
    c.mark(MarkKind::Tablet, 7, yb, 27);
    stores(&mut c, 13, yb, 32, rng);
    stores(&mut c, 22, yb, 32, rng);
    // The generator room.
    c.fill([8, yb, 9], [9, yb + 1, 12], k::COPPER_BLOCK);
    c.fill([12, yb, 9], [13, yb + 1, 12], k::EXPOSED_COPPER);
    c.set(8, yb + 2, 10, k::REDSTONE_BLOCK);
    c.set(12, yb + 2, 11, k::REDSTONE_LAMP);
    c.set(10, yb + 4, 10, k::SEA_LANTERN);
    // The vault.
    c.set(22, yb + 4, 10, k::SEA_LANTERN);
    c.fill([19, yb, 6], [19, yb + 2, 6], k::IRON_BLOCK);
    c.fill([25, yb, 6], [25, yb + 2, 6], k::IRON_BLOCK);
    c.chest(22, yb, 6, cx.tier.clamp(3, 5));
    c.chest(20, yb, 9, rank(cx.tier, 1));
    c.mark(MarkKind::Boss, 18, yb, 27);
    c.mark(MarkKind::Elite, 22, yb, 10);
    c.mark(MarkKind::Elite, 10, yb, 13);
    for (x, z) in [(12, 27), (24, 27), (28, 30)] {
        c.mark(MarkKind::Guard, x, yb, z);
    }
    c.mark(MarkKind::Trap, 29, yb, 23);
    c.mark(MarkKind::Entrance, 17, g, 12);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wilds_plan::Plan;

    #[test]
    fn every_chest_lever_and_tablet_of_every_place_can_be_walked_to() {
        let mut built = 0;
        for seed in [1i64, 2, 3, 4, 5, 6] {
            let plan = Plan::new(seed);
            for site in &plan.sites {
                let b = plan.built(site.id);
                let lost = b.canvas.unreachable_marks();
                assert!(lost.is_empty(), "seed {seed}: {:?} at {},{} (biome {}): {lost:?}", site.kind, site.x, site.z, site.biome);
                let stuck = b.canvas.no_way_back();
                assert!(stuck.is_empty(), "seed {seed}: no way back from {:?} at {},{} (biome {}): {stuck:?}", site.kind, site.x, site.z, site.biome);
                let chests = b.canvas.marks.iter().filter(|m| matches!(m.kind, MarkKind::Chest { .. })).count();
                assert!(chests >= 1 || site.kind == SiteKind::Relay, "seed {seed}: {:?} has no chest", site.kind);
                for m in &b.canvas.marks {
                    if let MarkKind::Chest { rank } = m.kind {
                        assert_eq!(k::chest_rank(b.canvas.get(m.x, m.y, m.z)), Some(rank), "{:?}: a chest mark without its chest", site.kind);
                    }
                }
                built += 1;
            }
        }
        assert!(built > 400);
    }

    #[test]
    fn every_map_has_a_forge_city_with_chests_that_need_no_key() {
        // `sq_old_works` is done by opening one, from tier 3 on.
        for seed in [1i64, 2, 3, 4, 5, 6] {
            let plan = Plan::new(seed);
            let city = plan.sites.iter().find(|s| s.kind.is_forge_city()).expect("a Cité-Forge");
            assert_eq!(city.kind.name(), "la Cité-Forge");
            let keyless = plan.marks(city.id).into_iter().filter(|m| {
                matches!(m.kind, MarkKind::Chest { rank } if crate::wilds_expedition::chest_key(rank).is_none())
                    && plan.site_at(m.pos[0], m.pos[2]).is_some_and(|s| s.kind.is_forge_city())
            });
            assert!(keyless.count() >= 2, "seed {seed}");
        }
    }

    #[test]
    fn the_ore_of_a_map_lies_mostly_in_its_caves_mines_and_crevasses() {
        let plan = Plan::new(3);
        let mut ore = 0;
        for site in plan.sites.iter().filter(|s| matches!(s.kind, SiteKind::Cave | SiteKind::Mine | SiteKind::Crevasse)) {
            let c = &plan.built(site.id).canvas;
            let here: usize = crate::wilds_plan::biome_ores(site.biome).iter().map(|o| c.count(o.0)).sum();
            assert!(here >= 12, "{:?} at {},{} holds only {here} ore blocks", site.kind, site.x, site.z);
            ore += here;
        }
        assert!((700..4000).contains(&ore), "{ore} ore blocks under the ground");
    }
}
