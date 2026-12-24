//! The seven wonders of the Wild (`docs/WORLDS.md`, D-28): one per biome, each on land the
//! terrain shaped for it.
//!
//! The Struck Tree, the Stranded Cargo, the Broken Bridge, the Forge City, the Great Pit, the
//! Crater Forge and the Comet's Heart. Each is built in a [`Canvas`] like any other place, and
//! the same walk checks that its chests, levers and tablets can be reached.

use std::f32::consts::{PI, TAU};

use crate::wilds_kit::{self as k, AIR, Canvas, KEEP, MarkKind, Rng};
use crate::wilds_plan::{SiteKind, pick_ore};
use crate::wilds_sites::{Ctx, dome, gallery, rank};
use crate::wilds_terrain as t;

pub fn build(cx: &mut Ctx) -> Canvas {
    match cx.site.kind {
        SiteKind::Wonder { biome: t::GROVE, .. } => tree(cx),
        SiteKind::Wonder { biome: t::SALT, .. } => ship(cx),
        SiteKind::Wonder { biome: t::PEAKS, .. } => bridge(cx),
        SiteKind::Wonder { biome: t::MARSH, .. } => city(cx),
        SiteKind::Wonder { biome: t::OCHRE, part: 0 } => pit(cx),
        SiteKind::Wonder { biome: t::OCHRE, .. } => pit_station(cx),
        SiteKind::Wonder { biome: t::ASH, .. } => forge(cx),
        _ => comet(cx),
    }
}

/// The cells of a ring around a centre, in order, each next to the one before.
fn ring(cx: i32, cz: i32, r: f32) -> Vec<[i32; 2]> {
    let mut out: Vec<[i32; 2]> = Vec::new();
    let n = (r * 16.0) as i32 + 16;
    for i in 0..=n {
        let a = i as f32 / n as f32 * TAU;
        let p = [cx + (r * a.cos()).round() as i32, cz + (r * a.sin()).round() as i32];
        if let Some(&last) = out.last() {
            if last == p {
                continue;
            }
            if last[0] != p[0] && last[1] != p[1] {
                out.push([p[0], last[1]]);
            }
        }
        out.push(p);
    }
    out.pop();
    out
}

/// Stairs that wind up a ring: one step up every `run` cells, from the feet height `y0` to
/// `y1`. Returns the feet position of the last step.
fn winding_stairs(c: &mut Canvas, cells: &[[i32; 2]], start: usize, y0: i32, y1: i32, run: i32, step: u8) -> [i32; 3] {
    let (mut y, mut i, mut n) = (y0, start, 0);
    loop {
        let [x, z] = cells[i % cells.len()];
        c.set(x, y - 1, z, step);
        c.fill([x, y, z], [x, y + 2, z], AIR);
        if y >= y1 {
            return [x, y, z];
        }
        n += 1;
        i += 1;
        if n % run == 0 {
            y += 1;
        }
    }
}

/// Sets a tablet and marks it.
fn tablet(c: &mut Canvas, x: i32, y: i32, z: i32) {
    c.set(x, y, z, k::TABLET);
    c.mark(MarkKind::Tablet, x, y, z);
}

/// A gate of `block` over a box, and its marks.
fn gate(c: &mut Canvas, a: [i32; 3], b: [i32; 3], id: u8, block: u8) {
    for x in a[0]..=b[0] {
        for y in a[1]..=b[1] {
            for z in a[2]..=b[2] {
                c.set(x, y, z, block);
                c.mark(MarkKind::Gate { gate: id }, x, y, z);
            }
        }
    }
}

fn lever(c: &mut Canvas, x: i32, y: i32, z: i32, id: u8) {
    c.set(x, y, z, k::LEVER);
    c.mark(MarkKind::Lever { gate: id }, x, y, z);
}

// ------------------------------------------------------------------------------ struck tree

/// The Struck Tree: a hollow giant split by lightning. Stairs wind up inside it to the burnt
/// crown, a nest hangs from its last living bough, and something sleeps among its roots.
fn tree(cx: &mut Ctx) -> Canvas {
    let (g, m) = (14, 30);
    let mut c = Canvas::new(61, g + 74, 61, g);
    let tier = cx.tier;
    let rng = &mut cx.rng;
    let (bark, heart, charred, leaf) = (k::DARK_OAK_LOG, k::STRIPPED_DARK_OAK, k::COAL_BLOCK, k::DARK_OAK_LEAVES);
    // The lightning came down the east side; the west side still lives.
    for _ in 0..320 {
        let (a, d) = (rng.unit() * TAU, 5.0 + rng.unit() * 24.0);
        c.set(m + (d * a.cos()) as i32, g - 1, m + (d * a.sin()) as i32, rng.pick(&[k::PODZOL, k::COARSE_DIRT, k::ROOTED_DIRT, k::MOSS]));
    }
    // The crown: leaves first, then the boughs that carry them.
    let boughs: Vec<([i32; 3], [i32; 3])> = (0..6)
        .map(|i| {
            let a = PI + (i as f32 - 2.5) * 0.52 + (rng.unit() - 0.5) * 0.2;
            let (y, len) = (40 + rng.range(0, 14), rng.range(14, 20) as f32);
            ([m + (6.0 * a.cos()) as i32, g + y, m + (6.0 * a.sin()) as i32], [m + (len * a.cos()) as i32, g + y + 8, m + (len * a.sin()) as i32])
        })
        .collect();
    for (_, end) in &boughs {
        c.blob(*end, [7.0, 4.5, 7.0], leaf);
        c.blob([end[0] + rng.range(-3, 3), end[1] + 3, end[2] + rng.range(-3, 3)], [4.5, 3.0, 4.5], k::AZALEA_LEAVES);
    }
    for (from, end) in &boughs {
        c.stroke(*from, *end, 1.5, bark);
    }
    // The nest on the lowest western bough.
    c.stroke([m - 6, g + 47, m], [m - 16, g + 48, m], 1.6, bark);
    // Dead boughs on the burnt side.
    for i in 0..3 {
        let a = (i as f32 - 1.0) * 0.7;
        let y = g + 30 + i * 4;
        c.stroke([m + (6.0 * a.cos()) as i32, y, m + (6.0 * a.sin()) as i32], [m + (15.0 * a.cos()) as i32, y + 5, m + (15.0 * a.sin()) as i32], 1.2, charred);
    }
    // Roots that grip the clearing.
    for i in 0..7 {
        let a = i as f32 * TAU / 7.0 + 0.45;
        let far = rng.range(19, 25) as f32;
        c.stroke([m + (9.0 * a.cos()) as i32, g + 5, m + (9.0 * a.sin()) as i32], [m + (far * a.cos()) as i32, g - 1, m + (far * a.sin()) as i32], 1.6, bark);
    }
    // The trunk: wide at the foot, hollow, torn open at the top.
    let radius = |y: i32| 8.0 + 4.0 * (1.0 - (y as f32 / 16.0).min(1.0)).powi(2);
    for y in 0..=66 {
        let r = radius(y);
        for dx in -13i32..=13 {
            for dz in -13i32..=13 {
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d > r + 0.5 {
                    continue;
                }
                let a = (dz as f32).atan2(dx as f32);
                let top = 52.0 + 12.0 * (a - PI).cos() + 2.5 * (a * 5.0).sin();
                if y as f32 > top {
                    continue;
                }
                let scar = a.abs() < 0.3 && d > r - 2.2;
                let block = if d <= r - 2.2 {
                    AIR
                } else if y as f32 > top - 4.0 || scar {
                    if rng.chance(0.06) { k::MAGMA } else { charred }
                } else if rng.chance(0.12) {
                    heart
                } else {
                    bark
                };
                c.set(m + dx, g + y, m + dz, block);
            }
        }
    }
    // The way in, on the north side, kept clear of the roots.
    c.fill([m - 1, g, 0], [m + 1, g + 3, m - 6], AIR);
    c.fill([m - 1, g + 4, m - 13], [m + 1, g + 4, m - 6], AIR);
    c.disc(m, g - 1, m, 9.6, k::ROOTED_DIRT);

    // Inside: two floors and the stairs that join them.
    c.disc(m, g + 19, m, 5.7, k::DARK_OAK_PLANKS);
    c.disc(m, g + 37, m, 5.7, k::DARK_OAK_PLANKS);
    let cells = ring(m, m, 5.0);
    winding_stairs(&mut c, &cells, cells.len() / 4, g, g + 38, 2, k::DARK_OAK_PLANKS);
    for (x, y, z) in [(m + 4, g + 22, m - 4), (m - 4, g + 22, m + 4), (m + 4, g + 40, m + 4), (m + 6, g + 4, m + 6), (m - 6, g + 4, m + 6)] {
        c.set(x, y, z, k::SHROOMLIGHT);
    }
    // Knot holes for light.
    for (dx, dz) in [(-8, 0), (0, 8), (0, -8)] {
        c.fill([m + dx.min(dx * 3 / 4), g + 24, m + dz.min(dz * 3 / 4)], [m + dx.max(dx * 3 / 4), g + 25, m + dz.max(dz * 3 / 4)], AIR);
    }
    c.chest(m - 3, g + 20, m - 3, rank(tier, 0));
    tablet(&mut c, m + 3, g + 20, m - 2);
    c.mark(MarkKind::Guard, m, g + 20, m);
    c.mark(MarkKind::Guard, m - 2, g + 20, m + 2);
    // The top floor, open to the sky where the trunk burnt away.
    c.chest(m + 2, g + 38, m - 3, rank(tier, 1));
    c.mark(MarkKind::Elite, m, g + 38, m);
    c.fill([m + 6, g + 39, m - 1], [m + 7, g + 40, m + 1], k::MAGMA);
    c.set(m + 6, g + 41, m, k::SHROOMLIGHT);
    // A ladder up the living wall to the nest.
    c.fill([m - 5, g + 38, m], [m - 5, g + 49, m], k::LADDER_E);
    c.fill([m - 9, g + 50, m], [m - 6, g + 52, m], AIR);
    c.disc(m - 12, g + 49, m, 3.6, k::HAY);
    for step in 0..24 {
        let a = step as f32 / 24.0 * TAU;
        let (x, z) = (m - 12 + (3.6 * a.cos()).round() as i32, m + (3.6 * a.sin()).round() as i32);
        if x < m - 9 {
            c.set(x, g + 50, z, k::HAY);
        }
    }
    c.chest(m - 13, g + 50, m, rank(tier, 0));
    c.set(m - 12, g + 50, m + 2, k::BONE);
    c.set(m - 11, g + 50, m - 2, k::WHITE_WOOL);

    // Under the tree: a cellar among the roots, down a ladder.
    dome(&mut c, [m, g - 10, m], [8.0, 6.0, 8.0], rng);
    c.fill([m, g - 10, m - 1], [m, g - 1, m - 1], bark);
    c.fill([m, g - 10, m - 2], [m, g - 1, m - 2], k::LADDER_N);
    for (dx, dz) in [(5, 4), (-5, 4), (4, -5), (-4, -5), (0, 6)] {
        c.fill([m + dx, g - 7, m + dz], [m + dx, g - 5, m + dz], k::MANGROVE_ROOTS);
        c.set(m + dx, g - 4, m + dz, k::SHROOMLIGHT);
    }
    for i in 0..8 {
        let ore = if i < 2 { k::DUSK_MOSS_STONE } else { pick_ore(t::GROVE, rng) };
        c.veins([m - 10, g - 11, m - 10], [m + 10, g - 5, m + 10], ore, 1, 5, &[], rng);
    }
    c.chest(m, g - 10, m + 6, rank(tier, 2));
    c.mark(MarkKind::Boss, m + 3, g - 10, m + 2);
    c.mark(MarkKind::Guard, m - 4, g - 10, m);

    // Around the foot.
    c.stroke([m - 12, g + 1, m + 15], [m - 25, g + 1, m + 24], 1.8, charred);
    tablet(&mut c, m + 3, g, m - 16);
    c.mark(MarkKind::Guard, m - 9, g, m - 18);
    c.mark(MarkKind::Guard, m + 9, g, m - 18);
    c.mark(MarkKind::Guard, m + 4, g, m + 3);
    c.mark(MarkKind::Entrance, m, g, 1);
    c
}

// -------------------------------------------------------------------------- stranded cargo

/// A shipping container: six long, three wide, three high.
fn container(c: &mut Canvas, x: i32, y: i32, z: i32, along_x: bool, colour: u8) {
    let (lx, lz) = if along_x { (5, 2) } else { (2, 5) };
    c.fill([x, y, z], [x + lx, y + 2, z + lz], colour);
}

/// The Stranded Cargo: a ship broken in two on the salt. Its holds are open at the break,
/// its bridge still stands, and the door of its engine room answers to a lever up there.
fn ship(cx: &mut Ctx) -> Canvas {
    let g = 4;
    let mut c = Canvas::new(125, g + 40, 55, g);
    let tier = cx.tier;
    let rng = &mut cx.rng;
    // The stern half slid a little aside when the hull broke.
    let zc = |x: i32| if x < 61 { 29 } else { 26 };
    let beam = |x: i32| -> f32 {
        if x > 96 {
            10.0 * ((118 - x) as f32 / 22.0).max(0.0).sqrt()
        } else if x < 12 {
            10.0 * (0.72 + 0.28 * (x - 6) as f32 / 6.0)
        } else {
            10.0
        }
    };
    let (keel, deck) = (g - 3, g + 8);
    let colours = [k::RED_CONCRETE, k::ORANGE_CONCRETE, k::YELLOW_CONCRETE, k::GREEN_CONCRETE, k::BLUE_CONCRETE, k::CYAN_CONCRETE, k::WHITE_CONCRETE];
    for x in 6..=118 {
        if (58..=63).contains(&x) {
            continue;
        }
        let torn = x == 57 || x == 64;
        for y in keel..=deck {
            let w = beam(x) * (0.55 + 0.45 * ((y - keel) as f32 / 5.0).min(1.0));
            let wi = w.round() as i32;
            for dz in -wi..=wi {
                let shell = dz.abs() as f32 > w - 1.3 || y == keel || x == 6;
                let block = if y == deck {
                    k::LIGHT_GRAY_CONCRETE
                } else if shell {
                    if y < g + 2 { k::RED_TERRACOTTA } else { k::BLACK_CONCRETE }
                } else if y < g {
                    k::GRAY_CONCRETE
                } else {
                    AIR
                };
                if torn && y >= g && rng.chance(0.35) {
                    continue;
                }
                c.set(x, y, zc(x) + dz, block);
            }
        }
        // The rail along the deck.
        if !(54..=67).contains(&x) && x < 116 {
            let w = beam(x).round() as i32;
            c.set(x, deck + 1, zc(x) - w, k::IRON_BARS);
            c.set(x, deck + 1, zc(x) + w, k::IRON_BARS);
        }
    }
    // Bulkheads: the engine room behind its gate, the bow hold behind an open door.
    for (x, open) in [(40, false), (82, true)] {
        for dz in -9..=9 {
            c.fill([x, g, zc(x) + dz], [x, deck - 1, zc(x) + dz], k::BLACK_CONCRETE);
        }
        if open {
            c.fill([x, g, zc(x)], [x, g + 2, zc(x) + 1], AIR);
        } else {
            gate(&mut c, [x, g, zc(x)], [x, g + 2, zc(x) + 1], 0, k::IRON_BARS);
        }
    }
    c.sprinkle([6, keel, 0], [118, deck, 54], k::BLACK_CONCRETE, k::BROWN_TERRACOTTA, 0.13, rng);
    c.sprinkle([6, keel, 0], [118, deck, 54], k::RED_TERRACOTTA, k::ORANGE_TERRACOTTA, 0.16, rng);

    // The castle at the stern: mess, cabins, bridge; a ladder runs through its three floors.
    let (x0, x1, z0, z1) = (14, 34, 22, 36);
    for fy in [g + 9, g + 14, g + 19] {
        c.room([x0, fy - 1, z0], [x1, fy + 4, z1], k::WHITE_CONCRETE);
        for z in (z0 + 2..z1 - 1).step_by(2) {
            c.fill([x1, fy + 1, z], [x1, fy + 2, z], k::GLASS);
            c.fill([x0, fy + 1, z], [x0, fy + 1, z], k::GLASS);
        }
        for x in (x0 + 2..x1 - 1).step_by(3) {
            c.set(x, fy + 1, z0, k::GLASS);
            c.set(x, fy + 1, z1, k::GLASS);
        }
        c.set(24, fy + 4, 29, k::SEA_LANTERN);
    }
    c.fill([x1, g + 9, 29], [x1, g + 10, 29], AIR);
    c.fill([x0 + 1, g + 9, z0 + 2], [x0 + 1, g + 18, z0 + 2], k::LADDER_E);
    c.fill([x1, g + 20, z0 + 2], [x1, g + 21, z1 - 2], k::GLASS);
    c.cylinder(20, g + 24, g + 30, 29, 3.2, k::RED_CONCRETE);
    c.cylinder(20, g + 31, g + 32, 29, 3.2, k::BLACK_CONCRETE);
    c.fill([29, g + 24, 29], [29, g + 33, 29], k::IRON_BARS);
    c.set(29, g + 34, 29, k::SEA_LANTERN);
    // Mess and cabins.
    c.fill([20, g + 9, 25], [24, g + 9, 26], k::SPRUCE_PLANKS);
    c.set(17, g + 9, 34, k::CRAFTING_TABLE);
    c.mark(MarkKind::Guard, 26, g + 9, 30);
    for z in [24, 28, 32] {
        c.fill([30, g + 14, z], [31, g + 14, z], k::RED_WOOL);
        c.set(32, g + 14, z, k::WHITE_WOOL);
    }
    c.mark(MarkKind::Guard, 22, g + 14, 29);
    // The bridge.
    c.set(x1 - 1, g + 19, 29, k::CARTOGRAPHY_TABLE);
    lever(&mut c, x1 - 1, g + 19, 32, 0);
    tablet(&mut c, x1 - 1, g + 19, 26);
    c.chest(x0 + 4, g + 19, z1 - 1, rank(tier, 1));
    c.mark(MarkKind::Elite, 25, g + 19, 29);

    // The engine room.
    c.fill([17, g, 24], [31, g + 2, 26], k::EXPOSED_COPPER);
    c.fill([17, g, 32], [31, g + 2, 34], k::WEATHERED_COPPER);
    c.fill([19, g + 3, 25], [29, g + 3, 25], k::IRON_BLOCK);
    c.fill([19, g + 3, 33], [29, g + 3, 33], k::IRON_BLOCK);
    c.fill([8, g + 1, 29], [16, g + 1, 29], k::IRON_BLOCK);
    for x in [14, 24, 34] {
        c.set(x, deck - 1, 29, k::REDSTONE_LAMP);
    }
    c.chest(9, g, 30, rank(tier, 2));
    c.mark(MarkKind::Boss, 35, g, 29);
    c.mark(MarkKind::Guard, 22, g, 29);
    // The propeller, out of the salt.
    c.fill([4, g - 1, 29], [5, g + 3, 29], k::CUT_COPPER);
    c.fill([5, g + 1, 27], [5, g + 1, 31], k::CUT_COPPER);

    // The holds, each with a ladder to a hatch in the deck.
    c.fill([41, g, 26], [41, deck, 26], k::LADDER_E);
    c.fill([83, g, 23], [83, deck, 23], k::LADDER_E);
    for (x, z) in [(46, 23), (52, 33), (70, 21), (76, 30), (90, 22), (98, 29), (104, 25)] {
        c.set(x, g, z, rng.pick(&[k::COMPOSTER, k::HAY, k::SPRUCE_PLANKS, k::OAK_PLANKS]));
        c.set(x + 1, g, z, rng.pick(&[k::COMPOSTER, k::SPRUCE_PLANKS, k::IRON_BLOCK]));
        if rng.chance(0.6) {
            c.set(x, g + 1, z, k::SPRUCE_PLANKS);
        }
    }
    for x in [48, 72, 92, 106] {
        c.set(x, deck - 1, zc(x), k::REDSTONE_LAMP);
    }
    container(&mut c, 67, g, 28, true, k::BLUE_CONCRETE);
    container(&mut c, 74, g, 20, true, k::GREEN_CONCRETE);
    c.chest(108, g, 26, rank(tier, 0));
    for (x, z) in [(50, 29), (72, 26), (88, 27), (100, 26)] {
        c.mark(MarkKind::Guard, x, g, z);
    }

    // The cargo on deck, in lanes each side of a gangway.
    for (first, count) in [(43, 2), (66, 4)] {
        for i in 0..count {
            let x = first + i * 7;
            for lane in [-8, -4, 2, 6] {
                let z = zc(x) + lane;
                if (x..=x + 5).contains(&83) && (z..=z + 2).contains(&23) {
                    continue;
                }
                for level in 0..rng.range(0, 3) {
                    container(&mut c, x, deck + 1 + level * 3, z, true, rng.pick(&colours));
                }
            }
        }
    }
    c.fill([100, deck + 1, 25], [102, deck + 2, 27], k::IRON_BLOCK);
    c.fill([112, g, 31], [112, deck, 31], k::IRON_BARS);
    c.fill([111, g, 32], [113, g, 32], k::IRON_BLOCK);
    for (x, z) in [(45, 29), (75, 26), (97, 26)] {
        c.mark(MarkKind::Guard, x, deck + 1, z);
    }

    // What the ship spilled on the salt when it broke.
    container(&mut c, 44, g, 9, true, k::RED_CONCRETE);
    container(&mut c, 56, g, 4, false, k::YELLOW_CONCRETE);
    container(&mut c, 68, g, 8, true, k::CYAN_CONCRETE);
    container(&mut c, 70, g + 3, 9, true, k::ORANGE_CONCRETE);
    container(&mut c, 80, g, 3, false, k::WHITE_CONCRETE);
    c.fill([45, g, 10], [49, g + 1, 10], AIR);
    c.chest(45, g, 10, rank(tier, 0));
    // One burst open on its load of ore.
    container(&mut c, 90, g, 10, true, k::GREEN_CONCRETE);
    c.fill([93, g, 10], [95, g + 2, 12], KEEP);
    for _ in 0..9 {
        let (x, z) = (rng.range(92, 98), rng.range(8, 14));
        if c.get(x, g, z) == KEEP {
            c.set(x, g, z, pick_ore(t::SALT, rng));
        }
    }
    // A lifeboat that never left.
    c.fill([30, g, 46], [37, g, 48], k::ORANGE_CONCRETE);
    c.fill([31, g + 1, 46], [36, g + 1, 46], k::ORANGE_CONCRETE);
    c.fill([31, g + 1, 48], [36, g + 1, 48], k::ORANGE_CONCRETE);
    tablet(&mut c, 62, g, 14);
    c.mark(MarkKind::Guard, 60, g, 20);
    c.mark(MarkKind::Entrance, 62, g, 1);
    c
}

// --------------------------------------------------------------------------- broken bridge

/// The Broken Bridge: two towers over a canyon, and between them a single girder where the
/// roadway fell. Ladders run inside the towers from the river to their tops.
fn bridge(cx: &mut Ctx) -> Canvas {
    let g = 62;
    let mut c = Canvas::new(151, g + 34, 33, g);
    cx.lay_ground(&mut c);
    let tier = cx.tier;
    let rng = &mut cx.rng;
    let (stone, tile, trim) = (k::DEEPSLATE_BRICKS, k::DEEPSLATE_TILES, k::POLISHED_DEEPSLATE);
    let mid: i32 = 75;
    // The towers: two legs each, joined over the road and at the top.
    for px in [63, 87] {
        for (z0, z1) in [(7, 12), (20, 25)] {
            c.fill([px - 3, 1, z0], [px + 3, g + 24, z1], stone);
        }
        c.fill([px - 3, g + 7, 13], [px + 3, g + 9, 19], stone);
        c.fill([px - 3, g + 6, 13], [px + 3, g + 6, 13], trim);
        c.fill([px - 3, g + 6, 19], [px + 3, g + 6, 19], trim);
        c.fill([px - 3, g + 22, 13], [px + 3, g + 24, 19], stone);
        for x in px - 3..=px + 3 {
            for z in 7..=25 {
                let edge = x == px - 3 || x == px + 3 || z == 7 || z == 25;
                if edge && (x + z) % 2 == 0 {
                    c.set(x, g + 25, z, trim);
                }
            }
        }
        c.set(px, g + 5, 16, k::SOUL_LANTERN);
    }
    c.sprinkle([55, 1, 0], [95, g + 25, 32], stone, k::COBBLED_DEEPSLATE, 0.14, rng);
    c.sprinkle([55, 1, 0], [95, g + 25, 32], stone, k::TUFF_BRICKS, 0.08, rng);
    // The road, and the one girder left across the gap.
    for x in 30i32..=120 {
        let gap = (x - mid).abs() <= 9;
        let frayed = (x - mid).abs() <= 12;
        for z in 13..=19 {
            if gap && z != 13 {
                continue;
            }
            if frayed && !gap && z >= 16 && rng.chance(0.5) {
                continue;
            }
            c.set(x, g - 1, z, if z == 13 || z == 19 { trim } else if (x * 3 + z) % 7 == 0 { k::COBBLED_DEEPSLATE } else { tile });
            if !gap {
                c.set(x, g - 2, z, stone);
            }
        }
        if !frayed && x % 4 == 0 && !(60..=66).contains(&x) && !(84..=90).contains(&x) {
            c.set(x, g, 13, k::COBBLE_WALL);
            c.set(x, g, 19, k::COBBLE_WALL);
        }
    }
    // Cables: whole towards the banks, snapped over the gap.
    for z in [12, 20] {
        c.stroke([60, g + 24, z], [34, g + 2, z], 0.5, k::IRON_BARS);
        c.stroke([90, g + 24, z], [116, g + 2, z], 0.5, k::IRON_BARS);
        c.fill([67, g + 8, z], [67, g + 21, z], k::IRON_BARS);
        c.fill([83, g + 12, z], [83, g + 21, z], k::IRON_BARS);
    }
    // West tower, north leg: a ladder from the river to the top, a door on the road.
    c.fill([61, 4, 8], [65, g + 23, 11], AIR);
    c.fill([61, g - 1, 8], [65, g - 1, 11], stone);
    c.fill([61, 4, 9], [61, g + 24, 9], k::LADDER_E);
    c.fill([66, 4, 9], [66, 6, 10], AIR);
    c.fill([64, g, 12], [64, g + 2, 12], AIR);
    lever(&mut c, 64, g + 25, 10, 0);
    tablet(&mut c, 65, g + 25, 22);
    // East tower, south leg: the same, and the best view of the canyon.
    c.fill([85, 4, 21], [89, g + 23, 24], AIR);
    c.fill([85, g - 1, 21], [89, g - 1, 24], stone);
    c.fill([89, 4, 22], [89, g + 24, 22], k::LADDER_W);
    c.fill([84, 4, 22], [84, 6, 23], AIR);
    c.fill([86, g, 20], [86, g + 2, 20], AIR);
    c.chest(86, g + 25, 10, rank(tier, 1));
    c.mark(MarkKind::Elite, 87, g + 25, 15);
    // East tower, north leg: the toll vault, behind its gate.
    c.fill([85, 4, 8], [89, 7, 11], AIR);
    gate(&mut c, [84, 4, 9], [84, 6, 10], 0, k::IRON_BARS);
    c.set(89, 4, 8, k::GOLD_BLOCK);
    c.set(89, 5, 8, k::GOLD_BLOCK);
    c.set(85, 7, 11, k::SOUL_LANTERN);
    c.chest(88, 4, 10, rank(tier, 2));
    // What fell lies in the river, and makes a ford.
    c.fill([72, 1, 15], [78, 3, 17], stone);
    for x in 68..=82 {
        for z in 11..=21 {
            if z == 16 || rng.chance(0.7) {
                c.set(x, 4, z, if rng.chance(0.3) { k::COBBLED_DEEPSLATE } else { tile });
            }
        }
    }
    c.mark(MarkKind::Boss, 67, 4, 16);
    c.mark(MarkKind::Guard, 83, 4, 16);
    // A guard post at the west end.
    c.fill([34, g, 14], [34, g + 1, 14], k::COBBLE_WALL);
    c.set(34, g + 2, 14, k::SOUL_LANTERN);
    c.chest(36, g, 14, rank(tier, 0));
    for x in [40, 52, 98, 110] {
        c.mark(MarkKind::Guard, x, g, 16);
    }
    c.mark(MarkKind::Entrance, 30, g, 16);
    c.mark(MarkKind::Entrance, 120, g, 16);
    c
}

// ------------------------------------------------------------------------------ forge city

/// A ruined house of the city: walls, sometimes a roof, what its people left.
fn house(c: &mut Canvas, x0: i32, z0: i32, w: i32, d: i32, g: i32, door_south: bool, rng: &mut Rng) {
    let (x1, z1) = (x0 + w - 1, z0 + d - 1);
    let tall = rng.range(4, 5);
    c.fill([x0, g - 1, z0], [x1, g - 1, z1], rng.pick(&[k::PACKED_MUD, k::DARK_OAK_PLANKS, k::SPRUCE_PLANKS]));
    c.walls([x0, g, z0], [x1, g + tall - 1, z1], k::MUD_BRICKS);
    for (x, z) in [(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
        c.fill([x, g, z], [x, g + tall, z], k::MANGROVE_LOG);
    }
    // A roof on one house in two: a low gable of planks.
    if rng.chance(0.5) {
        let roof = rng.pick(&[k::DARK_OAK_PLANKS, k::SPRUCE_PLANKS]);
        for i in 0..=(d / 2) {
            c.fill([x0 - 1, g + tall + i, z0 - 1 + i], [x1 + 1, g + tall + i, z0 - 1 + i], roof);
            c.fill([x0 - 1, g + tall + i, z1 + 1 - i], [x1 + 1, g + tall + i, z1 + 1 - i], roof);
        }
    }
    let door = x0 + w / 2;
    let dz = if door_south { z1 } else { z0 };
    c.fill([door, g, dz], [door, g + 1, dz], AIR);
    for x in [x0 + 1, x1 - 1] {
        c.set(x, g + 1, dz, k::GLASS);
    }
    c.set(x0, g + 1, z0 + d / 2, k::GLASS);
    c.set(x1, g + 1, z0 + d / 2, k::GLASS);
    // Inside, along the wall away from the door.
    let back = if door_south { z0 + 1 } else { z1 - 1 };
    let things = [k::CRAFTING_TABLE, k::BOOKSHELF, k::HAY, k::COMPOSTER, k::SMITHING_TABLE, k::WHITE_WOOL, k::RED_WOOL];
    for x in x0 + 1..x1 {
        if rng.chance(0.45) {
            c.set(x, g, back, rng.pick(&things));
        }
    }
    c.set(door, g + tall - 1, z0 + d / 2, k::HANGING_LANTERN);
}

/// The Forge City: walls, four gates, streets of ruined houses, and at the crossing the great
/// forge with its three chimneys. A bell tower holds the lever of the vault under the forge.
fn city(cx: &mut Ctx) -> Canvas {
    let (g, m) = (10, 65);
    let mut c = Canvas::new(131, g + 52, 131, g);
    let tier = cx.tier;
    let st = cx.style;
    let rng = &mut cx.rng;
    let (wall, brick) = (k::MUD_BRICKS, k::BRICKS);
    // Streets: two avenues and a square where they cross.
    for i in 4i32..=126 {
        for w in -2..=2 {
            let paving = [k::COBBLE, k::COBBLE, k::MOSSY_COBBLE, k::GRAVEL, k::PACKED_MUD];
            c.set(m + w, g - 1, i, rng.pick(&paving));
            c.set(i, g - 1, m + w, rng.pick(&paving));
        }
    }
    for dx in -22i32..=22 {
        for dz in -19i32..=19 {
            c.set(m + dx, g - 1, m + dz, rng.pick(&[k::STONE_BRICKS, k::STONE_BRICKS, k::CRACKED_BRICKS, k::MOSSY_BRICKS, k::COBBLE]));
        }
    }
    // The city wall, with a gate on each avenue and a tower between.
    for step in 0..1200 {
        let a = step as f32 / 1200.0 * TAU;
        for r in [59.0f32, 60.0, 61.0] {
            let (x, z) = (m + (r * a.cos()).round() as i32, m + (r * a.sin()).round() as i32);
            let gate = (x - m).abs() <= 2 || (z - m).abs() <= 2;
            if gate {
                c.fill([x, g + 5, z], [x, g + 7, z], wall);
            } else {
                let top = g + 6 + i32::from(r == 61.0 && (step / 5) % 2 == 0);
                c.fill([x, g, z], [x, top, z], wall);
            }
        }
    }
    for i in 0..8 {
        let a = PI / 8.0 + i as f32 * PI / 4.0;
        let (x, z) = (m + (60.0 * a.cos()) as i32, m + (60.0 * a.sin()) as i32);
        c.cylinder(x, g, g + 11, z, 4.2, wall);
        c.set(x, g + 12, z, st.light);
    }

    // The houses, on a loose grid in the four quarters; some spots keep a place of their own.
    let mut chests = 0;
    for (qx, qz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        for (ox, oz) in [(16, 15), (31, 15), (46, 15), (16, 29), (16, 43), (31, 29)] {
            if (ox, oz) == (31, 29) {
                continue;
            }
            let (w, d) = (rng.range(7, 10), rng.range(6, 8));
            let (hx, hz) = (m + qx * ox - w / 2, m + qz * oz - d / 2);
            // The door looks at the east-west avenue.
            house(&mut c, hx, hz, w, d, g, qz < 0, rng);
            if chests < 5 && rng.chance(0.4) {
                let back = if qz < 0 { hz + 1 } else { hz + d - 2 };
                c.chest(hx + 1, g, back, rank(tier, 0));
                chests += 1;
            }
            if rng.chance(0.5) {
                c.mark(MarkKind::Guard, hx + w / 2, g, if qz < 0 { hz + d + 1 } else { hz - 2 });
            }
        }
    }
    c.ruin(&[wall, k::DARK_OAK_PLANKS, k::SPRUCE_PLANKS], &[k::PACKED_MUD, k::MOSSY_COBBLE], 0.2, 0.3, rng);

    // North-west: a garden, its dry fountain and the statue of a smith.
    let (fx, fz) = (m - 31, m - 29);
    c.disc(fx, g - 1, fz, 6.5, k::MOSS);
    c.tube_wall(fx, g, g, fz, 4.0, k::STONE_BRICKS);
    c.fill([fx, g, fz], [fx, g + 3, fz], k::POLISHED_ANDESITE);
    c.fill([fx - 1, g + 4, fz], [fx + 1, g + 4, fz], k::POLISHED_ANDESITE);
    c.fill([fx + 1, g + 5, fz], [fx + 1, g + 6, fz], k::GOLD_BLOCK);
    c.set(fx, g + 5, fz, k::POLISHED_ANDESITE);
    tablet(&mut c, fx + 6, g, fz);
    // South-west: the market, under what is left of its awnings.
    for (i, (sx, sz)) in [(-36, 25), (-28, 25), (-36, 33), (-28, 33)].into_iter().enumerate() {
        let (x, z) = (m + sx, m + sz);
        for (px, pz) in [(0, 0), (4, 0), (0, 3), (4, 3)] {
            c.fill([x + px, g, z + pz], [x + px, g + 2, z + pz], st.fence);
        }
        c.fill([x, g + 3, z], [x + 4, g + 3, z + 3], [k::RED_WOOL, k::YELLOW_WOOL, k::BLUE_WOOL, k::GREEN_WOOL][i]);
        c.fill([x + 1, g, z + 1], [x + 3, g, z + 1], k::SPRUCE_PLANKS);
    }
    c.chest(m - 31, g, m + 30, rank(tier, 0));
    c.mark(MarkKind::Guard, m - 31, g, m + 37);
    // South-east: the smelters and their slag heaps, where ore still shows.
    for i in 0..3 {
        let (x, z) = (m + 24 + i * 6, m + 24);
        c.fill([x, g, z], [x + 2, g + 3, z + 2], brick);
        c.set(x + 1, g, z + 1, k::MAGMA);
        c.fill([x + 1, g + 1, z + 1], [x + 1, g + 6, z + 1], brick);
        c.set(x + 1, g + 1, z + 3, AIR);
        c.set(x + 1, g, z + 2, k::MAGMA);
    }
    for (ox, oz, r) in [(27, 34, 3.6f32), (36, 33, 3.0), (31, 39, 2.6)] {
        c.blob([m + ox, g, m + oz], [r, r * 0.8, r], k::GRAVEL);
        c.sprinkle([m + ox - 5, g, m + oz - 5], [m + ox + 5, g + 4, m + oz + 5], k::GRAVEL, k::COAL_BLOCK, 0.2, rng);
        for _ in 0..5 {
            let ore = pick_ore(t::MARSH, rng);
            c.veins([m + ox - 4, g, m + oz - 4], [m + ox + 4, g + 3, m + oz + 4], ore, 1, 3, &[k::GRAVEL, k::COAL_BLOCK], rng);
        }
    }
    c.mark(MarkKind::Guard, m + 30, g, m + 29);

    // The great forge, on the square: brick walls, a broken roof, three chimneys.
    let (x0, x1, z0, z1) = (m - 13, m + 13, m - 10, m + 10);
    c.fill([x0, g, z0], [x1, g + 14, z1], AIR);
    c.walls([x0, g, z0], [x1, g + 11, z1], brick);
    for (x, z) in [(x0, z0), (x1, z0), (x0, z1), (x1, z1), (m - 4, z0), (m + 4, z0), (m - 4, z1), (m + 4, z1)] {
        c.fill([x, g, z], [x, g + 13, z], k::POLISHED_BLACKSTONE);
    }
    for x in x0..=x1 {
        for z in z0..=z1 {
            if rng.chance(0.62) {
                c.set(x, g + 12, z, k::DEEPSLATE_TILES);
            }
        }
    }
    for z in [z0, z1] {
        c.fill([m - 1, g, z], [m + 1, g + 4, z], AIR);
        for x in (x0 + 3..x1 - 2).step_by(4) {
            if (x - m).abs() > 3 {
                c.fill([x, g + 3, z], [x, g + 6, z], k::TINTED_GLASS);
            }
        }
    }
    c.fill([x0 + 1, g - 1, z0 + 1], [x1 - 1, g - 1, z1 - 1], k::POLISHED_BLACKSTONE);
    for (x, top, whole) in [(x0 - 5, g + 40, true), (x1 + 1, g + 34, true), (x1 + 1, g + 21, false)] {
        let z = if whole && x < m { m - 2 } else if whole { m - 8 } else { m + 4 };
        c.fill([x, g, z], [x + 4, top, z + 4], brick);
        c.fill([x + 1, g + 1, z + 1], [x + 3, top, z + 3], AIR);
        c.fill([x + 1, g, z + 1], [x + 3, g, z + 3], k::MAGMA);
        c.fill([x, top - 1, z], [x + 4, top - 1, z + 4], k::POLISHED_BLACKSTONE);
        c.fill([x + 1, top - 1, z + 1], [x + 3, top - 1, z + 3], AIR);
        if !whole {
            for _ in 0..16 {
                c.set(x + rng.range(-1, 7), g, z + rng.range(5, 9), rng.pick(&[brick, k::GRAVEL, k::COBBLE]));
            }
        }
    }
    // The crucible, the anvils, the quenching troughs, the beams of the crane.
    c.tube_wall(m, g, g + 3, m, 4.0, k::BLACKSTONE);
    c.disc(m, g, m, 3.0, k::BLACKSTONE);
    c.disc(m, g + 1, m, 3.0, k::MAGMA);
    c.set(m, g + 2, m, k::SHROOMLIGHT);
    for (x, z) in [(m - 9, m - 6), (m - 9, m + 6), (m + 7, m + 6), (m - 6, m - 7), (m + 6, m + 7)] {
        c.set(x, g, z, k::SMITHING_TABLE);
    }
    for z in [m - 8, m + 8] {
        c.fill([m - 11, g, z], [m - 8, g, z], k::STONE_BRICKS);
        c.fill([m - 10, g, z], [m - 9, g, z], k::WATER);
    }
    c.fill([x0 + 1, g + 9, m], [x1 - 1, g + 9, m], k::IRON_BARS);
    c.fill([m, g + 5, m], [m, g + 8, m], k::IRON_BARS);
    for (x, z) in [(m - 8, m), (m + 8, m - 6)] {
        c.set(x, g + 8, z, k::HANGING_LANTERN);
    }
    c.chest(m - 11, g, m - 2, rank(tier, 1));
    tablet(&mut c, m + 3, g, z1 - 1);
    c.mark(MarkKind::Elite, m - 6, g, m);
    c.mark(MarkKind::Elite, m + 6, g, m + 3);

    // Under the forge: the vault of ingots, down a stair along the east wall, behind a gate.
    c.room([m - 10, g - 8, m - 7], [m + 10, g - 2, m + 7], k::DEEPSLATE_BRICKS);
    c.corridor([m + 12, g, m - 8], [m + 12, g - 7, m + 1], 1, 3, Some(k::DEEPSLATE_TILES));
    c.corridor([m + 12, g - 7, m + 1], [m + 9, g - 7, m + 1], 1, 3, Some(k::DEEPSLATE_TILES));
    gate(&mut c, [m + 10, g - 7, m + 1], [m + 10, g - 5, m + 1], 0, k::IRON_BARS);
    for (x, z) in [(m - 8, m - 5), (m - 8, m + 5), (m + 8, m - 5), (m, m - 5), (m, m + 5)] {
        c.set(x, g - 7, z, k::SOUL_LANTERN);
    }
    c.fill([m - 9, g - 7, m - 2], [m - 8, g - 6, m + 2], k::RAW_IRON_BLOCK);
    c.fill([m - 6, g - 7, m - 6], [m - 3, g - 7, m - 6], k::COPPER_BLOCK);
    c.set(m - 9, g - 5, m, k::GOLD_BLOCK);
    c.chest(m - 7, g - 7, m, rank(tier, 2));
    c.mark(MarkKind::Boss, m - 1, g - 7, m);
    c.mark(MarkKind::Guard, m + 5, g - 7, m - 3);

    // North-east: the bell tower. Its ladder leads to the bell, the lever and the whole view.
    let (bx, bz) = (m + 27, m - 33);
    c.fill([bx, g, bz], [bx + 8, g + 27, bz + 8], AIR);
    c.walls([bx, g, bz], [bx + 8, g + 21, bz + 8], brick);
    c.fill([bx, g + 21, bz], [bx + 8, g + 21, bz + 8], k::POLISHED_BLACKSTONE);
    for (x, z) in [(bx, bz), (bx + 8, bz), (bx, bz + 8), (bx + 8, bz + 8)] {
        c.fill([x, g, z], [x, g + 26, z], k::POLISHED_BLACKSTONE);
    }
    c.fill([bx, g + 27, bz], [bx + 8, g + 27, bz + 8], k::DEEPSLATE_TILES);
    c.fill([bx + 4, g + 25, bz + 4], [bx + 4, g + 26, bz + 4], k::GOLD_BLOCK);
    c.fill([bx + 1, g, bz + 4], [bx + 1, g + 21, bz + 4], k::LADDER_E);
    c.fill([bx + 4, g, bz + 8], [bx + 4, g + 2, bz + 8], AIR);
    for y in [g + 6, g + 12, g + 17] {
        c.fill([bx + 8, y, bz + 4], [bx + 8, y + 1, bz + 4], AIR);
    }
    lever(&mut c, bx + 6, g + 22, bz + 2, 0);
    tablet(&mut c, bx + 6, g + 22, bz + 6);
    c.mark(MarkKind::Guard, bx + 4, g, bz + 11);

    // Lights and watchers along the avenues.
    for i in [14, 28, 42, 88, 102, 116] {
        crate::wilds_sites::lamp_post(&mut c, m - 4, g, i, &st);
        crate::wilds_sites::lamp_post(&mut c, i, g, m + 4, &st);
    }
    for (x, z) in [(m, 20), (m, 40), (m, 90), (m, 110), (20, m), (40, m), (90, m), (110, m), (m - 16, m - 14), (m + 16, m + 14)] {
        c.mark(MarkKind::Guard, x, g, z);
    }
    for (x, z) in [(m, 2), (m, 128), (2, m), (128, m)] {
        c.mark(MarkKind::Entrance, x, g, z);
    }
    c
}

// ------------------------------------------------------------------------------- great pit

/// The Great Pit: at the bottom of its spiral road, the excavator that dug it. A ladder climbs
/// its mast to the cabin, whose lever opens the engine house.
fn pit(cx: &mut Ctx) -> Canvas {
    let (g, m) = (3, 20);
    let mut c = Canvas::new(41, g + 32, 41, g);
    cx.lay_ground(&mut c);
    let tier = cx.tier;
    let rng = &mut cx.rng;
    let (paint, dark) = (k::YELLOW_CONCRETE, k::BLACK_CONCRETE);
    // The richest ground of the Wild: ore in the walls of the last terraces, and on the floor.
    for _ in 0..40 {
        let ore = pick_ore(t::OCHRE, rng);
        c.veins([0, g - 2, 0], [40, g + 12, 40], ore, 1, 7, &[], rng);
    }
    for _ in 0..26 {
        let (a, d) = (rng.unit() * TAU, 9.0 + rng.unit() * 4.5);
        let (x, z) = (m + (d * a.cos()) as i32, m + (d * a.sin()) as i32);
        if c.ground_at(x, z) == g {
            c.set(x, g - 1, z, pick_ore(t::OCHRE, rng));
        }
    }
    // The crawler tracks and the deck they carry.
    for z in [m - 5, m + 3] {
        c.fill([m - 8, g, z], [m + 4, g + 1, z + 2], dark);
        for x in (m - 7..=m + 3).step_by(3) {
            c.set(x, g, z, k::IRON_BLOCK);
            c.set(x, g, z + 2, k::IRON_BLOCK);
        }
    }
    c.fill([m - 9, g + 2, m - 5], [m + 5, g + 3, m + 5], paint);
    c.fill([m - 9, g + 3, m - 5], [m + 5, g + 3, m - 5], dark);
    c.fill([m - 9, g + 3, m + 5], [m + 5, g + 3, m + 5], dark);
    // Steps up to the deck, at the east end.
    for i in 0..4 {
        c.fill([m + 9 - i, g, m - 1], [m + 9 - i, g + i, m + 1], k::IRON_BLOCK);
    }
    // The engine house, behind its gate.
    c.room([m - 8, g + 3, m - 4], [m - 1, g + 8, m + 4], paint);
    gate(&mut c, [m - 1, g + 4, m], [m - 1, g + 6, m], 0, k::IRON_BARS);
    c.fill([m - 7, g + 4, m - 3], [m - 5, g + 5, m - 2], k::EXPOSED_COPPER);
    c.fill([m - 7, g + 4, m + 2], [m - 5, g + 5, m + 3], k::EXPOSED_COPPER);
    c.set(m - 4, g + 7, m, k::REDSTONE_LAMP);
    c.set(m - 8, g + 5, m, k::GLASS);
    c.chest(m - 6, g + 4, m, rank(tier, 2));
    // The mast, its ladder and the cabin.
    c.fill([m + 2, g + 4, m - 1], [m + 4, g + 17, m + 1], paint);
    c.room([m, g + 18, m - 2], [m + 5, g + 22, m + 2], paint);
    c.fill([m + 1, g + 4, m], [m + 1, g + 18, m], k::LADDER_W);
    for z in [m - 2, m + 2] {
        c.fill([m + 1, g + 20, z], [m + 4, g + 20, z], k::GLASS);
    }
    c.fill([m + 5, g + 20, m - 1], [m + 5, g + 20, m + 1], k::GLASS);
    lever(&mut c, m + 4, g + 19, m - 1, 0);
    tablet(&mut c, m + 4, g + 19, m + 1);
    // The boom and its bucket wheel, towards the east wall; the counterweight behind.
    c.stroke([m + 5, g + 15, m], [m + 14, g + 22, m], 1.0, paint);
    for step in 0..40 {
        let a = step as f32 / 40.0 * TAU;
        let (x, y) = (m + 14 + (5.0 * a.cos()).round() as i32, g + 22 + (5.0 * a.sin()).round() as i32);
        c.set(x, y, m, k::IRON_BLOCK);
        if step % 5 == 0 {
            c.set(x, y, m + 1, k::CUT_COPPER);
            c.set(x, y, m - 1, k::CUT_COPPER);
        }
    }
    c.fill([m + 12, g + 22, m], [m + 16, g + 22, m], k::IRON_BLOCK);
    c.fill([m + 14, g + 20, m], [m + 14, g + 24, m], k::IRON_BLOCK);
    c.stroke([m - 1, g + 13, m], [m - 15, g + 16, m], 1.0, paint);
    c.fill([m - 18, g + 13, m - 2], [m - 14, g + 16, m + 2], dark);
    c.stroke([m + 2, g + 23, m], [m + 13, g + 24, m], 0.5, k::IRON_BARS);
    c.stroke([m + 2, g + 23, m], [m - 15, g + 17, m], 0.5, k::IRON_BARS);
    c.fill([m + 2, g + 23, m], [m + 2, g + 25, m], k::IRON_BARS);
    c.set(m + 2, g + 26, m, k::REDSTONE_LAMP);
    // What the crew left on the floor.
    crate::wilds_sites::stores(&mut c, m - 3, g, m + 9, rng);
    c.set(m + 4, g, m - 9, k::RAW_IRON_BLOCK);
    c.chest(m - 6, g, m + 9, rank(tier, 1));
    c.mark(MarkKind::Boss, m + 2, g, m + 10);
    c.mark(MarkKind::Elite, m + 3, g + 4, m + 3);
    for (x, z) in [(m - 4, m - 10), (m + 10, m - 6), (m - 11, m + 3)] {
        c.mark(MarkKind::Guard, x, g, z);
    }
    // One comes in by the road: wherever the land at the edge is low enough to be its end.
    for i in (1..40).step_by(3) {
        for (x, z) in [(i, 0), (i, 40), (0, i), (40, i)] {
            if c.ground_at(x, z) <= g + 7 {
                c.mark(MarkKind::Entrance, x, c.ground_at(x, z), z);
            }
        }
    }
    c
}

/// The station on the rim of the pit, where its road starts: an office, a loading tower and
/// the wagons that never left.
fn pit_station(cx: &mut Ctx) -> Canvas {
    let g = 1;
    let mut c = Canvas::new(21, g + 18, 27, g);
    let tier = cx.tier;
    let st = cx.style;
    let rng = &mut cx.rng;
    c.fill([1, g - 1, 1], [19, g - 1, 25], k::GRAVEL);
    // The office.
    c.room([2, g - 1, 2], [10, g + 4, 9], k::BRICKS);
    c.fill([1, g + 4, 1], [11, g + 4, 10], st.slab);
    c.fill([6, g, 9], [6, g + 1, 9], AIR);
    c.set(4, g + 1, 9, k::GLASS);
    c.set(8, g + 1, 9, k::GLASS);
    c.set(3, g, 3, k::CARTOGRAPHY_TABLE);
    c.set(9, g, 3, k::BOOKSHELF);
    c.set(6, g + 3, 5, k::HANGING_LANTERN);
    c.chest(9, g, 7, rank(tier, 0));
    tablet(&mut c, 12, g, 11);
    // The loading tower, on four legs over the track.
    for (x, z) in [(13, 14), (18, 14), (13, 19), (18, 19)] {
        c.fill([x, g, z], [x, g + 9, z], k::IRON_BLOCK);
    }
    c.fill([13, g + 6, 14], [18, g + 10, 19], k::YELLOW_CONCRETE);
    c.fill([14, g + 7, 15], [17, g + 10, 18], AIR);
    c.fill([14, g + 7, 15], [17, g + 8, 18], k::GRAVEL);
    c.fill([15, g + 4, 16], [16, g + 5, 17], k::IRON_BARS);
    c.stroke([13, g + 10, 16], [3, g + 14, 16], 0.5, k::IRON_BARS);
    c.set(15, g + 11, 14, k::REDSTONE_LAMP);
    // The track and two wagons, one still loaded.
    c.fill([15, g, 2], [15, g, 25], k::RAIL_NS);
    c.fill([14, g, 21], [16, g + 1, 24], k::IRON_BLOCK);
    c.fill([15, g + 1, 22], [15, g + 1, 23], AIR);
    c.set(15, g + 1, 22, pick_ore(t::OCHRE, rng));
    c.set(15, g + 1, 23, pick_ore(t::OCHRE, rng));
    c.fill([14, g, 4], [16, g + 1, 7], k::IRON_BLOCK);
    c.fill([15, g + 1, 5], [15, g + 1, 6], AIR);
    crate::wilds_sites::stores(&mut c, 3, g, 13, rng);
    crate::wilds_sites::lamp_post(&mut c, 2, g, 22, &st);
    c.mark(MarkKind::Guard, 8, g, 14);
    c.mark(MarkKind::Guard, 6, g, 21);
    c.mark(MarkKind::Entrance, 10, g, 26);
    c
}

// ---------------------------------------------------------------------------- crater forge

/// The Crater Forge: a lake of lava in the heart of the volcano, the great anvil on its
/// island, a ring of pillars, and against the wall the hall of the forge master.
fn forge(cx: &mut Ctx) -> Canvas {
    let (g, m) = (5, 31);
    let mut c = Canvas::new(63, g + 36, 63, g);
    let tier = cx.tier;
    let rng = &mut cx.rng;
    let (stone, cut, gilt) = (k::BLACKSTONE_BRICKS, k::POLISHED_BLACKSTONE, k::GILDED_BLACKSTONE);
    // The paved floor of the crater.
    for dx in -31i32..=31 {
        for dz in -31i32..=31 {
            let d = ((dx * dx + dz * dz) as f32).sqrt();
            if d <= 30.5 {
                let ring = (d - 20.0).abs() < 0.6 || (d - 12.5).abs() < 0.6;
                c.set(m + dx, g - 1, m + dz, if ring { gilt } else { rng.pick(&[k::BLACKSTONE, k::BLACKSTONE, k::SMOOTH_BASALT, cut, k::BASALT]) });
            }
        }
    }
    // The lake, in a basin of its own, and the island of the anvil with its causeway.
    c.disc(m, g - 3, m, 11.0, k::BLACKSTONE);
    c.disc(m, g - 2, m, 10.0, k::LAVA);
    c.disc(m, g - 1, m, 10.0, k::LAVA);
    c.cylinder(m, g - 3, g - 1, m, 4.2, cut);
    c.fill([m + 4, g - 3, m - 1], [m + 10, g - 1, m + 1], cut);
    c.disc(m, g, m, 1.5, gilt);
    c.set(m, g + 1, m, k::SMITHING_TABLE);
    lever(&mut c, m - 3, g, m, 0);
    tablet(&mut c, m, g, m + 3);
    // The ring of pillars, a fire on each.
    for i in 0..8 {
        let a = PI / 8.0 + i as f32 * PI / 4.0;
        let (x, z) = (m + (16.5 * a.cos()).round() as i32, m + (16.5 * a.sin()).round() as i32);
        c.fill([x - 1, g, z - 1], [x + 1, g + 13, z + 1], stone);
        c.fill([x - 1, g + 14, z - 1], [x + 1, g + 14, z + 1], gilt);
        c.set(x, g + 15, z, k::MAGMA);
        c.set(x, g + 16, z, k::SHROOMLIGHT);
        c.fill([x, g + 5, z], [x, g + 6, z], cut);
        let (nx, nz) = (m + (16.5 * (a + PI / 4.0).cos()).round() as i32, m + (16.5 * (a + PI / 4.0).sin()).round() as i32);
        c.stroke([x, g + 14, z], [(x + nx) / 2, g + 11, (z + nz) / 2], 0.5, k::IRON_BARS);
        c.stroke([(x + nx) / 2, g + 11, (z + nz) / 2], [nx, g + 14, nz], 0.5, k::IRON_BARS);
    }
    c.sprinkle([0, g, 0], [62, g + 14, 62], stone, k::BLACKSTONE, 0.15, rng);
    // The hall of the forge master, against the west wall, behind a great gate.
    let (x0, x1, z0, z1) = (m - 29, m - 17, m - 9, m + 9);
    c.room([x0, g - 1, z0], [x1, g + 10, z1], stone);
    for z in (z0..=z1).step_by(6) {
        c.fill([x1, g, z], [x1, g + 11, z], k::POLISHED_DEEPSLATE);
    }
    c.fill([x0, g + 11, z0], [x1, g + 11, z1], cut);
    gate(&mut c, [x1, g, m - 1], [x1, g + 4, m + 1], 0, k::IRON_BARS);
    for z in [m - 6, m + 6] {
        c.fill([x1, g + 3, z], [x1, g + 6, z], k::TINTED_GLASS);
    }
    c.fill([x0 + 1, g, m - 2], [x0 + 2, g + 1, m + 2], k::MAGMA);
    c.fill([x0 + 1, g + 2, m - 2], [x0 + 1, g + 6, m + 2], k::BRICKS);
    c.set(x0 + 2, g + 2, m, k::GOLD_BLOCK);
    for z in [m - 7, m + 7] {
        c.set(x0 + 3, g, z, k::SMITHING_TABLE);
        c.set(x1 - 2, g + 9, z, k::HANGING_LANTERN);
    }
    c.chest(x0 + 4, g, m + 5, rank(tier, 2));
    c.mark(MarkKind::Boss, x0 + 7, g, m);
    c.mark(MarkKind::Elite, x1 + 3, g, m);
    // Two open workshops, north and south.
    for (side, bonus) in [(-1, 0), (1, 1)] {
        let z = m + side * 24;
        c.fill([m - 6, g - 1, z - 2], [m + 6, g - 1, z + 2], gilt);
        for x in [m - 6, m + 6] {
            c.fill([x, g, z - side * 2], [x, g + 5, z - side * 2], stone);
            c.set(x, g + 6, z - side * 2, k::LANTERN);
        }
        c.fill([m - 6, g + 6, z + side * 2], [m + 6, g + 6, z + side * 2], cut);
        c.fill([m - 6, g, z + side * 2], [m - 6, g + 5, z + side * 2], stone);
        c.fill([m + 6, g, z + side * 2], [m + 6, g + 5, z + side * 2], stone);
        c.set(m - 3, g, z + side, k::SMITHING_TABLE);
        c.set(m + 3, g, z + side, k::SMITHING_TABLE);
        c.fill([m - 1, g, z + side * 2], [m + 1, g, z + side * 2], k::STONE_BRICKS);
        c.set(m, g, z + side * 2, k::WATER);
        c.chest(m + 5, g, z + side, rank(tier, bonus));
        c.mark(MarkKind::Elite, m, g, z - side);
        c.mark(MarkKind::Guard, m - 4, g, z - side * 3);
    }
    // Slag left to cool: the ore of the volcano shows in it.
    for i in 0..6 {
        let a = [0.6f32, 0.95, 2.25, 3.95, 5.3, 5.65][i];
        let (x, z) = (m + (25.5 * a.cos()) as i32, m + (25.5 * a.sin()) as i32);
        let r = 2.4 + rng.unit() * 1.2;
        c.blob([x, g, z], [r, r, r], k::BASALT);
        c.sprinkle([x - 4, g, z - 4], [x + 4, g + 4, z + 4], k::BASALT, k::BLACKSTONE, 0.3, rng);
        for _ in 0..4 {
            let ore = pick_ore(t::ASH, rng);
            c.veins([x - 4, g, z - 4], [x + 4, g + 4, z + 4], ore, 1, 4, &[k::BASALT, k::BLACKSTONE], rng);
        }
    }
    for (x, z) in [(m + 22, m - 5), (m + 22, m + 5), (m + 12, m - 12), (m + 12, m + 12), (m - 12, m - 14), (m - 12, m + 14)] {
        c.mark(MarkKind::Guard, x, g, z);
    }
    c.mark(MarkKind::Entrance, m + 30, g, m);
    c
}

// --------------------------------------------------------------------------- comet's heart

/// The Comet's Heart: what fell from the sky still lies in its crater, and the rocks it tore
/// loose hang in the air around it. They make a way up to the highest of them, where the
/// field that seals the heart can be lowered.
fn comet(cx: &mut Ctx) -> Canvas {
    let (g, m) = (8, 51);
    let mut c = Canvas::new(103, g + 62, 103, g);
    cx.lay_ground(&mut c);
    let tier = cx.tier;
    let st = cx.style;
    let rng = &mut cx.rng;
    let f = c.ground_at(m, m);
    let skin = [k::OBSIDIAN, k::CRYING_OBSIDIAN, k::BLUE_ICE, k::PACKED_ICE, k::AMETHYST];
    // Sand fused to glass by the heat, around the impact.
    for _ in 0..240 {
        let (a, d) = (rng.unit() * TAU, 12.0 + rng.unit() * 22.0);
        let (x, z) = (m + (d * a.cos()) as i32, m + (d * a.sin()) as i32);
        c.set(x, c.ground_at(x, z) - 1, z, if rng.chance(0.5) { k::TINTED_GLASS } else { k::GLASS });
    }
    // The comet: a great broken stone, half sunk.
    c.blob([m, f + 6, m], [11.0, 10.0, 11.0], k::OBSIDIAN);
    c.blob([m + 5, f + 10, m - 4], [6.0, 6.0, 6.0], k::OBSIDIAN);
    c.blob([m - 6, f + 4, m + 4], [6.0, 5.0, 6.0], k::OBSIDIAN);
    c.sprinkle([m - 13, f - 5, m - 13], [m + 13, f + 18, m + 13], k::OBSIDIAN, k::CRYING_OBSIDIAN, 0.12, rng);
    c.sprinkle([m - 13, f - 5, m - 13], [m + 13, f + 18, m + 13], k::OBSIDIAN, k::BLUE_ICE, 0.08, rng);
    c.sprinkle([m - 13, f - 5, m - 13], [m + 13, f + 18, m + 13], k::OBSIDIAN, k::AMETHYST, 0.05, rng);
    // Its hollow heart, and the cleft that leads to it from the south, sealed by a field.
    dome(&mut c, [m, f, m], [6.0, 5.0, 6.0], rng);
    let mouth = [m, c.ground_at(m, m + 17), m + 17];
    gallery(&mut c, mouth, [m, f, m + 5], k::OBSIDIAN);
    for x in m - 1..=m + 1 {
        for y in f..=f + 5 {
            if c.get(x, y, m + 10) == AIR {
                gate(&mut c, [x, y, m + 10], [x, y, m + 10], 0, k::TINTED_GLASS);
            }
        }
    }
    for (x, y, z) in [(m - 7, f, m), (m + 7, f + 1, m), (m, f + 1, m - 7)] {
        c.set(x, y, z, k::COMET_HEART);
    }
    for (x, z) in [(m - 4, m - 4), (m + 4, m - 4), (m - 4, m + 3), (m + 4, m + 3)] {
        c.set(x, f, z, k::AMETHYST_CLUSTER);
    }
    c.set(m, f + 5, m, k::SEA_LANTERN);
    c.chest(m, f, m - 4, rank(tier, 2));
    c.mark(MarkKind::Boss, m, f, m);
    for i in 0..22 {
        let ore = if i < 15 { k::COMET_ORE } else { k::ISOTOPE_COMET };
        c.veins([m - 13, f - 2, m - 13], [m + 13, f + 18, m + 13], ore, 1, 5, &skin, rng);
    }

    // The trail of hanging rocks: it winds up around the comet to the highest one.
    let start = rng.unit() * TAU;
    let mut trail: Vec<[i32; 3]> = Vec::new();
    let steps = 1500;
    for i in 0..=steps {
        let p = i as f32 / steps as f32;
        let (a, r) = (start + p * TAU * 1.6, 25.0 - 9.0 * p);
        let (x, z) = (m + (r * a.cos()).round() as i32, m + (r * a.sin()).round() as i32);
        let last = trail.last().copied();
        if last.is_some_and(|l| l[0] == x && l[2] == z) {
            continue;
        }
        if let Some(l) = last
            && l[0] != x
            && l[2] != z
        {
            trail.push([x, 0, l[2]]);
        }
        trail.push([x, 0, z]);
    }
    let base = c.ground_at(trail[0][0], trail[0][2]);
    let count = trail.len();
    for (i, p) in trail.iter_mut().enumerate() {
        p[1] = base + (36 * i as i32) / count as i32;
    }
    for (i, &[x, y, z]) in trail.iter().enumerate() {
        let rock = [k::OBSIDIAN, k::END_STONE, k::OBSIDIAN, k::PACKED_ICE][(i / 9) % 4];
        for (ox, oz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            if (ox, oz) != (0, 0) && (i as i32 / 5 + ox + 2 * oz).rem_euclid(3) == 0 {
                continue;
            }
            if y > c.ground_at(x + ox, z + oz) {
                c.set(x + ox, y - 1, z + oz, rock);
                if (i / 7) % 2 == 0 {
                    c.set(x + ox, y - 2, z + oz, rock);
                }
            }
        }
        if i % 31 == 12 && y - 4 >= c.ground_at(x, z) + 3 {
            c.blob([x, y - 4, z], [3.2, 2.6, 3.2], if i % 2 == 0 { k::END_STONE } else { k::OBSIDIAN });
        }
    }
    for &[x, y, z] in &trail {
        c.fill([x, y, z], [x, y + 2, z], AIR);
    }
    // The highest rock: an island with the lever of the field.
    let [tx, ty, tz] = *trail.last().unwrap_or(&[m, f + 36, m]);
    let (ix, iz) = (tx + (tx - m).signum() * 5, tz + (tz - m).signum() * 5);
    c.blob([ix, ty - 3, iz], [7.0, 3.0, 7.0], k::END_STONE);
    c.fill([ix - 8, ty, iz - 8], [ix + 8, ty + 4, iz + 8], AIR);
    c.disc(ix, ty - 1, iz, 6.0, k::END_BRICKS);
    for (dx, dz) in [(4, 4), (-4, 4), (4, -4), (-4, -4)] {
        c.fill([ix + dx, ty, iz + dz], [ix + dx, ty + 2, iz + dz], k::AMETHYST);
        c.set(ix + dx, ty + 3, iz + dz, k::SEA_LANTERN);
    }
    lever(&mut c, ix + 3, ty, iz, 0);
    tablet(&mut c, ix - 3, ty, iz);
    c.chest(ix, ty, iz + 3, rank(tier, 1));
    c.mark(MarkKind::Elite, ix, ty, iz);
    // Rocks that hang for no one: out of reach, around and above.
    for _ in 0..46 {
        let (a, d, y) = (rng.unit() * TAU, 8.0 + rng.unit() * 38.0, f + rng.range(12, 50));
        let (x, z) = (m + (d * a.cos()) as i32, m + (d * a.sin()) as i32);
        let near = trail.iter().any(|p| (p[0] - x).abs() <= 6 && (p[2] - z).abs() <= 6 && (p[1] - y).abs() <= 7) || ((x - ix).abs() <= 11 && (z - iz).abs() <= 11 && (y - ty).abs() <= 9);
        if !near && y > c.ground_at(x, z) + 6 {
            let r = 1.0 + rng.unit() * 1.8;
            c.blob([x, y, z], [r, r * 0.8, r], rng.pick(&[k::END_STONE, k::OBSIDIAN, k::OBSIDIAN, k::PACKED_ICE, k::CRYING_OBSIDIAN]));
        }
    }
    // Crystals grown around the fall.
    for i in 0..6 {
        let a = i as f32 * TAU / 6.0 + 0.5;
        let (x, z) = (m + (31.0 * a.cos()) as i32, m + (31.0 * a.sin()) as i32);
        let y = c.ground_at(x, z);
        c.fill([x, y, z], [x, y + 2 + (i % 3), z], k::AMETHYST);
        c.set(x, y + 3 + (i % 3), z, k::SEA_LANTERN);
    }
    // The camp of those who came to study it, on a ledge of the slope.
    let (kx, kz) = (m - 22, m + 36);
    let ky = c.ground_at(kx, kz);
    for dx in -6i32..=6 {
        for dz in -5i32..=5 {
            if dx * dx + dz * dz <= 40 {
                c.fill([kx + dx, ky - 4, kz + dz], [kx + dx, ky - 1, kz + dz], k::END_BRICKS);
                c.fill([kx + dx, ky, kz + dz], [kx + dx, ky + 4, kz + dz], AIR);
            }
        }
    }
    crate::wilds_sites::tent(&mut c, kx - 5, ky, kz - 3, st.cloth);
    crate::wilds_sites::stores(&mut c, kx + 2, ky, kz + 3, rng);
    c.fill([kx + 4, ky, kz - 3], [kx + 4, ky + 7, kz - 3], k::IRON_BARS);
    c.set(kx + 4, ky + 8, kz - 3, k::REDSTONE_LAMP);
    tablet(&mut c, kx + 2, ky, kz - 3);
    c.chest(kx + 1, ky, kz + 1, rank(tier, 0));
    c.mark(MarkKind::Guard, kx - 1, ky, kz + 3);
    for (dx, dz) in [(18, 6), (-18, -8), (6, -20), (-8, 22), (24, -20), (-26, 14)] {
        let (x, z) = (m + dx, m + dz);
        c.mark(MarkKind::Guard, x, c.ground_at(x, z), z);
    }
    for (x, z) in [(m, 1), (m, 101), (1, m), (101, m)] {
        c.mark(MarkKind::Entrance, x, c.ground_at(x, z), z);
    }
    c
}
