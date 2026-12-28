//! What the machines of an island do in one half-second step (10 ticks), and what they remember
//! from one step to the next: outputs waiting for a belt, water asked and granted, fuel passed on.

use horizon_baf2_proto::MachineActivity as Activity;
use crate::belts::{facing_delta, next_belt_pos};
use crate::island_store::SlotCoord;
use crate::{
    FactoryRuntime, border_guard, emit_from_machine, native_slots, recipes, record_quest_event_at,
};
use horizon_baf2_proto::{BlockCategory, QuestEvent, classify_block};
use mod_api::{Host, HostTransaction, LevelRef, ServerHost};
use std::collections::{HashMap, HashSet};

/// Ticks between two runs of the machine loop.
pub(crate) const STEP_TICKS: u32 = 10;

/// Items a machine empties into a chest or a Silo in one step.
const STORAGE_FLUSH: u32 = 16;

const SIDES: [&str; 4] = ["north", "east", "south", "west"];

/// Belts a machine looks along for another one to hand spare fuel to.
const FUEL_LINE_REACH: usize = 64;

/// What running machines keep in memory only: all of it is worked out again after a restart.
#[derive(Default)]
pub(crate) struct MachineLive {
    /// Last confirmed visual per loaded block. Never written to island logic snapshots.
    pub visuals: HashMap<[i32; 3], Activity>,
    /// Actual island power consumed in the last half-second step, expressed per second.
    pub draw_per_s: HashMap<[i32; 3], u32>,
    pub forge_deliveries: HashSet<[i32; 3]>,
    /// Machines with items left in their output slots, sent out as fast as the belt takes them.
    pub pending_outputs: HashSet<[i32; 3]>,
    /// The draw of the operation under way in a Recycler or a Sky Tap. It holds until that
    /// operation ends, so the room checked for its product is the room it needs.
    pub seeds: HashMap<[i32; 3], u64>,
    /// Recyclers whose last Machine Parts gave no Relay Coil.
    pub coil_due: HashSet<[i32; 3]>,
    /// What each burner burns at the moment, given back when a Coupler takes the fire over.
    pub burning: HashMap<[i32; 3], String>,
    /// Items each Belt Loader may still move, a fraction carried from step to step.
    pub loader_credit: HashMap<[i32; 3], f32>,
    /// Water a second each working machine asks of its line.
    pub water_want: HashMap<[i32; 3], u32>,
    /// Machines whose line had no water left for them in the last second.
    pub water_short: HashSet<[i32; 3]>,
    /// Condensers and Water Pumps somebody needs water from: they are the ones that draw power.
    pub makers_busy: HashSet<[i32; 3]>,
    /// Busy ones the island had no power for: they make nothing.
    pub makers_unpowered: HashSet<[i32; 3]>,
    /// Coolant Mixers making Cryo.
    pub mixers_running: HashSet<[i32; 3]>,
    /// Water-fed mixers for which no outlet can receive Cryo.
    pub mixers_blocked: HashSet<[i32; 3]>,
    /// Blocked because every connected reactor has a full, idle internal buffer.
    pub mixers_full_reactor: HashSet<[i32; 3]>,
    /// Fluid networks that touch a Reactor Port.
    pub reactor_lines: HashSet<u32>,
    /// Night on the islands: Solar Panels give half.
    pub night: bool,
}

impl MachineLive {
    /// Forgets the machines that are gone.
    pub fn retain(&mut self, keep: impl Fn(&[i32; 3]) -> bool) {
        self.draw_per_s.retain(|p, _| keep(p));
        self.visuals.retain(|p, _| keep(p));
        self.forge_deliveries.retain(|p| keep(p));
        self.pending_outputs.retain(|p| keep(p));
        self.seeds.retain(|p, _| keep(p));
        self.coil_due.retain(|p| keep(p));
        self.burning.retain(|p, _| keep(p));
        self.loader_credit.retain(|p, _| keep(p));
        self.water_want.retain(|p, _| keep(p));
        self.water_short.retain(|p| keep(p));
        self.makers_busy.retain(|p| keep(p));
        self.makers_unpowered.retain(|p| keep(p));
        self.mixers_running.retain(|p| keep(p));
        self.mixers_blocked.retain(|p| keep(p));
        self.mixers_full_reactor.retain(|p| keep(p));
    }
}

/// True from dusk to dawn, `day_time` being the world's clock in ticks.
pub(crate) fn is_night(day_time: i64) -> bool {
    (13_000..23_000).contains(&day_time.rem_euclid(24_000))
}

/// Power one Solar Panel gives a second.
pub(crate) fn solar_power_per_s(night: bool) -> u32 {
    if night { 2 } else { 4 }
}

/// Core tier of the island `pos` belongs to: it opens the atomic recipes.
pub(crate) fn tier_at(rt: &FactoryRuntime, pos: [i32; 3]) -> u32 {
    rt.slots
        .island_at_slot(SlotCoord::from_world_xz(pos[0], pos[2]))
        .and_then(|id| rt.island_progress.get(id))
        .map_or(1, |p| p.core_tier.max(1))
}

/// Level of the Coupler on a machine, 0 without one.
pub(crate) fn coupler_level_at(rt: &FactoryRuntime, pos: [i32; 3]) -> u8 {
    rt.persisted
        .coupler_levels
        .get(&pos)
        .copied()
        .unwrap_or_else(|| u8::from(rt.persisted.electrified.contains(&pos)))
}

/// Shares one second of water between the machines that ask for some: `budget` is what each network
/// can give, `wants` lists `(machine, network, water)` in the order they are served. A machine gets
/// all it asks or nothing. Returns what each network gave and the machines left without.
pub(crate) fn share_water(
    budget: &HashMap<u32, u32>,
    wants: &[([i32; 3], u32, u32)],
) -> (HashMap<u32, u32>, HashSet<[i32; 3]>) {
    let mut used: HashMap<u32, u32> = HashMap::new();
    let mut short = HashSet::new();
    for &(pos, net, want) in wants {
        let given = used.entry(net).or_insert(0);
        if *given + want <= budget.get(&net).copied().unwrap_or(0) {
            *given += want;
        } else {
            short.insert(pos);
        }
    }
    (used, short)
}

/// A number for one draw, different for each machine, tick and rank within the tick.
fn draw_seed(tick: u64, pos: [i32; 3], rank: u32) -> u64 {
    let [x, y, z] = pos.map(|c| u64::from(c.cast_unsigned()));
    tick.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (x << 40) ^ (z << 16) ^ (y << 8) ^ u64::from(rank)
}

/// Sends out what is left in the output slots of a machine, and keeps the machine on the list as
/// long as some are left: one item a step onto a belt, up to [`STORAGE_FLUSH`] into a chest or a
/// Silo. `out` is the block in front, when it is on the same island.
pub(crate) fn flush_output(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    out: Option<[i32; 3]>,
) {
    send_stock(host, level, rt, pos, block_id, out, None);
}

/// Check the lane before writing anything on a jammed line. Other destinations
/// can reject the transfer, in which case the host rolls back the source debit.
fn send_stock(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    out: Option<[i32; 3]>,
    produced: Option<u32>,
) {
    rt.live.pending_outputs.remove(&pos);
    let Some(dst) = out else { return };
    let Some((first, _)) = native_slots::peek_first_output(&*host, level, pos, block_id) else {
        return;
    };
    let Some(block) = level.block(&*host, dst) else { return };
    let id = block.id(&*host);
    if recipes::is_belt_block(&id) {
        let Some(facing) = level.block_property(&*host, dst, "facing") else {
            return;
        };
        // One normal insertion uses the entry gap. A second item must wait for movement.
        rt.belts.insert_after(dst, &first, &facing, || {
            native_slots::try_pull_one_output(host, level, pos, block_id).is_some()
        });
    } else {
        if !recipes::is_storage_block(&id) && !id.starts_with("baf2:") {
            return;
        }
        let limit = produced.unwrap_or(if recipes::is_storage_block(&id) {
            STORAGE_FLUSH
        } else {
            1
        });
        for _ in 0..limit {
            let sent = host.transaction(|host, _| {
                let item = native_slots::try_pull_one_output(host, level, pos, block_id).ok_or(())?;
                emit_from_machine(host, level, rt, dst, &item).then_some(()).ok_or(())
            });
            if sent.is_err() {
                break;
            }
        }
    }
    if native_slots::peek_first_output(&*host, level, pos, block_id).is_some() {
        rt.live.pending_outputs.insert(pos);
    }
}

/// True when the block at `pos` is a machine that hands its products to `to`: it has output slots
/// and faces that way.
fn unloads_into(host: &dyn Host, level: LevelRef, pos: [i32; 3], to: [i32; 3]) -> bool {
    level.block(host, pos).is_some_and(|block| {
        native_slots::slot_layout(&block.id(host)).is_some_and(|slots| !slots.outputs.is_empty())
    }) && level
        .block_property(host, pos, "facing")
        .and_then(|facing| front_of(pos, &facing))
        == Some(to)
}

/// True when a Loader at `from` can hand items to the block at `pos`: a belt that does not come
/// back at it, a storage block, or a machine that is not unloading into it.
fn takes_from_loader(host: &dyn Host, level: LevelRef, pos: [i32; 3], from: [i32; 3]) -> bool {
    let Some(id) = level.block(host, pos).map(|block| block.id(host)) else {
        return false;
    };
    if recipes::is_belt_block(&id) {
        return level
            .block_property(host, pos, "facing")
            .is_none_or(|facing| front_of(pos, &facing) != Some(from));
    }
    let Some(dir) = crate::dir_between(from, pos) else {
        return false;
    };
    crate::core_links::accepts(host, level, pos, dir) && !unloads_into(host, level, pos, from)
}

/// The way a Loader against the output of a machine must face to carry its products away, or `None`
/// when it already does. It may be put down any way round: `unloads` and `takes` say what the
/// neighbour in a direction does.
pub(crate) fn loader_turn(
    facing: &str,
    unloads: impl Fn(&str) -> bool,
    takes: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let away_from_a_source = |side: &str| !unloads(side) && unloads(crate::opposite_facing(side));
    let source = SIDES.into_iter().find(|side| unloads(side))?;
    if away_from_a_source(facing) || (!unloads(facing) && takes(facing)) {
        return None;
    }
    let away = crate::opposite_facing(source);
    let ways = [away, crate::left_facing(away), crate::right_facing(away)];
    ways.into_iter()
        .find(|side| !unloads(side) && takes(side))
        .or_else(|| ways.into_iter().find(|side| unloads(facing) && !unloads(side)))
}

/// Turns the Loader at `pos` round when it stands against the output of a machine the wrong way.
pub(crate) fn settle_loader(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], block_id: &str) {
    let turn = {
        let host: &dyn Host = &*host;
        let facing = level.block_property(host, pos, "facing").unwrap_or_else(|| "east".to_owned());
        let beside = |side: &str| front_of(pos, side);
        loader_turn(
            &facing,
            |side| beside(side).is_some_and(|p| unloads_into(host, level, p, pos)),
            |side| beside(side).is_some_and(|p| takes_from_loader(host, level, p, pos)),
        )
    };
    if let Some(facing) = turn {
        crate::turn_block(host, level, pos, block_id, facing);
    }
}

/// Hands over what a machine just made: to the block in front as far as it takes it, the rest to
/// the output slots.
pub(crate) fn give_output(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    out: Option<[i32; 3]>,
    (item, count): (&str, u32),
) {
    let mut left = count;
    if let Some(out) = out {
        while left > 0 && emit_from_machine(host, level, rt, out, item) {
            left -= 1;
        }
    }
    if left > 0 {
        let _ = native_slots::try_push_output(host, level, pos, block_id, item, left);
        rt.live.pending_outputs.insert(pos);
    }
}

/// Burns fuel for one step, lighting the next piece when the last one is spent. False when the
/// machine has nothing to burn.
pub(crate) fn burn_step(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
) -> bool {
    let spent = rt.persisted.machine_slots.get(&pos).is_none_or(|m| m.burn_ticks == 0);
    if spent && let Some((fuel, ticks, _)) = native_slots::consume_one_fuel(host, level, pos, block_id) {
        rt.live.burning.insert(pos, fuel);
        rt.persisted.machine_slots.entry(pos).or_default().burn_ticks = ticks;
        rt.dirty = true;
    }
    let m = rt.persisted.machine_slots.entry(pos).or_default();
    if m.burn_ticks == 0 {
        return false;
    }
    m.burn_ticks = m.burn_ticks.saturating_sub(STEP_TICKS);
    true
}

/// Puts the fire of a burner out and returns the piece of fuel that was on it. After a restart the
/// piece is told by what is left of it: only Coal burns longer than a log.
pub(crate) fn put_out_fire(rt: &mut FactoryRuntime, pos: [i32; 3]) -> Option<String> {
    let known = rt.live.burning.remove(&pos);
    let left = std::mem::take(&mut rt.persisted.machine_slots.get_mut(&pos)?.burn_ticks);
    if left == 0 {
        return None;
    }
    let log = recipes::burner_fuel_ticks("minecraft:oak_log").unwrap_or(0);
    known.or_else(|| (left > log).then(|| "minecraft:coal".to_owned()))
}

/// Puts one item a machine just made into its own fuel slot, up to [`recipes::FUEL_KEEP`]: a Burner
/// Drill on a Coal Deposit and a Tree Cutter keep themselves running.
pub(crate) fn keep_as_fuel(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    item: &str,
) -> bool {
    let Some(fuel_slot) = native_slots::slot_layout(block_id).and_then(|lay| lay.fuel) else {
        return false;
    };
    recipes::machine_fuel_ticks(block_id, item).is_some()
        && native_slots::read_slot(&*host, level, pos, fuel_slot)
            .is_none_or(|(held, count)| held == item && count < recipes::FUEL_KEEP)
        && native_slots::push_into_range(host, level, pos, fuel_slot..(fuel_slot + 1), item, 1) > 0
}

/// Machines that burn what they are given.
fn is_burner(block_id: &str) -> bool {
    matches!(
        block_id,
        "baf2:burner_drill"
            | "baf2:tree_cutter"
            | "baf2:crusher"
            | "baf2:smelter"
            | "baf2:alloy_kiln"
            | "baf2:generator"
    )
}

/// The machine at the end of the line of belts that starts at `start`. A Splitter, a Sorting Gate or
/// a Loader ends the line: no spare fuel goes past it.
fn machine_down_the_line(host: &dyn Host, level: LevelRef, start: [i32; 3]) -> Option<([i32; 3], String)> {
    let mut cur = start;
    for _ in 0..FUEL_LINE_REACH {
        let id = level.block(host, cur)?.id(host);
        if !matches!(
            id.as_str(),
            "baf2:conveyor_belt"
                | "baf2:fast_belt"
                | "baf2:express_belt"
                | "baf2:belt_lift"
                | "baf2:belt_drop"
                | "baf2:belt_tunnel"
        ) {
            return is_burner(&id).then_some((cur, id));
        }
        let facing = level.block_property(host, cur, "facing").unwrap_or_else(|| "east".to_owned());
        let next = next_belt_pos(host, level, cur, &id, &facing);
        if !border_guard::same_slot_xz(cur, next) {
            return None;
        }
        cur = next;
    }
    None
}

/// A burner without a Coupler that holds more than [`recipes::FUEL_KEEP`] fuel sends one on to the
/// next burner down the line, if that one runs low.
pub(crate) fn pass_spare_fuel(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    out: Option<[i32; 3]>,
) {
    let Some(out) = out else {
        return;
    };
    let Some(fuel_slot) = native_slots::slot_layout(block_id).and_then(|lay| lay.fuel) else {
        return;
    };
    let Some((fuel, count)) = native_slots::plain_slot(&*host, level, pos, fuel_slot) else {
        return;
    };
    if count <= recipes::FUEL_KEEP {
        return;
    }
    let Some((next, next_id)) = machine_down_the_line(&*host, level, out) else {
        return;
    };
    // A log is an ingredient for a Smelter: it would land with the ore and stop the line.
    let wanted = coupler_level_at(rt, next) == 0
        && recipes::machine_fuel_ticks(&next_id, &fuel).is_some()
        && recipes::processor_recipe(&next_id, &fuel, None, false, tier_at(rt, next)).is_none()
        && native_slots::read_fuel_slot(&*host, level, next, &next_id)
            .is_none_or(|(held, held_count)| held == fuel && held_count < recipes::FUEL_KEEP);
    if wanted {
        let _ = host.transaction(|host, _| {
            if !native_slots::write_slot(host, level, pos, fuel_slot, Some((&fuel, count - 1))) {
                return Err(());
            }
            emit_from_machine(host, level, rt, out, &fuel).then_some(()).ok_or(())
        });
    }
}

/// One operation a processor can start with what it holds.
struct MachineOp {
    out: (String, u32),
    base_ticks: u32,
    power_per_op: u32,
    takes: Vec<(String, u32)>,
}

/// What a processor makes from `input`: `(product, count, ticks, power per operation)`.
pub(crate) fn product_of(
    rt: &FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    input: &str,
    watered: bool,
    tick: u64,
) -> Option<(&'static str, u32, u32, u32)> {
    let target = match block_id {
        "baf2:synthesizer" => rt.persisted.synth_plants.get(&pos).map(String::as_str),
        _ => None,
    };
    let tier = tier_at(rt, pos);
    let mut made = recipes::processor_recipe(block_id, input, target, watered, tier)?;
    if block_id == "baf2:recycler" && input == "baf2:machine_parts" {
        let seed = rt.live.seeds.get(&pos).copied().unwrap_or_else(|| draw_seed(tick, pos, 0));
        (made.0, made.1) = recipes::recycler_roll_machine_parts(seed, tier, rt.live.coil_due.contains(&pos));
    }
    Some(made)
}

/// Why a processor that holds `input` does nothing with it, fuel and water aside.
pub(crate) fn idle_reason(
    rt: &FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    (input, held): (&str, u32),
    island_power: f64,
    has_room: impl Fn(&str, u32) -> bool,
) -> Option<String> {
    if classify_block(block_id) != BlockCategory::Processor {
        return None;
    }
    if block_id == "baf2:coolant_mixer" {
        if input != "baf2:biomass" {
            return Some("Needs Biomass. Cryo flows through pipes.".into());
        }
        return (island_power < 1.0).then(|| "No Island Power".into());
    }
    let Some((out, count, _, power_per_op)) = product_of(rt, pos, block_id, input, true, rt.tick) else {
        return Some("Can't process this item".into());
    };
    let need = recipes::processor_input_cost(block_id, input);
    if held < need {
        return Some(format!("Needs {need} of this item"));
    }
    if !has_room(out, count) {
        return Some("Output full".into());
    }
    (power_per_op > 0 && island_power < 1.0).then(|| "No Island Power".into())
}

/// The next operation of a processor, or None when it lacks an ingredient or room for the product.
fn next_op(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    tick: u64,
) -> Result<MachineOp, Activity> {
    let op = if block_id == "baf2:assembler" {
        let target = rt.persisted.assembler_targets.get(&pos).map(String::as_str);
        let target = target.unwrap_or(horizon_baf2_proto::ASSEMBLER_TARGETS[0]);
        let recipe = horizon_baf2_proto::BENCH_RECIPES.iter().find(|r| r.output_item == target).ok_or(Activity::NoInput)?;
        let ready = recipe
            .ingredients
            .iter()
            .all(|&(item, need)| native_slots::count_in_inputs(host, level, pos, block_id, item) >= need);
        ready.then(|| MachineOp {
            out: (recipe.output_item.to_owned(), recipe.output_count),
            base_ticks: 120,
            power_per_op: 48,
            takes: recipe.ingredients.iter().map(|&(item, need)| (item.to_owned(), need)).collect(),
        }).ok_or(Activity::NoInput)?
    } else {
        let (input, held) = native_slots::first_input_item(host, level, pos, block_id).ok_or(Activity::NoInput)?;
        let watered = rt.watered.contains(&pos);
        let (out, count, base_ticks, power_per_op) = product_of(rt, pos, block_id, &input, watered, tick).ok_or(Activity::NoInput)?;
        let need = recipes::processor_input_cost(block_id, &input);
        (held >= need).then(|| MachineOp {
            out: (out.to_owned(), count),
            base_ticks,
            power_per_op,
            takes: vec![(input, need)],
        }).ok_or(Activity::NoInput)?
    };
    native_slots::outputs_can_accept(host, level, pos, block_id, &op.out.0, op.out.1).then_some(op).ok_or(Activity::OutputFull)
}

/// Only a recipe with a possible bonus needs a draw. Reuse it even on a miss.
fn cycle_bonus(
    seed: &mut Option<u64>,
    block_id: &str,
    input: &str,
    draw: impl FnOnce() -> u64,
) -> Option<&'static str> {
    let (id, percent) = recipes::processor_bonus_drop(block_id, input)?;
    (recipes::percent_roll(*seed.get_or_insert_with(draw)) < percent).then_some(id)
}

/// Runs a processor (Crusher, Smelter, Press, Assembler, Recycler...) for one step. Returns the
/// power it drew, `island_power` being what the island holds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_processor(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    out: Option<[i32; 3]>,
    tick: u64,
    island_power: f64,
) -> (f64, Activity) {
    let coupler = coupler_level_at(rt, pos);
    let (speed, coupler_power) = recipes::coupler_divisor_and_power(coupler);
    let burns = coupler == 0 && matches!(block_id, "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln");

    flush_output(host, level, rt, pos, block_id, out);

    // Coal Shift-clicked into the input slot of a burner slides over to its fuel slot.
    if burns
        && let Some((item, count)) = native_slots::plain_slot(&*host, level, pos, 0)
        && matches!(item.as_str(), "minecraft:coal" | "minecraft:charcoal")
    {
        let _ = host.transaction(|host, _| {
            let moved = native_slots::push_into_range(host, level, pos, 1..2, &item, count);
            let left = count - moved;
            (moved > 0 && native_slots::write_slot(host, level, pos, 0, (left > 0).then_some((&item, left))))
                .then_some(())
                .ok_or(())
        });
    }

    // A draw is made once per operation, not once per step.
    if block_id == "baf2:recycler" {
        rt.live.seeds.entry(pos).or_insert_with(|| draw_seed(tick, pos, 0));
    }
    let first = match next_op(&*host, level, rt, pos, block_id, tick) {
        Ok(op) => op,
        Err(reason) => {
            rt.live.water_want.remove(&pos);
            return (0.0, reason);
        }
    };
    if matches!(block_id, "baf2:centrifuge" | "baf2:synthesizer") {
        rt.live.water_want.insert(pos, recipes::PROCESS_WATER_PER_S);
        if rt.live.water_short.contains(&pos) {
            return (0.0, Activity::NoInput);
        }
    }

    let paid = rt
        .persisted
        .machine_slots
        .get(&pos)
        .is_some_and(|m| m.progress >= first.base_ticks);
    let mut drawn = 0.0;
    if !paid && burns {
        if !burn_step(host, level, rt, pos, block_id) {
            return (0.0, Activity::NoInput);
        }
    } else if !paid {
        drawn = if coupler > 0 {
            coupler_power * 0.5
        } else {
            recipes::power_per_step(first.power_per_op, first.base_ticks)
        };
        if island_power < drawn {
            return (0.0, Activity::NoPower);
        }
    }

    if !paid {
        let m = rt.persisted.machine_slots.entry(pos).or_default();
        m.max_progress = first.base_ticks;
        m.progress += STEP_TICKS * speed;
    }
    // A Nova Coupler finishes two bars in one step.
    let mut op = Some(first);
    let mut rank = 0u32;
    let mut final_activity = Activity::Running;
    while let Some(cur) = op.take() {
        let m = rt.persisted.machine_slots.entry(pos).or_default();
        if m.progress < cur.base_ticks {
            break;
        }
        let input = cur.takes.first().map_or("", |(item, _)| item.as_str());
        let bonus = cycle_bonus(&mut m.cycle_seed, block_id, input, || draw_seed(tick, pos, rank + 1));
        if !native_slots::finish_cycle(host, level, pos, block_id, &cur.takes, (&cur.out.0, cur.out.1), bonus) {
            // Keep the paid progress and the draw. Retry without charging or rolling again.
            rt.dirty = true;
            return (drawn, Activity::OutputFull);
        }
        m.cycle_seed = None;
        m.progress -= cur.base_ticks;
        rank += 1;
        send_stock(
            host,
            level,
            rt,
            pos,
            block_id,
            out,
            Some(cur.out.1 + u32::from(bonus.is_some())),
        );
        if block_id == "baf2:synthesizer" {
            record_quest_event_at(rt, pos, QuestEvent::PlantSynthesized);
        }
        if block_id == "baf2:recycler" {
            rt.live.seeds.insert(pos, draw_seed(tick, pos, rank));
            if input == "baf2:machine_parts" {
                if cur.out.0 == "baf2:relay_coil" {
                    rt.live.coil_due.remove(&pos);
                } else {
                    rt.live.coil_due.insert(pos);
                }
            }
        }
        rt.dirty = true;
        match next_op(&*host, level, rt, pos, block_id, tick) {
            Ok(next) => op = Some(next),
            Err(reason) => {
                rt.persisted.machine_slots.entry(pos).or_default().progress = 0;
                final_activity = reason;
            }
        }
    }
    (drawn, final_activity)
}

/// Runs a drill for one step and returns the power it drew. A drill with a full output spends
/// neither fuel nor power. `always_on` is for the drill of the showcase island, which needs no fuel.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_drill(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    block_id: &str,
    out: Option<[i32; 3]>,
    island_power: f64,
    always_on: bool,
) -> (f64, Activity) {
    flush_output(host, level, rt, pos, block_id, out);
    let coupler = coupler_level_at(rt, pos);
    let burns = block_id == "baf2:burner_drill" && coupler == 0;
    if burns {
        pass_spare_fuel(host, level, rt, pos, block_id, out);
    }
    let below = level
        .block(&*host, [pos[0], pos[1] - 1, pos[2]])
        .map(|k| k.id(&*host))
        .unwrap_or_default();
    let Some(ore) = recipes::deposit_to_raw_ore(&below) else {
        return (0.0, Activity::NoInput);
    };
    if !native_slots::outputs_can_accept(&*host, level, pos, block_id, ore, 1) {
        return (0.0, Activity::OutputFull);
    }
    let (base_ticks, power_per_op) = recipes::drill_spec(block_id);
    let mut interval = base_ticks;
    let mut drawn = recipes::power_per_step(power_per_op, base_ticks);
    if burns {
        drawn = 0.0;
        if !burn_step(host, level, rt, pos, block_id) && !always_on {
            return (0.0, Activity::NoInput);
        }
    } else {
        // Couplers no longer fit a Burner Drill: one fitted before still runs it.
        if coupler > 0 {
            let (speed, coupler_power) = recipes::coupler_divisor_and_power(coupler);
            interval = (base_ticks / speed).max(STEP_TICKS);
            drawn = coupler_power * 0.5;
        }
        if island_power < drawn {
            return (0.0, Activity::NoPower);
        }
    }
    // Uranium comes up at the same pace under any drill.
    if below == "baf2:uranium_deposit" {
        interval = recipes::URANIUM_DRILL_TICKS;
    }
    if advance(rt, pos, interval, STEP_TICKS) && !(burns && keep_as_fuel(host, level, pos, block_id, ore)) {
        give_output(host, level, rt, pos, block_id, out, (ore, 1));
    }
    (drawn, Activity::Running)
}

/// Returns `true` when `pos` has unobstructed open sky vertically above it up to `ISLAND_BUILD_MAX_Y`
/// (`D-BETA-06`: Sky Tap must be open to the sky!).
pub(crate) fn has_open_sky(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let max_y = horizon_baf2_proto::ISLAND_BUILD_MAX_Y;
    for y in (pos[1] + 1)..=max_y {
        if let Some(k) = level.block(host, [pos[0], y, pos[2]]) {
            let id = k.id(host);
            if !matches!(
                id.as_str(),
                "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:glass" | "baf2:reactor_glass" | "baf2:uranium_glass"
            ) {
                return false;
            }
        }
    }
    true
}

/// True when nothing at all lies under `pos`, down to the bottom of the island's volume.
fn is_over_void(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    (horizon_baf2_proto::ISLAND_BUILD_MIN_Y..pos[1]).rev().all(|y| {
        level.block(host, [pos[0], y, pos[2]]).is_none_or(|kind| {
            matches!(
                kind.id(host).as_str(),
                "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
            )
        })
    })
}

/// Why a Sky Tap standing at `pos` cannot work there, or `None` when it can: it hangs over the
/// void, with the sky open above it.
pub(crate) fn sky_tap_misplaced(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&'static str> {
    if !is_over_void(host, level, pos) {
        Some("Place it over the void")
    } else if !has_open_sky(host, level, pos) {
        Some("Needs open sky above")
    } else {
        None
    }
}

/// Runs a Sky Tap for one step and returns the power it drew (`D-BETA-06`: flushes post-restart
/// output AND requires the void below and open sky above the block!).
pub(crate) fn run_sky_tap(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    out: Option<[i32; 3]>,
    tick: u64,
    island_power: f64,
) -> (f64, Activity) {
    const ID: &str = "baf2:sky_tap";
    flush_output(host, level, rt, pos, ID, out);
    if sky_tap_misplaced(&*host, level, pos).is_some() {
        return (0.0, Activity::NoInput);
    }
    let seed = *rt.live.seeds.entry(pos).or_insert_with(|| draw_seed(tick, pos, 0));
    let item = recipes::sky_tap_roll(seed, tier_at(rt, pos));
    let drawn = recipes::power_per_step(recipes::SKY_TAP_POWER_PER_OP, recipes::SKY_TAP_TICKS);
    if island_power < drawn {
        return (0.0, Activity::NoPower);
    }
    if !native_slots::outputs_can_accept(&*host, level, pos, ID, item, 1) {
        return (0.0, Activity::OutputFull);
    }
    if advance(rt, pos, recipes::SKY_TAP_TICKS, STEP_TICKS) {
        give_output(host, level, rt, pos, ID, out, (item, 1));
        rt.live.seeds.insert(pos, draw_seed(tick, pos, 1));
        rt.dirty = true;
    }
    (drawn, Activity::Running)
}

/// Moves a machine on by `ticks` in an operation of `base_ticks`. True when it ends.
pub(crate) fn advance(rt: &mut FactoryRuntime, pos: [i32; 3], base_ticks: u32, ticks: u32) -> bool {
    let m = rt.persisted.machine_slots.entry(pos).or_default();
    m.max_progress = base_ticks;
    m.progress += ticks;
    let done = m.progress >= base_ticks;
    if done {
        m.progress = 0;
    }
    done
}

/// Runs a Condenser or a Water Pump for one step: it draws power only while somebody needs its
/// water, and none at all on a Reactor's line, so that a cold island can start one.
pub(crate) fn run_water_maker(rt: &mut FactoryRuntime, pos: [i32; 3], island_power: f64) -> (f64, Activity) {
    let (speed, _) = recipes::coupler_divisor_and_power(coupler_level_at(rt, pos));
    let drawn = f64::from(horizon_baf2_proto::WATER_MAKER_POWER) * 0.5 * f64::from(speed);
    if !rt.live.makers_busy.contains(&pos) {
        rt.live.makers_unpowered.remove(&pos);
        let activity = if !rt.watered.contains(&pos) {
            Activity::NoInput
        } else if rt.fluid_state.get(&pos).is_some_and(|line| rt.live.reactor_lines.contains(&line.network_id)) {
            Activity::Running
        } else {
            Activity::Idle
        };
        (0.0, activity)
    } else if island_power < drawn {
        rt.live.makers_unpowered.insert(pos);
        (0.0, Activity::NoPower)
    } else {
        rt.live.makers_unpowered.remove(&pos);
        (drawn, Activity::Running)
    }
}

/// Runs a Coolant Mixer for one step and returns the power it drew. The Cryo itself flows out of
/// the fluid networks, once a second, as long as the Mixer is running.
pub(crate) fn run_coolant_mixer(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    island_power: f64,
) -> (f64, Activity) {
    const ID: &str = "baf2:coolant_mixer";
    let (speed, _) = recipes::coupler_divisor_and_power(coupler_level_at(rt, pos));
    let output_blocked = rt.live.mixers_blocked.contains(&pos);
    let ready = !output_blocked
        && rt.watered.contains(&pos)
        && native_slots::count_in_inputs(&*host, level, pos, ID, "baf2:biomass") > 0;
    if !ready {
        rt.live.water_want.remove(&pos);
        rt.live.mixers_running.remove(&pos);
        return (0.0, if output_blocked { Activity::OutputFull } else { Activity::NoInput });
    }
    rt.live.water_want.insert(pos, recipes::MIXER_WATER_PER_S * speed);
    let drawn = recipes::MIXER_POWER_PER_S * 0.5 * f64::from(speed);
    if rt.live.water_short.contains(&pos) || island_power < drawn {
        rt.live.mixers_running.remove(&pos);
        return (0.0, if rt.live.water_short.contains(&pos) { Activity::NoInput } else { Activity::NoPower });
    }
    rt.live.mixers_running.insert(pos);
    if advance(rt, pos, recipes::MIXER_OP_TICKS, STEP_TICKS * speed) {
        if !native_slots::consume_from_inputs(host, level, pos, ID, "baf2:biomass", 1) {
            rt.live.mixers_running.remove(&pos);
            let m = rt.persisted.machine_slots.entry(pos).or_default();
            m.progress = m
                .progress
                .saturating_add(recipes::MIXER_OP_TICKS)
                .saturating_sub(STEP_TICKS * speed);
            return (0.0, Activity::NoInput);
        }
        rt.dirty = true;
    }
    (drawn, Activity::Running)
}

/// The block in front of a machine, when it is on the same island.
pub(crate) fn front_of(pos: [i32; 3], facing: &str) -> Option<[i32; 3]> {
    let d = facing_delta(facing);
    let out = [pos[0] + d[0], pos[1], pos[2] + d[2]];
    border_guard::same_slot_xz(pos, out).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_machines_load_and_blocked_bonus_draws_survive_reload() {
        let old = serde_json::to_string(&crate::MachineSlots::default()).unwrap();
        assert!(!old.contains("cycle_seed"));
        for machine in ["baf2:crusher", "baf2:shatter_mill"] {
            for input in ["minecraft:raw_copper", "minecraft:raw_iron"] {
                let (extra, percent) = recipes::processor_bonus_drop(machine, input).unwrap();
                for wins in [true, false] {
                    let mut slots: crate::MachineSlots = serde_json::from_str(&old).unwrap();
                    let seed = (0..10000)
                        .find(|&n| (recipes::percent_roll(n) < percent) == wins)
                        .unwrap();
                    let bonus = cycle_bonus(&mut slots.cycle_seed, machine, input, || seed);
                    assert_eq!(bonus, wins.then_some(extra));
                    slots.progress = 120;
                    let encoded = serde_json::to_vec(&slots).unwrap();
                    let mut restored: crate::MachineSlots = serde_json::from_slice(&encoded).unwrap();
                    assert_eq!(restored.progress, 120);
                    assert_eq!(
                        cycle_bonus(&mut restored.cycle_seed, machine, input, || panic!("reroll")),
                        bonus
                    );
                }
            }
        }
    }

    #[test]
    fn water_source_demand_power_and_reactor_drive_the_same_visual_as_the_draw() {
        let pos = [3, 64, 4];
        let mut rt = FactoryRuntime::default();
        assert_eq!(run_water_maker(&mut rt, pos, 100.0), (0.0, Activity::NoInput));
        rt.watered.insert(pos);
        assert_eq!(run_water_maker(&mut rt, pos, 0.0), (0.0, Activity::Idle));
        rt.live.makers_busy.insert(pos);
        for (lvl, step) in [(0, 15.0), (1, 30.0), (2, 60.0), (3, 120.0)] {
            rt.persisted.coupler_levels.insert(pos, lvl);
            assert_eq!(run_water_maker(&mut rt, pos, step - 1.0), (0.0, Activity::NoPower));
            assert!(rt.live.makers_unpowered.contains(&pos));
            assert_eq!(run_water_maker(&mut rt, pos, step), (step, Activity::Running));
            assert!(!rt.live.makers_unpowered.contains(&pos));
        }
        rt.live.makers_busy.clear();
        rt.live.reactor_lines.insert(10);
        rt.fluid_state.insert(pos, crate::FluidNodeInfo { network_id: 10, ..Default::default() });
        assert_eq!(run_water_maker(&mut rt, pos, 0.0), (0.0, Activity::Running));
    }

    #[test]
    fn solar_panels_give_half_at_night() {
        assert!(!is_night(6_000));
        assert!(is_night(18_000));
        assert!(!is_night(24_000 * 3 + 23_500));
        assert!(is_night(24_000 * 3 + 13_000));
        assert_eq!(solar_power_per_s(false), 4);
        assert_eq!(solar_power_per_s(true), 2);
    }

    #[test]
    fn a_loader_against_an_output_carries_its_products_away() {
        // The machine stands to the west and hands its products over to the east.
        let turn = |facing, takers: &[&str]| loader_turn(facing, |side| side == "west", |side| takers.contains(&side));
        assert_eq!(turn("east", &[]), None, "already the right way round");
        assert_eq!(turn("west", &[]), Some("east"), "it pushed back into the machine");
        assert_eq!(turn("west", &["south"]), Some("south"), "towards what takes the products");
        assert_eq!(turn("north", &["east"]), Some("east"));
        assert_eq!(turn("south", &["south", "east"]), None, "a corner chosen on purpose stays");
        // No machine around: a Loader keeps the way it was put down.
        assert_eq!(loader_turn("west", |_| false, |_| true), None);
        // Between two machines that feed each other, it carries from the first to the second.
        let both = loader_turn("west", |side| side == "west", |side| side == "west" || side == "east");
        assert_eq!(both, Some("east"));
    }

    #[test]
    fn a_fire_put_out_gives_its_fuel_back() {
        let pos = [3, 65, 3];
        let mut rt = FactoryRuntime::default();
        assert_eq!(put_out_fire(&mut rt, pos), None, "no machine");
        rt.persisted.machine_slots.entry(pos).or_default().burn_ticks = 40;
        rt.live.burning.insert(pos, "minecraft:oak_log".to_owned());
        assert_eq!(put_out_fire(&mut rt, pos).as_deref(), Some("minecraft:oak_log"));
        assert_eq!(rt.persisted.machine_slots[&pos].burn_ticks, 0);
        assert_eq!(put_out_fire(&mut rt, pos), None, "only once");
        // After a restart, what is left of the fire tells Coal from a log.
        let log = recipes::burner_fuel_ticks("minecraft:oak_log").unwrap();
        rt.persisted.machine_slots.get_mut(&pos).unwrap().burn_ticks = log + 10;
        assert_eq!(put_out_fire(&mut rt, pos).as_deref(), Some("minecraft:coal"));
        rt.persisted.machine_slots.get_mut(&pos).unwrap().burn_ticks = log;
        assert_eq!(put_out_fire(&mut rt, pos), None);
    }

    #[test]
    fn a_condenser_feeds_three_centrifuges_and_no_fourth() {
        let machines: Vec<([i32; 3], u32, u32)> =
            (0..4).map(|x| ([x, 64, 0], 1, recipes::PROCESS_WATER_PER_S)).collect();
        let (used, short) = share_water(&HashMap::from([(1, 6)]), &machines);
        assert_eq!(used[&1], 6);
        assert_eq!(short, HashSet::from([[3, 64, 0]]));
        // One Coolant Mixer takes what two Condensers make.
        let mixer = [([0, 64, 0], 1, recipes::MIXER_WATER_PER_S)];
        assert!(share_water(&HashMap::from([(1, 6)]), &mixer).1.contains(&[0, 64, 0]));
        assert!(share_water(&HashMap::from([(1, 12)]), &mixer).1.is_empty());
        // Another network's water is out of reach.
        assert!(share_water(&HashMap::from([(2, 60)]), &mixer).1.contains(&[0, 64, 0]));
    }

    #[test]
    fn a_machine_says_why_it_waits() {
        let rt = FactoryRuntime::default();
        let why = |machine, input, power, room| {
            let held = if input == "minecraft:oak_log" { 1 } else { recipes::processor_input_cost(machine, input) };
            idle_reason(&rt, [0, 65, 0], machine, (input, held), power, |_, _| room).unwrap_or_default()
        };
        assert_eq!(why("baf2:recycler", "minecraft:stone", 50.0, true), "Can't process this item");
        assert_eq!(why("baf2:smelter", "minecraft:oak_log", 0.0, true), "Needs 4 of this item");
        assert_eq!(why("baf2:recycler", "baf2:machine_parts", 50.0, false), "Output full");
        assert_eq!(why("baf2:recycler", "baf2:machine_parts", 0.0, true), "No Island Power");
        assert_eq!(why("baf2:smelter", "minecraft:raw_iron", 0.0, true), "", "burns its own fuel");
        for (machine, input) in [
            ("baf2:recycler", "baf2:machine_parts"),
            // Without water these wait for it, they do not refuse what they hold.
            ("baf2:centrifuge", "baf2:uranium_grit"),
            ("baf2:synthesizer", "baf2:biomass"),
        ] {
            assert_eq!(why(machine, input, 50.0, true), "", "{machine} {input}");
        }
        assert_eq!(why("baf2:coolant_mixer", "baf2:biomass", 50.0, false), "", "makes no item");
        assert_eq!(why("baf2:coolant_mixer", "baf2:cryo_cell", 50.0, false), "Needs Biomass. Cryo flows through pipes.");
        assert_eq!(why("baf2:coolant_mixer", "baf2:biomass", 0.0, false), "No Island Power");
        // Not processors: their slots hold a cage, a product's parts, stock.
        for (block, item) in [
            ("baf2:mob_farm", "baf2:caged_cow"),
            ("baf2:assembler", "minecraft:iron_ingot"),
            ("baf2:silo", "minecraft:stone"),
        ] {
            assert_eq!(why(block, item, 0.0, false), "", "{block}");
        }
    }

    #[test]
    fn draws_differ_between_machines_ticks_and_ranks() {
        let a = draw_seed(100, [1, 64, 2], 0);
        assert_ne!(a, draw_seed(110, [1, 64, 2], 0));
        assert_ne!(a, draw_seed(100, [2, 64, 1], 0));
        assert_ne!(a, draw_seed(100, [1, 64, 2], 1));
        let hits = (0..10_000).filter(|&t| recipes::percent_roll(draw_seed(t * 10, [-7, 65, 30], 1)) < 5).count();
        assert!((400..=600).contains(&hits), "a 5 percent bonus fell {hits} times in 10,000");
    }
}
