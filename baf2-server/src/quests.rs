//! Quest completion: one evaluator for every quest (`docs/QUESTS.md`).
//!
//! A quest says what completes it in its definition ([`QuestGoal`], `baf2-proto`). Nothing else
//! in the server completes a quest: once a second the server gathers what is true on an island
//! and in a member's inventory ([`QuestFacts`]) and [`advance`] completes every open quest whose
//! goal is met. A goal is read from state, so it does not matter how or when it became true: a
//! machine set down before the quest came up, by another member, or kept from an older save all
//! count.
//!
//! This file uses the standard library and `baf2-proto` only, so its tests run without the game.

use std::collections::{BTreeMap, HashSet};

use horizon_baf2_proto::{MAIN_QUESTS, QuestDef, QuestEvent, QuestGoal, SIDE_QUESTS};

/// What stands on an island, shared by all its members and gathered once a second.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IslandQuestFacts {
    /// How many of each `baf2:` block stand on the island.
    pub blocks: BTreeMap<String, u32>,
    /// How many deposits of each kind have a drill standing on them, by deposit block id.
    pub drilled_deposits: BTreeMap<String, u32>,
    /// How many machines carry a Power, an Advanced and a Nova Coupler, in that order.
    pub coupled_by_level: [u32; 3],
    /// How many of the island's Assemblers are set to make each item.
    pub assembler_targets: BTreeMap<String, u32>,
    /// Whether a reactor on the island is complete and ready to start.
    pub reactor_complete: bool,
    /// How many of each item the island's Silos hold.
    pub stored: BTreeMap<String, u32>,
    /// How many machines of each kind are burning fuel, by block id.
    pub burning: BTreeMap<String, u32>,
    /// How many Mob Farms hold a caged mob.
    pub stocked_mob_farms: u32,
}

/// Everything a goal can be read from, for one member of one island.
#[derive(Clone, Copy, Debug)]
pub struct QuestFacts<'a> {
    pub core_tier: u32,
    /// What the Core has taken towards its next tier.
    pub core_delivered: &'a BTreeMap<String, u32>,
    /// Seconds the Charge towards the next tier has run.
    pub core_charge_elapsed: u32,
    /// Seconds that Charge takes in all, 0 when the next tier has none.
    pub core_charge_total: u32,
    pub forge_deliveries: u32,
    /// How many times each [`QuestEvent`] happened on the island, by [`QuestEvent::key`].
    pub events: &'a BTreeMap<String, u32>,
    pub island: &'a IslandQuestFacts,
    /// What the member carries, armour and off hand included.
    pub carried: &'a BTreeMap<String, u32>,
}

/// How many of `kinds` a table of counts holds in all.
fn sum_of(table: &BTreeMap<String, u32>, kinds: &[&str]) -> u32 {
    kinds
        .iter()
        .fold(0u32, |sum, kind| sum.saturating_add(table.get(*kind).copied().unwrap_or(0)))
}

/// How far one goal is towards `target`.
pub fn goal_progress(goal: &QuestGoal, target: u32, facts: &QuestFacts<'_>) -> u32 {
    let all_or_nothing = |met: bool| if met { target } else { 0 };
    let tier = facts.core_tier.max(1);
    match *goal {
        QuestGoal::Have(items) => {
            sum_of(facts.carried, items).saturating_add(sum_of(facts.core_delivered, items))
        }
        QuestGoal::Built(blocks) => sum_of(&facts.island.blocks, blocks),
        QuestGoal::DrillsOn(deposits) => {
            // Each entry is one deposit: a kind named twice asks for two of them.
            let mut asked: BTreeMap<&str, u32> = BTreeMap::new();
            for deposit in deposits {
                *asked.entry(deposit).or_default() += 1;
            }
            asked
                .iter()
                .map(|(kind, &wanted)| {
                    facts.island.drilled_deposits.get(*kind).copied().unwrap_or(0).min(wanted)
                })
                .sum()
        }
        QuestGoal::CoreTier(wanted) => all_or_nothing(tier >= wanted),
        QuestGoal::CoreFed => {
            all_or_nothing(tier >= 2 || facts.core_delivered.values().any(|&n| n > 0))
        }
        QuestGoal::CoreCharge(wanted) => {
            all_or_nothing(tier >= wanted || (tier + 1 == wanted && facts.core_charge_elapsed > 0))
        }
        QuestGoal::CoreChargeHalf(wanted) => all_or_nothing(
            tier >= wanted
                || (tier + 1 == wanted
                    && facts.core_charge_total > 0
                    && facts.core_charge_elapsed.saturating_mul(2) >= facts.core_charge_total),
        ),
        QuestGoal::Coupled(level) => facts
            .island
            .coupled_by_level
            .iter()
            .skip(usize::from(level.saturating_sub(1)))
            .fold(0u32, |sum, &machines| sum.saturating_add(machines)),
        QuestGoal::AssemblerMakes(items) => sum_of(&facts.island.assembler_targets, items),
        QuestGoal::ReactorBuilt => all_or_nothing(facts.island.reactor_complete),
        QuestGoal::ForgeDeliveries => facts.forge_deliveries,
        QuestGoal::Stored(items) => sum_of(&facts.island.stored, items),
        QuestGoal::Burning(machines) => sum_of(&facts.island.burning, machines),
        QuestGoal::MobFarmStocked => facts.island.stocked_mob_farms,
        QuestGoal::Did(event) => facts.events.get(event.key()).copied().unwrap_or(0),
        // What is true right now. The steps done earlier are in the saved counts: `advance`.
        QuestGoal::All(steps) => steps
            .iter()
            .filter(|(goal, wanted)| goal_progress(goal, *wanted, facts) >= *wanted)
            .count() as u32,
    }
}

/// How far a quest is towards its `target`: its furthest goal.
fn quest_progress(quest: &QuestDef, facts: &QuestFacts<'_>) -> u32 {
    quest
        .goals
        .iter()
        .map(|goal| goal_progress(goal, quest.target, facts))
        .max()
        .unwrap_or(0)
        .min(quest.target)
}

/// The name a step's own count is saved under, next to its quest's.
fn step_key(quest_id: &str, step: usize) -> String {
    format!("{quest_id}#{step}")
}

/// Forgets how far a quest went, its steps included: what an operator's reset does.
pub fn forget_counts(counts: &mut BTreeMap<String, u32>, quest_id: &str) {
    counts.remove(quest_id);
    let steps = format!("{quest_id}#");
    counts.retain(|key, _| !key.starts_with(&steps));
}

/// The step of a quest made of steps to do now, with how far it is: the first one not done.
/// `None` for any other quest.
pub fn next_step(quest: &QuestDef, counts: &BTreeMap<String, u32>) -> Option<(&'static (QuestGoal, u32), u32)> {
    quest.steps().iter().enumerate().find_map(|(i, step)| {
        let done = counts.get(&step_key(quest.id, i)).copied().unwrap_or(0);
        (done < step.1).then_some((step, done))
    })
}

/// Brings the steps of `quest` up to date and returns how many are done. A step keeps its
/// furthest count, so the Steel Bar the Core took or the engine that ran dry stays done.
fn advance_steps(quest: &QuestDef, counts: &mut BTreeMap<String, u32>, facts: &QuestFacts<'_>) -> u32 {
    let mut done = 0;
    for (i, (goal, wanted)) in quest.steps().iter().enumerate() {
        let key = step_key(quest.id, i);
        let before = counts.get(&key).copied().unwrap_or(0);
        let now = before.max(goal_progress(goal, *wanted, facts).min(*wanted));
        if now > before {
            counts.insert(key, now);
        }
        done += u32::from(now >= *wanted);
    }
    done
}

/// The most any quest asks of `event`.
fn most_asked(event: QuestEvent) -> u32 {
    let asks = |goal: &QuestGoal, wanted: u32| match goal {
        QuestGoal::Did(asked) if *asked == event => wanted,
        _ => 0,
    };
    MAIN_QUESTS
        .iter()
        .chain(SIDE_QUESTS)
        .flat_map(|quest| {
            let whole = quest.goals.iter().map(|goal| asks(goal, quest.target));
            whole.chain(quest.steps().iter().map(|(goal, wanted)| asks(goal, *wanted)))
        })
        .max()
        .unwrap_or(0)
}

/// Counts one more `event` for an island, and says whether that changed anything. The count stops
/// where no quest asks for more: a machine may report the same thing every second for months.
pub fn record_event(events: &mut BTreeMap<String, u32>, event: QuestEvent) -> bool {
    let count = events.get(event.key()).copied().unwrap_or(0);
    if count >= most_asked(event) {
        return false;
    }
    events.insert(event.key().to_owned(), count + 1);
    true
}

/// What one pass of [`advance`] did.
#[derive(Debug, Default)]
pub struct QuestAdvance {
    /// The quests completed by this pass, in the order players read them.
    pub completed: Vec<&'static QuestDef>,
    /// Whether a count moved without completing its quest.
    pub counted: bool,
    /// Whether a quest still open passed a quarter of its target: the progress worth a sound. A
    /// target of 4 or less marks every unit, a target of 8 marks 2, 4 and 6.
    pub stepped: bool,
}

impl QuestAdvance {
    pub fn changed(&self) -> bool {
        self.counted || !self.completed.is_empty()
    }
}

/// Brings every open quest of an island up to date with `facts` and completes those whose goal is
/// met. A count only ever goes up: breaking a block does not take back what was shown.
///
/// A quest opens with its tier ([`QuestDef::is_open`]). Until then its events are still counted,
/// so what a player did early completes the quest the moment it opens.
pub fn advance(
    counts: &mut BTreeMap<String, u32>,
    completed: &mut HashSet<String>,
    facts: &QuestFacts<'_>,
) -> QuestAdvance {
    let mut out = QuestAdvance::default();
    for quest in MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter()) {
        if completed.contains(quest.id) || !quest.is_open(facts.core_tier) {
            continue;
        }
        let before = counts.get(quest.id).copied().unwrap_or(0).min(quest.target);
        let now = if quest.steps().is_empty() {
            before.max(quest_progress(quest, facts))
        } else {
            // The steps remember themselves: a count saved before the quest had any is not theirs.
            advance_steps(quest, counts, facts).max(quest_progress(quest, facts))
        };
        if now != before {
            counts.insert(quest.id.to_owned(), now);
            out.counted = true;
        }
        if now >= quest.target {
            for i in 0..quest.steps().len() {
                counts.remove(&step_key(quest.id, i));
            }
            completed.insert(quest.id.to_owned());
            out.completed.push(quest);
        } else if quarters(now, quest.target) > quarters(before, quest.target) {
            out.stepped = true;
        }
    }
    out
}

/// How many quarters of `target` a count has reached.
fn quarters(count: u32, target: u32) -> u32 {
    count.saturating_mul(4) / target.max(1)
}

/// Whether a main quest is open and not completed yet: there is a mission to announce.
pub fn has_open_main(completed: &HashSet<String>, core_tier: u32) -> bool {
    MAIN_QUESTS
        .iter()
        .any(|quest| quest.is_open(core_tier) && !completed.contains(quest.id))
}

/// The main quest the tracker shows: the first one not completed.
pub fn current_main(completed: &HashSet<String>) -> Option<&'static QuestDef> {
    MAIN_QUESTS.iter().find(|q| !completed.contains(q.id))
}

/// The side quest the tracker shows: the first open one not completed. A side quest of a later
/// tier is never shown, since it could not complete yet.
pub fn current_side(completed: &HashSet<String>, core_tier: u32) -> Option<&'static QuestDef> {
    SIDE_QUESTS
        .iter()
        .find(|q| q.is_open(core_tier) && !completed.contains(q.id))
}

/// What a "quest complete" banner says about the quests of `done` that are not in `seen`: one
/// quest by name, a mission before a side quest, how many others, and the mission that follows.
/// `None` when nothing is new.
pub fn banner_for(
    seq: u32,
    done: &HashSet<String>,
    seen: &HashSet<String>,
    core_tier: u32,
) -> Option<horizon_baf2_proto::QuestBanner> {
    // Missions come first in that list, in the order they are played.
    let fresh: Vec<&QuestDef> = MAIN_QUESTS
        .iter()
        .chain(SIDE_QUESTS.iter())
        .filter(|quest| done.contains(quest.id) && !seen.contains(quest.id))
        .collect();
    let shown = fresh.first()?;
    let next = current_main(done).filter(|_| has_open_main(done, core_tier));
    let title_fr = |id: &str| crate::recipes::quest_fr(id).map_or("", |(title, _)| title).to_owned();
    Some(horizon_baf2_proto::QuestBanner {
        seq,
        quest_id: shown.id.to_owned(),
        is_side: shown.is_side,
        reward_item: shown.reward_item.to_owned(),
        reward_count: shown.reward_count,
        more: fresh.len() as u32 - 1,
        next_id: next.map_or_else(String::new, |quest| quest.id.to_owned()),
        title_fr: title_fr(shown.id),
        next_title_fr: next.map_or_else(String::new, |quest| title_fr(quest.id)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_baf2_proto::{MAX_CORE_TIER, find_quest};

    #[test]
    fn every_quest_has_its_french_title_and_objective() {
        // The quest card and the banner show them to a game set to French, and the wiki too.
        for quest in horizon_baf2_proto::MAIN_QUESTS.iter().chain(horizon_baf2_proto::SIDE_QUESTS.iter()) {
            let (title, objective) = crate::recipes::quest_fr(quest.id)
                .unwrap_or_else(|| panic!("{} has no French text in recipes::quest_fr", quest.id));
            assert!(!title.is_empty() && !objective.is_empty(), "{}", quest.id);
        }
        assert!(crate::recipes::quest_fr("no_such_quest").is_none());
    }

    #[test]
    fn a_banner_names_a_new_mission_before_a_side_quest_and_counts_the_rest() {
        let set = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<HashSet<String>>();
        let first = horizon_baf2_proto::MAIN_QUESTS[0];
        let second = horizon_baf2_proto::MAIN_QUESTS[1];
        let side = horizon_baf2_proto::SIDE_QUESTS[0];
        // Nothing new, nothing said.
        assert!(banner_for(1, &set(&[first.id]), &set(&[first.id]), 1).is_none());
        // One mission: its reward, its French title, and the mission that follows.
        let one = banner_for(7, &set(&[first.id]), &set(&[]), 1).unwrap();
        assert_eq!((one.seq, one.quest_id.as_str(), one.is_side, one.more), (7, first.id, false, 0));
        assert_eq!((one.reward_item.as_str(), one.reward_count), (first.reward_item, first.reward_count));
        assert_eq!(one.next_id, second.id);
        assert_eq!(one.title_fr, crate::recipes::quest_fr(first.id).unwrap().0);
        assert_eq!(one.next_title_fr, crate::recipes::quest_fr(second.id).unwrap().0);
        // A side quest and a mission in the same pass: the mission is named, the other counted.
        let both = banner_for(8, &set(&[first.id, side.id]), &set(&[]), 1).unwrap();
        assert_eq!((both.quest_id.as_str(), both.is_side, both.more), (first.id, false, 1));
        // A side quest alone is named as one.
        let alone = banner_for(9, &set(&[first.id, side.id]), &set(&[first.id]), 1).unwrap();
        assert_eq!((alone.quest_id.as_str(), alone.is_side, alone.more), (side.id, true, 0));
    }

    /// A hand-built island and inventory to read goals from.
    #[derive(Default)]
    struct World {
        core_tier: u32,
        core_delivered: BTreeMap<String, u32>,
        core_charge_elapsed: u32,
        core_charge_total: u32,
        forge_deliveries: u32,
        events: BTreeMap<String, u32>,
        island: IslandQuestFacts,
        carried: BTreeMap<String, u32>,
        counts: BTreeMap<String, u32>,
        completed: HashSet<String>,
    }

    impl World {
        fn at_tier(core_tier: u32) -> Self {
            Self {
                core_tier,
                ..Self::default()
            }
        }

        fn advance(&mut self) -> Vec<&'static str> {
            self.pass().completed.iter().map(|q| q.id).collect()
        }

        /// One pass of [`advance`], with all it reports.
        fn pass(&mut self) -> QuestAdvance {
            let facts = QuestFacts {
                core_tier: self.core_tier,
                core_delivered: &self.core_delivered,
                core_charge_elapsed: self.core_charge_elapsed,
                core_charge_total: self.core_charge_total,
                forge_deliveries: self.forge_deliveries,
                events: &self.events,
                island: &self.island,
                carried: &self.carried,
            };
            advance(&mut self.counts, &mut self.completed, &facts)
        }

        fn done(&self, quest_id: &str) -> bool {
            self.completed.contains(quest_id)
        }

        fn count(&self, quest_id: &str) -> u32 {
            self.counts.get(quest_id).copied().unwrap_or(0)
        }

        fn carry(&mut self, item: &str, count: u32) {
            self.carried.insert(item.to_owned(), count);
        }

        fn build(&mut self, block: &str, count: u32) {
            self.island.blocks.insert(block.to_owned(), count);
        }

        /// One more deposit of this kind has a drill on it.
        fn drill(&mut self, deposit: &str) {
            *self.island.drilled_deposits.entry(deposit.to_owned()).or_default() += 1;
        }

        fn did(&mut self, event: QuestEvent) {
            record_event(&mut self.events, event);
        }

        /// Makes `goal` true the way a player would, at the tier the island is at.
        fn meet(&mut self, goal: &QuestGoal, target: u32) {
            match *goal {
                QuestGoal::Have(items) => self.carry(items[0], target),
                QuestGoal::Built(blocks) => self.build(blocks[0], target),
                QuestGoal::DrillsOn(deposits) => {
                    for deposit in &deposits[..target as usize] {
                        self.drill(deposit);
                    }
                }
                QuestGoal::CoreTier(tier) => self.core_tier = self.core_tier.max(tier),
                QuestGoal::CoreFed => {
                    self.core_delivered.insert("minecraft:iron_ingot".into(), 1);
                }
                QuestGoal::CoreCharge(_) => {
                    self.core_charge_total = 120;
                    self.core_charge_elapsed = self.core_charge_elapsed.max(1);
                }
                QuestGoal::CoreChargeHalf(_) => {
                    self.core_charge_total = 120;
                    self.core_charge_elapsed = 60;
                }
                QuestGoal::Coupled(level) => {
                    self.island.coupled_by_level[usize::from(level - 1)] = target;
                }
                QuestGoal::AssemblerMakes(items) => {
                    self.island.assembler_targets.insert(items[0].to_owned(), target);
                }
                QuestGoal::ReactorBuilt => self.island.reactor_complete = true,
                QuestGoal::Stored(items) => {
                    self.island.stored.insert(items[0].to_owned(), target);
                }
                QuestGoal::Burning(machines) => {
                    self.island.burning.insert(machines[0].to_owned(), target);
                }
                QuestGoal::MobFarmStocked => self.island.stocked_mob_farms = target,
                QuestGoal::All(steps) => {
                    for (goal, wanted) in steps {
                        self.meet(goal, *wanted);
                    }
                }
                QuestGoal::ForgeDeliveries => self.forge_deliveries = target,
                QuestGoal::Did(event) => {
                    for _ in 0..target {
                        self.did(event);
                    }
                }
            }
        }
    }

    fn all_quests() -> impl Iterator<Item = &'static QuestDef> {
        MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter())
    }

    #[test]
    fn no_quest_completes_before_anything_is_done() {
        for tier in 1..=MAX_CORE_TIER {
            let mut world = World::at_tier(tier);
            let free: Vec<&str> = world
                .advance()
                .into_iter()
                // A quest left behind by a Core that is already past it is the one exception.
                .filter(|id| {
                    let quest = find_quest(id).unwrap();
                    !quest
                        .goals
                        .iter()
                        .any(|g| matches!(g, QuestGoal::CoreTier(t) if *t <= tier)
                            || (matches!(g, QuestGoal::CoreFed) && tier >= 2)
                            || matches!(g, QuestGoal::CoreCharge(t) | QuestGoal::CoreChargeHalf(t) if *t <= tier))
                })
                .collect();
            assert!(free.is_empty(), "tier {tier} completes {free:?} for nothing");
        }
    }

    #[test]
    fn every_goal_of_every_quest_completes_it_alone() {
        for quest in all_quests() {
            for goal in quest.goals {
                let mut world = World::at_tier(quest.phase);
                world.advance();
                assert!(!world.done(quest.id), "{} is done before its goal", quest.id);
                world.meet(goal, quest.target);
                let completed = world.advance();
                assert!(
                    completed.contains(&quest.id),
                    "{} did not complete on {goal:?}",
                    quest.id
                );
                assert_eq!(world.count(quest.id), quest.target, "{}", quest.id);
                assert!(world.advance().is_empty(), "{} completed twice", quest.id);
            }
        }
    }

    /// Plays the game from Tier 1 to Atomic 5 doing only what the quest on screen asks for.
    /// A quest that cannot complete, or a tracker that points at a closed quest, fails here.
    #[test]
    fn a_whole_game_never_gets_stuck() {
        let mut world = World::at_tier(1);
        let mut steps = 0;
        while let Some(quest) = current_main(&world.completed) {
            steps += 1;
            assert!(steps <= MAIN_QUESTS.len(), "the tracker is stuck on {}", quest.id);
            assert!(
                quest.is_open(world.core_tier),
                "the tracker shows {} at tier {}, before it opens",
                quest.id,
                world.core_tier
            );
            let before = world.core_tier;
            world.meet(&quest.goals[0], quest.target);
            if world.core_tier > before {
                // A tier up empties what the Core held, as in `try_complete_core_tier`.
                world.core_delivered.clear();
                world.core_charge_elapsed = 0;
            }
            world.advance();
            assert!(world.done(quest.id), "{} did not complete", quest.id);
        }
        assert_eq!(world.core_tier, MAX_CORE_TIER);
        while let Some(quest) = current_side(&world.completed, world.core_tier) {
            world.meet(&quest.goals[0], quest.target);
            world.advance();
            assert!(world.done(quest.id), "{} did not complete", quest.id);
        }
        assert_eq!(world.completed.len(), MAIN_QUESTS.len() + SIDE_QUESTS.len());
    }

    #[test]
    fn what_stood_before_the_quest_came_up_counts() {
        // Three Presses at Tier 2: the quest is of Starwright Stage 1 and stays closed.
        let mut world = World::at_tier(2);
        world.build("baf2:press", 3);
        world.advance();
        assert!(!world.done("s1_three_presses"));
        // The Core reaches Stage 1: the presses are still there, nothing has to be set again.
        world.core_tier = 6;
        assert!(world.advance().contains(&"s1_three_presses"));
    }

    #[test]
    fn an_event_before_the_quest_opens_is_kept_for_it() {
        let mut world = World::at_tier(1);
        world.did(QuestEvent::DepositSeedPlanted);
        world.advance();
        assert!(!world.done("sq_grow_deposit"), "a Tier 2 quest completed at Tier 1");
        world.core_tier = 2;
        assert!(world.advance().contains(&"sq_grow_deposit"));
    }

    #[test]
    fn a_count_never_goes_back() {
        let mut world = World::at_tier(1);
        world.carry("minecraft:glass", 3);
        world.advance();
        assert_eq!(world.count("t1_glass"), 3);
        world.carry("minecraft:glass", 1);
        world.advance();
        assert_eq!(world.count("t1_glass"), 3, "using glass took progress back");
        world.carry("minecraft:glass", 4);
        assert!(world.advance().contains(&"t1_glass"));
    }

    /// The steps of a quest are done in any order and one at a time: what a step asked for may
    /// be gone (used, burnt, taken by the Core) when the next one is done.
    #[test]
    fn a_step_once_done_stays_done() {
        let steel = find_quest("t3_steel").unwrap();
        let mut world = World::at_tier(3);
        assert_eq!(next_step(steel, &world.counts).unwrap().0.0, steel.steps()[0].0);
        world.carry("baf2:steel_bar", 1);
        assert!(world.pass().stepped, "one step of two is worth a sound");
        assert_eq!(world.count("t3_steel"), 1);
        assert_eq!(next_step(steel, &world.counts).unwrap().0.0, steel.steps()[0].0, "the kiln is still to do");
        world.carry("baf2:steel_bar", 0);
        assert!(!world.pass().changed(), "spending the bar takes nothing back");
        assert_eq!(world.count("t3_steel"), 1);
        world.build("baf2:alloy_kiln", 1);
        assert!(world.advance().contains(&"t3_steel"));
        assert_eq!(world.count("t3_steel"), steel.target);
        assert!(world.counts.keys().all(|key| !key.contains('#')), "a done quest leaves no step behind");
    }

    #[test]
    fn a_step_with_a_count_keeps_its_furthest_count() {
        let engines = find_quest("s3_engines_cells").unwrap();
        let mut world = World::at_tier(8);
        world.island.burning.insert("baf2:volt_engine".into(), 1);
        world.advance();
        assert_eq!(world.count(engines.id), 0, "one engine of two is no step yet");
        assert_eq!(next_step(engines, &world.counts), Some((&engines.steps()[0], 1)));
        world.island.burning.clear();
        world.island.assembler_targets.insert("baf2:voltite_cell".into(), 1);
        world.advance();
        assert_eq!(world.count(engines.id), 1);
        assert_eq!(next_step(engines, &world.counts), Some((&engines.steps()[0], 1)));
        world.island.burning.insert("baf2:volt_engine".into(), 2);
        assert!(world.advance().contains(&engines.id));
    }

    /// A quest that has steps now may have a count from when it had none: it is not a step done.
    #[test]
    fn a_count_from_before_the_steps_is_not_a_step() {
        let mut world = World::at_tier(3);
        world.counts.insert("t3_steel".into(), 1);
        world.advance();
        assert_eq!(world.count("t3_steel"), 0);
        world.carry("baf2:steel_bar", 1);
        world.advance();
        assert_eq!(world.count("t3_steel"), 1);
    }

    #[test]
    fn a_reset_forgets_the_steps_too() {
        let mut world = World::at_tier(3);
        world.carry("baf2:steel_bar", 1);
        world.build("baf2:solar_panel", 1);
        world.advance();
        forget_counts(&mut world.counts, "t3_steel");
        assert!(world.counts.keys().all(|key| !key.starts_with("t3_steel")));
        assert!(world.counts.contains_key("t3_electric_drill#1"), "another quest keeps its steps");
    }

    #[test]
    fn a_generator_counts_once_it_burns_not_when_it_is_set_down() {
        let mut world = World::at_tier(2);
        world.build("baf2:generator", 1);
        world.advance();
        assert!(!world.done("t2_power_up"));
        world.island.burning.insert("baf2:generator".into(), 1);
        assert!(world.advance().contains(&"t2_power_up"));
    }

    #[test]
    fn a_step_is_progress_on_a_quest_still_open() {
        let mut world = World::at_tier(1);
        world.drill("baf2:coal_deposit");
        assert!(world.pass().stepped, "one drill of two is a step");
        assert!(!world.pass().stepped, "nothing moved since");
        world.drill("baf2:iron_deposit");
        let pass = world.pass();
        assert!(pass.completed.iter().any(|q| q.id == "t1_drills"));
        assert!(!pass.stepped, "completing a quest is not a step: it has its own sound");
    }

    #[test]
    fn a_long_count_steps_at_each_quarter_not_at_each_item() {
        let quest = find_quest("sq_comet_shards").unwrap();
        assert_eq!(quest.target, 8, "this test wants a target above 4");
        let mut world = World::at_tier(quest.phase);
        world.advance();
        let mut steps = Vec::new();
        for shards in 1..quest.target {
            world.carry("baf2:comet_shard", shards);
            if world.pass().stepped {
                steps.push(shards);
            }
        }
        assert_eq!(steps, [2, 4, 6]);
    }

    #[test]
    fn a_mission_is_announced_only_while_one_is_open() {
        let mut world = World::at_tier(1);
        assert!(has_open_main(&world.completed, world.core_tier));
        for quest in MAIN_QUESTS.iter().filter(|q| q.is_open(1)) {
            world.completed.insert(quest.id.to_owned());
        }
        assert!(!has_open_main(&world.completed, 1), "every mission of the tier is done");
        let next_tier = MAIN_QUESTS.iter().map(|q| q.phase).filter(|&phase| phase > 1).min().unwrap();
        assert!(has_open_main(&world.completed, next_tier), "the next tier opens new ones");
    }

    #[test]
    fn counts_saved_by_an_older_server_still_complete() {
        // An older server counted what happened as it happened.
        let mut world = World::at_tier(1);
        world.counts.insert("t1_glass".into(), 4);
        world.counts.insert("s1_three_presses".into(), 3);
        let completed = world.advance();
        assert!(completed.contains(&"t1_glass"));
        assert!(!completed.contains(&"s1_three_presses"), "closed until Stage 1");
    }

    #[test]
    fn the_drill_quest_wants_one_drill_on_each_deposit() {
        let mut world = World::at_tier(1);
        world.drill("baf2:coal_deposit");
        world.drill("baf2:coal_deposit");
        world.build("baf2:burner_drill", 2);
        world.advance();
        assert_eq!(world.count("t1_drills"), 1, "two drilled Coal Deposits leave iron to do");
        world.drill("baf2:iron_deposit");
        assert!(world.advance().contains(&"t1_drills"));
    }

    #[test]
    fn a_second_gold_line_wants_two_drilled_gold_deposits() {
        let mut world = World::at_tier(7);
        world.carry("baf2:gold_plate", 64);
        world.drill("baf2:gold_deposit");
        world.drill("baf2:iron_deposit");
        world.advance();
        assert_eq!(world.count("s2_second_gold"), 1, "plates in hand are not a second line");
        world.drill("baf2:gold_deposit");
        assert!(world.advance().contains(&"s2_second_gold"));
    }

    #[test]
    fn a_row_of_benches_wants_two_assemblers_on_logic_boards() {
        let mut world = World::at_tier(7);
        world.carry("baf2:logic_board", 64);
        world.island.assembler_targets.insert("baf2:motor".into(), 5);
        world.island.assembler_targets.insert("baf2:logic_board".into(), 1);
        world.advance();
        assert_eq!(world.count("s2_row_benches"), 1);
        world.island.assembler_targets.insert("baf2:logic_board".into(), 2);
        assert!(world.advance().contains(&"s2_row_benches"));
    }

    #[test]
    fn nova_speed_wants_a_nova_coupler_on_a_machine() {
        let mut world = World::at_tier(15);
        world.carry("baf2:nova_coupler", 2);
        world.island.coupled_by_level = [4, 2, 0];
        world.advance();
        assert!(!world.done("sq_nova_speed"), "a Nova Coupler in hand runs nothing");
        // Power Upgrades counts any Coupler, Nova Speed only a Nova one.
        assert!(world.done("t3_power_upgrades"));
        world.island.coupled_by_level = [4, 2, 1];
        assert!(world.advance().contains(&"sq_nova_speed"));
    }

    #[test]
    fn a_reactor_is_built_when_it_is_complete_not_at_its_first_block() {
        let mut world = World::at_tier(12);
        world.build("baf2:reactor_blueprint", 1);
        world.build("baf2:reactor_frame", 16);
        world.advance();
        assert!(!world.done("a2_build_reactor"));
        world.island.reactor_complete = true;
        let completed = world.advance();
        assert!(completed.contains(&"a2_build_reactor"));
        assert!(!completed.contains(&"a2_reactor_online"), "complete is not running");
    }

    /// A reward lands in the inventory, where `Have` goals read. Handing out the very item
    /// another quest asks for completes that quest with nothing done.
    #[test]
    fn a_reward_never_completes_another_quest() {
        let mut gifted: Vec<String> = Vec::new();
        for giver in all_quests() {
            for tier in giver.phase..=MAX_CORE_TIER {
                let mut world = World::at_tier(tier);
                // What a Core at this tier completes by itself is not the reward's doing.
                world.advance();
                world.carry(giver.reward_item, giver.reward_count);
                for id in world.advance() {
                    if id != giver.id {
                        gifted.push(format!("{} -> {id} at tier {tier}", giver.id));
                    }
                }
            }
        }
        assert!(gifted.is_empty(), "a reward completes another quest: {gifted:#?}");
    }

    #[test]
    fn the_starter_kit_completes_no_quest() {
        for tier in 1..=MAX_CORE_TIER {
            let mut world = World::at_tier(tier);
            // What a Core at this tier completes by itself is not the kit's doing.
            world.advance();
            for &(item, count) in crate::STARTER_KIT {
                world.carry(item, count);
            }
            let free = world.advance();
            assert!(free.is_empty(), "the starter kit completes {free:?} at tier {tier}");
        }
    }

    #[test]
    fn what_the_core_took_counts_as_carried() {
        // Glass belted straight into the Core never passes through the inventory.
        let mut world = World::at_tier(1);
        world.carry("minecraft:glass", 1);
        world.core_delivered.insert("minecraft:glass".into(), 3);
        let completed = world.advance();
        assert!(completed.contains(&"t1_glass"));
        assert!(completed.contains(&"t1_feed_core"));
    }

    #[test]
    fn a_core_past_the_quest_does_not_ask_for_its_items_again() {
        // The Core took its Glass and Copper while nobody was looking, then went to Tier 2.
        let mut world = World::at_tier(2);
        let completed = world.advance();
        for id in ["t1_feed_core", "t1_glass", "t1_copper_wilds", "t1_core_t2"] {
            assert!(completed.contains(&id), "{id} still asks at Tier 2");
        }
        assert!(!world.done("t1_drills"), "a quest about building is still to do");
    }

    /// The quests that could not complete before this evaluator: each had no trigger at all, or
    /// one that fired on something else.
    #[test]
    fn the_quests_that_froze_the_tracker_complete() {
        // Feed the Core: was only counted on a Star Forge delivery.
        let mut world = World::at_tier(1);
        world.core_delivered.insert("minecraft:iron_ingot".into(), 1);
        assert!(world.advance().contains(&"t1_feed_core"));

        // Ruins in the Wilds: nothing counted it.
        let mut world = World::at_tier(2);
        world.carry("baf2:relay_coil", 1);
        assert!(world.advance().contains(&"t2_ruins"));

        // Star Alloy: an Assembler making it did not count, though the quest asks for one.
        let mut world = World::at_tier(5);
        world.island.assembler_targets.insert("baf2:star_alloy".into(), 1);
        assert!(world.advance().contains(&"t5_star_alloy"));

        // Catch a Comet: only a Comet Beacon counted, an Atomic 4 item.
        let mut world = World::at_tier(5);
        world.carry("baf2:comet_core", 1);
        assert!(world.advance().contains(&"t5_comet"));

        // The Star Forge: nothing counted it.
        let mut world = World::at_tier(10);
        world.forge_deliveries = 1;
        assert!(world.advance().contains(&"s5_star_forge"));

        // The Isotope Comet: breaking its Heart did not count.
        let mut world = World::at_tier(10);
        world.did(QuestEvent::CometHeartBroken);
        assert!(world.advance().contains(&"s5_isotope_comet"));

        // A Bigger Reactor and First Matter Order: nothing counted them.
        let mut world = World::at_tier(13);
        world.did(QuestEvent::ReactorPower12k);
        assert!(world.advance().contains(&"a3_bigger_reactor"));
        let mut world = World::at_tier(15);
        world.did(QuestEvent::MatterOrderFilled);
        assert!(world.advance().contains(&"a5_first_matter"));

        // Silos to Go: setting a Storage Silo down completed it twelve tiers early.
        let mut world = World::at_tier(15);
        world.build("baf2:storage_silo", 1);
        world.carry("baf2:pocket_terminal", 1);
        world.advance();
        assert!(!world.done("sq_silos_to_go"));
        world.did(QuestEvent::PocketTerminalTake);
        assert!(world.advance().contains(&"sq_silos_to_go"));
    }

    #[test]
    fn the_stage_five_charge_teaches_its_two_quests_one_after_the_other() {
        let mut world = World::at_tier(9);
        world.core_charge_total = 120;
        world.advance();
        assert!(!world.done("s4_three_lines"));
        // The Charge starts: the three lines are in.
        world.core_charge_elapsed = 1;
        assert_eq!(world.advance(), ["s4_three_lines"]);
        world.core_charge_elapsed = 59;
        assert!(world.advance().is_empty(), "the power store has not held half the Charge");
        world.core_charge_elapsed = 60;
        assert_eq!(world.advance(), ["s4_power_budget"]);
        assert!(!world.done("s4_reach_s5"), "the Charge is only half done");
    }

    #[test]
    fn the_side_tracker_only_shows_a_quest_that_can_complete() {
        let completed = HashSet::new();
        assert_eq!(current_side(&completed, 1).map(|q| q.id), Some("sq_wood_on_tap"));
        // Every side quest up to Stage 1 done, at Stage 2: the next one is of Atomic 1.
        let done: HashSet<String> = SIDE_QUESTS
            .iter()
            .filter(|q| q.phase <= 6)
            .map(|q| q.id.to_owned())
            .collect();
        assert_eq!(current_side(&done, 7).map(|q| q.id), None);
        assert_eq!(current_side(&done, 11).map(|q| q.id), Some("sq_synthesizer"));
    }

    /// Every event a quest waits for must be raised somewhere in the server, or the quest could
    /// never complete. `record_quest_event*` is the only way to raise one.
    #[test]
    fn the_server_raises_every_quest_event() {
        let sources = [
            include_str!("lib.rs"),
            include_str!("commands.rs"),
            include_str!("engine_helpers.rs"),
            include_str!("fluid_networks.rs"),
            include_str!("hooks_blocks.rs"),
            include_str!("hooks_player.rs"),
            include_str!("hooks_protection.rs"),
            include_str!("machines_tick.rs"),
            include_str!("modals_actions.rs"),
            include_str!("quest_runtime.rs"),
            include_str!("snapshots_hud.rs"),
            include_str!("wilds_runtime.rs"),
            include_str!("v5_systems.rs"),
            include_str!("reactor.rs"),
            include_str!("trees.rs"),
            include_str!("machine_ops.rs"),
            include_str!("forge.rs"),
        ];
        for event in QuestEvent::ALL {
            let raised = format!("QuestEvent::{event:?}");
            assert!(
                sources.iter().any(|src| src
                    .lines()
                    .any(|line| line.contains("record_quest_event") && line.contains(&raised))),
                "nothing in the server raises {raised}"
            );
        }
    }

    /// Quests complete in [`advance`] and nowhere else: a second way to complete one is how
    /// they went out of step with what the tracker showed.
    #[test]
    fn nothing_else_in_the_server_completes_a_quest() {
        for (name, src) in [
            ("lib.rs", include_str!("lib.rs")),
            ("commands.rs", include_str!("commands.rs")),
            ("engine_helpers.rs", include_str!("engine_helpers.rs")),
            ("fluid_networks.rs", include_str!("fluid_networks.rs")),
            ("hooks_blocks.rs", include_str!("hooks_blocks.rs")),
            ("hooks_player.rs", include_str!("hooks_player.rs")),
            ("hooks_protection.rs", include_str!("hooks_protection.rs")),
            ("machines_tick.rs", include_str!("machines_tick.rs")),
            ("modals_actions.rs", include_str!("modals_actions.rs")),
            ("quest_runtime.rs", include_str!("quest_runtime.rs")),
            ("snapshots_hud.rs", include_str!("snapshots_hud.rs")),
            ("wilds_runtime.rs", include_str!("wilds_runtime.rs")),
            ("v5_systems.rs", include_str!("v5_systems.rs")),
            ("rpc.rs", include_str!("rpc.rs")),
            ("forge.rs", include_str!("forge.rs")),
        ] {
            let writes = src.matches("quest_completed.insert(").count();
            assert_eq!(writes, 0, "{name} completes a quest outside quests.rs");
            assert!(
                !src.contains("fn record_quest_progress"),
                "{name} brings back per-quest triggers"
            );
        }
    }
}
