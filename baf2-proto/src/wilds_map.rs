//! Where the seven biomes of the Wild lie in one cycle (`docs/WORLDS.md`, D-22).
//!
//! A cycle's seed draws a [`BiomeMap`]: the calm biome is always the heart of the map, the
//! three quiet ones ring it and the three dangerous ones ring those, but the rings turn and the
//! sectors change size, so no two cycles share a map. The server draws the relief and the
//! places on top of it with the same generator and the same noise, which is why both live here.
//!
//! Std only, and the same on the server and in the client.

use std::f32::consts::TAU;

pub const GROVE: u8 = 0;
pub const SALT: u8 = 1;
pub const PEAKS: u8 = 2;
pub const MARSH: u8 = 3;
pub const OCHRE: u8 = 4;
pub const ASH: u8 = 5;
pub const IMPACT: u8 = 6;

// ------------------------------------------------------------------------------------ chance

/// Scrambles 64 bits: close inputs give unrelated outputs.
pub const fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A small deterministic generator: the same seed builds the same place.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub const fn new(seed: u64) -> Self {
        Self(mix(seed ^ 0x5EED_0F7E_871D_5EED))
    }

    /// The next 64 bits. Not an iterator: it never ends.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }

    /// From 0 to `n - 1`.
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 { 0 } else { (self.next() % u64::from(n)) as u32 }
    }

    /// From `lo` to `hi`, both included.
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo { lo } else { lo + self.below((hi - lo + 1) as u32) as i32 }
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    pub fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u32) as usize]
    }
}

// ------------------------------------------------------------------------------------- noise

/// The same 64 bits for the same column and seed.
#[inline]
pub fn hash2(x: i32, z: i32, seed: u64) -> u64 {
    mix(seed ^ ((x as u32 as u64) << 32) ^ (z as u32 as u64))
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn corner(h: u64, dx: f32, dz: f32) -> f32 {
    match h & 7 {
        0 => dx + dz,
        1 => dx - dz,
        2 => -dx + dz,
        3 => -dx - dz,
        4 => dx * 1.414,
        5 => -dx * 1.414,
        6 => dz * 1.414,
        _ => -dz * 1.414,
    }
}

/// Smooth noise, from about -1 to 1.
pub fn noise(x: f32, z: f32, seed: u64) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (x - x0, z - z0);
    let (ix, iz) = (x0 as i32, z0 as i32);
    let (u, v) = (fade(fx), fade(fz));
    let a = corner(hash2(ix, iz, seed), fx, fz);
    let b = corner(hash2(ix + 1, iz, seed), fx - 1.0, fz);
    let c = corner(hash2(ix, iz + 1, seed), fx, fz - 1.0);
    let d = corner(hash2(ix + 1, iz + 1, seed), fx - 1.0, fz - 1.0);
    let top = a + (b - a) * u;
    let bottom = c + (d - c) * u;
    top + (bottom - top) * v
}

// --------------------------------------------------------------------------------------- map

/// What turns the distance to the centre into the measure the rings are drawn with: 1 along
/// the axes and less towards the corners, so that the rings are rounded squares like the map.
pub fn round_norm(dx: f32, dz: f32) -> f32 {
    let d2 = dx * dx + dz * dz;
    if d2 < 1e-6 {
        return 1.0;
    }
    ((dx * dx * dx * dx + dz * dz * dz * dz) / (d2 * d2)).sqrt().sqrt()
}

fn sector(starts: &[f32; 3], angle: f32) -> usize {
    let t = (angle - starts[0]).rem_euclid(TAU);
    if t < starts[1] - starts[0] {
        0
    } else if t < starts[2] - starts[0] {
        1
    } else {
        2
    }
}

/// Where the seven biomes lie in one cycle's Wild.
#[derive(Clone, Debug)]
pub struct BiomeMap {
    /// What everything of the cycle is drawn with: the cycle's seed, scrambled.
    pub seed: u64,
    pub centre: [f32; 2],
    /// Where the calm heart ends and where the dangerous ring starts, in blocks from the centre.
    pub rings: [f32; 2],
    /// The angle each quiet biome's sector starts at, and the biome of each sector.
    pub inner_start: [f32; 3],
    pub inner_biome: [u8; 3],
    /// The same for the dangerous biomes.
    pub outer_start: [f32; 3],
    pub outer_biome: [u8; 3],
    /// The corner of the map no dangerous biome is centred on, in quarter turns from the first.
    pub skipped: f32,
}

impl BiomeMap {
    /// Draws the map of the cycle of `seed`. The generator comes back as the draw left it: the
    /// server goes on with it to place the wonders, so the order of the draws here is part of
    /// what a seed means.
    pub fn draw(seed: i64) -> (Self, Rng) {
        let seed = mix(seed as u64 ^ 0x57_11_D5);
        let mut rng = Rng::new(seed);
        let centre = [rng.range(-60, 60) as f32, rng.range(-60, 60) as f32];
        let rings = [rng.range(235, 265) as f32, rng.range(525, 560) as f32];
        let turn = rng.unit() * TAU;
        let inner_start = [0.0f32, 1.0, 2.0].map(|i| turn + i * TAU / 3.0 + (rng.unit() - 0.5) * 0.5);
        // The dangerous biomes take three corners of the map, where the outer ring is wide
        // enough for their wonders; the fourth corner goes to its two neighbours.
        let skipped = rng.below(4) as f32;
        let corner = |n: f32| TAU / 8.0 + n * TAU / 4.0;
        let jitter = [rng.unit(), rng.unit(), rng.unit()].map(|u| (u - 0.5) * 0.28);
        let outer_start = [
            corner(skipped) + jitter[0],
            corner(skipped + 1.0) + TAU / 8.0 + jitter[1],
            corner(skipped + 2.0) + TAU / 8.0 + jitter[2],
        ];
        let shuffled = |mut of: [u8; 3], rng: &mut Rng| {
            for i in (1..3).rev() {
                of.swap(i, rng.below(i as u32 + 1) as usize);
            }
            of
        };
        let inner_biome = shuffled([SALT, MARSH, OCHRE], &mut rng);
        let outer_biome = shuffled([PEAKS, ASH, IMPACT], &mut rng);
        (Self { seed, centre, rings, inner_start, inner_biome, outer_start, outer_biome, skipped }, rng)
    }

    /// The biome of a column.
    pub fn biome(&self, x: i32, z: i32) -> u8 {
        let (xf, zf) = (x as f32, z as f32);
        let (dx, dz) = (xf - self.centre[0], zf - self.centre[1]);
        let r = (dx * dx + dz * dz).sqrt() * round_norm(dx, dz)
            + 44.0 * noise(xf / 190.0, zf / 190.0, self.seed ^ 0xB10)
            + 12.0 * noise(xf / 47.0, zf / 47.0, self.seed ^ 0xB11);
        if r < self.rings[0] {
            return GROVE;
        }
        let angle = dz.atan2(dx)
            + 0.17 * noise(xf / 230.0, zf / 230.0, self.seed ^ 0xB12)
            + 0.05 * noise(xf / 61.0, zf / 61.0, self.seed ^ 0xB13);
        if r < self.rings[1] {
            self.inner_biome[sector(&self.inner_start, angle)]
        } else {
            self.outer_biome[sector(&self.outer_start, angle)]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_draws_one_map_and_the_calm_biome_is_its_heart() {
        for seed in [0i64, 1, -7, 3_517_773_699_204_644_864] {
            let (map, _) = BiomeMap::draw(seed);
            let (again, _) = BiomeMap::draw(seed);
            let (cx, cz) = (map.centre[0] as i32, map.centre[1] as i32);
            assert_eq!(map.biome(cx, cz), GROVE, "seed {seed}");
            let mut seen = [false; 7];
            for x in (-760..=760).step_by(40) {
                for z in (-760..=760).step_by(40) {
                    let biome = map.biome(x, z);
                    assert!(biome <= IMPACT, "seed {seed}: biome {biome} at {x} {z}");
                    assert_eq!(biome, again.biome(x, z), "seed {seed}: {x} {z}");
                    assert_eq!(biome, crate::wilds_biome_index_at(x, z, seed), "seed {seed}: {x} {z}");
                    seen[biome as usize] = true;
                }
            }
            assert!(seen.iter().all(|s| *s), "seed {seed}: every biome has land ({seen:?})");
        }
    }

    #[test]
    fn two_cycles_do_not_share_a_map() {
        let (a, _) = BiomeMap::draw(11);
        let (b, _) = BiomeMap::draw(12);
        let differing = (-700..=700)
            .step_by(50)
            .flat_map(|x| (-700..=700).step_by(50).map(move |z| (x, z)))
            .filter(|(x, z)| a.biome(*x, *z) != b.biome(*x, *z))
            .count();
        assert!(differing > 50, "{differing} columns differ");
    }
}
