//! Native Horizon `BlockEntity::Mod` container slot bridge for all 21 slot-bearing Minefactory machines.
//!
//! ZERO fake `menu_clicked` hacks! Every slot-bearing machine block declares `"menu": "baf2:m_..."`
//! in `baf2.hmod` v5.0.0 so Horizon creates a real persistent `BlockEntity` container with native
//! drag-and-drop, carried cursor stack, drag-split, right-click half-stack, hotbar 1-9 swap,
//! take-only `results` slots, and drop-on-break.

use mod_api::{BlockEntityRef, BlockUpdateFlags, Host, HostTransaction, ItemStack, LevelRef, ServerHost};
use std::ops::Range;

/// Exact native slot layout matching `baf2.hmod` v5.0.0 `data/baf2/horizon/menu/m_*.json`.
#[derive(Clone, Debug)]
pub struct MachineSlotLayout {
    pub inputs: Range<u32>,
    pub fuel: Option<u32>,
    pub outputs: Range<u32>,
    pub total: u32,
}

pub fn slot_layout(block_id: &str) -> Option<MachineSlotLayout> {
    match block_id {
        "baf2:smelter" | "baf2:crusher" | "baf2:alloy_kiln" => Some(MachineSlotLayout {
            inputs: 0..1,
            fuel: Some(1),
            outputs: 2..5,
            total: 5,
        }),
        "baf2:wire_mill"
        | "baf2:press"
        | "baf2:shatter_mill"
        | "baf2:crystal_vat"
        | "baf2:recycler"
        | "baf2:centrifuge"
        | "baf2:synthesizer"
        | "baf2:crop_harvester" => Some(MachineSlotLayout {
            inputs: 0..1,
            fuel: None,
            outputs: 1..4,
            total: 4,
        }),
        "baf2:assembler" => Some(MachineSlotLayout {
            inputs: 0..4,
            fuel: None,
            outputs: 4..7,
            total: 7,
        }),
        "baf2:mob_farm" => Some(MachineSlotLayout {
            inputs: 0..1,
            fuel: None,
            outputs: 1..7,
            total: 7,
        }),
        "baf2:electric_drill" | "baf2:deep_drill" | "baf2:sky_tap" => Some(MachineSlotLayout {
            inputs: 0..0,
            fuel: None,
            outputs: 0..3,
            total: 3,
        }),
        "baf2:burner_drill" | "baf2:tree_cutter" => Some(MachineSlotLayout {
            inputs: 0..0,
            fuel: Some(0),
            outputs: 1..4,
            total: 4,
        }),
        "baf2:generator" | "baf2:volt_engine" => Some(MachineSlotLayout {
            inputs: 0..0,
            fuel: Some(0),
            outputs: 0..0,
            total: 1,
        }),
        "baf2:coolant_mixer" => Some(MachineSlotLayout {
            inputs: 0..1,
            fuel: None,
            outputs: 0..0,
            total: 1,
        }),
        _ => None,
    }
}

/// Queries the authoritative item stack limit from Horizon (`host.max_stack_size`), defaulting to 64.
pub fn item_max_stack_size(host: &dyn Host, id: &str) -> u32 {
    let Some(ident) = crate::parse_id(id) else {
        return 64;
    };
    let Some(key) = host.item_key(&ident) else {
        return 64;
    };
    host.max_stack_size(key).unwrap_or(64).clamp(1, 64)
}

fn make_stack(host: &dyn Host, id: &str, count: u32) -> Option<ItemStack> {
    if count == 0 {
        return None;
    }
    let ident = crate::parse_id(id)?;
    let key = host.item_key(&ident)?;
    let limit = host.max_stack_size(key).unwrap_or(64).clamp(1, 64);
    (count <= limit).then(|| ItemStack::new(key, count)).flatten()
}

pub fn be_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<BlockEntityRef> {
    host.block_entity(level, pos)
}

/// Guarantees that a slot-bearing machine block at `pos` has BOTH:
/// 1. A live persistent `BlockEntity::Mod` (auto-healing legacy/unmigrated blocks by cycling state), AND
/// 2. Its backing `items` vector pre-allocated to `layout.total` so Horizon's `Slots::read`/`Slots::write`
///    NEVER sees a zero-length slice on newly placed empty machines!
pub fn ensure_machine_block_entity_ready(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
) -> Option<BlockEntityRef> {
    let lay = slot_layout(block_id)?;
    if host.block_entity(level, pos).is_none() {
        // Auto-heal: re-place the exact blockstate (preserving facing/properties) so Horizon instantiates ModBlockEntity.
        let cur_facing = level.block_property(&*host, pos, "facing");
        let activity = level.block_property(&*host, pos, "activity");
        let state_str = match (cur_facing, activity) {
            (Some(f), Some(a)) => format!("{block_id}[activity={a},facing={f}]"),
            (Some(f), None) => format!("{block_id}[facing={f}]"),
            (None, Some(a)) => format!("{block_id}[activity={a}]"),
            _ => block_id.to_owned(),
        };
        if let Some(air) = host.block_state_id("minecraft:air")
            && let Some(st) = host
                .block_state_id(&state_str)
                .or_else(|| host.block_state_id(block_id))
        {
            let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
            let _ = level.set_block(host, pos, air, flags);
            let _ = level.set_block(host, pos, st, flags);
        }
    }
    let be = host.block_entity(level, pos)?;
    if lay.total > 0 {
        let last = lay.total - 1;
        // If last slot is empty, write a transient stack & clear it in one transaction so Horizon
        // executes `items.resize(slots, None)` permanently while leaving all slots clean!
        if matches!(be.item_slot(&*host, last), Ok(None))
            && let Some(dummy) = make_stack(&*host, "minecraft:stone", 1)
        {
            let _ = host.transaction(|host, tx| {
                let _ = be.set_item_slot(host, tx, last, Some(dummy));
                let _ = be.set_item_slot(host, tx, last, None);
                Ok::<_, ()>(())
            });
            let _ = be.set_changed(host);
        }
    }
    Some(be)
}

pub fn read_slot(host: &dyn Host, level: LevelRef, pos: [i32; 3], slot: u32) -> Option<(String, u32)> {
    let be = be_at(host, level, pos)?;
    let stack = be.item_slot(host, slot).ok()??;
    let cnt = stack.count();
    if cnt == 0 {
        return None;
    }
    Some((stack.item().id(host), cnt))
}

pub fn write_slot(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    slot: u32,
    val: Option<(&str, u32)>,
) -> bool {
    let Some(be) = be_at(&*host, level, pos) else {
        return false;
    };
    // P0-18: Reject unknown item IDs or zero counts instead of silently wiping the slot to `None`!
    let stack = match val {
        None => None,
        Some((id, cnt)) => match make_stack(&*host, id, cnt) {
            Some(s) => Some(s),
            None => return false,
        },
    };
    write_stack(host, be, slot, stack)
}

/// A recipe only consumes part of an input. Keep the original component patch
/// on the remainder, including custom names, enchantments and container data.
pub(crate) fn write_stack(
    host: &mut dyn ServerHost,
    be: BlockEntityRef,
    slot: u32,
    stack: Option<ItemStack>,
) -> bool {
    let ok = host
        .transaction(|host, tx| {
            be.set_item_slot(host, tx, slot, stack)
                .map_err(|_| ())?
                .then_some(())
                .ok_or(())
        })
        .is_ok();
    if ok {
        let _ = be.set_changed(host);
    }
    ok
}

/// Only plain stacks may be routed to a destination that stores just an item ID.
pub(crate) fn plain_slot(host: &dyn Host, level: LevelRef, pos: [i32; 3], slot: u32) -> Option<(String, u32)> {
    let stack = be_at(host, level, pos)?.item_slot(host, slot).ok()??;
    crate::belts::can_transport(&stack).then(|| (stack.item().id(host), stack.count()))
}

/// Return whole stacks through the engine, which also handles inventory overflow.
/// Both slot writes and player credits share the caller's storage transaction.
pub(crate) fn refund_slots(
    host: &mut dyn ServerHost,
    level: LevelRef,
    player: mod_api::PlayerRef,
    pos: [i32; 3],
    slots: Range<u32>,
) -> Result<(), ()> {
    let be = be_at(&*host, level, pos).ok_or(())?;
    host.transaction(|host, tx| {
        for slot in slots {
            if let Some(stack) = be.item_slot(&*host, slot).map_err(|_| ())? {
                if !be.set_item_slot(host, tx, slot, None).map_err(|_| ())? {
                    return Err(());
                }
                player.give_stack(host, stack).map_err(|_| ())?;
            }
        }
        Ok(())
    })?;
    let _ = be.set_changed(host);
    Ok(())
}

/// Inserts up to `count` of `item_id` across a range of slots, merging matching stacks first.
/// Returns the number of items actually inserted.
pub fn push_into_range(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    range: Range<u32>,
    item_id: &str,
    mut count: u32,
) -> u32 {
    if count == 0 {
        return 0;
    }
    let Some(be) = be_at(&*host, level, pos) else {
        return 0;
    };
    let max_stack = item_max_stack_size(&*host, item_id);
    let mut inserted = 0u32;
    // Pass 1: merge into existing matching stacks respecting real `max_stack_size` (`P0-18`)
    for s in range.clone() {
        if count == 0 {
            break;
        }
        if let Ok(Some(cur)) = be.item_slot(&*host, s)
            && crate::belts::can_transport(&cur)
            && cur.item().id(&*host) == item_id
            && cur.count() < max_stack
        {
            let room = max_stack - cur.count();
            let add = room.min(count);
            let new_cnt = cur.count() + add;
            if write_slot(host, level, pos, s, Some((item_id, new_cnt))) {
                count -= add;
                inserted += add;
            }
        }
    }
    // Pass 2: fill empty slots respecting real `max_stack_size`
    for s in range {
        if count == 0 {
            break;
        }
        if matches!(be.item_slot(&*host, s), Ok(None)) {
            let add = count.min(max_stack);
            if write_slot(host, level, pos, s, Some((item_id, add))) {
                count -= add;
                inserted += add;
            }
        }
    }
    inserted
}

/// Pushes produced output into the machine's real native take-only output slots (`3` or `6`).
pub fn try_push_output(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    item_id: &str,
    count: u32,
) -> u32 {
    let Some(lay) = slot_layout(block_id) else {
        return 0;
    };
    if lay.outputs.is_empty() {
        return 0;
    }
    push_into_range(host, level, pos, lay.outputs, item_id, count)
}

/// Native slot writes journal into the enclosing Horizon transaction. Demand the exact
/// counts, including the bonus, before committing any changes to the block entity.
pub(crate) fn finish_cycle(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    takes: &[(String, u32)],
    product: (&str, u32),
    bonus: Option<&str>,
) -> bool {
    host.transaction(|host, _| {
        for (item, count) in takes {
            if !consume_from_inputs(host, level, pos, block_id, item, *count) {
                return Err(());
            }
        }
        let (item, count) = product;
        if count == 0 || try_push_output(host, level, pos, block_id, item, count) != count {
            return Err(());
        }
        if let Some(extra) = bonus
            && try_push_output(host, level, pos, block_id, extra, 1) != 1
        {
            return Err(());
        }
        Ok(())
    })
    .is_ok()
}

/// Checks if the machine's output slots can accept at least `count` of `item_id`.
pub fn outputs_can_accept(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    item_id: &str,
    count: u32,
) -> bool {
    let Some(lay) = slot_layout(block_id) else {
        return false;
    };
    if lay.outputs.is_empty() {
        return true;
    }
    let Some(be) = be_at(host, level, pos) else {
        return false;
    };
    let max_stack = item_max_stack_size(host, item_id);
    let mut room = 0u32;
    for s in lay.outputs {
        match be.item_slot(host, s) {
            Ok(None) => room += max_stack,
            Ok(Some(st)) if crate::belts::can_transport(&st) && st.item().id(host) == item_id => {
                room += max_stack.saturating_sub(st.count())
            }
            _ => {}
        }
        if room >= count {
            return true;
        }
    }
    false
}

/// Extracts 1 item from the machine's first non-empty output slot (for Belts & Belt Loaders).
pub fn try_pull_one_output(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
) -> Option<String> {
    let lay = slot_layout(block_id)?;
    let be = be_at(&*host, level, pos)?;
    for s in lay.outputs {
        if let Ok(Some(st)) = be.item_slot(&*host, s)
            && st.count() > 0
        {
            if !crate::belts::can_transport(&st) {
                return None;
            }
            let iid = st.item().id(&*host);
            let next = st.count() - 1;
            let ok = if next == 0 {
                write_slot(host, level, pos, s, None)
            } else {
                write_slot(host, level, pos, s, Some((&iid, next)))
            };
            return ok.then_some(iid);
        }
    }
    None
}

/// Peeks the first non-empty output item without modifying slots (zero-loss Loader peek).
pub fn peek_first_output(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
) -> Option<(String, u32)> {
    let lay = slot_layout(block_id)?;
    let be = be_at(host, level, pos)?;
    let mut total = 0u32;
    let mut first_id: Option<String> = None;
    for s in lay.outputs {
        if let Ok(Some(st)) = be.item_slot(host, s)
            && st.count() > 0
        {
            let iid = st.item().id(host);
            if first_id.is_none() {
                first_id = Some(iid);
            }
            total += st.count();
        }
    }
    first_id.map(|id| (id, total))
}

/// Inserts an incoming belt/loader item into the machine's native Fuel or Input slot(s). `target` is
/// what the machine was set to make, `tier` the Core tier of its island.
#[allow(clippy::too_many_arguments)]
pub fn try_insert_belt_item(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    item_id: &str,
    electrified: bool,
    target: Option<&str>,
    water_connected: bool,
    tier: u32,
) -> bool {
    let Some(lay) = slot_layout(block_id) else {
        return false;
    };
    // 1. Generator / Volt Engine / Burner Drill / Tree Cutter: fuel-only routing
    if matches!(
        block_id,
        "baf2:generator" | "baf2:volt_engine" | "baf2:burner_drill" | "baf2:tree_cutter"
    ) {
        let valid_fuel = crate::recipes::machine_fuel_ticks(block_id, item_id).is_some();
        if valid_fuel && let Some(fs) = lay.fuel {
            return push_into_range(host, level, pos, fs..(fs + 1), item_id, 1) > 0;
        }
        return false;
    }
    // 2. Mob Farm: accept Caged Mob or Spawner Block in slot 0
    if block_id == "baf2:mob_farm" {
        if crate::recipes::mob_name_for_cage_item(item_id).is_some() {
            return push_into_range(host, level, pos, 0..1, item_id, 1) > 0;
        }
        return false;
    }
    // 3. Crop Harvester: accept Fertiliser in slot 0
    if block_id == "baf2:crop_harvester" {
        if item_id == "baf2:fertiliser" {
            return push_into_range(host, level, pos, 0..1, item_id, 1) > 0;
        }
        return false;
    }
    // 4. Burner processors (Smelter, Crusher, Alloy Kiln): accept fuel if NOT electrified & valid fuel
    if !electrified
        && let Some(fs) = lay.fuel
        && matches!(item_id, "minecraft:coal" | "minecraft:charcoal")
        && crate::recipes::processor_recipe(block_id, item_id, target, water_connected, tier)
            .is_none()
    {
        return push_into_range(host, level, pos, fs..(fs + 1), item_id, 1) > 0;
    }
    // 5. Assembler 2x2 per-ingredient slot reservation (`P0-10`):
    // Reserve dedicated input slot(s) per distinct ingredient of the Assembler's target recipe
    // (defaulting untaught Assemblers to `ASSEMBLER_TARGETS[0]` identically to `machine_ops.rs`)
    // so a fast belt of one ingredient can NEVER fill all 4 input slots and deadlock the recipe!
    if block_id == "baf2:assembler" {
        let eff_target = target.unwrap_or(horizon_baf2_proto::ASSEMBLER_TARGETS[0]);
        if let Some(slot_range) = assembler_reserved_slot_range(eff_target, item_id, lay.inputs.clone()) {
            return push_into_range(host, level, pos, slot_range, item_id, 1) > 0;
        }
        return false;
    }
    if block_id == "baf2:coolant_mixer" {
        return water_connected && item_id == "baf2:biomass"
            && push_into_range(host, level, pos, lay.inputs, item_id, 1) > 0;
    }
    // 5b. Generic recipe input routing
    if !lay.inputs.is_empty()
        && crate::recipes::processor_recipe(block_id, item_id, target, water_connected, tier)
            .is_some()
    {
        return push_into_range(host, level, pos, lay.inputs, item_id, 1) > 0;
    }
    // 6. Fallback: if Coal/Charcoal on non-electrified burner and input rejected it, route to Fuel
    if !electrified
        && let Some(fs) = lay.fuel
        && crate::recipes::machine_fuel_ticks(block_id, item_id).is_some()
    {
        return push_into_range(host, level, pos, fs..(fs + 1), item_id, 1) > 0;
    }
    false
}

/// Counts total items of `item_id` across the machine's input slots.
pub fn count_in_inputs(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    item_id: &str,
) -> u32 {
    let Some(lay) = slot_layout(block_id) else {
        return 0;
    };
    let Some(be) = be_at(host, level, pos) else {
        return 0;
    };
    let mut sum = 0u32;
    for s in lay.inputs {
        if let Ok(Some(st)) = be.item_slot(host, s)
            && st.item().id(host) == item_id
        {
            sum += st.count();
        }
    }
    sum
}

/// Returns `(first_input_item_id, total_count_of_that_item_in_inputs)`.
pub fn first_input_item(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
) -> Option<(String, u32)> {
    let lay = slot_layout(block_id)?;
    let be = be_at(host, level, pos)?;
    for s in lay.inputs.clone() {
        if let Ok(Some(st)) = be.item_slot(host, s)
            && st.count() > 0
        {
            let iid = st.item().id(host);
            let total = count_in_inputs(host, level, pos, block_id, &iid);
            return Some((iid, total));
        }
    }
    None
}

/// Consumes `needed` of `item_id` across the machine's input slots. Returns `true` if satisfied.
pub fn consume_from_inputs(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
    item_id: &str,
    mut needed: u32,
) -> bool {
    if count_in_inputs(&*host, level, pos, block_id, item_id) < needed {
        return false;
    }
    let Some(lay) = slot_layout(block_id) else {
        return false;
    };
    let Some(be) = be_at(&*host, level, pos) else {
        return false;
    };
    for s in lay.inputs {
        if needed == 0 {
            break;
        }
        if let Ok(Some(stack)) = be.item_slot(&*host, s)
            && stack.item().id(&*host) == item_id
        {
            let take = stack.count().min(needed);
            if !write_stack(host, be, s, stack.shrink(take)) {
                return false;
            }
            needed -= take;
        }
    }
    needed == 0
}

/// Consumes 1 fuel unit from the machine's native Fuel slot (returns `(fuel_id, burn_ticks,
/// power_per_s)`), or None when this machine does not burn it (`recipes::machine_fuel_ticks`).
pub fn consume_one_fuel(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
) -> Option<(String, u32, f64)> {
    let lay = slot_layout(block_id)?;
    let fs = lay.fuel?;
    let be = be_at(&*host, level, pos)?;
    let stack = be.item_slot(&*host, fs).ok()??;
    let fid = stack.item().id(&*host);
    let ticks = crate::recipes::machine_fuel_ticks(block_id, &fid)?;
    let pwr = crate::recipes::fuel_ticks_for_item(&fid).map_or(0.0, |(_, p)| p);
    if !write_stack(host, be, fs, stack.shrink(1)) {
        return None;
    }
    Some((fid, ticks, pwr))
}

/// Reads the native Fuel slot summary `(fuel_item, count)`.
pub fn read_fuel_slot(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    block_id: &str,
) -> Option<(String, u32)> {
    let lay = slot_layout(block_id)?;
    let fs = lay.fuel?;
    read_slot(host, level, pos, fs)
}

/// Reads all non-empty items in a BlockEntity so we can check if any output slots are completely full.
pub fn all_outputs_full(host: &dyn Host, level: LevelRef, pos: [i32; 3], block_id: &str) -> bool {
    let Some(lay) = slot_layout(block_id) else {
        return false;
    };
    if lay.outputs.is_empty() {
        return false;
    }
    let Some(be) = be_at(host, level, pos) else {
        return false;
    };
    for s in lay.outputs {
        match be.item_slot(host, s) {
            Ok(None) => return false,
            Ok(Some(st)) if st.count() < item_max_stack_size(host, &st.item().id(host)) => {
                return false;
            }
            _ => {}
        }
    }
    true
}

/// Maps an incoming ingredient for `baf2:assembler` to its dedicated input slot range inside the
/// 2x2 grid (`inputs = 0..4`), preventing any fast belt ingredient from filling all 4 slots and
/// deadlocking a multi-ingredient recipe (`P0-10`).
pub(crate) fn assembler_reserved_slot_range(
    target_item: &str,
    item_id: &str,
    inputs: Range<u32>,
) -> Option<Range<u32>> {
    let rec = horizon_baf2_proto::BENCH_RECIPES
        .iter()
        .find(|r| r.output_item == target_item)?;
    let num_ings = rec.ingredients.len();
    if num_ings == 0 || inputs.is_empty() {
        return None;
    }
    let ing_idx = rec
        .ingredients
        .iter()
        .position(|&(ing, _)| ing == item_id)?;
    let start = inputs.start;
    let total_slots = (inputs.end - inputs.start) as usize;
    if num_ings == 1 || total_slots <= 1 {
        return Some(inputs);
    }
    if num_ings == 2 && total_slots >= 4 {
        let s = start + (ing_idx as u32) * 2;
        return Some(s..(s + 2).min(inputs.end));
    }
    let slot = start + (ing_idx.min(total_slots - 1) as u32);
    Some(slot..(slot + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembler_reserves_disjoint_input_slots_for_every_multi_ingredient_target() {
        for &target in horizon_baf2_proto::ASSEMBLER_TARGETS {
            let rec = horizon_baf2_proto::BENCH_RECIPES
                .iter()
                .find(|r| r.output_item == target)
                .unwrap_or_else(|| panic!("missing recipe for assembler target {target}"));
            let mut seen_slots = std::collections::HashSet::new();
            for &(ing, _) in rec.ingredients {
                let range = assembler_reserved_slot_range(target, ing, 0..4)
                    .unwrap_or_else(|| panic!("ingredient {ing} rejected for {target}"));
                assert!(!range.is_empty());
                assert!(range.end <= 4);
                for s in range {
                    assert!(
                        seen_slots.insert(s),
                        "overlapping slot {s} for {target} ingredient {ing}"
                    );
                }
            }
            assert!(
                assembler_reserved_slot_range(target, "minecraft:bedrock", 0..4).is_none(),
                "non-ingredient must be rejected for {target}"
            );
        }
    }
}
