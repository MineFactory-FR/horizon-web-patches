//! Minefactory — Machine & Island Systems:
//! - Battery Plan Mode (`2x2x2..12x12x12` + `Guide` 3D ghosts + `Fill Shell`)
//! - Reactor `Fill Shell` (pulls from Player Inventory + Island Silos)
//! - Exact `Island power` (`island-power-overview.png`) & `Water / Cryo Network` detail snapshots
//! - Exact 89-quest `ActiveQuestCard` / `SideQuestCard` + Endless Forge alternating Star/Matter orders
//! - Live 3D `WorldOverlaySync` builder (Quest Chevron Waypoint, Reactor/Battery Ghosts + Red Wrong Blocks, Collider Lasers, Comet Beams, Ore Lens Highlights)

use crate::island_store::SlotCoord;
use crate::{
    DIM_ISLANDS, FactoryRuntime, machine_ops, native_slots, next_tier_spec, power_capacity_for_slot, reactor, recipes,
    slot_power_get, slot_power_net,
};
use horizon_baf2_proto::{
    ActiveQuestCard, BENCH_RECIPES, BatterySnapshot, GuideGhost3D, IslandPowerSnapshot,
    MAIN_QUESTS, MAX_CORE_TIER, PowerBreakdownRow, QUEST_CARD_FORGE, QUEST_CARD_MAIN,
    QUEST_CARD_SIDE, QuestChip, QuestDef, QuestEvent, QuestGoal, QuestStep, QuestWaypoint3D, StepVerb,
    WaterNetDetailSnapshot, WorldOverlaySync, battery_multiblock_capacity,
    format_compact_rate, pretty_item_name, tier_display_name,
};
use mod_api::{BlockUpdateFlags, Host, LevelRef, PlayerRef, ServerHost};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Persisted Battery Multiblock Plan Mode (`battery-plan-mode.png`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatteryPlan {
    pub dims: [u32; 3],
    pub guide_on: bool,
    pub plan_mode: bool,
}

impl Default for BatteryPlan {
    fn default() -> Self {
        Self {
            dims: [2, 2, 2],
            guide_on: true,
            plan_mode: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct BatteryPlanEval {
    pub min_pos: [i32; 3],
    pub dims: [u32; 3],
    pub missing_cells: Vec<[i32; 3]>,
    pub wrong_blocks: Vec<[i32; 3]>,
}

pub fn eval_battery_plan(
    host: &dyn Host,
    level: LevelRef,
    anchor: [i32; 3],
    plan: &BatteryPlan,
) -> BatteryPlanEval {
    let w = plan.dims[0].clamp(2, 12) as i32;
    let h = plan.dims[1].clamp(2, 12) as i32;
    let d = plan.dims[2].clamp(2, 12) as i32;
    let mut out = BatteryPlanEval {
        min_pos: anchor,
        dims: [w as u32, h as u32, d as u32],
        ..Default::default()
    };
    let anchor_slot = SlotCoord::from_world_xz(anchor[0], anchor[2]);
    for dy in 0..h {
        for dz in 0..d {
            for dx in 0..w {
                let p = [anchor[0] + dx, anchor[1] + dy, anchor[2] + dz];
                if !crate::border_guard::pos_within_slot_and_y(anchor_slot, p) {
                    out.wrong_blocks.push(p);
                    continue;
                }
                let bid = level
                    .block(host, p)
                    .map(|k| k.id(host))
                    .unwrap_or_else(|| "minecraft:air".into());
                if bid == "baf2:battery_cell" {
                    continue;
                }
                if matches!(bid.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") {
                    out.missing_cells.push(p);
                } else {
                    out.wrong_blocks.push(p);
                }
            }
        }
    }
    out
}

pub fn build_battery_plan_snapshot(
    host: &dyn Host,
    level: LevelRef,
    anchor: [i32; 3],
    plan: &BatteryPlan,
    cells_have: u32,
) -> BatterySnapshot {
    let ev = eval_battery_plan(host, level, anchor, plan);
    let cap = battery_multiblock_capacity(ev.dims[0], ev.dims[1], ev.dims[2]);
    BatterySnapshot {
        origin_pos: anchor,
        dims: ev.dims,
        formed: false,
        capacity: cap,
        stored: 0,
        made_per_s: 0,
        used_per_s: 0,
        net_per_s: 0,
        state: "plan".into(),
        plan_mode: true,
        plan_dims: ev.dims,
        guide_on: plan.guide_on,
        preview_cap: cap,
        cells_need: ev.missing_cells.len() as u32,
        cells_have,
        blocks_left: ev.missing_cells.len() as u32,
        wrong_count: ev.wrong_blocks.len() as u32,
    }
}

/// Counts an item available across both player inventory AND the player's current island Silos.
pub fn count_item_inv_and_silos(
    host: &dyn Host,
    rt: &FactoryRuntime,
    player: PlayerRef,
    slot: SlotCoord,
    item_id: &str,
) -> u32 {
    let mut total = crate::count_item_in_inventory(host, player, item_id);
    for (&p, id) in &rt.machines {
        if matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo")
            && slot.contains_xz(p)
            && let Some(s) = rt.persisted.silos.get(&p)
            && s.item == item_id
        {
            total = total.saturating_add(s.count);
        }
    }
    total
}

/// Consumes up to `want` of `item_id` from player inventory first, then from island Silos.
pub fn consume_item_inv_and_silos(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    slot: SlotCoord,
    item_id: &str,
    want: u32,
) -> u32 {
    let from_inv = crate::consume_items_from_inventory(host, player, item_id, want);
    let mut rem = want.saturating_sub(from_inv);
    let mut taken = from_inv;
    if rem > 0 {
        let silo_coords: Vec<[i32; 3]> = rt
            .machines
            .iter()
            .filter(|&(p, id)| {
                matches!(id.as_str(), "baf2:storage_silo" | "baf2:dense_silo") && slot.contains_xz(*p)
            })
            .map(|(&p, _)| p)
            .collect();
        for sp in silo_coords {
            if rem == 0 {
                break;
            }
            if let Some(s) = rt.persisted.silos.get_mut(&sp)
                && s.item == item_id
                && s.count > 0
            {
                let pull = s.count.min(rem);
                s.count -= pull;
                if s.count == 0 && !s.locked {
                    s.item.clear();
                }
                rem -= pull;
                taken += pull;
                crate::sync_silo_visual(host, level, rt, sp);
            }
        }
    }
    taken
}

/// Places missing blocks for Reactor Plan `Fill Shell` from player inventory + silos (or free on Sandbox ALL).
pub fn fill_reactor_shell(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    anchor: [i32; 3],
) -> (u32, u32) {
    let plan = rt
        .persisted
        .reactor_plans
        .entry(anchor)
        .or_default()
        .clone();
    let ev = reactor::eval_reactor_plan(&*host, level, anchor, &plan);
    let isl = SlotCoord::from_world_xz(anchor[0], anchor[2]);
    if !rt.slots.is_slot_strictly_active(isl) {
        return (0, 0);
    }
    let safe_frames: Vec<[i32; 3]> = ev
        .frame_missing
        .iter()
        .copied()
        .filter(|&p| crate::border_guard::pos_within_slot_and_y(isl, p))
        .collect();
    let safe_glass: Vec<[i32; 3]> = ev
        .glass_missing
        .iter()
        .copied()
        .filter(|&p| crate::border_guard::pos_within_slot_and_y(isl, p))
        .collect();
    let free_sandbox = false;
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    let mut placed_frames = 0u32;
    let mut placed_glass = 0u32;

    if let Some(st_frame) = host.block_state_id("baf2:reactor_frame[active=false]") {
        let avail = if free_sandbox {
            safe_frames.len() as u32
        } else {
            count_item_inv_and_silos(&*host, rt, player, isl, "baf2:reactor_frame")
        };
        let to_place = avail.min(safe_frames.len() as u32);
        if to_place > 0 {
            let consumed = if free_sandbox {
                to_place
            } else {
                consume_item_inv_and_silos(host, level, rt, player, isl, "baf2:reactor_frame", to_place)
            };
            for &p in safe_frames.iter().take(consumed as usize) {
                if matches!(level.set_block(host, p, st_frame, flags), Ok(true)) {
                    rt.machines.insert(p, "baf2:reactor_frame".into());
                    placed_frames += 1;
                }
            }
            let unplaced = consumed.saturating_sub(placed_frames);
            if unplaced > 0 && !free_sandbox {
                crate::give_item(host, player, "baf2:reactor_frame", unplaced);
            }
        }
    }
    if let Some(st_glass) = host.block_state_id("baf2:reactor_glass") {
        let avail = if free_sandbox {
            safe_glass.len() as u32
        } else {
            count_item_inv_and_silos(&*host, rt, player, isl, "baf2:reactor_glass")
        };
        let to_place = avail.min(safe_glass.len() as u32);
        if to_place > 0 {
            let consumed = if free_sandbox {
                to_place
            } else {
                consume_item_inv_and_silos(host, level, rt, player, isl, "baf2:reactor_glass", to_place)
            };
            for &p in safe_glass.iter().take(consumed as usize) {
                if matches!(level.set_block(host, p, st_glass, flags), Ok(true)) {
                    rt.machines.insert(p, "baf2:reactor_glass".into());
                    placed_glass += 1;
                }
            }
            let unplaced = consumed.saturating_sub(placed_glass);
            if unplaced > 0 && !free_sandbox {
                crate::give_item(host, player, "baf2:reactor_glass", unplaced);
            }
        }
    }
    if placed_frames + placed_glass > 0 {
        rt.dirty = true;
    }
    (placed_frames, placed_glass)
}

/// Places missing Battery Cells for Battery Plan `Fill Shell` from player inventory + silos (or free on Sandbox ALL).
pub fn fill_battery_shell(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    anchor: [i32; 3],
) -> u32 {
    let plan = rt
        .persisted
        .battery_plans
        .entry(anchor)
        .or_default()
        .clone();
    let ev = eval_battery_plan(&*host, level, anchor, &plan);
    let isl = SlotCoord::from_world_xz(anchor[0], anchor[2]);
    if !rt.slots.is_slot_strictly_active(isl) {
        return 0;
    }
    let safe_cells: Vec<[i32; 3]> = ev
        .missing_cells
        .iter()
        .copied()
        .filter(|&p| crate::border_guard::pos_within_slot_and_y(isl, p))
        .collect();
    let free_sandbox = false;
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    let mut placed = 0u32;
    if let Some(st_cell) = host.block_state_id("baf2:battery_cell") {
        let avail = if free_sandbox {
            safe_cells.len() as u32
        } else {
            count_item_inv_and_silos(&*host, rt, player, isl, "baf2:battery_cell")
        };
        let to_place = avail.min(safe_cells.len() as u32);
        if to_place > 0 {
            let consumed = if free_sandbox {
                to_place
            } else {
                consume_item_inv_and_silos(host, level, rt, player, isl, "baf2:battery_cell", to_place)
            };
            for &p in safe_cells.iter().take(consumed as usize) {
                if matches!(level.set_block(host, p, st_cell, flags), Ok(true)) {
                    rt.machines.insert(p, "baf2:battery_cell".into());
                    placed += 1;
                }
            }
            let unplaced = consumed.saturating_sub(placed);
            if unplaced > 0 && !free_sandbox {
                crate::give_item(host, player, "baf2:battery_cell", unplaced);
            }
        }
    }
    if placed > 0 {
        // If cuboid is now completely formed, exit plan mode!
        let ev2 = eval_battery_plan(&*host, level, anchor, &plan);
        if ev2.missing_cells.is_empty() && ev2.wrong_blocks.is_empty()
            && let Some(p) = rt.persisted.battery_plans.get_mut(&anchor) {
                p.plan_mode = false;
                p.guide_on = false;
            }
        rt.dirty = true;
    }
    placed
}

/// Formats comma-separated integers (`19,305,750`).
pub fn fmt_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Builds the 1:1 `Island power` breakdown modal (`island-power-overview.png`) shared by
/// `Charge Vault`, `Charging Pad`, `Solar Panel`, and the `Details` button inside `Generator`/`Volt Engine`.
pub fn build_island_power_snapshot(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    slot: SlotCoord,
) -> IslandPowerSnapshot {
    let stored = slot_power_get(rt, slot).round() as u64;
    let cap = power_capacity_for_slot(rt, slot).round() as u64;
    let net_f = slot_power_net(rt, slot);
    let net_per_s = net_f.round() as i32;

    let mut making: Vec<PowerBreakdownRow> = Vec::new();
    let mut storage: Vec<PowerBreakdownRow> = Vec::new();
    let mut using: Vec<PowerBreakdownRow> = Vec::new();

    // 1. MAKING: Generator, Volt Engine, Solar Panel, Reactors
    let mut gen_total = 0u32;
    let mut gen_run = 0u32;
    let mut gen_wait = 0u32;
    let mut volt_total = 0u32;
    let mut volt_run = 0u32;
    let mut volt_wait = 0u32;
    let mut solar_total = 0u32;
    let mut vault_total = 0u32;
    let mut battery_cells: Vec<[i32; 3]> = Vec::new();

    // Group USING by `(block_id, coupler_level)` -> `(total, running, draw_per_s)`
    let mut consumers: BTreeMap<(String, u8), (u32, u32, u32)> = BTreeMap::new();

    for (&pos, bid) in &rt.machines {
        if !slot.contains_xz(pos) {
            continue;
        }
        match bid.as_str() {
            "baf2:generator" => {
                gen_total += 1;
                let burn = rt.persisted.machine_slots.get(&pos).map(|m| m.burn_ticks).unwrap_or(0);
                if burn > 0 {
                    gen_run += 1;
                }
                if let Some((_, c)) = native_slots::read_fuel_slot(host, level, pos, bid) {
                    gen_wait += c;
                }
            }
            "baf2:volt_engine" => {
                volt_total += 1;
                let burn = rt.persisted.machine_slots.get(&pos).map(|m| m.burn_ticks).unwrap_or(0);
                if burn > 0 {
                    volt_run += 1;
                }
                if let Some((_, c)) = native_slots::read_fuel_slot(host, level, pos, bid) {
                    volt_wait += c;
                }
            }
            "baf2:solar_panel" => solar_total += 1,
            "baf2:charge_vault" => vault_total += 1,
            "baf2:battery_cell" => battery_cells.push(pos),
            "baf2:condenser"
            | "baf2:water_pump"
            | "baf2:centrifuge"
            | "baf2:coolant_mixer"
            | "baf2:synthesizer"
            | "baf2:shatter_mill"
            | "baf2:deep_drill"
            | "baf2:electric_drill"
            | "baf2:sky_tap"
            | "baf2:mob_farm"
            | "baf2:assembler"
            | "baf2:wire_mill"
            | "baf2:press"
            | "baf2:crystal_vat"
            | "baf2:recycler"
            | "baf2:crop_harvester"
            | "baf2:collider"
            | "baf2:smelter"
            | "baf2:crusher"
            | "baf2:alloy_kiln" => {
                let clvl = rt
                    .persisted
                    .coupler_levels
                    .get(&pos)
                    .copied()
                    .unwrap_or(if rt.persisted.electrified.contains(&pos) { 1 } else { 0 });
                // Uncoupled burner machines don't consume island power
                if matches!(bid.as_str(), "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln")
                    && clvl == 0
                {
                    continue;
                }
                let is_running = rt.persisted.machine_slots.get(&pos).is_some_and(|m| m.progress > 0)
                    || (rt.live.makers_busy.contains(&pos) && !rt.live.makers_unpowered.contains(&pos))
                    || (bid == "baf2:collider"
                        && rt.persisted.colliders.get(&pos).is_some_and(|c| !c.hold && c.star_alloy >= 16 && c.glow_dust >= 4));
                let base_w: u32 = match bid.as_str() {
                    "baf2:condenser" | "baf2:water_pump" => 30,
                    "baf2:centrifuge" => 50,
                    "baf2:coolant_mixer" => 60,
                    "baf2:synthesizer" => 20,
                    "baf2:shatter_mill" | "baf2:deep_drill" => 24,
                    "baf2:electric_drill" | "baf2:wire_mill" | "baf2:press" | "baf2:assembler" | "baf2:recycler" | "baf2:crop_harvester" => 8,
                    "baf2:sky_tap" => 6,
                    "baf2:crystal_vat" => 100,
                    "baf2:mob_farm" => {
                        let mob = rt.persisted.mob_farm_mobs.get(&pos).map(String::as_str).unwrap_or("Cow");
                        horizon_baf2_proto::mob_farm_spec(mob).1 as u32
                    }
                    "baf2:collider" => {
                        let (_, _, ready) = crate::scan_collider_lasers(host, level, pos);
                        (ready as u32) * 5_000
                    }
                    _ => 0,
                };
                let draw_w = if clvl > 0 {
                    let (mult, c_w) = recipes::coupler_divisor_and_power(clvl);
                    if base_w > 0 { base_w * mult } else { c_w as u32 }
                } else {
                    base_w
                };
                let entry = consumers.entry((bid.clone(), clvl)).or_insert((0, 0, 0));
                entry.0 += 1;
                if is_running {
                    entry.1 += 1;
                    entry.2 += draw_w;
                }
            }
            _ => {}
        }
    }

    let mut making_total = 0u32;
    if gen_total > 0 {
        let rate = gen_run * 20;
        making_total += rate;
        making.push(PowerBreakdownRow {
            icon_item: "baf2:generator".into(),
            title: format!("Generator x{gen_total}"),
            subtitle: format!("{gen_run} running · {gen_wait} Coal or Charcoal waiting"),
            value_text: if rate > 0 { format!("+{}/s", fmt_commas(rate as u64)) } else { "0/s".into() },
            tone: if rate > 0 { 1 } else { 0 },
        });
    }
    if volt_total > 0 {
        let rate = volt_run * 100;
        making_total += rate;
        making.push(PowerBreakdownRow {
            icon_item: "baf2:volt_engine".into(),
            title: format!("Volt Engine x{volt_total}"),
            subtitle: format!("{volt_run} running · {volt_wait} Voltite Cells waiting"),
            value_text: if rate > 0 { format!("+{}/s", fmt_commas(rate as u64)) } else { "0/s".into() },
            tone: if rate > 0 { 1 } else { 0 },
        });
    }
    if solar_total > 0 {
        let rate = solar_total * crate::machine_ops::solar_power_per_s(rt.live.night);
        making_total += rate;
        making.push(PowerBreakdownRow {
            icon_item: "baf2:solar_panel".into(),
            title: format!("Solar Panel x{solar_total}"),
            subtitle: "4/s each by day, 2/s at night".into(),
            value_text: format!("+{}/s", fmt_commas(rate as u64)),
            tone: 1,
        });
    }
    // Reactors on this island
    let mut rx_count = 0u32;
    let mut rx_run = 0u32;
    let mut rx_mw = 0u32;
    for (&anchor, st) in &rt.persisted.reactors {
        if SlotCoord::from_world_xz(anchor[0], anchor[2]) != slot {
            continue;
        }
        rx_count += 1;
        if st.running {
            rx_run += 1;
            if let Some(snap) = reactor::build_snapshot(
                host,
                level,
                &rt.persisted.reactor_port_modes,
                &rt.persisted.reactors,
                anchor,
                |det| crate::reactor_coolant_info(host, level, rt, det).0,
                false,
            ) {
                rx_mw += snap.power_mw.max(0) as u32;
            }
        }
    }
    if rx_count > 0 {
        making_total += rx_mw;
        making.push(PowerBreakdownRow {
            icon_item: "baf2:reactor_frame".into(),
            title: format!("Reactor x{rx_count}"),
            subtitle: format!("{rx_run} running"),
            value_text: format!("+{}/s", fmt_commas(rx_mw as u64)),
            tone: if rx_mw > 0 { 1 } else { 0 },
        });
    }

    // 2. STORAGE: Base Core (4,000) + Charge Vault (+8,000 each) + Batteries
    let mut storage_total = 4_000u64;
    if vault_total > 0 {
        let add = (vault_total as u64) * 8_000;
        storage_total += add;
        storage.push(PowerBreakdownRow {
            icon_item: "baf2:charge_vault".into(),
            title: format!("Charge Vault x{vault_total}"),
            subtitle: String::new(),
            value_text: format!("+{}", fmt_commas(add)),
            tone: 3,
        });
    }
    let mut seen_bat: std::collections::HashSet<[i32; 3]> = std::collections::HashSet::new();
    let mut bat_count = 0u32;
    let mut bat_total_cap = 0u64;
    for bp in battery_cells {
        if seen_bat.contains(&bp) {
            continue;
        }
        if let Some((_, _, formed, bcap, blocks)) = crate::detect_battery_multiblock(host, level, bp) {
            for b in blocks {
                seen_bat.insert(b);
            }
            if formed {
                bat_count += 1;
                bat_total_cap += bcap;
            }
        }
    }
    if bat_count > 0 {
        storage_total += bat_total_cap;
        storage.push(PowerBreakdownRow {
            icon_item: "baf2:battery_cell".into(),
            title: format!("Battery x{bat_count}"),
            subtitle: String::new(),
            value_text: format!("+{}", fmt_commas(bat_total_cap)),
            tone: 3,
        });
    }
    if storage.is_empty() {
        storage.push(PowerBreakdownRow {
            icon_item: "baf2:homestead_core".into(),
            title: "Homestead Core".into(),
            subtitle: "Base island store".into(),
            value_text: "+4,000".into(),
            tone: 3,
        });
    }

    // 3. USING: sorted active first (descending draw), then idle
    let mut using_rows: Vec<(u32, PowerBreakdownRow)> = Vec::new();
    let mut using_total = 0u32;
    for ((bid, clvl), (total, run, draw)) in consumers {
        using_total += draw;
        let cname = match clvl {
            1 => format!("{} (Power Coupler) x{total}", pretty_item_name(&bid)),
            2 => format!("{} (Advanced Coupler) x{total}", pretty_item_name(&bid)),
            3 => format!("{} (Nova Coupler) x{total}", pretty_item_name(&bid)),
            _ => format!("{} x{total}", pretty_item_name(&bid)),
        };
        using_rows.push((
            draw,
            PowerBreakdownRow {
                icon_item: bid,
                title: cname,
                subtitle: format!("{run} running"),
                value_text: if draw > 0 {
                    format!("-{}/s", fmt_commas(draw as u64))
                } else {
                    "idle".into()
                },
                tone: if draw > 0 { 2 } else { 0 },
            },
        ));
    }
    using_rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
    using.extend(using_rows.into_iter().map(|(_, r)| r));

    let status_text = if stored >= cap && cap > 0 {
        format!("{}/s · full", if net_per_s >= 0 { format!("+{net_per_s}") } else { format!("{net_per_s}") })
    } else if net_per_s > 0 {
        let secs = ((cap.saturating_sub(stored)) as f64 / net_per_s as f64).ceil() as u64;
        if secs >= 60 {
            format!("+{net_per_s}/s · full in {} min", secs / 60)
        } else {
            format!("+{net_per_s}/s · full in {secs} s")
        }
    } else if net_per_s < 0 {
        let secs = (stored as f64 / (-net_per_s) as f64).ceil() as u64;
        if secs >= 60 {
            format!("{net_per_s}/s · empty in {} min", secs / 60)
        } else {
            format!("{net_per_s}/s · empty in {secs} s")
        }
    } else {
        "0/s · steady".into()
    };

    IslandPowerSnapshot {
        stored,
        cap: cap.max(storage_total),
        net_per_s,
        status_text,
        making_total,
        storage_total: cap.max(storage_total),
        using_total,
        making,
        storage,
        using,
    }
}

/// Builds the 1:1 `Water` / `Cryo` Network detail modal matching `Island power`'s 3-section layout.
pub fn build_water_detail_snapshot(
    rt: &FactoryRuntime,
    pos: [i32; 3],
    force_cryo: bool,
) -> WaterNetDetailSnapshot {
    let fi = rt.fluid_state.get(&pos).copied().unwrap_or_default();
    let kind = if force_cryo { 2 } else { fi.fluid_kind.max(1) };
    let net_id = fi.network_id;
    let mut making = Vec::new();
    let mut storage = Vec::new();
    let mut using = Vec::new();
    let mut makers_cnt = 0u32;
    let mut tanks_cnt = 0u32;
    let mut users_cnt = 0u32;

    if net_id != 0 {
        for (&p, info) in &rt.fluid_state {
            if info.network_id != net_id {
                continue;
            }
            if let Some(bid) = rt.machines.get(&p) {
                match bid.as_str() {
                    "baf2:condenser" | "baf2:water_pump" | "baf2:coolant_mixer" => makers_cnt += 1,
                    "baf2:fluid_tank" => tanks_cnt += 1,
                    "baf2:centrifuge" | "baf2:synthesizer" | "baf2:reactor_port" => users_cnt += 1,
                    _ => {}
                }
            }
        }
    }
    let fname = if kind == 2 { "Cryo" } else { "water" };
    if makers_cnt > 0 {
        making.push(PowerBreakdownRow {
            icon_item: if kind == 2 { "baf2:coolant_mixer" } else { "baf2:condenser" }.into(),
            title: format!("{} x{makers_cnt}", if kind == 2 { "Coolant Mixer" } else { "Condenser" }),
            subtitle: format!("{makers_cnt} running"),
            value_text: format!("+{}/s", fi.supply_per_sec),
            tone: 1,
        });
    }
    if tanks_cnt > 0 {
        storage.push(PowerBreakdownRow {
            icon_item: "baf2:fluid_tank".into(),
            title: format!("Fluid Tank x{tanks_cnt}"),
            subtitle: "2,000 capacity each".into(),
            value_text: format!("+{}", fmt_commas(fi.cap as u64)),
            tone: 3,
        });
    }
    if users_cnt > 0 {
        using.push(PowerBreakdownRow {
            icon_item: "baf2:reactor_port".into(),
            title: format!("Connected Users x{users_cnt}"),
            subtitle: "Centrifuge / Synthesizer / Reactor".into(),
            value_text: format!("-{}/s", fi.used_per_sec),
            tone: 2,
        });
    }
    let net_per_s = fi.supply_per_sec as i32 - fi.used_per_sec as i32;
    let status_text = if fi.cap == 0 {
        format!("{} {fname}/s · no storage", fi.supply_per_sec)
    } else {
        format!("{net_per_s:+} {fname}/s · steady")
    };
    WaterNetDetailSnapshot {
        pos,
        fluid_kind: kind,
        stored: fi.stored,
        cap: fi.cap,
        net_per_s,
        status_text,
        making_total: fi.supply_per_sec,
        storage_total: fi.cap,
        using_total: fi.used_per_sec,
        making,
        storage,
        using,
    }
}

// =========================================================================
// EXHAUSTIVE RECURSIVE END-TO-END 3D QUEST DEPENDENCY & STORAGE SOLVER
// =========================================================================

#[derive(Clone, Debug)]
struct StoredStock {
    pos: [i32; 3],
    /// The block that holds the stock (`baf2:storage_silo`, `minecraft:chest`).
    source_id: String,
    item_id: String,
    count: u32,
}

/// A tree of the island: the log of it to cut next.
#[derive(Clone, Debug)]
struct GuideTree {
    log: [i32; 3],
    /// What its logs give (`minecraft:oak_log`).
    item_id: String,
    /// A player already cut some of it.
    started: bool,
}

/// A machine that brings a raw material in by itself, right now.
#[derive(Clone, Debug)]
struct GuideMaker {
    pos: [i32; 3],
    item_id: String,
    /// The belt it unloads onto, where what it makes is to be found.
    belt: Option<([i32; 3], String)>,
}

#[derive(Clone, Debug, Default)]
struct IslandGuideWorld {
    origin: [i32; 3],
    player_pos: [f64; 3],
    tier: u32,
    island_power: f64,
    /// Placed blocks on this island (machines, benches, silos, deposits, trees, chests, crafting tables, furnaces).
    blocks: Vec<([i32; 3], String)>,
    /// Existing stock in Silos, Dense Silos, Vanilla Chests/Barrels, Machine Outputs, Colliders & Reactors.
    storage: Vec<StoredStock>,
    trees: Vec<GuideTree>,
    /// A sapling of the island is growing into a tree.
    tree_growing: bool,
    makers: Vec<GuideMaker>,
    /// Set of burner/processor positions that already have fuel or coupler power.
    fueled_or_elec: HashSet<[i32; 3]>,
    /// Set of machine positions currently holding input items actively processing.
    processing_output: HashMap<String, [i32; 3]>,
}

impl IslandGuideWorld {
    fn dist_sq_to_player(&self, p: [i32; 3]) -> f64 {
        let dx = p[0] as f64 + 0.5 - self.player_pos[0];
        let dy = p[1] as f64 + 0.5 - self.player_pos[1];
        let dz = p[2] as f64 + 0.5 - self.player_pos[2];
        dx * dx + dy * dy + dz * dz
    }

    /// The block the guide saw at `pos`; empty when it saw none there.
    fn block_id_at(&self, pos: [i32; 3]) -> &str {
        self.blocks
            .iter()
            .find(|(p, _)| *p == pos)
            .map_or("", |(_, id)| id.as_str())
    }

    fn nearest_block(&self, wanted: &[&str]) -> Option<([i32; 3], String)> {
        self.blocks
            .iter()
            .filter(|(_, id)| wanted.contains(&id.as_str()))
            .min_by(|(a, _), (b, _)| {
                self.dist_sq_to_player(*a)
                    .partial_cmp(&self.dist_sq_to_player(*b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .cloned()
    }

    fn nearest_uncovered_deposit(&self, deposit_ids: &[&str]) -> Option<([i32; 3], String)> {
        let drill_bases: HashSet<[i32; 3]> = self
            .blocks
            .iter()
            .filter(|(_, id)| {
                matches!(
                    id.as_str(),
                    "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill"
                )
            })
            .map(|(p, _)| [p[0], p[1] - 1, p[2]])
            .collect();
        self.blocks
            .iter()
            .filter(|(p, id)| deposit_ids.contains(&id.as_str()) && !drill_bases.contains(p))
            .min_by(|(a, _), (b, _)| {
                self.dist_sq_to_player(*a)
                    .partial_cmp(&self.dist_sq_to_player(*b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .cloned()
            .or_else(|| self.nearest_block(deposit_ids))
    }

    /// The deposit kinds that already have a drill standing on one of their blocks.
    fn drilled_deposit_kinds(&self) -> HashSet<&str> {
        let drill_bases: HashSet<[i32; 3]> = self
            .blocks
            .iter()
            .filter(|(_, id)| {
                matches!(
                    id.as_str(),
                    "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill"
                )
            })
            .map(|(p, _)| [p[0], p[1] - 1, p[2]])
            .collect();
        self.blocks
            .iter()
            .filter(|(p, id)| id.ends_with("_deposit") && drill_bases.contains(p))
            .map(|(_, id)| id.as_str())
            .collect()
    }

    /// The log to cut next, of any tree or of those that give `item_id`. A tree that is started
    /// is cut down to its last log before the guide turns to another one, unless the player left it.
    fn tree_to_cut(&self, item_id: Option<&str>) -> Option<[i32; 3]> {
        const STILL_AT_IT_SQ: f64 = 20.0 * 20.0;
        let away = |tree: &&GuideTree| {
            let dist = self.dist_sq_to_player(tree.log);
            (!(tree.started && dist <= STILL_AT_IT_SQ), dist)
        };
        self.trees
            .iter()
            .filter(|tree| item_id.is_none_or(|item| tree.item_id == item))
            .min_by(|a, b| {
                let (a, b) = (away(a), away(b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            })
            .map(|tree| tree.log)
    }

    /// The nearest machine that brings `item_id` in by itself.
    fn maker_of(&self, item_id: &str) -> Option<&GuideMaker> {
        self.makers
            .iter()
            .filter(|maker| maker.item_id == item_id)
            .min_by(|a, b| self.dist_sq_to_player(a.pos).total_cmp(&self.dist_sq_to_player(b.pos)))
    }

    /// Where `item_id` is in stock on the island (a Silo, a chest, the output of a machine): the
    /// nearest place that holds `need` of it, else the one that holds the most. What a machine is
    /// still bringing in is [`Self::maker_of`]'s: its count moves all the time.
    fn find_stored_item(&self, item_id: &str, need: u32) -> Option<&StoredStock> {
        let is_maker = |pos: [i32; 3]| self.makers.iter().any(|maker| maker.pos == pos);
        let rank = |stock: &StoredStock| {
            (need.saturating_sub(stock.count), self.dist_sq_to_player(stock.pos))
        };
        self.storage
            .iter()
            .filter(|s| s.item_id == item_id && s.count > 0 && !is_maker(s.pos))
            .min_by(|a, b| {
                let (a, b) = (rank(a), rank(b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            })
    }

    /// Two blocks from the Collider at `collider`, on the first of its four sides that has no
    /// Laser and nothing in the way; `None` when every side is taken.
    fn free_laser_spot(&self, collider: [i32; 3]) -> Option<[i32; 3]> {
        [[1, 0], [0, 1], [-1, 0], [0, -1]].into_iter().find_map(|[dx, dz]| {
            let at = |dist: i32| [collider[0] + dx * dist, collider[1], collider[2] + dz * dist];
            let free = (1..=3).all(|dist| {
                crate::border_guard::same_slot_xz(collider, at(dist)) && self.block_id_at(at(dist)).is_empty()
            });
            free.then(|| at(2))
        })
    }
}

/// What the guide tells the player: the step, and where in the world it happens.
#[derive(Clone, Debug)]
struct GuideStep {
    /// `None` when no place matters more than another: the client then shows the step on the
    /// quest card and draws nothing in the world. Never a stand-in position.
    target: Option<[f64; 3]>,
    /// The step's English reading (`QuestStep::label_en`).
    label: String,
    step: QuestStep,
    /// What this step is a step toward making, the nearest first: the bench or the machine that
    /// makes one of these shows it first.
    makes: Vec<String>,
}

impl GuideStep {
    fn new(target: Option<[f64; 3]>, step: QuestStep) -> Self {
        Self {
            target,
            label: step.label_en(),
            step,
            makes: Vec::new(),
        }
    }

    fn toward(mut self, item_id: &str) -> Self {
        self.makes.push(item_id.to_owned());
        self
    }

    fn at(target: [f64; 3], step: QuestStep) -> Self {
        Self::new(Some(target), step)
    }

    /// Set `block` down where the player likes. A block that only works against another one
    /// (`needs_a_neighbour`) gets no target either, but is not said to go anywhere, and the Sky Tap
    /// is said to go over the void.
    fn place(block: &str) -> Self {
        let step = QuestStep::new(StepVerb::Place, block);
        Self::new(
            None,
            match block {
                "baf2:sky_tap" => step.hint("over_void"),
                _ if needs_a_neighbour(block) => step,
                _ => step.hint("anywhere"),
            },
        )
    }

    fn waypoint(&self) -> Option<QuestWaypoint3D> {
        self.target.map(|target| QuestWaypoint3D {
            target,
            label: self.label.clone(),
            step: self.step.clone(),
        })
    }
}

/// Blocks that do nothing by themselves: they work with what stands next to them (a line, a
/// Silo, water, other cells). Every other block a quest asks for works wherever it stands.
fn needs_a_neighbour(block: &str) -> bool {
    crate::is_forward_placed_logistics(block)
        || matches!(
            block,
            "baf2:coolant_mixer"
                | "baf2:battery_cell"
                | "baf2:laser"
                | "baf2:tree_cutter"
                | "baf2:burner_drill"
                | "baf2:electric_drill"
                | "baf2:deep_drill"
        )
}

fn block_center(p: [i32; 3]) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.65, p[2] as f64 + 0.5]
}

/// Captures a bounded, ultra-fast (<0.15ms) snapshot of this island's machines, storage containers
/// (Silos + Chests + Barrels + Machine outputs), deposits, and live trees for the recursive quest guide.
fn build_island_guide_world(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    slot: SlotCoord,
    tier: u32,
    player_pos: [f64; 3],
) -> IslandGuideWorld {
    let origin = slot.anchor();
    let [ox, oy, oz] = origin;
    let mut world = IslandGuideWorld {
        origin,
        player_pos,
        tier,
        island_power: slot_power_get(rt, slot),
        ..Default::default()
    };
    let mut seen_blocks: HashSet<[i32; 3]> = HashSet::new();

    // 1. All tracked BAF2 machines, benches, silos, colliders, reactors on this island (O(M))
    for (&pos, bid) in &rt.machines {
        if !slot.contains_xz(pos) {
            continue;
        }
        seen_blocks.insert(pos);
        world.blocks.push((pos, bid.clone()));
        // What stands in a Laser's way on the Collider's four sides, plain blocks included.
        if bid == "baf2:collider" {
            for [dx, dz] in [[1, 0], [0, 1], [-1, 0], [0, -1]] {
                for dist in 1..=3 {
                    let p = [pos[0] + dx * dist, pos[1], pos[2] + dz * dist];
                    if let Some(id) = level.block(host, p).map(|k| k.id(host))
                        && !matches!(id.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
                    {
                        world.blocks.push((p, id));
                    }
                }
            }
        }

        let is_elec = rt.persisted.electrified.contains(&pos)
            || rt.persisted.coupler_levels.get(&pos).copied().unwrap_or(0) > 0;
        let has_burn = rt
            .persisted
            .machine_slots
            .get(&pos)
            .is_some_and(|m| m.burn_ticks > 0)
            || native_slots::read_fuel_slot(host, level, pos, bid).is_some();
        if is_elec || has_burn {
            world.fueled_or_elec.insert(pos);
        }

        // Native BlockEntity machine output slots (Smelter, Crusher, Drills, Wire Mill, Press, etc.)
        if let Some((oid, ocnt)) = native_slots::peek_first_output(host, level, pos, bid)
            && ocnt > 0
        {
            world.storage.push(StoredStock {
                pos,
                source_id: bid.clone(),
                item_id: oid,
                count: ocnt,
            });
        }
        // Check if machine is actively smelting/crushing/pressing a specific output right now
        if let Some((in_id, _)) = native_slots::first_input_item(host, level, pos, bid) {
            let target = crate::machine_target(rt, pos, bid);
            let watered = rt.watered.contains(&pos);
            if let Some((oid, _, _, _)) = recipes::processor_recipe(bid, &in_id, target, watered, tier) {
                world.processing_output.entry(oid.to_owned()).or_insert(pos);
            }
        }
    }

    // 2. All Storage Silos & Dense Silos on this island (`192×192` exact slot check `P0-16`)
    for (&pos, silo) in &rt.persisted.silos {
        if !slot.contains_xz(pos) {
            continue;
        }
        if silo.count > 0 && !silo.item.is_empty() {
            let sname = rt
                .machines
                .get(&pos)
                .cloned()
                .unwrap_or_else(|| "baf2:storage_silo".to_owned());
            world.storage.push(StoredStock {
                pos,
                source_id: sname,
                item_id: silo.item.clone(),
                count: silo.count,
            });
        }
    }

    // 3. Particle Colliders with ready Nova Matter & Reactors with ready Spent Pellets
    for (&pos, col) in &rt.persisted.colliders {
        if slot.contains_xz(pos) && col.nova_out > 0 {
            world.storage.push(StoredStock {
                pos,
                source_id: "baf2:collider".into(),
                item_id: "baf2:nova_matter".into(),
                count: col.nova_out,
            });
        }
    }
    for (&pos, r_st) in &rt.persisted.reactors {
        if slot.contains_xz(pos) && r_st.waste_stored > 0 {
            world.storage.push(StoredStock {
                pos,
                source_id: "baf2:reactor_port".into(),
                item_id: "baf2:spent_pellet".into(),
                count: r_st.waste_stored,
            });
        }
    }

    // 4. Every chest and barrel of the island, at any height, wherever its owner put it.
    let (min_x, max_x, min_z, max_z) = slot.bounds_xz();
    let (mid_x, mid_z) = (min_x + (max_x - min_x) / 2, min_z + (max_z - min_z) / 2);
    let (low, high) = (
        horizon_baf2_proto::ISLAND_BUILD_MIN_Y,
        horizon_baf2_proto::ISLAND_BUILD_MAX_Y + 1,
    );
    for (x0, x1) in [(min_x, mid_x), (mid_x, max_x + 1)] {
        for (z0, z1) in [(min_z, mid_z), (mid_z, max_z + 1)] {
            for chest in level.block_entities(host, [x0, low, z0], [x1, high, z1]).unwrap_or_default() {
                if !recipes::is_chest_block(&chest.id) || !seen_blocks.insert(chest.pos) {
                    continue;
                }
                let mut held: BTreeMap<String, u32> = BTreeMap::new();
                for s in 0..27u32 {
                    if let Some((item, count)) = native_slots::read_slot(host, level, chest.pos, s) {
                        *held.entry(item).or_default() += count;
                    }
                }
                world.blocks.push((chest.pos, chest.id.clone()));
                world.storage.extend(held.into_iter().map(|(item_id, count)| StoredStock {
                    pos: chest.pos,
                    source_id: chest.id.clone(),
                    item_id,
                    count,
                }));
            }
        }
    }

    // 5. Bounded surface scan around island origin (±22) + player (±14) for Trees, Deposits,
    //    Crafting Tables & Furnaces — strictly clamped to `slot`!
    let mut logs: Vec<[i32; 3]> = Vec::new();
    let mut inspect_pos = |p: [i32; 3]| {
        if !slot.contains_xz(p) || !seen_blocks.insert(p) {
            return;
        }
        let Some(k) = level.block(host, p) else {
            return;
        };
        let bid = k.id(host);
        if bid == "minecraft:air"
            || bid == "minecraft:grass_block"
            || bid == "minecraft:dirt"
            || bid == "minecraft:oak_leaves"
            || bid == "minecraft:smooth_stone"
        {
            return;
        }
        if crate::trees::is_tree_log(&bid) {
            logs.push(p);
        } else if bid.ends_with("_deposit")
            || matches!(
                bid.as_str(),
                "minecraft:crafting_table"
                    | "minecraft:furnace"
                    | "minecraft:blast_furnace"
                    | "minecraft:water"
                    | "minecraft:wheat"
            )
        {
            world.blocks.push((p, bid.clone()));
            if matches!(bid.as_str(), "minecraft:furnace" | "minecraft:blast_furnace") {
                if let Some((iid, cnt)) = native_slots::read_slot(host, level, p, 2) {
                    world.storage.push(StoredStock {
                        pos: p,
                        source_id: bid.clone(),
                        item_id: iid,
                        count: cnt,
                    });
                }
                if native_slots::read_slot(host, level, p, 1).is_some() {
                    world.fueled_or_elec.insert(p);
                }
            }
        }
    };

    // Scan core island surface (deposits at y=oy, machines/chests/trees at y=oy+1..oy+2)
    for dx in -22..=22 {
        for dz in -22..=22 {
            inspect_pos([ox + dx, oy, oz + dz]);
            inspect_pos([ox + dx, oy + 1, oz + dz]);
        }
    }
    // Also check player's immediate surroundings (supports expanded 161x161 islands!)
    let px = player_pos[0].floor() as i32;
    let pz = player_pos[2].floor() as i32;
    if (px - ox).abs() > 14 || (pz - oz).abs() > 14 {
        for dx in -14..=14 {
            for dz in -14..=14 {
                inspect_pos([px + dx, oy, pz + dz]);
                inspect_pos([px + dx, oy + 1, pz + dz]);
            }
        }
    }
    // Check all known CORE_TIERS deposit coordinates across full expanded 161x161 island
    for spec in recipes::CORE_TIERS {
        for &(_, [dx, dz]) in spec.new_deposits {
            inspect_pos([ox + dx, oy, oz + dz]);
        }
    }

    find_trees(host, level, rt, slot, logs, &mut world);
    find_makers(host, level, rt, slot, &mut world);
    world
}

/// Tells the trees among the island's `logs`: those a player started to fell, then the nearest
/// one of each wood. Logs that are part of a build are left alone.
fn find_trees(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    slot: SlotCoord,
    mut logs: Vec<[i32; 3]>,
    world: &mut IslandGuideWorld,
) {
    use crate::trees::{Cell, LevelView, TreeWorld, connected_logs, has_natural_leaves, log_item, lowest_log_over};
    /// Groups of logs looked at in one pass: a house of logs is many of them.
    const MAX_JUDGED: usize = 16;
    let view = LevelView::new(host, level);
    world.tree_growing = rt.trees.is_growing(slot);
    for base in rt.trees.started(slot) {
        if let Some((log, wood)) = lowest_log_over(&view, base) {
            world.trees.push(GuideTree { log, item_id: log_item(wood), started: true });
        }
    }
    logs.sort_by(|a, b| world.dist_sq_to_player(*a).total_cmp(&world.dist_sq_to_player(*b)));
    let mut judged: HashSet<[i32; 3]> = HashSet::new();
    let mut woods: HashSet<u8> = HashSet::new();
    let mut looked_at = 0;
    for log in logs {
        let Cell::Log(wood) = view.cell(log) else { continue };
        if looked_at == MAX_JUDGED {
            break;
        }
        if woods.contains(&wood) || !judged.insert(log) {
            continue;
        }
        looked_at += 1;
        let mut tree = connected_logs(&view, log);
        judged.extend(tree.iter().copied());
        tree.push(log);
        if has_natural_leaves(&view, &tree) {
            woods.insert(wood);
            world.trees.push(GuideTree { log, item_id: log_item(wood), started: false });
        }
    }
}

/// Finds the drills that dig and the Tree Cutters that cut on the island, with what they bring in.
fn find_makers(host: &dyn Host, level: LevelRef, rt: &FactoryRuntime, slot: SlotCoord, world: &mut IslandGuideWorld) {
    for (&pos, block_id) in rt.machines.iter().filter(|(pos, _)| slot.contains_xz(**pos)) {
        let electric = matches!(block_id.as_str(), "baf2:electric_drill" | "baf2:deep_drill")
            || machine_ops::coupler_level_at(rt, pos) > 0;
        let runs = if electric { world.island_power >= 1.0 } else { world.fueled_or_elec.contains(&pos) };
        if !runs {
            continue;
        }
        let facing = || level.block_property(host, pos, "facing").unwrap_or_else(|| "east".to_owned());
        let item_id = match block_id.as_str() {
            "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill" => level
                .block(host, [pos[0], pos[1] - 1, pos[2]])
                .and_then(|under| recipes::deposit_to_raw_ore(&under.id(host)))
                .map(str::to_owned),
            "baf2:tree_cutter" => {
                let behind = machine_ops::front_of(pos, crate::opposite_facing(&facing()));
                match behind.map(|at| crate::trees::cutter_target(host, level, at)) {
                    Some(crate::trees::CutterTarget::Tree(wood)) => Some(crate::trees::log_item(wood)),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(item_id) = item_id else { continue };
        let belt = machine_ops::front_of(pos, &facing())
            .and_then(|at| level.block(host, at).map(|k| (at, k.id(host))))
            .filter(|(_, id)| recipes::is_belt_block(id));
        world.makers.push(GuideMaker { pos, item_id, belt });
    }
}

/// Mining pickaxe tier currently held in player's inventory (`0=none, 1=wood, 2=stone, 3=iron+`).
/// The tool to make before going down for `item_id`: the ore that gives it in the Wild asks
/// for one (`docs/WORLDS.md`, D-24) and the player carries none that does.
fn wild_tool_to_make(inv: &BTreeMap<String, u32>, item_id: &str) -> Option<&'static str> {
    use crate::wilds_harvest::{Tool, tool_for, tool_of};
    let need = tool_for(match item_id {
        "minecraft:raw_gold" => "minecraft:gold_ore",
        "baf2:raw_voltite" => "baf2:voltite_ore",
        "minecraft:diamond" => "minecraft:diamond_ore",
        "baf2:raw_uranium" => "baf2:uranium_ore",
        "baf2:comet_shard" | "baf2:comet_core" => "baf2:comet_ore",
        "baf2:isotope_shard" => "baf2:isotope_comet_block",
        _ => return None,
    });
    let best = inv.iter().filter(|(_, n)| **n > 0).map(|(id, _)| tool_of(id)).max().unwrap_or(Tool::Hand);
    if best >= need {
        return None;
    }
    match need {
        Tool::IronHammer => Some("baf2:iron_hammer"),
        Tool::VeinBreaker => Some("baf2:vein_breaker"),
        Tool::StarboreDrill => Some("baf2:starbore_drill"),
        Tool::IronPickaxe | Tool::Pickaxe => Some("minecraft:iron_pickaxe"),
        Tool::Hand => None,
    }
}

fn best_pickaxe_tier(inv: &BTreeMap<String, u32>) -> u8 {
    let has = |id: &str| inv.get(id).copied().unwrap_or(0) > 0;
    if has("minecraft:iron_pickaxe")
        || has("minecraft:diamond_pickaxe")
        || has("minecraft:netherite_pickaxe")
        || has("baf2:iron_hammer")
        || has("baf2:vein_breaker")
        || has("baf2:starbore_drill")
        || has("baf2:nova_multitool")
    {
        3
    } else if has("minecraft:stone_pickaxe") {
        2
    } else if has("minecraft:wooden_pickaxe") || has("minecraft:golden_pickaxe") {
        1
    } else {
        0
    }
}

/// Returns `(machine_candidates, input_item_id, input_per_out, needs_power_or_fuel)` for items
/// made inside a processor machine (Smelter, Crusher, Wire Mill, Press, Alloy Kiln, Centrifuge, etc.).
fn processor_source_for_item(
    item_id: &str,
    world: &IslandGuideWorld,
) -> Option<(&'static [&'static str], &'static str, u32, bool)> {
    match item_id {
        "minecraft:iron_ingot" => {
            let input = if world.nearest_block(&["baf2:crusher"]).is_some() {
                "baf2:iron_grit"
            } else {
                "minecraft:raw_iron"
            };
            Some((&["baf2:smelter", "minecraft:furnace"], input, 1, true))
        }
        "minecraft:copper_ingot" => {
            let input = if world.nearest_block(&["baf2:crusher"]).is_some() {
                "baf2:copper_grit"
            } else {
                "minecraft:raw_copper"
            };
            Some((&["baf2:smelter", "minecraft:furnace"], input, 1, true))
        }
        "minecraft:gold_ingot" => {
            let input = if world.nearest_block(&["baf2:crusher"]).is_some() {
                "baf2:gold_grit"
            } else {
                "minecraft:raw_gold"
            };
            Some((&["baf2:smelter", "minecraft:furnace"], input, 1, true))
        }
        "minecraft:glass" => Some((&["baf2:smelter", "minecraft:furnace"], "minecraft:sand", 1, true)),
        "minecraft:bread" => Some((&["baf2:smelter"], "minecraft:wheat", 2, true)),
        "minecraft:sand" => Some((&["baf2:crusher", "baf2:shatter_mill"], "minecraft:cobblestone", 1, true)),
        "baf2:iron_grit" => Some((&["baf2:crusher", "baf2:shatter_mill"], "minecraft:raw_iron", 1, true)),
        "baf2:copper_grit" => Some((&["baf2:crusher", "baf2:shatter_mill"], "minecraft:raw_copper", 1, true)),
        "baf2:gold_grit" => Some((&["baf2:crusher", "baf2:shatter_mill"], "minecraft:raw_gold", 1, true)),
        "baf2:voltite_dust" => Some((&["baf2:crusher", "baf2:shatter_mill"], "baf2:raw_voltite", 1, true)),
        "baf2:uranium_grit" => Some((&["baf2:crusher", "baf2:shatter_mill"], "baf2:raw_uranium", 1, true)),
        "baf2:iron_plate" => Some((&["baf2:press"], "minecraft:iron_ingot", 1, false)),
        "baf2:gold_plate" => Some((&["baf2:press"], "minecraft:gold_ingot", 1, false)),
        "baf2:copper_wire" => Some((&["baf2:wire_mill"], "minecraft:copper_ingot", 1, false)),
        "baf2:steel_bar" => Some((&["baf2:alloy_kiln"], "baf2:iron_grit", 2, true)),
        "baf2:graphite" => Some((&["baf2:press"], "minecraft:coal", 4, false)),
        "baf2:uranium_pellet" => Some((&["baf2:centrifuge"], "baf2:uranium_grit", 12, false)),
        "baf2:plutonium_pellet" => Some((&["baf2:centrifuge"], "baf2:spent_pellet", 4, false)),
        "baf2:biomass" => Some((&["baf2:crusher", "baf2:shatter_mill"], "minecraft:wheat", 1, true)),
        "baf2:glow_dust" => Some((&["baf2:crusher", "baf2:shatter_mill"], "baf2:spent_pellet", 1, true)),
        "baf2:relay_coil" => Some((&["baf2:recycler"], "baf2:machine_parts", 1, false)),
        "baf2:moonstone" if world.nearest_block(&["baf2:crystal_vat"]).is_some() => {
            Some((&["baf2:crystal_vat"], "baf2:voltite_dust", 12, false))
        }
        "minecraft:diamond" if world.nearest_block(&["baf2:crystal_vat"]).is_some() => {
            Some((&["baf2:crystal_vat"], "minecraft:coal", 24, false))
        }
        _ => None,
    }
}

/// Pure recursive item-acquisition resolver:
/// `Inventory -> Island Storage (Silo/Dense Silo/Chest/Machine Output) -> Craft Bench ->
///  Processor Machine (+ Fuel/Power) -> Tool Tier Prerequisite -> Raw Gathering (Tree/Deposit/Wilds)`.
/// Guarantees cycle-safety (`visited` + `depth <= 12`) and zero regressions for advanced players!
fn resolve_acquire_item_recursive(
    world: &IslandGuideWorld,
    inv: &BTreeMap<String, u32>,
    item_id: &str,
    need: u32,
    depth: u8,
    visited: &mut HashSet<String>,
) -> Option<GuideStep> {
    if need == 0 || depth > 12 {
        return None;
    }
    let have = inv.get(item_id).copied().unwrap_or(0);
    if have >= need {
        return None;
    }
    let deficit = need - have;

    // 1. SMART STORAGE PRIORITY (Silo / Dense Silo / Chest / Barrel / Machine Output / Collider / Reactor)
    // Checked BEFORE any crafting or raw gathering so advanced players NEVER get told to chop trees
    // or mine raw stone if they already stocked the item in a Silo or Chest!
    if let Some(stock) = world.find_stored_item(item_id, deficit) {
        return Some(GuideStep::at(
            block_center(stock.pos),
            QuestStep::new(StepVerb::Take, item_id)
                .times(deficit.min(stock.count))
                .at(&stock.source_id),
        ));
    }
    // A drill already digs it, a Tree Cutter already cuts it: nobody goes back to the pickaxe.
    if let Some(maker) = world.maker_of(item_id) {
        let step = QuestStep::new(StepVerb::Collect, item_id).times(deficit);
        return Some(match &maker.belt {
            Some((belt, belt_id)) => {
                GuideStep::at(block_center(*belt), step.at(belt_id).hint("right_click_belt"))
            }
            None => GuideStep::at(block_center(maker.pos), step.at(world.block_id_at(maker.pos))),
        });
    }

    if !visited.insert(item_id.to_owned()) {
        return None;
    }

    let result = resolve_acquire_item_inner(world, inv, item_id, deficit, depth, visited);
    visited.remove(item_id);
    let is_made = BENCH_RECIPES.iter().any(|r| r.output_item == item_id)
        || processor_source_for_item(item_id, world).is_some();
    if is_made { result.map(|step| step.toward(item_id)) } else { result }
}

fn resolve_acquire_item_inner(
    world: &IslandGuideWorld,
    inv: &BTreeMap<String, u32>,
    item_id: &str,
    deficit: u32,
    depth: u8,
    visited: &mut HashSet<String>,
) -> Option<GuideStep> {
    // 2. SPECIAL MULTIBLOCK OUTPUTS (`nova_matter` from Collider, `spent_pellet` from Reactor)
    if item_id == "baf2:nova_matter" {
        if let Some((cpos, _)) = world.nearest_block(&["baf2:collider"]) {
            if inv.get("baf2:star_alloy").copied().unwrap_or(0) < 16
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "baf2:star_alloy", 16, depth + 1, visited) {
                    return Some(sub);
                }
            if inv.get("baf2:glow_dust").copied().unwrap_or(0) < 4
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "baf2:glow_dust", 4, depth + 1, visited) {
                    return Some(sub);
                }
            return Some(GuideStep::at(
                block_center(cpos),
                QuestStep::new(StepVerb::Load, "baf2:star_alloy")
                    .with("baf2:glow_dust")
                    .at("baf2:collider"),
            ));
        }
        return resolve_acquire_item_recursive(world, inv, "baf2:collider", 1, depth + 1, visited);
    }
    if item_id == "baf2:spent_pellet" {
        if let Some((rpos, _)) = world.nearest_block(&["baf2:reactor_frame", "baf2:reactor_port", "baf2:reactor_blueprint"]) {
            return Some(GuideStep::at(
                block_center(rpos),
                QuestStep::new(StepVerb::Collect, "baf2:spent_pellet").at("baf2:reactor_port"),
            ));
        }
        return resolve_acquire_item_recursive(world, inv, "baf2:reactor_blueprint", 1, depth + 1, visited);
    }

    // 3. CRAFTING BENCH RECIPES (`BENCH_RECIPES` — Hand Table, Machine/Parts/Tool/Atomic Bench)
    if let Some(rec) = BENCH_RECIPES.iter().find(|r| r.output_item == item_id) {
        let batches = deficit.div_ceil(rec.output_count.max(1));
        // 3a. Recurse into every missing ingredient with exact batch-scaled quantity!
        for &(ing_id, ing_per) in rec.ingredients {
            let total_ing = ing_per.saturating_mul(batches);
            let have_ing = inv.get(ing_id).copied().unwrap_or(0);
            if have_ing < total_ing
                && let Some(sub) = resolve_acquire_item_recursive(
                    world,
                    inv,
                    ing_id,
                    total_ing,
                    depth + 1,
                    visited,
                )
            {
                return Some(sub);
            }
        }
        // 3b. All ingredients are in inventory! Ensure the required bench is placed (except hand-craftable items)
        if rec.bench == "minecraft:crafting_table" {
            // By hand ([K]) or at a table: the guide points at the table when there is one.
            let table = world.nearest_block(&["minecraft:crafting_table"]);
            let target = table.as_ref().map(|(p, _)| block_center(*p));
            let mut step = QuestStep::new(StepVerb::Craft, item_id).times(deficit).hint("by_hand");
            if table.is_some() {
                step = step.at("minecraft:crafting_table");
            }
            return Some(GuideStep::new(target, step));
        }
        if let Some((bpos, _)) = world.nearest_block(&[rec.bench]) {
            return Some(GuideStep::at(
                block_center(bpos),
                QuestStep::new(StepVerb::Craft, item_id).times(deficit).at(rec.bench),
            ));
        }
        // Bench not placed yet: if player holds it -> place it, else recurse to craft the bench!
        if inv.get(rec.bench).copied().unwrap_or(0) > 0 {
            return Some(GuideStep::place(rec.bench));
        }
        return resolve_acquire_item_recursive(world, inv, rec.bench, 1, depth + 1, visited);
    }

    // 4. MACHINE PROCESSING RECIPES (Smelter, Crusher, Wire Mill, Press, Alloy Kiln, Centrifuge, etc.)
    if let Some((machines, in_item, in_per, needs_fuel)) = processor_source_for_item(item_id, world) {
        // 4a. If a machine is already cooking this item right now -> point to it!
        if let Some(&mpos) = world.processing_output.get(item_id) {
            return Some(GuideStep::at(
                block_center(mpos),
                QuestStep::new(StepVerb::Collect, item_id).at(world.block_id_at(mpos)),
            ));
        }
        // 4b. Ensure at least one compatible processor is placed on the island
        let primary_machine = machines[0];
        let Some((mpos, mbid)) = world.nearest_block(machines) else {
            if inv.get(primary_machine).copied().unwrap_or(0) > 0 {
                return Some(GuideStep::place(primary_machine));
            }
            return resolve_acquire_item_recursive(world, inv, primary_machine, 1, depth + 1, visited);
        };
        // 4c. Ensure we have the input ingredient in inventory
        let total_in = in_per.saturating_mul(deficit);
        if inv.get(in_item).copied().unwrap_or(0) < total_in
            && let Some(sub) = resolve_acquire_item_recursive(world, inv, in_item, total_in, depth + 1, visited)
        {
            return Some(sub);
        }
        // 4d. Ensure burner fuel OR island power exists before loading!
        if needs_fuel && !world.fueled_or_elec.contains(&mpos) {
            if inv.get("minecraft:coal").copied().unwrap_or(0) == 0
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:coal", 2, depth + 1, visited)
            {
                return Some(sub);
            }
            return Some(GuideStep::at(
                block_center(mpos),
                QuestStep::new(StepVerb::Load, in_item).with("minecraft:coal").at(&mbid),
            ));
        }
        if !needs_fuel && world.island_power < 10.0 {
            if let Some((gpos, gbid)) = world.nearest_block(&["baf2:generator", "baf2:volt_engine", "baf2:solar_panel"]) {
                return Some(GuideStep::at(block_center(gpos), QuestStep::new(StepVerb::Power, "").at(&gbid)));
            }
            return resolve_acquire_item_recursive(world, inv, "baf2:generator", 1, depth + 1, visited);
        }
        return Some(GuideStep::at(block_center(mpos), QuestStep::new(StepVerb::Load, in_item).at(&mbid)));
    }

    // 5. RAW GATHERING SOURCES (Trees, Infinite Island Deposits + Pickaxe Tier Gating, Wilds Drop Pad)
    match item_id {
        "minecraft:oak_log" | "minecraft:birch_log" | "minecraft:spruce_log" => {
            let chop = QuestStep::new(StepVerb::Chop, item_id).times(deficit);
            let sapling = item_id.replace("_log", "_sapling");
            Some(match world.tree_to_cut(Some(item_id)) {
                Some(log) => GuideStep::at(block_center(log), chop),
                None if world.tree_growing => GuideStep::new(None, chop.hint("growing_back")),
                None if inv.get(&sapling).copied().unwrap_or(0) > 0 => {
                    GuideStep::new(None, QuestStep::new(StepVerb::Place, &sapling).hint("on_dirt"))
                }
                None => GuideStep::new(None, chop),
            })
        }
        "minecraft:cobblestone" => {
            if best_pickaxe_tier(inv) < 1
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:wooden_pickaxe", 1, depth + 1, visited) {
                    return Some(sub);
                }
            let target = world.nearest_block(&["baf2:stone_deposit"]).map(|(p, _)| block_center(p));
            Some(GuideStep::new(
                target,
                QuestStep::new(StepVerb::Mine, item_id).times(deficit).at("baf2:stone_deposit"),
            ))
        }
        "minecraft:coal" => {
            if best_pickaxe_tier(inv) < 1
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:wooden_pickaxe", 1, depth + 1, visited) {
                    return Some(sub);
                }
            let target = world.nearest_block(&["baf2:coal_deposit"]).map(|(p, _)| block_center(p));
            Some(GuideStep::new(
                target,
                QuestStep::new(StepVerb::Mine, item_id).times(deficit).at("baf2:coal_deposit"),
            ))
        }
        "minecraft:raw_iron" => {
            if best_pickaxe_tier(inv) < 2
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:stone_pickaxe", 1, depth + 1, visited) {
                    return Some(sub);
                }
            let target = world.nearest_block(&["baf2:iron_deposit"]).map(|(p, _)| block_center(p));
            Some(GuideStep::new(
                target,
                QuestStep::new(StepVerb::Mine, item_id).times(deficit).at("baf2:iron_deposit"),
            ))
        }
        "minecraft:raw_copper" => {
            if best_pickaxe_tier(inv) < 2
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:stone_pickaxe", 1, depth + 1, visited) {
                    return Some(sub);
                }
            if let Some((p, _)) = world.nearest_block(&["baf2:copper_deposit"]) {
                Some(GuideStep::at(
                    block_center(p),
                    QuestStep::new(StepVerb::Mine, item_id).times(deficit).at("baf2:copper_deposit"),
                ))
            } else {
                let target = world.nearest_block(&["baf2:drop_pad"]).map(|(p, _)| block_center(p));
                Some(GuideStep::new(
                    target,
                    QuestStep::new(StepVerb::Deploy, item_id).at("baf2:drop_pad").hint("copper_wilds"),
                ))
            }
        }
        "minecraft:raw_gold" => {
            if best_pickaxe_tier(inv) < 3
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:iron_pickaxe", 1, depth + 1, visited) {
                    return Some(sub);
                }
            if let Some((p, _)) = world.nearest_block(&["baf2:gold_deposit"]) {
                Some(GuideStep::at(
                    block_center(p),
                    QuestStep::new(StepVerb::Mine, item_id).times(deficit).at("baf2:gold_deposit"),
                ))
            } else {
                if let Some(tool) = wild_tool_to_make(inv, item_id)
                    && let Some(sub) = resolve_acquire_item_recursive(world, inv, tool, 1, depth + 1, visited)
                {
                    return Some(sub);
                }
                let target = world.nearest_block(&["baf2:drop_pad"]).map(|(p, _)| block_center(p));
                Some(GuideStep::new(
                    target,
                    QuestStep::new(StepVerb::Deploy, item_id).at("baf2:drop_pad").hint("gold_wilds"),
                ))
            }
        }
        "baf2:raw_voltite" => {
            if best_pickaxe_tier(inv) < 3
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:iron_pickaxe", 1, depth + 1, visited) {
                    return Some(sub);
                }
            if let Some((p, _)) = world.nearest_block(&["baf2:voltite_deposit"]) {
                Some(GuideStep::at(
                    block_center(p),
                    QuestStep::new(StepVerb::Mine, item_id).times(deficit).at("baf2:voltite_deposit"),
                ))
            } else {
                if let Some(tool) = wild_tool_to_make(inv, item_id)
                    && let Some(sub) = resolve_acquire_item_recursive(world, inv, tool, 1, depth + 1, visited)
                {
                    return Some(sub);
                }
                let target = world.nearest_block(&["baf2:drop_pad"]).map(|(p, _)| block_center(p));
                Some(GuideStep::new(
                    target,
                    QuestStep::new(StepVerb::Deploy, item_id).at("baf2:drop_pad").hint("deep_wilds"),
                ))
            }
        }
        "baf2:raw_uranium" => {
            if best_pickaxe_tier(inv) < 3
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, "minecraft:iron_pickaxe", 1, depth + 1, visited) {
                    return Some(sub);
                }
            if let Some((p, _)) = world.nearest_block(&["baf2:uranium_deposit"]) {
                Some(GuideStep::at(
                    block_center(p),
                    QuestStep::new(StepVerb::Mine, item_id).times(deficit).at("baf2:uranium_deposit"),
                ))
            } else {
                if let Some(tool) = wild_tool_to_make(inv, item_id)
                    && let Some(sub) = resolve_acquire_item_recursive(world, inv, tool, 1, depth + 1, visited)
                {
                    return Some(sub);
                }
                let target = world.nearest_block(&["baf2:drop_pad"]).map(|(p, _)| block_center(p));
                Some(GuideStep::new(
                    target,
                    QuestStep::new(StepVerb::Deploy, item_id).at("baf2:drop_pad").hint("isotope_comet"),
                ))
            }
        }
        "baf2:machine_parts" | "baf2:moonstone" | "minecraft:diamond" | "baf2:comet_shard"
        | "baf2:comet_core" | "baf2:dusk_moss" | "baf2:isotope_shard" => {
            if let Some(tool) = wild_tool_to_make(inv, item_id)
                && let Some(sub) = resolve_acquire_item_recursive(world, inv, tool, 1, depth + 1, visited)
            {
                return Some(sub);
            }
            let target = world.nearest_block(&["baf2:drop_pad"]).map(|(p, _)| block_center(p));
            Some(GuideStep::new(target, QuestStep::new(StepVerb::Deploy, item_id).at("baf2:drop_pad")))
        }
        "minecraft:wheat_seeds" => {
            let target = world.nearest_block(&["baf2:drop_pad"]).map(|(p, _)| block_center(p));
            Some(GuideStep::new(
                target,
                QuestStep::new(StepVerb::Deploy, item_id).at("baf2:drop_pad").hint("ruin_fields"),
            ))
        }
        "minecraft:wheat" => {
            // Wheat is farmed once its seeds are home; until then it only grows wild in the Wilds.
            if let Some((p, _)) = world.nearest_block(&["baf2:crop_harvester", "baf2:synthesizer"]) {
                Some(GuideStep::at(block_center(p), QuestStep::new(StepVerb::Harvest, item_id).times(deficit)))
            } else {
                let target = world.nearest_block(&["baf2:drop_pad"]).map(|(p, _)| block_center(p));
                Some(GuideStep::new(
                    target,
                    QuestStep::new(StepVerb::Deploy, item_id).at("baf2:drop_pad").hint("ruin_fields"),
                ))
            }
        }
        _ => None,
    }
}

/// The deposits a drill is worth setting on when the quest names none.
const ANY_DRILLED_DEPOSIT: &[&str] = &["baf2:iron_deposit", "baf2:gold_deposit", "baf2:voltite_deposit"];

/// The step that sets `drill` on one of `deposits`: the nearest whose kind has no drill yet.
fn place_drill(world: &IslandGuideWorld, drill: &str, deposits: &[&str]) -> GuideStep {
    // A quest counts deposits, not drills.
    let drilled = world.drilled_deposit_kinds();
    let undrilled: Vec<&str> = deposits.iter().copied().filter(|dep| !drilled.contains(dep)).collect();
    let found = world.nearest_uncovered_deposit(if undrilled.is_empty() { deposits } else { &undrilled });
    let step = match &found {
        Some((_, dep)) => QuestStep::new(StepVerb::Place, drill).at(dep),
        None => QuestStep::new(StepVerb::Place, drill).hint("on_deposit"),
    };
    let target = found.map(|(p, _)| block_center([p[0], p[1] + 1, p[2]]));
    GuideStep::new(target, step)
}

/// The step that sets down `block`, which the player carries.
fn set_down(world: &IslandGuideWorld, block: &str) -> GuideStep {
    if block.ends_with("_drill") {
        place_drill(world, block, ANY_DRILLED_DEPOSIT)
    } else {
        GuideStep::place(block)
    }
}

/// The step of a goal that is neither to carry an item nor to have a block standing: what it
/// lacks first, then what to do. `wanted` is all the goal asks for, `left` what is still to do.
/// `None` for the other goals, and for a goal the guide can only word as the quest does.
fn goal_step(
    world: &IslandGuideWorld,
    inv: &BTreeMap<String, u32>,
    goal: &QuestGoal,
    wanted: u32,
    left: u32,
) -> Option<GuideStep> {
    let has = |item: &str| inv.get(item).copied().unwrap_or(0) > 0;
    let get = |item: &str, count: u32| {
        resolve_acquire_item_recursive(world, inv, item, count, 0, &mut HashSet::new())
    };
    // Get `block` onto the island: out of the bag, else out of whatever makes it.
    let build = |block: &str| if has(block) { Some(set_down(world, block)) } else { get(block, 1) };
    // Use `item` from the hand, once the player carries it.
    let use_it = |item: &str, hint: &'static str| {
        if has(item) {
            Some(GuideStep::new(None, QuestStep::new(StepVerb::UseOn, item).hint(hint)))
        } else {
            get(item, 1)
        }
    };
    // Open the machine `block`, once one stands.
    let open = |block: &str, hint: &'static str| match world.nearest_block(&[block]) {
        Some((pos, _)) => {
            Some(GuideStep::at(block_center(pos), QuestStep::new(StepVerb::Open, "").at(block).hint(hint)))
        }
        None => build(block),
    };
    let standing = |blocks: &[&str]| world.blocks.iter().filter(|(_, id)| blocks.contains(&id.as_str())).count() as u32;
    let drop_pad = || world.nearest_block(&["baf2:drop_pad"]).map(|(pos, _)| block_center(pos));

    match goal {
        QuestGoal::Have(_)
        | QuestGoal::Built(_)
        | QuestGoal::DrillsOn(_)
        | QuestGoal::CoreTier(_)
        | QuestGoal::CoreFed
        | QuestGoal::CoreCharge(_)
        | QuestGoal::CoreChargeHalf(_)
        | QuestGoal::Coupled(_)
        | QuestGoal::ReactorBuilt
        | QuestGoal::ForgeDeliveries
        | QuestGoal::All(_) => None,
        QuestGoal::Burning(machines) => {
            let machine = *machines.first()?;
            let fuel = if machine == "baf2:volt_engine" { "baf2:voltite_cell" } else { "minecraft:coal" };
            let cold = world
                .blocks
                .iter()
                .filter(|(pos, id)| machines.contains(&id.as_str()) && !world.fueled_or_elec.contains(pos))
                .min_by(|(a, _), (b, _)| world.dist_sq_to_player(*a).total_cmp(&world.dist_sq_to_player(*b)));
            match cold {
                Some((pos, id)) => get(fuel, 1)
                    .or_else(|| Some(GuideStep::at(block_center(*pos), QuestStep::new(StepVerb::Load, fuel).at(id)))),
                None if standing(machines) < wanted => build(machine),
                None => open(machine, ""),
            }
        }
        QuestGoal::AssemblerMakes(_) => {
            if standing(&["baf2:assembler"]) < wanted {
                build("baf2:assembler")
            } else {
                open("baf2:assembler", "pick_product")
            }
        }
        QuestGoal::Stored(items) => {
            let item = *items.first()?;
            let is_silo = |id: &str| matches!(id, "baf2:storage_silo" | "baf2:dense_silo");
            // A Silo keeps one kind of item: one that holds another is no use.
            let taken: HashSet<[i32; 3]> = world
                .storage
                .iter()
                .filter(|stock| is_silo(&stock.source_id) && stock.item_id != item)
                .map(|stock| stock.pos)
                .collect();
            let silo = world
                .blocks
                .iter()
                .filter(|(pos, id)| is_silo(id) && !taken.contains(pos))
                .min_by(|(a, _), (b, _)| world.dist_sq_to_player(*a).total_cmp(&world.dist_sq_to_player(*b)));
            let Some((pos, id)) = silo else {
                return build("baf2:storage_silo");
            };
            if has(item) {
                let step = QuestStep::new(StepVerb::Load, item).times(left).at(id);
                return Some(GuideStep::at(block_center(*pos), step));
            }
            // What the Silo already holds counts: it is not to be taken out again.
            let mut elsewhere = world.clone();
            elsewhere.storage.retain(|stock| !(is_silo(&stock.source_id) && stock.item_id == item));
            resolve_acquire_item_recursive(&elsewhere, inv, item, left, 0, &mut HashSet::new())
        }
        QuestGoal::MobFarmStocked => {
            let Some((farm, _)) = world.nearest_block(&["baf2:mob_farm"]) else {
                return build("baf2:mob_farm");
            };
            let caged = inv.iter().find(|(id, count)| **count > 0 && crate::recipes::mob_name_for_cage_item(id).is_some());
            match caged {
                Some((cage, _)) => {
                    Some(GuideStep::at(block_center(farm), QuestStep::new(StepVerb::Load, cage).at("baf2:mob_farm")))
                }
                None => use_it("baf2:mob_cage", "on_a_creature"),
            }
        }
        QuestGoal::Did(event) => match event {
            QuestEvent::BurnerFedByBelt => {
                if !has("baf2:conveyor_belt") {
                    return get("baf2:conveyor_belt", 1);
                }
                // The line starts at the drill that digs Coal.
                let coal_drill = world.blocks.iter().find(|(pos, id)| {
                    id.ends_with("_drill") && world.block_id_at([pos[0], pos[1] - 1, pos[2]]) == "baf2:coal_deposit"
                });
                Some(GuideStep::new(
                    coal_drill.map(|(pos, _)| block_center(*pos)),
                    QuestStep::new(StepVerb::Place, "baf2:conveyor_belt").hint("coal_to_drill"),
                ))
            }
            QuestEvent::DepositSeedPlanted | QuestEvent::VoltiteSeedPlanted => {
                let wanted_seed = |id: &str| match event {
                    QuestEvent::VoltiteSeedPlanted => id == "baf2:deposit_seed_voltite",
                    _ => id.starts_with("baf2:deposit_seed_"),
                };
                let (seed, _) = inv.iter().find(|(id, count)| **count > 0 && wanted_seed(id))?;
                Some(GuideStep::new(None, QuestStep::new(StepVerb::Place, seed).hint("apart")))
            }
            QuestEvent::WheatHarvested => {
                let Some((harvester, _)) = world.nearest_block(&["baf2:crop_harvester"]) else {
                    return build("baf2:crop_harvester");
                };
                let at_harvester = |step: QuestStep| {
                    Some(GuideStep::at(block_center(harvester), step.at("baf2:crop_harvester").hint("field_behind")))
                };
                if has("minecraft:wheat_seeds") {
                    at_harvester(QuestStep::new(StepVerb::Place, "minecraft:wheat_seeds"))
                } else if world.nearest_block(&["minecraft:wheat"]).is_some() {
                    at_harvester(QuestStep::new(StepVerb::Harvest, "minecraft:wheat"))
                } else {
                    get("minecraft:wheat_seeds", 1)
                }
            }
            QuestEvent::ArcCasterHit => use_it("baf2:arc_caster", "on_a_creature"),
            QuestEvent::OldWorksOpened => Some(GuideStep::new(
                drop_pad(),
                QuestStep::new(StepVerb::Deploy, "").at("baf2:drop_pad").hint("old_works"),
            )),
            QuestEvent::HomingReturn => use_it("baf2:homing_beacon", "in_the_wilds"),
            QuestEvent::PlantSynthesized => open("baf2:synthesizer", "pick_plant"),
            QuestEvent::SpentPelletBelted => {
                let belts = ["baf2:conveyor_belt", "baf2:fast_belt", "baf2:express_belt"];
                let (port, _) = world.nearest_block(&["baf2:reactor_port"])?;
                let Some(belt) = belts.into_iter().find(|belt| has(belt)) else {
                    return get("baf2:conveyor_belt", 1);
                };
                Some(GuideStep::at(
                    block_center(port),
                    QuestStep::new(StepVerb::Place, belt).at("baf2:reactor_port").hint("output_port"),
                ))
            }
            QuestEvent::JetpackSecond => {
                let worn = ["baf2:nova_jetpack", "baf2:jetpack"].into_iter().find(|pack| has(pack));
                use_it(worn.unwrap_or("baf2:jetpack"), "keep_flying")
            }
            QuestEvent::OverdriveSecond => {
                let (reactor, _) = world.nearest_block(&["baf2:reactor_blueprint", "baf2:reactor_frame", "baf2:reactor_port"])?;
                Some(GuideStep::at(
                    block_center(reactor),
                    QuestStep::new(StepVerb::Open, "").at("baf2:reactor_blueprint").hint("overdrive"),
                ))
            }
            QuestEvent::ReactorOnCryo => open("baf2:coolant_mixer", "cool_reactor"),
            QuestEvent::CometCalled => use_it("baf2:comet_beacon", ""),
            QuestEvent::TerminalTake => open("baf2:wireless_terminal", "take_something"),
            QuestEvent::PocketTerminalTake => use_it("baf2:pocket_terminal", "take_something"),
            // Guided by the quest's own arm in `resolve_quest_waypoint_recursive`.
            QuestEvent::TreeCutterCut
            | QuestEvent::ReactorPower12k
            | QuestEvent::CometHeartBroken
            | QuestEvent::MatterOrderFilled => None,
        },
    }
}

/// Top-level recursive quest resolver covering EVERY ONE of all 63 `MAIN_QUESTS` + Core Upgrades
/// + Endless Forge with zero blind spots!
fn resolve_quest_waypoint_recursive(
    world: &IslandGuideWorld,
    inv: &BTreeMap<String, u32>,
    core_delivered: &BTreeMap<String, u32>,
    quest_counts: &BTreeMap<String, u32>,
    q: &QuestDef,
) -> GuideStep {
    let mut visited = HashSet::new();
    let core_pos = world
        .nearest_block(&["baf2:homestead_core"])
        .map(|(p, _)| block_center(p))
        .unwrap_or_else(|| block_center([world.origin[0], world.origin[1] + 1, world.origin[2]]));

    // A. CORE FEED / TIER UPGRADE QUESTS -> solve first unmet requirement recursively, then deliver to Core!
    if matches!(
        q.id,
        "t1_feed_core"
            | "t1_core_t2"
            | "t2_core_t3"
            | "t3_core_t4"
            | "t4_core_t5"
            | "t5_reach_s1"
            | "s1_reach_s2"
            | "s2_reach_s3"
            | "s3_reach_s4"
            | "s4_reach_s5"
            | "s5_reach_a1"
            | "a1_reach_a2"
            | "a2_reach_a3"
            | "a3_reach_a4"
            | "a4_reach_a5"
    ) {
        if let Some(ns) = next_tier_spec(world.tier) {
            for &(req_id, req_need) in ns.requirements {
                let deliv = core_delivered.get(req_id).copied().unwrap_or(0);
                if deliv < req_need {
                    let rem = req_need - deliv;
                    if inv.get(req_id).copied().unwrap_or(0) > 0 {
                        return GuideStep::at(
                            core_pos,
                            QuestStep::new(StepVerb::Deliver, req_id).times(rem).at("baf2:homestead_core"),
                        );
                    }
                    if let Some(wp) = resolve_acquire_item_recursive(world, inv, req_id, rem, 0, &mut visited) {
                        return wp;
                    }
                }
            }
            if ns.charge_seconds > 0 {
                return GuideStep::at(core_pos, QuestStep::new(StepVerb::Charge, "").at("baf2:homestead_core"));
            }
        }
        return GuideStep::at(core_pos, QuestStep::new(StepVerb::Open, "").at("baf2:homestead_core"));
    }

    // B. SPECIFIC INTERACTIVE MACHINE / PLACEMENT QUESTS
    // A quest made of steps is guided through the first one not done.
    let (goal, wanted_count, cur) = match crate::quests::next_step(q, quest_counts) {
        Some((step, done)) => (Some(&step.0), step.1, done),
        None => (q.goals.first(), q.target, quest_counts.get(q.id).copied().unwrap_or(0)),
    };
    let rem = wanted_count.saturating_sub(cur).max(1);
    match q.id {
        "t1_drills" | "t2_copper_line" | "t4_voltite" | "s2_second_gold" => {
            let drill_id = q.highlight_item.unwrap_or("baf2:burner_drill");
            if inv.get(drill_id).copied().unwrap_or(0) > 0 {
                // A quest that counts drilled deposits names them itself.
                let deposits = match goal {
                    Some(QuestGoal::DrillsOn(deposits)) => deposits,
                    _ => ANY_DRILLED_DEPOSIT,
                };
                return place_drill(world, drill_id, deposits);
            }
            if let Some(wp) = resolve_acquire_item_recursive(world, inv, drill_id, 1, 0, &mut visited) {
                return wp;
            }
        }
        "sq_wood_on_tap" => {
            if let Some((cutter, _)) = world.nearest_block(&["baf2:tree_cutter"]) {
                return GuideStep::at(
                    block_center(cutter),
                    QuestStep::new(StepVerb::Load, "minecraft:coal").at("baf2:tree_cutter").hint("cuts_behind"),
                );
            }
            if inv.get("baf2:tree_cutter").copied().unwrap_or(0) > 0 {
                return GuideStep::new(
                    world.tree_to_cut(None).map(block_center),
                    QuestStep::new(StepVerb::Place, "baf2:tree_cutter").hint("back_to_tree"),
                );
            }
        }
        "t3_power_upgrades" => {
            if inv.get("baf2:power_coupler").copied().unwrap_or(0) > 0 {
                let machine = world.nearest_block(&["baf2:smelter", "baf2:crusher", "baf2:alloy_kiln"]);
                let target = machine.as_ref().map_or(core_pos, |(p, _)| block_center(*p));
                let machine_id = machine.map_or_else(|| "baf2:smelter".to_owned(), |(_, id)| id);
                return GuideStep::at(
                    target,
                    QuestStep::new(StepVerb::UseOn, "baf2:power_coupler").at(&machine_id),
                );
            }
            if let Some(wp) = resolve_acquire_item_recursive(world, inv, "baf2:power_coupler", 1, 0, &mut visited) {
                return wp;
            }
        }
        "t1_copper_wilds" | "t2_ruins" | "t4_moonstone" | "t5_comet" | "s5_isotope_comet" => {
            if let Some(hi) = q.highlight_item
                && hi == "baf2:ore_lens"
                && inv.get(hi).copied().unwrap_or(0) == 0
                && let Some(wp) = resolve_acquire_item_recursive(world, inv, hi, 1, 0, &mut visited)
            {
                return wp;
            }
            if let Some(hi) = q.highlight_item
                && let Some(stock) = world.find_stored_item(hi, 1)
            {
                return GuideStep::at(
                    block_center(stock.pos),
                    QuestStep::new(StepVerb::Take, hi).times(stock.count.min(1)).at(&stock.source_id),
                );
            }
            if let Some((dp, _)) = world.nearest_block(&["baf2:drop_pad"]) {
                return GuideStep::at(
                    block_center(dp),
                    QuestStep::new(StepVerb::Deploy, q.chip_item().unwrap_or("")).at("baf2:drop_pad"),
                );
            }
        }
        "a2_build_reactor" | "a2_reactor_online" | "a3_bigger_reactor" => {
            if let Some((rpos, _)) = world.nearest_block(&["baf2:reactor_blueprint", "baf2:reactor_frame", "baf2:reactor_port"]) {
                if q.id == "a2_reactor_online"
                    && inv.get("baf2:uranium_pellet").copied().unwrap_or(0) == 0
                    && let Some(wp) = resolve_acquire_item_recursive(world, inv, "baf2:uranium_pellet", 4, 0, &mut visited)
                {
                    return wp;
                }
                return GuideStep::at(
                    block_center(rpos),
                    QuestStep::new(StepVerb::Open, "").at("baf2:reactor_blueprint").hint(match q.id {
                        "a2_build_reactor" => "fill_shell",
                        "a2_reactor_online" => "start_reactor",
                        _ => "resize_reactor",
                    }),
                );
            }
            if let Some(wp) = resolve_acquire_item_recursive(world, inv, "baf2:reactor_blueprint", 1, 0, &mut visited) {
                return wp;
            }
        }
        "a4_collider" | "a4_more_lasers" => {
            if world.nearest_block(&["baf2:collider"]).is_none() {
                if inv.get("baf2:collider").copied().unwrap_or(0) > 0 {
                    return GuideStep::place("baf2:collider");
                }
                if let Some(wp) = resolve_acquire_item_recursive(world, inv, "baf2:collider", 1, 0, &mut visited) {
                    return wp;
                }
            }
            if let Some((cpos, _)) = world.nearest_block(&["baf2:collider"]) {
                if inv.get("baf2:laser").copied().unwrap_or(0) > 0 {
                    return GuideStep::new(
                        world.free_laser_spot(cpos).map(block_center),
                        QuestStep::new(StepVerb::Place, "baf2:laser").hint("facing_collider"),
                    );
                }
                let has_laser = world.nearest_block(&["baf2:laser"]).is_some();
                if (q.id == "a4_more_lasers" || !has_laser)
                    && let Some(wp) = resolve_acquire_item_recursive(world, inv, "baf2:laser", 1, 0, &mut visited)
                {
                    return wp;
                }
                return GuideStep::at(
                    block_center(cpos),
                    QuestStep::new(StepVerb::Load, "baf2:star_alloy")
                        .with("baf2:glow_dust")
                        .at("baf2:collider"),
                );
            }
        }
        "s5_star_forge" | "a5_first_matter" => {
            if let Some((fp, _)) = world.nearest_block(&["baf2:forge_hopper", "baf2:star_forge"]) {
                return GuideStep::at(
                    block_center(fp),
                    QuestStep::new(StepVerb::Deliver, "").at("baf2:forge_hopper").hint("forge_order"),
                );
            }
        }
        _ => {}
    }
    if let Some(step) = goal.and_then(|goal| goal_step(world, inv, goal, wanted_count, rem)) {
        return step;
    }

    // C. GENERIC STEP, READ FROM WHAT THE QUEST COUNTS: a quest that counts blocks is guided to
    // set them down, a quest that counts items to get them.
    let step: Option<(&str, bool)> = match goal {
        Some(QuestGoal::Built(blocks)) => blocks
            .iter()
            .copied()
            .find(|block| inv.get(*block).copied().unwrap_or(0) > 0)
            .or_else(|| blocks.first().copied())
            .map(|block| (block, true)),
        Some(QuestGoal::Have(items)) => items.first().map(|item| (*item, false)),
        _ => q.highlight_item.map(|item| (item, false)),
    };
    if let Some((wanted, placeable)) = step {
        if placeable && inv.get(wanted).copied().unwrap_or(0) > 0 {
            return set_down(world, wanted);
        }
        if let Some(wp) = resolve_acquire_item_recursive(world, inv, wanted, rem, 0, &mut visited) {
            return wp;
        }
        if let Some((mpos, _)) = world.nearest_block(&[wanted]) {
            return GuideStep::at(block_center(mpos), QuestStep::new(StepVerb::Open, "").at(wanted));
        }
    }

    GuideStep {
        target: Some(core_pos),
        label: format!("Quest: {}", q.title),
        step: QuestStep::default(),
        makes: Vec::new(),
    }
}

/// The count a quest card shows: the item the quest's goal counts and how far the evaluator
/// has brought it (`quests::advance`), so the number on screen is the one that completes it.
fn quest_chips(q: &QuestDef, quest_counts: &BTreeMap<String, u32>) -> Vec<QuestChip> {
    q.chip_item()
        .map(|item| QuestChip {
            item_id: item.to_owned(),
            have: quest_counts.get(q.id).copied().unwrap_or(0).min(q.target),
            need: q.target,
        })
        .into_iter()
        .collect()
}

/// Builds the Top-Right Quest Tracker HUD cards (`hud-quest-tracker-and-sidequest.png`),
/// yellow `[!]` highlight items list, and the exhaustive recursive 3D Quest Waypoint!
pub fn build_quest_hud_and_waypoint(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    slot: SlotCoord,
    tier: u32,
    is_sandbox: bool,
    inv_counts: &BTreeMap<String, u32>,
    player_pos: [f64; 3],
    level_is_islands: bool,
) -> (
    Option<ActiveQuestCard>,
    Option<ActiveQuestCard>,
    Vec<String>,
    Option<QuestWaypoint3D>,
    u32,
    bool,
    String,
    Vec<QuestChip>,
) {
    let prog = rt.slot_progress(slot);
    let forge_order = crate::forge::current_order(&prog);
    let forge_chips = crate::forge::chips(&prog, inv_counts);
    let forge_reward_hint = forge_order.reward_hint();
    let (order_num, is_matter) = (forge_order.number, forge_order.matter);

    // 1. Build Island Guide World & resolve recursive 3D Waypoint
    // Away from home, the guide still speaks of the island: it reads the island's own world, not
    // the one the player stands in, and draws nothing there.
    let at_home = level_is_islands && slot.contains_xz(player_pos.map(|v| v.floor() as i32));
    let (level, player_pos) = if at_home {
        (level, player_pos)
    } else {
        (host.level(DIM_ISLANDS).unwrap_or(level), slot.spawn_pos())
    };
    let guide_world = build_island_guide_world(host, level, rt, slot, tier, player_pos);
    let next_main = crate::quests::current_main(&prog.quest_completed);

    let guide = if is_sandbox {
        // On ALL Sandbox, check Endless Forge first missing chip via storage-aware solver, else Forge Hopper / Tool Bench
        let mut forge_wp = None;
        let mut visited = HashSet::new();
        for chip in &forge_chips {
            if chip.have < chip.need {
                if let Some(stock) = guide_world.find_stored_item(&chip.item_id, chip.need - chip.have) {
                    forge_wp = Some(GuideStep::at(
                        block_center(stock.pos),
                        QuestStep::new(StepVerb::Take, &chip.item_id)
                            .times((chip.need - chip.have).min(stock.count))
                            .at(&stock.source_id),
                    ));
                    break;
                }
                if let Some(wp) = resolve_acquire_item_recursive(
                    &guide_world,
                    inv_counts,
                    &chip.item_id,
                    chip.need - chip.have,
                    0,
                    &mut visited,
                ) {
                    forge_wp = Some(wp);
                    break;
                }
            }
        }
        forge_wp
            .or_else(|| {
                guide_world
                    .nearest_block(&["baf2:forge_hopper", "baf2:tool_bench"])
                    .map(|(p, bid)| GuideStep::at(block_center(p), QuestStep::new(StepVerb::Open, "").at(&bid)))
            })
    } else if let Some(q) = next_main {
        Some(resolve_quest_waypoint_recursive(
            &guide_world,
            inv_counts,
            &prog.core_delivered,
            &prog.quest_counts,
            q,
        ))
    } else {
        guide_world
            .nearest_block(&["baf2:forge_hopper", "baf2:star_forge"])
            .map(|(p, _)| GuideStep::at(
                    block_center(p),
                    QuestStep::new(StepVerb::Deliver, "").at("baf2:forge_hopper").hint("forge_order"),
                ))
    };

    // What to make now comes before what the missions are about.
    let mut highlights: Vec<String> = guide.as_ref().map(|w| w.makes.clone()).unwrap_or_default();

    // 2. Active Main Quest or Endless Forge Card (surfaces live recursive Next Step right in subtitle!)
    let main_card = if is_sandbox || next_main.is_none() {
        Some(ActiveQuestCard {
            eyebrow: "Atomic Age complete".into(),
            title: "The Endless Forge".into(),
            icon_item: "baf2:forge_hopper".into(),
            headline: format!(
                "Fill {} order {} at the Forge Hopper",
                if is_matter { "Matter" } else { "Star" },
                order_num
            ),
            subtitle: guide
                .as_ref()
                .map(|w| format!("Next: {}", w.label))
                .unwrap_or_else(|| forge_reward_hint.clone()),
            chips: forge_chips.clone(),
            kind: QUEST_CARD_FORGE,
            index: order_num,
            step: guide.as_ref().map(|w| w.step.clone()).unwrap_or_default(),
            ..ActiveQuestCard::default()
        })
    } else if let Some(q) = next_main {
        if let Some(hi) = q.highlight_item {
            highlights.push(hi.to_owned());
        }
        // A mission on the Forge shows what is missing from its order.
        let chips = if matches!(
            q.goals.first(),
            Some(QuestGoal::ForgeDeliveries | QuestGoal::Did(QuestEvent::MatterOrderFilled))
        ) {
            forge_chips.clone()
        } else {
            quest_chips(q, &prog.quest_counts)
        };
        let live_step = guide
            .as_ref()
            .map(|w| format!("Next: {}", w.label))
            .unwrap_or_else(|| q.objective.to_owned());
        let tier_missions = || MAIN_QUESTS.iter().filter(|m| m.phase == q.phase);
        Some(ActiveQuestCard {
            eyebrow: tier_display_name(q.phase).into(),
            title: q.title.into(),
            icon_item: q.highlight_item.unwrap_or("baf2:homestead_core").into(),
            headline: q.title.into(),
            subtitle: live_step,
            chips,
            quest_id: q.id.into(),
            title_fr: crate::recipes::quest_fr(q.id).map_or("", |(title, _)| title).into(),
            objective_fr: crate::recipes::quest_fr(q.id).map_or("", |(_, objective)| objective).into(),
            kind: QUEST_CARD_MAIN,
            index: tier_missions().position(|m| m.id == q.id).map_or(0, |i| i as u32 + 1),
            total: tier_missions().count() as u32,
            have: prog.quest_counts.get(q.id).copied().unwrap_or(0).min(q.target),
            need: q.target,
            reward_item: q.reward_item.into(),
            reward_count: q.reward_count,
            step: guide.as_ref().map(|w| w.step.clone()).unwrap_or_default(),
            hotbar_slot: None,
        })
    } else {
        None
    };

    // 3. Active Side Quest (matches `hud-quest-tracker-and-sidequest.png` bottom card!)
    // Only a side quest the island's tier has opened: a later one could not complete yet.
    let next_side = crate::quests::current_side(&prog.quest_completed, tier);

    let side_card = next_side.map(|sq| {
        // The same live next step as the main quest; a quest the guide has no step for shows
        // its objective.
        let wp = resolve_quest_waypoint_recursive(
            &guide_world,
            inv_counts,
            &prog.core_delivered,
            &prog.quest_counts,
            sq,
        );
        highlights.extend(wp.makes.iter().cloned());
        highlights.extend(sq.highlight_item.map(str::to_owned));
        let subtitle = if wp.step.verb == StepVerb::Objective {
            sq.objective.to_owned()
        } else {
            format!("Next: {}", wp.label)
        };
        let chips = quest_chips(sq, &prog.quest_counts);
        ActiveQuestCard {
            eyebrow: "Side quest".into(),
            title: sq.title.into(),
            icon_item: sq.highlight_item.unwrap_or("baf2:tool_bench").into(),
            headline: sq.title.into(),
            subtitle,
            chips,
            quest_id: sq.id.into(),
            title_fr: crate::recipes::quest_fr(sq.id).map_or("", |(title, _)| title).into(),
            objective_fr: crate::recipes::quest_fr(sq.id).map_or("", |(_, objective)| objective).into(),
            kind: QUEST_CARD_SIDE,
            have: prog.quest_counts.get(sq.id).copied().unwrap_or(0).min(sq.target),
            need: sq.target,
            reward_item: sq.reward_item.into(),
            reward_count: sq.reward_count,
            step: wp.step,
            ..ActiveQuestCard::default()
        }
    });

    (
        main_card,
        side_card,
        highlights,
        guide.as_ref().filter(|_| at_home).and_then(GuideStep::waypoint),
        order_num,
        is_matter,
        forge_reward_hint,
        forge_chips,
    )
}

/// Builds the complete 3D GPU `WorldOverlaySync` for `Hooks::render_level_stage`.
pub fn build_world_overlay(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    uuid: u128,
    slot: SlotCoord,
    quest_waypoint: Option<QuestWaypoint3D>,
) -> WorldOverlaySync {
    let guide_enabled = !rt.persisted.quest_guide_disabled.contains(&uuid);
    let mut overlay = WorldOverlaySync {
        quest_waypoint: if guide_enabled { quest_waypoint } else { None },
        ..Default::default()
    };

    // 1. Reactor Plan Mode 3D Ghost Blocks + RED misplaced block highlights!
    for (&anchor, plan) in &rt.persisted.reactor_plans {
        if !plan.guide_on || SlotCoord::from_world_xz(anchor[0], anchor[2]) != slot {
            continue;
        }
        let ev = reactor::eval_reactor_plan(host, level, anchor, plan);
        for &p in ev.wrong_blocks.iter().take(64) {
            overlay.guide_ghosts.push(GuideGhost3D { pos: p, kind: 3 });
        }
        for &p in ev.frame_missing.iter().take(180) {
            overlay.guide_ghosts.push(GuideGhost3D { pos: p, kind: 0 });
        }
        for &p in ev.glass_missing.iter().take(180) {
            overlay.guide_ghosts.push(GuideGhost3D { pos: p, kind: 1 });
        }
    }

    // 2. Battery Plan Mode 3D Ghost Cells + RED misplaced block highlights!
    for (&anchor, plan) in &rt.persisted.battery_plans {
        if !plan.guide_on || SlotCoord::from_world_xz(anchor[0], anchor[2]) != slot {
            continue;
        }
        let ev = eval_battery_plan(host, level, anchor, plan);
        for &p in ev.wrong_blocks.iter().take(64) {
            overlay.guide_ghosts.push(GuideGhost3D { pos: p, kind: 3 });
        }
        for &p in ev.missing_cells.iter().take(200) {
            overlay.guide_ghosts.push(GuideGhost3D { pos: p, kind: 2 });
        }
    }

    // 3. Particle Collider 4-Laser Beams (ONLY visible when the Collider is actively running!) + Comet Sky Beams
    for (&cpos, bid) in &rt.machines {
        if bid != "baf2:collider" || !slot.contains_xz(cpos) {
            continue;
        }
        let (slots, dists, ready) = crate::scan_collider_lasers(host, level, cpos);
        if !crate::is_collider_actively_running(rt, cpos, ready) {
            continue;
        }
        let dirs = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];
        let center = [cpos[0] as f64 + 0.5, cpos[1] as f64 + 0.5, cpos[2] as f64 + 0.5];
        for (i, d) in dirs.iter().enumerate() {
            if slots[i] == 2 && dists[i] > 0 {
                let dist = dists[i] as i32;
                let lp = [cpos[0] + d[0] * dist, cpos[1], cpos[2] + d[2] * dist];
                overlay.beams.push((
                    [lp[0] as f64 + 0.5, lp[1] as f64 + 0.5, lp[2] as f64 + 0.5],
                    center,
                    0xF0FF45C6,
                ));
            }
        }
    }
    for (beam_dim, bpos, exp) in &rt.comet_beams {
        if beam_dim == horizon_baf2_proto::DIM_ISLANDS && *exp > rt.tick {
            overlay.beams.push((
                [bpos[0], bpos[1], bpos[2]],
                [bpos[0], bpos[1] + 90.0, bpos[2]],
                0xD045FF88,
            ));
        }
    }

    // 4. Ore Lens 3D scan outlines (strictly filtered by dimension & player's slot `P0-17`)
    if let Some((scan_dim, exp, ores)) = rt.ore_scans.get(&uuid)
        && scan_dim == horizon_baf2_proto::DIM_ISLANDS
        && *exp > rt.tick
    {
        overlay.ore_highlights = ores
            .iter()
            .copied()
            .filter(|&(p, _)| slot.contains_xz(p))
            .collect();
    }

    overlay
}

/// Builds dimension-isolated 3D overlay (Comet sky beams + Ore Lens outlines ONLY) for non-Islands maps (`P0-17`).
pub fn build_dimension_world_overlay(
    rt: &FactoryRuntime,
    uuid: u128,
    dim_id: &str,
) -> WorldOverlaySync {
    let mut overlay = WorldOverlaySync::default();
    for (beam_dim, bpos, exp) in &rt.comet_beams {
        if beam_dim == dim_id && *exp > rt.tick {
            overlay.beams.push((
                [bpos[0], bpos[1], bpos[2]],
                [bpos[0], bpos[1] + 90.0, bpos[2]],
                0xD045FF88,
            ));
        }
    }
    if let Some((scan_dim, exp, ores)) = rt.ore_scans.get(&uuid)
        && scan_dim == dim_id
        && *exp > rt.tick
    {
        overlay.ore_highlights = ores.clone();
    }
    overlay
}

/// Keeps `format_compact_rate` & `MAX_CORE_TIER` live-used with zero warnings.
#[allow(dead_code)]
pub fn _compact_cap_label(cap: u64) -> String {
    if cap <= u32::MAX as u64 {
        format_compact_rate(cap as u32)
    } else {
        fmt_commas(cap)
    }
}

#[allow(dead_code)]
pub const _V5_MAX_TIER: u32 = MAX_CORE_TIER;

#[cfg(test)]
mod recursive_guide_tests {
    use super::*;

    fn starter_world() -> IslandGuideWorld {
        IslandGuideWorld {
            origin: [0, 64, 0],
            player_pos: [0.5, 65.0, 2.5],
            tier: 1,
            island_power: 0.0,
            blocks: vec![
                ([0, 65, 0], "baf2:homestead_core".into()),
                ([-2, 65, -2], "minecraft:crafting_table".into()),
                ([-5, 64, 2], "baf2:stone_deposit".into()),
                ([-3, 64, 3], "baf2:coal_deposit".into()),
                ([3, 64, 3], "baf2:iron_deposit".into()),
                ([0, 65, 4], "baf2:drop_pad".into()),
            ],
            trees: vec![GuideTree {
                log: [4, 65, -4],
                item_id: "minecraft:oak_log".into(),
                started: false,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn recursive_stone_pickaxe_from_empty_inventory_walks_tree_to_pickaxe_step_by_step() {
        let world = starter_world();
        let mut inv = BTreeMap::new();
        let mut vis = HashSet::new();

        // Step 0: Empty inventory -> points to Oak Tree to get logs for Wooden Pickaxe!
        let wp0 = resolve_acquire_item_recursive(&world, &inv, "minecraft:stone_pickaxe", 1, 0, &mut vis)
            .expect("empty inv must resolve to tree");
        assert_eq!((wp0.step.verb, wp0.step.item.as_str()), (StepVerb::Chop, "minecraft:oak_log"));
        assert_eq!(wp0.target.unwrap()[0], 4.5);

        // Step 1: Player chopped 2 Oak Logs -> Craft Oak Planks!
        inv.insert("minecraft:oak_log".into(), 2);
        let wp1 = resolve_acquire_item_recursive(&world, &inv, "minecraft:stone_pickaxe", 1, 0, &mut vis)
            .expect("with logs must craft planks");
        assert_eq!((wp1.step.verb, wp1.step.item.as_str()), (StepVerb::Craft, "minecraft:oak_planks"));

        // Step 2: Player crafted 8 Oak Planks -> Craft Sticks!
        inv.insert("minecraft:oak_planks".into(), 8);
        let wp2 = resolve_acquire_item_recursive(&world, &inv, "minecraft:stone_pickaxe", 1, 0, &mut vis)
            .expect("with planks must craft sticks");
        assert_eq!((wp2.step.verb, wp2.step.item.as_str()), (StepVerb::Craft, "minecraft:stick"));

        // Step 3: Player crafted 4 Sticks -> Craft Wooden Pickaxe!
        inv.insert("minecraft:stick".into(), 4);
        let wp3 = resolve_acquire_item_recursive(&world, &inv, "minecraft:stone_pickaxe", 1, 0, &mut vis)
            .expect("with planks+sticks must craft wooden pickaxe");
        assert_eq!((wp3.step.verb, wp3.step.item.as_str()), (StepVerb::Craft, "minecraft:wooden_pickaxe"));

        // Step 4: Player crafted Wooden Pickaxe -> Mine 3x Cobblestone at Stone Deposit!
        inv.insert("minecraft:wooden_pickaxe".into(), 1);
        let wp4 = resolve_acquire_item_recursive(&world, &inv, "minecraft:stone_pickaxe", 1, 0, &mut vis)
            .expect("with wooden pickaxe must mine cobblestone");
        assert_eq!(
            wp4.step,
            QuestStep::new(StepVerb::Mine, "minecraft:cobblestone").times(3).at("baf2:stone_deposit")
        );
        assert_eq!(wp4.target.unwrap()[0], -4.5);

        // Step 5: Player mined 3 Cobblestone -> Craft Stone Pickaxe!
        inv.insert("minecraft:cobblestone".into(), 3);
        let wp5 = resolve_acquire_item_recursive(&world, &inv, "minecraft:stone_pickaxe", 1, 0, &mut vis)
            .expect("with cobble+sticks must craft stone pickaxe");
        assert_eq!((wp5.step.verb, wp5.step.item.as_str()), (StepVerb::Craft, "minecraft:stone_pickaxe"));
        // Every step reads in English too, for a client that does not word it itself.
        assert_eq!(wp5.label, wp5.step.label_en());
        assert!(wp5.label.starts_with("Craft Stone Pickaxe"), "got: {}", wp5.label);
    }

    #[test]
    fn advanced_player_with_silo_or_chest_stock_gets_directed_to_storage_not_raw_deposit() {
        let mut world = starter_world();
        world.storage.push(StoredStock {
            pos: [6, 65, 1],
            source_id: "baf2:storage_silo".into(),
            item_id: "minecraft:cobblestone".into(),
            count: 850,
        });
        let mut inv = BTreeMap::new();
        inv.insert("minecraft:stick".into(), 4);
        let mut vis = HashSet::new();

        // Even WITHOUT a pickaxe in inventory, Cobblestone sits in the Storage Silo -> arrow points straight to Silo!
        let wp = resolve_acquire_item_recursive(&world, &inv, "minecraft:stone_pickaxe", 1, 0, &mut vis)
            .expect("must point straight to Silo");
        assert_eq!(
            wp.step,
            QuestStep::new(StepVerb::Take, "minecraft:cobblestone").times(3).at("baf2:storage_silo")
        );
        assert_eq!(wp.target, Some(block_center([6, 65, 1])));
    }

    #[test]
    fn a_tree_is_cut_to_its_last_log_before_the_next_one() {
        let oak = |log, started| GuideTree { log, item_id: "minecraft:oak_log".into(), started };
        let chop = |world: &IslandGuideWorld, inv: &BTreeMap<String, u32>| {
            resolve_acquire_item_recursive(world, inv, "minecraft:oak_log", 4, 0, &mut HashSet::new()).unwrap()
        };
        let none = BTreeMap::new();
        let mut world = starter_world();
        // The player cut the foot of the tree on the left: what is left of it is higher up, and
        // farther than the whole tree beside it.
        world.player_pos = [3.5, 65.0, -3.5];
        world.trees = vec![oak([2, 65, -4], false), oak([6, 67, -4], true)];
        assert_eq!(chop(&world, &none).target, Some(block_center([6, 67, -4])));
        // Left behind for good, it no longer holds the player back.
        world.player_pos = [60.5, 65.0, -3.5];
        world.trees.push(oak([58, 65, -4], false));
        assert_eq!(chop(&world, &none).target, Some(block_center([58, 65, -4])));
        // A birch is no oak: no log is ever pointed at where there is none.
        world.trees = vec![GuideTree { log: [2, 65, -4], item_id: "minecraft:birch_log".into(), started: true }];
        let bare = chop(&world, &none);
        assert_eq!((bare.step.verb, bare.target), (StepVerb::Chop, None));
        world.tree_growing = true;
        assert_eq!(chop(&world, &none).step.hint, "growing_back");
        world.tree_growing = false;
        let with_sapling = BTreeMap::from([("minecraft:oak_sapling".to_owned(), 1)]);
        assert_eq!(
            chop(&world, &with_sapling).step,
            QuestStep::new(StepVerb::Place, "minecraft:oak_sapling").hint("on_dirt")
        );
    }

    #[test]
    fn a_step_says_what_it_leads_to_the_nearest_first() {
        let none = BTreeMap::new();
        let step = resolve_acquire_item_recursive(
            &starter_world(),
            &none,
            "baf2:machine_bench",
            1,
            0,
            &mut HashSet::new(),
        )
        .unwrap();
        // Logs to cut, for planks, for the bench: each of them is a thing to craft but the logs.
        assert_eq!(step.makes.last().map(String::as_str), Some("baf2:machine_bench"));
        assert!(step.makes.iter().all(|item| item != "minecraft:oak_log"), "{:?}", step.makes);
        assert!(step.makes.len() > 1, "{:?}", step.makes);
    }

    #[test]
    fn what_a_drill_digs_is_not_mined_by_hand() {
        let inv = BTreeMap::from([("minecraft:wooden_pickaxe".to_owned(), 1)]);
        let coal = |world: &IslandGuideWorld| {
            resolve_acquire_item_recursive(world, &inv, "minecraft:coal", 10, 0, &mut HashSet::new()).unwrap()
        };
        let mut world = starter_world();
        assert_eq!(coal(&world).step.verb, StepVerb::Mine);

        // The drill's own output is a moving count: the step is to collect from it.
        let drill = [-3, 65, 3];
        world.blocks.push((drill, "baf2:burner_drill".into()));
        world.makers.push(GuideMaker { pos: drill, item_id: "minecraft:coal".into(), belt: None });
        world.storage.push(StoredStock {
            pos: drill,
            source_id: "baf2:burner_drill".into(),
            item_id: "minecraft:coal".into(),
            count: 1,
        });
        let at_drill = coal(&world);
        assert_eq!(
            at_drill.step,
            QuestStep::new(StepVerb::Collect, "minecraft:coal").times(10).at("baf2:burner_drill")
        );
        assert_eq!(at_drill.target, Some(block_center(drill)));

        // It unloads onto a belt: the Coal is there.
        world.makers[0].belt = Some(([-2, 65, 3], "baf2:conveyor_belt".into()));
        assert_eq!(coal(&world).target, Some(block_center([-2, 65, 3])));

        // In stock, the place that has enough comes before a nearer one that has not.
        for (pos, count) in [([1, 65, 2], 3), ([12, 70, 9], 64)] {
            world.storage.push(StoredStock {
                pos,
                source_id: "minecraft:chest".into(),
                item_id: "minecraft:coal".into(),
                count,
            });
        }
        let stocked = coal(&world);
        assert_eq!((stocked.step.verb, stocked.step.count), (StepVerb::Take, 10));
        assert_eq!(stocked.target, Some(block_center([12, 70, 9])));
    }

    #[test]
    fn the_guide_points_at_what_the_quest_counts() {
        let deliv = BTreeMap::new();
        let counts = BTreeMap::new();
        let quest = |id: &str| horizon_baf2_proto::find_quest(id).unwrap();

        // Three Presses counts presses, not Iron Plates: a press in the bag is to be set down.
        let world = starter_world();
        let mut inv = BTreeMap::new();
        inv.insert("baf2:press".to_owned(), 1);
        let wp = resolve_quest_waypoint_recursive(&world, &inv, &deliv, &counts, quest("s1_three_presses"));
        assert_eq!(wp.label, "Place Press on island (anywhere you like)");

        // The first quest counts deposits: with a drill on the Coal Deposit, the next one goes
        // on the Iron Deposit, even from right beside the coal.
        let mut world = starter_world();
        world.player_pos = [-3.5, 65.0, 3.5];
        world.blocks.push(([-3, 65, 3], "baf2:burner_drill".into()));
        let mut inv = BTreeMap::new();
        inv.insert("baf2:burner_drill".to_owned(), 1);
        let wp = resolve_quest_waypoint_recursive(&world, &inv, &deliv, &counts, quest("t1_drills"));
        assert_eq!(wp.label, "Place Burner Drill on the Iron Deposit");
        assert_eq!(wp.target, Some(block_center([3, 65, 3])));
    }

    #[test]
    fn the_way_home_mission_leads_to_the_tool_bench_then_to_the_beacon() {
        let deliv = BTreeMap::new();
        let counts = BTreeMap::new();
        let quest = horizon_baf2_proto::find_quest("t1_way_home").unwrap();
        let step = |world: &IslandGuideWorld, inv: &BTreeMap<String, u32>| {
            resolve_quest_waypoint_recursive(world, inv, &deliv, &counts, quest).step
        };

        // What is left of the starter kit: logs and iron, no beacon and no Tool Bench.
        let mut world = starter_world();
        let mut inv = BTreeMap::new();
        inv.insert("minecraft:oak_log".to_owned(), 8);
        inv.insert("minecraft:iron_ingot".to_owned(), 8);
        let first = step(&world, &inv);
        assert_eq!((first.verb, first.item.as_str()), (StepVerb::Craft, "minecraft:oak_planks"));

        // With planks, the Tool Bench is crafted by hand, then set down.
        inv.insert("minecraft:oak_planks".to_owned(), 2);
        let bench = step(&world, &inv);
        assert_eq!((bench.verb, bench.item.as_str(), bench.hint.as_str()), (StepVerb::Craft, "baf2:tool_bench", "by_hand"));
        inv.insert("baf2:tool_bench".to_owned(), 1);
        assert_eq!(step(&world, &inv), QuestStep::new(StepVerb::Place, "baf2:tool_bench").hint("anywhere"));

        // Once the bench stands, the beacon is crafted there.
        inv.remove("baf2:tool_bench");
        world.blocks.push(([2, 65, -2], "baf2:tool_bench".into()));
        assert_eq!(
            step(&world, &inv),
            QuestStep::new(StepVerb::Craft, "baf2:recall_beacon").times(1).at("baf2:tool_bench")
        );
    }

    #[test]
    fn only_a_block_whose_place_matters_gets_a_place_in_the_world() {
        use horizon_baf2_proto::{MAIN_QUESTS, SIDE_QUESTS};
        let (deliv, counts) = (BTreeMap::new(), BTreeMap::new());
        let world = starter_world();
        let holding = |block: &str| BTreeMap::from([(block.to_owned(), 1)]);

        // The first missions: the Machine Bench, then the Smelter, then the Crusher used to be
        // sent to the same spot beside the Core. They go where the player likes.
        let quest = |id: &str| horizon_baf2_proto::find_quest(id).unwrap();
        for (id, block) in [("t1_first_line", "baf2:smelter"), ("t1_double_bars", "baf2:crusher")] {
            let wp = resolve_quest_waypoint_recursive(&world, &holding(block), &deliv, &counts, quest(id));
            assert_eq!(wp.step, QuestStep::new(StepVerb::Place, block).hint("anywhere"));
            assert!(wp.waypoint().is_none(), "{block} is sent to a place");
        }
        let mut inv = holding("baf2:machine_bench");
        for (item, count) in [("minecraft:cobblestone", 8), ("minecraft:oak_log", 2), ("minecraft:coal", 2)] {
            inv.insert(item.to_owned(), count);
        }
        let wp = resolve_quest_waypoint_recursive(&world, &inv, &deliv, &counts, quest("t1_drills"));
        assert_eq!(wp.step, QuestStep::new(StepVerb::Place, "baf2:machine_bench").hint("anywhere"));
        assert!(wp.waypoint().is_none());

        // Every block a quest counts, in the bag: only a drill has a place of its own here.
        for q in MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter()) {
            for (i, goal) in q.goals.iter().chain(q.steps().iter().map(|(goal, _)| goal)).enumerate() {
                let QuestGoal::Built(blocks) = goal else { continue };
                // The steps before this one are done: it is the one the guide leads to.
                let before = i.saturating_sub(q.goals.len());
                let counts = (0..before).map(|step| (format!("{}#{step}", q.id), 99)).collect();
                for block in *blocks {
                    let wp = resolve_quest_waypoint_recursive(&world, &holding(block), &deliv, &counts, q);
                    if wp.step.verb != StepVerb::Place || wp.step.item != *block {
                        continue;
                    }
                    assert_eq!(wp.target.is_some(), block.ends_with("_drill"), "{}: {block}", q.id);
                    let anywhere = !needs_a_neighbour(block) && *block != "baf2:sky_tap";
                    assert_eq!(wp.step.hint == "anywhere", anywhere, "{}: {block}", q.id);
                }
            }
        }
    }

    #[test]
    fn a_quest_made_of_steps_is_guided_one_step_at_a_time() {
        let deliv = BTreeMap::new();
        let quest = |id: &str| horizon_baf2_proto::find_quest(id).unwrap();
        let bag = |items: &[(&str, u32)]| items.iter().map(|(id, n)| ((*id).to_owned(), *n)).collect::<BTreeMap<_, _>>();
        let done = |id: &str, steps: &[u32]| {
            steps.iter().enumerate().map(|(i, n)| (format!("{id}#{i}"), *n)).collect::<BTreeMap<_, _>>()
        };
        let step = |world: &IslandGuideWorld, inv: &[(&str, u32)], id: &str, steps: &[u32]| {
            resolve_quest_waypoint_recursive(world, &bag(inv), &deliv, &done(id, steps), quest(id)).step
        };

        // The Electric Drill goes on a deposit; once it is down, the Solar Panel goes anywhere.
        let world = starter_world();
        let both = [("baf2:electric_drill", 1), ("baf2:solar_panel", 1)];
        assert_eq!(
            step(&world, &both, "t3_electric_drill", &[]),
            QuestStep::new(StepVerb::Place, "baf2:electric_drill").at("baf2:iron_deposit")
        );
        assert_eq!(
            step(&world, &both, "t3_electric_drill", &[1]),
            QuestStep::new(StepVerb::Place, "baf2:solar_panel").hint("anywhere")
        );

        // A Generator is set down, then given Coal.
        let mut world = starter_world();
        let coal = [("baf2:generator", 1), ("minecraft:coal", 4)];
        assert_eq!(step(&world, &coal, "t2_power_up", &[]).verb, StepVerb::Place);
        world.blocks.push(([6, 65, 0], "baf2:generator".into()));
        assert_eq!(
            step(&world, &coal[1..], "t2_power_up", &[]),
            QuestStep::new(StepVerb::Load, "minecraft:coal").at("baf2:generator")
        );

        // Two Volt Engines are asked for: with one burning, a second one is set down.
        let mut world = starter_world();
        world.blocks.push(([6, 65, 0], "baf2:volt_engine".into()));
        world.fueled_or_elec.insert([6, 65, 0]);
        assert_eq!(
            step(&world, &[("baf2:volt_engine", 1)], "s3_engines_cells", &[1]),
            QuestStep::new(StepVerb::Place, "baf2:volt_engine").hint("anywhere")
        );
        // Then the Assembler is told what to make.
        world.blocks.push(([8, 65, 0], "baf2:assembler".into()));
        assert_eq!(
            step(&world, &[], "s3_engines_cells", &[2]),
            QuestStep::new(StepVerb::Open, "").at("baf2:assembler").hint("pick_product")
        );

        // Cells go into a Silo that holds nothing else, and the ones already in it stay there.
        let mut world = starter_world();
        for (x, item, count) in [(2, "minecraft:coal", 64), (12, "baf2:voltite_cell", 5)] {
            world.blocks.push(([x, 65, 0], "baf2:storage_silo".into()));
            world.storage.push(StoredStock {
                pos: [x, 65, 0],
                source_id: "baf2:storage_silo".into(),
                item_id: item.into(),
                count,
            });
        }
        let cells = resolve_quest_waypoint_recursive(
            &world,
            &bag(&[("baf2:voltite_cell", 3)]),
            &deliv,
            &done("s3_cell_buffer", &[5]),
            quest("s3_cell_buffer"),
        );
        assert_eq!(cells.step, QuestStep::new(StepVerb::Load, "baf2:voltite_cell").times(15).at("baf2:storage_silo"));
        assert_eq!(cells.target, Some(block_center([12, 65, 0])));
        assert_ne!(step(&world, &[], "s3_cell_buffer", &[5]).verb, StepVerb::Take);
    }

    #[test]
    fn a_deed_is_guided_to_the_thing_that_does_it() {
        let (deliv, counts) = (BTreeMap::new(), BTreeMap::new());
        let guide = |world: &IslandGuideWorld, item: &str, id: &str| {
            let inv = BTreeMap::from([(item.to_owned(), 1)]);
            resolve_quest_waypoint_recursive(world, &inv, &deliv, &counts, horizon_baf2_proto::find_quest(id).unwrap())
        };
        // In the hand: nothing to show in the world.
        for (id, item, hint) in [
            ("sq_armed_deep", "baf2:arc_caster", "on_a_creature"),
            ("sq_there_and_back", "baf2:homing_beacon", "in_the_wilds"),
            ("sq_lift_off", "baf2:nova_jetpack", "keep_flying"),
            ("sq_silos_to_go", "baf2:pocket_terminal", "take_something"),
        ] {
            let wp = guide(&starter_world(), item, id);
            assert_eq!(wp.step, QuestStep::new(StepVerb::UseOn, item).hint(hint), "{id}");
            assert!(wp.waypoint().is_none(), "{id}");
        }
        // The first belt starts at the drill on the Coal Deposit.
        let mut world = starter_world();
        world.blocks.push(([-3, 65, 3], "baf2:burner_drill".into()));
        let belt = guide(&world, "baf2:conveyor_belt", "t1_never_runs_out");
        assert_eq!(belt.step, QuestStep::new(StepVerb::Place, "baf2:conveyor_belt").hint("coal_to_drill"));
        assert_eq!(belt.target, Some(block_center([-3, 65, 3])));
        // A mob in its cage goes into the farm.
        world.blocks.push(([9, 65, 9], "baf2:mob_farm".into()));
        let cage = guide(&world, "baf2:caged_cow", "sq_mob_farming");
        assert_eq!(cage.step, QuestStep::new(StepVerb::Load, "baf2:caged_cow").at("baf2:mob_farm"));
    }

    #[test]
    fn every_hint_the_guide_gives_has_words() {
        let source = include_str!("v5_systems.rs").split("mod recursive_guide_tests").next().unwrap();
        let mut keys: Vec<&str> = Vec::new();
        for call in [".hint(\"", "use_it(\"", "open(\""] {
            for (at, _) in source.match_indices(call) {
                let line = source[at + call.len()..].lines().next().unwrap();
                // The key is the last quoted word of a call that takes a block first.
                let words: Vec<&str> = line.split('"').collect();
                keys.push(if call == ".hint(\"" { words[0] } else { words.get(2).copied().unwrap_or("") });
            }
        }
        assert!(keys.len() > 20, "{keys:?}");
        for key in keys.into_iter().filter(|key| !key.is_empty()) {
            assert!(!QuestStep::hint_en(key).is_empty(), "hint {key} has no words");
        }
    }

    #[test]
    fn each_laser_is_sent_to_a_free_side_of_the_collider() {
        let (deliv, counts) = (BTreeMap::new(), BTreeMap::new());
        let quest = horizon_baf2_proto::find_quest("a4_more_lasers").unwrap();
        let inv = BTreeMap::from([("baf2:laser".to_owned(), 4)]);
        let mut world = starter_world();
        let collider = [20, 65, 20];
        world.blocks.push((collider, "baf2:collider".into()));
        // A wall on one side: no Laser there.
        world.blocks.push(([19, 65, 20], "minecraft:stone".into()));
        let mut sides = HashSet::new();
        for _ in 0..3 {
            let wp = resolve_quest_waypoint_recursive(&world, &inv, &deliv, &counts, quest);
            assert_eq!(wp.step, QuestStep::new(StepVerb::Place, "baf2:laser").hint("facing_collider"));
            let at = wp.target.expect("a side is free").map(|v| v.floor() as i32);
            assert_eq!((at[0] - collider[0]).abs() + (at[2] - collider[2]).abs(), 2);
            assert!(at[0] >= collider[0] && sides.insert(at), "{at:?} is taken");
            world.blocks.push((at, "baf2:laser".into()));
        }
        // No side left: the step stays, without a place.
        let wp = resolve_quest_waypoint_recursive(&world, &inv, &deliv, &counts, quest);
        assert_eq!((wp.step.verb, wp.target), (StepVerb::Place, None));
    }

    #[test]
    fn all_63_main_quests_resolve_cleanly_without_cycles_or_panics() {
        use horizon_baf2_proto::{MAIN_QUESTS, SIDE_QUESTS};
        let world = starter_world();
        let inv = BTreeMap::new();
        let deliv = BTreeMap::new();
        let counts = BTreeMap::new();
        for q in MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter()) {
            let wp = resolve_quest_waypoint_recursive(&world, &inv, &deliv, &counts, q);
            assert!(!wp.label.is_empty(), "quest {} produced empty label", q.id);
        }
    }

    #[test]
    fn processor_source_guide_matches_real_recipes_and_input_costs() {
        let mut world = starter_world();
        world.blocks.push(([0, 65, 5], "baf2:crystal_vat".into()));
        for item in [
            "minecraft:iron_ingot",
            "minecraft:copper_ingot",
            "minecraft:gold_ingot",
            "minecraft:glass",
            "minecraft:bread",
            "minecraft:sand",
            "baf2:iron_grit",
            "baf2:copper_grit",
            "baf2:gold_grit",
            "baf2:voltite_dust",
            "baf2:uranium_grit",
            "baf2:iron_plate",
            "baf2:gold_plate",
            "baf2:copper_wire",
            "baf2:steel_bar",
            "baf2:graphite",
            "baf2:uranium_pellet",
            "baf2:plutonium_pellet",
            "baf2:biomass",
            "baf2:glow_dust",
            "baf2:relay_coil",
            "baf2:moonstone",
            "minecraft:diamond",
        ] {
            let (machines, input, guide_cost, _) = processor_source_for_item(item, &world)
                .unwrap_or_else(|| panic!("missing processor_source_for_item for {item}"));
            let m0 = machines[0];
            let rec = crate::recipes::processor_recipe(m0, input, None, true, 15)
                .unwrap_or_else(|| panic!("guide points {item} to {m0}({input}) which has NO recipe!"));
            assert_eq!(rec.0, item, "guide machine {m0}({input}) outputs {} not {item}", rec.0);
            let real_cost = crate::recipes::processor_input_cost(m0, input);
            assert_eq!(
                guide_cost, real_cost,
                "guide cost mismatch for {item} in {m0}({input}): guide={guide_cost} real={real_cost}"
            );
        }
        assert!(
            processor_source_for_item("baf2:containment_plate", &world).is_none(),
            "containment_plate is crafted on parts_bench/assembler, not press"
        );
    }
}
