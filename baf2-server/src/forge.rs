//! The Endless Forge: what the Forge Hopper asks for, and what filling an order does.
//!
//! An order asks for several parts and is filled when the last one is in. The Forge asks for Star
//! orders until Atomic 5; from there, once the Star order it was on is filled, Matter and Star
//! orders take turns. Parts come by belt or by hand, except Nova Matter: it is too rare to be
//! taken from a line that happens to carry some, so it only goes in by hand. Every filled order
//! counts towards the Forge rank, and each one asks for more than the last of its kind until it
//! reaches its full size.

use horizon_baf2_proto::{MAX_CORE_TIER, QuestChip, QuestEvent, pretty_item_name};

use crate::island_store::{IslandProgress, SlotCoord};
use crate::recipes::{
    FIRST_MATTER_PARTS, FIRST_MATTER_REWARD, MATTER_JACKPOT, MATTER_JACKPOT_EVERY, MATTER_PARTS, MATTER_REWARD,
    STAR_PARTS, STAR_REWARDS,
};
use crate::{
    FactoryRuntime, LevelRef, ServerHost, give_item, play_quest_cue, record_quest_event, set_toast,
};

/// How many filled orders make one Forge rank.
const ORDERS_PER_RANK: u32 = 5;

/// The parts that only go in by hand.
pub fn by_hand_only(item: &str) -> bool {
    item == "baf2:nova_matter"
}

/// An order of the Forge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForgeOrder {
    /// A Matter order, or a Star order.
    pub matter: bool,
    /// Which one of its kind: the first Star order is number 1, and so is the first Matter order.
    pub number: u32,
    pub parts: Vec<(&'static str, u32)>,
    pub rewards: Vec<(&'static str, u32)>,
}

impl ForgeOrder {
    fn new(matter: bool, number: u32) -> Self {
        let number = number.max(1);
        let (parts, grown) = match (matter, number) {
            (false, _) => (STAR_PARTS, number - 1),
            (true, 1) => (FIRST_MATTER_PARTS, 0),
            (true, _) => (MATTER_PARTS, number - 2),
        };
        let rewards = match (matter, number) {
            (false, _) => vec![STAR_REWARDS[(number as usize - 1) % STAR_REWARDS.len()]],
            (true, 1) => vec![FIRST_MATTER_REWARD],
            (true, _) if number.is_multiple_of(MATTER_JACKPOT_EVERY) => MATTER_JACKPOT.to_vec(),
            (true, _) => vec![MATTER_REWARD],
        };
        Self {
            matter,
            number,
            parts: parts
                .iter()
                .map(|p| (p.item, p.first.saturating_add(p.step.saturating_mul(grown)).min(p.most)))
                .collect(),
            rewards,
        }
    }

    pub fn title(&self) -> String {
        format!("{} Order #{}", if self.matter { "Matter" } else { "Star" }, self.number)
    }

    /// One line on what the order pays; a Matter order also says when the next Nova Matter comes.
    pub fn reward_hint(&self) -> String {
        let paid: Vec<String> = self
            .rewards
            .iter()
            .map(|(item, count)| format!("{count}x {}", pretty_item_name(item)))
            .collect();
        let mut hint = format!("Pays {}", paid.join(" + "));
        if let Some(next) = self.next_nova() {
            hint.push_str(&format!(", Nova Matter at #{next}"));
        }
        hint
    }

    /// The Matter order that pays the next Nova Matter, when this is one that pays none.
    pub fn next_nova(&self) -> Option<u32> {
        (self.matter && self.rewards.iter().all(|(item, _)| !by_hand_only(item)))
            .then(|| self.number.next_multiple_of(MATTER_JACKPOT_EVERY))
    }

    fn part_total(&self) -> u32 {
        self.parts.iter().map(|(_, need)| need).sum()
    }
}

/// The order the Forge is on.
pub fn current_order(prog: &IslandProgress) -> ForgeOrder {
    if prog.forge_is_matter {
        ForgeOrder::new(true, prog.forge_matters + 1)
    } else {
        ForgeOrder::new(false, prog.forge_stars + 1)
    }
}

/// The parts of the order the Forge is on: how many are in or in the bag, out of how many.
pub fn chips(prog: &IslandProgress, carried: &std::collections::BTreeMap<String, u32>) -> Vec<QuestChip> {
    current_order(prog)
        .parts
        .iter()
        .map(|&(item, need)| {
            let given = prog.forge_delivered.get(item).copied().unwrap_or(0);
            let held = carried.get(item).copied().unwrap_or(0);
            QuestChip {
                item_id: item.to_owned(),
                have: given.saturating_add(held).min(need),
                need,
            }
        })
        .collect()
}

/// How many of `item` the order still wants.
pub fn missing(prog: &IslandProgress, item: &str) -> u32 {
    current_order(prog)
        .parts
        .iter()
        .find(|(wanted, _)| *wanted == item)
        .map_or(0, |(_, need)| need.saturating_sub(prog.forge_delivered.get(item).copied().unwrap_or(0)))
}

/// How many parts are in, and how many the order asks for in all.
pub fn parts_in(prog: &IslandProgress) -> (u32, u32) {
    (prog.forge_delivered.values().sum(), current_order(prog).part_total())
}

/// The Forge rank: one for every five orders, up to 10, and up to 20 at Atomic 5.
pub fn rank(prog: &IslandProgress) -> u32 {
    let most = if prog.core_tier >= MAX_CORE_TIER { 20 } else { 10 };
    (prog.forge_stars.saturating_add(prog.forge_matters) / ORDERS_PER_RANK).min(most)
}

/// Puts up to `amount` of `item` into the order. Returns how many went in, and the order when
/// that filled it.
fn put_in(prog: &mut IslandProgress, item: &str, amount: u32, by_hand: bool) -> (u32, Option<ForgeOrder>) {
    if !by_hand && by_hand_only(item) {
        return (0, None);
    }
    let taken = amount.min(missing(prog, item));
    if taken == 0 {
        return (0, None);
    }
    *prog.forge_delivered.entry(item.to_owned()).or_default() += taken;
    let order = current_order(prog);
    let filled = order.parts.iter().all(|(part, _)| missing(prog, part) == 0);
    if filled {
        prog.forge_delivered.clear();
        if order.matter {
            prog.forge_matters += 1;
        } else {
            prog.forge_stars += 1;
        }
        prog.star_forge_deliveries = prog.star_forge_deliveries.saturating_add(1);
        prog.forge_is_matter = prog.core_tier >= MAX_CORE_TIER && !order.matter;
    }
    // The world database shows the order and how far it is in these two columns.
    prog.starwright_stage = prog.forge_stars.saturating_add(prog.forge_matters).saturating_add(1);
    prog.starwright_done = prog.forge_delivered.values().sum();
    (taken, filled.then_some(order))
}

/// Delivers up to `amount` of `item` to the Forge of the island on `slot` and returns how many it
/// Delivers `amount` of `item` into the Endless Forge (`D-BETA-05` / `P0-12`):
/// a filled order pays **strictly ONCE per island** (to the first online member — zero co-op
/// Nova Matter printer!), while notifying every online co-op member with toast + audio cue.
pub(crate) fn deliver(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    slot: SlotCoord,
    item: &str,
    amount: u32,
    by_hand: bool,
) -> u32 {
    let Some(island_id) = rt.slots.island_at_slot(slot).map(str::to_owned) else {
        return 0;
    };
    let prog = rt.island_progress.entry(island_id.clone()).or_default();
    let (taken, filled) = put_in(prog, item, amount, by_hand);
    if taken == 0 {
        return 0;
    }
    rt.dirty = true;
    let Some(order) = filled else {
        return taken;
    };
    if order.matter {
        record_quest_event(rt, &island_id, QuestEvent::MatterOrderFilled);
    }
    let paid: Vec<String> = order
        .rewards
        .iter()
        .map(|(item, count)| format!("+{count}x {}", pretty_item_name(item)))
        .collect();
    let message = format!("{} filled! {}", order.title(), paid.join(", "));
    let mut members: Vec<u128> = rt
        .player_home_island
        .iter()
        .filter(|(_, id)| **id == island_id)
        .map(|(&uuid, _)| uuid)
        .collect();
    members.sort_unstable();
    let mut paid_once = false;
    for uuid in members {
        if let Some(player) = host.player(uuid) {
            if !paid_once {
                for (item, count) in &order.rewards {
                    give_item(host, player, item, *count);
                }
                paid_once = true;
            }
            set_toast(rt, uuid, message.clone());
            play_quest_cue(host, level, rt, player, "baf2:quest_complete");
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_tier(core_tier: u32) -> IslandProgress {
        IslandProgress { core_tier, ..IslandProgress::default() }
    }

    /// Fills the order by hand and returns it.
    fn fill(prog: &mut IslandProgress) -> ForgeOrder {
        let order = current_order(prog);
        let mut filled = None;
        for (item, need) in &order.parts {
            assert!(filled.is_none(), "filled before its last part");
            let (taken, done) = put_in(prog, item, u32::MAX, true);
            assert_eq!(taken, *need, "{item}");
            filled = done;
        }
        assert_eq!(filled.as_ref(), Some(&order));
        order
    }

    #[test]
    fn an_order_takes_its_parts_and_nothing_else() {
        let mut prog = at_tier(10);
        assert_eq!(put_in(&mut prog, "baf2:iron_plate", 24, true), (0, None));
        let (alloy, need) = current_order(&prog).parts[0];
        assert_eq!(put_in(&mut prog, alloy, need - 1, false), (need - 1, None));
        assert_eq!(put_in(&mut prog, alloy, 64, false), (1, None), "never more than it asks for");
        assert_eq!(put_in(&mut prog, alloy, 1, false), (0, None));
        assert_eq!(prog.star_forge_deliveries, 0, "one part is not an order");
        assert_eq!(parts_in(&prog).0, need);
    }

    #[test]
    fn matter_and_star_orders_take_turns_from_atomic_5() {
        let mut prog = at_tier(14);
        assert!(!fill(&mut prog).matter);
        assert!(!fill(&mut prog).matter, "no Matter order before Atomic 5");
        prog.core_tier = MAX_CORE_TIER;
        // The Star order it was on comes first.
        let kinds: Vec<(bool, u32)> = (0..5).map(|_| fill(&mut prog)).map(|o| (o.matter, o.number)).collect();
        assert_eq!(kinds, [(false, 3), (true, 1), (false, 4), (true, 2), (false, 5)]);
        assert_eq!(prog.star_forge_deliveries, 7);
    }

    #[test]
    fn nova_matter_never_leaves_by_belt() {
        let mut prog = at_tier(MAX_CORE_TIER);
        prog.forge_is_matter = true;
        assert_eq!(put_in(&mut prog, "baf2:nova_matter", 1, false), (0, None));
        assert_eq!(put_in(&mut prog, "baf2:nova_matter", 1, true).0, 1);
    }

    #[test]
    fn orders_grow_to_the_size_seen_in_a_late_game_and_stop_there() {
        assert_eq!(
            ForgeOrder::new(false, 40).parts,
            [("baf2:star_alloy", 48), ("baf2:logic_board", 64), ("baf2:comet_core", 2)]
        );
        assert_eq!(
            ForgeOrder::new(true, 40).parts,
            [
                ("baf2:heat_exchanger", 140),
                ("baf2:battery_cell", 36),
                ("baf2:glow_dust", 140),
                ("baf2:nova_matter", 1)
            ]
        );
        for matter in [false, true] {
            for number in 3..30 {
                let (before, now) = (ForgeOrder::new(matter, number - 1), ForgeOrder::new(matter, number));
                assert!(now.part_total() >= before.part_total(), "{} is smaller", now.title());
            }
        }
    }

    /// The Collider mission completes on the first Nova Matter: the Forge must not hand it out
    /// before a Matter order does.
    #[test]
    fn nova_matter_comes_from_the_first_and_every_fifth_matter_order() {
        for number in 1..=40 {
            let pays = |order: ForgeOrder| order.rewards.iter().any(|(item, _)| by_hand_only(item));
            assert!(!pays(ForgeOrder::new(false, number)), "Star order {number} pays Nova Matter");
            assert_eq!(pays(ForgeOrder::new(true, number)), number == 1 || number % 5 == 0, "Matter order {number}");
        }
        assert_eq!(ForgeOrder::new(true, 2).reward_hint(), "Pays 1x Deposit Seed (Uranium), Nova Matter at #5");
    }

    #[test]
    fn five_orders_make_a_rank_up_to_the_cap_of_the_tier() {
        let mut prog = at_tier(10);
        for _ in 0..4 {
            fill(&mut prog);
        }
        assert_eq!(rank(&prog), 0);
        fill(&mut prog);
        assert_eq!(rank(&prog), 1);
        prog.forge_stars = 500;
        assert_eq!(rank(&prog), 10);
        prog.core_tier = MAX_CORE_TIER;
        assert_eq!(rank(&prog), 20);
    }

    #[test]
    fn chips_count_what_is_in_and_what_is_in_the_bag() {
        let mut prog = at_tier(10);
        let _ = put_in(&mut prog, "baf2:star_alloy", 3, false);
        let carried = std::collections::BTreeMap::from([
            ("baf2:star_alloy".to_owned(), 2),
            ("baf2:logic_board".to_owned(), 640),
        ]);
        let shown = chips(&prog, &carried);
        assert_eq!((shown[0].have, shown[0].need), (5, 8));
        assert_eq!((shown[1].have, shown[1].need), (14, 14), "never above what the order asks for");
        assert_eq!(shown[2].have, 0);
    }

    #[test]
    fn every_part_and_reward_is_an_item_of_the_game() {
        let parts = [STAR_PARTS, FIRST_MATTER_PARTS, MATTER_PARTS].concat();
        let paid = [STAR_REWARDS, MATTER_JACKPOT, &[FIRST_MATTER_REWARD, MATTER_REWARD]].concat();
        for item in parts.iter().map(|p| p.item).chain(paid.iter().map(|(item, _)| *item)) {
            let known = include_str!("recipes.rs").contains(&format!("\"{item}\""));
            assert!(known, "{item} is not an item of the game");
        }
    }
}
