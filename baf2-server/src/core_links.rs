//! Topology at the instant of growth. No per-tick network scan and no global
//! coordinates in saves. A pair that still works at its new location is omitted.
use super::*;
use horizon_baf2_proto::{CoreLink, CoreMove, CoreMoves};
use std::collections::BTreeSet;
use world_gen::RelocatedBlock;
type Pos = [i32; 3];
type Links = BTreeSet<(Pos, Pos, bool)>;

pub(super) fn occupied(rt: &FactoryRuntime, p: Pos) -> bool {
    let saved = &rt.persisted;
    rt.belts.lanes.contains_key(&p)
        || rt.machines.contains_key(&p)
        || saved.electrified.contains(&p)
        || saved.silos.contains_key(&p)
        || saved.sorting_filters.contains_key(&p)
        || saved.assembler_targets.contains_key(&p)
        || saved.splitter_modes.contains_key(&p)
        || saved.reactor_port_modes.contains_key(&p)
        || saved.reactors.contains_key(&p)
        || saved.machine_slots.contains_key(&p)
        || saved.fluid_tank_stored.contains_key(&p)
        || saved.coupler_levels.contains_key(&p)
        || saved.colliders.contains_key(&p)
        || saved.mob_farm_mobs.contains_key(&p)
        || saved.mob_farm_void.contains_key(&p)
        || saved.synth_plants.contains_key(&p)
        || saved.reactor_plans.contains_key(&p)
        || saved.battery_plans.contains_key(&p)
        || rt.live.burning.contains_key(&p)
        || rt.live.seeds.contains_key(&p)
        || rt.live.loader_credit.contains_key(&p)
        || rt.live.pending_outputs.contains(&p)
        || rt.live.coil_due.contains(&p)
        || rt.splitter_rr.contains_key(&p)
}

fn output_face(id: &str, facing: &str, dir: &str) -> bool {
    facing == dir
        || (matches!(id, "baf2:splitter" | "baf2:sorting_gate")
            && (dir == left_facing(facing) || dir == right_facing(facing)))
}

/// A facing describes placement, not what the block transports. Keep the
/// structural test independent of stock, power and temporary backpressure.
pub(super) fn emits_items(id: &str) -> bool {
    recipes::is_belt_block(id) || native_slots::slot_layout(id).is_some_and(|slots| !slots.outputs.is_empty())
}

fn takes_items(id: &str, mode: Option<&str>) -> bool {
    recipes::is_storage_block(id)
        || native_slots::slot_layout(id).is_some_and(|s| !s.inputs.is_empty() || s.fuel.is_some())
        || matches!(
            id,
            "baf2:collider" | "baf2:homestead_core" | "baf2:star_forge" | "baf2:forge_hopper"
        )
        || (id == "baf2:reactor_port" && mode == Some("input"))
}

fn loader_source(id: &str, mode: Option<&str>) -> bool {
    recipes::is_storage_block(id)
        || native_slots::slot_layout(id).is_some_and(|slots| !slots.outputs.is_empty())
        || id == "baf2:collider"
        || (id == "baf2:reactor_port" && mode == Some("output"))
}

fn port_mode(host: &dyn Host, level: LevelRef, pos: Pos, id: &str) -> Option<String> {
    if id == "baf2:reactor_port" {
        level.block_property(host, pos, "mode")
    } else {
        None
    }
}

pub(super) fn feeds(host: &dyn Host, level: LevelRef, from: Pos, to: Pos) -> bool {
    if !border_guard::same_slot_xz(from, to) {
        return false;
    }
    let Some(block) = level.block(host, from) else {
        return false;
    };
    let id = block.id(host);
    if !emits_items(&id) {
        return false;
    }
    let Some(facing) = level.block_property(host, from, "facing") else {
        return false;
    };
    if matches!(id.as_str(), "baf2:splitter" | "baf2:sorting_gate") {
        return dir_between(from, to).is_some_and(|dir| output_face(&id, &facing, dir));
    }
    if recipes::is_belt_block(&id) {
        belts::next_belt_pos(host, level, from, &id, &facing) == to
    } else {
        machine_ops::front_of(from, &facing) == Some(to)
    }
}

pub(super) fn accepts(host: &dyn Host, level: LevelRef, to: Pos, dir: &str) -> bool {
    let Some(block) = level.block(host, to) else {
        return false;
    };
    let id = block.id(host);
    if recipes::is_belt_block(&id) {
        level
            .block_property(host, to, "facing")
            .is_some_and(|f| f != opposite_facing(dir))
    } else {
        takes_items(&id, port_mode(host, level, to, &id).as_deref())
    }
}

fn linked(host: &dyn Host, level: LevelRef, a: Pos, b: Pos, fluid: bool) -> bool {
    if !border_guard::same_slot_xz(a, b) {
        return false;
    }
    let (Some(left), Some(right)) = (level.block(host, a), level.block(host, b)) else {
        return false;
    };
    let (x, y) = (left.id(host), right.id(host));
    if fluid {
        return a.iter().zip(b).map(|(&l, r)| l.abs_diff(r)).sum::<u32>() == 1
            && is_pipe_connectable(&x)
            && is_pipe_connectable(&y)
            && (is_fluid_conduit(&x) || is_fluid_conduit(&y));
    }
    if recipes::is_loader_block(&y)
        && loader_source(&x, port_mode(host, level, a, &x).as_deref())
        && level
            .block_property(host, b, "facing")
            .is_some_and(|dir| machine_ops::front_of(b, opposite_facing(&dir)) == Some(a))
    {
        return true;
    }
    if !feeds(host, level, a, b) {
        return false;
    }
    let Some(facing) = level.block_property(host, a, "facing") else {
        return false;
    };
    accepts(host, level, b, dir_between(a, b).unwrap_or(&facing))
}

pub(super) fn capture(host: &dyn Host, level: LevelRef, moved: &[RelocatedBlock]) -> Links {
    let mut links = Links::new();
    for entry in moved {
        let a = entry.src;
        let mut neighbors = BTreeSet::new();
        for [dx, _, dz] in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
            for dy in -1..=1 {
                neighbors.insert([a[0] + dx, a[1] + dy, a[2] + dz]);
            }
            // Only a tunnel can feed from more than one tile away.
            for dist in 2..=6 {
                let p = [a[0] + dx * dist, a[1], a[2] + dz * dist];
                if level
                    .block(host, p)
                    .is_some_and(|k| k.id(host) == "baf2:belt_tunnel")
                {
                    neighbors.insert(p);
                }
            }
        }
        for dy in [-1, 1] {
            neighbors.insert([a[0], a[1] + dy, a[2]]);
        }
        if entry.block_id == "baf2:belt_tunnel"
            && let Some(f) = level.block_property(host, a, "facing")
        {
            neighbors.insert(belts::next_belt_pos(host, level, a, &entry.block_id, &f));
        }
        for b in neighbors {
            if linked(host, level, a, b, true) {
                links.insert((a.min(b), a.max(b), true));
            }
            for (p, q) in [(a, b), (b, a)] {
                if linked(host, level, p, q, false) {
                    links.insert((p, q, false));
                }
            }
        }
    }
    links
}

pub(super) fn report(
    host: &dyn Host,
    level: LevelRef,
    origin: Pos,
    tier: u32,
    moved: &[RelocatedBlock],
    links: Links,
) -> CoreMoves {
    build_report(origin, tier, moved, links, |a, b, f| {
        linked(host, level, a, b, f)
    })
}

fn build_report(
    origin: Pos,
    tier: u32,
    moved: &[RelocatedBlock],
    links: Links,
    connected: impl Fn(Pos, Pos, bool) -> bool,
) -> CoreMoves {
    let local = |[x, y, z]: Pos| [x - origin[0], y - origin[1], z - origin[2]];
    let new_pos = |p| moved.iter().find(|m| m.src == p).map_or(p, |m| m.dst);
    CoreMoves {
        tier,
        blocks: moved
            .iter()
            .map(|m| CoreMove {
                id: m.block_id.clone(),
                from: local(m.src),
                to: local(m.dst),
            })
            .collect(),
        links: links
            .into_iter()
            .filter_map(|(a, b, fluid)| {
                let (a, b) = (new_pos(a), new_pos(b));
                (!connected(a, b, fluid)).then(|| CoreLink {
                    from: local(a),
                    to: local(b),
                    fluid,
                    repaired: false,
                })
            })
            .collect(),
    }
}

const MAX_REPAIR_BRIDGE_HOPS: usize = 12;
const MAX_REPAIR_BRIDGE_VISITED: usize = 48;

fn is_item_relay(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    let Some(block) = level.block(host, pos) else {
        return false;
    };
    let id = block.id(host);
    recipes::is_belt_block(&id)
        || recipes::is_loader_block(&id)
        || matches!(id.as_str(), "baf2:splitter" | "baf2:sorting_gate")
}

fn is_fluid_relay(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    level
        .block(host, pos)
        .is_some_and(|b| is_fluid_conduit(&b.id(host)))
}

fn reachable_within(
    start: Pos,
    goal: Pos,
    max_hops: usize,
    max_visited: usize,
    mut neighbors: impl FnMut(Pos) -> Vec<Pos>,
) -> bool {
    if start == goal {
        return true;
    }
    let mut visited = BTreeSet::from([start]);
    let mut queue = std::collections::VecDeque::from([(start, 0usize)]);
    while let Some((cur, depth)) = queue.pop_front() {
        if depth >= max_hops {
            continue;
        }
        for next in neighbors(cur) {
            if next == goal {
                return true;
            }
            if visited.len() >= max_visited {
                continue;
            }
            if visited.insert(next) {
                queue.push_back((next, depth + 1));
            }
        }
    }
    false
}

fn is_reconnected(host: &dyn Host, level: LevelRef, from: Pos, to: Pos, fluid: bool) -> bool {
    if !border_guard::same_slot_xz(from, to) {
        return false;
    }
    if linked(host, level, from, to, fluid) {
        return true;
    }
    if fluid {
        reachable_within(
            from,
            to,
            MAX_REPAIR_BRIDGE_HOPS,
            MAX_REPAIR_BRIDGE_VISITED,
            |cur| {
                let mut out = Vec::new();
                for [dx, dy, dz] in [
                    [1, 0, 0],
                    [-1, 0, 0],
                    [0, 1, 0],
                    [0, -1, 0],
                    [0, 0, 1],
                    [0, 0, -1],
                ] {
                    let next = [cur[0] + dx, cur[1] + dy, cur[2] + dz];
                    if linked(host, level, cur, next, true)
                        && (next == to || is_fluid_relay(host, level, next))
                    {
                        out.push(next);
                    }
                }
                out
            },
        )
    } else {
        reachable_within(
            from,
            to,
            MAX_REPAIR_BRIDGE_HOPS,
            MAX_REPAIR_BRIDGE_VISITED,
            |cur| {
                let mut candidates = BTreeSet::new();
                for [dx, _, dz] in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
                    for dy in -1..=1 {
                        candidates.insert([cur[0] + dx, cur[1] + dy, cur[2] + dz]);
                    }
                }
                if let Some(block) = level.block(host, cur)
                    && block.id(host) == "baf2:belt_tunnel"
                    && let Some(f) = level.block_property(host, cur, "facing")
                {
                    candidates.insert(belts::next_belt_pos(host, level, cur, "baf2:belt_tunnel", &f));
                }
                candidates
                    .into_iter()
                    .filter(|&next| {
                        linked(host, level, cur, next, false)
                            && (next == to || is_item_relay(host, level, next))
                    })
                    .collect()
            },
        )
    }
}

/// Only project the history when a member opens the monument. The clicked
/// part can be anywhere on the plinth or spire, even on a different Y level.
pub(super) fn for_display(saved: &CoreMoves, [x, y, z]: Pos) -> CoreMoves {
    let world = |[dx, dy, dz]: Pos| [x + dx, y + dy, z + dz];
    let mut report = saved.clone();
    for block in &mut report.blocks {
        block.from = world(block.from);
        block.to = world(block.to);
    }
    for link in &mut report.links {
        link.from = world(link.from);
        link.to = world(link.to);
    }
    report
}

/// Projects the persisted report into world space and evaluates live reconnection status
/// (direct OR bridged via belts/loaders/pipes within 12 hops) ONLY when the Core modal is open.
/// Unrepaired links stay at the top; repaired links follow below in green.
pub(super) fn for_display_live(
    host: &dyn Host,
    level: LevelRef,
    saved: &CoreMoves,
    anchor: Pos,
) -> CoreMoves {
    let mut report = for_display(saved, anchor);
    for link in &mut report.links {
        link.repaired = is_reconnected(host, level, link.from, link.to, link.fluid);
    }
    report.links.sort_by_key(|l| l.repaired);
    report
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_real_item_endpoints_join_a_line() {
        for spec in horizon_baf2_proto::ALL_MACHINE_CONTAINER_SPECS {
            let id = spec.block_id;
            let slots = native_slots::slot_layout(id).unwrap();
            assert_eq!(emits_items(id), !spec.outputs.is_empty(), "{id}");
            assert_eq!(loader_source(id, None), !spec.outputs.is_empty(), "{id}");
            assert_eq!(
                takes_items(id, None),
                !slots.inputs.is_empty() || slots.fuel.is_some(),
                "{id}"
            );
        }
        for id in ["baf2:electric_drill", "baf2:deep_drill", "baf2:sky_tap"] {
            assert!(emits_items(id) && !takes_items(id, None));
        }
        for id in [
            "baf2:generator",
            "baf2:water_pump",
            "baf2:wireless_terminal",
            "baf2:star_forge",
        ] {
            assert!(!emits_items(id) && !loader_source(id, None));
        }
        for mode in [None, Some("input"), Some("output"), Some("power"), Some("coolant")] {
            assert_eq!(takes_items("baf2:reactor_port", mode), mode == Some("input"));
            assert_eq!(loader_source("baf2:reactor_port", mode), mode == Some("output"));
        }
        assert!(takes_items("baf2:collider", None) && loader_source("baf2:collider", None));
        assert!(!emits_items("baf2:collider"));
    }

    use super::*;
    #[test]
    fn side_outputs_count_as_inputs_except_the_back() {
        for dir in ["west", "east", "north", "south"] {
            for id in ["baf2:sorting_gate", "baf2:splitter"] {
                assert!(output_face(id, dir, dir));
                assert!(output_face(id, dir, left_facing(dir)));
                assert!(output_face(id, dir, right_facing(dir)));
                assert!(!output_face(id, dir, opposite_facing(dir)));
            }
            assert!(!output_face("baf2:conveyor_belt", dir, right_facing(dir)));
        }
    }
    #[test]
    fn report_only_names_severed_links_in_slot_relative_coordinates() {
        let a = [185, 65, 1];
        let b = [185, 66, 1];
        let c = [184, 65, 1];
        let moved = [
            RelocatedBlock {
                block_id: "baf2:fluid_tank".into(),
                src: a,
                dst: [186, 65, 1],
            },
            RelocatedBlock {
                block_id: "baf2:fluid_pipe".into(),
                src: b,
                dst: [186, 66, 1],
            },
        ];
        let r = build_report(
            [184, 64, 0],
            3,
            &moved,
            Links::from([(a, b, true), (a, c, true)]),
            |p, q, _| p[0] == q[0],
        );
        assert_eq!(
            r.links,
            [CoreLink {
                from: [2, 1, 1],
                to: [0, 1, 1],
                fluid: true,
                repaired: false,
            }]
        );
        assert_eq!(r.blocks[1].to, [2, 2, 1]);
        let old: IslandProgress = serde_json::from_str(r#"{"core_tier":2}"#).unwrap();
        assert_eq!(old.core_moves, None);
        let saved = IslandProgress {
            core_moves: Some(r.clone().into()),
            ..old
        };
        let reloaded: IslandProgress =
            serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(reloaded.core_moves.as_deref(), Some(&r));
        let shown = for_display(&r, [-184, 64, 184]);
        assert_eq!(shown.links[0].from, [-182, 65, 185]);
        assert_eq!(shown.links[0].to, [-184, 65, 185]);
        assert_eq!(shown.blocks[1].from, [-183, 66, 185]);
        assert_eq!(shown.blocks[1].to, [-182, 66, 185]);
        assert_eq!(r.blocks[1].to, [2, 2, 1]);
    }

    #[test]
    fn bridged_reconnection_bfs_detects_repairs_within_hop_budget_only() {
        // 3-hop belt bridge: (0,65,0) -> (1,65,0) -> (2,65,0) -> (3,65,0)
        assert!(reachable_within(
            [0, 65, 0],
            [3, 65, 0],
            MAX_REPAIR_BRIDGE_HOPS,
            MAX_REPAIR_BRIDGE_VISITED,
            |p| if p[0] < 3 { vec![[p[0] + 1, p[1], p[2]]] } else { vec![] },
        ));
        // Gap at x=1 -> not repaired
        assert!(!reachable_within(
            [0, 65, 0],
            [3, 65, 0],
            MAX_REPAIR_BRIDGE_HOPS,
            MAX_REPAIR_BRIDGE_VISITED,
            |p| if p[0] == 0 { vec![[1, 65, 0]] } else { vec![] },
        ));
        // Beyond 12-hop bound -> stays bounded and returns false
        assert!(!reachable_within(
            [0, 65, 0],
            [15, 65, 0],
            MAX_REPAIR_BRIDGE_HOPS,
            MAX_REPAIR_BRIDGE_VISITED,
            |p| vec![[p[0] + 1, p[1], p[2]]],
        ));
    }
}
