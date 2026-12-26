//! What a player wears and holds: tools wear out the same everywhere, and the full Nova set sees
//! in the dark.
//!
//! The engine wears a tool when the block it digs goes. A deposit and the blocks of the Wild stay
//! where they are, so the same pickaxe wore out on the stone of an island and never on a deposit.
//! One rule instead: a dig that gives something wears the tool, whether the block goes or stays
//! ([`wear_tool`]), and a dig the game refuses costs nothing. Weapons and armour are the engine's.
//!
//! Belts, silos and trades know an item by its name alone, and would hand a worn tool back as good
//! as new: they take none ([`is_worn`]).

use mod_api::{
    ActiveEffect, BlockState, EntityRef, EquipmentSlot, HostBlockStates, ItemStack, PlayerRef, ServerHost, Tag,
};

/// Said to a player who hands a worn item to something that only knows items by their name.
pub(crate) const WORN_REFUSED: &str = "Un objet usé ne se range que dans un coffre.";

/// Whether `stack` lost durability.
pub(crate) fn is_worn(stack: &ItemStack) -> bool {
    stack.is_damaged()
}

/// The durability an item loses for each block it digs, from its `minecraft:tool` component: none
/// for an item that is no tool, one for a pickaxe, two for a sword.
fn wear_per_block(tool: Option<&Tag>) -> i32 {
    let Some(Tag::Compound(tool)) = tool else {
        return 0;
    };
    match tool.get(&"damage_per_block".into()) {
        Some(Tag::Int(points)) => (*points).max(0),
        _ => 1,
    }
}

/// Wears the tool in the main hand of `player` for a dig of `state` that gave something while the
/// block stays in place, as the engine does for a block that goes: nothing for a block that breaks
/// at once. Call it with no lock held, a tool that breaks tells the mods.
pub(crate) fn wear_tool(host: &mut dyn ServerHost, player: PlayerRef, state: BlockState) {
    if host.block_states().destroy_speed(state) == Some(0.0) {
        return;
    }
    let Some(living) = host.living(EntityRef::from(player)) else {
        return;
    };
    let Some(held) = living.equipment(&*host, EquipmentSlot::MainHand) else {
        return;
    };
    let points = wear_per_block(host.item_default_component(held.item(), "minecraft:tool").as_ref());
    if points > 0 {
        let _ = living.hurt_and_break(host, EquipmentSlot::MainHand, points);
    }
}

/// The worn slots of `Inventory` and what counts as Nova in each. The Nova Jetpack is worn in
/// place of the chestplate: it does not break the set.
const NOVA_SET: [(u32, &[&str]); 4] = [
    (36, &["baf2:nova_boots"]),
    (37, &["baf2:nova_leggings"]),
    (38, &["baf2:nova_chestplate", "baf2:nova_jetpack"]),
    (39, &["baf2:nova_helmet"]),
];

/// How long the sight given lasts, in ticks. It is given again every second, and the screen
/// starts to flicker in its last ten seconds, so it always has more than that left.
const SIGHT_TICKS: i32 = 320;

const NIGHT_VISION: &str = "minecraft:night_vision";

/// Whether the worn slots `(slot, item)` hold a full Nova set.
pub(crate) fn wears_nova_set<'a>(worn: impl Iterator<Item = (u32, &'a str)> + Clone) -> bool {
    NOVA_SET
        .iter()
        .all(|(slot, pieces)| worn.clone().any(|(at, item)| at == *slot && pieces.contains(&item)))
}

/// Gives night vision to `player` while they wear the full Nova set, and takes it back as soon as
/// a piece is off. `given` tells who has it from here: a potion's is never taken. Once a second.
pub(crate) fn tick_nova_sight(
    host: &mut dyn ServerHost,
    given: &mut std::collections::HashSet<u128>,
    player: PlayerRef,
) {
    let uuid = player.uuid();
    let worn: Vec<(u32, String)> = player
        .inventory_slots(&*host)
        .unwrap_or_default()
        .into_iter()
        .filter(|(slot, _)| (36..40).contains(slot))
        .map(|(slot, stack)| (slot, stack.item().id(&*host)))
        .collect();
    let full = wears_nova_set(worn.iter().map(|(slot, item)| (*slot, item.as_str())));
    if !full && !given.contains(&uuid) {
        return;
    }
    let (Some(effect), Some(living)) =
        (host.effect_key(NIGHT_VISION), host.living(EntityRef::from(player)))
    else {
        return;
    };
    if full {
        // No particles around the player: the effect icon says enough.
        let _ = living.add_effect(host, &ActiveEffect::new(effect, SIGHT_TICKS, 0, true, false, true));
        given.insert(uuid);
    } else {
        let _ = living.remove_effect(host, effect);
        given.remove(&uuid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_four_nova_pieces_worn_together_see_in_the_dark() {
        let set = |chest: &'static str| {
            vec![
                (36, "baf2:nova_boots"),
                (37, "baf2:nova_leggings"),
                (38, chest),
                (39, "baf2:nova_helmet"),
            ]
        };
        assert!(wears_nova_set(set("baf2:nova_chestplate").into_iter()));
        assert!(wears_nova_set(set("baf2:nova_jetpack").into_iter()));
        assert!(!wears_nova_set(set("baf2:voltplate_chestplate").into_iter()));
        // Carried in the bag, not worn.
        assert!(!wears_nova_set(set("baf2:nova_chestplate").into_iter().map(|(slot, id)| (slot - 30, id))));
        for missing in 0..4 {
            let mut worn = set("baf2:nova_chestplate");
            worn.remove(missing);
            assert!(!wears_nova_set(worn.into_iter()), "piece {missing} is off");
        }
    }

    #[test]
    fn each_block_wears_a_tool_by_what_its_item_says() {
        let tool = |entries: &[(&str, Tag)]| {
            Tag::Compound(entries.iter().map(|(key, value)| ((*key).into(), value.clone())).collect())
        };
        assert_eq!(wear_per_block(Some(&tool(&[]))), 1, "a pickaxe");
        assert_eq!(wear_per_block(Some(&tool(&[("damage_per_block", Tag::Int(2))]))), 2, "a sword");
        assert_eq!(wear_per_block(Some(&tool(&[("damage_per_block", Tag::Int(0))]))), 0);
        assert_eq!(wear_per_block(None), 0, "a wrench, a lens, a bare hand");
    }

    #[test]
    fn the_sight_never_flickers_between_two_seconds() {
        const { assert!(SIGHT_TICKS - 20 > 200) };
    }
}
