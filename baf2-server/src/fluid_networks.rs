//! Water/cryo fluid pipe networks, silo visual state and reactor coolant accounting.

use super::*;

fn reactor_has_room(st: &reactor::ReactorState, capacity: u32, waste_cap: u32) -> bool {
    st.complete && (st.water_stored < capacity
        || (st.running && st.power_pct > 0 && st.fuel_pellets > 0 && st.waste_stored < waste_cap))
}

/// A receiving reactor can take cryo directly or via a line without a tank.
fn has_cryo_outlet(
    direct_port: bool,
    lines: &[u32],
    info: &HashMap<u32, FluidNodeInfo>,
    reactor_lines: &HashSet<u32>,
) -> bool {
    direct_port || lines.iter().any(|id| {
        info.get(id).is_some_and(|line| {
            line.fluid_kind == 2 && (line.stored < line.cap || reactor_lines.contains(id))
        })
    })
}

pub(crate) fn is_fluid_conduit(block_id: &str) -> bool {
    matches!(block_id, "baf2:fluid_pipe" | "baf2:fluid_tank")
}

pub(crate) fn is_pipe_connectable(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:fluid_pipe"
            | "baf2:water_pump"
            | "baf2:condenser"
            | "baf2:synthesizer"
            | "baf2:fluid_tank"
            | "baf2:reactor_port"
            | "baf2:coolant_mixer"
            | "baf2:centrifuge"
    )
}

pub(crate) fn has_adjacent_water(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    [
        [pos[0], pos[1] - 1, pos[2]],
        [pos[0] + 1, pos[1], pos[2]],
        [pos[0] - 1, pos[1], pos[2]],
        [pos[0], pos[1], pos[2] + 1],
        [pos[0], pos[1], pos[2] - 1],
        [pos[0], pos[1] + 1, pos[2]],
    ]
    .iter()
    .any(|&n| {
        border_guard::same_slot_xz(pos, n)
            && level
                .block(host, n)
                .is_some_and(|k| k.id(host) == "minecraft:water")
    })
}

pub(crate) fn sync_silo_visual(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
) {
    let bid = rt
        .machines
        .get(&pos)
        .map(String::as_str)
        .unwrap_or("baf2:storage_silo");
    let cap = silo_cap_for_id(bid);
    let count = rt.persisted.silos.get(&pos).map(|s| s.count).unwrap_or(0);
    let fill = if count == 0 {
        "empty"
    } else if count * 4 <= cap {
        "low"
    } else if count * 2 <= cap {
        "mid"
    } else if count < cap {
        "high"
    } else {
        "full"
    };
    let state_str = format!("{bid}[fill={fill}]");
    if rt.last_silo_visual.get(&pos).map(String::as_str) == Some(state_str.as_str()) {
        return;
    }
    if let Some(state_id) = host.block_state_id(&state_str) {
        let _ = level.set_block(
            host,
            pos,
            state_id,
            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
        );
        rt.last_silo_visual.insert(pos, state_str);
    }
}

pub(crate) fn sync_all_silo_visuals(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
) {
    let silo_positions: Vec<[i32; 3]> = rt
        .machines
        .iter()
        .filter(|(_, id)| matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo"))
        .map(|(&p, _)| p)
        .collect();
    for pos in silo_positions {
        sync_silo_visual(host, level, rt, pos);
    }
}

/// The six blocks around one.
pub(crate) const SIX_SIDES: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// Recomputes all connected-component fluid networks (`Empty | Water | Cryo`), updates
/// tank storage capacities & fill levels, populates `rt.fluid_state` / `rt.watered`, and
/// diff-syncs 3D blockstates for every `baf2:fluid_pipe` (all 7 properties!) and `baf2:fluid_tank`.
pub(crate) fn recompute_fluid_networks(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    step_fill_sec: f64,
) {
    rt.watered.clear();
    rt.fluid_state.clear();
    rt.fluid_networks.clear();
    rt.live.mixers_blocked.clear();
    rt.live.mixers_full_reactor.clear();
    {
        let machines = &rt.machines;
        rt.live.retain(|p| machines.contains_key(p));
    }
    let same_island_sides = |pos: [i32; 3]| {
        SIX_SIDES
            .into_iter()
            .map(move |d| [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]])
            .filter(move |&n| border_guard::same_slot_xz(pos, n))
    };

    // 1. Water makers: Condensers anywhere, Water Pumps next to water. One the island has no power
    // for stays on its line but gives nothing.
    let mut maker_rate: HashMap<[i32; 3], u32> = HashMap::new();
    for (&pos, id) in &rt.machines {
        if !matches!(id.as_str(), "baf2:water_pump" | "baf2:condenser") {
            continue;
        }
        let rate = horizon_baf2_proto::water_maker_rate(
            id,
            id == "baf2:water_pump" && has_adjacent_water(&*host, level, pos),
            machine_ops::coupler_level_at(rt, pos),
        );
        if rate == 0 {
            continue;
        }
        let powered = !rt.live.makers_unpowered.contains(&pos);
        maker_rate.insert(pos, if powered { rate } else { 0 });
    }
    // P0-09 + P0-17: Only a coolant port belonging to an actually FORMED reactor (`det.valid`)
    // counts as a reactor coolant line, reusing `rt.reactor_detect_cache` (TTL 2s) instead of
    // rescanning every reactor multiblock from scratch at 1 Hz.
    let mut receiving_ports = HashSet::new();
    let mut receiving_lines = HashSet::new();
    let mut formed_coolant_ports: HashSet<[i32; 3]> = HashSet::new();
    {
        let tick = rt.tick;
        let reactor_anchors: Vec<([i32; 3], bool, u32, u32)> = rt
            .persisted
            .reactors
            .iter()
            .filter(|(_, st)| st.complete)
            .map(|(&anchor, st)| (anchor, st.complete, st.water_stored, st.waste_stored))
            .collect();
        for (anchor, _, _, _) in reactor_anchors {
            let det_opt = if let Some((cached_tick, cached_det)) =
                rt.reactor_detect_cache.get(&anchor)
                && tick.saturating_sub(*cached_tick) < 40
            {
                cached_det.clone()
            } else {
                let reader = reactor::WorldBlockReader {
                    host: &*host,
                    level,
                    port_modes: &rt.persisted.reactor_port_modes,
                };
                let d = reactor::detect_multiblock(&reader, anchor);
                rt.reactor_detect_cache.insert(anchor, (tick, d.clone()));
                d
            };
            if let Some(det) = det_opt
                && det.valid
                && let Some(st) = rt.persisted.reactors.get(&anchor)
            {
                let accepting = reactor_has_room(st, det.internal_water_cap(), det.waste_cap());
                for port in &det.ports {
                    if port.mode % 4 == 2 {
                        formed_coolant_ports.insert(port.pos);
                        if accepting {
                            receiving_ports.insert(port.pos);
                        }
                    }
                }
            }
        }
    }
    let is_coolant_port = |pos: [i32; 3]| formed_coolant_ports.contains(&pos);

    // 2. Partition all fluid conduits (`fluid_pipe` + `fluid_tank`) into connected components
    let mut comp_of: HashMap<[i32; 3], u32> = HashMap::new();
    let mut comp_nodes: HashMap<u32, Vec<[i32; 3]>> = HashMap::new();
    // Network each maker feeds. One that touches no pipe is a network of its own, numbered after
    // the pipes.
    let mut maker_net: HashMap<[i32; 3], u32> = HashMap::new();
    let mut reactor_lines: HashSet<u32> = HashSet::new();
    let mut next_id = 1u32;

    let conduit_positions: Vec<[i32; 3]> = rt
        .machines
        .iter()
        .filter(|(_, id)| is_fluid_conduit(id))
        .map(|(&p, _)| p)
        .collect();

    for start in conduit_positions {
        if comp_of.contains_key(&start) {
            continue;
        }
        let cid = next_id;
        next_id += 1;
        let mut q = VecDeque::new();
        let mut nodes = Vec::new();
        comp_of.insert(start, cid);
        q.push_back(start);

        while let Some(cur) = q.pop_front() {
            nodes.push(cur);
            for n in same_island_sides(cur) {
                if let Some(nid) = rt.machines.get(&n) {
                    if is_fluid_conduit(nid) && !comp_of.contains_key(&n) {
                        comp_of.insert(n, cid);
                        q.push_back(n);
                    } else if maker_rate.contains_key(&n) {
                        maker_net.entry(n).or_insert(cid);
                    } else if is_coolant_port(n) {
                        reactor_lines.insert(cid);
                        if receiving_ports.contains(&n) {
                            receiving_lines.insert(cid);
                        }
                    }
                }
            }
        }
        comp_nodes.insert(cid, nodes);
    }
    // What the makers of each network give a second.
    let mut water_rate: HashMap<u32, u32> = HashMap::new();
    for (&pos, &rate) in &maker_rate {
        let net = *maker_net.entry(pos).or_insert_with(|| {
            next_id += 1;
            next_id - 1
        });
        *water_rate.entry(net).or_insert(0) += rate;
        if same_island_sides(pos).any(is_coolant_port) {
            reactor_lines.insert(net);
        }
    }

    // 3. Coolant Mixers with water at hand turn the line in front of them to Cryo, as long as that
    // line has no water maker of its own (blue Water lines stay apart from cyan Cryo ones).
    let mut comp_cryo_mixers: HashMap<u32, u32> = HashMap::new();
    let mut mixer_outlets = HashMap::new();
    let mut mixer_active: HashMap<[i32; 3], bool> = HashMap::new();
    let mixer_positions: Vec<[i32; 3]> = rt
        .machines
        .iter()
        .filter(|(_, id)| id.as_str() == "baf2:coolant_mixer")
        .map(|(&p, _)| p)
        .collect();

    for mpos in mixer_positions {
        let facing = level
            .block_property(&*host, mpos, "facing")
            .unwrap_or_else(|| "north".to_owned());
        let fwd = facing_delta(&facing);
        let front_pos = [mpos[0] + fwd[0], mpos[1] + fwd[1], mpos[2] + fwd[2]];
        let fed_by_water = has_adjacent_water(&*host, level, mpos)
            || same_island_sides(mpos).any(|n| {
                maker_rate.contains_key(&n)
                    || comp_of.get(&n).is_some_and(|cid| water_rate.contains_key(cid))
            });
        mixer_active.insert(mpos, fed_by_water);
        if !fed_by_water {
            continue;
        }
        let flow = if rt.live.mixers_running.contains(&mpos) {
            recipes::coupler_divisor_and_power(machine_ops::coupler_level_at(rt, mpos)).0
        } else {
            0
        };
        let cryo_line = |n: [i32; 3]| comp_of.get(&n).copied().filter(|cid| !water_rate.contains_key(cid));
        let front = border_guard::same_slot_xz(mpos, front_pos).then(|| cryo_line(front_pos)).flatten();
        let mut lines: Vec<u32> = match front {
            Some(cid) => vec![cid],
            None => same_island_sides(mpos).filter_map(cryo_line).collect(),
        };
        // P0-09: Deduplicate network IDs per Coolant Mixer so wrapping 5 pipes around 1 mixer
        // NEVER multiplies its Cryo output by 5x!
        dedup_network_ids(&mut lines);
        for &cid in &lines {
            *comp_cryo_mixers.entry(cid).or_insert(0) += flow;
        }
        mixer_outlets.insert(mpos, lines);
    }

    // 4. Fluid, supply and stock of each component, before anyone draws from it
    let mut comp_info: HashMap<u32, FluidNodeInfo> = HashMap::new();
    let mut comp_tanks: HashMap<u32, Vec<[i32; 3]>> = HashMap::new();
    for (&cid, nodes) in &comp_nodes {
        let tanks: Vec<[i32; 3]> = nodes
            .iter()
            .copied()
            .filter(|p| rt.machines.get(p).is_some_and(|id| id == "baf2:fluid_tank"))
            .collect();
        let cap = (tanks.len() as u32).saturating_mul(FLUID_TANK_CAP);
        let held = |tp: &[i32; 3]| rt.persisted.fluid_tank_stored.get(tp).copied().filter(|&(k, amt)| k > 0 && amt > 0);

        let (fluid_kind, supply_per_sec) = if let Some(&mixers) = comp_cryo_mixers.get(&cid) {
            (2u8, mixers.saturating_mul(CRYO_MIXER_RATE))
        } else if let Some(&rate) = water_rate.get(&cid) {
            (1u8, rate)
        } else {
            // Nothing feeds it: it holds what its tanks still hold.
            (tanks.iter().filter_map(held).map(|(k, _)| k).max().unwrap_or(0), 0u32)
        };
        // A line that changed fluid loses the other one.
        let stored = tanks
            .iter()
            .filter_map(held)
            .filter(|&(k, _)| k == fluid_kind)
            .map(|(_, amt)| amt.min(FLUID_TANK_CAP))
            .sum::<u32>()
            .min(cap);
        comp_info.insert(cid, FluidNodeInfo {
            network_id: cid,
            fluid_kind,
            supply_per_sec,
            used_per_sec: 0,
            stored,
            cap,
            tanks: tanks.len() as u32,
        });
        comp_tanks.insert(cid, tanks);
    }

    // 5. Share the water: each working machine is served from the best Water line or maker it
    // touches. Standing water next to it is enough for any of them.
    let mut budget: HashMap<u32, u32> = water_rate.clone();
    for (&cid, info) in &comp_info {
        if info.fluid_kind == 1 {
            budget.insert(cid, info.supply_per_sec.saturating_add(info.stored));
        }
    }
    let mut asking: Vec<([i32; 3], u32)> = rt
        .live
        .water_want
        .iter()
        .filter(|(p, _)| rt.slots.is_slot_strictly_active(SlotCoord::from_world_xz(p[0], p[2])))
        .map(|(&p, &want)| (p, want))
        .collect();
    asking.sort_unstable();
    let mut wants: Vec<([i32; 3], u32, u32)> = Vec::with_capacity(asking.len());
    let mut wanted: HashSet<u32> = HashSet::new();
    for (pos, want) in asking {
        let source = same_island_sides(pos)
            .filter_map(|n| comp_of.get(&n).or_else(|| maker_net.get(&n)).copied())
            .filter_map(|net| budget.get(&net).map(|&b| (b, net)))
            .max();
        if let Some((_, net)) = source {
            wants.push((pos, net, want));
            wanted.insert(net);
        }
    }
    let (used, short) = machine_ops::share_water(&budget, &wants);
    rt.live.water_short = short;

    // 6. Fill or empty the tanks. A paused island keeps what it has.
    for (cid, info) in &mut comp_info {
        info.used_per_sec = used.get(cid).copied().unwrap_or(0);
        let nodes = &comp_nodes[cid];
        let tanks = comp_tanks.remove(cid).unwrap_or_default();
        let runs = nodes
            .first()
            .is_some_and(|p| rt.slots.is_slot_strictly_active(SlotCoord::from_world_xz(p[0], p[2])));
        if step_fill_sec > 0.0 && runs {
            let per_step = |per_s: u32| (f64::from(per_s) * step_fill_sec).round() as u32;
            info.stored = info
                .stored
                .saturating_add(per_step(info.supply_per_sec))
                .saturating_sub(per_step(info.used_per_sec))
                .min(info.cap);
        }
        if info.cap > 0 && info.fluid_kind > 0 {
            distribute_tank_storage(&mut rt.persisted.fluid_tank_stored, &tanks, info.fluid_kind, info.stored);
        }
        for &np in nodes {
            rt.fluid_state.insert(np, *info);
            if info.fluid_kind > 0 {
                rt.watered.insert(np);
            }
        }
        rt.fluid_networks.insert(
            *cid,
            FluidNetworkState {
                fluid_kind: info.fluid_kind,
                stored: info.stored,
                tanks,
            },
        );
    }

    // A maker works when a machine asks for its water or a tank has room for it. On a Reactor's
    // line it runs without power.
    rt.live.makers_busy = maker_net
        .iter()
        .filter(|(_, net)| {
            !reactor_lines.contains(*net)
                && (wanted.contains(*net)
                    || comp_info.get(*net).is_some_and(|i| i.fluid_kind == 1 && i.stored < i.cap))
        })
        .map(|(&pos, _)| pos)
        .collect();
    rt.live.reactor_lines = reactor_lines;

    // 7. What the machines on the lines see: makers and Mixers first, as the others may touch one
    // directly.
    for (&pos, id) in &rt.machines {
        match id.as_str() {
            "baf2:water_pump" | "baf2:condenser" => {
                let info = match maker_rate.get(&pos) {
                    Some(&rate) => {
                        let net = maker_net[&pos];
                        let line = comp_info.get(&net).copied().unwrap_or_default();
                        rt.watered.insert(pos);
                        FluidNodeInfo {
                            network_id: net,
                            fluid_kind: 1,
                            supply_per_sec: line.supply_per_sec.max(rate),
                            used_per_sec: used.get(&net).copied().unwrap_or(0),
                            ..line
                        }
                    }
                    None => FluidNodeInfo::default(),
                };
                rt.fluid_state.insert(pos, info);
            }
            "baf2:coolant_mixer" => {
                let active = mixer_active.get(&pos).copied().unwrap_or(false);
                if active {
                    rt.watered.insert(pos);
                }
                let mult = recipes::coupler_divisor_and_power(machine_ops::coupler_level_at(rt, pos)).0;
                // Use exactly the connections which received production above,
                // including the lateral fallback when the front is not connected.
                let lines = mixer_outlets.get(&pos).map(Vec::as_slice).unwrap_or_default();
                let direct = same_island_sides(pos).any(|p| receiving_ports.contains(&p));
                if active && !has_cryo_outlet(direct, lines, &comp_info, &receiving_lines) {
                    rt.live.mixers_blocked.insert(pos);
                    if same_island_sides(pos).any(is_coolant_port)
                        || lines.iter().any(|id| rt.live.reactor_lines.contains(id))
                    {
                        rt.live.mixers_full_reactor.insert(pos);
                    }
                }
                // A single outlet is unambiguous. Multiple independent networks
                // keep separate balances and must not be assigned a shared id.
                let line = match lines {
                    [id] => comp_info.get(id).copied().unwrap_or_default(),
                    _ => FluidNodeInfo::default(),
                };
                let running = active && rt.live.mixers_running.contains(&pos);
                rt.fluid_state.insert(pos, FluidNodeInfo {
                    fluid_kind: if active { 2 } else { 0 },
                    supply_per_sec: if running { CRYO_MIXER_RATE * mult } else { 0 },
                    ..line
                });
            }
            _ => {}
        }
    }
    let users: Vec<([i32; 3], bool)> = rt
        .machines
        .iter()
        .filter_map(|(&p, id)| match id.as_str() {
            "baf2:centrifuge" | "baf2:synthesizer" => Some((p, false)),
            "baf2:reactor_port" => Some((p, true)),
            _ => None,
        })
        .collect();
    for (pos, takes_cryo) in users {
        let mut best = same_island_sides(pos)
            .filter(|n| comp_of.contains_key(n) || maker_net.contains_key(n) || mixer_active.contains_key(n))
            .filter_map(|n| rt.fluid_state.get(&n).copied())
            .filter(|i| i.fluid_kind == 1 || (takes_cryo && i.fluid_kind == 2))
            .max_by_key(|i| (i.fluid_kind, i.supply_per_sec, i.stored))
            .unwrap_or_default();
        if best.fluid_kind == 0 && has_adjacent_water(&*host, level, pos) {
            best = FluidNodeInfo {
                fluid_kind: 1,
                supply_per_sec: 40,
                ..FluidNodeInfo::default()
            };
        }
        if best.fluid_kind > 0 {
            rt.watered.insert(pos);
        }
        rt.fluid_state.insert(pos, best);
    }

    // 8. CRITICAL 3D VISUAL SYNC (diff-cached so static pipes/tanks emit ZERO chunk packets!)
    let pipe_positions: Vec<[i32; 3]> = rt
        .machines
        .iter()
        .filter(|(_, id)| id.as_str() == "baf2:fluid_pipe")
        .map(|(&p, _)| p)
        .collect();

    for pos in pipe_positions {
        let conn = |off: [i32; 3]| -> bool {
            let n = [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]];
            rt.machines
                .get(&n)
                .is_some_and(|nid| is_pipe_connectable(nid))
                || level
                    .block(&*host, n)
                    .is_some_and(|k| is_pipe_connectable(&k.id(&*host)))
        };
        let down = conn([0, -1, 0]);
        let up = conn([0, 1, 0]);
        let north = conn([0, 0, -1]);
        let south = conn([0, 0, 1]);
        let west = conn([-1, 0, 0]);
        let east = conn([1, 0, 0]);
        let fkind = rt
            .fluid_state
            .get(&pos)
            .map(|fi| fi.fluid_kind)
            .unwrap_or(0);
        let fluid_str = fluid_kind_key(fkind);
        // Horizon resets omitted properties to false -> ALWAYS specify all 7 properties!
        let state_str = format!(
            "baf2:fluid_pipe[down={down},east={east},fluid={fluid_str},north={north},south={south},up={up},west={west}]"
        );
        if rt.last_pipe_visual.get(&pos).map(String::as_str) != Some(state_str.as_str())
            && let Some(state_id) = host.block_state_id(&state_str)
        {
            if !level
                .block(&*host, pos)
                .is_some_and(|k| k.id(&*host) == "baf2:fluid_pipe")
            {
                rt.machines.remove(&pos);
                rt.last_pipe_visual.remove(&pos);
                rt.fluid_state.remove(&pos);
                continue;
            }
            let _ = level.set_block(
                host,
                pos,
                state_id,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
            );
            rt.last_pipe_visual.insert(pos, state_str);
        }
    }

    let tank_positions: Vec<[i32; 3]> = rt
        .machines
        .iter()
        .filter(|(_, id)| id.as_str() == "baf2:fluid_tank")
        .map(|(&p, _)| p)
        .collect();

    for pos in tank_positions {
        let fi = rt.fluid_state.get(&pos).copied().unwrap_or_default();
        let fluid_str = fluid_kind_key(fi.fluid_kind);
        let level_str = if fi.fluid_kind == 0 || fi.cap == 0 || fi.stored == 0 {
            "l0"
        } else {
            let ratio = (fi.stored as f64) / (fi.cap as f64);
            if ratio < 0.25 {
                "l1"
            } else if ratio < 0.55 {
                "l2"
            } else if ratio < 0.85 {
                "l3"
            } else {
                "l4"
            }
        };
        let state_str = format!("baf2:fluid_tank[fluid={fluid_str},level={level_str}]");
        if rt.last_tank_visual.get(&pos).map(String::as_str) != Some(state_str.as_str())
            && let Some(state_id) = host.block_state_id(&state_str)
        {
            if !level
                .block(&*host, pos)
                .is_some_and(|k| k.id(&*host) == "baf2:fluid_tank")
            {
                rt.machines.remove(&pos);
                rt.last_tank_visual.remove(&pos);
                rt.fluid_state.remove(&pos);
                continue;
            }
            let _ = level.set_block(
                host,
                pos,
                state_id,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
            );
            rt.last_tank_visual.insert(pos, state_str);
        }
    }

    // Prune visual caches for removed blocks
    rt.last_pipe_visual
        .retain(|p, _| rt.machines.get(p).is_some_and(|id| id == "baf2:fluid_pipe"));
    rt.last_tank_visual
        .retain(|p, _| rt.machines.get(p).is_some_and(|id| id == "baf2:fluid_tank"));
    rt.last_silo_visual.retain(|p, _| {
        rt.machines
            .get(p)
            .is_some_and(|id| matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo"))
    });
}

pub(crate) fn distribute_tank_storage(
    tank_map: &mut HashMap<[i32; 3], (u8, u32)>,
    tanks: &[[i32; 3]],
    fluid_kind: u8,
    total_stored: u32,
) {
    if tanks.is_empty() {
        return;
    }
    let per = total_stored / (tanks.len() as u32);
    let mut rem = total_stored % (tanks.len() as u32);
    for &tp in tanks {
        let extra = if rem > 0 {
            rem -= 1;
            1
        } else {
            0
        };
        tank_map.insert(tp, (fluid_kind, (per + extra).min(FLUID_TANK_CAP)));
    }
}

/// Resolves combined coolant supply & tank storage connected to any `coolant` port of a reactor.
pub(crate) fn reactor_coolant_info(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    det: &reactor::DetectedReactor,
) -> (reactor::ReactorCoolantInfo, Vec<u32>) {
    let mut seen_nets: HashSet<u32> = HashSet::new();
    let mut net_ids: Vec<u32> = Vec::new();
    let mut kind = 0u8;
    let mut supply = 0u32;
    let mut net_stored = 0u32;
    let mut net_cap = 0u32;

    for port in &det.ports {
        if port.mode % 4 != 2 {
            continue;
        }
        for d in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let n = [port.pos[0] + d[0], port.pos[1] + d[1], port.pos[2] + d[2]];
            if !border_guard::same_slot_xz(port.pos, n) {
                continue;
            }
            if let Some(fi) = rt.fluid_state.get(&n)
                && fi.fluid_kind > 0
            {
                if fi.network_id > 0 {
                    if seen_nets.insert(fi.network_id) {
                        net_ids.push(fi.network_id);
                        kind = kind.max(fi.fluid_kind);
                        supply = supply.saturating_add(fi.supply_per_sec.saturating_sub(fi.used_per_sec));
                        net_stored = net_stored.saturating_add(fi.stored);
                        net_cap = net_cap.saturating_add(fi.cap);
                    }
                } else {
                    kind = kind.max(fi.fluid_kind);
                    supply = supply.saturating_add(fi.supply_per_sec);
                }
            } else if level
                .block(host, n)
                .is_some_and(|k| k.id(host) == "minecraft:water")
            {
                kind = kind.max(1);
                supply = supply.saturating_add(40);
            }
        }
    }

    (
        reactor::ReactorCoolantInfo {
            coolant_kind: kind,
            supply_per_sec: supply,
            network_stored: net_stored,
            network_cap: net_cap,
        },
        net_ids,
    )
}

/// Deduplicates network IDs touching a single Coolant Mixer so multiple adjacent pipes belonging
/// to the same fluid network NEVER multiply a mixer's Cryo flow rate (`P0-09`).
pub(crate) fn dedup_network_ids(lines: &mut Vec<u32>) {
    lines.sort_unstable();
    lines.dedup();
}

/// Drains `amount` fluid units cleanly across the given fluid networks' tanks.
pub(crate) fn drain_fluid_networks(rt: &mut FactoryRuntime, net_ids: &[u32], mut amount: u32) -> u32 {
    let mut drained = 0u32;
    for &nid in net_ids {
        if amount == 0 {
            break;
        }
        if let Some(net) = rt.fluid_networks.get_mut(&nid)
            && net.stored > 0
        {
            let take = amount.min(net.stored);
            net.stored -= take;
            amount -= take;
            drained += take;
            distribute_tank_storage(
                &mut rt.persisted.fluid_tank_stored,
                &net.tanks,
                net.fluid_kind,
                net.stored,
            );
        }
    }
    drained
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactor_only_accepts_cryo_with_room_or_actual_demand() {
        let mut st = reactor::ReactorState::default();
        assert!(!reactor_has_room(&st, 45500, 17));
        st.complete = true;
        assert!(reactor_has_room(&st, 45500, 17));
        st.water_stored = 45500;
        assert!(!reactor_has_room(&st, 45500, 17));
        st.running = true;
        assert!(!reactor_has_room(&st, 45500, 17));
        st.fuel_pellets = 2;
        assert!(reactor_has_room(&st, 45500, 17));
        st.power_pct = 0;
        assert!(!reactor_has_room(&st, 45500, 17));
        st.power_pct = 30;
        st.waste_stored = 17;
        assert!(!reactor_has_room(&st, 45500, 17));
    }

    #[test]
    fn cryo_needs_storage_or_a_formed_reactor() {
        let water = FluidNodeInfo { fluid_kind: 1, cap: 2000, ..Default::default() };
        let full = FluidNodeInfo { fluid_kind: 2, stored: 2000, cap: 2000, ..Default::default() };
        let open = FluidNodeInfo { stored: 1999, ..full };
        let pipe = FluidNodeInfo { fluid_kind: 2, ..Default::default() };
        let lines = HashMap::from([(1, water), (2, full), (3, open), (4, pipe)]);
        let no_ports = HashSet::new();
        for ids in [&[][..], &[1], &[2], &[4], &[99], &[2, 4], &[4, 2]] {
            assert!(!has_cryo_outlet(false, ids, &lines, &no_ports));
        }
        for ids in [&[3][..], &[2, 3], &[3, 2]] {
            assert!(has_cryo_outlet(false, ids, &lines, &no_ports));
        }
        assert!(has_cryo_outlet(true, &[], &lines, &no_ports));
        let reactors = HashSet::from([2, 4]);
        assert!(has_cryo_outlet(false, &[2], &lines, &reactors));
        assert!(has_cryo_outlet(false, &[4], &lines, &reactors));
        assert!(!has_cryo_outlet(false, &[1], &lines, &reactors));
    }

    #[test]
    fn dedup_network_ids_prevents_five_pipe_cryo_multiplier_exploit() {
        // One Coolant Mixer surrounded by 5 pipes of the same network id=7 must count network 7 ONCE.
        let mut lines = vec![7, 7, 7, 7, 7];
        dedup_network_ids(&mut lines);
        assert_eq!(lines, vec![7]);

        // Two distinct networks touching a mixer each receive the mixer's contribution once.
        let mut multi = vec![9, 4, 9, 4, 4];
        dedup_network_ids(&mut multi);
        assert_eq!(multi, vec![4, 9]);
    }
}
