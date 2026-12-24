//! Turns the plan of a Wild into the blocks of one chunk (`docs/WORLDS.md`, D-22).
//!
//! Ground, water and lava first, then what grows and lies on it, then the places of the plan.
//! Std only: the engine's generator copies the result, the previews draw it.

use crate::wilds_kit::{self as k, Class, Rng};
use crate::wilds_plan::{Plan, pick_ore};
use crate::wilds_terrain::{self as t, hash3};

/// The blocks of one chunk: 16 x 16 columns of 256 palette codes, 0 for air.
pub struct ChunkBlocks {
    pub cells: Vec<u8>,
    /// The fences, bars and low walls of the chunk, with the sides they join: bits for north,
    /// east, south and west.
    pub joins: Vec<(u32, u8)>,
}

pub const HEIGHT: i32 = 256;

impl ChunkBlocks {
    #[inline]
    pub const fn index(lx: i32, y: i32, lz: i32) -> usize {
        ((lx * 16 + lz) * HEIGHT + y) as usize
    }

    #[inline]
    pub fn get(&self, lx: i32, y: i32, lz: i32) -> u8 {
        self.cells[Self::index(lx, y, lz)]
    }

    #[inline]
    fn put(&mut self, lx: i32, y: i32, lz: i32, block: u8) {
        if (0..16).contains(&lx) && (0..16).contains(&lz) && (1..HEIGHT).contains(&y) {
            self.cells[Self::index(lx, y, lz)] = block;
        }
    }

    /// Sets a block only where there is air.
    #[inline]
    fn grow(&mut self, lx: i32, y: i32, lz: i32, block: u8) {
        if (0..16).contains(&lx) && (0..16).contains(&lz) && (1..HEIGHT).contains(&y) {
            let cell = &mut self.cells[Self::index(lx, y, lz)];
            if *cell == 0 {
                *cell = block;
            }
        }
    }
}

/// What stands on the ground at an anchor: a tree, a rock, a spike.
fn feature(plan: &Plan, ax: i32, az: i32, base: i32, biome: u8, out: &mut Vec<([i32; 3], u8)>) {
    let mut rng = Rng::new(hash3(ax, 7, az, plan.layout.seed));
    let roll = rng.below(1000);
    let boulder = |rng: &mut Rng, rock: u8, out: &mut Vec<([i32; 3], u8)>| {
        let r = rng.range(1, 2);
        let mut faces = Vec::new();
        for dx in -r..=r {
            for dz in -r..=r {
                for dy in 0..=r {
                    if dx * dx + dy * dy + dz * dz <= r * r + rng.range(0, 1) {
                        out.push(([dx, dy, dz], rock));
                        faces.push(out.len() - 1);
                    }
                }
            }
        }
        // One boulder in two shows a little ore: the only ore that lies in the open.
        if rng.chance(0.5) {
            let ore = pick_ore(biome, rng);
            for _ in 0..rng.range(2, 4) {
                let i = faces[rng.below(faces.len() as u32) as usize];
                if out[i].0[1] > 0 || r == 1 {
                    out[i].1 = ore;
                }
            }
        }
    };
    let blob = |c: [i32; 3], r: i32, squash: i32, leaf: u8, rng: &mut Rng, out: &mut Vec<([i32; 3], u8)>| {
        for dx in -r..=r {
            for dz in -r..=r {
                for dy in -(r - squash)..=(r - squash) {
                    let d = dx * dx + dz * dz + dy * dy * (1 + squash);
                    if d < r * r || (d == r * r && rng.chance(0.4)) {
                        out.push(([c[0] + dx, c[1] + dy, c[2] + dz], leaf));
                    }
                }
            }
        }
    };
    match biome {
        t::GROVE => {
            if roll < 560 {
                let big = rng.chance(0.12);
                let trunk = if big { rng.range(9, 13) } else { rng.range(4, 7) };
                for y in 1..=trunk {
                    out.push(([0, y, 0], k::OAK_LOG));
                }
                if big {
                    blob([0, trunk, 0], 4, 1, k::OAK_LEAVES, &mut rng, out);
                    blob([rng.range(-2, 2), trunk - 3, rng.range(-2, 2)], 3, 1, k::OAK_LEAVES, &mut rng, out);
                } else {
                    blob([0, trunk, 0], 2, 0, k::OAK_LEAVES, &mut rng, out);
                    blob([0, trunk + 1, 0], 1, 0, k::OAK_LEAVES, &mut rng, out);
                }
            } else if roll < 640 {
                let rock = if rng.chance(0.5) { k::MOSSY_COBBLE } else { k::STONE };
                boulder(&mut rng, rock, out);
            }
        }
        t::MARSH => {
            if roll < 260 {
                let trunk = rng.range(4, 7);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    out.push(([dx, 1, dz], k::MANGROVE_ROOTS));
                }
                for y in 1..=trunk + 1 {
                    out.push(([0, y, 0], k::MANGROVE_LOG));
                }
                blob([0, trunk + 1, 0], 3, 1, k::MANGROVE_LEAVES, &mut rng, out);
            } else if roll < 300 {
                // A giant mushroom.
                let stem = rng.range(4, 7);
                let cap = if rng.chance(0.5) { k::RED_MUSHROOM_BLOCK } else { k::BROWN_MUSHROOM_BLOCK };
                for y in 1..=stem {
                    out.push(([0, y, 0], k::MUSHROOM_STEM));
                }
                for dx in -2i32..=2 {
                    for dz in -2i32..=2 {
                        if dx.abs() + dz.abs() < 4 {
                            out.push(([dx, stem + 1, dz], cap));
                        }
                    }
                }
            } else if roll < 350 {
                boulder(&mut rng, k::MOSSY_COBBLE, out);
            }
        }
        t::PEAKS => {
            if roll < 210 && base < 124 {
                let trunk = rng.range(6, 10);
                for y in 1..=trunk {
                    out.push(([0, y, 0], k::SPRUCE_LOG));
                }
                for y in 3..=trunk + 1 {
                    let r = if y > trunk - 1 { 1 } else { 1 + (trunk + 1 - y) % 2 + i32::from(y < trunk / 2 + 2) };
                    for dx in -r..=r {
                        for dz in -r..=r {
                            if dx.abs() + dz.abs() <= r + r / 2 && (dx, dz) != (0, 0) {
                                out.push(([dx, y, dz], k::SPRUCE_LEAVES));
                            }
                        }
                    }
                }
                out.push(([0, trunk + 2, 0], k::SPRUCE_LEAVES));
            } else if roll < 330 {
                let rock = if rng.chance(0.4) { k::ANDESITE } else { k::STONE };
                boulder(&mut rng, rock, out);
            } else if roll < 350 && base > 134 {
                for y in 1..=rng.range(3, 9) {
                    out.push(([0, y, 0], k::PACKED_ICE));
                }
            }
        }
        t::SALT => {
            if roll < 50 {
                // A cluster of salt crystals.
                for _ in 0..rng.range(2, 5) {
                    let (dx, dz) = (rng.range(-2, 2), rng.range(-2, 2));
                    let block = if rng.chance(0.3) { k::QUARTZ } else { k::CALCITE };
                    for y in 1..=rng.range(1, 6) {
                        out.push(([dx, y, dz], block));
                    }
                }
            } else if roll < 62 {
                for y in 1..=rng.range(3, 5) {
                    out.push(([0, y, 0], k::STRIPPED_OAK));
                }
            } else if roll < 112 {
                boulder(&mut rng, k::DIORITE, out);
            }
        }
        t::OCHRE => {
            if roll < 40 {
                // A hoodoo: a thin column with a wider cap.
                let tall = rng.range(5, 13);
                for y in 1..=tall {
                    out.push(([0, y, 0], t::ochre_band(base + y, plan.layout.seed)));
                    if y > tall - 2 {
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            out.push(([dx, y, dz], k::RED_SANDSTONE));
                        }
                    }
                }
            } else if roll < 70 {
                let tall = rng.range(3, 5);
                for y in 1..=tall {
                    out.push(([0, y, 0], k::STRIPPED_OAK));
                }
                out.push(([1, tall, 0], k::STRIPPED_OAK_X));
                out.push(([0, tall - 1, -1], k::STRIPPED_OAK_Z));
            } else if roll < 130 {
                boulder(&mut rng, k::GRANITE, out);
            }
        }
        t::ASH => {
            if roll < 70 {
                // Basalt columns, like organ pipes.
                for _ in 0..rng.range(3, 7) {
                    let (dx, dz) = (rng.range(-2, 2), rng.range(-2, 2));
                    for y in 1..=rng.range(2, 9) {
                        out.push(([dx, y, dz], k::BASALT));
                    }
                }
            } else if roll < 130 {
                let tall = rng.range(3, 7);
                for y in 1..=tall {
                    out.push(([0, y, 0], k::DARK_OAK_LOG));
                }
                if rng.chance(0.6) {
                    out.push(([1, tall - 1, 0], k::DARK_OAK_LOG_X));
                }
                if rng.chance(0.6) {
                    out.push(([0, tall - 2, 1], k::DARK_OAK_LOG_Z));
                }
            } else if roll < 190 {
                boulder(&mut rng, k::BLACKSTONE, out);
            }
        }
        _ => {
            if roll < 60 {
                // A leaning shard of obsidian.
                let tall = rng.range(4, 12);
                let (lx, lz) = (rng.range(-1, 1), rng.range(-1, 1));
                for y in 1..=tall {
                    let (dx, dz) = (lx * y / 4, lz * y / 4);
                    out.push(([dx, y, dz], if rng.chance(0.12) { k::CRYING_OBSIDIAN } else { k::OBSIDIAN }));
                    if y < tall / 2 {
                        out.push(([dx + 1, y, dz], k::OBSIDIAN));
                    }
                }
            } else if roll < 90 {
                boulder(&mut rng, k::AMETHYST, out);
                out.push(([0, 3, 0], k::AMETHYST_CLUSTER));
            } else if roll < 120 {
                for y in 1..=rng.range(2, 7) {
                    out.push(([0, y, 0], k::PURPUR));
                }
            } else if roll < 175 {
                boulder(&mut rng, k::END_STONE, out);
            }
        }
    }
}

/// The small plant of a column, if one grows there.
fn plant(biome: u8, top: u8, roll: u32) -> Option<u8> {
    let green = matches!(top, k::GRASS | k::PODZOL | k::MOSS | k::ROOTED_DIRT);
    match biome {
        t::GROVE if green => match roll {
            0..=2199 => Some(k::SHORT_GRASS),
            2200..=2599 => Some(k::FERN),
            2600..=2719 => Some(k::POPPY),
            2720..=2839 => Some(k::DANDELION),
            2840..=2899 => Some(k::CORNFLOWER),
            2900..=2912 => Some(k::PUMPKIN),
            _ => None,
        },
        t::MARSH if green || top == k::MUD => match roll {
            0..=1399 if green => Some(k::SHORT_GRASS),
            1400..=1999 if green => Some(k::FERN),
            2000..=2199 => Some(k::BROWN_MUSHROOM),
            2200..=2299 => Some(k::RED_MUSHROOM),
            _ => None,
        },
        t::PEAKS if green => (roll < 900).then_some(k::SHORT_GRASS),
        t::SALT => (roll < 50).then_some(k::DEAD_BUSH),
        t::OCHRE if matches!(top, k::RED_SAND | k::COARSE_DIRT) => match roll {
            0..=249 => Some(k::DEAD_BUSH),
            250..=299 => Some(k::CACTUS),
            _ => None,
        },
        t::IMPACT if top == k::END_STONE => (roll < 60).then_some(k::AMETHYST_CLUSTER),
        _ => None,
    }
}

/// The blocks of the chunk `(cx, cz)`.
pub fn compose(plan: &Plan, cx: i32, cz: i32) -> ChunkBlocks {
    let mut out = ChunkBlocks { cells: vec![0; 16 * 16 * HEIGHT as usize], joins: Vec::new() };
    let (bx, bz) = (cx * 16, cz * 16);
    const WALL: i32 = 12;
    if bx > t::HALF + WALL || bx + 15 < -(t::HALF + WALL) || bz > t::HALF + WALL || bz + 15 < -(t::HALF + WALL) {
        return out;
    }
    let layout = &plan.layout;
    let seed = layout.seed;

    // The ground, with one column of margin to know the slopes.
    let mut heights = [0i32; 18 * 18];
    for i in 0..18 {
        for j in 0..18 {
            heights[(i * 18 + j) as usize] = plan.height(bx - 1 + i, bz - 1 + j);
        }
    }
    let height = |lx: i32, lz: i32| heights[((lx + 1) * 18 + lz + 1) as usize];
    // The sites whose box or levelled land touches the chunk.
    let sites: Vec<_> = plan
        .sites
        .iter()
        .filter(|s| {
            let (rx, rz) = (s.half[0].max(s.pad[0]) + 3, s.half[1].max(s.pad[1]) + 3);
            s.x + rx >= bx && s.x - rx <= bx + 15 && s.z + rz >= bz && s.z - rz <= bz + 15
        })
        .collect();
    let built_on = |x: i32, z: i32| {
        sites.iter().any(|s| {
            let (rx, rz) = if s.kind.buried() { (s.pad[0] + 2, s.pad[1] + 2) } else { (s.half[0] + 2, s.half[1] + 2) };
            (x - s.x).abs() <= rx && (z - s.z).abs() <= rz
        })
    };

    for lx in 0..16 {
        for lz in 0..16 {
            let (x, z) = (bx + lx, bz + lz);
            let edge = x.abs().max(z.abs());
            if edge > t::HALF + WALL {
                continue;
            }
            let h = height(lx, lz).clamp(2, HEIGHT - 12);
            let low = height(lx - 1, lz).min(height(lx + 1, lz)).min(height(lx, lz - 1)).min(height(lx, lz + 1));
            let biome = layout.biome(x, z);
            let mut soil = layout.soil(biome, x, z, h, h - low);
            if edge > t::HALF - t::RIM + 5 {
                // The wall that closes the map: bare dark rock.
                soil = t::Soil { top: k::COBBLED_DEEPSLATE, under: k::DEEPSLATE, depth: 2, rock: k::DEEPSLATE };
            }
            let deep = 16 + (hash3(x, 1, z, seed) % 5) as i32;
            let base = ChunkBlocks::index(lx, 0, lz);
            out.cells[base] = k::BEDROCK;
            for y in 1..=h {
                out.cells[base + y as usize] = if y == h {
                    soil.top
                } else if y > h - i32::from(soil.depth) {
                    soil.under
                } else if y < deep {
                    k::DEEPSLATE
                } else if biome == t::OCHRE && y > 48 {
                    t::ochre_band(y, seed)
                } else {
                    soil.rock
                };
            }
            let dry_biome = matches!(biome, t::ASH | t::IMPACT);
            if h < t::SEA && !dry_biome && !layout.drained(x, z) {
                for y in h + 1..=t::SEA {
                    out.cells[base + y as usize] = k::WATER;
                }
                if matches!(biome, t::GROVE | t::MARSH) && hash3(x, 2, z, seed) % 100 < if biome == t::MARSH { 7 } else { 3 } {
                    out.cells[base + (t::SEA + 1) as usize] = k::LILY_PAD;
                }
            } else if biome == t::ASH
                && h < t::LAVA_SEA
                && [(6, 0), (-6, 0), (0, 6), (0, -6)].iter().all(|(ox, oz)| layout.biome(x + ox, z + oz) == t::ASH)
            {
                for y in h + 1..=t::LAVA_SEA {
                    out.cells[base + y as usize] = k::LAVA;
                }
            } else if h - low < 3
                && edge <= t::HALF - t::RIM
                && !built_on(x, z)
                && !layout.on_wonder_ground(x, z)
                && let Some(p) = plant(biome, soil.top, (hash3(x, 3, z, seed) % 10_000) as u32)
            {
                out.cells[base + (h + 1) as usize] = p;
                if p == k::CACTUS && hash3(x, 4, z, seed).is_multiple_of(2) {
                    out.cells[base + (h + 2) as usize] = p;
                }
            }
        }
    }

    // Trees, rocks and spikes: one anchor at most per cell of 8 blocks, read with a margin so
    // that what stands in the next chunk still spreads into this one.
    let mut blocks: Vec<([i32; 3], u8)> = Vec::new();
    for gx in (bx - 6).div_euclid(8)..=(bx + 21).div_euclid(8) {
        for gz in (bz - 6).div_euclid(8)..=(bz + 21).div_euclid(8) {
            let hsh = hash3(gx, 5, gz, seed);
            let (ax, az) = (gx * 8 + (hsh % 8) as i32, gz * 8 + ((hsh >> 8) % 8) as i32);
            if ax.abs().max(az.abs()) > t::HALF - t::RIM || layout.on_wonder_ground(ax, az) {
                continue;
            }
            if plan.sites_near(ax, az).any(|s| {
                let (rx, rz) = if s.kind.buried() { (s.pad[0] + 4, s.pad[1] + 4) } else { (s.half[0] + 4, s.half[1] + 4) };
                (ax - s.x).abs() <= rx && (az - s.z).abs() <= rz
            }) {
                continue;
            }
            let base = plan.height(ax, az);
            let biome = layout.biome(ax, az);
            let wet = base < t::SEA && !matches!(biome, t::ASH | t::IMPACT);
            let slope = (plan.height(ax + 1, az) - base).abs().max((plan.height(ax, az + 1) - base).abs());
            if (wet && biome != t::MARSH) || base < t::SEA - 1 || slope >= 3 || (biome == t::ASH && base <= t::LAVA_SEA) {
                continue;
            }
            blocks.clear();
            feature(plan, ax, az, base, biome, &mut blocks);
            for &(d, block) in &blocks {
                let (lx, lz) = (ax + d[0] - bx, az + d[2] - bz);
                let y = base.max(if wet { t::SEA - 1 } else { 0 }) + d[1];
                let leafy = matches!(block, k::OAK_LEAVES | k::SPRUCE_LEAVES | k::MANGROVE_LEAVES | k::DARK_OAK_LEAVES);
                if leafy {
                    out.grow(lx, y, lz, block);
                } else if (0..16).contains(&lx) && (0..16).contains(&lz) && (1..HEIGHT).contains(&y) {
                    // A trunk or a rock replaces plants and leaves, never the ground.
                    let cell = out.get(lx, y, lz);
                    if cell == 0 || k::class_of(cell) == Class::Deco || leafy_block(cell) || cell == k::WATER {
                        out.put(lx, y, lz, block);
                    }
                }
            }
        }
    }

    // The places.
    for s in &sites {
        let built = plan.built(s.id);
        let c = &built.canvas;
        let [ox, oy, oz] = built.origin;
        for lx in (ox - bx).max(0)..=(ox + c.sx - 1 - bx).min(15) {
            for lz in (oz - bz).max(0)..=(oz + c.sz - 1 - bz).min(15) {
                let (px, pz) = (bx + lx - ox, bz + lz - oz);
                let column = c.column(px, pz);
                let above = (c.ground.max(0) as usize).min(column.len());
                if column[above..].iter().any(|&b| b != k::KEEP) {
                    // The place builds here: nothing natural stays above its ground.
                    for y in (oy + c.ground).max(1)..HEIGHT {
                        let cell = out.get(lx, y, lz);
                        if cell != 0 && (k::class_of(cell) == Class::Deco || leafy_block(cell) || natural_stand(cell)) {
                            out.put(lx, y, lz, 0);
                        }
                    }
                }
                for (py, &block) in column.iter().enumerate() {
                    let y = oy + py as i32;
                    if block == k::KEEP || !(1..HEIGHT).contains(&y) {
                        continue;
                    }
                    out.put(lx, y, lz, if block == k::AIR { 0 } else { block });
                    if k::class_of(block) == Class::Connect {
                        let mut mask = 0u8;
                        for (bit, (dx, dz)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate() {
                            let n = c.get(px + dx, py as i32, pz + dz);
                            if n > k::AIR && matches!(k::class_of(n), Class::Solid | Class::Connect) {
                                mask |= 1 << bit;
                            }
                        }
                        out.joins.push((ChunkBlocks::index(lx, y, lz) as u32, mask));
                    }
                }
            }
        }
    }
    out
}

fn leafy_block(block: u8) -> bool {
    matches!(block, k::OAK_LEAVES | k::SPRUCE_LEAVES | k::MANGROVE_LEAVES | k::DARK_OAK_LEAVES | k::AZALEA_LEAVES)
}

/// Trunks and other natural things that stand on the ground and give way to a place.
fn natural_stand(block: u8) -> bool {
    matches!(block, k::OAK_LOG | k::SPRUCE_LOG | k::MANGROVE_LOG | k::MANGROVE_ROOTS | k::CACTUS | k::MUSHROOM_STEM | k::RED_MUSHROOM_BLOCK | k::BROWN_MUSHROOM_BLOCK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_is_the_same_twice_and_ore_in_the_open_is_rare() {
        let plan = Plan::new(8);
        let mut ore = 0usize;
        let mut chunks = 0usize;
        for cx in (-40..40).step_by(3) {
            for cz in (-40..40).step_by(3) {
                let a = compose(&plan, cx, cz);
                if cx % 9 == 0 && cz % 9 == 0 {
                    assert!(a.cells == compose(&plan, cx, cz).cells, "chunk {cx},{cz} changes between two draws");
                }
                assert_eq!(a.get(8, 0, 8), k::BEDROCK);
                ore += a.cells.iter().filter(|&&b| crate::wilds_plan::biome_ores(0).iter().chain(crate::wilds_plan::biome_ores(2)).chain(crate::wilds_plan::biome_ores(5)).chain(crate::wilds_plan::biome_ores(6)).chain(crate::wilds_plan::biome_ores(3)).any(|o| o.0 == b)).count();
                chunks += 1;
            }
        }
        // The old Wild carried about 50 000 ore blocks on its surface: this one keeps most of
        // its ore in its caves, mines and wonders.
        let per_map = ore * (96 * 96) / chunks;
        assert!(per_map < 9_000, "about {per_map} ore blocks on the map");
        assert!(per_map > 500, "about {per_map} ore blocks on the map");
    }
}
