//! The plan of one cycle's Wild (`docs/WORLDS.md`, D-22 to D-28): its ground, its seven wonders
//! and the places scattered between them, all drawn from the cycle's seed.
//!
//! The generator, the server and the tests read the same [`Plan`]: where a place stands, what
//! it is built of (built once, when first needed), which chests, guards and levers it holds,
//! and where a player may land.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::wilds_kit::{self as k, Canvas, Mark, MarkKind, Rng};
use crate::wilds_terrain::{self as t, Layout, shape};

/// What a place of the Wild is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteKind {
    /// One part of the wonder of a biome.
    Wonder { biome: u8, part: u8 },
    /// A Drop Pad to go home.
    Relay,
    Cave,
    Mine,
    Crevasse,
    Camp,
    Tower,
    Farm,
    Shrine,
    Wreck,
    Bunker,
}

/// The names of the seven wonders, by biome.
pub const WONDER_NAMES: [&str; 7] = [
    "l'Arbre Foudroyé",
    "le Cargo Échoué",
    "le Pont Brisé",
    "la Cité-Forge",
    "la Grande Fosse",
    "la Forge du Cratère",
    "le Cœur de Comète",
];

impl SiteKind {
    /// What the place is called, in French, as the game shows it.
    pub fn name(self) -> &'static str {
        match self {
            SiteKind::Wonder { biome, .. } => WONDER_NAMES[(biome as usize).min(6)],
            SiteKind::Relay => "un Relais de retour",
            SiteKind::Cave => "une Grotte",
            SiteKind::Mine => "une Mine abandonnée",
            SiteKind::Crevasse => "une Crevasse",
            SiteKind::Camp => "un Campement",
            SiteKind::Tower => "une Tour de guet",
            SiteKind::Farm => "une Ferme",
            SiteKind::Shrine => "un Sanctuaire",
            SiteKind::Wreck => "une Épave",
            SiteKind::Bunker => "un Bunker",
        }
    }

    /// Every kind of place, the seven wonders first.
    #[cfg(test)]
    pub const ALL: [SiteKind; 18] = [
        SiteKind::Wonder { biome: 0, part: 0 },
        SiteKind::Wonder { biome: 1, part: 0 },
        SiteKind::Wonder { biome: 2, part: 0 },
        SiteKind::Wonder { biome: 3, part: 0 },
        SiteKind::Wonder { biome: 4, part: 0 },
        SiteKind::Wonder { biome: 4, part: 1 },
        SiteKind::Wonder { biome: 5, part: 0 },
        SiteKind::Wonder { biome: 6, part: 0 },
        SiteKind::Relay,
        SiteKind::Cave,
        SiteKind::Mine,
        SiteKind::Crevasse,
        SiteKind::Camp,
        SiteKind::Tower,
        SiteKind::Farm,
        SiteKind::Shrine,
        SiteKind::Wreck,
        SiteKind::Bunker,
    ];

    /// The name of the place without its article, short enough for the Wild's badge.
    pub fn short(self) -> &'static str {
        match self {
            SiteKind::Wonder { biome, .. } => {
                ["Arbre Foudroyé", "Cargo Échoué", "Pont Brisé", "Cité-Forge", "Grande Fosse", "Forge du Cratère", "Cœur de Comète"]
                    [(biome as usize).min(6)]
            }
            SiteKind::Relay => "Relais de retour",
            SiteKind::Cave => "Grotte",
            SiteKind::Mine => "Mine abandonnée",
            SiteKind::Crevasse => "Crevasse",
            SiteKind::Camp => "Campement",
            SiteKind::Tower => "Tour de guet",
            SiteKind::Farm => "Ferme",
            SiteKind::Shrine => "Sanctuaire",
            SiteKind::Wreck => "Épave",
            SiteKind::Bunker => "Bunker",
        }
    }

    /// The size of the place along `x` and `z`, before it is turned. Always odd.
    pub const fn footprint(self) -> [i32; 2] {
        match self {
            SiteKind::Wonder { biome: t::GROVE, .. } => [61, 61],
            SiteKind::Wonder { biome: t::SALT, .. } => [125, 55],
            SiteKind::Wonder { biome: t::PEAKS, .. } => [151, 33],
            SiteKind::Wonder { biome: t::MARSH, .. } => [131, 131],
            SiteKind::Wonder { biome: t::OCHRE, part: 0 } => [41, 41],
            SiteKind::Wonder { biome: t::OCHRE, .. } => [21, 27],
            SiteKind::Wonder { biome: t::ASH, .. } => [63, 63],
            SiteKind::Wonder { .. } => [103, 103],
            SiteKind::Relay => [9, 9],
            SiteKind::Cave => [49, 49],
            SiteKind::Mine => [41, 57],
            SiteKind::Crevasse => [21, 65],
            SiteKind::Camp => [29, 29],
            SiteKind::Tower => [15, 15],
            SiteKind::Farm => [39, 33],
            SiteKind::Shrine => [21, 21],
            SiteKind::Wreck => [33, 21],
            SiteKind::Bunker => [35, 35],
        }
    }

    /// Whether the place lies under the ground, with only its entrance on the surface: the
    /// land is then levelled around the entrance alone.
    pub const fn buried(self) -> bool {
        matches!(self, SiteKind::Cave | SiteKind::Mine | SiteKind::Bunker)
    }

    /// Whether the place is the Cité-Forge: opening one of its chests fulfils `sq_old_works`.
    pub const fn is_forge_city(self) -> bool {
        matches!(self, SiteKind::Wonder { biome: t::MARSH, .. })
    }

    pub const fn is_wonder(self) -> bool {
        matches!(self, SiteKind::Wonder { .. })
    }
}

/// How dangerous a biome is, from 1 to 5: it sets the rank of its chests and its creatures.
pub use horizon_baf2_proto::wilds_biome_tier as biome_tier;

/// The ores a biome carries in its rock, with their share. Rarer ones come last.
pub const fn biome_ores(biome: u8) -> &'static [(u8, u32)] {
    match biome {
        t::GROVE => &[(k::COAL_ORE, 50), (k::IRON_ORE, 35), (k::COPPER_ORE, 15)],
        t::SALT => &[(k::COPPER_ORE, 55), (k::IRON_ORE, 25), (k::COAL_ORE, 20)],
        t::MARSH => &[(k::IRON_ORE, 40), (k::COPPER_ORE, 30), (k::DUSK_MOSS_STONE, 18), (k::GOLD_ORE, 12)],
        t::OCHRE => &[(k::COPPER_ORE, 35), (k::IRON_ORE, 28), (k::COAL_ORE, 20), (k::GOLD_ORE, 17)],
        t::PEAKS => &[(k::VOLTITE_ORE, 40), (k::GOLD_ORE, 28), (k::IRON_ORE, 20), (k::DIAMOND_ORE, 12)],
        t::ASH => &[(k::URANIUM_ORE, 40), (k::VOLTITE_ORE, 25), (k::GOLD_ORE, 20), (k::DIAMOND_ORE, 15)],
        _ => &[(k::ISOTOPE_COMET, 40), (k::URANIUM_ORE, 30), (k::VOLTITE_ORE, 20), (k::DIAMOND_ORE, 10)],
    }
}

/// Draws one ore of a biome, by its shares.
pub fn pick_ore(biome: u8, rng: &mut Rng) -> u8 {
    let ores = biome_ores(biome);
    let total: u32 = ores.iter().map(|o| o.1).sum();
    let mut roll = rng.below(total);
    for &(ore, share) in ores {
        if roll < share {
            return ore;
        }
        roll -= share;
    }
    ores[0].0
}

/// One place of the plan.
#[derive(Clone, Debug)]
pub struct Site {
    pub id: u16,
    pub kind: SiteKind,
    /// The column of its centre.
    pub x: i32,
    pub z: i32,
    /// The top block of the ground it stands on.
    pub level: i32,
    /// Half its size along `x` and `z`, once turned.
    pub half: [i32; 2],
    /// Half the size of the land levelled for it.
    pub pad: [i32; 2],
    pub biome: u8,
    /// Quarter turns, clockwise.
    pub quarter: u8,
}

impl Site {
    /// How far a column is from the box of the place: 0 inside.
    pub fn distance(&self, x: i32, z: i32) -> f32 {
        let dx = ((x - self.x).abs() - self.half[0]).max(0) as f32;
        let dz = ((z - self.z).abs() - self.half[1]).max(0) as f32;
        (dx * dx + dz * dz).sqrt()
    }

    pub fn contains(&self, x: i32, z: i32) -> bool {
        (x - self.x).abs() <= self.half[0] && (z - self.z).abs() <= self.half[1]
    }

    /// The radius of a circle around the whole place.
    pub fn reach(&self) -> i32 {
        ((self.half[0] * self.half[0] + self.half[1] * self.half[1]) as f32).sqrt().ceil() as i32
    }
}

/// A place once built: its blocks, and where its first cell lies in the world.
pub struct Built {
    pub canvas: Canvas,
    pub origin: [i32; 3],
}

impl Built {
    pub fn world(&self, m: &Mark) -> [i32; 3] {
        [self.origin[0] + m.x, self.origin[1] + m.y, self.origin[2] + m.z]
    }
}

/// A mark of a place, in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldMark {
    pub site: u16,
    pub kind: MarkKind,
    pub pos: [i32; 3],
}

const GRID: i32 = 64;

/// The land is worked out by squares of this many blocks a side, kept for the whole map, the
/// wall and its foot included.
const TILE: i32 = 64;
const TILES: i32 = t::HALF / TILE + 1;
/// How far around a square the land is read to smooth it: further than the foot of the highest
/// cliff, so that two squares side by side agree on their border.
const SMOOTH_REACH: i32 = 64;
/// The land as drawn is kept in fractions of a block, with one bit more: whether it is held.
const RAW_UNIT: f32 = 32.0;

/// One value per column of each square, worked out the first time one of them is asked for.
type Tiles = Vec<OnceLock<Vec<i16>>>;

fn no_tiles() -> Tiles {
    (0..(TILES * 2) * (TILES * 2)).map(|_| OnceLock::new()).collect()
}

/// The tile a column belongs to and its place in it; nothing outside the map.
fn tile_of(x: i32, z: i32) -> Option<(usize, usize)> {
    let (cx, cz) = (x.div_euclid(TILE) + TILES, z.div_euclid(TILE) + TILES);
    let side = TILES * 2;
    ((0..side).contains(&cx) && (0..side).contains(&cz))
        .then(|| ((cx * side + cz) as usize, (x.rem_euclid(TILE) * TILE + z.rem_euclid(TILE)) as usize))
}

/// Lowers every free cell of a square `side` wide to one block above its lowest neighbour.
/// A `held` cell keeps its height; the others follow it.
fn lower_to_steps(cells: &mut [f32], held: &[bool], side: usize) {
    // Twice both ways: held cells make detours, which one round would miss.
    for _ in 0..2 {
        for i in 0..side * side {
            if !held[i] {
                let (a, b) = (i / side, i % side);
                if a > 0 { cells[i] = cells[i].min(cells[i - side] + 1.0) }
                if b > 0 { cells[i] = cells[i].min(cells[i - 1] + 1.0) }
            }
        }
        for i in (0..side * side).rev() {
            if !held[i] {
                let (a, b) = (i / side, i % side);
                if a + 1 < side { cells[i] = cells[i].min(cells[i + side] + 1.0) }
                if b + 1 < side { cells[i] = cells[i].min(cells[i + 1] + 1.0) }
            }
        }
    }
}

/// [`lower_to_steps`] the other way up: raises the hollows.
fn raise_to_steps(cells: &mut [f32], held: &[bool], side: usize) {
    cells.iter_mut().for_each(|h| *h = -*h);
    lower_to_steps(cells, held, side);
    cells.iter_mut().for_each(|h| *h = -*h);
}

/// Gives a square of land steps of one block at most: cliffs are cut above and filled below by
/// the same amount. The `held` cells do not move, and the land comes to meet them.
fn walkable(land: &mut [f32], held: &[bool], side: usize) {
    let bound = |none: f32| -> Vec<f32> { land.iter().zip(held).map(|(&h, &held)| if held { h } else { none }).collect() };
    let (mut above, mut below) = (bound(f32::INFINITY), bound(f32::NEG_INFINITY));
    lower_to_steps(&mut above, held, side);
    raise_to_steps(&mut below, held, side);
    for i in 0..land.len() {
        if !held[i] {
            land[i] = if below[i] > above[i] { (below[i] + above[i]) / 2.0 } else { land[i].clamp(below[i], above[i]) };
        }
    }
    let (mut low, mut high) = (land.to_vec(), land.to_vec());
    lower_to_steps(&mut low, held, side);
    raise_to_steps(&mut high, held, side);
    for i in 0..land.len() {
        if !held[i] {
            land[i] = (low[i] + high[i]) / 2.0;
        }
    }
}

/// Everything one cycle's seed decides.
pub struct Plan {
    pub seed: i64,
    pub layout: Layout,
    pub sites: Vec<Site>,
    grid: HashMap<(i32, i32), Vec<u16>>,
    built: Vec<OnceLock<Arc<Built>>>,
    /// The land as the relief draws it, and as one walks on it.
    raw: Tiles,
    land: Tiles,
    /// Where a player may land: quiet ground, far from every place.
    pub landings: Vec<[i32; 2]>,
}

/// How far the land of a wonder reaches, for the places that must keep away from it.
fn wonder_reach(biome: u8) -> f32 {
    match biome {
        t::GROVE => 80.0,
        t::SALT => 100.0,
        t::MARSH => 112.0,
        t::OCHRE => shape::PIT_RADIUS + 60.0,
        t::PEAKS => 235.0,
        t::ASH => shape::VOLCANO_RADIUS + 36.0,
        _ => shape::CRATER_RADIUS + 52.0,
    }
}

impl Plan {
    /// The plan of `seed`, built once and kept for the last few seeds.
    pub fn get(seed: i64) -> Arc<Plan> {
        thread_local! {
            static LAST: std::cell::RefCell<Option<Arc<Plan>>> = const { std::cell::RefCell::new(None) };
        }
        if let Some(plan) = LAST.with(|last| last.borrow().as_ref().filter(|p| p.seed == seed).cloned()) {
            return plan;
        }
        static CACHE: Mutex<Vec<Arc<Plan>>> = Mutex::new(Vec::new());
        let plan = {
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(plan) = cache.iter().find(|p| p.seed == seed) {
                plan.clone()
            } else {
                let plan = Arc::new(Plan::new(seed));
                if cache.len() >= 3 {
                    cache.remove(0);
                }
                cache.push(plan.clone());
                plan
            }
        };
        LAST.with(|last| *last.borrow_mut() = Some(plan.clone()));
        plan
    }

    pub fn new(seed: i64) -> Self {
        let layout = Layout::new(seed);
        let mut rng = Rng::new(layout.seed ^ 0x9_1A_CE);
        let mut sites: Vec<Site> = Vec::new();
        let add = |sites: &mut Vec<Site>, kind: SiteKind, x: i32, z: i32, level: i32, biome: u8, quarter: u8| {
            let [sx, sz] = kind.footprint();
            let half = if quarter.is_multiple_of(2) { [sx / 2, sz / 2] } else { [sz / 2, sx / 2] };
            let pad = match kind {
                // The station of the pit stands on the rim, which it levels like any building.
                SiteKind::Wonder { biome: t::OCHRE, part: 1 } => half,
                SiteKind::Wonder { .. } => [0, 0],
                SiteKind::Cave => [6, 6],
                SiteKind::Mine => [10, 10],
                SiteKind::Bunker => [8, 8],
                _ => half,
            };
            sites.push(Site { id: sites.len() as u16, kind, x, z, level, half, pad, biome, quarter });
        };

        // The wonders first: the land is already shaped for them.
        for w in layout.wonders {
            let part = |part: u8| SiteKind::Wonder { biome: w.biome, part };
            match w.biome {
                t::GROVE => add(&mut sites, part(0), w.x, w.z, shape::TREE_LEVEL, w.biome, w.quarter),
                t::SALT => add(&mut sites, part(0), w.x, w.z, shape::SHIP_LEVEL, w.biome, w.quarter),
                t::MARSH => add(&mut sites, part(0), w.x, w.z, shape::CITY_LEVEL, w.biome, w.quarter),
                t::OCHRE => {
                    add(&mut sites, part(0), w.x, w.z, shape::PIT_FLOOR, w.biome, w.quarter);
                    // The station of the pit stands on its rim, where the road starts: due east.
                    add(&mut sites, part(1), w.x + shape::PIT_RADIUS as i32 + 12, w.z + 16, shape::PIT_LEVEL, w.biome, 0);
                }
                // The bridge is built along `x`: a quarter turn when the canyon runs that way.
                t::PEAKS => add(&mut sites, part(0), w.x, w.z, shape::BRIDGE_LEVEL, w.biome, u8::from(w.along_x)),
                t::ASH => add(&mut sites, part(0), w.x, w.z, shape::VOLCANO_FLOOR, w.biome, w.quarter),
                _ => add(&mut sites, part(0), w.x, w.z, shape::CRATER_LEVEL - shape::CRATER_DEPTH, w.biome, w.quarter),
            }
        }
        let wonders = sites.len();

        // Then the places between them, on a loose grid so that the map is evenly full.
        const CELL: i32 = 76;
        let cells = (t::HALF - 70) / CELL;
        let mut spots: Vec<[i32; 2]> = Vec::new();
        // Two rounds: the second, half a cell aside, fills what the first could not place.
        for round in 0..2 {
            let start = spots.len();
            let shift = round * CELL / 2;
            for cx in -cells..cells {
                for cz in -cells..cells {
                    spots.push([cx * CELL + shift + rng.range(12, CELL - 12), cz * CELL + shift + rng.range(12, CELL - 12)]);
                }
            }
            for i in (start + 1..spots.len()).rev() {
                spots.swap(i, start + rng.below((i - start) as u32 + 1) as usize);
            }
        }
        // How many of each kind a map holds, and how much each biome wants it.
        //                                        grove salt peaks marsh ochre ash impact
        let mut wanted: [(SiteKind, u32, [u32; 7]); 10] = [
            (SiteKind::Relay, 12, [3, 3, 2, 3, 3, 2, 2]),
            (SiteKind::Cave, 10, [2, 2, 3, 1, 3, 3, 2]),
            (SiteKind::Mine, 8, [2, 1, 3, 1, 3, 2, 0]),
            (SiteKind::Crevasse, 8, [1, 2, 2, 0, 2, 3, 3]),
            (SiteKind::Camp, 10, [3, 2, 2, 2, 2, 2, 2]),
            (SiteKind::Tower, 8, [2, 2, 3, 2, 2, 2, 2]),
            (SiteKind::Farm, 8, [5, 1, 0, 3, 2, 0, 0]),
            (SiteKind::Shrine, 7, [2, 2, 2, 2, 2, 2, 3]),
            (SiteKind::Wreck, 6, [1, 4, 1, 1, 2, 1, 4]),
            (SiteKind::Bunker, 5, [0, 0, 3, 0, 1, 3, 3]),
        ];
        for [x, z] in spots {
            let biome = layout.biome(x, z);
            let total: u32 = wanted.iter().filter(|w| w.1 > 0).map(|w| w.2[biome as usize] * w.1).sum();
            if total == 0 {
                continue;
            }
            let mut roll = rng.below(total);
            let mut choice = 0;
            for (i, w) in wanted.iter().enumerate() {
                let weight = if w.1 > 0 { w.2[biome as usize] * w.1 } else { 0 };
                if roll < weight {
                    choice = i;
                    break;
                }
                roll -= weight;
            }
            let kind = wanted[choice].0;
            let quarter = rng.below(4) as u8;
            let [sx, sz] = kind.footprint();
            let half = if quarter.is_multiple_of(2) { [sx / 2, sz / 2] } else { [sz / 2, sx / 2] };
            let reach = ((half[0] * half[0] + half[1] * half[1]) as f32).sqrt();
            // Away from the wonders, the wall and the other places.
            if x.abs().max(z.abs()) + reach as i32 > t::HALF - t::RIM - 12 {
                continue;
            }
            if layout.wonders.iter().any(|w| {
                let (dx, dz) = ((x - w.x) as f32, (z - w.z) as f32);
                (dx * dx + dz * dz).sqrt() < wonder_reach(w.biome) + reach
            }) {
                continue;
            }
            if sites[wonders..].iter().any(|s| {
                let (dx, dz) = ((x - s.x) as f32, (z - s.z) as f32);
                (dx * dx + dz * dz).sqrt() < reach + s.reach() as f32 + 34.0
            }) {
                continue;
            }
            // On ground that is dry and even enough: the land is levelled, not rebuilt.
            let centre = layout.ground(x, z);
            let mut low = centre;
            let mut high = centre;
            let mut same_biome = true;
            for (ox, oz) in [(-1, -1), (1, -1), (-1, 1), (1, 1), (0, -1), (0, 1), (-1, 0), (1, 0)] {
                let (px, pz) = (x + ox * half[0], z + oz * half[1]);
                let h = layout.ground(px, pz);
                low = low.min(h);
                high = high.max(h);
                same_biome &= layout.biome(px, pz) == biome;
            }
            let level = (centre.round() as i32).max(t::SEA + 2);
            let lava = biome == t::ASH && low < (t::LAVA_SEA + 2) as f32;
            let uneven = if kind.buried() { level as f32 - low > 3.0 || high - level as f32 > 22.0 } else { high - low > 11.0 };
            if !same_biome || lava || uneven || low < (t::SEA - 3) as f32 {
                continue;
            }
            add(&mut sites, kind, x, z, level, biome, quarter);
            wanted[choice].1 -= 1;
        }

        let mut grid: HashMap<(i32, i32), Vec<u16>> = HashMap::new();
        for s in &sites {
            let r = s.half[0].max(s.pad[0]) + 16;
            let rz = s.half[1].max(s.pad[1]) + 16;
            for gx in (s.x - r).div_euclid(GRID)..=(s.x + r).div_euclid(GRID) {
                for gz in (s.z - rz).div_euclid(GRID)..=(s.z + rz).div_euclid(GRID) {
                    grid.entry((gx, gz)).or_default().push(s.id);
                }
            }
        }
        let built = sites.iter().map(|_| OnceLock::new()).collect();
        let mut plan = Self { seed, layout, sites, grid, built, raw: no_tiles(), land: no_tiles(), landings: Vec::new() };

        // Landings: quiet biomes, dry even ground, and nothing built within sight.
        let mut landings = Vec::new();
        for x in (-(t::HALF - 90)..=(t::HALF - 90)).step_by(32) {
            for z in (-(t::HALF - 90)..=(t::HALF - 90)).step_by(32) {
                let (x, z) = (x + rng.range(-10, 10), z + rng.range(-10, 10));
                if !plan.is_quiet_landing(x, z) {
                    continue;
                }
                landings.push([x, z]);
            }
        }
        plan.landings = landings;
        plan
    }

    /// How far a landing keeps from every place and wonder, in blocks.
    pub const LANDING_CLEARANCE: f32 = 60.0;

    fn is_quiet_landing(&self, x: i32, z: i32) -> bool {
        let biome = self.layout.biome(x, z);
        if matches!(biome, t::PEAKS | t::ASH | t::IMPACT) {
            return false;
        }
        let h = self.layout.ground(x, z);
        if h < (t::SEA + 1) as f32 {
            return false;
        }
        for (ox, oz) in [(4, 0), (-4, 0), (0, 4), (0, -4)] {
            if (self.layout.ground(x + ox, z + oz) - h).abs() > 3.0 {
                return false;
            }
        }
        if self.layout.wonders.iter().any(|w| {
            let (dx, dz) = ((x - w.x) as f32, (z - w.z) as f32);
            (dx * dx + dz * dz).sqrt() < wonder_reach(w.biome) + Self::LANDING_CLEARANCE
        }) {
            return false;
        }
        !self.sites.iter().any(|s| !s.kind.is_wonder() && s.distance(x, z) < Self::LANDING_CLEARANCE)
    }

    /// The places whose land or blocks may reach a column.
    pub fn sites_near(&self, x: i32, z: i32) -> impl Iterator<Item = &Site> {
        self.grid
            .get(&(x.div_euclid(GRID), z.div_euclid(GRID)))
            .into_iter()
            .flatten()
            .map(|&id| &self.sites[id as usize])
    }

    /// The top block of the ground of a column, places included. The Wild gives no block to
    /// place and none to break: outside the cliffs of the wonders, the ground never steps by more than one
    /// block, so that a player walks everywhere without a jump they cannot make.
    pub fn height(&self, x: i32, z: i32) -> i32 {
        let Some((tile, at)) = tile_of(x, z) else {
            return self.drawn(x, z).round() as i32;
        };
        i32::from(self.land[tile].get_or_init(|| self.smooth_tile(x.div_euclid(TILE) * TILE, z.div_euclid(TILE) * TILE))[at])
    }

    /// How steep the land was drawn at a column, in blocks: a slope made gentle for walking
    /// still shows the rock of its cliff.
    pub fn steepness(&self, x: i32, z: i32) -> i32 {
        let h = self.raw(x, z).0;
        let low = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().map(|(ox, oz)| self.raw(x + ox, z + oz).0).fold(h, f32::min);
        let moved = (h - self.height(x, z) as f32).abs();
        ((h - low).max(moved + 1.0)).round() as i32
    }

    /// Whether a column stays as drawn: the cliffs of the wonders, the land under a place, and
    /// the wall that closes the map.
    fn held(&self, x: i32, z: i32) -> bool {
        x.abs().max(z.abs()) > t::HALF - t::RIM
            || self.layout.keeps_its_cliff(x, z)
            || self.sites_near(x, z).any(|s| {
                let half = if s.kind.is_wonder() { s.half } else { s.pad };
                half != [0, 0] && (x - s.x).abs() <= half[0] + 1 && (z - s.z).abs() <= half[1] + 1
            })
    }

    /// The ground of a column as drawn, and whether it is [`Plan::held`].
    fn raw(&self, x: i32, z: i32) -> (f32, bool) {
        let Some((tile, at)) = tile_of(x, z) else {
            return (self.drawn(x, z), true);
        };
        let tile = self.raw[tile].get_or_init(|| {
            let (bx, bz) = (x.div_euclid(TILE) * TILE, z.div_euclid(TILE) * TILE);
            (0..TILE * TILE)
                .map(|i| (bx + i / TILE, bz + i % TILE))
                .map(|(x, z)| (self.drawn(x, z) * RAW_UNIT).round() as i16 * 2 + i16::from(self.held(x, z)))
                .collect()
        });
        (f32::from(tile[at] >> 1) / RAW_UNIT, tile[at] & 1 == 1)
    }

    /// The land of the square that starts at a column, as one walks on it.
    fn smooth_tile(&self, x: i32, z: i32) -> Vec<i16> {
        const SIDE: usize = (SMOOTH_REACH * 2 + TILE) as usize;
        let column = |i: usize| (x - SMOOTH_REACH + (i / SIDE) as i32, z - SMOOTH_REACH + (i % SIDE) as i32);
        let (mut land, held): (Vec<f32>, Vec<bool>) = (0..SIDE * SIDE).map(|i| self.raw(column(i).0, column(i).1)).unzip();
        walkable(&mut land, &held, SIDE);
        let (start, tile) = (SMOOTH_REACH as usize, TILE as usize);
        (0..tile * tile).map(|i| land[(start + i / tile) * SIDE + start + i % tile].round() as i16).collect()
    }

    /// The ground of a column as the relief draws it, levelled around the places.
    fn drawn(&self, x: i32, z: i32) -> f32 {
        let mut h = self.layout.ground(x, z);
        for s in self.sites_near(x, z) {
            if s.pad == [0, 0] {
                continue;
            }
            let dx = ((x - s.x).abs() - s.pad[0] - 1).max(0) as f32;
            let dz = ((z - s.z).abs() - s.pad[1] - 1).max(0) as f32;
            let d = (dx * dx + dz * dz).sqrt();
            if d < 12.0 {
                let level = s.level as f32;
                h = if d <= 0.0 { level } else { level + (h - level) * (d / 12.0) * (d / 12.0) };
            }
        }
        h
    }

    pub fn biome(&self, x: i32, z: i32) -> u8 {
        self.layout.biome(x, z)
    }

    /// The place a column belongs to, if it is inside one.
    pub fn site_at(&self, x: i32, z: i32) -> Option<&Site> {
        self.sites_near(x, z).find(|s| s.contains(x, z))
    }

    /// The nearest place of a column that `keep` accepts, with its distance in blocks.
    pub fn nearest(&self, x: i32, z: i32, keep: impl Fn(&Site) -> bool) -> Option<(&Site, f32)> {
        self.sites
            .iter()
            .filter(|s| keep(s))
            .map(|s| (s, (((x - s.x) as f32).powi(2) + ((z - s.z) as f32).powi(2)).sqrt()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The blocks of a place, built the first time they are asked for.
    pub fn built(&self, id: u16) -> Arc<Built> {
        self.built[id as usize]
            .get_or_init(|| {
                let site = &self.sites[id as usize];
                let seed = k::mix(self.layout.seed ^ (u64::from(id) << 20) ^ 0xB0_17);
                let canvas = crate::wilds_sites::build(site, seed, &|x, z| self.height(x, z));
                let [sx, sz] = site.kind.footprint();
                debug_assert_eq!([canvas.sx, canvas.sz], [sx, sz], "{:?} is not built at its footprint", site.kind);
                let canvas = canvas.turned(site.quarter);
                let origin = [site.x - canvas.sx / 2, site.level + 1 - canvas.ground, site.z - canvas.sz / 2];
                Arc::new(Built { canvas, origin })
            })
            .clone()
    }

    /// The marks of a place, in the world.
    pub fn marks(&self, id: u16) -> Vec<WorldMark> {
        let built = self.built(id);
        built.canvas.marks.iter().map(|m| WorldMark { site: id, kind: m.kind, pos: built.world(m) }).collect()
    }

    /// Where a comet called with a Comet Beacon falls, and its caller with it: flat ground of the
    /// Impact Field, outside the crater and every place. The same during a whole cycle.
    pub fn comet_landing(&self) -> [i32; 3] {
        let w = self.layout.wonders[t::IMPACT as usize];
        let mut best = [w.x, w.z];
        'search: for ring in 0..6 {
            let radius = shape::CRATER_RADIUS + 46.0 + 14.0 * ring as f32;
            for step in 0..24 {
                // Start on the side that faces the middle of the map, where players come from.
                let home = (-(w.z as f32)).atan2(-(w.x as f32));
                let angle = home + (step as f32 * 0.26) * if step % 2 == 0 { 1.0 } else { -1.0 };
                let (x, z) = (w.x + (angle.cos() * radius) as i32, w.z + (angle.sin() * radius) as i32);
                if x.abs() > t::HALF - 40 || z.abs() > t::HALF - 40 {
                    continue;
                }
                let h = self.layout.ground(x, z);
                let flat = [(6, 0), (-6, 0), (0, 6), (0, -6)].iter().all(|(ox, oz)| (self.layout.ground(x + ox, z + oz) - h).abs() <= 3.0);
                let free = !self.sites.iter().any(|s| s.distance(x, z) < 24.0);
                if ring == 0 && step == 0 {
                    best = [x, z];
                }
                if flat && free && h > t::SEA as f32 && self.layout.biome(x, z) == t::IMPACT {
                    best = [x, z];
                    break 'search;
                }
            }
        }
        [best[0], self.height(best[0], best[1]) + 1, best[1]]
    }

    /// The landing of `biome`, when it has one: its column and the block to stand on. Always
    /// the same one for the same map.
    pub fn landing_in(&self, biome: u8) -> Option<[i32; 3]> {
        let [x, z] = *self.landings.iter().find(|[x, z]| self.biome(*x, *z) == biome)?;
        Some([x, self.height(x, z) + 1, z])
    }

    /// How far apart two landings of the same player are, as long as the map allows it.
    pub const LANDING_SPREAD: f32 = 220.0;

    /// The column of a landing for `roll`, for a player who already had the landings `seen` in
    /// this cycle, the last one at the end: a new one, far from all of those and in another
    /// biome than the last. What cannot be had is given up in that order: far from all of them,
    /// another biome, far from the last one. A plain draw came back to the same spots within a
    /// few entries. Nothing once every landing was seen.
    pub fn fresh_landing(&self, roll: u64, seen: &[[i32; 2]]) -> Option<[i32; 2]> {
        let away = |a: &[i32; 2], b: &[i32; 2]| ((a[0] - b[0]) as f32).hypot((a[1] - b[1]) as f32) >= Self::LANDING_SPREAD;
        let new: Vec<[i32; 2]> = self.landings.iter().filter(|l| !seen.contains(l)).copied().collect();
        let Some(last) = seen.last() else {
            return new.get((roll % new.len().max(1) as u64) as usize).copied();
        };
        let elsewhere = |l: &[i32; 2]| self.biome(l[0], l[1]) != self.biome(last[0], last[1]);
        let tests: [&dyn Fn(&[i32; 2]) -> bool; 4] = [
            &|l| elsewhere(l) && seen.iter().all(|s| away(l, s)),
            &|l| elsewhere(l) && away(l, last),
            &|l| away(l, last),
            &|_| true,
        ];
        tests.iter().find_map(|fits| {
            let fitting: Vec<&[i32; 2]> = new.iter().filter(|l| fits(l)).collect();
            fitting.get((roll % fitting.len().max(1) as u64) as usize).map(|l| **l)
        })
    }

    /// A landing for `roll`: its column and the block to stand on.
    pub fn landing(&self, roll: u64) -> [i32; 3] {
        if self.landings.is_empty() {
            let w = self.layout.wonders[t::GROVE as usize];
            return [w.x + 44, self.height(w.x + 44, w.z) + 1, w.z];
        }
        let [x, z] = self.landings[(roll % self.landings.len() as u64) as usize];
        [x, self.height(x, z) + 1, z]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws the map of a cycle from above, with its places, to look at what a seed gives:
    /// `WILDS_MAP_OUT=/tmp/wild.bmp WILDS_MAP_SEED=3 cargo test ... -- --ignored draw_the_map`.
    /// Wonders are red, return relays green, farms pink, mines brown, caves black, crevasses
    /// purple, the rest orange; the white dots are the landings.
    #[test]
    #[ignore = "draws a picture: run it by hand"]
    fn draw_the_map() {
        use crate::wilds_terrain::{ASH, HALF, IMPACT, LAVA_SEA, SEA};
        let seed: i64 = std::env::var("WILDS_MAP_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let out = std::env::var("WILDS_MAP_OUT").unwrap_or_else(|_| "wilds_map.bmp".into());
        let plan = Plan::new(seed);
        let step = 2;
        let n = (2 * HALF / step) as usize;
        let height = |i: usize, j: usize| plan.height(-HALF + i as i32 * step, -HALF + j as i32 * step) as f32;
        let mut img = vec![0u8; n * n * 3];
        let mut paint = |i: usize, j: usize, rgb: u32, light: f32| {
            for (c, shift) in [16u32, 8, 0].into_iter().enumerate() {
                img[(j * n + i) * 3 + c] = (((rgb >> shift) & 255) as f32 * light).clamp(0.0, 255.0) as u8;
            }
        };
        for j in 0..n {
            for i in 0..n {
                let (x, z) = (-HALF + i as i32 * step, -HALF + j as i32 * step);
                let h = height(i, j);
                let slope = height(i + 1, j + 1) - h;
                let biome = plan.layout.biome(x, z);
                let soil = plan.layout.soil(biome, x, z, h.round() as i32, (slope.abs() * 1.5) as i32);
                let dry = biome == ASH || biome == IMPACT;
                let (rgb, light) = if (h.round() as i32) < SEA && !dry {
                    (0x3f76e4, 0.9 - (SEA as f32 - h) * 0.05)
                } else if (h.round() as i32) < LAVA_SEA && biome == ASH {
                    (0xff7a10, 1.0)
                } else {
                    (crate::wilds_kit::SPECS[usize::from(soil.top)].rgb, 0.55 + (h - 60.0) / 180.0 - slope * 0.09)
                };
                paint(i, j, rgb, light.clamp(0.25, 1.5));
            }
        }
        let mut dot = |x: i32, z: i32, r: i32, rgb: u32| {
            for (dx, dz) in (-r..=r).flat_map(|dx| (-r..=r).map(move |dz| (dx, dz))) {
                let (i, j) = ((x + HALF) / step + dx, (z + HALF) / step + dz);
                if (0..n as i32).contains(&i) && (0..n as i32).contains(&j) {
                    paint(i as usize, j as usize, rgb, 1.0);
                }
            }
        };
        for landing in &plan.landings {
            dot(landing[0], landing[1], 0, 0xffffff);
        }
        for site in &plan.sites {
            let rgb = match site.kind {
                SiteKind::Wonder { .. } => 0xff0000,
                SiteKind::Relay => 0x00ffa0,
                SiteKind::Farm => 0xff69b4,
                SiteKind::Mine => 0x965a1e,
                SiteKind::Cave => 0x202020,
                SiteKind::Crevasse => 0x7800a0,
                _ => 0xff8c00,
            };
            dot(site.x, site.z, if site.kind.is_wonder() { 4 } else { 2 }, rgb);
        }
        // A 24-bit picture, rows from the top.
        let row = (n * 3).div_ceil(4) * 4;
        let mut file = Vec::with_capacity(54 + row * n);
        file.extend_from_slice(b"BM");
        file.extend_from_slice(&((54 + row * n) as u32).to_le_bytes());
        file.extend_from_slice(&[0; 4]);
        file.extend_from_slice(&54u32.to_le_bytes());
        file.extend_from_slice(&40u32.to_le_bytes());
        file.extend_from_slice(&(n as i32).to_le_bytes());
        file.extend_from_slice(&(-(n as i32)).to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&24u16.to_le_bytes());
        file.extend_from_slice(&[0; 24]);
        for line in img.chunks(n * 3) {
            for px in line.chunks(3) {
                file.extend_from_slice(&[px[2], px[1], px[0]]);
            }
            file.extend(std::iter::repeat_n(0u8, row - n * 3));
        }
        std::fs::write(&out, file).unwrap();
        // Where each place stands, to walk to it in a test game.
        // With `WILDS_MAP_MARKS=1`, what stands in each place too: chests, levers, tablets...
        let detail = std::env::var("WILDS_MAP_MARKS").is_ok();
        for site in &plan.sites {
            println!("{:<18} x {:>5} y {:>3} z {:>5}  biome {}", site.kind.name(), site.x, site.level + 1, site.z, site.biome);
            if detail {
                for mark in plan.marks(site.id) {
                    if !matches!(mark.kind, MarkKind::Gate { .. }) {
                        println!("    {:?} at {} {} {}", mark.kind, mark.pos[0], mark.pos[1], mark.pos[2]);
                    }
                }
            }
        }
        println!("{} places, {} landings -> {out}", plan.sites.len(), plan.landings.len());
    }

    #[test]
    fn a_map_is_full_of_places_that_keep_apart() {
        for seed in [1i64, 2, 3, 77, 9001] {
            let plan = Plan::new(seed);
            let count = |kind: SiteKind| plan.sites.iter().filter(|s| s.kind == kind).count();
            assert!(plan.sites.len() >= 70, "seed {seed}: only {} places", plan.sites.len());
            for kind in [SiteKind::Relay, SiteKind::Cave, SiteKind::Mine, SiteKind::Crevasse, SiteKind::Camp, SiteKind::Tower, SiteKind::Farm, SiteKind::Shrine, SiteKind::Wreck, SiteKind::Bunker] {
                assert!(count(kind) >= 4, "seed {seed}: {} {kind:?}", count(kind));
            }
            for a in &plan.sites {
                assert!(a.x.abs().max(a.z.abs()) + a.reach() < t::HALF - 20 || a.kind.is_wonder(), "{a:?} reaches the wall");
                for b in &plan.sites {
                    if a.id < b.id && !(a.kind.is_wonder() && b.kind.is_wonder()) {
                        let d = (((a.x - b.x) as f32).powi(2) + ((a.z - b.z) as f32).powi(2)).sqrt();
                        assert!(d > (a.reach() + b.reach()) as f32, "seed {seed}: {a:?} and {b:?} overlap");
                    }
                }
            }
        }
    }

    /// Nothing can be placed or broken in the Wild: a step of two blocks is a wall.
    #[test]
    fn the_ground_never_steps_by_more_than_one_block_outside_the_cliffs_of_the_wonders() {
        for seed in [1i64, 9001] {
            let plan = Plan::new(seed);
            let edge = t::HALF - t::RIM - 1;
            let mut columns = 0;
            for x in (-edge..edge).step_by(3) {
                for z in -edge..edge {
                    let h = plan.height(x, z);
                    for (nx, nz) in [(x + 1, z), (x, z + 1)] {
                        let step = (plan.height(nx, nz) - h).abs();
                        let cliff = |x: i32, z: i32| plan.sites_near(x, z).any(|s| s.kind.is_wonder() && s.contains(x, z)) || plan.layout.keeps_its_cliff(x, z);
                        // The breach of the volcano meets the wall of its crater.
                        let volcano = plan.layout.wonders[t::ASH as usize];
                        let near_volcano = ((x - volcano.x) as f32).hypot((z - volcano.z) as f32) < shape::VOLCANO_RADIUS;
                        assert!(step <= 1 || cliff(x, z) || cliff(nx, nz) || near_volcano, "seed {seed}: a step of {step} at {x} {z}");
                    }
                    columns += 1;
                }
            }
            assert!(columns > 700_000);
        }
    }

    #[test]
    fn a_player_lands_on_quiet_ground_far_from_every_place() {
        for seed in [1i64, 2, 3, 77, 9001] {
            let plan = Plan::new(seed);
            assert!(plan.landings.len() >= 25, "seed {seed}: {} landings", plan.landings.len());
            for roll in 0..200u64 {
                let [x, y, z] = plan.landing(roll * 7919);
                assert!(matches!(plan.biome(x, z), t::GROVE | t::SALT | t::MARSH | t::OCHRE), "seed {seed}: landing in a dangerous biome");
                assert!(y > t::SEA + 1, "seed {seed}: landing in water");
                for s in &plan.sites {
                    if !s.kind.is_wonder() {
                        assert!(s.distance(x, z) >= Plan::LANDING_CLEARANCE, "seed {seed}: landing {x},{z} next to {s:?}");
                    }
                }
            }
        }
    }

    /// The same player never lands twice in the same place of a cycle while others are left,
    /// and two entries in a row are far apart, in two biomes.
    #[test]
    fn a_player_never_lands_twice_in_the_same_place() {
        for seed in [1i64, 2, 3, 77, 9001] {
            let plan = Plan::new(seed);
            let mut seen: Vec<[i32; 2]> = Vec::new();
            for entry in 0..plan.landings.len() as u64 {
                let at = plan.fresh_landing(k::mix(entry ^ seed as u64), &seen).expect("a landing is left");
                assert!(!seen.contains(&at), "seed {seed}: landed twice at {at:?}");
                if let Some(last) = seen.last()
                    && entry < 12
                {
                    let d = ((at[0] - last[0]) as f32).hypot((at[1] - last[1]) as f32);
                    assert!(d >= Plan::LANDING_SPREAD, "seed {seed}: entry {entry} only {d} blocks from the last");
                    assert_ne!(plan.biome(at[0], at[1]), plan.biome(last[0], last[1]), "seed {seed}: entry {entry}");
                }
                seen.push(at);
            }
            assert_eq!(plan.fresh_landing(5, &seen), None, "every landing was seen");
        }
    }

    /// The map of the biomes the other crates read is the plan's own, and every biome gives a
    /// way back in: its landing when it is a quiet one, a quiet biome's landing otherwise.
    #[test]
    fn the_shared_biome_map_is_the_plans_and_every_biome_gives_a_way_back() {
        for seed in [3i64, 9001] {
            let plan = Plan::get(seed);
            for x in (-760..=760).step_by(95) {
                for z in (-760..=760).step_by(95) {
                    let shared = horizon_baf2_proto::wilds_biome_index_at(x, z, seed);
                    assert_eq!(plan.biome(x, z), shared, "seed {seed}: {x} {z}");
                }
            }
            for biome in 0..7u8 {
                let (pos, ground) = crate::wilds_world::wilds_anchor_landing_pos(biome, seed);
                let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
                let lands_in = plan.biome(x, z);
                assert!(matches!(lands_in, t::GROVE | t::SALT | t::MARSH | t::OCHRE), "seed {seed}: biome {biome} lands in {lands_in}");
                if plan.landing_in(biome).is_some() {
                    assert_eq!(lands_in, biome, "seed {seed}");
                }
                assert_eq!(ground, plan.height(x, z), "seed {seed}: biome {biome}");
                assert_eq!(pos[1], f64::from(ground + 1), "seed {seed}: biome {biome}");
                assert_eq!((pos, ground), crate::wilds_world::wilds_anchor_landing_pos(biome, seed), "seed {seed}");
            }
            for quiet in [t::GROVE, t::SALT, t::MARSH, t::OCHRE] {
                assert!(plan.landing_in(quiet).is_some(), "seed {seed}: no landing in quiet biome {quiet}");
            }
        }
    }

    #[test]
    fn the_land_is_level_under_a_place_and_the_same_seed_gives_the_same_plan() {
        let plan = Plan::new(5);
        let again = Plan::new(5);
        assert_eq!(plan.sites.len(), again.sites.len());
        for (a, b) in plan.sites.iter().zip(&again.sites) {
            assert_eq!((a.kind, a.x, a.z, a.level, a.quarter), (b.kind, b.x, b.z, b.level, b.quarter));
        }
        for s in plan.sites.iter().filter(|s| !s.kind.is_wonder()) {
            for (ox, oz) in [(0, 0), (-1, -1), (1, 1), (1, -1), (-1, 1)] {
                assert_eq!(plan.height(s.x + ox * s.pad[0], s.z + oz * s.pad[1]), s.level, "{s:?}");
            }
        }
    }
}
