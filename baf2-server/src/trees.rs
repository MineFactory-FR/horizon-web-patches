//! Real trees: felling, fast leaf decay, automatic replanting, sapling growth and the
//! Tree Cutter's real cuts.
//!
//! Wood is a resource the island grows, never one a machine invents:
//! - breaking the last log of a tree replants a sapling on its stump;
//! - leaves that lose their trunk decay within two seconds and drop saplings, apples and sticks;
//! - a sapling grows back into a tree in [`GROW_TICKS_BASE`]..+[`GROW_TICKS_JITTER`] ticks;
//! - a Tree Cutter removes the real logs of the tree behind it, one per cut.
//!
//! The rules are pure functions over [`TreeWorld`], so they are unit-tested without a server;
//! the bottom of the file applies them to a live level.

use mod_api::{BlockUpdateFlags, Host, LevelRef, ServerHost};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

/// Wood families the tree rules know, as the name between `minecraft:` and `_log`.
pub const WOODS: &[&str] = &[
    "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "cherry",
];

/// A sapling becomes a tree after this many ticks (45 s) plus a per-position jitter.
pub const GROW_TICKS_BASE: u64 = 900;
/// Upper bound of the per-position jitter added to [`GROW_TICKS_BASE`] (15 s), so a grove
/// never pops in on the same tick.
pub const GROW_TICKS_JITTER: u64 = 300;
/// A sapling with no room to grow tries again after this many ticks (10 s).
pub const GROW_RETRY_TICKS: u64 = 200;
/// A leaf survives while a log is at most this many leaf-to-leaf steps away.
pub const LEAF_SUPPORT_STEPS: u32 = 4;
/// Orphaned leaves fall between these two delays, so a canopy crumbles instead of blinking out.
pub const LEAF_DECAY_MIN_TICKS: u64 = 6;
pub const LEAF_DECAY_SPREAD_TICKS: u64 = 30;
/// Drop chances of one decayed leaf, in thousandths.
pub const LEAF_SAPLING_PER_MILLE: u32 = 30;
pub const LEAF_APPLE_PER_MILLE: u32 = 20;
pub const LEAF_STICK_PER_MILLE: u32 = 20;

/// How far the leaf search reaches from a removed log (Chebyshev blocks).
const CLUSTER_RADIUS: i32 = 7;
const CLUSTER_MAX_LEAVES: usize = 600;
const TRUNK_MAX_LOGS: usize = 128;
const TRUNK_RADIUS: i32 = 8;
/// A felled trunk is remembered this long (5 min), so a tree cut from the top still replants
/// once its leaves are gone.
const MARK_TTL_TICKS: u64 = 6000;
const MAX_DECAYS_PER_TICK: usize = 96;
const MAX_GROWTHS_PER_PASS: usize = 16;

const NEIGH6: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

/// What the tree rules need to know about one block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// A trunk block of the wood at this index of [`WOODS`].
    Log(u8),
    /// A leaf block; `natural` is false for one a player placed (`persistent=true`).
    Leaf { wood: u8, natural: bool },
    Sapling(u8),
    /// Ground a sapling can stand on.
    Soil,
    /// Anything else, an unloaded position included.
    Other,
}

/// Read access to the blocks the tree rules look at.
pub trait TreeWorld {
    fn cell(&self, pos: [i32; 3]) -> Cell;
}

fn wood_index(name: &str) -> Option<u8> {
    WOODS.iter().position(|w| *w == name).map(|i| i as u8)
}

pub fn wood_name(wood: u8) -> &'static str {
    WOODS.get(wood as usize).copied().unwrap_or(WOODS[0])
}

pub fn log_item(wood: u8) -> String {
    format!("minecraft:{}_log", wood_name(wood))
}

pub fn sapling_item(wood: u8) -> String {
    format!("minecraft:{}_sapling", wood_name(wood))
}

/// True for the block ids a tree trunk is made of (stripped logs are a player's work).
pub fn is_tree_log(block_id: &str) -> bool {
    matches!(classify(block_id, None), Cell::Log(_))
}

pub fn is_sapling(block_id: &str) -> bool {
    matches!(classify(block_id, None), Cell::Sapling(_))
}

/// Classifies a block id; `persistent` is the leaf property of that name, when the block has it.
pub fn classify(block_id: &str, persistent: Option<&str>) -> Cell {
    let Some(name) = block_id.strip_prefix("minecraft:") else {
        return Cell::Other;
    };
    match name {
        "air" | "cave_air" | "void_air" => return Cell::Air,
        "dirt" | "grass_block" | "podzol" | "coarse_dirt" | "rooted_dirt" | "moss_block"
        | "mycelium" | "farmland" => return Cell::Soil,
        _ => {}
    }
    if let Some(wood) = name.strip_suffix("_log").and_then(wood_index) {
        return Cell::Log(wood);
    }
    if let Some(wood) = name.strip_suffix("_leaves").and_then(wood_index) {
        return Cell::Leaf {
            wood,
            natural: persistent == Some("false"),
        };
    }
    if let Some(wood) = name.strip_suffix("_sapling").and_then(wood_index) {
        return Cell::Sapling(wood);
    }
    Cell::Other
}

fn add(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn chebyshev(a: [i32; 3], b: [i32; 3]) -> i32 {
    (a[0] - b[0])
        .abs()
        .max((a[1] - b[1]).abs())
        .max((a[2] - b[2]).abs())
}

fn neighbours26(pos: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (-1i32..=1).flat_map(move |dx| {
        (-1i32..=1).flat_map(move |dy| {
            (-1i32..=1).filter_map(move |dz| {
                (dx != 0 || dy != 0 || dz != 0).then_some([pos[0] + dx, pos[1] + dy, pos[2] + dz])
            })
        })
    })
}

/// Deterministic 64-bit mix of a position and a salt: the rules' only source of chance.
pub fn mix(pos: [i32; 3], salt: u64) -> u64 {
    let mut z = (pos[0] as i64 as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((pos[1] as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        .wrapping_add((pos[2] as i64 as u64).wrapping_mul(0x1656_67B1_9E37_79F9))
        .wrapping_add(salt.wrapping_mul(0xD6E8_FEB8_6659_FD93));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Ticks a sapling planted at `pos` takes to grow.
pub fn grow_delay(pos: [i32; 3]) -> u64 {
    GROW_TICKS_BASE + mix(pos, 0x5A91) % GROW_TICKS_JITTER
}

/// Trunk height (4..=6 logs) of the tree a sapling at `pos` grows into.
pub fn tree_height(pos: [i32; 3], tick: u64) -> i32 {
    4 + (mix(pos, tick) % 3) as i32
}

/// The logs joined to `around` through faces, edges or corners, `around` itself left out:
/// the rest of the tree a log at `around` belongs to.
pub fn connected_logs(world: &dyn TreeWorld, around: [i32; 3]) -> Vec<[i32; 3]> {
    let mut seen: HashSet<[i32; 3]> = HashSet::new();
    seen.insert(around);
    let mut queue: VecDeque<[i32; 3]> = VecDeque::new();
    let mut logs = Vec::new();
    queue.push_back(around);
    while let Some(cur) = queue.pop_front() {
        for n in neighbours26(cur) {
            if (n[0] - around[0]).abs() > TRUNK_RADIUS
                || (n[2] - around[2]).abs() > TRUNK_RADIUS
                || (n[1] - around[1]).abs() > 3 * TRUNK_RADIUS
                || !seen.insert(n)
            {
                continue;
            }
            if matches!(world.cell(n), Cell::Log(_)) {
                logs.push(n);
                if logs.len() >= TRUNK_MAX_LOGS {
                    return logs;
                }
                queue.push_back(n);
            }
        }
    }
    logs
}

/// Where a sapling replaces the tree made of `logs`: above the soil under its lowest log,
/// looking down through the air left by logs already cut. None for logs that stand on
/// anything else (a floating crown, a beam in a build).
pub fn tree_base(world: &dyn TreeWorld, logs: &[[i32; 3]]) -> Option<[i32; 3]> {
    let lowest = logs.iter().copied().min_by_key(|p| p[1])?;
    for down in 1..=8 {
        let below = [lowest[0], lowest[1] - down, lowest[2]];
        match world.cell(below) {
            Cell::Soil => return Some([lowest[0], below[1] + 1, lowest[2]]),
            Cell::Air => {}
            _ => return None,
        }
    }
    None
}

/// The lowest log left of the trunk that stood on `base`, with its wood.
pub fn lowest_log_over(world: &dyn TreeWorld, base: [i32; 3]) -> Option<([i32; 3], u8)> {
    (0..8).map(|up| [base[0], base[1] + up, base[2]]).find_map(|pos| match world.cell(pos) {
        Cell::Log(wood) => Some((pos, wood)),
        _ => None,
    })
}

/// True when a leaf that grew, not one a player placed, touches any of `logs`:
/// what tells a tree from a wooden build.
pub fn has_natural_leaves(world: &dyn TreeWorld, logs: &[[i32; 3]]) -> bool {
    logs.iter().take(64).any(|&log| {
        neighbours26(log).any(|n| matches!(world.cell(n), Cell::Leaf { natural: true, .. }))
    })
}

/// A view of `inner` with the block at `gone` already removed.
struct Without<'a> {
    inner: &'a dyn TreeWorld,
    gone: [i32; 3],
}

impl TreeWorld for Without<'_> {
    fn cell(&self, pos: [i32; 3]) -> Cell {
        if pos == self.gone {
            Cell::Air
        } else {
            self.inner.cell(pos)
        }
    }
}

/// The natural leaves that lose their trunk when the log at `removed` goes: those with no log
/// left within [`LEAF_SUPPORT_STEPS`] leaf-to-leaf steps. Leaves at the edge of the search that
/// continue beyond it are kept: what holds them is out of sight. Sorted.
pub fn orphaned_leaves(world: &dyn TreeWorld, removed: [i32; 3]) -> Vec<[i32; 3]> {
    let world = Without {
        inner: world,
        gone: removed,
    };
    let is_leaf = |p: [i32; 3]| matches!(world.cell(p), Cell::Leaf { natural: true, .. });

    // 1. The leaf cluster around the removed log.
    let mut cluster: HashSet<[i32; 3]> = HashSet::new();
    let mut queue: VecDeque<[i32; 3]> = VecDeque::new();
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            for dz in -2i32..=2 {
                let p = add(removed, [dx, dy, dz]);
                if is_leaf(p) && cluster.insert(p) {
                    queue.push_back(p);
                }
            }
        }
    }
    while let Some(cur) = queue.pop_front() {
        for d in NEIGH6 {
            let n = add(cur, d);
            if chebyshev(n, removed) > CLUSTER_RADIUS || cluster.contains(&n) || !is_leaf(n) {
                continue;
            }
            if cluster.len() >= CLUSTER_MAX_LEAVES {
                // Too big to judge from here: keep everything.
                return Vec::new();
            }
            cluster.insert(n);
            queue.push_back(n);
        }
    }

    // 2. Leaves a log holds directly, or that reach past the search edge.
    let mut dist: HashMap<[i32; 3], u32> = HashMap::new();
    let mut frontier: VecDeque<[i32; 3]> = VecDeque::new();
    for &leaf in &cluster {
        let held = NEIGH6.iter().any(|&d| {
            let n = add(leaf, d);
            match world.cell(n) {
                Cell::Log(_) => true,
                Cell::Leaf { natural: true, .. } => chebyshev(n, removed) > CLUSTER_RADIUS,
                _ => false,
            }
        });
        if held {
            dist.insert(leaf, 1);
            frontier.push_back(leaf);
        }
    }

    // 3. Support spreads leaf to leaf.
    while let Some(cur) = frontier.pop_front() {
        let d = dist[&cur];
        if d >= LEAF_SUPPORT_STEPS {
            continue;
        }
        for step in NEIGH6 {
            let n = add(cur, step);
            if cluster.contains(&n) && !dist.contains_key(&n) {
                dist.insert(n, d + 1);
                frontier.push_back(n);
            }
        }
    }

    let mut orphans: Vec<[i32; 3]> = cluster
        .into_iter()
        .filter(|p| !dist.contains_key(p))
        .collect();
    orphans.sort_unstable();
    orphans
}

/// One block of a grown tree, relative to its sapling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreePart {
    Log,
    /// `distance` is the leaf's block-state distance to the trunk, as the game counts it.
    Leaf { distance: u8 },
}

/// The blocks of a tree with a trunk of `height` logs (clamped to 4..=6), relative to its
/// base: the trunk first, bottom to top, then a two-layer crown and a cap.
pub fn tree_template(height: i32) -> Vec<([i32; 3], TreePart)> {
    let height = height.clamp(4, 6);
    let trunk: Vec<[i32; 3]> = (0..height).map(|y| [0, y, 0]).collect();
    let mut leaves: Vec<[i32; 3]> = Vec::new();
    for y in [height - 2, height - 1] {
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx.abs() + dz.abs() <= 3 && !(dx == 0 && dz == 0) {
                    leaves.push([dx, y, dz]);
                }
            }
        }
    }
    for dx in -1i32..=1 {
        for dz in -1i32..=1 {
            if dx.abs() + dz.abs() <= 1 {
                leaves.push([dx, height, dz]);
            }
        }
    }

    let leaf_set: HashSet<[i32; 3]> = leaves.iter().copied().collect();
    let mut dist: HashMap<[i32; 3], u8> = HashMap::new();
    let mut queue: VecDeque<[i32; 3]> = VecDeque::new();
    for &log in &trunk {
        for d in NEIGH6 {
            let n = add(log, d);
            if leaf_set.contains(&n) && !dist.contains_key(&n) {
                dist.insert(n, 1);
                queue.push_back(n);
            }
        }
    }
    while let Some(cur) = queue.pop_front() {
        let d = dist[&cur];
        for step in NEIGH6 {
            let n = add(cur, step);
            if leaf_set.contains(&n) && !dist.contains_key(&n) {
                dist.insert(n, (d + 1).min(7));
                queue.push_back(n);
            }
        }
    }

    let mut out: Vec<([i32; 3], TreePart)> =
        trunk.into_iter().map(|p| (p, TreePart::Log)).collect();
    out.extend(leaves.into_iter().map(|p| {
        let distance = dist.get(&p).copied().unwrap_or(7);
        (p, TreePart::Leaf { distance })
    }));
    out
}

/// The blocks to write so the sapling at `base` becomes a tree `height` logs tall, or None
/// when it cannot grow there: no sapling, no soil under it, or a blocked trunk. Leaves only
/// fill air, so a tree never eats a machine or a wall.
pub fn growth_plan(
    world: &dyn TreeWorld,
    base: [i32; 3],
    height: i32,
) -> Option<Vec<([i32; 3], TreePart)>> {
    if !matches!(world.cell(base), Cell::Sapling(_)) {
        return None;
    }
    if world.cell([base[0], base[1] - 1, base[2]]) != Cell::Soil {
        return None;
    }
    let height = height.clamp(4, 6);
    for y in 1..height {
        match world.cell([base[0], base[1] + y, base[2]]) {
            Cell::Air | Cell::Leaf { natural: true, .. } => {}
            _ => return None,
        }
    }
    let plan = tree_template(height)
        .into_iter()
        .map(|(off, part)| (add(base, off), part))
        .filter(|&(pos, part)| match part {
            TreePart::Log => true,
            TreePart::Leaf { .. } => world.cell(pos) == Cell::Air,
        })
        .collect();
    Some(plan)
}

/// What one decayed leaf drops for `roll` in `0..1000`. A Tree Cutter keeps saplings and
/// apples and leaves the sticks: it has three output slots, and logs take one.
pub fn leaf_drop(wood: u8, roll: u32, for_machine: bool) -> Option<String> {
    let apple_wood = matches!(wood_name(wood), "oak" | "dark_oak");
    let mut edge = LEAF_SAPLING_PER_MILLE;
    if roll < edge {
        return Some(sapling_item(wood));
    }
    if apple_wood {
        edge += LEAF_APPLE_PER_MILLE;
        if roll < edge {
            return Some("minecraft:apple".to_owned());
        }
    }
    if !for_machine {
        edge += LEAF_STICK_PER_MILLE;
        if roll < edge {
            return Some("minecraft:stick".to_owned());
        }
    }
    None
}

/// The log a Tree Cutter takes next from the tree whose trunk starts at `target`: the highest
/// one, so the crown falls as the trunk shortens and the stump goes last. None when `target`
/// is not a log.
pub fn cutter_next_log(world: &dyn TreeWorld, target: [i32; 3]) -> Option<[i32; 3]> {
    if !matches!(world.cell(target), Cell::Log(_)) {
        return None;
    }
    let mut logs = connected_logs(world, target);
    logs.retain(|p| (p[0] - target[0]).abs() <= 3 && (p[2] - target[2]).abs() <= 3);
    logs.push(target);
    logs.into_iter()
        .max_by_key(|p| (p[1], chebyshev(*p, target), p[0], p[2]))
}

// ---------------------------------------------------------------------------------------------
// Live level
// ---------------------------------------------------------------------------------------------

/// A player's broken log, judged one tick later, when the block is gone.
struct PendingBreak {
    dim: String,
    pos: [i32; 3],
    due: u64,
    /// The stump to replant and its wood, when this break felled the tree.
    replant: Option<([i32; 3], u8)>,
}

struct LeafDecay {
    dim: String,
    pos: [i32; 3],
    due: u64,
    /// The Tree Cutter that felled the tree and keeps what the leaf drops.
    collector: Option<[i32; 3]>,
}

/// The tree rules' working memory. Nothing here is saved: a restart or an island reload
/// starts every sapling's wait again.
#[derive(Default)]
pub struct TreeRuntime {
    pending_breaks: Vec<PendingBreak>,
    decays: Vec<LeafDecay>,
    /// Saplings waiting to grow on the islands, with the tick they are due on.
    saplings: HashMap<[i32; 3], u64>,
    /// Stumps of trees a player started to fell, keyed by `(dim, pos)` so Wilds and Islands never collide.
    marks: HashMap<(String, [i32; 3]), u64>,
}

impl TreeRuntime {
    /// Starts the growth wait of a sapling at `pos`, unless it is already waiting.
    pub fn track_sapling(&mut self, pos: [i32; 3], tick: u64) {
        self.saplings
            .entry(pos)
            .or_insert_with(|| tick + grow_delay(pos));
    }

    /// Ticks until the sapling at `pos` grows, when it is waiting.
    pub fn sapling_ticks_left(&self, pos: [i32; 3], tick: u64) -> Option<u64> {
        self.saplings.get(&pos).map(|due| due.saturating_sub(tick))
    }

    /// The stumps of the trees a player started to fell on the island `slot`.
    pub fn started(&self, slot: crate::island_store::SlotCoord) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.marks
            .keys()
            .filter(move |(dim, base)| dim == horizon_baf2_proto::DIM_ISLANDS && slot.contains_xz(*base))
            .map(|(_, base)| *base)
    }

    /// Whether a sapling is on its way to become a tree on the island `slot`.
    pub fn is_growing(&self, slot: crate::island_store::SlotCoord) -> bool {
        self.saplings.keys().any(|pos| slot.contains_xz(*pos))
    }

    /// Growth keeps countdowns and collection targets. Other dimensions may
    /// contain an independent tree at exactly the same coordinates.
    pub fn relocate(&mut self, src: [i32; 3], dst: [i32; 3]) {
        use horizon_baf2_proto::DIM_ISLANDS;
        if let Some(tick) = self.saplings.remove(&src) {
            self.saplings.insert(dst, tick);
        }
        if let Some((mut key, tick)) = self.marks.remove_entry(&(DIM_ISLANDS.to_owned(), src)) {
            key.1 = dst;
            self.marks.insert(key, tick);
        }
        let shift = |p: &mut [i32; 3]| {
            if *p == src {
                *p = dst;
            }
        };
        for b in self.pending_breaks.iter_mut().filter(|b| b.dim == DIM_ISLANDS) {
            shift(&mut b.pos);
            if let Some((base, _)) = &mut b.replant {
                shift(base);
            }
        }
        for d in self.decays.iter_mut().filter(|d| d.dim == DIM_ISLANDS) {
            shift(&mut d.pos);
            if let Some(collector) = &mut d.collector {
                shift(collector);
            }
        }
    }

    /// Purges every pending break, leaf decay, sapling timer, and stump mark inside `slot` on
    /// `DIM_ISLANDS` so an unloaded island never leaks tree updates onto the next tenant (`P1-08`).
    pub fn clear_slot(&mut self, slot: crate::island_store::SlotCoord) {
        let islands_dim = horizon_baf2_proto::DIM_ISLANDS;
        self.pending_breaks
            .retain(|b| !(b.dim == islands_dim && slot.contains_xz(b.pos)));
        self.decays
            .retain(|d| !(d.dim == islands_dim && slot.contains_xz(d.pos)));
        self.saplings.retain(|&p, _| !slot.contains_xz(p));
        self.marks
            .retain(|(dim, p), _| !(dim == islands_dim && slot.contains_xz(*p)));
    }
}

/// A [`TreeWorld`] over a live level that reads each block once.
pub struct LevelView<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    cache: RefCell<HashMap<[i32; 3], Cell>>,
}

impl<'a> LevelView<'a> {
    pub fn new(host: &'a dyn Host, level: LevelRef) -> Self {
        Self {
            host,
            level,
            cache: RefCell::new(HashMap::new()),
        }
    }
}

impl TreeWorld for LevelView<'_> {
    fn cell(&self, pos: [i32; 3]) -> Cell {
        if let Some(&c) = self.cache.borrow().get(&pos) {
            return c;
        }
        let c = read_cell(self.host, self.level, pos);
        self.cache.borrow_mut().insert(pos, c);
        c
    }
}

fn read_cell(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Cell {
    let Some(key) = level.block(host, pos) else {
        return Cell::Other;
    };
    let id = key.id(host);
    if id.ends_with("_leaves") {
        let persistent = level.block_property(host, pos, "persistent");
        classify(&id, persistent.as_deref())
    } else {
        classify(&id, None)
    }
}

fn set_state(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state: &str) -> bool {
    let Some(id) = host.block_state_id(state) else {
        log::warn!("baf2 trees: unknown block state '{state}'");
        return false;
    };
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    level.set_block(host, pos, id, flags).is_ok()
}

/// The block state of one part of a grown tree. Leaves carry their real distance and
/// `persistent=false`: the game then never decays a standing tree, and these rules know the
/// leaf grew.
pub fn part_state(wood: u8, part: TreePart) -> String {
    match part {
        TreePart::Log => format!("minecraft:{}_log[axis=y]", wood_name(wood)),
        TreePart::Leaf { distance } => format!(
            "minecraft:{}_leaves[distance={},persistent=false]",
            wood_name(wood),
            distance.clamp(1, 7)
        ),
    }
}

/// [`part_state`] for an oak, as the static states the world generators write.
pub fn oak_state(part: TreePart) -> &'static str {
    match part {
        TreePart::Log => "minecraft:oak_log[axis=y]",
        TreePart::Leaf { distance } => match distance {
            0 | 1 => "minecraft:oak_leaves[distance=1,persistent=false]",
            2 => "minecraft:oak_leaves[distance=2,persistent=false]",
            3 => "minecraft:oak_leaves[distance=3,persistent=false]",
            4 => "minecraft:oak_leaves[distance=4,persistent=false]",
            5 => "minecraft:oak_leaves[distance=5,persistent=false]",
            6 => "minecraft:oak_leaves[distance=6,persistent=false]",
            _ => "minecraft:oak_leaves[distance=7,persistent=false]",
        },
    }
}

fn spawn_drop(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], item_id: &str) {
    if let Some(stack) = crate::make_stack(&*host, item_id, 1) {
        let _ = level.spawn_item(
            host,
            f64::from(pos[0]) + 0.5,
            f64::from(pos[1]) + 0.4,
            f64::from(pos[2]) + 0.5,
            stack,
            10,
        );
    }
}

fn schedule_decay(
    rt: &mut TreeRuntime,
    dim: &str,
    orphans: Vec<[i32; 3]>,
    tick: u64,
    collector: Option<[i32; 3]>,
) {
    for pos in orphans {
        if rt.decays.iter().any(|d| d.pos == pos && d.dim == dim) {
            continue;
        }
        rt.decays.push(LeafDecay {
            dim: dim.to_owned(),
            pos,
            due: tick + LEAF_DECAY_MIN_TICKS + mix(pos, tick) % LEAF_DECAY_SPREAD_TICKS,
            collector,
        });
    }
}

/// Restricts any [`TreeWorld`] read to a single `192×192` island slot cell (`P0-16`).
struct SlotBoundView<'a> {
    inner: &'a dyn TreeWorld,
    slot: crate::island_store::SlotCoord,
}

impl TreeWorld for SlotBoundView<'_> {
    fn cell(&self, pos: [i32; 3]) -> Cell {
        if crate::border_guard::pos_within_slot_and_y(self.slot, pos) {
            self.inner.cell(pos)
        } else {
            Cell::Other
        }
    }
}

/// A player is breaking the tree log at `pos`, which still stands: remembers what to do once
/// it is gone (drop the leaves it held, replant if it was the tree's last log).
pub fn on_log_broken(
    rt: &mut TreeRuntime,
    host: &dyn Host,
    level: LevelRef,
    dim: &str,
    pos: [i32; 3],
    tick: u64,
) {
    let raw_view = LevelView::new(host, level);
    let scoped = SlotBoundView {
        inner: &raw_view,
        slot: crate::island_store::SlotCoord::from_world_xz(pos[0], pos[2]),
    };
    let view: &dyn TreeWorld = if dim == horizon_baf2_proto::DIM_ISLANDS {
        &scoped
    } else {
        &raw_view
    };
    let Cell::Log(wood) = view.cell(pos) else {
        return;
    };
    let rest = connected_logs(view, pos);
    let mut tree = rest.clone();
    tree.push(pos);
    let natural = has_natural_leaves(view, &tree);
    if natural && let Some(base) = tree_base(view, &tree) {
        rt.marks.insert((dim.to_owned(), base), tick + MARK_TTL_TICKS);
    }
    let replant = if rest.is_empty() {
        tree_base(view, &[pos])
            .filter(|base| natural || rt.marks.contains_key(&(dim.to_owned(), *base)))
            .map(|base| (base, wood))
    } else {
        None
    };
    rt.pending_breaks.push(PendingBreak {
        dim: dim.to_owned(),
        pos,
        due: tick + 1,
        replant,
    });
}

/// Plants a sapling of `wood` at `base` when the spot is free and stands on soil; on the
/// islands it then waits to grow. Returns whether it was planted.
pub fn plant_sapling(
    rt: &mut TreeRuntime,
    host: &mut dyn ServerHost,
    level: LevelRef,
    base: [i32; 3],
    wood: u8,
    tick: u64,
    on_islands: bool,
) -> bool {
    let plantable = {
        let view = LevelView::new(&*host, level);
        view.cell(base) == Cell::Air && view.cell([base[0], base[1] - 1, base[2]]) == Cell::Soil
    };
    if !plantable || !set_state(host, level, base, &sapling_item(wood)) {
        return false;
    }
    if on_islands {
        rt.saplings.insert(base, tick + grow_delay(base));
    }
    true
}

/// Runs the tree rules for one server tick: judged breaks, falling leaves, growing saplings.
/// On `DIM_ISLANDS`, `is_slot_active` pauses sapling growth in inactive/grace slots and strictly
/// bounds canopies & leaf decay inside the tree's own `192×192` slot cell (`P0-16` / `P1-21`).
pub fn tick<A>(rt: &mut TreeRuntime, host: &mut dyn ServerHost, tick: u64, is_slot_active: A)
where
    A: Fn(crate::island_store::SlotCoord) -> bool,
{
    let islands_dim = horizon_baf2_proto::DIM_ISLANDS;
    // 1. Logs players broke last tick.
    if rt.pending_breaks.iter().any(|b| b.due <= tick) {
        let (due, later): (Vec<PendingBreak>, Vec<PendingBreak>) =
            std::mem::take(&mut rt.pending_breaks)
                .into_iter()
                .partition(|b| b.due <= tick);
        rt.pending_breaks = later;
        for brk in due {
            let Some(level) = host.level(&brk.dim) else {
                continue;
            };
            let orphans = {
                let raw_view = LevelView::new(&*host, level);
                let scoped = SlotBoundView {
                    inner: &raw_view,
                    slot: crate::island_store::SlotCoord::from_world_xz(brk.pos[0], brk.pos[2]),
                };
                let view: &dyn TreeWorld = if brk.dim == islands_dim {
                    &scoped
                } else {
                    &raw_view
                };
                // Still a log: something refused the break after this hook.
                if matches!(view.cell(brk.pos), Cell::Log(_)) {
                    continue;
                }
                orphaned_leaves(view, brk.pos)
            };
            schedule_decay(rt, &brk.dim, orphans, tick, None);
            if let Some((base, wood)) = brk.replant
                && plant_sapling(rt, host, level, base, wood, tick, brk.dim == islands_dim)
            {
                rt.marks.remove(&(brk.dim.clone(), base));
            }
        }
    }

    // 2. Leaves due to fall.
    if rt.decays.iter().any(|d| d.due <= tick) {
        let mut due: Vec<LeafDecay> = Vec::new();
        let mut later: Vec<LeafDecay> = Vec::with_capacity(rt.decays.len());
        for d in std::mem::take(&mut rt.decays) {
            if d.due <= tick && due.len() < MAX_DECAYS_PER_TICK {
                due.push(d);
            } else {
                later.push(d);
            }
        }
        rt.decays = later;
        for d in due {
            let Some(level) = host.level(&d.dim) else {
                continue;
            };
            let Cell::Leaf {
                wood,
                natural: true,
            } = read_cell(&*host, level, d.pos)
            else {
                continue;
            };
            if !set_state(host, level, d.pos, "minecraft:air") {
                continue;
            }
            let roll = (mix(d.pos, tick) % 1000) as u32;
            let collector = d.collector.filter(|&c| {
                level
                    .block(&*host, c)
                    .is_some_and(|k| k.id(&*host) == "baf2:tree_cutter")
            });
            if let Some(item) = leaf_drop(wood, roll, collector.is_some()) {
                match collector {
                    // A full cutter loses the drop: nothing litters the island.
                    Some(c) => {
                        let _ = crate::native_slots::try_push_output(
                            host,
                            level,
                            c,
                            "baf2:tree_cutter",
                            &item,
                            1,
                        );
                    }
                    None => spawn_drop(host, level, d.pos, &item),
                }
            }
        }
    }

    // 3. Saplings due to grow, once a second.
    if tick.is_multiple_of(20) {
        rt.marks.retain(|_, expires| *expires > tick);
        if let Some(level) = host.level(islands_dim) {
            let due: Vec<[i32; 3]> = rt
                .saplings
                .iter()
                .filter(|&(_, &at)| at <= tick)
                .map(|(&p, _)| p)
                .take(MAX_GROWTHS_PER_PASS)
                .collect();
            for base in due {
                let base_slot = crate::island_store::SlotCoord::from_world_xz(base[0], base[2]);
                if !is_slot_active(base_slot) {
                    continue;
                }
                let (wood, plan) = {
                    let raw_view = LevelView::new(&*host, level);
                    let view = SlotBoundView {
                        inner: &raw_view,
                        slot: base_slot,
                    };
                    match view.cell(base) {
                        Cell::Sapling(w) => (w, growth_plan(&view, base, tree_height(base, tick))),
                        _ => {
                            // Dug up, or its island unloaded.
                            rt.saplings.remove(&base);
                            continue;
                        }
                    }
                };
                match plan {
                    Some(plan) => {
                        for (pos, part) in plan {
                            if crate::border_guard::pos_within_slot_and_y(base_slot, pos) {
                                set_state(host, level, pos, &part_state(wood, part));
                            }
                        }
                        rt.saplings.remove(&base);
                    }
                    None => {
                        rt.saplings.insert(base, tick + GROW_RETRY_TICKS);
                    }
                }
            }
        }
    }
}

/// What a Tree Cutter finds on the block behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutterTarget {
    /// A tree to cut, of this wood.
    Tree(u8),
    /// A sapling that has yet to grow.
    Growing(u8),
    /// Free soil: a sapling can go here.
    Plantable,
    /// Nothing a cutter can work with.
    Nothing,
}

pub fn cutter_target(host: &dyn Host, level: LevelRef, target: [i32; 3]) -> CutterTarget {
    match read_cell(host, level, target) {
        Cell::Log(w) => CutterTarget::Tree(w),
        Cell::Sapling(w) => CutterTarget::Growing(w),
        Cell::Air if read_cell(host, level, [target[0], target[1] - 1, target[2]]) == Cell::Soil => {
            CutterTarget::Plantable
        }
        _ => CutterTarget::Nothing,
    }
}

/// One real cut by the Tree Cutter at `cutter`: removes the highest log of the tree at
/// `target`, sends the leaves it held to the cutter, and replants when the stump goes.
/// Returns the wood cut and whether the tree is now felled, or None when there was no log.
pub fn cutter_cut(
    rt: &mut TreeRuntime,
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    cutter: [i32; 3],
    target: [i32; 3],
    tick: u64,
) -> Option<(u8, bool)> {
    let on_islands = dim == horizon_baf2_proto::DIM_ISLANDS;
    if on_islands && !crate::border_guard::same_slot_xz(cutter, target) {
        return None;
    }
    let cutter_slot = crate::island_store::SlotCoord::from_world_xz(cutter[0], cutter[2]);
    let (log, wood) = {
        let raw_view = LevelView::new(&*host, level);
        let scoped = SlotBoundView {
            inner: &raw_view,
            slot: cutter_slot,
        };
        let view: &dyn TreeWorld = if on_islands { &scoped } else { &raw_view };
        let log = cutter_next_log(view, target)?;
        let Cell::Log(wood) = view.cell(log) else {
            return None;
        };
        (log, wood)
    };
    if on_islands && !crate::border_guard::pos_within_slot_and_y(cutter_slot, log) {
        return None;
    }
    if !set_state(host, level, log, "minecraft:air") {
        return None;
    }
    let orphans = {
        let raw_view = LevelView::new(&*host, level);
        let scoped = SlotBoundView {
            inner: &raw_view,
            slot: cutter_slot,
        };
        let view: &dyn TreeWorld = if on_islands { &scoped } else { &raw_view };
        orphaned_leaves(view, log)
    };
    schedule_decay(rt, dim, orphans, tick, Some(cutter));
    let felled = log == target;
    if felled {
        plant_sapling(rt, host, level, target, wood, tick, on_islands);
    }
    Some((wood, felled))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Grid(HashMap<[i32; 3], Cell>);

    impl TreeWorld for Grid {
        fn cell(&self, pos: [i32; 3]) -> Cell {
            self.0.get(&pos).copied().unwrap_or(Cell::Air)
        }
    }

    const OAK: u8 = 0;
    const GROUND_Y: i32 = 64;

    #[test]
    fn core_moves_an_island_sapling_and_its_timer_only_in_the_islands() {
        let mut trees = TreeRuntime::default();
        let (src, dst) = ([1, 65, 1], [1, 65, 2]);
        trees.track_sapling(src, 100);
        let before = trees.sapling_ticks_left(src, 107).unwrap();
        for dim in [horizon_baf2_proto::DIM_ISLANDS, "baf2_engine:wilds_a"] {
            trees.decays.push(LeafDecay {
                dim: dim.into(),
                pos: src,
                due: 110,
                collector: Some(src),
            });
        }
        trees.relocate(src, dst);
        assert_eq!(trees.sapling_ticks_left(src, 107), None);
        assert_eq!(trees.sapling_ticks_left(dst, 107), Some(before));
        assert_eq!(trees.decays[0].collector, Some(dst));
        assert_eq!(trees.decays[1].collector, Some(src));
    }

    #[test]
    fn a_trunk_is_cut_from_its_lowest_log_up() {
        let base = [4, GROUND_Y + 1, -4];
        let at = |up: i32| [base[0], base[1] + up, base[2]];
        let mut world = Grid::default();
        world.0.extend((0..5).map(|up| (at(up), Cell::Log(OAK))));
        assert_eq!(lowest_log_over(&world, base), Some((base, OAK)));
        world.0.remove(&at(0));
        world.0.remove(&at(1));
        assert_eq!(lowest_log_over(&world, base), Some((at(2), OAK)));
        // Cut down and replanted: nothing left to cut.
        world.0.clear();
        world.0.insert(base, Cell::Sapling(OAK));
        assert_eq!(lowest_log_over(&world, base), None);
    }

    #[test]
    fn the_static_oak_states_are_the_ones_growth_writes() {
        assert_eq!(oak_state(TreePart::Log), part_state(OAK, TreePart::Log));
        for distance in 1..=7u8 {
            let part = TreePart::Leaf { distance };
            assert_eq!(oak_state(part), part_state(OAK, part));
        }
        // Every leaf of the template is held by the trunk: none starts out orphaned.
        for height in 4..=6 {
            for (_, part) in tree_template(height) {
                if let TreePart::Leaf { distance } = part {
                    assert!(u32::from(distance) <= LEAF_SUPPORT_STEPS, "height {height}");
                }
            }
        }
    }

    impl Grid {
        /// A flat island of soil at `GROUND_Y`.
        fn island() -> Self {
            let mut g = Grid::default();
            for x in -12..=12 {
                for z in -12..=12 {
                    g.0.insert([x, GROUND_Y, z], Cell::Soil);
                }
            }
            g
        }

        /// Grows a tree whose sapling stands at `base`, as the rules would.
        fn grow(&mut self, base: [i32; 3], height: i32) {
            self.0.insert(base, Cell::Sapling(OAK));
            let plan = growth_plan(self, base, height).expect("room to grow");
            for (pos, part) in plan {
                let cell = match part {
                    TreePart::Log => Cell::Log(OAK),
                    TreePart::Leaf { .. } => Cell::Leaf {
                        wood: OAK,
                        natural: true,
                    },
                };
                self.0.insert(pos, cell);
            }
        }

        fn remove(&mut self, pos: [i32; 3]) {
            self.0.remove(&pos);
        }

        fn count(&self, pred: impl Fn(Cell) -> bool) -> usize {
            self.0.values().filter(|c| pred(**c)).count()
        }

        fn leaves(&self) -> usize {
            self.count(|c| matches!(c, Cell::Leaf { .. }))
        }

        fn logs(&self) -> usize {
            self.count(|c| matches!(c, Cell::Log(_)))
        }

        /// Removes `log` and every leaf it orphans, as one settled step.
        fn fell(&mut self, log: [i32; 3]) {
            let orphans = orphaned_leaves(self, log);
            self.remove(log);
            for leaf in orphans {
                self.remove(leaf);
            }
        }
    }

    const BASE: [i32; 3] = [0, GROUND_Y + 1, 0];

    #[test]
    fn classifies_what_the_rules_need() {
        assert_eq!(classify("minecraft:air", None), Cell::Air);
        assert_eq!(classify("minecraft:grass_block", None), Cell::Soil);
        assert_eq!(classify("minecraft:oak_log", None), Cell::Log(0));
        assert_eq!(classify("minecraft:dark_oak_log", None), Cell::Log(5));
        assert_eq!(classify("minecraft:stripped_oak_log", None), Cell::Other);
        assert_eq!(classify("minecraft:oak_planks", None), Cell::Other);
        assert_eq!(classify("minecraft:birch_sapling", None), Cell::Sapling(2));
        assert_eq!(
            classify("minecraft:oak_leaves", Some("false")),
            Cell::Leaf {
                wood: 0,
                natural: true
            }
        );
        assert_eq!(
            classify("minecraft:oak_leaves", Some("true")),
            Cell::Leaf {
                wood: 0,
                natural: false
            }
        );
        assert_eq!(classify("baf2:tree_cutter", None), Cell::Other);
        assert!(is_tree_log("minecraft:spruce_log"));
        assert!(!is_tree_log("minecraft:stripped_spruce_log"));
        assert!(is_sapling("minecraft:oak_sapling"));
    }

    #[test]
    fn template_is_a_trunk_under_a_crown_every_leaf_within_support() {
        for height in 4..=6 {
            let t = tree_template(height);
            let logs: Vec<_> = t.iter().filter(|(_, p)| *p == TreePart::Log).collect();
            assert_eq!(logs.len(), height as usize);
            let leaves: Vec<_> = t
                .iter()
                .filter_map(|(pos, p)| match p {
                    TreePart::Leaf { distance } => Some((*pos, *distance)),
                    TreePart::Log => None,
                })
                .collect();
            assert_eq!(leaves.len(), 45, "two 20-leaf layers and a 5-leaf cap");
            for (pos, distance) in leaves {
                assert!(
                    (1..=LEAF_SUPPORT_STEPS as u8).contains(&distance),
                    "leaf {pos:?} at distance {distance} would decay on a standing tree"
                );
                assert!(pos[1] >= 2, "two blocks of headroom under the crown");
            }
        }
    }

    #[test]
    fn standing_tree_keeps_every_leaf() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        // A log next to the tree goes: nothing of the tree depends on it.
        let beside = [3, GROUND_Y + 1, 0];
        g.0.insert(beside, Cell::Log(OAK));
        assert!(orphaned_leaves(&g, beside).is_empty());
    }

    #[test]
    fn felling_bottom_up_drops_the_crown_only_with_the_last_log() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        assert_eq!(g.leaves(), 45);
        for y in 0..3 {
            g.fell([0, BASE[1] + y, 0]);
            assert_eq!(g.leaves(), 45, "the top logs still hold the crown");
        }
        g.fell([0, BASE[1] + 3, 0]);
        assert_eq!(g.leaves(), 45, "one log is enough to hold a crown this small");
        g.fell([0, BASE[1] + 4, 0]);
        assert_eq!(g.leaves(), 0, "no log left: every leaf decays");
        assert_eq!(g.logs(), 0);
    }

    #[test]
    fn felling_top_down_drops_the_crown_first() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        g.fell([0, BASE[1] + 4, 0]);
        g.fell([0, BASE[1] + 3, 0]);
        assert_eq!(g.leaves(), 0, "the crown has no log left to hang from");
        assert_eq!(g.logs(), 3);
    }

    #[test]
    fn a_neighbouring_tree_keeps_its_own_leaves() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        g.grow([6, GROUND_Y + 1, 0], 5);
        assert_eq!(g.leaves(), 90);
        for y in 0..5 {
            g.fell([0, BASE[1] + y, 0]);
        }
        assert_eq!(g.leaves(), 45, "only the felled tree's crown goes");
        assert_eq!(g.logs(), 5);
    }

    #[test]
    fn placed_leaves_never_decay() {
        let mut g = Grid::island();
        let log = [0, GROUND_Y + 1, 0];
        g.0.insert(log, Cell::Log(OAK));
        let hedge = [1, GROUND_Y + 1, 0];
        g.0.insert(
            hedge,
            Cell::Leaf {
                wood: OAK,
                natural: false,
            },
        );
        assert!(orphaned_leaves(&g, log).is_empty());
    }

    #[test]
    fn replant_spot_is_the_stump_whatever_the_order() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        let trunk: Vec<[i32; 3]> = (0..5).map(|y| [0, BASE[1] + y, 0]).collect();
        assert_eq!(tree_base(&g, &trunk), Some(BASE));
        assert!(has_natural_leaves(&g, &trunk));

        // Bottom-up: the last log hangs four blocks up, over the air the others left.
        for log in &trunk[..4] {
            g.remove(*log);
        }
        let last = trunk[4];
        assert!(connected_logs(&g, last).is_empty());
        assert_eq!(tree_base(&g, &[last]), Some(BASE));
    }

    #[test]
    fn a_crown_cut_off_from_the_ground_has_no_stump() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        g.remove([0, BASE[1] + 2, 0]);
        // The two top logs float above the two bottom ones.
        let top = [0, BASE[1] + 4, 0];
        let rest = connected_logs(&g, top);
        assert_eq!(rest, vec![[0, BASE[1] + 3, 0]]);
        let mut crown = rest;
        crown.push(top);
        assert_eq!(tree_base(&g, &crown), None, "logs below, not soil");
    }

    #[test]
    fn a_wooden_build_is_not_a_tree() {
        let mut g = Grid::island();
        let pillar: Vec<[i32; 3]> = (1..=3).map(|y| [4, GROUND_Y + y, 4]).collect();
        for p in &pillar {
            g.0.insert(*p, Cell::Log(OAK));
        }
        assert!(!has_natural_leaves(&g, &pillar));
        // A beam resting on stone has no stump either.
        g.0.insert([8, GROUND_Y, 8], Cell::Other);
        g.0.insert([8, GROUND_Y + 1, 8], Cell::Log(OAK));
        assert_eq!(tree_base(&g, &[[8, GROUND_Y + 1, 8]]), None);
    }

    #[test]
    fn sapling_needs_soil_and_a_free_trunk() {
        let mut g = Grid::island();
        assert!(growth_plan(&g, BASE, 5).is_none(), "no sapling");
        g.0.insert(BASE, Cell::Sapling(OAK));
        assert!(growth_plan(&g, BASE, 5).is_some());

        // A roof over the sapling blocks the trunk.
        g.0.insert([0, BASE[1] + 3, 0], Cell::Other);
        assert!(growth_plan(&g, BASE, 5).is_none());
        g.remove([0, BASE[1] + 3, 0]);

        // Stone under it is no soil.
        g.0.insert([0, GROUND_Y, 0], Cell::Other);
        assert!(growth_plan(&g, BASE, 5).is_none());
    }

    #[test]
    fn growing_never_overwrites_a_block() {
        let mut g = Grid::island();
        let machine = [2, BASE[1] + 3, 0];
        g.0.insert(machine, Cell::Other);
        g.grow(BASE, 5);
        assert_eq!(g.cell(machine), Cell::Other);
        assert_eq!(g.leaves(), 44);
    }

    #[test]
    fn cutter_takes_the_top_log_first_and_the_stump_last() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        let mut order = Vec::new();
        while let Some(log) = cutter_next_log(&g, BASE) {
            order.push(log[1] - BASE[1]);
            g.fell(log);
        }
        assert_eq!(order, vec![4, 3, 2, 1, 0]);
        assert_eq!(g.logs(), 0);
        assert_eq!(g.leaves(), 0);
        assert!(cutter_next_log(&g, BASE).is_none(), "nothing left to cut");
    }

    #[test]
    fn cutter_leaves_the_next_tree_alone() {
        let mut g = Grid::island();
        g.grow(BASE, 5);
        g.grow([5, GROUND_Y + 1, 0], 5);
        while let Some(log) = cutter_next_log(&g, BASE) {
            g.fell(log);
        }
        assert_eq!(g.logs(), 5, "the tree five blocks away still stands");
    }

    #[test]
    fn a_cycle_yields_logs_and_a_sapling_spot_and_nothing_from_nothing() {
        // The loop the old machine allowed: fuel in, logs out, no tree involved.
        let g = Grid::island();
        assert!(
            cutter_next_log(&g, BASE).is_none(),
            "no tree, no log, whatever the fuel"
        );
        let mut g = g;
        g.0.insert(BASE, Cell::Sapling(OAK));
        assert!(cutter_next_log(&g, BASE).is_none(), "a sapling is not wood yet");
    }

    #[test]
    fn leaf_drops_follow_the_table() {
        // Thresholds: sapling 0..30, apple 30..50, stick 50..70.
        assert_eq!(leaf_drop(OAK, 0, false).as_deref(), Some("minecraft:oak_sapling"));
        assert_eq!(leaf_drop(OAK, 29, false).as_deref(), Some("minecraft:oak_sapling"));
        assert_eq!(leaf_drop(OAK, 30, false).as_deref(), Some("minecraft:apple"));
        assert_eq!(leaf_drop(OAK, 49, false).as_deref(), Some("minecraft:apple"));
        assert_eq!(leaf_drop(OAK, 50, false).as_deref(), Some("minecraft:stick"));
        assert_eq!(leaf_drop(OAK, 70, false), None);
        // A cutter keeps no sticks; spruce grows no apples.
        assert_eq!(leaf_drop(OAK, 50, true), None);
        let spruce = 1;
        assert_eq!(leaf_drop(spruce, 10, false).as_deref(), Some("minecraft:spruce_sapling"));
        assert_eq!(leaf_drop(spruce, 30, false).as_deref(), Some("minecraft:stick"));
        assert_eq!(leaf_drop(spruce, 30, true), None);
    }

    #[test]
    fn a_crown_drops_about_one_apple_and_one_sapling() {
        // 45 leaves a tree: the averages a player and a cutter see over many trees.
        let (mut saplings, mut apples, mut sticks) = (0u32, 0u32, 0u32);
        let trees = 400;
        for tree in 0..trees {
            for (i, (pos, part)) in tree_template(5).into_iter().enumerate() {
                if part == TreePart::Log {
                    continue;
                }
                let roll = (mix([pos[0] + tree * 16, pos[1], pos[2]], i as u64 + 7) % 1000) as u32;
                match leaf_drop(OAK, roll, false).as_deref() {
                    Some("minecraft:oak_sapling") => saplings += 1,
                    Some("minecraft:apple") => apples += 1,
                    Some("minecraft:stick") => sticks += 1,
                    _ => {}
                }
            }
        }
        let per_tree = |n: u32| f64::from(n) / f64::from(trees);
        assert!((0.9..=1.8).contains(&per_tree(saplings)), "saplings {}", per_tree(saplings));
        assert!((0.6..=1.3).contains(&per_tree(apples)), "apples {}", per_tree(apples));
        assert!((0.6..=1.3).contains(&per_tree(sticks)), "sticks {}", per_tree(sticks));
    }

    #[test]
    fn growth_takes_45_to_60_seconds() {
        for x in -20..20 {
            for z in -20..20 {
                let d = grow_delay([x, 65, z]);
                assert!((GROW_TICKS_BASE..GROW_TICKS_BASE + GROW_TICKS_JITTER).contains(&d));
                assert!((4..=6).contains(&tree_height([x, 65, z], 1234)));
            }
        }
    }

    #[test]
    fn tracked_sapling_reports_its_wait() {
        let mut rt = TreeRuntime::default();
        rt.track_sapling(BASE, 100);
        let left = rt.sapling_ticks_left(BASE, 100).unwrap();
        assert_eq!(left, grow_delay(BASE));
        // Tracking again does not restart the wait.
        rt.track_sapling(BASE, 500);
        assert_eq!(rt.sapling_ticks_left(BASE, 500).unwrap(), left - 400);
        assert_eq!(rt.sapling_ticks_left([9, 9, 9], 100), None);
    }
}
