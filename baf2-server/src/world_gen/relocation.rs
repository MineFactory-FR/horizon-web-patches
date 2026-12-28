//! One growth operation. Until both copies and monument blocks have passed
//! readback, the runtime maps, displays and island history stay untouched.
use super::*;
use mod_api::{BlockFace, BlockState, Compound, SupportType};
use std::collections::{BTreeMap, HashMap, HashSet};

fn state_prop<'a>(state_str: &'a str, key: &str) -> Option<&'a str> {
    let inner = state_str.split('[').nth(1)?.strip_suffix(']')?;
    for pair in inner.split(',') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
}

/// Normalizes a Minecraft double-chest half (`type=left` / `type=right`) into `type=single`
/// so each chest half remains visually and functionally intact after relocation with 0 lost items.
fn normalize_chest_single(state_str: &str) -> String {
    if !state_str.starts_with("minecraft:chest[")
        && !state_str.starts_with("minecraft:trapped_chest[")
    {
        return state_str.to_owned();
    }
    state_str
        .replace("type=left", "type=single")
        .replace("type=right", "type=single")
}

/// Computes the adjacent coordinate of a double chest's partner half, if `state_str` is a double chest.
fn chest_partner_pos(pos: [i32; 3], state_str: &str) -> Option<[i32; 3]> {
    if !state_str.starts_with("minecraft:chest[")
        && !state_str.starts_with("minecraft:trapped_chest[")
    {
        return None;
    }
    let facing = state_prop(state_str, "facing")?;
    let kind = state_prop(state_str, "type")?;
    if kind != "left" && kind != "right" {
        return None;
    }
    // Looking AT the chest's front (`facing`), `left` connects to its clockwise-90 neighbor; `right` to CCW-90.
    let (dx, dz) = match (facing, kind) {
        ("north", "left") | ("south", "right") => (1, 0),
        ("north", "right") | ("south", "left") => (-1, 0),
        ("east", "left") | ("west", "right") => (0, 1),
        ("east", "right") | ("west", "left") => (0, -1),
        _ => return None,
    };
    Some([pos[0] + dx, pos[1], pos[2] + dz])
}

// An island has at least this much floor. Cache answers across the entire batch,
// including unavailable cells. At most (23² - 9) * 9 = 4680 distinct positions,
// even if all the nearby columns are packed or unloaded.
const RADIUS: i32 = 11;
const HEIGHT: i32 = 7;

fn shift(p: Coords, d: Coords) -> Coords {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

fn find_nearest_relocation_spot_with(
    origin: Coords,
    src: Coords,
    search_radius: i32,
    reserved: &HashSet<Coords>,
    mut air: impl FnMut(Coords) -> Option<bool>,
) -> Option<Coords> {
    let slot = SlotCoord::from_world_xz(origin[0], origin[2]);
    for y in 1..=HEIGHT {
        for r in 2..=search_radius.min(RADIUS) {
            let mut best = None;
            // Each edge visits one of its corners. Never enumerate the inner square.
            for i in -r..r {
                for (dx, dz) in [(i, -r), (r, i), (-i, r), (-r, -i)] {
                    let p = shift(origin, [dx, y, dz]);
                    let above = shift(p, [0, 1, 0]);
                    if !slot.contains_xz(p)
                        || p[1] < ISLAND_BUILD_MIN_Y
                        || above[1] > horizon_baf2_proto::ISLAND_BUILD_MAX_Y
                        || reserved.contains(&p)
                        || air(p) != Some(true)
                        || air(shift(p, [0, -1, 0])) != Some(false)
                        || reserved.contains(&above)
                        || air(above) != Some(true)
                    {
                        continue;
                    }
                    let distance = (p[0] - src[0]).pow(2) + (p[2] - src[2]).pow(2);
                    if best.is_none_or(|b| (distance, p) < b) {
                        best = Some((distance, p));
                    }
                }
            }
            if let Some((_, p)) = best {
                return Some(p);
            }
        }
    }
    None
}

#[derive(Clone, PartialEq)]
struct Cell {
    state: BlockState,
    // BlockEntity.data is saveWithoutMetadata. Do not edit x/y/z fields inside a mod payload.
    data: Option<Compound>,
}

fn read(host: &dyn ServerHost, level: LevelRef, pos: Coords) -> Option<Cell> {
    let state = level.block_state(host, pos)?;
    let data = match host.block_entity(level, pos) {
        Some(be) => Some(be.data(host)?),
        None => None,
    };
    Some(Cell { state, data })
}

fn write(host: &mut dyn ServerHost, level: LevelRef, pos: Coords, cell: &Cell) -> bool {
    // Removing with flag 256 suppresses the engine's drops. Never extract via ITEMS,
    // whose view can span both halves of a double chest or expose unrelated slots.
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::KNOWN_SHAPE
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    if level.block_state(host, pos) != Some(cell.state)
        && level.set_block(host, pos, cell.state, flags).is_err()
    {
        return false;
    }
    if level.block_state(host, pos) != Some(cell.state) {
        return false;
    }
    if let Some(data) = &cell.data {
        let Some(be) = host.block_entity(level, pos) else {
            return false;
        };
        if be.data(host).as_ref() != Some(data) {
            if be.replace_data(host, data.clone()).is_err() {
                return false;
            }
            let _ = be.set_changed(host);
        }
    }
    // A block entity write may return Ok(false) for a rejected payload as well
    // as for an unchanged one. Compare *all* fields, including slot and count.
    read(host, level, pos).as_ref() == Some(cell)
}

struct Edit {
    pos: Coords,
    before: Cell,
    after: Cell,
}

#[derive(Clone, Copy)]
enum Phase {
    Write,
    Verify,
    Restore,
}

fn run_batch(count: usize, mut apply: impl FnMut(usize, Phase) -> bool) -> bool {
    for phase in [Phase::Write, Phase::Verify] {
        for i in 0..count {
            if apply(i, phase) {
                continue;
            }
            let touched = match phase {
                Phase::Write => i + 1,
                _ => count,
            };
            for j in (0..touched).rev() {
                if !apply(j, Phase::Restore) {
                    log::error!("Core growth failed to restore change {j} of {count}");
                }
            }
            return false;
        }
    }
    true
}

#[derive(Default)]
struct Transfers {
    copies: Vec<Edit>,
    sources: BTreeMap<Coords, Cell>,
    partners: BTreeMap<Coords, Cell>,
    moved: Vec<RelocatedBlock>,
}

fn prepare(
    host: &dyn ServerHost,
    level: LevelRef,
    origin: Coords,
    obstacles: &[Coords],
    occupied: impl Fn(Coords) -> bool,
) -> Option<Transfers> {
    let mut batch = Transfers::default();
    let mut cache = HashMap::new();
    let mut reserved = HashSet::new();
    let mut space = |p| {
        *cache.entry(p).or_insert_with(|| {
            let id = level.block(host, p)?.id(host);
            if is_air_block_id(&id) {
                return (!occupied(p) && host.block_entity(level, p).is_none()).then_some(true);
            }
            // An unknown chunk, a fluid or an open container is not a support.
            if crate::recipes::is_storage_block(&id) || id.starts_with("baf2:") {
                return None;
            }
            level.block_face_sturdy(host, p, BlockFace::Up, SupportType::Full)?
                .then_some(false)
        })
    };
    for &at in obstacles {
        if batch.sources.contains_key(&at) {
            continue;
        }
        let first = read(host, level, at)?;
        let name = host.block_state_string(first.state)?;
        let id = first.state.block().id(host);
        // Never tear a joined horizontal bed or an extended piston into pieces.
        if matches!(state_prop(&name, "part"), Some("head" | "foot"))
            || state_prop(&name, "extended") == Some("true")
            || matches!(
                id.as_str(),
                "minecraft:piston_head" | "minecraft:moving_piston"
            )
        {
            return None;
        }
        let mut group = vec![(at, first)];
        if let Some(half @ ("upper" | "lower")) = state_prop(&name, "half") {
            let (step, other) = if half == "lower" {
                (1, "upper")
            } else {
                (-1, "lower")
            };
            let peer = shift(at, [0, step, 0]);
            let paired = read(host, level, peer)?;
            if paired.state.block().id(host) != id
                || state_prop(&host.block_state_string(paired.state)?, "half") != Some(other)
            {
                return None;
            }
            group.push((peer, paired));
            group.sort_by_key(|(p, _)| p[1]);
        }
        if let Some(peer) = chest_partner_pos(at, &name) {
            if !crate::border_guard::same_slot_xz(peer, at) {
                return None;
            }
            let paired = read(host, level, peer)?;
            if paired.data.is_none()
                || paired.state.block().id(host) != id
                || chest_partner_pos(peer, &host.block_state_string(paired.state)?) != Some(at)
            {
                return None;
            }
            if !obstacles.contains(&peer) {
                batch.partners.insert(peer, paired);
            }
        }
        let dest = find_nearest_relocation_spot_with(origin, at, RADIUS, &reserved, &mut space)?;
        for (dy, (src, cell)) in group.into_iter().enumerate() {
            if (crate::recipes::is_chest_block(&id)
                || crate::native_slots::slot_layout(&id).is_some())
                && cell.data.is_none()
            {
                return None;
            }
            let dst = shift(dest, [0, dy as i32, 0]);
            let before = read(host, level, dst)?;
            if !reserved.insert(dst)
                || !is_air_block_id(&before.state.block().id(host))
                || before.data.is_some()
            {
                return None;
            }
            let mut after = cell.clone();
            if chest_partner_pos(src, &name).is_some() {
                after.state = host.block_state_id(&normalize_chest_single(&name))?;
            }
            batch.copies.push(Edit {
                pos: dst,
                before,
                after,
            });
            batch.sources.insert(src, cell);
            batch.moved.push(RelocatedBlock {
                block_id: id.clone(),
                src,
                dst,
            });
        }
    }
    Some(batch)
}

pub(crate) struct Growth {
    pub shape: u32,
    pub moved: Vec<RelocatedBlock>,
    edits: Vec<Edit>,
}

impl Growth {
    pub fn commit(&self, host: &mut dyn ServerHost, level: LevelRef) -> bool {
        if self
            .edits
            .iter()
            .any(|e| read(host, level, e.pos).as_ref() != Some(&e.before))
        {
            return false;
        }
        run_batch(self.edits.len(), |i, phase| {
            let e = &self.edits[i];
            match phase {
                Phase::Write => write(host, level, e.pos, &e.after),
                Phase::Verify => read(host, level, e.pos).as_ref() == Some(&e.after),
                Phase::Restore => write(host, level, e.pos, &e.before),
            }
        })
    }
}

/// Read the whole footprint and both halves of any paired blocks *before* mutation.
/// If there is no safe destination, leave all player blocks in place and use the
/// tallest complete silhouette. No floating fallback or implicit chunk loads.
pub(crate) fn plan_growth(
    host: &dyn ServerHost,
    level: LevelRef,
    origin: Coords,
    tier: u32,
    occupied: impl Fn(Coords) -> bool,
) -> Option<Growth> {
    let t = tier.clamp(1, MAX_CORE_TIER);
    let at = |local| shift(origin, local);
    let mut cells = snapshot_core_cells(host, level, origin)?;
    let prev = level
        .block_property(host, at([0, 1, 0]), "tier")
        .and_then(|v| v.strip_prefix('t')?.parse().ok());
    let legacy = matched_legacy_cells(&cells, prev);
    let mut obstacles = Vec::new();
    for (p, _) in core_monument_layout(t) {
        let id = cells.get(&p)?;
        if is_air_block_id(id)
            || horizon_baf2_proto::is_core_monument_block(id)
            || legacy.contains_key(&p)
        {
            continue;
        }
        if p == [0, 1, 0] {
            return None;
        }
        obstacles.push(at(p));
    }
    let Transfers {
        copies: mut edits,
        sources,
        partners,
        moved,
    } = prepare(host, level, origin, &obstacles, occupied).unwrap_or_default();
    for &src in sources.keys() {
        let local = shift(src, origin.map(|x| -x));
        if let Some(id) = cells.get_mut(&local) {
            *id = "minecraft:air".into();
        }
    }
    let (shape, plan) = plan_core(&cells, prev, t)?;
    let mut writes = BTreeMap::new();
    for (p, name) in plan {
        writes.insert(at(p), host.block_state_id(&name)?);
    }
    for (pos, before) in partners {
        let mut after = before.clone();
        let name = host.block_state_string(before.state)?;
        after.state = host.block_state_id(&normalize_chest_single(&name))?;
        edits.push(Edit { pos, before, after });
    }
    // A door can straddle the footprint. Its other half also needs clearing.
    for &p in sources.keys() {
        writes
            .entry(p)
            .or_insert(host.block_state_id("minecraft:air")?);
    }
    for (pos, state) in writes {
        if level.block_state(host, pos)? == state {
            continue;
        }
        let before = read(host, level, pos)?;
        edits.push(Edit {
            pos,
            before,
            after: Cell { state, data: None },
        });
    }
    Some(Growth {
        shape,
        moved,
        edits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_or_partial_failure_restores_every_slot_and_block() {
        // Two separate chest halves, two destinations and a late decoration.
        let original = [0, 0, 17, 39, 7];
        let final_state = [17, 39, 0, 0, 8];
        for failure in 0..=10 {
            let mut cells = original;
            let mut op = 0;
            let ok = run_batch(cells.len(), |i, phase| {
                match phase {
                    Phase::Write => cells[i] = final_state[i],
                    Phase::Verify => assert_eq!(cells[i], final_state[i]),
                    Phase::Restore => {
                        cells[i] = original[i];
                        return true;
                    }
                }
                op += 1;
                failure != op - 1
            });
            assert_eq!(ok, failure == 10);
            assert_eq!(cells, if ok { final_state } else { original });
        }
    }

    #[test]
    fn boxed_in_or_unloaded_ground_is_not_a_landing_site() {
        let mut seen = HashSet::new();
        let mut probes = 0;
        for i in 0..20 {
            let result = find_nearest_relocation_spot_with(
                [0, 64, 0],
                [1, 65 + i, 1],
                80,
                &HashSet::new(),
                |p| {
                    if seen.insert(p) {
                        probes += 1;
                    }
                    if p[1] == 64 { None } else { Some(true) }
                },
            );
            assert!(result.is_none());
        }
        assert!(probes <= 4680);
    }

    #[test]
    fn relocation_finder_shifts_player_blocks_to_nearest_free_tile_outside_core() {
        let origin = [0, 64, 0];
        // Flat 23x23 starter island (`y <= 64` solid for |x|,|z| <= 11; `y >= 65` air)
        let is_air = |p: [i32; 3]| Some(p[1] >= 65 || p[0].abs() > 11 || p[2].abs() > 11);

        // 1. Chest placed on corner (1, 65, 1) shifts 1 block outward to (2, 65, 1) or (1, 65, 2)
        let mut reserved = std::collections::HashSet::new();
        let dst1 = find_nearest_relocation_spot_with(origin, [1, 65, 1], 11, &reserved, is_air)
            .expect("must find adjacent free floor spot");
        assert_eq!(dst1[1], 65);
        assert!(
            dst1[0].abs() > 1 || dst1[2].abs() > 1,
            "must be strictly outside 3x3 core"
        );
        assert_eq!(
            (dst1[0] - 1).abs() + (dst1[2] - 1).abs(),
            1,
            "must shift to nearest ring-2 tile"
        );
        reserved.insert(dst1);

        // 2. Relocating 20 stacked chests/machines produces 20 distinct non-overlapping spots outside 3x3!
        for i in 0..20 {
            let src = [(i % 3) - 1, 65 + (i / 9), ((i / 3) % 3) - 1];
            let dst = find_nearest_relocation_spot_with(origin, src, 11, &reserved, is_air)
                .expect("must always find free spot");
            assert!(dst[0].abs() > 1 || dst[2].abs() > 1);
            assert!(reserved.insert(dst), "duplicate relocation target {dst:?}");
        }

        // 3. When entire ground ring is occupied, cleanly stacks onto y=66 with solid support below
        let packed_ground = |p: [i32; 3]| Some(p[1] >= 66 || p[0].abs() > 11 || p[2].abs() > 11);
        let stacked = find_nearest_relocation_spot_with(
            origin,
            [0, 66, -1],
            11,
            &std::collections::HashSet::new(),
            packed_ground,
        )
        .expect("must stack onto y=66 when ground is full");
        assert_eq!(stacked[1], 66);
        assert!(stacked[0].abs() > 1 || stacked[2].abs() > 1);

        // 4. Double chest normalization & partner detection
        let left = "minecraft:chest[facing=north,type=left,waterlogged=false]";
        assert_eq!(
            normalize_chest_single(left),
            "minecraft:chest[facing=north,type=single,waterlogged=false]"
        );
        assert_eq!(chest_partner_pos([1, 65, 1], left), Some([2, 65, 1]));
        let right = "minecraft:chest[facing=east,type=right,waterlogged=false]";
        assert_eq!(chest_partner_pos([1, 65, 1], right), Some([1, 65, 0]));
        assert_eq!(
            chest_partner_pos([1, 65, 1], "minecraft:chest[facing=north,type=single]"),
            None
        );
    }
}
