//! Machine/multiblock/HUD snapshot builders, achievements, modal openers and holograms.

use super::*;

/// Detects a solid `2x2x2`..`12x12x12` Battery Cell multiblock starting from `seed_pos`.
pub(crate) fn detect_battery_multiblock(
    host: &dyn Host,
    level: LevelRef,
    seed_pos: [i32; 3],
) -> Option<([i32; 3], [u32; 3], bool, u64, Vec<[i32; 3]>)> {
    let bid = level.block(host, seed_pos)?.id(host);
    if bid != "baf2:battery_cell" {
        return None;
    }
    let mut visited: HashSet<[i32; 3]> = HashSet::new();
    let mut q: VecDeque<[i32; 3]> = VecDeque::new();
    visited.insert(seed_pos);
    q.push_back(seed_pos);
    let mut min_p = seed_pos;
    let mut max_p = seed_pos;
    while let Some(cur) = q.pop_front() {
        if visited.len() >= 1728 {
            break;
        }
        for i in 0..3 {
            min_p[i] = min_p[i].min(cur[i]);
            max_p[i] = max_p[i].max(cur[i]);
        }
        for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
            let n = [cur[0] + d[0], cur[1] + d[1], cur[2] + d[2]];
            if !border_guard::same_slot_xz(seed_pos, n) {
                continue;
            }
            if !visited.contains(&n)
                && level
                    .block(host, n)
                    .is_some_and(|k| k.id(host) == "baf2:battery_cell")
            {
                visited.insert(n);
                q.push_back(n);
            }
        }
    }
    let w = (max_p[0] - min_p[0] + 1) as u32;
    let h = (max_p[1] - min_p[1] + 1) as u32;
    let d = (max_p[2] - min_p[2] + 1) as u32;
    let vol = (w * h * d) as usize;
    let formed = (2..=12).contains(&w)
        && (2..=12).contains(&h)
        && (2..=12).contains(&d)
        && visited.len() == vol;
    let cap = if formed {
        battery_multiblock_capacity(w, h, d)
    } else {
        (visited.len() as u64) * 25_000
    };
    Some((min_p, [w, h, d], formed, cap, visited.into_iter().collect()))
}

pub(crate) fn build_battery_snapshot(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    pos: [i32; 3],
    player_opt: Option<PlayerRef>,
) -> Option<BatterySnapshot> {
    let (min_p, dims, formed, capacity, _) = detect_battery_multiblock(host, level, pos)?;
    let isl = SlotCoord::from_world_xz(pos[0], pos[2]);
    let plan_opt = rt
        .persisted
        .battery_plans
        .get(&min_p)
        .or_else(|| rt.persisted.battery_plans.get(&pos));
    if !formed || plan_opt.is_some_and(|p| p.plan_mode) {
        let plan = plan_opt.cloned().unwrap_or_default();
        let cells_have = player_opt
            .map(|p| v5_systems::count_item_inv_and_silos(host, rt, p, isl, "baf2:battery_cell"))
            .unwrap_or(0);
        return Some(v5_systems::build_battery_plan_snapshot(
            host, level, min_p, &plan, cells_have,
        ));
    }
    let stored = slot_power_get(rt, isl).round() as u64;
    let net = slot_power_net(rt, isl);
    let made = net.max(0.0).round() as u32;
    let used = (-net).max(0.0).round() as u32;
    let state = if stored >= capacity {
        "full"
    } else if net >= 0.5 {
        "charging"
    } else if net <= -0.5 && stored > 0 {
        "draining"
    } else {
        "steady"
    };
    Some(BatterySnapshot {
        origin_pos: min_p,
        dims,
        formed: true,
        capacity,
        stored: stored.min(capacity),
        made_per_s: made,
        used_per_s: used,
        net_per_s: net.round() as i32,
        state: state.into(),
        plan_mode: false,
        plan_dims: dims,
        guide_on: false,
        preview_cap: capacity,
        cells_need: 0,
        cells_have: 0,
        blocks_left: 0,
        wrong_count: 0,
    })
}

/// Scans N/E/S/W up to 3 blocks around a Particle Collider for aimed `baf2:laser` emitters.
pub(crate) fn is_collider_actively_running(rt: &FactoryRuntime, pos: [i32; 3], ready_lasers: u8) -> bool {
    if ready_lasers == 0 {
        return false;
    }
    let Some(st) = rt.persisted.colliders.get(&pos) else {
        return false;
    };
    let isl_slot = SlotCoord::from_world_xz(pos[0], pos[2]);
    let draw = (ready_lasers as f64) * COLLIDER_LASER_DRAW * 0.5;
    !st.hold
        && st.star_alloy >= 16
        && st.glow_dust >= 4
        && st.nova_out < 16
        && slot_power_get(rt, isl_slot) >= draw
}

/// Gives back the fuel of a burner that gets a Coupler: the stack in its fuel slot and the piece it
/// was burning. The slot shows the lightning bolt from then on.
fn refund_fuel(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    pos: [i32; 3],
    block_id: &str,
) -> bool {
    let Some(slot) = fuel_slot_of(block_id).and_then(|slot| u32::try_from(slot).ok()) else {
        return true;
    };
    if native_slots::refund_slots(host, level, player, pos, slot..slot + 1).is_err() {
        return false;
    }
    if let Some(fuel) = machine_ops::put_out_fire(rt, pos) {
        give_item(host, player, &fuel, 1);
    }
    true
}

/// Fits the Coupler `coupler_id`, already taken from the player, on the machine at `pos`. The one it
/// replaces and the fuel left in the machine go back to the player.
pub(crate) fn fit_coupler(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    pos: [i32; 3],
    block_id: &str,
    coupler_id: &str,
) {
    let Some((new_level, speed, watts)) = recipes::coupler_spec_for_item(coupler_id) else {
        return;
    };
    let watts = match block_id {
        "baf2:condenser" | "baf2:water_pump" => f64::from(horizon_baf2_proto::WATER_MAKER_POWER * speed),
        "baf2:coolant_mixer" => recipes::MIXER_POWER_PER_S * f64::from(speed),
        _ => watts,
    };
    if !refund_fuel(host, level, rt, player, pos, block_id) {
        give_item(host, player, coupler_id, 1);
        return;
    }
    if let Some(previous) = recipes::coupler_item_for_level(machine_ops::coupler_level_at(rt, pos)) {
        give_item(host, player, previous, 1);
    }
    rt.persisted.coupler_levels.insert(pos, new_level);
    rt.persisted.electrified.insert(pos);
    rt.dirty = true;
    play_oneshot(host, level, rt, player, "baf2:power_pulse", 0.78, 1.1 + 0.08 * f32::from(new_level));
    spawn_particle(
        host,
        level,
        |pal| pal.electric_spark,
        [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 1.1, f64::from(pos[2]) + 0.5],
        [0.35, 0.25, 0.35],
        0.06,
        12,
    );
    set_toast(
        rt,
        player.uuid(),
        format!("{} -> {} ({speed}x, {watts:.0} W/s)", short_name(block_id), short_name(coupler_id)),
    );
}

/// Scans N/E/S/W up to 3 blocks around a Particle Collider for aimed `baf2:laser` emitters.
/// Returns `(slot_states, laser_dists, ready_count)` where slot states are:
/// `0 = empty`, `1 = ready (aimed, idle)`, `2 = aimed/firing`, `3 = blocked`, `4 = aimed wrong`.
pub(crate) fn scan_collider_lasers(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> ([u8; 4], [u8; 4], u8) {
    // Cardinal order: 0=North(-Z, laser must face south), 1=East(+X, west), 2=South(+Z, north), 3=West(-X, east)
    let dirs: [([i32; 3], &str); 4] = [
        ([0, 0, -1], "south"),
        ([1, 0, 0], "west"),
        ([0, 0, 1], "north"),
        ([-1, 0, 0], "east"),
    ];
    let mut slots = [0u8; 4];
    let mut dists = [0u8; 4];
    let mut ready = 0u8;
    for (idx, &(delta, need_facing)) in dirs.iter().enumerate() {
        let mut found = 0u8;
        let mut fdist = 0u8;
        for dist in 1i32..=3 {
            let p = [pos[0] + delta[0] * dist, pos[1], pos[2] + delta[2] * dist];
            if !border_guard::same_slot_xz(pos, p) {
                break;
            }
            let bid = level
                .block(host, p)
                .map(|k| k.id(host))
                .unwrap_or_else(|| "minecraft:air".into());
            if bid == "baf2:laser" {
                let facing = level
                    .block_property(host, p, "facing")
                    .unwrap_or_default();
                found = if facing == need_facing { 2 } else { 4 };
                fdist = dist as u8;
                break;
            } else if !matches!(
                bid.as_str(),
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
            ) {
                found = 3; // blocked
                fdist = dist as u8;
                break;
            }
        }
        slots[idx] = found;
        dists[idx] = fdist;
        if found == 2 {
            ready += 1;
        }
    }
    (slots, dists, ready)
}

pub(crate) fn build_collider_snapshot(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    pos: [i32; 3],
) -> ColliderSnapshot {
    let st = rt.persisted.colliders.get(&pos).cloned().unwrap_or_default();
    let (mut slots, dists, ready) = scan_collider_lasers(host, level, pos);
    let isl = SlotCoord::from_world_xz(pos[0], pos[2]);
    let power_ok = slot_power_get(rt, isl) >= (ready as f64) * COLLIDER_LASER_DRAW * 0.5;
    let has_inputs = st.star_alloy >= 16 && st.glow_dust >= 4;
    let firing = if !st.hold && ready > 0 && power_ok && has_inputs && st.nova_out < 16 {
        ready
    } else {
        for s in &mut slots {
            if *s == 2 {
                *s = 1; // ready (aimed & unobstructed) but not firing
            }
        }
        0
    };
    let focus_per_s = COLLIDER_FOCUS_BY_LASERS[(firing as usize).min(4)];
    let state = if st.hold {
        "On Hold — paused for Core Charge".to_owned()
    } else if ready == 0 {
        "No Lasers (place 1-4 Lasers 1-3 blocks N/E/S/W)".to_owned()
    } else if st.star_alloy < 16 {
        format!("Waiting for {} Star Alloy", 16 - st.star_alloy)
    } else if st.glow_dust < 4 {
        format!("Waiting for {} Glow Dust", 4 - st.glow_dust)
    } else if !power_ok {
        format!("Waiting for ⚡ {} power/s", format_compact_rate((ready as u32) * 5_000))
    } else if st.nova_out >= 16 {
        "Output Full (16/16 Nova Matter)".to_owned()
    } else {
        let pct = ((st.focus as f64 / COLLIDER_NOVA_FOCUS as f64) * 100.0).min(100.0) as u32;
        format!("Focusing Nova Matter ({pct}%)")
    };
    ColliderSnapshot {
        pos,
        focus: st.focus,
        focus_need: COLLIDER_NOVA_FOCUS,
        focus_per_s,
        lasers_firing: firing,
        laser_slots: slots,
        laser_dists: dists,
        lasers_ready: ready,
        star_alloy: st.star_alloy,
        glow_dust: st.glow_dust,
        nova_out: st.nova_out,
        hold: st.hold,
        state,
        power_draw: (firing as u32) * 5_000,
    }
}

pub(crate) fn build_water_net_snapshot(rt: &FactoryRuntime, pos: [i32; 3]) -> WaterNetSnapshot {
    let fi = rt.fluid_state.get(&pos).copied().unwrap_or_default();
    let mut pipes = 0u32;
    let mut makers = 0u32;
    let mut users = 0u32;
    if fi.network_id > 0 {
        for (&p, info) in &rt.fluid_state {
            if info.network_id == fi.network_id {
                match rt.machines.get(&p).map(String::as_str) {
                    Some("baf2:fluid_pipe") => pipes += 1,
                    Some("baf2:condenser" | "baf2:water_pump" | "baf2:coolant_mixer") => {
                        makers += 1
                    }
                    Some("baf2:centrifuge" | "baf2:synthesizer" | "baf2:reactor_port") => {
                        users += 1
                    }
                    _ => {}
                }
            }
        }
    }
    let used = fi.used_per_sec;
    let net = fi.supply_per_sec as i32 - used as i32;
    let status = if fi.fluid_kind == 0 {
        "Empty — connect a Condenser or Coolant Mixer"
    } else if fi.fluid_kind == 2 {
        "Cryo Coolant Network (2x Reactor Cooling, 0.001/W)"
    } else {
        "Water Network (0.005/W Reactor Cooling)"
    };
    WaterNetSnapshot {
        pos,
        fluid_kind: fi.fluid_kind,
        stored: fi.stored,
        cap: fi.cap,
        made_per_s: fi.supply_per_sec,
        used_per_s: used,
        net_per_s: net,
        makers: makers.max(if fi.supply_per_sec > 0 { 1 } else { 0 }),
        users,
        tanks: fi.tanks,
        pipes,
        status: status.into(),
    }
}

pub(crate) fn terminal_category_for_item(item_id: &str) -> u8 {
    if item_id.contains("uranium")
        || item_id.contains("plutonium")
        || item_id.contains("spent")
        || item_id.contains("reactor")
        || item_id.contains("graphite")
        || item_id.contains("fuel_rod")
        || item_id.contains("coolant")
        || item_id.contains("nova")
        || item_id.contains("glow_dust")
    {
        5
    } else if item_id.contains("raw_") || item_id.contains("_grit") || item_id.contains("_dust") || item_id.contains("coal") {
        1
    } else if item_id.contains("ingot") || item_id.contains("_bar") || item_id.contains("star_alloy") || item_id.contains("glass") {
        2
    } else if item_id.contains("plate")
        || item_id.contains("wire")
        || item_id.contains("motor")
        || item_id.contains("board")
        || item_id.contains("hull")
        || item_id.contains("coupler")
        || item_id.contains("cell")
        || item_id.contains("lens")
        || item_id.contains("exchanger")
    {
        3
    } else if item_id.contains("wheat") || item_id.contains("biomass") || item_id.contains("log") || item_id.contains("fertiliser") {
        4
    } else {
        0
    }
}

pub(crate) fn build_terminal_snapshot(
    rt: &FactoryRuntime,
    slot: SlotCoord,
    is_pocket: bool,
) -> TerminalSnapshot {
    let mut totals: BTreeMap<String, u32> = BTreeMap::new();
    let mut silo_count = 0u32;
    for (&pos, id) in &rt.machines {
        if !matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo") {
            continue;
        }
        if !slot.contains_xz(pos) {
            continue;
        }
        silo_count += 1;
        if let Some(s) = rt.persisted.silos.get(&pos)
            && !s.item.is_empty()
            && s.count > 0
        {
            *totals.entry(s.item.clone()).or_default() += s.count;
        }
    }
    let mut entries: Vec<TerminalEntry> = totals
        .into_iter()
        .map(|(item_id, count)| TerminalEntry {
            label: short_name(&item_id),
            category: terminal_category_for_item(&item_id),
            item_id,
            count,
        })
        .collect();
    entries.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
    TerminalSnapshot {
        is_pocket,
        silo_count,
        entries,
    }
}


pub(crate) fn build_block_snapshot(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    pos: [i32; 3],
) -> Option<BlockSnapshot> {
    let block_key = level.block(host, pos)?;
    let block_id = block_key.id(host);
    if matches!(
        block_id.as_str(),
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    ) {
        return None;
    }
    let category = classify_block(&block_id);
    let facing = level
        .block_property(host, pos, "facing")
        .unwrap_or_else(|| "none".to_owned());
    let electrified = rt.persisted.electrified.contains(&pos)
        || rt.persisted.coupler_levels.get(&pos).copied().unwrap_or(0) > 0;
    let coupler_level = rt
        .persisted
        .coupler_levels
        .get(&pos)
        .copied()
        .unwrap_or(if rt.persisted.electrified.contains(&pos) { 1 } else { 0 });
    let couplable = recipes::is_electrifiable_machine(&block_id) || machine_ops::coupler_level_at(rt, pos) > 0;
    let water_connected = rt.watered.contains(&pos);
    let slots = rt.persisted.machine_slots.get(&pos);
    let silo = rt.persisted.silos.get(&pos);
    let filter_item = rt.persisted.sorting_filters.get(&pos).cloned();
    let assembler_target = rt
        .persisted
        .assembler_targets
        .get(&pos)
        .cloned()
        .or_else(|| (block_id == "baf2:assembler").then(|| ASSEMBLER_TARGETS[0].to_owned()));
    let splitter_mode = rt.persisted.splitter_modes.get(&pos).copied().unwrap_or(0);
    let reactor_port_mode = rt
        .persisted
        .reactor_port_modes
        .get(&pos)
        .copied()
        .unwrap_or_else(|| {
            match level.block_property(host, pos, "mode").as_deref() {
                Some("output") => 1,
                Some("coolant") => 2,
                Some("power") => 3,
                _ => 0,
            }
        })
        % 4;

    // Live Reactor multiblock inspection when hovering ANY reactor part (frame, glass, port, uranium, graphite)
    let mut reactor_valid = false;
    let mut reactor_temp = slots.map(|s| s.reactor_temp).unwrap_or(25);
    let mut reactor_mw = 0i32;
    let mut reactor_coolant = slots.map(|s| s.reactor_coolant).unwrap_or(0);
    let mut reactor_dims_label: Option<String> = None;
    let isl_slot = SlotCoord::from_world_xz(pos[0], pos[2]);
    use horizon_baf2_proto::MachineActivity as Activity;
    let mut activity = rt.live.visuals.get(&pos).copied();
    let isl_power_full = reactor::is_nuclear_block(&block_id)
        && slot_power_get(rt, isl_slot) >= power_capacity_for_slot(rt, isl_slot) * 0.99;

    if reactor::is_nuclear_block(&block_id)
        && let Some(snap) = reactor::build_snapshot(
            host,
            level,
            &rt.persisted.reactor_port_modes,
            &rt.persisted.reactors,
            pos,
            |det| reactor_coolant_info(host, level, rt, det).0,
            isl_power_full,
        ) {
            if snap.overheating {
                activity = Some(Activity::Danger);
            }
            reactor_valid = snap.valid;
            reactor_temp = snap.temp_c;
            reactor_mw = snap.power_mw;
            reactor_coolant = snap.coolant_pct;
            reactor_dims_label = Some(format!(
                "{}x{}x{} · {}U/{}G/{}H2O · {}% ({})",
                snap.dims[0],
                snap.dims[1],
                snap.dims[2],
                snap.uranium_blocks,
                snap.graphite_blocks,
                snap.water_blocks,
                snap.heat_pct,
                reactor_heat_label(snap.heat_pct)
            ));
        }

    // Fluid network telemetry for WAILA & Machine Panels (`fluid_pipe`, `fluid_tank`, `condenser`, `water_pump`, `coolant_mixer`, `centrifuge`, `synthesizer`, `reactor_port`)
    let (fluid_kind, fluid_stored, fluid_cap, fluid_rate) = if matches!(
        block_id.as_str(),
        "baf2:fluid_pipe"
            | "baf2:fluid_tank"
            | "baf2:condenser"
            | "baf2:water_pump"
            | "baf2:coolant_mixer"
            | "baf2:centrifuge"
            | "baf2:synthesizer"
            | "baf2:reactor_port"
    ) {
        let fi = rt.fluid_state.get(&pos).copied().unwrap_or_default();
        (fi.fluid_kind, fi.stored, fi.cap, fi.supply_per_sec)
    } else {
        (0, 0, 0, 0)
    };

    // Dual fluid bars for Coolant Mixer (`Water in` + `Cryo out`)
    let mut water_in_stored = 0u32;
    let mut water_in_cap = 0u32;
    let mut cryo_out_stored = 0u32;
    let mut cryo_out_cap = 0u32;
    let mut water_rate_net = 0i32;
    let mut cryo_rate_net = 0i32;
    if block_id == "baf2:coolant_mixer" {
        for d in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, 1, 0], [0, -1, 0]] {
            let np = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
            if let Some(nfi) = rt.fluid_state.get(&np) {
                if nfi.fluid_kind == 1 && nfi.cap >= water_in_cap {
                    water_in_stored = nfi.stored;
                    water_in_cap = nfi.cap;
                    water_rate_net = nfi.supply_per_sec as i32;
                } else if nfi.fluid_kind == 2 && nfi.cap >= cryo_out_cap {
                    cryo_out_stored = nfi.stored;
                    cryo_out_cap = nfi.cap;
                    cryo_rate_net = nfi.supply_per_sec as i32;
                }
            }
        }
        if cryo_out_cap == 0 && fluid_kind == 2 {
            cryo_out_stored = fluid_stored;
            cryo_out_cap = fluid_cap;
            cryo_rate_net = fluid_rate as i32;
        }
    } else if matches!(block_id.as_str(), "baf2:centrifuge" | "baf2:synthesizer" | "baf2:condenser" | "baf2:water_pump") {
        water_in_stored = fluid_stored;
        water_in_cap = fluid_cap;
        water_rate_net = fluid_rate as i32;
    }

    // Crop Harvester 3x3 field telemetry (directly behind its facing direction)
    let mut field_planted = 0u32;
    let mut field_ripe = 0u32;
    if block_id == "baf2:crop_harvester" {
        let back = facing_delta(opposite_facing(&facing));
        let side = facing_delta(left_facing(&facing));
        for dist in 1i32..=3 {
            for off in -1i32..=1 {
                let cp = [
                    pos[0] + back[0] * dist + side[0] * off,
                    pos[1],
                    pos[2] + back[2] * dist + side[2] * off,
                ];
                if let Some(ck) = level.block(host, cp) {
                    let cid = ck.id(host);
                    if cid == "minecraft:wheat" || cid == "minecraft:carrots" || cid == "minecraft:potatoes" {
                        field_planted += 1;
                        if level.block_property(host, cp, "age").as_deref() == Some("7") {
                            field_ripe += 1;
                        }
                    }
                }
            }
        }
    }

    // Native BlockEntity slot telemetry (real persistent container slots for all 21 machines!)
    let has_native_slots = native_slots::slot_layout(&block_id).is_some();
    let (input_item, input_count) = if has_native_slots {
        match native_slots::first_input_item(host, level, pos, &block_id) {
            Some((id, cnt)) => (Some(id), cnt),
            None => (None, 0),
        }
    } else {
        (slots.and_then(|s| s.input_item.clone()), slots.map(|s| s.input_count).unwrap_or(0))
    };
    let (fuel_item, fuel_count) = if has_native_slots {
        match native_slots::read_fuel_slot(host, level, pos, &block_id) {
            Some((id, cnt)) => (Some(id), cnt),
            None => (None, 0),
        }
    } else {
        (slots.and_then(|s| s.fuel_item.clone()), slots.map(|s| s.fuel_count).unwrap_or(0))
    };
    let (output_item, output_count) = if has_native_slots {
        match native_slots::peek_first_output(host, level, pos, &block_id) {
            Some((id, cnt)) => (Some(id), cnt),
            None => (None, 0),
        }
    } else {
        (slots.and_then(|s| s.output_item.clone()), slots.map(|s| s.output_count).unwrap_or(0))
    };

    let power_rate: i32 = match block_id.as_str() {
        "baf2:solar_panel" => machine_ops::solar_power_per_s(rt.live.night) as i32,
        "baf2:generator" => {
            if slots.is_some_and(|s| s.burn_ticks > 0) { 20 } else { 0 }
        }
        "baf2:volt_engine" => {
            if slots.is_some_and(|s| s.burn_ticks > 0) { 100 } else { 0 }
        }
        "baf2:reactor_frame" | "baf2:reactor_glass" | "baf2:reactor_port" => reactor_mw,
        "baf2:electric_drill" | "baf2:wire_mill" | "baf2:press" | "baf2:assembler" | "baf2:recycler" | "baf2:crop_harvester" => -8,
        "baf2:deep_drill" | "baf2:shatter_mill" => -24,
        "baf2:sky_tap" => -6,
        "baf2:synthesizer" => -20,
        "baf2:condenser" | "baf2:water_pump" => {
            if rt.live.makers_busy.contains(&pos) && !rt.live.makers_unpowered.contains(&pos) {
                -(horizon_baf2_proto::WATER_MAKER_POWER as i32) * recipes::coupler_divisor_and_power(coupler_level).0 as i32
            } else {
                0
            }
        }
        "baf2:centrifuge" => -50,
        "baf2:coolant_mixer" => {
            if rt.live.mixers_running.contains(&pos) {
                -(recipes::MIXER_POWER_PER_S as i32) * recipes::coupler_divisor_and_power(coupler_level).0 as i32
            } else {
                0
            }
        }
        "baf2:crystal_vat" => -100,
        "baf2:collider" => -5_000,
        _ if (category == BlockCategory::Processor || category == BlockCategory::Assembler)
            && electrified => {
                -(recipes::coupler_divisor_and_power(coupler_level).1 as i32)
            }
        _ => 0,
    };

    let deposit_yield = if matches!(
        block_id.as_str(),
        "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill"
    ) {
        level
            .block(host, [pos[0], pos[1] - 1, pos[2]])
            .and_then(|k| recipes::deposit_to_raw_ore(&k.id(host)))
            .map(short_name)
    } else {
        recipes::deposit_to_raw_ore(&block_id)
            .map(short_name)
            .or_else(|| match block_id.as_str() {
                "baf2:dusk_moss_stone" => Some("Dusk Moss".into()),
                "baf2:isotope_comet_block" => Some("Isotope Shard".into()),
                "baf2:comet_ore" => Some("Comet Shard".into()),
                "baf2:voltite_ore" => Some("Raw Voltite".into()),
                "baf2:uranium_ore" => Some("Raw Uranium".into()),
                _ => None,
            })
    };

    let isl_tier = rt.slot_progress(isl_slot).core_tier.max(1);
    let isl_diam = island_diameter_for_tier(isl_tier);

    let hint = match block_id.as_str() {
        "baf2:homestead_core"
        | "baf2:core_plinth"
        | "baf2:core_pylon"
        | "baf2:core_spire" => {
            format!(
                "{} · {isl_diam}x{isl_diam} · {}",
                horizon_baf2_proto::tier_display_name(isl_tier),
                waila_description(&block_id)
            )
        }
        "baf2:fluid_pipe" => {
            if fluid_kind > 0 {
                format!(
                    "{} · {}/s · Stock {}/{}",
                    fluid_kind_label(fluid_kind),
                    format_compact_rate(fluid_rate),
                    format_compact_rate(fluid_stored),
                    format_compact_rate(fluid_cap)
                )
            } else {
                waila_description(&block_id).into()
            }
        }
        "baf2:fluid_tank" => {
            if fluid_kind > 0 {
                format!(
                    "{} · {}/{} ({}/s)",
                    fluid_kind_label(fluid_kind),
                    format_compact_rate(fluid_stored),
                    format_compact_rate(fluid_cap),
                    format_compact_rate(fluid_rate)
                )
            } else {
                waila_description(&block_id).into()
            }
        }
        "baf2:reactor_port" => format!(
            "Mode: {} · Wrench: Fuel/Waste/Water or Cryo/Power · Right-click: Reactor",
            reactor_port_mode_label(reactor_port_mode)
        ),
        "baf2:reactor_frame" | "baf2:reactor_glass" | "baf2:reactor_blueprint" => {
            if let Some(d) = reactor_dims_label {
                format!("Reactor {d} · Right-click: Reactor UI")
            } else {
                waila_description(&block_id).into()
            }
        }
        _ => waila_description(&block_id).into(),
    };

    let mob_cage_type = if block_id == "baf2:mob_farm" {
        input_item
            .as_deref()
            .and_then(recipes::mob_name_for_cage_item)
            .map(str::to_owned)
            .or_else(|| rt.persisted.mob_farm_mobs.get(&pos).cloned())
    } else {
        rt.persisted.mob_farm_mobs.get(&pos).cloned()
    };
    let mob_void_mask = rt.persisted.mob_farm_void.get(&pos).copied().unwrap_or(0);
    let synth_plant = rt.persisted.synth_plants.get(&pos).cloned();
    let outputs_full = if has_native_slots {
        native_slots::all_outputs_full(host, level, pos, &block_id)
    } else {
        slots.is_some_and(|s| s.output_count >= 64)
    };
    // What a Tree Cutter is waiting for on the block behind it, when it is not a tree.
    let cutter_wait: Option<String> = if block_id == "baf2:tree_cutter" {
        let back = facing_delta(opposite_facing(&facing));
        let target = [pos[0] + back[0], pos[1], pos[2] + back[2]];
        match trees::cutter_target(host, level, target) {
            trees::CutterTarget::Tree(_) => None,
            trees::CutterTarget::Growing(_) => Some(match rt.trees.sapling_ticks_left(target, rt.tick) {
                Some(left) => format!("Sapling growing · {} s", left.div_ceil(20)),
                None => "Sapling growing".to_owned(),
            }),
            trees::CutterTarget::Plantable => Some("Plant a Sapling behind it".to_owned()),
            trees::CutterTarget::Nothing => Some("Needs a tree on dirt behind".to_owned()),
        }
    } else {
        None
    };
    let stalled_reason = if block_id == "baf2:water_pump" && !water_connected {
        Some("Needs adjacent water".into())
    } else if matches!(block_id.as_str(), "baf2:centrifuge" | "baf2:synthesizer" | "baf2:coolant_mixer") && !water_connected {
        Some("Needs Water pipe".into())
    } else if block_id == "baf2:coolant_mixer" && rt.live.mixers_blocked.contains(&pos) {
        Some(if rt.live.mixers_full_reactor.contains(&pos) {
            "Cryo buffer full"
        } else if cryo_out_cap > 0 && cryo_out_stored >= cryo_out_cap {
            "Cryo tank full"
        } else {
            "Connect a Cryo outlet"
        }.into())
    } else if rt.live.water_short.contains(&pos) {
        Some("Not enough Water".into())
    } else if let Some(why) = (block_id == "baf2:sky_tap")
        .then(|| machine_ops::sky_tap_misplaced(host, level, pos))
        .flatten()
    {
        Some(why.into())
    } else if rt.live.makers_unpowered.contains(&pos) {
        Some("No Island Power".into())
    } else if outputs_full {
        Some("Output full".into())
    } else if let Some(wait) = cutter_wait {
        Some(wait)
    } else if matches!(block_id.as_str(), "baf2:burner_drill" | "baf2:tree_cutter")
        && electrified
        && slot_power_get(rt, isl_slot) < 1.0
    {
        Some("No Island Power".into())
    } else if matches!(block_id.as_str(), "baf2:burner_drill" | "baf2:tree_cutter")
        && !electrified
        && fuel_count == 0
        && slots.is_none_or(|s| s.burn_ticks == 0)
    {
        Some("Needs fuel: Coal or Logs".into())
    } else if matches!(block_id.as_str(), "baf2:generator" | "baf2:volt_engine")
        && fuel_count == 0
        && slots.is_none_or(|s| s.burn_ticks == 0)
    {
        Some(if block_id == "baf2:volt_engine" { "Needs Voltite Cell".into() } else { "Needs Coal or Charcoal".into() })
    } else if matches!(block_id.as_str(), "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln")
        && electrified
        && slot_power_get(rt, isl_slot) < 1.0
    {
        Some("No Island Power".into())
    } else if matches!(block_id.as_str(), "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln")
        && !electrified
        && fuel_count == 0
        && slots.is_none_or(|s| s.burn_ticks == 0)
        && input_count > 0
    {
        Some(if block_id == "baf2:alloy_kiln" { "Needs Coal or Charcoal".into() } else { "Needs fuel: Coal or Logs".into() })
    } else if let Some(why) = input_item.as_deref().and_then(|item| {
        machine_ops::idle_reason(rt, pos, &block_id, (item, input_count), slot_power_get(rt, isl_slot), |out, count| {
            native_slots::outputs_can_accept(host, level, pos, &block_id, out, count)
        })
    }) {
        Some(why)
    } else if block_id == "baf2:mob_farm" && mob_cage_type.is_none() {
        Some("Insert a Caged creature".into())
    } else if matches!(block_id.as_str(), "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill")
        && level
            .block(host, [pos[0], pos[1] - 1, pos[2]])
            .and_then(|k| recipes::deposit_to_raw_ore(&k.id(host)))
            .is_none()
    {
        Some("Place on an Ore Deposit".into())
    } else {
        None
    };
    let stalled_reason = match activity {
        Some(Activity::NoPower) => Some("No Island Power".into()),
        Some(Activity::OutputFull) if block_id == "baf2:coolant_mixer" && stalled_reason.is_some() => stalled_reason,
        Some(Activity::OutputFull) => Some("Output full".into()),
        Some(Activity::NoInput) => stalled_reason.or_else(|| Some("Missing input".into())),
        Some(Activity::Paused) => Some("Paused".into()),
        Some(Activity::Danger) => Some("Reactor overheating".into()),
        Some(Activity::Running) => None,
        _ if recipes::is_belt_block(&block_id) && rt.belts.held_at_exit(pos) => Some("Belt exit blocked".into()),
        _ => stalled_reason,
    };
    let sc = silo_cap_for_id(&block_id);

    let mut slot_occupied_mask = 0u16;
    if let Some(menu_id) = machine_menu_for_block(&block_id) {
        let n_slots = horizon_baf2_proto::slot_coords_for_menu(menu_id).len().min(16);
        for si in 0..n_slots {
            if native_slots::read_slot(host, level, pos, si as u32).is_some() {
                slot_occupied_mask |= 1u16 << si;
            }
        }
    }

    let product = input_item
        .as_deref()
        .and_then(|item| machine_ops::product_of(rt, pos, &block_id, item, true, rt.tick))
        .map(|(item, count, _, _)| (item.to_owned(), count));

    Some(BlockSnapshot {
        activity,
        pos,
        display_name: short_name(&block_id),
        block_id,
        category,
        facing,
        electrified,
        water_connected,
        progress: slots.map(|s| s.progress).unwrap_or(0),
        max_progress: slots.map(|s| s.max_progress.max(1)).unwrap_or(40),
        burn_ticks: slots.map(|s| s.burn_ticks).unwrap_or(0),
        power_rate,
        input_item,
        input_count,
        fuel_item,
        fuel_count,
        output_item,
        output_count,
        silo_item: silo.filter(|s| !s.item.is_empty()).map(|s| s.item.clone()),
        silo_count: silo.map(|s| s.count).unwrap_or(0),
        silo_cap: sc,
        silo_locked: silo.is_some_and(|s| s.locked),
        filter_item,
        assembler_target,
        splitter_mode,
        reactor_port_mode,
        reactor_temp,
        reactor_valid,
        reactor_mw,
        reactor_coolant,
        deposit_yield,
        hint,
        fluid_kind,
        fluid_stored,
        fluid_cap,
        fluid_rate,
        coupler_level,
        couplable,
        mob_cage_type,
        mob_void_mask,
        synth_plant,
        stalled_reason,
        field_planted,
        field_ripe,
        water_in_stored,
        water_in_cap,
        cryo_out_stored,
        cryo_out_cap,
        water_rate_net,
        cryo_rate_net,
        slot_occupied_mask,
        product,
    })
}

pub(crate) fn build_hud_sync(
    host: &dyn Host,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    uuid: u128,
) -> HudSync {
    let player_opt = host.player(uuid);
    let dim_id = player_opt
        .map(|p| player_dim_id(host, p))
        .unwrap_or_else(|| DIM_ISLANDS.to_owned());
    let home_slot = rt.slot_for_player(uuid);
    let prog = rt.player_progress(uuid);
    let active_island: u8 = 0;
    let is_sandbox_island = false;
    let tier = prog.core_tier.clamp(1, MAX_CORE_TIER);
    let effective_tier = if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
        MAX_CORE_TIER
    } else {
        tier
    };
    let cur_spec = current_tier_spec(tier);
    let next_spec = next_tier_spec(tier);
    let core_reqs = next_spec
        .map(|ns| {
            ns.requirements
                .iter()
                .map(|&(id, req)| CoreReqProgress {
                    item_id: id.to_owned(),
                    label: short_name(id),
                    delivered: prog.core_delivered.get(id).copied().unwrap_or(0),
                    required: req,
                })
                .collect()
        })
        .unwrap_or_default();

    let forge_order = forge::current_order(&prog).title();
    let (forge_parts_in, forge_parts) = forge::parts_in(&prog);
    let (machine_count, belt_count) = count_machines_and_belts_for_slot(rt, home_slot);
    let active_island_id = rt.player_home_island.get(&uuid).cloned().unwrap_or_default();
    let tick_now = rt.tick;
    let active_island_name = if active_island_id.is_empty() {
        String::new()
    } else if let Some((cached, at)) = rt.island_name_cache.get(&active_island_id)
        && tick_now.saturating_sub(*at) < 200
    {
        cached.clone()
    } else {
        let fetched = shared_world_db()
            .and_then(|db| db.find_island_by_id(&active_island_id).ok().flatten())
            .map(|r| r.name)
            .unwrap_or_default();
        if !fetched.is_empty() {
            rt.island_name_cache
                .insert(active_island_id.clone(), (fetched.clone(), tick_now));
        }
        fetched
    };
    let unclaimed_recovery_batches = if let Some(&(cnt, at)) = rt.recovery_count_cache.get(&uuid)
        && tick_now.saturating_sub(at) < 200
    {
        cnt
    } else {
        let fetched = shared_world_db()
            .and_then(|db| db.count_unclaimed_recovery_batches(&format_uuid_dashed(uuid)).ok())
            .unwrap_or(0);
        rt.recovery_count_cache.insert(uuid, (fetched, tick_now));
        fetched
    };
    let display_island_name = if active_island_name.is_empty() {
        format!("Mon Île ({},{})", home_slot.x, home_slot.z)
    } else {
        active_island_name.clone()
    };
    let pending_social_requests = rt.social.count_pending_requests_for(
        uuid,
        (!active_island_id.is_empty()).then_some(active_island_id.as_str()),
        rt.tick,
    );
    let islands: Vec<IslandSummary> = vec![IslandSummary {
        index: 0,
        name: display_island_name,
        core_tier: tier,
        machines: machine_count,
        belts: belt_count,
        active: true,
        is_sandbox: false,
    }];

    // Build chronological Main + Side Quests status (dirty-hashed per island_id so steady ticks skip 89 allocs!)
    let mut q_hash: u64 = u64::from(tier)
        ^ ((prog.quest_completed.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        ^ ((prog.quest_counts.len() as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9));
    for id in &prog.quest_completed {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        q_hash ^= h;
    }
    for (k, v) in &prog.quest_counts {
        let mut h = u64::from(*v).wrapping_mul(0x94d0_49bb_1331_11eb);
        for b in k.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        q_hash = q_hash.wrapping_add(h);
    }

    let (quests, main_quests_done, side_quests_done, next_main_focus) = if !active_island_id.is_empty()
        && let Some((cached_hash, cached_q, m_done, s_done, focus)) =
            rt.quest_hud_cache.get(&active_island_id)
        && *cached_hash == q_hash
    {
        (cached_q.clone(), *m_done, *s_done, focus.clone())
    } else {
        let mut quests: Vec<QuestProgress> = Vec::with_capacity(MAIN_QUESTS.len() + SIDE_QUESTS.len());
        let mut main_quests_done = 0u32;
        let mut side_quests_done = 0u32;
        let mut next_main_focus: Option<String> = None;

        for def in MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter()) {
            let completed = prog.quest_completed.contains(def.id);
            let cur = if completed {
                def.target
            } else {
                prog.quest_counts.get(def.id).copied().unwrap_or(0).min(def.target)
            };
            if completed {
                if def.is_side {
                    side_quests_done += 1;
                } else {
                    main_quests_done += 1;
                }
            } else if !def.is_side && next_main_focus.is_none() {
                next_main_focus = Some(format!(
                    "Q: {} ({}/{})",
                    def.title, cur, def.target
                ));
            }
            let (title_fr, objective_fr) = crate::recipes::quest_fr(def.id)
                .map(|(t, o)| (t.to_owned(), o.to_owned()))
                .unwrap_or_default();
            quests.push(QuestProgress {
                id: def.id.to_owned(),
                is_side: def.is_side,
                phase: def.phase,
                title: def.title.to_owned(),
                objective: def.objective.to_owned(),
                title_fr,
                objective_fr,
                current: cur,
                target: def.target,
                completed,
                reward_label: format!("+{}x {}", def.reward_count, short_name(def.reward_item)),
            });
        }
        if !active_island_id.is_empty() {
            rt.quest_hud_cache.insert(
                active_island_id.clone(),
                (
                    q_hash,
                    quests.clone(),
                    main_quests_done,
                    side_quests_done,
                    next_main_focus.clone(),
                ),
            );
        }
        (quests, main_quests_done, side_quests_done, next_main_focus)
    };

    let active_quest = if let Some(q) = next_main_focus {
        q
    } else if let Some(ns) = next_spec {
        format!("Core T{} ready to upgrade!", ns.tier)
    } else {
        format!("The Endless Forge: {forge_order} ({forge_parts_in}/{forge_parts})")
    };

    let player_level = player_opt
        .and_then(|p| EntityRef::from(p).level(host))
        .unwrap_or(level);

    let waila = rt
        .hover_pos
        .get(&uuid)
        .and_then(|opt| *opt)
        .and_then(|pos| build_block_snapshot(host, player_level, rt, pos))
        .map(|mut snap| {
            let wilds_uid = islands_hub::wilds_profile_uid(rt, uuid);
            // In the Wild a block that gives something says what it still holds for this player,
            // instead of what a drill would do with it on an island.
            if is_wilds_dimension(&level_dim_id(host, player_level))
                && let Some(charges) = wilds_harvest::charges_of(&snap.block_id)
            {
                // `progress` out of `max_progress` is what the client reads to tell an emptied
                // block from one it only shows wrongly.
                let left = rt.wilds_harvest.left(wilds_uid, snap.pos, charges);
                snap.deposit_yield = None;
                snap.progress = u32::from(left);
                snap.max_progress = u32::from(charges);
                snap.stalled_reason = Some(wilds_harvest::look_line(left, charges));
                // An ore the tool in hand cannot harvest says which tool it asks for.
                let held = player_opt.and_then(|p| held_main_hand(host, p)).map(|(id, _)| id).unwrap_or_default();
                if left > 0
                    && let Some(need) = wilds_harvest::tool_missing(&snap.block_id, &held)
                {
                    snap.stalled_reason = Some(format!("Demande : {}", need.label()));
                }
            }
            // A chest says what opens it, and whether this player has emptied it this cycle.
            if is_wilds_dimension(&level_dim_id(host, player_level))
                && let Some(rank) = horizon_baf2_proto::wilds_chest_rank(&snap.block_id)
            {
                let seed = rt.wilds_seed();
                let state = rt.wilds_chests.state(wilds_uid, snap.pos);
                let biome = wilds_world::wilds_biome_at(snap.pos[0], snap.pos[2], seed);
                let emptied = state.is_some_and(|st| {
                    st.emptied(wilds_places::chest_lines(seed, snap.pos, wilds_uid, rank, biome, st.streak).len())
                });
                snap.display_name = wilds_expedition::chest_name(rank).to_owned();
                snap.progress = u32::from(!emptied);
                snap.max_progress = 1;
                snap.stalled_reason = Some(wilds_expedition::chest_look_line(rank, state.is_some(), emptied));
            }
            if is_wilds_dimension(&level_dim_id(host, player_level)) && snap.block_id == horizon_baf2_proto::WILDS_TABLET_BLOCK {
                snap.display_name = "Tablette".to_owned();
                snap.stalled_reason = Some("Clic droit : lire".to_owned());
            }
            snap
        });

    let waila_mob = if waila.is_none() {
        let ppos = player_opt
            .and_then(|p| EntityRef::from(p).position(host))
            .unwrap_or([0.0; 3]);
        rt.hover_entity
            .get(&uuid)
            .and_then(|opt| *opt)
            .and_then(|eid| build_mob_waila_snapshot(host, player_level, rt, eid, ppos))
    } else {
        None
    };

    let reactor_overheat_temp = rt
        .persisted
        .reactors
        .iter()
        .filter(|&(pos, st)| {
            SlotCoord::from_world_xz(pos[0], pos[2]) == home_slot
                && st.running
                && (st.heat_pct >= reactor::HEAT_HOT_PCT || st.temp_c > reactor::MAX_SAFE_TEMP_C)
        })
        .map(|(_, st)| st.temp_c.min(u32::from(u16::MAX)) as u16)
        .max()
        .unwrap_or(0);

    let modal_sess = rt.open_modals.get(&uuid).cloned();
    let modal_sess = modal_sess.as_ref();
    let open_modal = modal_sess.map(|s| s.kind).unwrap_or(ModalKind::None);
    let open_modal_seq = modal_sess.map(|s| s.seq).unwrap_or(0);
    let open_bench_id = modal_sess.map(|s| s.bench_id.clone()).unwrap_or_default();

    let open_pos = modal_sess
        .map(|s| s.pos)
        .or_else(|| rt.open_machine_pos.get(&uuid).copied());

    let open_block = open_pos.and_then(|p| build_block_snapshot(host, player_level, rt, p));

    let active_power_cap = power_capacity_for_slot(rt, home_slot);
    let active_power_full = slot_power_get(rt, home_slot) >= active_power_cap * 0.99;

    let open_reactor = modal_sess
        .filter(|s| s.kind == ModalKind::Reactor)
        .map(|sess| {
            let det_snap = reactor::build_snapshot(
                host,
                level,
                &rt.persisted.reactor_port_modes,
                &rt.persisted.reactors,
                sess.pos,
                |det| reactor_coolant_info(host, level, rt, det).0,
                active_power_full,
            );
            let anchor = det_snap.as_ref().map(|s| s.min_pos).unwrap_or(sess.pos);
            let plan_opt = rt
                .persisted
                .reactor_plans
                .get(&anchor)
                .or_else(|| rt.persisted.reactor_plans.get(&sess.pos));
            let observed = det_snap.as_ref().map_or([4; 3], |s| s.dims);
            if let Some(snap) = det_snap
                && snap.valid
                && !plan_opt.is_some_and(|p| p.plan_mode)
            {
                snap
            } else {
                let plan = plan_opt.cloned().unwrap_or_else(|| reactor::ReactorPlan::from_bounds(observed));
                let isl_slot = SlotCoord::from_world_xz(anchor[0], anchor[2]);
                let frame_have = player_opt
                    .map(|p| v5_systems::count_item_inv_and_silos(host, rt, p, isl_slot, "baf2:reactor_frame"))
                    .unwrap_or(0);
                let glass_have = player_opt
                    .map(|p| v5_systems::count_item_inv_and_silos(host, rt, p, isl_slot, "baf2:reactor_glass"))
                    .unwrap_or(0);
                reactor::build_plan_snapshot(
                    host, level, anchor, &plan, frame_have, glass_have,
                )
            }
        });

    let reactor_tutorial = if rt.persisted.tutorial_dismissed.contains(&uuid) || dim_id != DIM_ISLANDS {
        None
    } else {
        rt.reactor_tutorial_anchor.get(&uuid).and_then(|&anchor_pos| {
            let reader = reactor::WorldBlockReader {
                host,
                level,
                port_modes: &rt.persisted.reactor_port_modes,
            };
            let det = reactor::detect_multiblock(&reader, anchor_pos)?;
            let running = rt
                .persisted
                .reactors
                .get(&det.min_pos)
                .is_some_and(|s| s.running && det.valid);
            let hud = reactor::build_tutorial_hud(&det, running);
            hud.active.then_some(hud)
        })
    };

    let mut inventory_counts: BTreeMap<String, u32> = BTreeMap::new();
    if let Some(player) = player_opt
        && let Some(slots) = player.inventory_slots(host)
    {
        for (_, stack) in slots {
            let id = stack.item().id(host);
            *inventory_counts.entry(id).or_default() += stack.count();
        }
    }

    let island_size = island_diameter_for_tier(tier);
    let next_island_size = next_spec
        .map(|ns| island_diameter_for_tier(ns.tier))
        .unwrap_or(island_size);
    let next_tier_rewards: Vec<String> = next_spec
        .map(|ns| {
            ns.reward_items
                .iter()
                .map(|&(id, qty)| format!("{qty}x {}", short_name(id)))
                .collect()
        })
        .unwrap_or_default();
    let next_tier_reward_items: Vec<(String, u32)> = next_spec
        .map(|ns| {
            ns.reward_items
                .iter()
                .map(|&(id, qty)| (id.to_owned(), qty))
                .collect()
        })
        .unwrap_or_default();

    let status_toast = rt
        .toast
        .get(&uuid)
        .filter(|(_, exp)| *exp > rt.tick)
        .map(|(msg, _)| msg.clone());

    let open_battery = modal_sess
        .filter(|s| s.kind == ModalKind::Battery)
        .and_then(|sess| build_battery_snapshot(host, level, rt, sess.pos, player_opt));

    let open_collider = modal_sess
        .filter(|s| s.kind == ModalKind::Collider)
        .map(|sess| build_collider_snapshot(host, level, rt, sess.pos));

    let open_water = modal_sess
        .filter(|s| matches!(s.kind, ModalKind::WaterNetwork | ModalKind::Condenser))
        .map(|sess| build_water_net_snapshot(rt, sess.pos));

    let open_terminal = modal_sess
        .filter(|s| s.kind == ModalKind::WirelessTerminal)
        .map(|sess| {
            build_terminal_snapshot(rt, home_slot, sess.block_id == "baf2:pocket_terminal")
        });

    let island_power_detail = if open_modal == ModalKind::IslandPower {
        Some(v5_systems::build_island_power_snapshot(
            host,
            level,
            rt,
            home_slot,
        ))
    } else {
        None
    };

    let water_detail = modal_sess
        .filter(|s| s.kind == ModalKind::WaterNetwork)
        .map(|sess| v5_systems::build_water_detail_snapshot(rt, sess.pos, sess.cryo_mode));

    let player_pos = player_opt
        .and_then(|p| EntityRef::from(p).position(host))
        .unwrap_or_else(|| home_slot.spawn_pos());
    let quest_guide_enabled = !rt.persisted.quest_guide_disabled.contains(&uuid);
    let inv_hash: u64 = inventory_counts.iter().fold(0xcbf2_9ce4_8422_2325u64, |mut acc, (k, v)| {
        acc ^= u64::from(*v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for b in k.as_bytes() {
            acc ^= u64::from(*b);
            acc = acc.wrapping_mul(0x0100_0000_01b3);
        }
        acc
    });
    let p_xz = [player_pos[0].floor() as i32, player_pos[2].floor() as i32];
    let at_home = dim_id == DIM_ISLANDS;
    let m_len = rt.machines.len();
    let (
        active_main_card,
        active_side_card,
        quest_highlight_items,
        quest_waypoint,
        forge_order_num,
        forge_is_matter,
        forge_reward_hint,
        forge_chips,
    ) = if let Some(cached) = rt.quest_guide_cache.get(&uuid)
        && rt.tick.saturating_sub(cached.cached_tick) < 60
        && cached.island_id == active_island_id
        && cached.tier == tier
        && cached.q_hash == q_hash
        && cached.inv_hash == inv_hash
        && cached.machine_count == m_len
        && cached.at_home == at_home
        && (cached.player_block_xz[0] - p_xz[0]).pow(2) + (cached.player_block_xz[1] - p_xz[1]).pow(2) < 36
    {
        (
            cached.main_card.clone(),
            cached.side_card.clone(),
            cached.highlights.clone(),
            cached.waypoint.clone(),
            cached.forge_order_num,
            cached.forge_is_matter,
            cached.forge_reward_hint.clone(),
            cached.forge_chips.clone(),
        )
    } else {
        let computed = v5_systems::build_quest_hud_and_waypoint(
            host,
            level,
            rt,
            home_slot,
            tier,
            is_sandbox_island,
            &inventory_counts,
            player_pos,
            at_home,
        );
        rt.quest_guide_cache.insert(
            uuid,
            CachedQuestGuideEntry {
                cached_tick: rt.tick,
                island_id: active_island_id.clone(),
                tier,
                q_hash,
                inv_hash,
                machine_count: m_len,
                player_block_xz: p_xz,
                at_home,
                main_card: computed.0.clone(),
                side_card: computed.1.clone(),
                highlights: computed.2.clone(),
                waypoint: computed.3.clone(),
                forge_order_num: computed.4,
                forge_is_matter: computed.5,
                forge_reward_hint: computed.6.clone(),
                forge_chips: computed.7.clone(),
            },
        );
        computed
    };
    // The hotbar slot that holds what the step needs in hand, for the marker on the hotbar.
    let mut active_main_card = active_main_card;
    if let Some(card) = active_main_card.as_mut()
        && matches!(
            card.step.verb,
            horizon_baf2_proto::StepVerb::Place
                | horizon_baf2_proto::StepVerb::UseOn
                | horizon_baf2_proto::StepVerb::Deliver
                | horizon_baf2_proto::StepVerb::Load
        )
        && !card.step.item.is_empty()
        && let Some(slots) = player_opt.and_then(|p| p.inventory_slots(host))
    {
        let holds = |slot: u32| {
            slots
                .iter()
                .any(|(at, stack)| *at == slot && stack.item().id(host) == card.step.item)
        };
        // Already in hand: nothing to point at.
        let in_hand = player_opt
            .and_then(|p| p.selected_slot(host))
            .is_some_and(|selected| holds(selected as u32));
        card.hotbar_slot = if in_hand { None } else { (0..9u32).find(|slot| holds(*slot)).map(|slot| slot as u8) };
    }
    let quest_banner = rt
        .quest_banners
        .get(&uuid)
        .filter(|(_, until)| *until > rt.tick)
        .map(|(banner, _)| banner.clone());
    // The banner says a quest is complete: the status line that says it too stays out.
    let status_toast = status_toast.filter(|text| quest_banner.is_none() || !is_quest_complete_toast(text));
    let world_overlay = if dim_id == DIM_ISLANDS {
        v5_systems::build_world_overlay(host, level, rt, uuid, home_slot, quest_waypoint)
    } else {
        v5_systems::build_dimension_world_overlay(rt, uuid, &dim_id)
    };

    let core_charge = next_spec.and_then(|ns| {
        if ns.charge_seconds == 0 {
            return None;
        }
        let p_cur = slot_power_net(rt, home_slot).max(0.0) as u32;
        Some(CoreChargeSnapshot {
            active: prog.core_charge_active,
            done: prog.core_charge_elapsed >= ns.charge_seconds,
            elapsed_s: prog.core_charge_elapsed.min(ns.charge_seconds),
            required_s: ns.charge_seconds,
            power_cur: p_cur,
            power_req: ns.charge_power_per_s,
            items: ns
                .charge_items
                .iter()
                .map(|ci| {
                    let silo_stock = count_silo_item_for_slot(rt, home_slot, ci.item_id);
                    let belted_stock = rt
                        .player_home_island
                        .get(&uuid)
                        .and_then(|isl_id| {
                            rt.core_charge_belted
                                .get(&(isl_id.clone(), ci.item_id.to_owned()))
                                .copied()
                        })
                        .unwrap_or(0);
                    CoreChargeItem {
                        item_id: ci.item_id.to_owned(),
                        label: short_name(ci.item_id),
                        cur_per_min: if prog.core_charge_active && (silo_stock + belted_stock) > 0 {
                            ci.per_min
                        } else {
                            0
                        },
                        req_per_min: ci.per_min,
                    }
                })
                .collect(),
        })
    });

    let storage_count = count_storage_for_slot(rt, home_slot);
    let storage_cap = tier_storage_cap(tier);
    let forge_rank = forge::rank(&prog);
    let barrier_max = barrier_max_for_tier_and_rank(tier, forge_rank);
    let barrier_cur = rt
        .player_barrier_cur
        .get(&uuid)
        .map(|&v| v.round().clamp(0.0, barrier_max as f32) as u32)
        .unwrap_or(barrier_max);

    let current_map = if dim_id == DIM_HUB {
        "hub"
    } else if dim_id == DIM_WILDS_TRANSIT {
        "transit"
    } else if dim_id == horizon_baf2_proto::DIM_ADMIN_LAB {
        "admin_lab"
    } else if is_wilds_dimension(&dim_id) {
        "wilds"
    } else {
        "islands"
    }
    .to_owned();

    let now_unix = world_db::unix_now();
    let wilds_hud = if is_wilds_dimension(&dim_id) {
        let bpos = [
            player_pos[0].floor() as i32,
            player_pos[1].floor() as i32,
            player_pos[2].floor() as i32,
        ];
        let staff = shared_staff();
        let viewer_perm = player_opt
            .and_then(|p| p.permission_level(host))
            .unwrap_or(0);
        let viewer_is_staff = staff.effective_role(uuid, viewer_perm).is_staff();
        let mut new_ore_cache: Option<(i64, [i32; 2], Vec<([i32; 3], &'static str, u8)>)> = None;
        let built = rt.wilds.as_ref().map(|w| {
            let seed = w.active_seed;
            let mut snap = w.build_hud_snapshot(uuid, bpos, now_unix);
            let wilds_uid = islands_hub::wilds_profile_uid(rt, uuid);
            snap.streak = rt.wilds_expedition.streak(wilds_uid);
            snap.minimap_mode = rt
                .player_wilds_minimap_mode
                .get(&uuid)
                .copied()
                .unwrap_or(0)
                .min(2);
            let plan = wilds_plan::Plan::get(seed);
            if let Some((site, distance)) = plan.nearest(bpos[0], bpos[2], |_| true)
                && distance <= wilds_places::PLACE_HINT_RADIUS
            {
                let dx = f64::from(site.x) + 0.5 - player_pos[0];
                let dz = f64::from(site.z) + 0.5 - player_pos[2];
                let dist_m = dx.hypot(dz).round() as i64;
                snap.monument_name = site.kind.short().to_owned();
                snap.monument_target = Some([site.x, site.z]);
                snap.monument_hint = if dist_m <= 12 {
                    format!("{} · ici", site.kind.short())
                } else {
                    format!("{} · {} m", site.kind.short(), dist_m)
                };
            }

            // Populate Wilds minimap markers (strictly capped <= 72, prioritized cleanly).
            const MAX_MARKERS: usize = 72;
            let mut markers: Vec<WildsMinimapMarker> = Vec::with_capacity(48);

            // 1. Global active events (Supply Drops, Shooting Stars, Called Comets)
            for (pos, _placed) in rt.wilds_events.active_drops() {
                markers.push(WildsMinimapMarker {
                    x: pos[0],
                    z: pos[2],
                    kind: WildsMarkerKind::SupplyDrop,
                    item_id: "baf2:wilds_chest_2".to_owned(),
                    label: "Largage".to_owned(),
                    global: true,
                });
            }
            for (pos, _falling) in rt.wilds_events.active_stars() {
                markers.push(WildsMinimapMarker {
                    x: pos[0],
                    z: pos[2],
                    kind: WildsMarkerKind::ShootingStar,
                    item_id: "minecraft:nether_star".to_owned(),
                    label: "Étoile".to_owned(),
                    global: true,
                });
            }
            for comet in rt.falling_comets.iter().filter(|c| c.seed == seed) {
                markers.push(WildsMinimapMarker {
                    x: comet.heart[0],
                    z: comet.heart[2],
                    kind: WildsMarkerKind::Comet,
                    item_id: "baf2:comet_shard".to_owned(),
                    label: "Comète".to_owned(),
                    global: true,
                });
            }

            // 2. Last Wilds death in this cycle (global)
            if let Some(&(dseed, dpos)) = rt.player_wilds_death_pos.get(&uuid)
                && dseed == seed
            {
                markers.push(WildsMinimapMarker {
                    x: dpos[0],
                    z: dpos[2],
                    kind: WildsMarkerKind::Death,
                    item_id: String::new(),
                    label: "Mort".to_owned(),
                    global: true,
                });
            }

            // 3. All 12 Return Relays (global) + Discovered Wonders (global)
            let wonders_seen = rt
                .player_wilds_wonders_seen
                .get(&uuid)
                .filter(|(s, _)| *s == seed)
                .map(|(_, set)| set);
            for site in &plan.sites {
                if site.kind == wilds_plan::SiteKind::Relay {
                    markers.push(WildsMinimapMarker {
                        x: site.x,
                        z: site.z,
                        kind: WildsMarkerKind::Relay,
                        item_id: String::new(),
                        label: "Relais".to_owned(),
                        global: true,
                    });
                } else if site.kind.is_wonder()
                    && matches!(site.kind, wilds_plan::SiteKind::Wonder { part: 0, .. })
                    && wonders_seen.is_some_and(|set| set.contains(&site.id))
                {
                    markers.push(WildsMinimapMarker {
                        x: site.x,
                        z: site.z,
                        kind: WildsMarkerKind::Wonder,
                        item_id: String::new(),
                        label: site.kind.short().to_owned(),
                        global: true,
                    });
                }
            }

            // 4. Nearby other players in the active Wilds dimension (stealth-safe for vanished Staff;
            //    <= 64 blocks in PvP zones, <= 128 blocks in Calm zones).
            let viewer_pvp = snap.pvp_enabled;
            let mut nearby_players: Vec<(f64, [i32; 3], bool, String)> = Vec::new();
            for (&other_uid, other_dim) in &rt.player_dims {
                if other_uid == uuid || other_dim != &dim_id {
                    continue;
                }
                if !viewer_is_staff && staff.is_vanished(other_uid) {
                    continue;
                }
                let Some(op) = host.player(other_uid) else {
                    continue;
                };
                let Some(opos) = EntityRef::from(op).position(host) else {
                    continue;
                };
                let dist = (opos[0] - player_pos[0]).hypot(opos[2] - player_pos[2]);
                let obpos = [
                    opos[0].floor() as i32,
                    opos[1].floor() as i32,
                    opos[2].floor() as i32,
                ];
                let other_pvp = horizon_baf2_proto::wilds_biome_is_pvp(
                    wilds_world::wilds_biome_at(obpos[0], obpos[2], seed),
                );
                let max_range = if viewer_pvp || other_pvp { 64.0 } else { 128.0 };
                if dist <= max_range {
                    let pname: String = op
                        .name(host)
                        .unwrap_or_default()
                        .chars()
                        .take(16)
                        .collect();
                    nearby_players.push((dist, obpos, other_pvp, pname));
                }
            }
            nearby_players.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, opos, other_pvp, pname) in nearby_players.into_iter().take(8) {
                if markers.len() >= MAX_MARKERS {
                    break;
                }
                markers.push(WildsMinimapMarker {
                    x: opos[0],
                    z: opos[2],
                    kind: if other_pvp {
                        WildsMarkerKind::PlayerPvp
                    } else {
                        WildsMarkerKind::PlayerSafe
                    },
                    item_id: String::new(),
                    label: pname,
                    global: false,
                });
            }

            // 5. Nearby sites & unopened chests (local <= 104 blocks)
            let mut nearby_sites: Vec<(f32, &wilds_plan::Site)> = plan
                .sites
                .iter()
                .filter(|s| s.kind != wilds_plan::SiteKind::Relay)
                .map(|s| {
                    let d = ((s.x - bpos[0]) as f32).hypot((s.z - bpos[2]) as f32);
                    (d, s)
                })
                .filter(|(d, _)| *d <= 104.0)
                .collect();
            nearby_sites.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut chests_added = 0usize;
            for (i, (_, site)) in nearby_sites.iter().enumerate() {
                if i < 5 && !site.kind.is_wonder() && markers.len() < MAX_MARKERS {
                    markers.push(WildsMinimapMarker {
                        x: site.x,
                        z: site.z,
                        kind: WildsMarkerKind::Site,
                        item_id: String::new(),
                        label: site.kind.short().to_owned(),
                        global: false,
                    });
                }
                if chests_added < 8 {
                    for mark in plan.marks(site.id) {
                        if chests_added >= 8 || markers.len() >= MAX_MARKERS {
                            break;
                        }
                        if let wilds_kit::MarkKind::Chest { .. } = mark.kind {
                            let md = ((mark.pos[0] - bpos[0]) as f32)
                                .hypot((mark.pos[2] - bpos[2]) as f32);
                            let wilds_uid = islands_hub::wilds_profile_uid(rt, uuid);
                            if md <= 96.0
                                && rt
                                    .wilds_chests
                                    .state(wilds_uid, mark.pos)
                                    .is_none_or(|st| !st.emptied(3))
                            {
                                markers.push(WildsMinimapMarker {
                                    x: mark.pos[0],
                                    z: mark.pos[2],
                                    kind: WildsMarkerKind::Chest,
                                    item_id: "baf2:wilds_chest_2".to_owned(),
                                    label: String::new(),
                                    global: false,
                                });
                                chests_added += 1;
                            }
                        }
                    }
                }
            }

            // 6. Nearby live mobs (local <= 96 blocks, Boss > Elite > Hostile > Animal)
            for (mpos, mkind) in rt.wilds_mobs.minimap_mobs(host, player_pos, 96.0).into_iter().take(12) {
                if markers.len() >= MAX_MARKERS {
                    break;
                }
                markers.push(WildsMinimapMarker {
                    x: mpos[0],
                    z: mpos[2],
                    kind: mkind,
                    item_id: String::new(),
                    label: String::new(),
                    global: false,
                });
            }

            // 7. Nearby non-emptied harvestable ore outcrops (cached while player moved < 8 blocks `P0-17`)
            let mut ores = if let Some((c_seed, c_xz, cached_ores)) = rt.wilds_ore_cache.get(&uuid)
                && *c_seed == seed
                && (c_xz[0] - bpos[0]).pow(2) + (c_xz[1] - bpos[2]).pow(2) < 64
            {
                cached_ores.clone()
            } else {
                let scanned = wilds_compose::nearby_ore_outcrops(&plan, [bpos[0], bpos[2]], 96);
                new_ore_cache = Some((seed, [bpos[0], bpos[2]], scanned.clone()));
                scanned
            };
            let wilds_uid = islands_hub::wilds_profile_uid(rt, uuid);
            ores.retain(|(pos, _, _)| rt.wilds_harvest.emptied_look(wilds_uid, *pos).is_none());
            ores.sort_by(|a, b| {
                let da = (a.0[0] - bpos[0]).pow(2) + (a.0[2] - bpos[2]).pow(2);
                let db = (b.0[0] - bpos[0]).pow(2) + (b.0[2] - bpos[2]).pow(2);
                b.2.cmp(&a.2).then_with(|| da.cmp(&db))
            });
            for (opos, icon, _) in ores.into_iter().take(16) {
                if markers.len() >= MAX_MARKERS {
                    break;
                }
                markers.push(WildsMinimapMarker {
                    x: opos[0],
                    z: opos[2],
                    kind: WildsMarkerKind::Resource,
                    item_id: icon.to_owned(),
                    label: String::new(),
                    global: false,
                });
            }

            snap.minimap_markers = markers;
            snap.active_waypoint = rt
                .player_wilds_waypoint
                .get(&uuid)
                .filter(|(wseed, _)| *wseed == seed)
                .map(|(_, wp)| wp.clone());
            snap
        });
        if let Some(entry) = new_ore_cache {
            rt.wilds_ore_cache.insert(uuid, entry);
        }
        built
    } else {
        None
    };

    let wilds_transit = if dim_id == DIM_WILDS_TRANSIT {
        rt.wilds
            .as_ref()
            .and_then(|w| w.build_transit_snapshot(uuid, rt.tick))
    } else {
        None
    };

    let channel_bar = rt.extraction_channels.get(&uuid).map(|ch| {
        let elapsed = rt.tick.saturating_sub(ch.started_tick);
        let progress = (elapsed as f32 / ch.duration_ticks.max(1) as f32).clamp(0.0, 1.0);
        let remaining_tenths =
            (ch.duration_ticks.saturating_sub(elapsed).saturating_add(1) / 2).min(255) as u8;
        ChannelBarSnapshot {
            label: ch.label.clone(),
            progress,
            remaining_tenths,
        }
    });

    HudSync {
        core_tier: tier,
        effective_tier,
        is_sandbox_island,
        core_tier_name: cur_spec.name.to_owned(),
        core_reqs,
        core_moves: if open_modal == ModalKind::HomesteadCore
            && dim_id == DIM_ISLANDS
            && rt.try_slot_for_player(uuid).is_some_and(|s| open_pos.is_some_and(|p| s.contains_xz(p)))
        {
            prog.core_moves
                .as_deref()
                .map(|r| core_links::for_display_live(host, level, r, home_slot.anchor()))
        } else {
            None
        },
        starwright_stage: prog.starwright_stage.max(1),
        core_mission: mission_the_core_waits_for(&prog).map_or("", |mission| mission.title).to_owned(),
        core_mission_fr: mission_the_core_waits_for(&prog)
            .and_then(|mission| crate::recipes::quest_fr(mission.id).map(|(t, _)| t))
            .unwrap_or("")
            .to_owned(),
        starwright_order: forge_order,
        starwright_done: forge_parts_in,
        starwright_needed: forge_parts,
        island_power: slot_power_get(rt, home_slot),
        island_power_cap: active_power_cap,
        island_power_net: slot_power_net(rt, home_slot),
        active_island,
        island_count: islands.len() as u8,
        islands,
        machine_count,
        machine_cap: cur_spec.max_machines as u32,
        belt_count,
        belt_cap: cur_spec.max_belts as u32,
        sky_charges: rt.sky_charges.get(&uuid).copied().unwrap_or(20),
        sky_max: 20,
        active_quest,
        quests,
        main_quests_done,
        main_quests_total: MAIN_QUESTS.len() as u32,
        side_quests_done,
        side_quests_total: SIDE_QUESTS.len() as u32,
        waila,
        open_block,
        status_toast,
        inventory_counts,
        island_size,
        next_island_size,
        next_tier_rewards,
        next_tier_reward_items,
        open_reactor,
        reactor_tutorial,
        storage_count,
        storage_cap,
        core_charge,
        open_battery,
        open_collider,
        open_water,
        open_terminal,
        barrier_cur,
        barrier_max,
        gear_perk_text: tier_gear_perk(tier).to_owned(),
        forge_rank,
        open_modal,
        open_modal_seq,
        open_bench_id,
        island_power_detail,
        water_detail,
        active_main_card,
        active_side_card,
        quest_banner,
        quest_highlight_items,
        quest_guide_enabled,
        world_overlay,
        forge_order_num,
        forge_is_matter,
        forge_reward_hint,
        forge_chips,
        current_map,
        wilds_hud,
        wilds_transit,
        channel_bar,
        dynamic_view_distance: dynamic_view_distance_for_dimension(&dim_id).clamp(2, 32) as u8,
        skyfall_reveal_seq: rt
            .player_skyfall_reveal
            .get(&uuid)
            .map(|&(seq, _)| seq)
            .unwrap_or(0),
        skyfall_surface_y: rt
            .player_skyfall_reveal
            .get(&uuid)
            .map(|&(_, sy)| sy)
            .unwrap_or(68.0),
        pvp_combat_secs: rt.pvp_combat_remaining_secs(uuid),
        achievement_toast: rt
            .player_achievement_toast
            .get(&uuid)
            .filter(|(_, exp)| rt.tick < *exp)
            .map(|(t, _)| t.clone()),
        unlocked_achievements: rt
            .player_achievements
            .get(&uuid)
            .map(|set| {
                let mut v: Vec<String> = set.iter().cloned().collect();
                v.sort();
                v
            })
            .unwrap_or_default(),
        // Patch notes are pushed ONCE on journal open / `UiAction::RequestPatchNotes` via
        // `send_patch_notes_once`, never re-serialized on periodic 2 Hz `build_hud_sync` ticks!
        patch_notes: Vec::new(),
        patch_notes_epoch: String::new(),
        staff: admin_handlers::build_staff_hud_for_player(
            host,
            rt,
            uuid,
            open_modal == ModalKind::AdminPanel,
        ),
        open_profile: modal_sess
            .filter(|s| s.kind == ModalKind::PlayerProfile)
            .map(|s| build_player_profile_snapshot(host, rt, uuid, &s.bench_id)),
        alert_banner: shared_staff().effective_alert_banner_for(uuid, world_db::unix_now()),
        edit_permission: Some(build_edit_permission_hint(host, rt, uuid, &dim_id, player_pos)),
        is_guest: shared_staff().is_guest(uuid),
        active_island_id,
        active_island_name,
        pending_social_requests,
        unclaimed_recovery_batches: unclaimed_recovery_batches.min(u32::from(u16::MAX)) as u16,
        island_hub: None,
        waila_mob,
        reactor_overheat_temp,
    }
}

/// Builds a sober, name-free WAILA snapshot for a living non-player mob under the crosshair.
/// Excludes other players, armor stands, non-living entities, dead mobs, cross-dimension entities,
/// and targets farther than `48` blocks.
pub(crate) fn build_mob_waila_snapshot(
    host: &dyn Host,
    player_level: LevelRef,
    rt: &FactoryRuntime,
    entity_id: u32,
    player_pos: [f64; 3],
) -> Option<horizon_baf2_proto::MobWailaSnapshot> {
    let ent = host.entity(entity_id)?;
    let kind = ent.kind(host)?.id(host);
    if matches!(
        kind.as_str(),
        "minecraft:player" | "minecraft:armor_stand" | "minecraft:mannequin"
    ) {
        return None;
    }
    if let Some(ent_level) = ent.level(host)
        && level_dim_id(host, ent_level) != level_dim_id(host, player_level)
    {
        return None;
    }
    if let Some(epos) = ent.position(host) {
        let dx = epos[0] - player_pos[0];
        let dy = epos[1] - player_pos[1];
        let dz = epos[2] - player_pos[2];
        if dx * dx + dy * dy + dz * dz > 48.0 * 48.0 {
            return None;
        }
    }
    let living = host.living(ent)?;
    let raw_hp = living.health(host).unwrap_or(0.0);
    if raw_hp <= 0.0 || !raw_hp.is_finite() {
        return None;
    }
    let raw_max = living.max_health(host).unwrap_or(raw_hp).max(1.0);
    let max_health = raw_max.round().max(1.0) as u32;
    let health = raw_hp.ceil().clamp(1.0, raw_max).round() as u32;

    let (rank, has_boss_bar, loot_items) = if let Some((biome, role, has_bar)) =
        rt.wilds_mobs.inspect(entity_id)
    {
        mob_waila_for_wilds(biome, role, has_bar)
    } else {
        mob_waila_for_standard_kind(&kind)
    };

    Some(horizon_baf2_proto::MobWailaSnapshot {
        health,
        max_health,
        rank,
        has_boss_bar,
        loot_items,
    })
}

/// Resolves `(rank, has_boss_bar, up to 3 iconic loot item IDs)` for a tracked Wilds creature.
pub(crate) fn mob_waila_for_wilds(
    biome: u8,
    role: wilds_mobs::Role,
    has_bar: bool,
) -> (horizon_baf2_proto::MobWailaRank, bool, Vec<String>) {
    use horizon_baf2_proto::MobWailaRank;
    let mut items: Vec<String> = Vec::with_capacity(3);
    let mut push_unique = |id: &str| {
        if items.len() < 3 && !id.is_empty() && !items.iter().any(|x| x == id) {
            items.push(id.to_owned());
        }
    };
    match role {
        wilds_mobs::Role::Animal { kind } => {
            if let Some(y) = wilds_expedition::ANIMAL_YIELDS.get(usize::from(kind)) {
                for &(id, _) in y.drops {
                    push_unique(id);
                }
            }
            (MobWailaRank::Passive, false, items)
        }
        wilds_mobs::Role::Boss { wonder } => {
            for drop in wilds_expedition::boss_loot(biome, wonder, 0) {
                push_unique(drop.item);
            }
            (MobWailaRank::Boss, has_bar, items)
        }
        wilds_mobs::Role::Elite => {
            for drop in wilds_expedition::creature_loot(biome, true, 0) {
                push_unique(drop.item);
            }
            for drop in wilds_expedition::creature_loot(biome, true, 1) {
                push_unique(drop.item);
            }
            (MobWailaRank::Elite, false, items)
        }
        wilds_mobs::Role::Guard | wilds_mobs::Role::Roamer | wilds_mobs::Role::Ambush => {
            for drop in wilds_expedition::creature_loot(biome, true, 0) {
                push_unique(drop.item);
            }
            for drop in wilds_expedition::creature_loot(biome, true, 1) {
                push_unique(drop.item);
            }
            (MobWailaRank::Hostile, false, items)
        }
    }
}

/// Resolves `(rank, has_boss_bar, up to 3 iconic loot item IDs)` for any standard entity kind.
pub(crate) fn mob_waila_for_standard_kind(
    kind: &str,
) -> (horizon_baf2_proto::MobWailaRank, bool, Vec<String>) {
    use horizon_baf2_proto::MobWailaRank;
    let (rank, drops): (MobWailaRank, &[&str]) = match kind {
        "minecraft:cow" | "minecraft:mooshroom" => {
            (MobWailaRank::Passive, &["minecraft:beef", "minecraft:leather"])
        }
        "minecraft:pig" => (MobWailaRank::Passive, &["minecraft:porkchop"]),
        "minecraft:sheep" => (MobWailaRank::Passive, &["minecraft:mutton", "minecraft:white_wool"]),
        "minecraft:chicken" => (MobWailaRank::Passive, &["minecraft:chicken", "minecraft:feather"]),
        "minecraft:rabbit" => (MobWailaRank::Passive, &["minecraft:rabbit", "minecraft:rabbit_hide"]),
        "minecraft:horse" | "minecraft:donkey" | "minecraft:mule" | "minecraft:llama" => {
            (MobWailaRank::Passive, &["minecraft:leather"])
        }
        "minecraft:squid" | "minecraft:glow_squid" => (
            MobWailaRank::Passive,
            if kind == "minecraft:glow_squid" {
                &["minecraft:glow_ink_sac"]
            } else {
                &["minecraft:ink_sac"]
            },
        ),
        "minecraft:villager"
        | "minecraft:wandering_trader"
        | "minecraft:cat"
        | "minecraft:wolf"
        | "minecraft:fox"
        | "minecraft:bee"
        | "minecraft:allay"
        | "minecraft:axolotl"
        | "minecraft:frog"
        | "minecraft:turtle"
        | "minecraft:goat"
        | "minecraft:camel"
        | "minecraft:sniffer"
        | "minecraft:armadillo" => (MobWailaRank::Passive, &[]),
        "minecraft:iron_golem" => (MobWailaRank::Passive, &["minecraft:iron_ingot"]),
        "minecraft:zombie" | "minecraft:husk" | "minecraft:drowned" | "minecraft:zombie_villager" => {
            (MobWailaRank::Hostile, &["minecraft:rotten_flesh", "minecraft:iron_ingot"])
        }
        "minecraft:skeleton" | "minecraft:stray" | "minecraft:bogged" => {
            (MobWailaRank::Hostile, &["minecraft:bone", "minecraft:arrow"])
        }
        "minecraft:wither_skeleton" => {
            (MobWailaRank::Hostile, &["minecraft:coal", "minecraft:bone"])
        }
        "minecraft:creeper" => (MobWailaRank::Hostile, &["minecraft:gunpowder"]),
        "minecraft:spider" | "minecraft:cave_spider" => {
            (MobWailaRank::Hostile, &["minecraft:string", "minecraft:spider_eye"])
        }
        "minecraft:enderman" => (MobWailaRank::Hostile, &["minecraft:ender_pearl"]),
        "minecraft:blaze" => (MobWailaRank::Hostile, &["minecraft:blaze_rod"]),
        "minecraft:slime" => (MobWailaRank::Hostile, &["minecraft:slime_ball"]),
        "minecraft:magma_cube" => (MobWailaRank::Hostile, &["minecraft:magma_cream"]),
        "minecraft:witch" => (
            MobWailaRank::Hostile,
            &["minecraft:redstone", "minecraft:glowstone_dust"],
        ),
        "minecraft:ghast" => (
            MobWailaRank::Hostile,
            &["minecraft:ghast_tear", "minecraft:gunpowder"],
        ),
        "minecraft:vindicator" | "minecraft:pillager" | "minecraft:evoker" | "minecraft:ravager" => {
            (MobWailaRank::Hostile, &["minecraft:emerald"])
        }
        "minecraft:phantom" => (MobWailaRank::Hostile, &["minecraft:phantom_membrane"]),
        "minecraft:guardian" | "minecraft:elder_guardian" => (
            MobWailaRank::Hostile,
            &["minecraft:prismarine_shard", "minecraft:prismarine_crystals"],
        ),
        "minecraft:shulker" => (MobWailaRank::Hostile, &["minecraft:shulker_shell"]),
        "minecraft:breeze" => (MobWailaRank::Hostile, &["minecraft:breeze_rod"]),
        _ => (MobWailaRank::Hostile, &[]),
    };
    (
        rank,
        false,
        drops.iter().take(3).map(|s| (*s).to_owned()).collect(),
    )
}

/// Builds the authoritative `PlayerProfileSnapshot` for the native Horizon `ModalKind::PlayerProfile`
/// modal, enforcing Vanish stealth for non-staff viewers and exposing moderation flags only to Staff.
pub(crate) fn build_player_profile_snapshot(
    host: &dyn Host,
    rt: &FactoryRuntime,
    viewer_uuid: u128,
    requested_name: &str,
) -> horizon_baf2_proto::PlayerProfileSnapshot {
    let staff = shared_staff();
    let viewer_perm = host
        .player(viewer_uuid)
        .and_then(|p| p.permission_level(host))
        .unwrap_or(0);
    let viewer_role = staff.effective_role(viewer_uuid, viewer_perm);
    let viewer_is_staff = viewer_role.is_staff();

    let wanted = requested_name.trim();
    let online_match = if wanted.is_empty() {
        host.player(viewer_uuid)
    } else {
        SHARED_ONLINE_PLAYERS
            .get()
            .and_then(|m| m.lock().ok())
            .and_then(|map| {
                map.iter()
                    .find(|(_, (n, _))| n.eq_ignore_ascii_case(wanted))
                    .map(|(&uid, _)| uid)
            })
            .and_then(|uid| host.player(uid))
            .or_else(|| {
                host.player(viewer_uuid).filter(|p| {
                    p.name(host)
                        .is_some_and(|n| n.eq_ignore_ascii_case(wanted))
                })
            })
    };

    let target_vanished = online_match.is_some_and(|p| staff.is_vanished(p.uuid()));
    let visible_online = online_match.filter(|p| p.uuid() == viewer_uuid || viewer_is_staff || !target_vanished);

    let canonical_name = visible_online
        .and_then(|p| p.name(host))
        .unwrap_or_else(|| {
            if wanted.is_empty() {
                host.player(viewer_uuid)
                    .and_then(|p| p.name(host))
                    .unwrap_or_else(|| "Engineer".to_owned())
            } else {
                wanted.to_owned()
            }
        });

    let target_uuid = visible_online.map(|p| p.uuid());
    let target_uuid_str = target_uuid.map(format_uuid_dashed).unwrap_or_default();
    let is_self = target_uuid == Some(viewer_uuid);

    let (target_role, map_label, pvp_combat_secs, achievements_count) = if let Some(tp) = visible_online {
        let tu = tp.uuid();
        let tp_perm = tp.permission_level(host).unwrap_or(0);
        let role = staff.effective_role(tu, tp_perm);
        let dim = player_dim_id(host, tp);
        let ml = map_display_name(&dim).to_owned();
        let combat = rt.pvp_combat_remaining_secs(tu);
        let ach = rt.player_achievements.get(&tu).map_or(0, |s| s.len() as u32);
        (role, ml, combat, ach)
    } else {
        (
            horizon_baf2_proto::StaffRole::Player,
            "Hors ligne".to_owned(),
            0,
            0,
        )
    };

    let viewer_uuid_str = format_uuid_dashed(viewer_uuid);
    let mut island_id = String::new();
    let mut island_name = String::new();
    let mut island_tier = 1u32;
    let mut island_public = true;
    let mut same_coop = false;
    let mut viewer_is_island_owner = false;
    let mut target_is_my_coop_member = false;

    if let Some(db) = shared_world_db() {
        let viewer_isl = db.find_primary_island_for_player(&viewer_uuid_str).ok().flatten();
        if let Some(ref vi) = viewer_isl {
            viewer_is_island_owner = vi.owner_uuid == viewer_uuid_str;
            if !is_self {
                let members = db.list_island_members(&vi.island_id).unwrap_or_default();
                if members.iter().any(|m| {
                    (!target_uuid_str.is_empty() && m.player_uuid == target_uuid_str)
                        || m.display_name.eq_ignore_ascii_case(&canonical_name)
                }) {
                    same_coop = true;
                    target_is_my_coop_member = viewer_is_island_owner;
                }
            }
        }
        let target_isl = if !target_uuid_str.is_empty() {
            db.find_primary_island_for_player(&target_uuid_str).ok().flatten()
        } else {
            db.find_island_by_owner_name(&canonical_name).ok().flatten()
        };
        if let Some(ti) = target_isl {
            island_id = ti.island_id.clone();
            island_name = ti.name.clone();
            island_public = ti.allow_visitors;
            if let Some(ref vi) = viewer_isl
                && vi.island_id == ti.island_id
            {
                same_coop = true;
            }
            if let Some(tu) = target_uuid {
                island_tier = rt.player_progress(tu).core_tier.max(1);
            } else {
                island_tier = ti.core_tier.max(1);
            }
        }
    }

    let is_ignored = target_uuid.is_some_and(|tu| rt.social.is_ignoring(viewer_uuid, tu))
        || shared_world_db()
            .and_then(|db| db.list_player_ignore_names(&viewer_uuid_str).ok())
            .is_some_and(|names| names.iter().any(|n| n.eq_ignore_ascii_case(&canonical_name)));

    let now_unix = world_db::unix_now();
    let (is_frozen, is_muted, is_vanished, is_eco_frozen) = if viewer_is_staff {
        if let Some(tu) = target_uuid {
            (
                staff.is_player_frozen(tu).is_some(),
                staff.is_muted_now(tu, now_unix),
                staff.is_vanished(tu),
                staff.is_eco_frozen(tu),
            )
        } else {
            (false, false, false, false)
        }
    } else {
        (false, false, false, false)
    };

    horizon_baf2_proto::PlayerProfileSnapshot {
        name: canonical_name.clone(),
        uuid: if viewer_is_staff { target_uuid_str } else { String::new() },
        online: visible_online.is_some(),
        is_self,
        role: target_role,
        name_color_hex: chat_text::name_color_hex(&canonical_name),
        map_label,
        island_id,
        island_name,
        island_tier,
        island_public,
        same_coop,
        viewer_is_island_owner,
        target_is_my_coop_member,
        is_ignored,
        is_frozen,
        is_muted,
        is_vanished,
        is_eco_frozen,
        pvp_combat_secs,
        achievements_count,
    }
}

/// Builds the authoritative client-side `EditPermissionHint` for `HudSync` so `baf2-ui` prevents
/// ghost block placement/breaking and hotbar flicker in protected anti-grief zones.
pub(crate) fn build_edit_permission_hint(
    host: &dyn Host,
    rt: &FactoryRuntime,
    uuid: u128,
    dim_id: &str,
    player_pos: [f64; 3],
) -> horizon_baf2_proto::EditPermissionHint {
    use horizon_baf2_proto::{
        DIM_ADMIN_LAB, EditPermissionHint, ISLAND_BUILD_MAX_Y, ISLAND_BUILD_MIN_Y,
        ISLAND_SURFACE_Y,
    };
    let staff = shared_staff();
    let host_perm = host
        .player(uuid)
        .and_then(|p| p.permission_level(host))
        .unwrap_or(0);
    let role = staff.effective_role(uuid, host_perm);
    let has_override = role.is_admin() && staff.has_active_edit_override(uuid, world_db::unix_now());

    if let Some(reason) = staff.is_player_frozen(uuid) {
        return EditPermissionHint::ReadOnly {
            reason: format!("Gelé par le Staff : {reason}"),
        };
    }
    if dim_id == DIM_ADMIN_LAB {
        return EditPermissionHint::Unrestricted;
    }
    if staff.is_in_staff_mode(uuid) && !has_override {
        return EditPermissionHint::ReadOnly {
            reason: "Mode /staff actif : édition survie bloquée.".to_owned(),
        };
    }
    if dim_id == DIM_HUB {
        return EditPermissionHint::ReadOnly {
            reason: "Hub communautaire protégé (anti-grief)".to_owned(),
        };
    }
    if dim_id == DIM_WILDS_TRANSIT {
        return EditPermissionHint::ReadOnly {
            reason: "Zone de transit protégée".to_owned(),
        };
    }
    if is_wilds_dimension(dim_id) {
        return EditPermissionHint::ReadOnly {
            reason: multiplayer::WILDS_NO_EDIT_REASON.to_owned(),
        };
    }
    if dim_id == DIM_ISLANDS {
        if has_override {
            return EditPermissionHint::Unrestricted;
        }
        let Some(db) = shared_world_db() else {
            return EditPermissionHint::ReadOnly {
                reason: "Base de données monde indisponible.".to_owned(),
            };
        };
        let bpos = [
            player_pos[0].floor() as i32,
            ISLAND_SURFACE_Y,
            player_pos[2].floor() as i32,
        ];
        if let Some((isl_id, slot)) = rt.slots.island_at_world_pos(bpos) {
            if staff.is_island_quarantined(isl_id).is_some() {
                return EditPermissionHint::ReadOnly {
                    reason: "Île en quarantaine administrative (lecture seule).".to_owned(),
                };
            }
            let uuid_str = format_uuid_dashed(uuid);
            match multiplayer::can_player_edit_in_dimension(db, &rt.slots, dim_id, &uuid_str, bpos) {
                Ok(()) => {
                    let (min_x, max_x, min_z, max_z) = slot.bounds_xz();
                    return EditPermissionHint::EditableBox {
                        min_x,
                        max_x,
                        min_y: ISLAND_BUILD_MIN_Y,
                        max_y: ISLAND_BUILD_MAX_Y,
                        min_z,
                        max_z,
                    };
                }
                Err(reason) => {
                    return EditPermissionHint::ReadOnly {
                        reason: reason.to_owned(),
                    };
                }
            }
        }
        return EditPermissionHint::ReadOnly {
            reason: "Zone de vide hors île attribuée".to_owned(),
        };
    }
    EditPermissionHint::ReadOnly {
        reason: "Dimension protégée".to_owned(),
    }
}

/// Enforces `feed=always` (zero hunger dependency, full sprint & natural regen always available).
pub(crate) fn maintain_full_food(host: &mut dyn ServerHost, player: PlayerRef) {
    let needs_refill = player
        .food(&*host)
        .is_none_or(|f| f.level < 20 || f.saturation < 19.5 || f.exhaustion > 0.1);
    if needs_refill {
        let _ = player.set_food_level(host, 20);
        let _ = player.set_saturation(host, 20.0);
        let _ = player.set_exhaustion(host, 0.0);
    }
}

pub(crate) fn broadcast_server_chat(host: &mut dyn ServerHost, message: Text) {
    let players = host.players().server_players();
    for p in players {
        let _ = p.tell(host, message.clone());
    }
}

/// Gives a joining player the chat colours they picked, before anything shows their name.
pub(crate) fn load_chat_look(host: &mut dyn ServerHost, player: PlayerRef) {
    let Some(name) = player.name(&*host) else {
        return;
    };
    let (name_color, text_color) = shared_world_db()
        .and_then(|db| db.load_chat_colors(&format_uuid_dashed(player.uuid())).ok())
        .unwrap_or_default();
    let look = chat_text::ChatLook {
        name: chat_text::ChatColor::parse(&name_color),
        text: chat_text::ChatColor::parse(&text_color).and_then(chat_text::ChatColor::solid),
    };
    chat_text::set_look(&name, look);
    let _ = player.set_list_name(host, chat_text::tab_list_name(&name));
}

/// `/couleur`: the palette on its own, or a colour for the name (`pseudo`) or the messages (`texte`).
pub(crate) fn run_color_command(host: &mut dyn ServerHost, player: PlayerRef, literals: &[String], value: &str) {
    let Some(name) = player.name(&*host) else {
        return;
    };
    let target = literals.get(1).map(String::as_str).unwrap_or("");
    let mut look = chat_text::look_of(&name);
    let refusal = match (target, value.trim()) {
        ("reset", _) => {
            look = chat_text::ChatLook::default();
            None
        }
        ("pseudo" | "texte", "") | ("", _) => {
            for line in chat_text::palette(&name) {
                let _ = player.tell(host, line);
            }
            return;
        }
        ("pseudo", "reset") => {
            look.name = None;
            None
        }
        ("texte", "reset") => {
            look.text = None;
            None
        }
        (target, raw) => match (target, chat_text::ChatColor::parse(raw)) {
            ("pseudo", Some(color)) => {
                look.name = Some(color);
                None
            }
            (_, Some(chat_text::ChatColor::Solid(rgb))) => {
                look.text = Some(rgb);
                None
            }
            (_, Some(chat_text::ChatColor::Gradient(_))) => {
                Some("Les dégradés sont réservés au pseudo : choisissez une couleur unie.".to_owned())
            }
            (_, None) => Some(format!("Couleur inconnue : {raw}. Tapez /couleur pour voir la palette.")),
        },
    };
    if let Some(refusal) = refusal {
        let _ = player.tell(host, Text::literal(format!("[Couleurs] {refusal}")));
        return;
    }
    chat_text::set_look(&name, look);
    let _ = player.set_list_name(host, chat_text::tab_list_name(&name));
    let saved = shared_world_db().is_some_and(|db| {
        db.save_chat_colors(
            &format_uuid_dashed(player.uuid()),
            &name,
            &look.name.map(chat_text::ChatColor::pref).unwrap_or_default(),
            &look
                .text
                .map(|rgb| chat_text::ChatColor::Solid(rgb).pref())
                .unwrap_or_default(),
        )
        .is_ok()
    });
    let _ = player.tell(host, chat_text::look_preview(&name, saved));
}

pub(crate) fn map_display_name(dim_id: &str) -> &'static str {
    if dim_id == DIM_HUB {
        "Hub"
    } else if is_wilds_dimension(dim_id) {
        "The Wilds"
    } else if dim_id == DIM_WILDS_TRANSIT {
        "Transit"
    } else {
        "Map Îles"
    }
}

/// Grants a modded Minefactory achievement idempotently, persisting to SQLite,
/// triggering the native top-right toast, sound, and broadcasting globally in chat (`ADR-0012`).
pub(crate) fn grant_modded_achievement(
    host: &mut dyn ServerHost,
    _level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    achievement_id: &str,
) {
    let Some(def) = achievement_def(achievement_id) else {
        return;
    };
    let uuid = player.uuid();
    if shared_staff().is_quarantined_staff(uuid) {
        return;
    }
    if rt
        .player_achievements
        .get(&uuid)
        .is_some_and(|set| set.contains(achievement_id))
    {
        return;
    }
    let uuid_dashed = format_uuid_dashed(uuid);
    let newly_unlocked = shared_world_db()
        .and_then(|db| db.grant_player_achievement(&uuid_dashed, achievement_id).ok())
        .unwrap_or(true);
    rt.player_achievements
        .entry(uuid)
        .or_default()
        .insert(achievement_id.to_owned());
    if !newly_unlocked {
        return;
    }
    rt.achievement_seq = rt.achievement_seq.wrapping_add(1).max(1);
    let toast = AchievementToast {
        seq: rt.achievement_seq,
        id: def.id.to_owned(),
        title: def.title.to_owned(),
        description: def.description.to_owned(),
        icon_item: def.icon_item.to_owned(),
        frame: def.frame,
    };
    rt.player_achievement_toast
        .insert(uuid, (toast, rt.tick.saturating_add(140)));

    let sound = match def.frame {
        AchievementFrame::Challenge => "minecraft:ui.toast.challenge_complete",
        AchievementFrame::Goal | AchievementFrame::Task => "minecraft:entity.player.levelup",
    };
    let _ = player.play_sound(host, sound, SoundSource::Players, 0.85, 1.05);

    let pname = player
        .name(&*host)
        .unwrap_or_else(|| format!("Engineer_{}", uuid & 0xFFFF));
    let card = chat_text::achievement_card(def.frame, &pname, def.title, def.description);
    broadcast_server_chat(host, card);
}

/// Returns `true` and notifies `player` if they are currently locked by the 15 s PvP combat tag.
pub(crate) fn check_pvp_combat_locked(
    host: &mut dyn ServerHost,
    overworld: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
) -> bool {
    let uuid = player.uuid();
    let rem = rt.pvp_combat_remaining_secs(uuid);
    if rem == 0 {
        return false;
    }
    let msg = format!("[PvP] En combat ! Téléportations bloquées encore {rem}s.");
    let _ = player.tell(host, Text::literal(msg.clone()));
    set_toast(rt, uuid, msg);
    push_hud_sync(host, overworld, rt, player);
    true
}

/// Returns `true` and notifies `player` if they are under a post-combat-log Wilds re-entry cooldown (`P0-26`).
pub(crate) fn check_wilds_entry_cooldown(
    host: &mut dyn ServerHost,
    overworld: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
) -> bool {
    let uuid = player.uuid();
    let Some(&until) = rt.wilds_entry_cooldown_until.get(&uuid) else {
        return false;
    };
    if rt.tick >= until {
        rt.wilds_entry_cooldown_until.remove(&uuid);
        return false;
    }
    let rem = until.saturating_sub(rt.tick).div_ceil(20).max(1);
    let msg = format!("[PvP] Retour dans The Wilds verrouillé encore {rem}s (déconnexion en combat).");
    let _ = player.tell(host, Text::literal(msg.clone()));
    set_toast(rt, uuid, msg);
    push_hud_sync(host, overworld, rt, player);
    true
}

/// Returns `true` and notifies `player` if `/back` is locked by post-PvP-death revenge cooldown
/// (90s) or post-combat-log cooldown (60s).
pub(crate) fn check_back_pvp_lockout(
    host: &mut dyn ServerHost,
    overworld: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
) -> bool {
    let uuid = player.uuid();
    let Some(&until) = rt.back_pvp_lock_until.get(&uuid) else {
        return false;
    };
    if rt.tick >= until {
        rt.back_pvp_lock_until.remove(&uuid);
        return false;
    }
    let rem = until.saturating_sub(rt.tick).div_ceil(20).max(1);
    let msg = format!(
        "[PvP] /back verrouillé encore {rem}s (anti-retour PvP / déconnexion en combat)."
    );
    let _ = player.tell(host, Text::literal(msg.clone()));
    set_toast(rt, uuid, msg);
    push_hud_sync(host, overworld, rt, player);
    true
}

/// Serializes saved death stacks into `world_db::CarriedItem`s and persists them to SQLite (`P0-26`).
pub(crate) fn persist_death_restore_to_db(
    host: &dyn ServerHost,
    player_uuid: u128,
    was_pvp: bool,
    stacks: &[ItemStack],
) {
    let Some(db) = shared_world_db() else {
        return;
    };
    let mut items = Vec::with_capacity(stacks.len());
    for st in stacks {
        let count = st.count();
        if count > 0 {
            items.push(world_db::CarriedItem {
                item: world_db::RecoveryItem {
                    item_id: st.item().id(host),
                    count,
                },
                damage: st.damage(),
            });
        }
    }
    if !items.is_empty() {
        let _ = db.save_pending_death_restore(&format_uuid_dashed(player_uuid), was_pvp, &items);
    }
}

/// Gives back an item saved by [`persist_death_restore_to_db`], as worn as it was.
pub(crate) fn give_carried_item(host: &mut dyn ServerHost, player: PlayerRef, carried: &world_db::CarriedItem) {
    let world_db::RecoveryItem { item_id, count } = &carried.item;
    if carried.damage > 0
        && let Some(mut stack) = make_stack(&*host, item_id, *count)
    {
        stack.set_damage(carried.damage);
        if player.give_stack(host, stack).is_ok() {
            return;
        }
    }
    let _ = give_item(host, player, item_id, *count);
}

pub(crate) fn push_hud_sync(host: &mut dyn ServerHost, level: LevelRef, rt: &mut FactoryRuntime, player: PlayerRef) {
    let uuid = player.uuid();
    let sync = build_hud_sync(&*host, level, rt, uuid);
    let q_sig = compute_quest_sig_for_sync(&sync);
    if !sync.quests.is_empty() {
        rt.player_last_quest_hash
            .insert(uuid, (sync.active_island_id.clone(), q_sig));
    }
    if let Ok(bytes) = serde_json::to_vec(&sync) {
        rt.last_hud_sent.insert(uuid, (bytes.clone(), rt.tick));
        let _ = host.send_payload_to_players(&[player], &sync_payload_id(), PayloadBytes(bytes));
    }
}

fn compute_quest_sig_for_sync(sync: &HudSync) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ u64::from(sync.core_tier)
        ^ ((u64::from(sync.main_quests_done)) << 16)
        ^ ((u64::from(sync.side_quests_done)) << 32);
    for q in &sync.quests {
        h ^= u64::from(q.current).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (if q.completed { 0x517c_c1b7_2722_0a95 } else { 0 });
        for b in q.id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Diff-cached HUD sync used in periodic ticks so AFK / steady states emit 0 redundant packets
/// (re-syncs automatically when state changes or every 200 ticks = 10s heartbeat).
/// Omits the 89-quest list when already synced for this `(island_id, quest_sig)` (`P0-17`).
pub(crate) fn push_hud_sync_if_changed(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
) {
    let uuid = player.uuid();
    let mut sync = build_hud_sync(&*host, level, rt, uuid);
    let q_sig = compute_quest_sig_for_sync(&sync);
    let already_synced_quests = rt
        .player_last_quest_hash
        .get(&uuid)
        .is_some_and(|(isl, h)| *isl == sync.active_island_id && *h == q_sig);
    if already_synced_quests && sync.open_modal != ModalKind::Quests {
        sync.quests.clear();
    } else if !sync.quests.is_empty() {
        rt.player_last_quest_hash
            .insert(uuid, (sync.active_island_id.clone(), q_sig));
    }
    if let Ok(bytes) = serde_json::to_vec(&sync) {
        let should_send = match rt.last_hud_sent.get(&uuid) {
            Some((prev, last_tick)) => *prev != bytes || rt.tick.saturating_sub(*last_tick) >= 200,
            None => true,
        };
        if should_send {
            rt.last_hud_sent.insert(uuid, (bytes.clone(), rt.tick));
            let _ = host.send_payload_to_players(&[player], &sync_payload_id(), PayloadBytes(bytes));
        }
    }
}

pub(crate) fn bench_id_for_block(block_id: &str) -> &'static str {
    match block_id {
        "baf2:machine_bench" | "machine" => "baf2:machine_bench",
        "baf2:parts_bench" | "parts" => "baf2:parts_bench",
        "baf2:tool_bench" | "tool" => "baf2:tool_bench",
        "baf2:atomic_bench" | "atomic" => "baf2:atomic_bench",
        _ => "minecraft:crafting_table",
    }
}

pub(crate) fn open_modal_for_player(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    kind: ModalKind,
    pos: [i32; 3],
    block_id: &str,
    bench_id: &str,
    cryo_mode: bool,
) {
    let uuid = player.uuid();
    host.close_menu(uuid);
    rt.open_machine_pos.remove(&uuid);
    rt.modal_seq_counter = rt.modal_seq_counter.wrapping_add(1).max(1);
    rt.open_modals.insert(
        uuid,
        OpenModalSession {
            kind,
            seq: rt.modal_seq_counter,
            pos,
            block_id: block_id.to_owned(),
            bench_id: bench_id.to_owned(),
            cryo_mode,
        },
    );
    log::info!("baf2_engine: opened ModScreen {kind:?} ({block_id} at {pos:?}) seq={}", rt.modal_seq_counter);
    if kind == ModalKind::PatchNotes {
        send_patch_notes_once(host, level, rt, player);
    } else {
        push_hud_sync(host, level, rt, player);
    }
}

/// Sends a one-shot `HudSync` carrying the server's authoritative patch notes manifest without
/// polluting `rt.last_hud_sent`, preventing repeated 20 KiB re-serializations on 2 Hz HUD ticks.
pub(crate) fn send_patch_notes_once(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
) {
    let uuid = player.uuid();
    let mut sync = build_hud_sync(&*host, level, rt, uuid);
    sync.patch_notes = patch_note_entries();
    sync.patch_notes_epoch = PATCH_NOTES_MANIFEST_EPOCH.to_owned();
    if let Ok(bytes) = serde_json::to_vec(&sync) {
        let _ = host.send_payload_to_players(&[player], &sync_payload_id(), PayloadBytes(bytes));
    }
}

pub(crate) struct PendingNativeMenuOpen {
    pub(crate) player: PlayerRef,
    pub(crate) level: LevelRef,
    pub(crate) pos: [i32; 3],
    pub(crate) block_id: String,
    pub(crate) be: mod_api::BlockEntityRef,
}

pub(crate) fn open_block_ui(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    pos: [i32; 3],
    block_id: &str,
) -> Option<PendingNativeMenuOpen> {
    let uuid = player.uuid();
    if machine_menu_for_block(block_id).is_some() {
        if let Some(be) = native_slots::ensure_machine_block_entity_ready(host, level, pos, block_id) {
            rt.open_modals.remove(&uuid);
            rt.open_machine_pos.insert(uuid, pos);
            // Push HudSync BEFORE open_menu so frame 1 already carries exact live BlockSnapshot for `pos`!
            push_hud_sync(host, level, rt, player);
            // CRITICAL: NEVER call `player.open_menu(host, be)` while holding `self.runtime.lock()`!
            // Horizon's `player_open_menu` synchronously invokes `Hooks::container_opened`, which
            // calls `enforce_edit_permission` -> `self.runtime.lock()` (instant self-deadlock!).
            return Some(PendingNativeMenuOpen {
                player,
                level,
                pos,
                block_id: block_id.to_owned(),
                be,
            });
        }
        log::warn!("baf2_engine: no BlockEntity available for slot machine {block_id} at {pos:?}");
    }
    let kind = modal_kind_for_block(block_id);
    if kind != ModalKind::None {
        if block_id == "baf2:drop_pad" {
            rt.drop_pad_stand.insert(
                uuid,
                DropPadStand {
                    ticks: 42,
                    pos,
                    triggered: true,
                },
            );
        }
        let bench_id = if kind == ModalKind::Bench {
            bench_id_for_block(block_id)
        } else {
            ""
        };
        let cryo_mode = rt
            .fluid_state
            .get(&pos)
            .is_some_and(|f| f.fluid_kind == 2);
        open_modal_for_player(host, level, rt, player, kind, pos, block_id, bench_id, cryo_mode);
    }
    None
}



/// Server displays are shared between languages. Keep a single icon and compact
/// quantities above a machine. The local HUD supplies the name and any fault.
pub(crate) fn build_machine_holograms(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    players: &[[f64; 3]],
) -> HashMap<[i32; 3], HologramSpec> {
    use horizon_baf2_proto::MachineActivity as Activity;

    let mut out = HashMap::new();
    for (&pos, block_id) in &rt.machines {
        if !crate::holograms::is_near_any_player(pos, players) {
            continue;
        }
        let icon = |item: String| HologramSpec {
            item_id: Some(item),
            text: String::new(),
            y_offset: 13,
        };
        match block_id.as_str() {
            "baf2:storage_silo" | "baf2:dense_silo" => {
                if let Some(s) = rt.persisted.silos.get(&pos)
                    && !s.item.is_empty()
                    && s.count > 0
                {
                    out.insert(
                        pos,
                        HologramSpec {
                            text: format!("×{}", s.count),
                            ..icon(s.item.clone())
                        },
                    );
                }
            }
            "baf2:condenser" | "baf2:water_pump" => {
                let rate = horizon_baf2_proto::water_maker_rate(
                    block_id,
                    rt.watered.contains(&pos),
                    machine_ops::coupler_level_at(rt, pos),
                );
                let text = if rate == 0 || rt.live.makers_unpowered.contains(&pos) {
                    "0/s".into()
                } else {
                    format!("≤{rate}/s")
                };
                out.insert(
                    pos,
                    HologramSpec {
                        text,
                        ..icon("minecraft:water_bucket".into())
                    },
                );
            }
            "baf2:synthesizer" => {
                let plant = rt
                    .persisted
                    .synth_plants
                    .get(&pos)
                    .map_or("baf2:dusk_moss", String::as_str);
                out.insert(pos, icon(plant.to_owned()));
            }
            "baf2:mob_farm" => {
                // An empty slot has no resident. In particular it is not a zombie.
                if let Some((cage, _)) = native_slots::read_slot(host, level, pos, 0)
                    && recipes::mob_name_for_cage_item(&cage).is_some()
                {
                    out.insert(pos, icon(cage));
                }
            }
            "baf2:collider" => {
                let (_, _, ready) = scan_collider_lasers(host, level, pos);
                let text = if is_collider_actively_running(rt, pos, ready) {
                    let focus = rt.persisted.colliders.get(&pos).map_or(0, |st| st.focus);
                    format!("{}%", ((focus as f64 / 480_000.0) * 100.0).min(100.0) as u32)
                } else if rt.persisted.colliders.get(&pos).is_some_and(|st| st.hold) {
                    format!("II · {ready}/4")
                } else {
                    format!("{ready}/4")
                };
                out.insert(
                    pos,
                    HologramSpec {
                        text,
                        y_offset: 14,
                        ..icon("baf2:nova_matter".into())
                    },
                );
            }
            "baf2:generator" | "baf2:volt_engine" => {
                let volt = block_id == "baf2:volt_engine";
                let fuel = native_slots::read_fuel_slot(host, level, pos, block_id)
                    .map(|(id, _)| id)
                    .unwrap_or_else(|| (if volt { "baf2:voltite_cell" } else { "minecraft:coal" }).to_owned());
                let rate = match (rt.live.visuals.get(&pos), volt) {
                    (Some(Activity::Running), true) => 100,
                    (Some(Activity::Running), false) => 20,
                    _ => 0,
                };
                out.insert(
                    pos,
                    HologramSpec {
                        text: format!("+{rate}/s"),
                        ..icon(fuel)
                    },
                );
            }
            "baf2:solar_panel" => {
                out.insert(
                    pos,
                    HologramSpec {
                        item_id: None,
                        text: format!("+{}/s", machine_ops::solar_power_per_s(rt.live.night)),
                        y_offset: 9,
                    },
                );
            }
            "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill" => {
                if let Some(ore) = level
                    .block(host, [pos[0], pos[1] - 1, pos[2]])
                    .and_then(|k| recipes::deposit_to_raw_ore(&k.id(host)))
                {
                    out.insert(pos, icon(ore.to_owned()));
                }
            }
            "baf2:sky_tap" => {
                if let Some((product, _)) = native_slots::peek_first_output(host, level, pos, block_id) {
                    out.insert(pos, icon(product));
                }
            }
            "baf2:assembler" => {
                let target = rt
                    .persisted
                    .assembler_targets
                    .get(&pos)
                    .map_or(ASSEMBLER_TARGETS[0], String::as_str);
                out.insert(pos, icon(target.to_owned()));
            }
            "baf2:sorting_gate" => {
                if let Some(id) = rt.persisted.sorting_filters.get(&pos) {
                    out.insert(
                        pos,
                        HologramSpec {
                            y_offset: 12,
                            ..icon(id.clone())
                        },
                    );
                }
            }
            "baf2:homestead_core" => {
                let slot = SlotCoord::from_world_xz(pos[0], pos[2]);
                let t = rt.slot_progress(slot).core_tier.clamp(1, MAX_CORE_TIER);
                let d = island_diameter_for_tier(t);
                let label = format!("{} · {t}/{MAX_CORE_TIER} · {d}×{d}", tier_short_code(t));
                let t_eff = rt.core_shape.get(&slot).copied().unwrap_or(t);
                let y_off = (world_gen::core_monument_top_dy(t_eff) * 10 + 14).min(78);
                out.insert(
                    pos,
                    HologramSpec {
                        item_id: None,
                        text: label,
                        y_offset: y_off,
                    },
                );
            }
            _ => {}
        }
    }

    // Floating 3D telemetry hologram above every tracked Nuclear Reactor roof!
    for &anchor in rt.persisted.reactors.keys() {
        let isl_slot = SlotCoord::from_world_xz(anchor[0], anchor[2]);
        let cap = power_capacity_for_slot(rt, isl_slot);
        let full = slot_power_get(rt, isl_slot) >= cap * 0.99;
        if let Some(snap) = reactor::build_snapshot(
            host,
            level,
            &rt.persisted.reactor_port_modes,
            &rt.persisted.reactors,
            anchor,
            |det| reactor_coolant_info(host, level, rt, det).0,
            full,
        ) {
            let cx = anchor[0] + (snap.dims[0] as i32) / 2;
            let top_y = anchor[1] + (snap.dims[1] as i32) - 1;
            let cz = anchor[2] + (snap.dims[2] as i32) / 2;
            let text = if snap.running {
                format!(
                    "+{}/s · {}% ({}) · {}x{}x{}",
                    format_compact_rate(snap.power_mw.max(0) as u32),
                    snap.heat_pct,
                    reactor_heat_label(snap.heat_pct),
                    snap.dims[0],
                    snap.dims[1],
                    snap.dims[2]
                )
            } else if snap.valid {
                format!(
                    "Reacteur {}x{}x{} · Pret",
                    snap.dims[0], snap.dims[1], snap.dims[2]
                )
            } else {
                "Reacteur Incomplet".into()
            };
            out.insert(
                [cx, top_y, cz],
                HologramSpec {
                    item_id: Some("baf2:uranium_block".into()),
                    text,
                    y_offset: 14,
                },
            );
        }
    }
    out
}

#[cfg(test)]
mod waila_mob_tests {
    use super::*;
    use horizon_baf2_proto::MobWailaRank;

    #[test]
    fn wilds_mob_waila_covers_animals_elites_and_bosses() {
        let (rank, has_bar, drops) = mob_waila_for_wilds(0, wilds_mobs::Role::Animal { kind: 0 }, false);
        assert_eq!(rank, MobWailaRank::Passive);
        assert!(!has_bar);
        assert_eq!(drops, vec!["minecraft:leather", "minecraft:beef"]);

        let (erank, ebar, edrops) = mob_waila_for_wilds(1, wilds_mobs::Role::Elite, false);
        assert_eq!(erank, MobWailaRank::Elite);
        assert!(!ebar);
        assert!(!edrops.is_empty() && edrops.len() <= 3);
        assert!(edrops.iter().any(|i| i == "baf2:machine_parts"));

        let (brank, bbar, bdrops) = mob_waila_for_wilds(2, wilds_mobs::Role::Boss { wonder: true }, true);
        assert_eq!(brank, MobWailaRank::Boss);
        assert!(bbar);
        assert_eq!(bdrops.len(), 3);
        assert!(bdrops.iter().any(|i| i == "baf2:machine_parts"));
    }

    #[test]
    fn standard_mob_waila_distinguishes_passive_and_hostile_drops() {
        let (crank, cbar, cdrops) = mob_waila_for_standard_kind("minecraft:cow");
        assert_eq!(crank, MobWailaRank::Passive);
        assert!(!cbar);
        assert_eq!(cdrops, vec!["minecraft:beef", "minecraft:leather"]);

        let (zrank, _, zdrops) = mob_waila_for_standard_kind("minecraft:zombie");
        assert_eq!(zrank, MobWailaRank::Hostile);
        assert_eq!(zdrops, vec!["minecraft:rotten_flesh", "minecraft:iron_ingot"]);

        let (vrank, _, vdrops) = mob_waila_for_standard_kind("minecraft:villager");
        assert_eq!(vrank, MobWailaRank::Passive);
        assert!(vdrops.is_empty());
    }
}

