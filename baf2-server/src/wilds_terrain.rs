//! Relief and biomes of the Wild (`docs/WORLDS.md`, D-22): a whole new map at every cycle.
//!
//! A cycle's seed draws a [`Layout`]: where the seven biomes lie, where each one's wonder
//! stands, and the ground under everything. The calm biome is always the heart of the map, the
//! three quiet ones ring it and the three dangerous ones ring those, but the rings turn, the
//! sectors change size and the relief is drawn again, so no two cycles share a map.
//!
//! Std only: the same code draws the previews and the tests, and the engine's generator only
//! copies its result.

use std::f32::consts::TAU;

use crate::wilds_kit::{self as k, mix};

/// Half the side of the Wild: it spans `-HALF..=HALF` on both axes.
pub const HALF: i32 = 768;
/// The top block of every lake and river.
pub const SEA: i32 = 62;
/// The top block of the lava of the ash plateau.
pub const LAVA_SEA: i32 = 78;
/// Where the wall that closes the map starts to rise, in blocks from the edge.
pub const RIM: i32 = 30;

/// The seven biomes, and the noise the relief is drawn with: those of the map of the biomes.
pub use horizon_baf2_proto::wilds_map::{ASH, GROVE, IMPACT, MARSH, OCHRE, PEAKS, SALT, noise};
use horizon_baf2_proto::wilds_map::{BiomeMap, hash2, round_norm};

/// The fixed measures of the seven wonders: the ground is shaped by them here, and the same
/// numbers place what `wilds_wonders` builds on it.
pub mod shape {
    /// The clearing of the struck tree.
    pub const TREE_LEVEL: i32 = 76;
    pub const TREE_FLAT: f32 = 30.0;
    /// The salt the cargo ship lies on.
    pub const SHIP_LEVEL: i32 = 64;
    pub const SHIP_FLAT: f32 = 64.0;
    /// The ground of the forge city.
    pub const CITY_LEVEL: i32 = 66;
    pub const CITY_FLAT: f32 = 68.0;
    /// The great pit: its rim, the width and the drop of its spiral road.
    pub const PIT_LEVEL: i32 = 98;
    pub const PIT_RADIUS: f32 = 70.0;
    pub const PIT_LANE: f32 = 8.0;
    pub const PIT_DROP: f32 = 6.0;
    pub const PIT_FLOOR_RADIUS: f32 = 14.0;
    /// The floor of the pit: one drop per lane, and one more for the last turn.
    pub const PIT_FLOOR: i32 = PIT_LEVEL - 48;
    /// The canyon of the broken bridge: the plateau it cuts, its dry bank, its half width.
    pub const BRIDGE_LEVEL: i32 = 120;
    pub const CANYON_FLOOR: i32 = 62;
    pub const CANYON_HALF_FLOOR: f32 = 10.0;
    pub const CANYON_WALL: f32 = 3.2;
    pub const CANYON_LENGTH: f32 = 120.0;
    /// The volcano: the plateau it rises from, its rim and the floor of its crater.
    pub const VOLCANO_BASE: i32 = 86;
    pub const VOLCANO_RADIUS: f32 = 120.0;
    pub const VOLCANO_RIM_RADIUS: f32 = 40.0;
    pub const VOLCANO_RIM: i32 = 166;
    pub const VOLCANO_FLOOR: i32 = 126;
    pub const VOLCANO_FLOOR_RADIUS: f32 = 32.0;
    /// The crater of the comet: the ground around and its depth.
    pub const CRATER_LEVEL: i32 = 74;
    pub const CRATER_RADIUS: f32 = 64.0;
    pub const CRATER_DEPTH: i32 = 26;
}

// ------------------------------------------------------------------------------------- noise

#[inline]
pub fn hash3(x: i32, y: i32, z: i32, seed: u64) -> u64 {
    mix(hash2(x, z, seed) ^ ((y as u32 as u64) << 17))
}

#[inline]
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Several layers of [`noise`], from about -1 to 1.
pub fn fbm(x: f32, z: f32, seed: u64, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 1.0, 1.0, 0.0);
    for i in 0..octaves {
        sum += amp * noise(x * freq, z * freq, seed.wrapping_add(u64::from(i) * 101));
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

/// Layers of folded noise: sharp ridges, from 0 to 1.
fn ridges(x: f32, z: f32, seed: u64, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 1.0, 1.0, 0.0);
    for i in 0..octaves {
        let n = 1.0 - noise(x * freq, z * freq, seed.wrapping_add(u64::from(i) * 131)).abs() * 1.6;
        sum += amp * n.max(0.0);
        total += amp;
        amp *= 0.5;
        freq *= 2.1;
    }
    sum / total
}

/// Brings `h` to `level` inside `inner` blocks of a centre, and leaves it alone past `outer`.
#[inline]
fn settle(h: f32, d: f32, inner: f32, outer: f32, level: f32) -> f32 {
    if d <= inner {
        level
    } else if d >= outer {
        h
    } else {
        level + (h - level) * smooth((d - inner) / (outer - inner))
    }
}

// ------------------------------------------------------------------------------------ layout

/// One of the seven wonders: the great place of its biome.
#[derive(Clone, Copy, Debug)]
pub struct Wonder {
    pub biome: u8,
    pub x: i32,
    pub z: i32,
    /// The canyon of the bridge runs along `x` (else along `z`).
    pub along_x: bool,
    /// The side the volcano is breached on, in quarter turns from east.
    pub quarter: u8,
}

/// Where everything lies in one cycle's Wild.
#[derive(Clone, Debug)]
pub struct Layout {
    pub seed: u64,
    /// Where the biomes lie.
    map: BiomeMap,
    /// The wonders, by biome.
    pub wonders: [Wonder; 7],
}

fn sector_middle(starts: &[f32; 3], index: usize) -> f32 {
    let end = if index == 2 { starts[0] + TAU } else { starts[index + 1] };
    (starts[index] + end) / 2.0
}

impl Layout {
    pub fn new(seed: i64) -> Self {
        let (map, mut rng) = BiomeMap::draw(seed);
        let (seed, centre, rings, skipped) = (map.seed, map.centre, map.rings, map.skipped);
        let (inner_start, inner_biome, outer_biome) = (map.inner_start, map.inner_biome, map.outer_biome);
        // The dangerous biomes take three corners of the map, where the outer ring is wide
        // enough for their wonders.
        let corner = |n: f32| TAU / 8.0 + n * TAU / 4.0;

        let mut wonders = [Wonder { biome: GROVE, x: 0, z: 0, along_x: false, quarter: 0 }; 7];
        wonders[GROVE as usize] = Wonder {
            biome: GROVE,
            x: centre[0] as i32 + rng.range(-25, 25),
            z: centre[1] as i32 + rng.range(-25, 25),
            along_x: false,
            quarter: 0,
        };
        for i in 0..3 {
            // A quiet wonder stands in the middle of its sector of the inner ring.
            let biome = inner_biome[i];
            let angle = sector_middle(&inner_start, i) + (rng.unit() - 0.5) * 0.3;
            let radius = ((rings[0] + rings[1]) / 2.0 + rng.range(-10, 10) as f32) / round_norm(angle.cos(), angle.sin());
            wonders[biome as usize] = Wonder {
                biome,
                x: (centre[0] + radius * angle.cos()) as i32,
                z: (centre[1] + radius * angle.sin()) as i32,
                along_x: false,
                quarter: rng.below(4) as u8,
            };
            // A dangerous one stands in its corner.
            let biome = outer_biome[i];
            let angle = corner(skipped + 1.0 + i as f32);
            let (sx, sz) = (angle.cos().signum() as i32, angle.sin().signum() as i32);
            let along_x = rng.chance(0.5);
            let (mut x, mut z) = (sx * rng.range(598, 610), sz * rng.range(598, 610));
            if biome == PEAKS {
                // The canyon is long: its wonder steps back along it to stay inside the map.
                if along_x { x = sx * rng.range(505, 525) } else { z = sz * rng.range(505, 525) }
            }
            wonders[biome as usize] = Wonder { biome, x, z, along_x, quarter: rng.below(4) as u8 };
        }
        Self { seed, map, wonders }
    }

    /// The biome of a column.
    pub fn biome(&self, x: i32, z: i32) -> u8 {
        self.map.biome(x, z)
    }

    /// The natural ground of one biome at a column, before anything is blended or built.
    fn relief(&self, biome: u8, x: f32, z: f32) -> f32 {
        let s = self.seed;
        match biome {
            GROVE => {
                let mut h = 72.0 + 13.0 * fbm(x / 190.0, z / 190.0, s ^ 0x10, 3) + 4.5 * noise(x / 37.0, z / 37.0, s ^ 0x11);
                let lake = noise(x / 120.0, z / 120.0, s ^ 0x12);
                if lake < -0.36 {
                    h -= (-0.36 - lake) * 75.0;
                }
                h
            }
            SALT => {
                let mut h = 64.3 + 0.8 * noise(x / 45.0, z / 45.0, s ^ 0x20);
                let mesa = noise(x / 140.0, z / 140.0, s ^ 0x21);
                if mesa > 0.40 {
                    h += smooth((mesa - 0.40) / 0.05) * (9.0 + 5.0 * noise(x / 60.0, z / 60.0, s ^ 0x22));
                }
                let pool = noise(x / 100.0, z / 100.0, s ^ 0x23);
                if pool < -0.46 {
                    h -= smooth((-0.46 - pool) / 0.06) * 4.0;
                }
                h
            }
            MARSH => {
                let mut h = 62.4 + 4.0 * noise(x / 55.0, z / 55.0, s ^ 0x30) + 2.0 * noise(x / 19.0, z / 19.0, s ^ 0x31);
                let hummock = noise(x / 150.0, z / 150.0, s ^ 0x32);
                if hummock > 0.30 {
                    h += smooth((hummock - 0.30) / 0.2) * 8.0;
                }
                h
            }
            OCHRE => {
                let v = 0.5 + 0.5 * fbm(x / 200.0, z / 200.0, s ^ 0x40, 3);
                let raw = 67.0 + 44.0 * smooth((v - 0.30) / 0.42) + 2.0 * noise(x / 25.0, z / 25.0, s ^ 0x41);
                // Terraces where the mask says so, plain slopes elsewhere: mesas one can go around.
                let t = raw / 6.0;
                let stepped = (t.floor() + smooth((t.fract() - 0.72) / 0.28)) * 6.0;
                let mask = smooth((noise(x / 90.0, z / 90.0, s ^ 0x42) + 0.15) / 0.3);
                raw + (stepped - raw) * mask
            }
            PEAKS => {
                let r = ridges(x / 260.0, z / 260.0, s ^ 0x50, 4);
                let mass = 0.62 + 0.38 * noise(x / 640.0, z / 640.0, s ^ 0x51);
                86.0 + 84.0 * r.powf(1.7) * mass + 5.0 * noise(x / 31.0, z / 31.0, s ^ 0x52)
            }
            ASH => {
                let mut h = 84.0 + 6.0 * noise(x / 120.0, z / 120.0, s ^ 0x60) + 2.5 * noise(x / 28.0, z / 28.0, s ^ 0x61);
                // Cracks of lava, broken where the mask is low so that one can always go around.
                let crack = noise(x / 85.0, z / 85.0, s ^ 0x62).abs();
                let open = smooth((noise(x / 160.0, z / 160.0, s ^ 0x63) + 0.05) / 0.2);
                if crack < 0.05 {
                    h -= (1.0 - crack / 0.05) * 12.0 * open;
                }
                h
            }
            _ => {
                let mut h = 74.0 + 8.0 * noise(x / 140.0, z / 140.0, s ^ 0x70) + 2.0 * noise(x / 30.0, z / 30.0, s ^ 0x71);
                // Small craters, one per cell at most.
                const CELL: f32 = 56.0;
                let (cx, cz) = ((x / CELL).floor() as i32, (z / CELL).floor() as i32);
                for (ox, oz) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1), (-1, -1), (1, -1), (-1, 1)] {
                    let hsh = hash2(cx + ox, cz + oz, s ^ 0x72);
                    if hsh % 5 < 2 {
                        continue;
                    }
                    let px = ((cx + ox) as f32 + 0.2 + 0.6 * ((hsh >> 8) % 1000) as f32 / 1000.0) * CELL;
                    let pz = ((cz + oz) as f32 + 0.2 + 0.6 * ((hsh >> 20) % 1000) as f32 / 1000.0) * CELL;
                    let radius = 7.0 + ((hsh >> 32) % 10) as f32;
                    let d = ((x - px).powi(2) + (z - pz).powi(2)).sqrt() / radius;
                    if d < 1.0 {
                        h -= radius * 0.42 * (1.0 - d * d);
                    } else if d < 1.4 {
                        h += 2.2 * (1.0 - (d - 1.0) / 0.4);
                    }
                }
                h
            }
        }
    }

    /// The ground around the wonders: each one shapes the land it stands on.
    fn wonder_ground(&self, mut h: f32, x: f32, z: f32) -> f32 {
        use shape::*;
        let at = |biome: u8| {
            let w = &self.wonders[biome as usize];
            (x - w.x as f32, z - w.z as f32)
        };
        let (dx, dz) = at(GROVE);
        h = settle(h, (dx * dx + dz * dz).sqrt(), TREE_FLAT, TREE_FLAT + 40.0, TREE_LEVEL as f32);
        let (dx, dz) = at(SALT);
        h = settle(h, (dx * dx + dz * dz).sqrt(), SHIP_FLAT, SHIP_FLAT + 30.0, SHIP_LEVEL as f32);
        let (dx, dz) = at(MARSH);
        h = settle(h, (dx * dx + dz * dz).sqrt(), CITY_FLAT, CITY_FLAT + 34.0, CITY_LEVEL as f32);

        // The great pit: one road that winds down from the rim to the floor.
        let (dx, dz) = at(OCHRE);
        let d = (dx * dx + dz * dz).sqrt();
        if d < PIT_RADIUS + 60.0 {
            h = settle(h, d, PIT_RADIUS + 14.0, PIT_RADIUS + 60.0, PIT_LEVEL as f32);
            if d < PIT_RADIUS {
                let turn = dz.atan2(dx).rem_euclid(TAU) / TAU;
                let lanes = (PIT_RADIUS - PIT_FLOOR_RADIUS) / PIT_LANE;
                let lane = ((PIT_RADIUS - d) / PIT_LANE).min(lanes);
                let road = PIT_LEVEL as f32 - PIT_DROP * ((lane + turn).floor() + 1.0 - turn);
                h = if d < PIT_FLOOR_RADIUS { PIT_FLOOR as f32 } else { road.max(PIT_FLOOR as f32) };
            }
        }

        // The canyon of the broken bridge, cut through a plateau.
        let w = &self.wonders[PEAKS as usize];
        let (dx, dz) = at(PEAKS);
        let (along, across) = if w.along_x { (dx.abs(), dz.abs()) } else { (dz.abs(), dx.abs()) };
        if along < 330.0 && across < 150.0 {
            let d = ((along - 60.0).max(0.0).powi(2) + (across - 78.0).max(0.0).powi(2)).sqrt();
            h = settle(h, d, 0.0, 46.0, BRIDGE_LEVEL as f32);
            let floor = CANYON_FLOOR as f32 + (along - CANYON_LENGTH).max(0.0) * 0.7;
            let mut cut = floor + (across - CANYON_HALF_FLOOR).max(0.0) * CANYON_WALL;
            if across < 3.0 && along < CANYON_LENGTH + 4.0 {
                cut -= 3.0;
            }
            h = h.min(cut);
        }

        // The volcano: a cone, a crater, and a breach to walk in.
        let w = &self.wonders[ASH as usize];
        let (dx, dz) = at(ASH);
        let d = (dx * dx + dz * dz).sqrt();
        if d < VOLCANO_RADIUS + 30.0 {
            h = settle(h, d, VOLCANO_RADIUS, VOLCANO_RADIUS + 30.0, VOLCANO_BASE as f32);
            if d < VOLCANO_RADIUS {
                let (base, rim, floor) = (VOLCANO_BASE as f32, VOLCANO_RIM as f32, VOLCANO_FLOOR as f32);
                let mut cone = if d >= VOLCANO_RIM_RADIUS {
                    let t = 1.0 - (d - VOLCANO_RIM_RADIUS) / (VOLCANO_RADIUS - VOLCANO_RIM_RADIUS);
                    base + (rim - base) * t.powf(1.25) + 2.5 * noise(x / 13.0, z / 13.0, self.seed ^ 0x64) * smooth((d - 44.0) / 8.0)
                } else if d > VOLCANO_FLOOR_RADIUS {
                    floor + (rim - floor) * (d - VOLCANO_FLOOR_RADIUS) / (VOLCANO_RIM_RADIUS - VOLCANO_FLOOR_RADIUS)
                } else {
                    floor
                };
                let (ux, uz) = quarter_vector(w.quarter);
                let out = dx * ux as f32 + dz * uz as f32;
                let side = (dx * uz as f32 - dz * ux as f32).abs();
                if out > 0.0 {
                    let path = floor - (out - VOLCANO_FLOOR_RADIUS + 2.0).max(0.0) * (floor - base) / (VOLCANO_RADIUS - VOLCANO_FLOOR_RADIUS);
                    let half = 3.5 + out * 0.03;
                    cone = cone.min(path.max(base) + (side - half).max(0.0) * 1.8);
                }
                h = cone;
            }
        }

        // The crater of the comet: a bowl with a raised lip.
        let (dx, dz) = at(IMPACT);
        let d = (dx * dx + dz * dz).sqrt();
        if d < CRATER_RADIUS + 46.0 {
            h = settle(h, d, CRATER_RADIUS + 14.0, CRATER_RADIUS + 46.0, CRATER_LEVEL as f32);
            if d < CRATER_RADIUS {
                let t = d / CRATER_RADIUS;
                h = CRATER_LEVEL as f32 - CRATER_DEPTH as f32 * (1.0 - t * t).min(0.965);
            }
            let lip = (d - (CRATER_RADIUS + 2.0)) / 16.0;
            if lip.abs() < 1.0 {
                h += 7.0 * (1.0 - lip * lip);
            }
        }
        h
    }

    /// The ground of a column before the smaller places settle it: the relief of the biomes,
    /// blended at their borders, then the wonders, then the wall that closes the map.
    pub fn ground(&self, x: i32, z: i32) -> f32 {
        let (xf, zf) = (x as f32, z as f32);
        let mut biomes = [0u8; 5];
        for (i, (dx, dz)) in [(0, 0), (18, 0), (-18, 0), (0, 18), (0, -18)].into_iter().enumerate() {
            biomes[i] = self.biome(x + dx, z + dz);
        }
        let mut h = 0.0;
        let mut done = [false; 7];
        for b in biomes {
            if !done[b as usize] {
                done[b as usize] = true;
                let share = biomes.iter().filter(|&&o| o == b).count() as f32 / 5.0;
                h += share * self.relief(b, xf, zf);
            }
        }
        h = self.wonder_ground(h, xf, zf);
        let edge = x.abs().max(z.abs());
        if edge > HALF - RIM {
            let t = smooth((edge - (HALF - RIM)) as f32 / RIM as f32);
            let wall = 206.0 + 14.0 * noise(xf / 22.0, zf / 22.0, self.seed ^ 0x99);
            h += (wall - h) * t;
        }
        h.clamp(6.0, 236.0)
    }
}

impl Layout {
    /// Where the land lies under the level of the sea and yet stays dry: the great pit.
    pub fn drained(&self, x: i32, z: i32) -> bool {
        let w = &self.wonders[OCHRE as usize];
        (((x - w.x) as f32).powi(2) + ((z - w.z) as f32).powi(2)).sqrt() < shape::PIT_RADIUS + 2.0
    }

    /// Whether a column is part of a cliff that makes a wonder: the walls and the winding road
    /// of the great pit, the canyon under the bridge, the crater of the volcano and the path
    /// that climbs into it.
    pub fn keeps_its_cliff(&self, x: i32, z: i32) -> bool {
        use shape::*;
        let at = |biome: u8| {
            let w = &self.wonders[biome as usize];
            ((x - w.x) as f32, (z - w.z) as f32)
        };
        let (dx, dz) = at(OCHRE);
        if dx.hypot(dz) < PIT_RADIUS + 2.0 {
            return true;
        }
        let (dx, dz) = at(ASH);
        let (ux, uz) = quarter_vector(self.wonders[ASH as usize].quarter);
        let out = dx * ux as f32 + dz * uz as f32;
        let side = (dx * uz as f32 - dz * ux as f32).abs();
        if dx.hypot(dz) < VOLCANO_RIM_RADIUS + 2.0 || (out > 0.0 && out < VOLCANO_RADIUS && side < 4.5 + out * 0.03) {
            return true;
        }
        let (dx, dz) = at(PEAKS);
        let (along, across) = if self.wonders[PEAKS as usize].along_x { (dx.abs(), dz.abs()) } else { (dz.abs(), dx.abs()) };
        along < 215.0 && across < 46.0
    }

    /// Whether a column is part of the land a wonder shapes: nothing natural grows or stands
    /// there, so that its roads and floors stay clear.
    pub fn on_wonder_ground(&self, x: i32, z: i32) -> bool {
        use shape::*;
        let d = |biome: u8| {
            let w = &self.wonders[biome as usize];
            (((x - w.x) as f32).powi(2) + ((z - w.z) as f32).powi(2)).sqrt()
        };
        if d(GROVE) < TREE_FLAT + 4.0
            || d(SALT) < SHIP_FLAT
            || d(MARSH) < CITY_FLAT
            || d(OCHRE) < PIT_RADIUS + 15.0
            || d(ASH) < VOLCANO_RADIUS + 4.0
            || d(IMPACT) < CRATER_RADIUS + 20.0
        {
            return true;
        }
        let w = &self.wonders[PEAKS as usize];
        let (dx, dz) = ((x - w.x).abs() as f32, (z - w.z).abs() as f32);
        let (along, across) = if w.along_x { (dx, dz) } else { (dz, dx) };
        along < 215.0 && across < 46.0 || along < 64.0 && across < 82.0
    }
}

/// The unit step of a quarter turn from east: east, south, west, north.
pub const fn quarter_vector(quarter: u8) -> (i32, i32) {
    match quarter % 4 {
        0 => (1, 0),
        1 => (0, 1),
        2 => (-1, 0),
        _ => (0, -1),
    }
}

// ----------------------------------------------------------------------------------- surface

/// What a column is made of, from the top down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Soil {
    /// The top block.
    pub top: u8,
    /// The blocks right under it.
    pub under: u8,
    pub depth: u8,
    /// The rock below.
    pub rock: u8,
}

/// The colour bands of the ochre lands, by height.
pub fn ochre_band(y: i32, seed: u64) -> u8 {
    const BANDS: [u8; 10] = [
        k::TERRACOTTA,
        k::ORANGE_TERRACOTTA,
        k::TERRACOTTA,
        k::YELLOW_TERRACOTTA,
        k::RED_TERRACOTTA,
        k::TERRACOTTA,
        k::WHITE_TERRACOTTA,
        k::ORANGE_TERRACOTTA,
        k::BROWN_TERRACOTTA,
        k::LIGHT_GRAY_TERRACOTTA,
    ];
    BANDS[(mix(seed ^ (y as u64 / 2 * 77)) % BANDS.len() as u64) as usize]
}

impl Layout {
    /// The soil of a column of `biome` whose top block is at `h`, on a slope of `slope` blocks
    /// between it and its lowest neighbour.
    pub fn soil(&self, biome: u8, x: i32, z: i32, h: i32, slope: i32) -> Soil {
        let roll = (hash2(x, z, self.seed ^ 0x501) % 100) as u32;
        let patch = noise(x as f32 / 23.0, z as f32 / 23.0, self.seed ^ 0x502);
        let steep = slope >= 3;
        let wet = h < SEA;
        match biome {
            GROVE => {
                if wet {
                    Soil { top: if patch > 0.2 { k::CLAY } else if roll < 30 { k::GRAVEL } else { k::SAND }, under: k::DIRT, depth: 2, rock: k::STONE }
                } else if steep {
                    Soil { top: if roll < 25 { k::MOSSY_COBBLE } else { k::STONE }, under: k::STONE, depth: 1, rock: k::STONE }
                } else {
                    let top = if patch > 0.38 { k::PODZOL } else if patch < -0.45 { k::MOSS } else { k::GRASS };
                    Soil { top, under: k::DIRT, depth: 3, rock: k::STONE }
                }
            }
            SALT => {
                if wet {
                    Soil { top: k::CLAY, under: k::SANDSTONE, depth: 2, rock: k::SANDSTONE }
                } else if h > SEA + 5 {
                    let top = if h % 4 == 0 { k::WHITE_TERRACOTTA } else { k::CALCITE };
                    Soil { top, under: k::CALCITE, depth: 3, rock: k::SANDSTONE }
                } else {
                    // Salt in great cracked plates.
                    let plate = hash2(x.div_euclid(9), z.div_euclid(9), self.seed ^ 0x503) % 5;
                    let seam = x.rem_euclid(9) == 0 || z.rem_euclid(9) == 0;
                    let top = if seam && roll < 70 { k::DIORITE } else if plate == 0 { k::QUARTZ } else if plate == 1 { k::WHITE_CONCRETE } else { k::CALCITE };
                    Soil { top, under: k::SMOOTH_SANDSTONE, depth: 2, rock: k::SANDSTONE }
                }
            }
            MARSH => {
                if wet {
                    Soil { top: if roll < 25 { k::CLAY } else { k::MUD }, under: k::MUD, depth: 2, rock: k::STONE }
                } else {
                    let top = if h <= SEA + 1 && roll < 55 { k::MUD } else if patch > 0.25 { k::MOSS } else if roll < 12 { k::ROOTED_DIRT } else { k::GRASS };
                    Soil { top, under: k::DIRT, depth: 3, rock: k::STONE }
                }
            }
            OCHRE => {
                let band = ochre_band(h, self.seed);
                if steep || roll < 12 {
                    Soil { top: band, under: band, depth: 1, rock: k::TERRACOTTA }
                } else {
                    Soil { top: if patch > 0.3 { k::COARSE_DIRT } else { k::RED_SAND }, under: k::RED_SANDSTONE, depth: 2, rock: k::TERRACOTTA }
                }
            }
            PEAKS => {
                let snow_line = 136 + (patch * 5.0) as i32;
                if h >= snow_line && slope < 5 {
                    Soil { top: k::SNOW, under: k::SNOW, depth: 2, rock: k::STONE }
                } else if steep || h > 112 {
                    let top = if roll < 22 { k::ANDESITE } else if roll < 34 { k::TUFF } else if roll < 42 { k::GRAVEL } else { k::STONE };
                    Soil { top, under: k::STONE, depth: 1, rock: k::STONE }
                } else if wet {
                    Soil { top: k::GRAVEL, under: k::STONE, depth: 2, rock: k::STONE }
                } else {
                    Soil { top: if patch > 0.35 { k::COARSE_DIRT } else { k::GRASS }, under: k::DIRT, depth: 2, rock: k::STONE }
                }
            }
            ASH => {
                if h <= LAVA_SEA + 1 {
                    Soil { top: if roll < 60 { k::MAGMA } else { k::BLACKSTONE }, under: k::BLACKSTONE, depth: 2, rock: k::BLACKSTONE }
                } else {
                    let top = if patch > 0.3 { k::SMOOTH_BASALT } else if roll < 18 { k::BLACKSTONE } else if roll < 26 { k::TUFF } else if roll < 29 { k::MAGMA } else { k::BASALT };
                    Soil { top, under: k::BASALT, depth: 3, rock: k::BLACKSTONE }
                }
            }
            _ => {
                let vein = noise(x as f32 / 17.0, z as f32 / 17.0, self.seed ^ 0x504);
                let top = if vein > 0.5 { if roll < 6 { k::CRYING_OBSIDIAN } else { k::OBSIDIAN } } else if patch > 0.42 { k::PURPUR } else { k::END_STONE };
                Soil { top, under: k::END_STONE, depth: 3, rock: k::END_STONE }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_wonder_stands_in_its_own_biome_inside_the_map() {
        for seed in 0..300i64 {
            let layout = Layout::new(seed * 7919 + 3);
            for w in &layout.wonders {
                assert_eq!(layout.biome(w.x, w.z), w.biome, "seed {seed}: {w:?}");
                assert!(w.x.abs() <= 612 && w.z.abs() <= 612, "seed {seed}: {w:?}");
            }
        }
    }

    #[test]
    fn two_cycles_do_not_share_a_map() {
        let (a, b) = (Layout::new(11), Layout::new(12));
        let mut same = 0;
        let mut differ = 0;
        for x in (-700..700).step_by(50) {
            for z in (-700..700).step_by(50) {
                if a.biome(x, z) == b.biome(x, z) { same += 1 } else { differ += 1 }
            }
        }
        assert!(differ * 3 > same, "{differ} of {} sample columns changed biome", same + differ);
        assert!(a.wonders.iter().zip(&b.wonders).all(|(p, q)| p.x != q.x || p.z != q.z));
    }

    #[test]
    fn the_ground_has_real_relief_and_stays_inside_the_world() {
        let layout = Layout::new(42);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for x in (-730..730).step_by(7) {
            for z in (-730..730).step_by(7) {
                let h = layout.ground(x, z);
                low = low.min(h);
                high = high.max(h);
            }
        }
        assert!(low >= 6.0 && high <= 236.0);
        assert!(high - low > 90.0, "only {} blocks between the lowest and the highest ground", high - low);
        // The wall closes the map.
        assert!(layout.ground(HALF, 0) > 190.0 && layout.ground(0, -HALF) > 190.0);
    }

    #[test]
    fn the_spiral_road_of_the_pit_never_steps_more_than_one_block_along_its_lane() {
        let layout = Layout::new(5);
        let w = layout.wonders[OCHRE as usize];
        // Walk the middle of the third lane for a whole turn: the ground climbs gently.
        let mut previous: Option<f32> = None;
        let mut jumps = 0;
        for step in 0..1400 {
            let turn = step as f32 / 1400.0;
            let radius = shape::PIT_RADIUS - shape::PIT_LANE * (2.5 - turn);
            let a = turn * TAU;
            let h = layout.ground(w.x + (radius * a.cos()).round() as i32, w.z + (radius * a.sin()).round() as i32);
            if let Some(p) = previous
                && (h - p).abs() > 1.01
            {
                jumps += 1;
            }
            previous = Some(h);
        }
        assert_eq!(jumps, 0, "{jumps} steps of more than a block along the road");
        assert_eq!(layout.ground(w.x, w.z).round() as i32, shape::PIT_FLOOR);
    }
}
