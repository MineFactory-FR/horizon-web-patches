//! Quest goals, events, steps, tracker cards and main/side quest tables.

use serde::{Deserialize, Serialize};
use crate::*;

/// Item requirement chip shown on the Top-Right Quest Tracker HUD (`✓140`, `30/36`, `0/4`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestChip {
    pub item_id: String,
    pub have: u32,
    pub need: u32,
}

/// What a guide step asks the player to do. The client words it in the player's language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepVerb {
    /// No step of its own: the quest's objective text stands in.
    #[default]
    Objective,
    /// Set `item` down, on `place` when there is one.
    Place,
    /// Open the block `place`.
    Open,
    /// Use `item` on the block `place`.
    UseOn,
    /// Take `item` out of the storage `place`.
    Take,
    /// Craft `item` at the bench `place` (by hand when there is none).
    Craft,
    /// Put `item` (and `with`) into the machine `place`.
    Load,
    /// Pick `item` up from the machine `place`.
    Collect,
    /// Mine `item` at the deposit `place`.
    Mine,
    /// Chop `item` from a tree.
    Chop,
    /// Harvest `item`.
    Harvest,
    /// Bring `item` to `place`.
    Deliver,
    /// Go down to the Wild through `place` to gather `item`.
    Deploy,
    /// The island lacks power: go to the generator `place`.
    Power,
    /// Keep the Core charging at `place`.
    Charge,
}

/// One step of the quest guide, in data. `QuestWaypoint3D::label` is its English reading; the
/// client words it in the player's language and picks the world marker from the verb.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestStep {
    #[serde(default)]
    pub verb: StepVerb,
    /// The item or block the step is about; empty when `place` says it all.
    #[serde(default)]
    pub item: String,
    /// How many of `item`; 0 when a count means nothing.
    #[serde(default)]
    pub count: u32,
    /// The block the step happens at or on; empty for anywhere on the island.
    #[serde(default)]
    pub place: String,
    /// A second item that goes in with the first (Coal with the ore).
    #[serde(default)]
    pub with: String,
    /// A short hint the client knows by key (`back_to_tree`); empty for none.
    #[serde(default)]
    pub hint: String,
}

impl QuestStep {
    pub fn new(verb: StepVerb, item: &str) -> Self {
        Self {
            verb,
            item: item.to_owned(),
            ..Self::default()
        }
    }

    pub fn at(mut self, place: &str) -> Self {
        self.place = place.to_owned();
        self
    }

    pub fn times(mut self, count: u32) -> Self {
        self.count = count;
        self
    }

    pub fn with(mut self, item: &str) -> Self {
        self.with = item.to_owned();
        self
    }

    pub fn hint(mut self, key: &str) -> Self {
        self.hint = key.to_owned();
        self
    }

    /// The English wording of a hint key, as the step label carries it.
    pub fn hint_en(key: &str) -> &'static str {
        match key {
            "back_to_tree" => "its back to a tree",
            "by_hand" => "or press [K]",
            "facing_collider" => "1-3 blocks from the Collider, facing it",
            "fill_shell" => "fill the shell",
            "start_reactor" => "fuel, water, start",
            "resize_reactor" => "resize in Plan Mode (12k W/s)",
            "copper_wilds" => "Salt Sea Flats",
            "gold_wilds" => "Ochre Badlands",
            "deep_wilds" => "Shattered Peaks",
            "isotope_comet" => "Impact Field",
            "ruin_fields" => "a farm of the Wild",
            "right_click_belt" => "right-click it: the belt empties",
            "growing_back" => "the tree is growing back",
            "on_dirt" => "on dirt: a tree grows there",
            "over_void" => "past the edge, over the void",
            "forge_order" => "the order's items",
            "on_deposit" => "on an Ore Deposit",
            "cuts_behind" => "it cuts the tree behind it",
            "anywhere" => "anywhere you like",
            "coal_to_drill" => "from your coal drill into your iron drill",
            "pick_product" => "pick what it makes",
            "pick_plant" => "pick a plant",
            "take_something" => "take something out",
            "field_behind" => "wheat on the 3x3 behind it",
            "apart" => "3 blocks from any other deposit",
            "output_port" => "at a port set to Output",
            "in_the_wilds" => "in the Wilds, then again at home",
            "on_a_creature" => "on a creature",
            "keep_flying" => "keep using it to climb",
            "old_works" => "a chest of the Forge Citadel",
            "cool_reactor" => "pipe it to a coolant port",
            "overdrive" => "switch Overdrive on",
            _ => "",
        }
    }

    /// The step in English, for the chat, the logs and a client that does not word it itself.
    pub fn label_en(&self) -> String {
        let count = if self.count > 1 {
            format!("{}x ", self.count)
        } else {
            String::new()
        };
        let item = format!("{count}{}", pretty_item_name(&self.item));
        let place = pretty_item_name(&self.place);
        // " <link> <place>", or nothing when the step names no place.
        let tail = |link: &str| {
            if self.place.is_empty() {
                String::new()
            } else {
                format!(" {link} {place}")
            }
        };
        let mut out = match self.verb {
            StepVerb::Objective => String::new(),
            StepVerb::Place if self.place.is_empty() => format!("Place {item} on island"),
            StepVerb::Place => format!("Place {item} on the {place}"),
            StepVerb::Open if self.place.is_empty() => format!("Open {item}"),
            StepVerb::Open => format!("Open {place}"),
            StepVerb::UseOn => format!("Use {item}{}", tail("on")),
            StepVerb::Take => format!("Take {item}{}", tail("from")),
            StepVerb::Craft => format!("Craft {item}{}", tail("at")),
            StepVerb::Load if self.with.is_empty() => format!("Load {item}{}", tail("into")),
            StepVerb::Load => format!(
                "Load {} & {item}{}",
                pretty_item_name(&self.with),
                tail("into")
            ),
            StepVerb::Collect => format!("Collect {item}{}", tail("from")),
            StepVerb::Mine if self.place.is_empty() => format!("Mine {item}"),
            StepVerb::Mine => format!("Mine {item} ({place})"),
            StepVerb::Chop => format!("Chop {item}"),
            StepVerb::Harvest => format!("Harvest {item}"),
            StepVerb::Deliver if self.item.is_empty() => format!("Deliver{}", tail("to the")),
            StepVerb::Deliver => format!("Deliver {item}{}", tail("to the")),
            StepVerb::Deploy if self.item.is_empty() => format!("Deploy{}", tail("at the")),
            StepVerb::Deploy => format!("Deploy{}: gather {item}", tail("at the")),
            StepVerb::Power => format!("Power the island{}", tail("at the")),
            StepVerb::Charge => format!("Hold the Core Charge{}", tail("at the")),
        };
        let hint = Self::hint_en(&self.hint);
        if !hint.is_empty() {
            out.push_str(" (");
            out.push_str(hint);
            out.push(')');
        }
        out
    }
}

/// Top-Right Quest Tracker HUD card.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveQuestCard {
    pub eyebrow: String,
    pub title: String,
    pub icon_item: String,
    pub headline: String,
    pub subtitle: String,
    pub chips: Vec<QuestChip>,
    /// The quest shown (`t1_drills`); empty for an Endless Forge order.
    #[serde(default)]
    pub quest_id: String,
    /// `0` mission, `1` side quest, `2` Endless Forge order.
    #[serde(default)]
    pub kind: u8,
    /// The mission's place among those of its tier, from 1, and how many the tier has.
    #[serde(default)]
    pub index: u32,
    #[serde(default)]
    pub total: u32,
    /// What the quest counts, as `quests::advance` holds it, and the count that completes it.
    #[serde(default)]
    pub have: u32,
    #[serde(default)]
    pub need: u32,
    #[serde(default)]
    pub reward_item: String,
    #[serde(default)]
    pub reward_count: u32,
    /// The next thing to do, in data (`subtitle` is its English reading).
    #[serde(default)]
    pub step: QuestStep,
    /// The hotbar slot (0 to 8) that holds the item the step needs in hand.
    #[serde(default)]
    pub hotbar_slot: Option<u8>,
    /// The quest's French title and objective, for a game set to French; the English ones are
    /// `title` and the quest's own objective.
    #[serde(default)]
    pub title_fr: String,
    #[serde(default)]
    pub objective_fr: String,
}

/// `ActiveQuestCard::kind` values.
pub const QUEST_CARD_MAIN: u8 = 0;
pub const QUEST_CARD_SIDE: u8 = 1;
pub const QUEST_CARD_FORGE: u8 = 2;

/// A quest that just completed: the client shows its banner once per `seq`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestBanner {
    pub seq: u32,
    pub quest_id: String,
    pub is_side: bool,
    pub reward_item: String,
    pub reward_count: u32,
    /// Other quests completed in the same pass.
    #[serde(default)]
    pub more: u32,
    /// The mission that follows; empty when none is open.
    #[serde(default)]
    pub next_id: String,
    /// The French titles of the quest and of the mission that follows; the English ones are the
    /// quests' own (`find_quest`).
    #[serde(default)]
    pub title_fr: String,
    #[serde(default)]
    pub next_title_fr: String,
}

/// The quest guide's target in the world and the step to do there. Sent only for a step whose
/// place matters: a block that works anywhere is the player's to place, with no target.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestWaypoint3D {
    pub target: [f64; 3],
    pub label: String,
    #[serde(default)]
    pub step: QuestStep,
}

impl QuestWaypoint3D {
    /// A waypoint whose label is the step's English reading.
    pub fn step(target: [f64; 3], step: QuestStep) -> Self {
        Self {
            target,
            label: step.label_en(),
            step,
        }
    }
}

/// 3D in-world ghost block guide for Reactor & Battery Plan Mode + red misplaced block alert.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuideGhost3D {
    pub pos: [i32; 3],
    /// `0=frame(blue), 1=glass(cyan), 2=battery_cell(gold), 3=wrong_block(red)`
    pub kind: u8,
}

/// Something a player or a machine did that no later look at the island can find again. The
/// server counts each one for the island the moment it happens, and keeps the count.
///
/// Use an event only when no [`QuestGoal`] read from the island's state can say the same thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QuestEvent {
    /// A Deposit Seed of any kind was planted.
    DepositSeedPlanted,
    /// A Deposit Seed (Voltite) was planted.
    VoltiteSeedPlanted,
    /// A Tree Cutter cut a log from the tree behind it.
    TreeCutterCut,
    /// A belt brought fuel into a Burner Drill.
    BurnerFedByBelt,
    /// A Crop Harvester cut ripe wheat.
    WheatHarvested,
    /// A creature was hit with the Arc Caster.
    ArcCasterHit,
    /// A chest of the Cité-Forge, the wonder of the Marais des Forges, was opened.
    OldWorksOpened,
    /// A Homing Beacon took a player back to where they stood in the Wilds.
    HomingReturn,
    /// A Synthesizer made a plant.
    PlantSynthesized,
    /// A reactor port pushed a Spent Pellet onto a belt or into a Silo.
    SpentPelletBelted,
    /// A player flew with a Jetpack for one more second.
    JetpackSecond,
    /// A reactor ran in Overdrive for one more second.
    OverdriveSecond,
    /// A complete reactor could make 12,000 power a second.
    ReactorPower12k,
    /// A reactor ran on Cryo Coolant.
    ReactorOnCryo,
    /// An Isotope Comet Heart was broken.
    CometHeartBroken,
    /// A Comet Beacon was used.
    CometCalled,
    /// Something was taken out of a Silo at a Wireless Terminal.
    TerminalTake,
    /// Something was taken out of a Silo with a Pocket Terminal.
    PocketTerminalTake,
    /// The Forge Hopper filled a Matter order.
    MatterOrderFilled,
}

impl QuestEvent {
    /// Every event, so a test can check that the server emits each one.
    pub const ALL: &'static [QuestEvent] = &[
        Self::DepositSeedPlanted,
        Self::VoltiteSeedPlanted,
        Self::TreeCutterCut,
        Self::BurnerFedByBelt,
        Self::WheatHarvested,
        Self::ArcCasterHit,
        Self::OldWorksOpened,
        Self::HomingReturn,
        Self::PlantSynthesized,
        Self::SpentPelletBelted,
        Self::JetpackSecond,
        Self::OverdriveSecond,
        Self::ReactorPower12k,
        Self::ReactorOnCryo,
        Self::CometHeartBroken,
        Self::CometCalled,
        Self::TerminalTake,
        Self::PocketTerminalTake,
        Self::MatterOrderFilled,
    ];

    /// The name the count is saved under. Never rename one: saved islands hold it.
    pub const fn key(self) -> &'static str {
        match self {
            Self::DepositSeedPlanted => "deposit_seed_planted",
            Self::VoltiteSeedPlanted => "voltite_seed_planted",
            Self::TreeCutterCut => "tree_cutter_cut",
            Self::BurnerFedByBelt => "burner_fed_by_belt",
            Self::WheatHarvested => "wheat_harvested",
            Self::ArcCasterHit => "arc_caster_hit",
            Self::OldWorksOpened => "old_works_opened",
            Self::HomingReturn => "homing_return",
            Self::PlantSynthesized => "plant_synthesized",
            Self::SpentPelletBelted => "spent_pellet_belted",
            Self::JetpackSecond => "jetpack_second",
            Self::OverdriveSecond => "overdrive_second",
            Self::ReactorPower12k => "reactor_power_12k",
            Self::ReactorOnCryo => "reactor_on_cryo",
            Self::CometHeartBroken => "comet_heart_broken",
            Self::CometCalled => "comet_called",
            Self::TerminalTake => "terminal_take",
            Self::PocketTerminalTake => "pocket_terminal_take",
            Self::MatterOrderFilled => "matter_order_filled",
        }
    }
}

/// What completes a quest. The server reads every goal from the island and the player once a
/// second (`baf2-server/src/quests.rs`), so a quest completes as soon as what it asks for is
/// true, however and whenever that came about. A goal that counts (items, blocks, deposits,
/// machines, deliveries, events) counts up to the quest's `target`; a goal that is true or false
/// fills the whole `target` when it is true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestGoal {
    /// The player carries `target` of these items in all. What the island's Core has taken of
    /// them towards its next tier counts too.
    Have(&'static [&'static str]),
    /// `target` of these blocks stand on the island.
    Built(&'static [&'static str]),
    /// A drill stands on `target` of these deposits. Each entry is one deposit of that kind: a
    /// kind named twice asks for two of them.
    DrillsOn(&'static [&'static str]),
    /// The island's Core is at this tier or above.
    CoreTier(u32),
    /// The Core has taken an item towards its next tier, or is above Tier 1.
    CoreFed,
    /// The Charge that lifts the Core to this tier has run for a second, or the Core is there.
    CoreCharge(u32),
    /// The Charge that lifts the Core to this tier is half done, or the Core is there.
    CoreChargeHalf(u32),
    /// `target` machines on the island carry a Coupler of this level or better: 1 Power,
    /// 2 Advanced, 3 Nova.
    Coupled(u8),
    /// `target` Assemblers on the island are set to make one of these items.
    AssemblerMakes(&'static [&'static str]),
    /// A reactor on the island is complete: closed shell, a port, fuel inside. Ready to start.
    ReactorBuilt,
    /// The Forge Hopper has filled `target` orders.
    ForgeDeliveries,
    /// The island's Silos hold `target` of these items in all.
    Stored(&'static [&'static str]),
    /// `target` of these machines on the island are burning fuel.
    Burning(&'static [&'static str]),
    /// `target` Mob Farms on the island hold a caged mob.
    MobFarmStocked,
    /// This happened `target` times on the island.
    Did(QuestEvent),
    /// Every one of these steps, each with its own count, in any order. The quest's `target` is
    /// the number of steps. A step once done stays done, whatever happens to it later. Only as
    /// the first goal of a quest, and never inside another one.
    All(&'static [(QuestGoal, u32)]),
}

#[derive(Clone, Copy, Debug)]
pub struct QuestDef {
    pub id: &'static str,
    pub is_side: bool,
    pub phase: u32,
    pub title: &'static str,
    pub objective: &'static str,
    pub target: u32,
    pub reward_item: &'static str,
    pub reward_count: u32,
    pub highlight_item: Option<&'static str>,
    /// What completes the quest: any one of these reaching `target` does. Never empty. The
    /// rules for writing one are in `docs/QUESTS.md`.
    pub goals: &'static [QuestGoal],
}

impl QuestDef {
    /// The item the quest tracker shows a count for: what the quest's first goal counts, so the
    /// number on screen is the number that completes the quest. A quest made of steps counts its
    /// steps, and shows its own item.
    pub fn chip_item(&self) -> Option<&'static str> {
        match self.goals.first() {
            Some(QuestGoal::Have(items) | QuestGoal::Built(items)) => items.first().copied(),
            _ => self.highlight_item,
        }
    }

    /// Whether the island's Core tier has opened this quest. Only an open quest completes.
    pub const fn is_open(&self, core_tier: u32) -> bool {
        let tier = if core_tier == 0 { 1 } else { core_tier };
        self.phase <= tier
    }
}

impl QuestDef {
    /// The steps of a quest whose first goal is [`QuestGoal::All`], none otherwise.
    pub const fn steps(&self) -> &'static [(QuestGoal, u32)] {
        match self.goals {
            [QuestGoal::All(steps), ..] => steps,
            _ => &[],
        }
    }
}

/// The mission a Core tier waits for: delivering its items is not enough to reach the tier. The
/// Core takes the items all the same and grows as soon as the mission is done.
pub const CORE_TIER_MISSIONS: &[(u32, &str)] = &[
    (11, "s5_uranium_line"),
    (12, "a1_pellet_line"),
    (13, "a2_reactor_online"),
    (14, "a3_cryo_coolant"),
    (15, "a4_more_lasers"),
];

/// The mission the Core waits for before it reaches `tier`, if that tier asks for one.
pub fn core_tier_mission(tier: u32) -> Option<&'static QuestDef> {
    CORE_TIER_MISSIONS
        .iter()
        .find(|(wanted, _)| *wanted == tier)
        .and_then(|(_, quest_id)| find_quest(quest_id))
}

/// The quest with this id, main or side.
pub fn find_quest(quest_id: &str) -> Option<&'static QuestDef> {
    MAIN_QUESTS
        .iter()
        .chain(SIDE_QUESTS.iter())
        .find(|q| q.id == quest_id)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestProgress {
    pub id: String,
    pub is_side: bool,
    pub phase: u32,
    pub title: String,
    pub objective: String,
    #[serde(default)]
    pub title_fr: String,
    #[serde(default)]
    pub objective_fr: String,
    pub current: u32,
    pub target: u32,
    pub completed: bool,
    pub reward_label: String,
}

/// All 63 Minefactory Main Quests across all 15 tiers (`1..5`, `S1..S5`, `A1..A5`).
pub const MAIN_QUESTS: &[QuestDef] = &[
    // Tier 1: Burner (9)
    QuestDef { id: "t1_drills", is_side: false, phase: 1, title: "Drills on Coal and Iron", objective: "Craft a Machine Bench, build 2 Burner Drills on it, then set one on the Coal Deposit and one on the Iron Deposit. Drills burn Coal or Logs: 1 Coal digs 8 ores.", target: 2, reward_item: "baf2:conveyor_belt", reward_count: 8, highlight_item: Some("baf2:burner_drill"), goals: &[QuestGoal::DrillsOn(&["baf2:coal_deposit", "baf2:iron_deposit"])] },
    QuestDef { id: "t1_first_line", is_side: false, phase: 1, title: "Your First Line", objective: "A Smelter turns Raw Iron into bars by itself, faster than your Furnace: 1 Coal smelts 16 items.", target: 1, reward_item: "minecraft:coal", reward_count: 8, highlight_item: Some("baf2:smelter"), goals: &[QuestGoal::Built(&["baf2:smelter"])] },
    QuestDef { id: "t1_double_bars", is_side: false, phase: 1, title: "Double Your Bars", objective: "A Crusher splits each ore in two before the Smelter, so you get twice the bars.", target: 1, reward_item: "minecraft:iron_ingot", reward_count: 6, highlight_item: Some("baf2:crusher"), goals: &[QuestGoal::Built(&["baf2:crusher"])] },
    QuestDef { id: "t1_feed_core", is_side: false, phase: 1, title: "Feed the Core", objective: "The Core grows your island and opens new machines when you bring it what it asks for.", target: 1, reward_item: "baf2:conveyor_belt", reward_count: 8, highlight_item: None, goals: &[QuestGoal::CoreFed] },
    QuestDef { id: "t1_never_runs_out", is_side: false, phase: 1, title: "Never Runs Out", objective: "Run a belt from your coal drill into your iron drill: it fuels itself, then passes spare Coal on to the machines in front of it.", target: 1, reward_item: "minecraft:coal", reward_count: 16, highlight_item: Some("baf2:conveyor_belt"), goals: &[QuestGoal::Did(QuestEvent::BurnerFedByBelt), QuestGoal::CoreTier(2)] },
    QuestDef { id: "t1_glass", is_side: false, phase: 1, title: "Glass for the Core", objective: "The Core wants Glass: crush Messy Stone into Sand, then smelt the Sand.", target: 4, reward_item: "minecraft:glass", reward_count: 8, highlight_item: Some("minecraft:glass"), goals: &[QuestGoal::Have(&["minecraft:glass"]), QuestGoal::CoreTier(2)] },
    QuestDef { id: "t1_way_home", is_side: false, phase: 1, title: "A Way Home", objective: "A Recall Beacon takes you home from the Wilds: keep one on you before your first trip down.", target: 1, reward_item: "minecraft:cooked_beef", reward_count: 4, highlight_item: Some("baf2:recall_beacon"), goals: &[QuestGoal::Have(&["baf2:recall_beacon"])] },
    QuestDef { id: "t1_copper_wilds", is_side: false, phase: 1, title: "Copper from the Wilds", objective: "The Core wants Copper Bars, and for now copper only comes from the Wild below: hit copper ore there with a pickaxe for Raw Copper, then smelt 4 bars.", target: 4, reward_item: "minecraft:copper_ingot", reward_count: 8, highlight_item: Some("minecraft:copper_ingot"), goals: &[QuestGoal::Have(&["minecraft:copper_ingot"]), QuestGoal::CoreTier(2)] },
    QuestDef { id: "t1_core_t2", is_side: false, phase: 1, title: "Upgrade the Core to Tier 2", objective: "Tier 2: a bigger island, a Copper Deposit, power, wire and plate machines, the Parts Bench and the Iron Hammer, which digs 3x3.", target: 1, reward_item: "baf2:generator", reward_count: 1, highlight_item: None, goals: &[QuestGoal::CoreTier(2)] },
    // Tier 2: Current (6)
    QuestDef { id: "t2_copper_line", is_side: false, phase: 2, title: "A Copper Line", objective: "Tier 2 gave you a Copper Deposit: set a drill on it and a copper line keeps copper coming.", target: 1, reward_item: "baf2:conveyor_belt", reward_count: 12, highlight_item: Some("baf2:burner_drill"), goals: &[QuestGoal::DrillsOn(&["baf2:copper_deposit"])] },
    QuestDef { id: "t2_power_up", is_side: false, phase: 2, title: "Power Up", objective: "Set a Generator down and give it Coal: Wire Mills, Presses and Recyclers run on the power it makes.", target: 1, reward_item: "minecraft:coal", reward_count: 16, highlight_item: Some("baf2:generator"), goals: &[QuestGoal::Burning(&["baf2:generator"]), QuestGoal::CoreTier(3)] },
    QuestDef { id: "t2_wire_plates", is_side: false, phase: 2, title: "Wire and Plates", objective: "Set down a Wire Mill and a Press for the Copper Wire and Iron Plates Tier 3 wants, then get a Motor from the Parts Bench.", target: 3, reward_item: "baf2:motor", reward_count: 2, highlight_item: Some("baf2:motor"), goals: &[QuestGoal::All(&[(QuestGoal::Built(&["baf2:wire_mill"]), 1), (QuestGoal::Built(&["baf2:press"]), 1), (QuestGoal::Have(&["baf2:motor"]), 1)]), QuestGoal::CoreTier(3)] },
    QuestDef { id: "t2_ruins", is_side: false, phase: 2, title: "Chests of the Wild", objective: "Get a Relay Coil or reach tier 3. Recycle the Machine Parts found in Wild chests to recover coils.", target: 1, reward_item: "baf2:relay_coil", reward_count: 2, highlight_item: Some("baf2:relay_coil"), goals: &[QuestGoal::Have(&["baf2:relay_coil"]), QuestGoal::CoreTier(3)] },
    QuestDef { id: "t2_route_belts", is_side: false, phase: 2, title: "Route Your Belts", objective: "A Splitter shares one belt between two places: Coal for the Generator, Iron Bars for the Press.", target: 1, reward_item: "baf2:splitter", reward_count: 2, highlight_item: Some("baf2:splitter"), goals: &[QuestGoal::Built(&["baf2:splitter", "baf2:sorting_gate"])] },
    QuestDef { id: "t2_core_t3", is_side: false, phase: 2, title: "Upgrade the Core to Tier 3", objective: "Tier 3: a bigger island, a Gold Deposit, Steel, Electric Drills, the Assembler and Logic Boards.", target: 1, reward_item: "baf2:power_coupler", reward_count: 2, highlight_item: None, goals: &[QuestGoal::CoreTier(3)] },
    // Tier 3: Precision (7)
    QuestDef { id: "t3_gold_logic", is_side: false, phase: 3, title: "A Gold Line and Logic Boards", objective: "Get a Logic Board or reach tier 4. Press gold ingots into plates to craft the board.", target: 1, reward_item: "baf2:logic_board", reward_count: 2, highlight_item: Some("baf2:logic_board"), goals: &[QuestGoal::Have(&["baf2:logic_board"]), QuestGoal::CoreTier(4)] },
    QuestDef { id: "t3_power_upgrades", is_side: false, phase: 3, title: "Power Upgrades", objective: "A Power Coupler runs a burner on power, twice as fast, but passes no fuel on: couple your iron line's Smelter, then its Crusher.", target: 2, reward_item: "baf2:power_coupler", reward_count: 2, highlight_item: Some("baf2:power_coupler"), goals: &[QuestGoal::Coupled(1)] },
    QuestDef { id: "t3_steel", is_side: false, phase: 3, title: "Steel", objective: "Set an Alloy Kiln beside your iron line's Smelter and make a first Steel Bar from Iron Grit: Tier 4 wants a lot of Steel.", target: 2, reward_item: "baf2:steel_bar", reward_count: 8, highlight_item: Some("baf2:steel_bar"), goals: &[QuestGoal::All(&[(QuestGoal::Built(&["baf2:alloy_kiln"]), 1), (QuestGoal::Have(&["baf2:steel_bar"]), 1)]), QuestGoal::CoreTier(4)] },
    QuestDef { id: "t3_electric_drill", is_side: false, phase: 3, title: "An Electric Drill", objective: "Set down an Electric Drill, twice as fast on power, and a Solar Panel, which makes power for free.", target: 2, reward_item: "baf2:solar_panel", reward_count: 2, highlight_item: Some("baf2:electric_drill"), goals: &[QuestGoal::All(&[(QuestGoal::Built(&["baf2:electric_drill"]), 1), (QuestGoal::Built(&["baf2:solar_panel"]), 1)])] },
    QuestDef { id: "t3_auto_craft", is_side: false, phase: 3, title: "Automatic Crafting", objective: "An Assembler crafts by itself: set one to Motors and stop making them by hand.", target: 1, reward_item: "baf2:motor", reward_count: 4, highlight_item: Some("baf2:assembler"), goals: &[QuestGoal::AssemblerMakes(&["baf2:motor"])] },
    QuestDef { id: "t3_deep_wilds", is_side: false, phase: 3, title: "The Deep Wilds", objective: "Craft a Vein Breaker, the first tool that harvests Voltite, and bring Raw Voltite back from the Shattered Peaks, far out in the Wild.", target: 2, reward_item: "baf2:raw_voltite", reward_count: 6, highlight_item: Some("baf2:vein_breaker"), goals: &[QuestGoal::All(&[(QuestGoal::Have(&["baf2:vein_breaker"]), 1), (QuestGoal::Have(&["baf2:raw_voltite"]), 1)]), QuestGoal::CoreTier(4)] },
    QuestDef { id: "t3_core_t4", is_side: false, phase: 3, title: "Upgrade the Core to Tier 4", objective: "Tier 4: a bigger island, Voltite, the Volt Engine, Sky Taps, the deep line and the Sky Pack.", target: 1, reward_item: "baf2:voltite_cell", reward_count: 4, highlight_item: None, goals: &[QuestGoal::CoreTier(4)] },
    // Tier 4: Voltaic (6)
    QuestDef { id: "t4_voltite", is_side: false, phase: 4, title: "Voltite", objective: "Voltite Cells pack a lot of power, and they start as Voltite from your new deposit: set a drill on it.", target: 1, reward_item: "baf2:voltite_cell", reward_count: 4, highlight_item: Some("baf2:electric_drill"), goals: &[QuestGoal::DrillsOn(&["baf2:voltite_deposit"]), QuestGoal::CoreTier(5)] },
    QuestDef { id: "t4_volt_engine", is_side: false, phase: 4, title: "The Volt Engine", objective: "Burn a Voltite Cell in a Volt Engine, far stronger than a Generator, and set down a Charge Vault to store more power.", target: 2, reward_item: "baf2:charge_vault", reward_count: 1, highlight_item: Some("baf2:volt_engine"), goals: &[QuestGoal::All(&[(QuestGoal::Burning(&["baf2:volt_engine"]), 1), (QuestGoal::Built(&["baf2:charge_vault"]), 1)])] },
    QuestDef { id: "t4_sky_tap", is_side: false, phase: 4, title: "A Sky Tap", objective: "Placed over the void, past the edge of your island, a Sky Tap brings up Raw Voltite, Raw Gold and Diamonds.", target: 1, reward_item: "baf2:fast_belt", reward_count: 8, highlight_item: Some("baf2:sky_tap"), goals: &[QuestGoal::Built(&["baf2:sky_tap"])] },
    QuestDef { id: "t4_deep_line", is_side: false, phase: 4, title: "The Deep Line", objective: "Set down a Deep Drill, a Shatter Mill and a Fast Belt: a deep line digs and crushes iron much faster, and Tier 5 wants a lot of Steel.", target: 3, reward_item: "baf2:fast_belt", reward_count: 12, highlight_item: Some("baf2:deep_drill"), goals: &[QuestGoal::All(&[(QuestGoal::Built(&["baf2:deep_drill"]), 1), (QuestGoal::Built(&["baf2:shatter_mill"]), 1), (QuestGoal::Built(&["baf2:fast_belt", "baf2:express_belt"]), 1)])] },
    QuestDef { id: "t4_moonstone", is_side: false, phase: 4, title: "Moonstone", objective: "Get an Ore Lens or Moonstone, or reach tier 5. Use the lens in the Split Peaks to find diamonds.", target: 1, reward_item: "baf2:moonstone", reward_count: 4, highlight_item: Some("baf2:ore_lens"), goals: &[QuestGoal::Have(&["baf2:ore_lens", "baf2:moonstone"]), QuestGoal::CoreTier(5)] },
    QuestDef { id: "t4_core_t5", is_side: false, phase: 4, title: "Upgrade the Core to Tier 5", objective: "Tier 5: a bigger island, the Crystal Vat, Star Alloy, comets and the Starbore Drill.", target: 1, reward_item: "baf2:star_alloy", reward_count: 4, highlight_item: None, goals: &[QuestGoal::CoreTier(5)] },
    // Tier 5: Starwright (5)
    QuestDef { id: "t5_starbore", is_side: false, phase: 5, title: "Dive with the Starbore", objective: "The Starbore Drill harvests every outcrop of a kind around the one you hit, three times over: build it from Star Alloy.", target: 1, reward_item: "baf2:moonstone", reward_count: 6, highlight_item: Some("baf2:starbore_drill"), goals: &[QuestGoal::Have(&["baf2:starbore_drill"])] },
    QuestDef { id: "t5_star_alloy", is_side: false, phase: 5, title: "Star Alloy", objective: "Every Starwright stage wants Star Alloy: teach an Assembler to make it.", target: 1, reward_item: "baf2:star_alloy", reward_count: 6, highlight_item: Some("baf2:star_alloy"), goals: &[QuestGoal::AssemblerMakes(&["baf2:star_alloy"]), QuestGoal::CoreTier(6)] },
    QuestDef { id: "t5_crystal_vat", is_side: false, phase: 5, title: "The Crystal Vat", objective: "A Crystal Vat grows Moonstone and Diamonds at home, so you can stop diving for them.", target: 1, reward_item: "baf2:voltite_dust", reward_count: 12, highlight_item: Some("baf2:crystal_vat"), goals: &[QuestGoal::Built(&["baf2:crystal_vat"])] },
    QuestDef { id: "t5_comet", is_side: false, phase: 5, title: "Catch a Comet", objective: "Get a Comet Core or reach tier 6. Use a Starbore Drill to gather Comet Shards in the Impact Field.", target: 1, reward_item: "baf2:comet_core", reward_count: 1, highlight_item: Some("baf2:comet_core"), goals: &[QuestGoal::Have(&["baf2:comet_core"]), QuestGoal::CoreTier(6)] },
    QuestDef { id: "t5_reach_s1", is_side: false, phase: 5, title: "Reach Starwright Stage 1", objective: "Starwright stage 1: a bigger island, the Belt Tunnel, and a ring on the Core's spire.", target: 1, reward_item: "baf2:belt_tunnel", reward_count: 4, highlight_item: None, goals: &[QuestGoal::CoreTier(6)] },
    // Stage 1: First Light (3)
    QuestDef { id: "s1_vat_diamonds", is_side: false, phase: 6, title: "Vat Diamonds", objective: "Stage 2 wants Diamonds: belt Coal into a second Crystal Vat, so your first keeps growing Moonstone.", target: 2, reward_item: "minecraft:diamond", reward_count: 4, highlight_item: Some("minecraft:diamond"), goals: &[QuestGoal::Built(&["baf2:crystal_vat"])] },
    QuestDef { id: "s1_three_presses", is_side: false, phase: 6, title: "Three Presses", objective: "Stage 2's Charge needs 60 Iron Plate a minute: split one belt of bars across 3 Presses, with a wire line beside it.", target: 3, reward_item: "baf2:iron_plate", reward_count: 16, highlight_item: Some("baf2:iron_plate"), goals: &[QuestGoal::Built(&["baf2:press"])] },
    QuestDef { id: "s1_reach_s2", is_side: false, phase: 6, title: "Reach Starwright Stage 2", objective: "Stage 2: a bigger island, a second Gold Deposit, an Iron Trophy and another ring on the spire.", target: 1, reward_item: "baf2:iron_trophy", reward_count: 1, highlight_item: None, goals: &[QuestGoal::CoreTier(7)] },
    // Stage 2: Crystal (3)
    QuestDef { id: "s2_second_gold", is_side: false, phase: 7, title: "A Second Gold Line", objective: "Stage 3 wants many Logic Boards, so double your Gold Plate: set a drill on a second Gold Deposit.", target: 2, reward_item: "baf2:gold_plate", reward_count: 12, highlight_item: Some("baf2:electric_drill"), goals: &[QuestGoal::DrillsOn(&["baf2:gold_deposit", "baf2:gold_deposit"])] },
    QuestDef { id: "s2_row_benches", is_side: false, phase: 7, title: "A Row of Benches", objective: "Stage 3's Charge needs 20 Logic Boards a minute: two Assemblers set to Logic Boards on one mixed belt make that.", target: 2, reward_item: "baf2:logic_board", reward_count: 8, highlight_item: Some("baf2:assembler"), goals: &[QuestGoal::AssemblerMakes(&["baf2:logic_board"])] },
    QuestDef { id: "s2_reach_s3", is_side: false, phase: 7, title: "Reach Starwright Stage 3", objective: "Stage 3: a bigger island with room for more machines, a Gold Trophy and another ring on the spire.", target: 1, reward_item: "baf2:gold_trophy", reward_count: 1, highlight_item: None, goals: &[QuestGoal::CoreTier(8)] },
    // Stage 3: Gilded (3)
    QuestDef { id: "s3_engines_cells", is_side: false, phase: 8, title: "Engines on Cells", objective: "Stage 4's Charge draws power every second: keep 2 Volt Engines burning Cells, with an Assembler set to make them.", target: 2, reward_item: "baf2:voltite_cell", reward_count: 8, highlight_item: Some("baf2:volt_engine"), goals: &[QuestGoal::All(&[(QuestGoal::Burning(&["baf2:volt_engine"]), 2), (QuestGoal::AssemblerMakes(&["baf2:voltite_cell"]), 1)])] },
    QuestDef { id: "s3_cell_buffer", is_side: false, phase: 8, title: "A Cell Buffer", objective: "Stage 4's Charge wants Cells at a steady 20 a minute: bank 20 in a Silo and let a Belt Loader feed the Core.", target: 2, reward_item: "baf2:belt_loader", reward_count: 2, highlight_item: Some("baf2:belt_loader"), goals: &[QuestGoal::All(&[(QuestGoal::Stored(&["baf2:voltite_cell"]), 20), (QuestGoal::Built(&["baf2:belt_loader", "baf2:fast_loader", "baf2:express_loader"]), 1)]), QuestGoal::CoreTier(9)] },
    QuestDef { id: "s3_reach_s4", is_side: false, phase: 8, title: "Reach Starwright Stage 4", objective: "Stage 4: a bigger island with room for more machines, a Diamond Trophy and another ring on the spire.", target: 1, reward_item: "baf2:diamond_trophy", reward_count: 1, highlight_item: None, goals: &[QuestGoal::CoreTier(9)] },
    // Stage 4: Charged (3)
    QuestDef { id: "s4_three_lines", is_side: false, phase: 9, title: "Three Lines In", objective: "Stage 5's Charge needs three items belted in at once, plus power.", target: 1, reward_item: "baf2:fast_belt", reward_count: 16, highlight_item: None, goals: &[QuestGoal::CoreCharge(10)] },
    QuestDef { id: "s4_power_budget", is_side: false, phase: 9, title: "One Power Budget", objective: "Three lines and a Charge share one power store: make it big enough to hold the Charge to its halfway mark.", target: 1, reward_item: "baf2:charge_vault", reward_count: 2, highlight_item: None, goals: &[QuestGoal::CoreChargeHalf(10)] },
    QuestDef { id: "s4_reach_s5", is_side: false, phase: 9, title: "Reach Starwright Stage 5", objective: "Stage 5, the Star Core: the last ring on the spire, a Moonstone Trophy and the Star Forge.", target: 1, reward_item: "baf2:moonstone_trophy", reward_count: 1, highlight_item: None, goals: &[QuestGoal::CoreTier(10)] },
    // Stage 5: Star Core (4)
    QuestDef {
        id: "s5_star_forge",
        is_side: false,
        phase: 10,
        title: "The Star Forge",
        objective: "The Star Core lights the Star Forge: fill its first order at the Forge Hopper. Each one is bigger than the last, and pays.",
        target: 1,
        reward_item: "baf2:starframe",
        reward_count: 2,
        highlight_item: None,
        goals: &[QuestGoal::ForgeDeliveries],
    },
    QuestDef {
        id: "s5_isotope_comet",
        is_side: false,
        phase: 10,
        title: "The Isotope Comet",
        objective: "Get Raw Uranium or a Uranium Deposit Seed. Breaking an Isotope Comet Heart also counts. Use a Starbore Drill in the Impact Field.",
        target: 1,
        reward_item: "baf2:deposit_seed_uranium",
        reward_count: 1,
        highlight_item: Some("baf2:raw_uranium"),
        goals: &[
            QuestGoal::Did(QuestEvent::CometHeartBroken),
            QuestGoal::Have(&["baf2:raw_uranium", "baf2:deposit_seed_uranium"]),
        ],
    },
    QuestDef {
        id: "s5_uranium_line",
        is_side: false,
        phase: 10,
        title: "A Uranium Line",
        objective: "Get Uranium Grit or reach tier 11. Plant the seed, drill the deposit and crush the raw uranium.",
        target: 1,
        reward_item: "baf2:uranium_grit",
        reward_count: 12,
        highlight_item: Some("baf2:uranium_grit"),
        goals: &[QuestGoal::Have(&["baf2:uranium_grit"]), QuestGoal::CoreTier(11)],
    },
    QuestDef {
        id: "s5_reach_a1",
        is_side: false,
        phase: 10,
        title: "Reach Atomic 1",
        objective: "Atomic 1, Isotope: the Atomic Bench, Batteries, two Uranium Deposits and a bigger island.",
        target: 1,
        reward_item: "baf2:atomic_bench",
        reward_count: 1,
        highlight_item: None,
        goals: &[QuestGoal::CoreTier(11)],
    },
    // Atomic 1: Isotope (2)
    QuestDef {
        id: "a1_pellet_line",
        is_side: false,
        phase: 11,
        title: "The Pellet Line",
        objective: "Get a Uranium Pellet or reach tier 12. Supply water to the Centrifuge and process Uranium Grit to make fuel.",
        target: 1,
        reward_item: "baf2:uranium_pellet",
        reward_count: 8,
        highlight_item: Some("baf2:uranium_pellet"),
        goals: &[QuestGoal::Have(&["baf2:uranium_pellet"]), QuestGoal::CoreTier(12)],
    },
    QuestDef {
        id: "a1_reach_a2",
        is_side: false,
        phase: 11,
        title: "Reach Atomic 2",
        objective: "Atomic 2, Fission: the reactor, the Jetpack, Mob Farms, another Uranium Deposit and a bigger island.",
        target: 1,
        reward_item: "baf2:reactor_blueprint",
        reward_count: 1,
        highlight_item: None,
        goals: &[QuestGoal::CoreTier(12)],
    },
    // Atomic 2: Fission (4)
    QuestDef { id: "a2_energy_store", is_side: false, phase: 12, title: "Energy Store", objective: "Build a Battery to store the power your reactor will make: 8 Battery Cells in a cube, 2 on each side.", target: 8, reward_item: "baf2:battery_cell", reward_count: 4, highlight_item: Some("baf2:battery_cell"), goals: &[QuestGoal::Built(&["baf2:battery_cell"])] },
    QuestDef { id: "a2_build_reactor", is_side: false, phase: 12, title: "Build a Reactor", objective: "Build a reactor block by block: once its shell is closed with a port and fuel inside, it is ready to turn Uranium Pellets and water into power.", target: 1, reward_item: "baf2:uranium_pellet", reward_count: 16, highlight_item: Some("baf2:reactor_blueprint"), goals: &[QuestGoal::ReactorBuilt] },
    QuestDef { id: "a2_reactor_online", is_side: false, phase: 12, title: "Reactor Online", objective: "Collect a Spent Pellet, extract one by belt or reach tier 13. The reactor needs water and fuel.", target: 1, reward_item: "baf2:spent_pellet", reward_count: 4, highlight_item: Some("baf2:spent_pellet"), goals: &[QuestGoal::Have(&["baf2:spent_pellet"]), QuestGoal::Did(QuestEvent::SpentPelletBelted), QuestGoal::CoreTier(13)] },
    QuestDef { id: "a2_reach_a3", is_side: false, phase: 12, title: "Reach Atomic 3", objective: "Atomic 3, Critical: Overdrive, Express Belts, the Dense Silo, the Advanced Coupler, another Uranium Deposit and a bigger island.", target: 1, reward_item: "baf2:advanced_coupler", reward_count: 2, highlight_item: None, goals: &[QuestGoal::CoreTier(13)] },
    // Atomic 3: Critical (3)
    QuestDef { id: "a3_bigger_reactor", is_side: false, phase: 13, title: "A Bigger Reactor", objective: "Grow your reactor so it can make 12,000 power a second, enough for Atomic 4's Charge.", target: 1, reward_item: "baf2:fuel_rod", reward_count: 4, highlight_item: None, goals: &[QuestGoal::Did(QuestEvent::ReactorPower12k)] },
    QuestDef { id: "a3_cryo_coolant", is_side: false, phase: 13, title: "Cryo Coolant", objective: "Mix water and Biomass into Cryo Coolant and run your reactor on it: it drinks a fifth as much, and its Coolant Channels cool twice as well.", target: 1, reward_item: "baf2:coolant_channel", reward_count: 4, highlight_item: Some("baf2:coolant_mixer"), goals: &[QuestGoal::Did(QuestEvent::ReactorOnCryo), QuestGoal::CoreTier(14)] },
    QuestDef { id: "a3_reach_a4", is_side: false, phase: 13, title: "Reach Atomic 4", objective: "Atomic 4, Collider: the Collider and its Lasers, the Wireless Terminal, another Uranium Deposit and a bigger island.", target: 1, reward_item: "baf2:focus_lens", reward_count: 4, highlight_item: None, goals: &[QuestGoal::CoreTier(14)] },
    // Atomic 4: Collider (3)
    QuestDef { id: "a4_collider", is_side: false, phase: 14, title: "The Collider", objective: "Get Nova Matter or reach tier 15. Aim lasers at the Collider to produce it.", target: 1, reward_item: "baf2:nova_matter", reward_count: 1, highlight_item: Some("baf2:collider"), goals: &[QuestGoal::Have(&["baf2:nova_matter"]), QuestGoal::CoreTier(15)] },
    QuestDef { id: "a4_more_lasers", is_side: false, phase: 14, title: "More Lasers", objective: "Each Laser you add makes Nova Matter faster: with all 4, one comes every minute.", target: 4, reward_item: "baf2:glow_dust", reward_count: 16, highlight_item: Some("baf2:laser"), goals: &[QuestGoal::Built(&["baf2:laser"])] },
    QuestDef { id: "a4_reach_a5", is_side: false, phase: 14, title: "Reach Atomic 5", objective: "Atomic 5, the Nova Core: Nova gear, the Nova Coupler, a Deposit Seed (Uranium) and the top of the Atomic Spire.", target: 1, reward_item: "baf2:nova_coupler", reward_count: 2, highlight_item: None, goals: &[QuestGoal::CoreTier(15)] },
    // Atomic 5: Nova Core (2)
    QuestDef { id: "a5_nova_gear", is_side: false, phase: 15, title: "Nova Gear", objective: "Craft Nova gear, the strongest there is, and try it out: your first Matter order at the Forge Hopper takes 1 Nova Matter and pays 2.", target: 1, reward_item: "baf2:nova_matter", reward_count: 1, highlight_item: Some("baf2:nova_blade"), goals: &[QuestGoal::Have(&["baf2:nova_blade", "baf2:nova_multitool", "baf2:nova_wrench", "baf2:nova_helmet", "baf2:nova_chestplate", "baf2:nova_leggings", "baf2:nova_boots", "baf2:nova_gauntlets", "baf2:nova_jetpack", "baf2:nova_bomb"])] },
    QuestDef { id: "a5_first_matter", is_side: false, phase: 15, title: "First Matter Order", objective: "Fill a Matter order: belt its Plutonium Pellets and Glow Dust into the Forge Hopper, and hand over its Nova Matter yourself. It pays the Nova Trophy and 2 Nova Matter.", target: 1, reward_item: "baf2:nova_trophy", reward_count: 1, highlight_item: Some("baf2:plutonium_pellet"), goals: &[QuestGoal::Did(QuestEvent::MatterOrderFilled)] },
];

/// All 26 Minefactory Side Quests across Tiers 1..A5.
pub const SIDE_QUESTS: &[QuestDef] = &[
    // T1 (1)
    QuestDef { id: "sq_wood_on_tap", is_side: true, phase: 1, title: "Wood on Tap", objective: "Set a Tree Cutter with its back to a tree or a sapling: it cuts the tree log by log, and the stump replants itself.", target: 1, reward_item: "minecraft:oak_log", reward_count: 16, highlight_item: Some("baf2:tree_cutter"), goals: &[QuestGoal::Did(QuestEvent::TreeCutterCut)] },
    // T2 (3)
    QuestDef { id: "sq_up_a_level", is_side: true, phase: 2, title: "Up a Level", objective: "Belt Lifts and Belt Drops carry items up and down a level, so lines can stack and save room.", target: 2, reward_item: "baf2:belt_lift", reward_count: 4, highlight_item: Some("baf2:belt_lift"), goals: &[QuestGoal::Built(&["baf2:belt_lift", "baf2:belt_drop"])] },
    QuestDef { id: "sq_grow_deposit", is_side: true, phase: 2, title: "Grow a Deposit", objective: "Deposit Seeds from the Wilds grow new deposits on your island that never run out.", target: 1, reward_item: "baf2:deposit_seed_copper", reward_count: 1, highlight_item: None, goals: &[QuestGoal::Did(QuestEvent::DepositSeedPlanted)] },
    QuestDef { id: "sq_small_harvest", is_side: true, phase: 2, title: "A Small Harvest", objective: "Plant wheat in the 3x3 field behind a Crop Harvester: it cuts the ripe wheat for you, and a Smelter bakes 2 Wheat into Bread.", target: 3, reward_item: "minecraft:bread", reward_count: 8, highlight_item: Some("baf2:crop_harvester"), goals: &[QuestGoal::All(&[(QuestGoal::Built(&["baf2:crop_harvester"]), 1), (QuestGoal::Did(QuestEvent::WheatHarvested), 1), (QuestGoal::Have(&["minecraft:bread"]), 1)])] },
    // T3 (3)
    QuestDef { id: "sq_bulk_storage", is_side: true, phase: 3, title: "Bulk Storage", objective: "A Storage Silo holds up to 4096 of one item, far more than a chest: set one down, with a Belt Loader to feed a machine from it.", target: 2, reward_item: "baf2:belt_loader", reward_count: 2, highlight_item: Some("baf2:storage_silo"), goals: &[QuestGoal::All(&[(QuestGoal::Built(&["baf2:storage_silo", "baf2:dense_silo"]), 1), (QuestGoal::Built(&["baf2:belt_loader", "baf2:fast_loader", "baf2:express_loader"]), 1)])] },
    QuestDef { id: "sq_armed_deep", is_side: true, phase: 3, title: "Armed for the Deep", objective: "The Arc Caster hits creatures up to 20 blocks away, using your island's power: try it on one.", target: 1, reward_item: "baf2:voltite_cell", reward_count: 2, highlight_item: Some("baf2:arc_caster"), goals: &[QuestGoal::Did(QuestEvent::ArcCasterHit)] },
    QuestDef { id: "sq_old_works", is_side: true, phase: 3, title: "The Old Works", objective: "The Forge Citadel stands in the Forge Marsh: beat the keepers of one of its chests, then open it for Machine Parts.", target: 1, reward_item: "baf2:machine_parts", reward_count: 6, highlight_item: Some("baf2:machine_parts"), goals: &[QuestGoal::Did(QuestEvent::OldWorksOpened)] },
    // T4 (3)
    QuestDef { id: "sq_grow_voltite", is_side: true, phase: 4, title: "Grow Voltite", objective: "A Voltite Seed grows a deposit on your island that never runs out.", target: 1, reward_item: "baf2:raw_voltite", reward_count: 8, highlight_item: Some("baf2:deposit_seed_voltite"), goals: &[QuestGoal::Did(QuestEvent::VoltiteSeedPlanted)] },
    QuestDef { id: "sq_there_and_back", is_side: true, phase: 4, title: "There and Back", objective: "Use the Homing Beacon in the Wilds to come home, then use it again: it takes you back to the same spot.", target: 1, reward_item: "baf2:voltite_cell", reward_count: 2, highlight_item: Some("baf2:homing_beacon"), goals: &[QuestGoal::Did(QuestEvent::HomingReturn)] },
    QuestDef { id: "sq_pull_charm", is_side: true, phase: 4, title: "Pull Charm", objective: "Keep the Pull Charm in your inventory or hotbar to attract nearby drops.", target: 1, reward_item: "baf2:fast_belt", reward_count: 8, highlight_item: Some("baf2:pull_charm"), goals: &[QuestGoal::Have(&["baf2:pull_charm"])] },
    // T5 (2)
    QuestDef { id: "sq_comet_shards", is_side: true, phase: 5, title: "Comet Shards", objective: "8 Comet Shards make a Comet Core, so you don't need to catch a whole comet.", target: 8, reward_item: "baf2:comet_shard", reward_count: 8, highlight_item: Some("baf2:comet_shard"), goals: &[QuestGoal::Have(&["baf2:comet_shard"])] },
    QuestDef { id: "sq_suit_up", is_side: true, phase: 5, title: "Suit Up", objective: "Armour that runs on your island's power: the Chestplate's Barrier soaks up hits in the Wilds.", target: 1, reward_item: "baf2:voltplate_helmet", reward_count: 1, highlight_item: Some("baf2:voltplate_chestplate"), goals: &[QuestGoal::Have(&["baf2:voltplate_chestplate"])] },
    // S1 (1)
    QuestDef { id: "sq_crossing", is_side: true, phase: 6, title: "Crossing", objective: "A Belt Tunnel takes a line under up to 4 blocks, so two lines can cross.", target: 2, reward_item: "baf2:belt_tunnel", reward_count: 4, highlight_item: Some("baf2:belt_tunnel"), goals: &[QuestGoal::Built(&["baf2:belt_tunnel"])] },
    // A1 (1)
    QuestDef { id: "sq_synthesizer", is_side: true, phase: 11, title: "The Synthesizer", objective: "A Synthesizer grows plants from Biomass, water and power: pick one and let it make it.", target: 1, reward_item: "baf2:biomass", reward_count: 16, highlight_item: Some("baf2:synthesizer"), goals: &[QuestGoal::Did(QuestEvent::PlantSynthesized)] },
    // A2 (3)
    QuestDef { id: "sq_hands_off", is_side: true, phase: 12, title: "Hands Off", objective: "Let belts carry your reactor's Spent Pellets away, so you never tap them out by hand.", target: 1, reward_item: "baf2:reactor_port", reward_count: 2, highlight_item: None, goals: &[QuestGoal::Did(QuestEvent::SpentPelletBelted)] },
    QuestDef { id: "sq_lift_off", is_side: true, phase: 12, title: "Lift Off", objective: "Fly with a Jetpack for 10 seconds in all: hold it and keep using it to climb.", target: 10, reward_item: "baf2:charging_pad", reward_count: 1, highlight_item: Some("baf2:jetpack"), goals: &[QuestGoal::Did(QuestEvent::JetpackSecond)] },
    QuestDef { id: "sq_mob_farming", is_side: true, phase: 12, title: "Mob Farming", objective: "Cage a Wilds mob, put it in a Mob Farm and collect its drops on your island's power.", target: 1, reward_item: "baf2:mob_cage", reward_count: 2, highlight_item: Some("baf2:mob_farm"), goals: &[QuestGoal::MobFarmStocked] },
    // A3 (3)
    QuestDef { id: "sq_overdrive", is_side: true, phase: 13, title: "Overdrive", objective: "Push a reactor past its limits for a minute: more power, more heat.", target: 60, reward_item: "baf2:uranium_pellet", reward_count: 16, highlight_item: Some("baf2:reactor_core"), goals: &[QuestGoal::Did(QuestEvent::OverdriveSecond)] },
    QuestDef { id: "sq_express_lines", is_side: true, phase: 13, title: "Express Lines", objective: "Express Belts carry 12 items a second, 3x a Conveyor Belt.", target: 16, reward_item: "baf2:express_belt", reward_count: 8, highlight_item: Some("baf2:express_belt"), goals: &[QuestGoal::Built(&["baf2:express_belt"])] },
    QuestDef { id: "sq_dense_storage", is_side: true, phase: 13, title: "Dense Storage", objective: "A Dense Silo holds up to 131072 of one item, 32 Storage Silos in one block.", target: 1, reward_item: "baf2:fast_loader", reward_count: 2, highlight_item: Some("baf2:dense_silo"), goals: &[QuestGoal::Built(&["baf2:dense_silo"])] },
    // A4 (2)
    QuestDef { id: "sq_wireless_storage", is_side: true, phase: 14, title: "Wireless Storage", objective: "A Wireless Terminal shows everything in your island's Silos: take something out with it.", target: 1, reward_item: "baf2:dense_silo", reward_count: 1, highlight_item: Some("baf2:wireless_terminal"), goals: &[QuestGoal::Did(QuestEvent::TerminalTake)] },
    QuestDef { id: "sq_call_comet", is_side: true, phase: 14, title: "Call a Comet", objective: "A Comet Beacon calls a guarded Isotope Comet down near you in the Wilds, whenever you like.", target: 1, reward_item: "baf2:comet_beacon", reward_count: 1, highlight_item: Some("baf2:comet_beacon"), goals: &[QuestGoal::Did(QuestEvent::CometCalled)] },
    // A5 (4)
    QuestDef { id: "sq_full_plate", is_side: true, phase: 15, title: "Full Plate", objective: "Collect a Voltplate or Nova helmet, chestplate, leggings, boots and gauntlets. Keep the gauntlets in your bag and wear the other four pieces.", target: 5, reward_item: "baf2:nova_matter", reward_count: 1, highlight_item: Some("baf2:voltplate_gauntlets"), goals: &[QuestGoal::All(&[(QuestGoal::Have(&["baf2:voltplate_helmet", "baf2:nova_helmet"]), 1), (QuestGoal::Have(&["baf2:voltplate_chestplate", "baf2:nova_chestplate"]), 1), (QuestGoal::Have(&["baf2:voltplate_leggings", "baf2:nova_leggings"]), 1), (QuestGoal::Have(&["baf2:voltplate_boots", "baf2:nova_boots"]), 1), (QuestGoal::Have(&["baf2:voltplate_gauntlets", "baf2:nova_gauntlets"]), 1)])] },
    QuestDef { id: "sq_one_tool", is_side: true, phase: 15, title: "One Tool", objective: "One tool for stone, wood and dirt: keep it in hand.", target: 1, reward_item: "baf2:star_alloy", reward_count: 8, highlight_item: Some("baf2:nova_multitool"), goals: &[QuestGoal::Have(&["baf2:nova_multitool"])] },
    QuestDef { id: "sq_nova_speed", is_side: true, phase: 15, title: "Nova Speed", objective: "A Nova Coupler runs a Smelter or Alloy Kiln 8 times as fast on 128 power a second: fit one.", target: 1, reward_item: "baf2:nova_coupler", reward_count: 1, highlight_item: Some("baf2:nova_coupler"), goals: &[QuestGoal::Coupled(3)] },
    QuestDef { id: "sq_silos_to_go", is_side: true, phase: 15, title: "Silos to Go", objective: "A Pocket Terminal takes from your island's Silos wherever you are: take something out with it.", target: 1, reward_item: "baf2:dense_silo", reward_count: 2, highlight_item: Some("baf2:pocket_terminal"), goals: &[QuestGoal::Did(QuestEvent::PocketTerminalTake)] },
];

