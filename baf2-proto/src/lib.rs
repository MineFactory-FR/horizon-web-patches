//! Minefactory — Shared Protocol, Recipes & UI Snapshots.
//!
//! Used identically by `horizon-baf2-server` (native dedicated server) and
//! `horizon-baf2-ui` (native Horizon WebGPU client UI on native & `wasm32`).

pub mod admin;
pub use admin::*;
pub mod chat;
pub mod patch_notes;
pub mod wilds_map;

pub mod achievements;
pub mod islands;
pub mod machines;
pub mod protocol;
pub mod quests;
pub mod recipes;
pub mod tiers;
pub mod wilds;

pub use achievements::*;
pub use islands::*;
pub use machines::*;
pub use protocol::*;
pub use quests::*;
pub use recipes::*;
pub use tiers::*;
pub use wilds::*;
pub use patch_notes::{
    PATCH_NOTES, PATCH_NOTES_JOURNAL_MAX, PATCH_NOTES_MANIFEST_EPOCH, PatchNote, PatchNoteCategory,
    PatchNoteEntry, format_date_label, format_heading, latest_patch_note, merge_patch_notes,
    patch_note_entries, resolve_patch_notes,
};

/// Bidirectional optional Horizon payload channel carrying JSON-encoded `HudSync` / `UiAction`.
pub const BAF2_SYNC_CHANNEL: &str = "baf2_sync:v2";

/// Dimension IDs for the 3-map + transit multiplayer architecture (`ADR-0010`).
pub const DIM_ISLANDS: &str = "minecraft:overworld";
pub const DIM_HUB: &str = "baf2_engine:hub";
pub const DIM_WILDS_TEMPLATE: &str = "baf2_engine:wilds";
pub const DIM_WILDS_A: &str = "baf2_engine:wilds_a";
pub const DIM_WILDS_B: &str = "baf2_engine:wilds_b";
pub const DIM_WILDS_TRANSIT: &str = "baf2_engine:wilds_transit";

/// Contiguous chunk-aligned dynamic island cell width (`12 × 16 = 192` blocks, exact `12×12 = 144` chunks).
/// Local X/Z coords inside any island cell span `[-96 ..= +95]` around the slot anchor, flush with
/// adjacent cells (`+95 | +96`) so two neighbor bridges meet with zero block gap and ZERO shared
/// chunks between adjacent islands (`161` max T15 diameter + `31` blocks void gap = `192`).
pub const ISLAND_CELL_SIZE: i32 = 192;
pub const ISLAND_CELL_MIN_OFFSET: i32 = -96;
pub const ISLAND_CELL_MAX_OFFSET: i32 = 95;
pub const ISLAND_SURFACE_Y: i32 = 64;
pub const ISLAND_BUILD_MIN_Y: i32 = 36;
pub const ISLAND_BUILD_MAX_Y: i32 = 255;
/// Altitude on Map Îles where the sky smoothly starts darkening into pitch-black abyss (`ADR-0012`).
pub const ISLAND_VOID_DARKEN_START_Y: f64 = 54.0;
/// Altitude on Map Îles where the player is seamlessly swapped into `The Wilds` at peak black (`ADR-0012`).
pub const ISLAND_VOID_WARP_Y: f64 = -28.0;
/// Drop altitude above the target Wilds surface for the reverse `black -> blue sky` free-fall reveal.
pub const WILDS_SKYFALL_ENTRY_HEIGHT: f64 = 65.0;
/// Drop altitude above the target Wilds surface when entering via Drop Pad, `/wilds`, or 3h reset.
pub const WILDS_DROP_PAD_ENTRY_HEIGHT: f64 = 20.0;
/// Continuous downward velocity applied cleanly AFTER `Respawn` across the peak-black swap (`blocks/tick`).
pub const WILDS_SKYFALL_VELOCITY_Y: f64 = -1.15;
/// PvP combat-tag duration (`15 s` = `300 ticks`) blocking escape teleports (`/home`, `/hub`, `/visit`, etc.).
pub const PVP_COMBAT_TAG_TICKS: u64 = 300;
/// Post-combat-log lockout duration (`60 s` = `1200 ticks`) for `/back` and returning to The Wilds.
pub const PVP_COMBAT_LOG_LOCK_TICKS: u64 = 1200;
/// Anti-revenge lockout duration (`90 s` = `1800 ticks`) for `/back` after a PvP death or combat-tagged exit.
pub const PVP_BACK_REVENGE_LOCK_TICKS: u64 = 1800;

/// Half the side of the Wild (`1536 x 1536` blocks, `[-768 ..= +767]`, closed by the native world border).
pub const WILDS_HALF_SIZE: i32 = 768;
/// Default automatic full Wilds regeneration cycle (`3 hours` = `10,800 s`).
pub const WILDS_RESET_INTERVAL_SECS: i64 = 3 * 3600;
/// The biomes of the Wild where PvP and fall damage are on (`Monts Fendus`, `Plateau des Cendres`,
/// `Champ d'Impact`). A player never lands in one: they walk into it.
pub const PVP_WILDS_BIOME_INDICES: &[u8] = &[2, 5, 6];

/// Per-map dynamic server view distances (`ADR-0010` — focus on own island early game, organic neighbor
/// discovery around mid-tier `r=42`, panoramic exploration in `The Wilds`, ultra-light Hub/Transit).
pub const VIEW_DIST_HUB: i32 = 6;
pub const VIEW_DIST_ISLANDS: i32 = 8;
pub const VIEW_DIST_WILDS: i32 = 12;
pub const VIEW_DIST_TRANSIT: i32 = 4;


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coupled_machine_takes_no_fuel() {
        for machine in ["baf2:smelter", "baf2:crusher", "baf2:alloy_kiln", "baf2:burner_drill", "baf2:tree_cutter"] {
            let fuel = fuel_slot_of(machine).unwrap();
            assert!(coupled_slot_refuses(machine, fuel, "minecraft:coal"), "{machine}");
            assert!(coupled_slot_refuses(machine, fuel, "minecraft:oak_log"), "{machine}");
        }
        assert!(!coupled_slot_refuses("baf2:smelter", 0, "minecraft:raw_iron"));
        // Coal goes among the ingredients only where a recipe takes it.
        for machine in ["baf2:smelter", "baf2:crusher", "baf2:alloy_kiln"] {
            let cooks_coal = machine_rows_taking(machine, "minecraft:coal").next().is_some();
            assert_eq!(coupled_slot_refuses(machine, 0, "minecraft:coal"), !cooks_coal, "{machine}");
        }
        assert!(!coupled_slot_refuses("baf2:generator", 0, "minecraft:coal"), "no fuel slot of its own");
    }

    fn all_quests() -> impl Iterator<Item = &'static QuestDef> {
        MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter())
    }

    fn recipe_tier(item: &str) -> Option<u32> {
        BENCH_RECIPES
            .iter()
            .filter(|r| r.output_item == item)
            .map(|r| r.min_tier)
            .min()
    }

    #[test]
    fn every_step_reads_in_english_and_travels_as_data() {
        let place = QuestStep::new(StepVerb::Place, "baf2:burner_drill").at("baf2:iron_deposit");
        assert_eq!(place.label_en(), "Place Burner Drill on the Iron Deposit");
        assert_eq!(
            QuestStep::new(StepVerb::Place, "baf2:press").label_en(),
            "Place Press on island"
        );
        let craft = QuestStep::new(StepVerb::Craft, "baf2:gear").times(4).at("baf2:parts_bench");
        assert_eq!(craft.label_en(), "Craft 4x Gear at Parts Bench");
        // A step about a place alone names the place; a hint the client may not know still reads.
        let open = QuestStep::new(StepVerb::Open, "").at("baf2:homestead_core");
        assert_eq!(open.label_en(), "Open Homestead Core");
        let cutter = QuestStep::new(StepVerb::Place, "baf2:tree_cutter").hint("back_to_tree");
        assert_eq!(cutter.label_en(), "Place Tree Cutter on island (its back to a tree)");
        assert_eq!(QuestStep::hint_en("unknown_key"), "");
        // An older client reads the step as text, a newer one as data: both come in one sync.
        let wp = QuestWaypoint3D::step([0.5, 65.5, 0.5], place.clone());
        assert_eq!(wp.label, place.label_en());
        let json = serde_json::to_string(&wp).unwrap();
        assert_eq!(serde_json::from_str::<QuestWaypoint3D>(&json).unwrap(), wp);
        let old: QuestWaypoint3D =
            serde_json::from_str(r#"{"target":[0.5,65.5,0.5],"label":"Open Homestead Core"}"#).unwrap();
        assert_eq!(old.step, QuestStep::default());
    }

    #[test]
    fn every_quest_says_what_completes_it() {
        let mut ids = std::collections::BTreeSet::new();
        for quest in all_quests() {
            assert!(ids.insert(quest.id), "{} is defined twice", quest.id);
            assert!(!quest.goals.is_empty(), "{} has no goal: it could never complete", quest.id);
            assert!(quest.target >= 1, "{} asks for nothing", quest.id);
            assert!((1..=MAX_CORE_TIER).contains(&quest.phase), "{} has no tier", quest.id);
            assert!(
                quest.target == 1 || quest.chip_item().is_some(),
                "{} counts to {} with nothing on screen to show it",
                quest.id,
                quest.target
            );
            assert_eq!(find_quest(quest.id).map(|q| q.id), Some(quest.id));
        }
    }

    /// Checks that `wanted` of `goal` is something an island at the quest's tier can do.
    fn check_goal(quest: &QuestDef, goal: &QuestGoal, wanted: u32) {
        assert!(wanted > 0, "{} asks for nothing", quest.id);
        let placeable = |blocks: &[&str]| {
            assert!(!blocks.is_empty(), "{} names no block", quest.id);
            for block in blocks {
                assert!(recipe_tier(block).is_some(), "{}: no bench makes {block}", quest.id);
            }
            assert!(
                blocks.iter().any(|b| recipe_tier(b).is_some_and(|t| t <= quest.phase)),
                "{}: none of {blocks:?} can be made at tier {}",
                quest.id,
                quest.phase
            );
        };
        match *goal {
            QuestGoal::Built(blocks) | QuestGoal::Burning(blocks) => placeable(blocks),
            QuestGoal::Have(items) | QuestGoal::Stored(items) => {
                assert!(!items.is_empty(), "{} names no item", quest.id);
                // An item no bench makes comes from a machine or from the Wilds.
                assert!(
                    items.iter().any(|i| recipe_tier(i).is_none_or(|t| t <= quest.phase)),
                    "{}: none of {items:?} can be made at tier {}",
                    quest.id,
                    quest.phase
                );
            }
            QuestGoal::DrillsOn(deposits) => {
                assert!(
                    wanted as usize <= deposits.len(),
                    "{} wants drills on {wanted} deposits and names {}",
                    quest.id,
                    deposits.len()
                );
                for deposit in deposits {
                    assert!(deposit.ends_with("_deposit"), "{}: {deposit}", quest.id);
                }
            }
            QuestGoal::CoreTier(tier) | QuestGoal::CoreCharge(tier) | QuestGoal::CoreChargeHalf(tier) => {
                assert!(
                    (2..=MAX_CORE_TIER).contains(&tier) && tier <= quest.phase + 1,
                    "{}: tier {tier} cannot be reached from tier {}",
                    quest.id,
                    quest.phase
                );
            }
            QuestGoal::AssemblerMakes(items) => {
                assert!(!items.is_empty(), "{} names no item", quest.id);
                for item in items {
                    assert!(ASSEMBLER_TARGETS.contains(item), "{}: no Assembler makes {item}", quest.id);
                }
            }
            QuestGoal::Coupled(level) => {
                assert!((1..=3).contains(&level), "{}: no Coupler of level {level}", quest.id);
            }
            QuestGoal::MobFarmStocked => placeable(&["baf2:mob_farm"]),
            QuestGoal::CoreFed | QuestGoal::ReactorBuilt | QuestGoal::ForgeDeliveries => {}
            QuestGoal::Did(event) => {
                assert!(
                    QuestEvent::ALL.contains(&event),
                    "{}: {event:?} is missing from QuestEvent::ALL",
                    quest.id
                );
            }
            QuestGoal::All(_) => panic!("{}: steps inside a step", quest.id),
        }
    }

    #[test]
    fn every_quest_goal_can_be_met_at_the_tier_that_opens_it() {
        for quest in all_quests() {
            for (i, goal) in quest.goals.iter().enumerate() {
                let QuestGoal::All(steps) = goal else {
                    check_goal(quest, goal, quest.target);
                    continue;
                };
                // The count on the card is the number of steps done, and the guide shows the first
                // goal only: a quest with steps lists them first.
                assert_eq!(i, 0, "{}: its steps are not its first goal", quest.id);
                assert!(steps.len() >= 2, "{}: a single step is a goal", quest.id);
                assert_eq!(quest.target as usize, steps.len(), "{} does not count its steps", quest.id);
                for (step, wanted) in *steps {
                    check_goal(quest, step, *wanted);
                }
            }
        }
    }

    /// A mission the Core waits for must be open before the tier it guards, and must not itself
    /// be that tier: the island would be stuck for good.
    #[test]
    fn the_core_never_waits_for_a_mission_it_locks() {
        for &(tier, quest_id) in CORE_TIER_MISSIONS {
            let mission = core_tier_mission(tier).unwrap_or_else(|| panic!("no mission {quest_id}"));
            assert!(!mission.is_side && mission.is_open(tier - 1), "{quest_id} opens after tier {tier}");
            let reachable = |goal: &QuestGoal| {
                !matches!(goal, QuestGoal::CoreTier(t) | QuestGoal::CoreCharge(t) | QuestGoal::CoreChargeHalf(t) if *t >= tier)
            };
            assert!(mission.goals.iter().any(reachable), "{quest_id} waits for the Core it holds back");
            assert!(mission.steps().iter().all(|(goal, _)| reachable(goal)), "{quest_id} has a step past the Core");
        }
        assert!(core_tier_mission(10).is_none());
    }

    /// Two quests that complete on the same thing complete in the same second: the second one
    /// teaches nothing and its reward comes for free.
    #[test]
    fn no_two_quests_complete_on_the_same_thing() {
        let quests: Vec<&QuestDef> = all_quests().collect();
        for (i, quest) in quests.iter().enumerate() {
            for other in &quests[i + 1..] {
                assert!(
                    quest.target != other.target || quest.goals != other.goals,
                    "{} and {} complete on the same thing",
                    quest.id,
                    other.id
                );
            }
        }
    }

    #[test]
    fn the_quest_on_screen_is_always_open() {
        // Main quests are listed tier by tier, and each tier ends on the quest that asks for
        // the next one: the first unfinished main quest is then never ahead of the island.
        let mut phase = 1;
        for pair in MAIN_QUESTS.windows(2) {
            let (quest, next) = (&pair[0], &pair[1]);
            assert!(next.phase >= quest.phase, "{} is listed after a later tier", next.id);
            if next.phase != quest.phase {
                assert_eq!(next.phase, quest.phase + 1, "{} skips a tier", next.id);
                assert_eq!(
                    quest.goals,
                    &[QuestGoal::CoreTier(next.phase)],
                    "{} ends tier {} and must ask for tier {}",
                    quest.id,
                    quest.phase,
                    next.phase
                );
            }
            phase = next.phase;
        }
        assert_eq!(MAIN_QUESTS[0].phase, 1);
        assert_eq!(phase, MAX_CORE_TIER);
        assert!(MAIN_QUESTS[0].is_open(0) && MAIN_QUESTS[0].is_open(1));
        assert!(!find_quest("t2_power_up").unwrap().is_open(1));
    }

    #[test]
    fn quest_events_are_named_once_and_each_is_asked_for() {
        let mut keys = std::collections::BTreeSet::new();
        for event in QuestEvent::ALL {
            assert!(keys.insert(event.key()), "{event:?} shares its key");
            assert!(
                all_quests().any(|q| {
                    let asked = QuestGoal::Did(*event);
                    q.goals.contains(&asked) || q.steps().iter().any(|(step, _)| *step == asked)
                }),
                "no quest asks for {event:?}"
            );
        }
    }

    #[test]
    fn the_tracker_counts_what_completes_the_quest() {
        // A quest that counts blocks shows that block, not the item its machines make.
        assert_eq!(find_quest("s1_vat_diamonds").unwrap().chip_item(), Some("baf2:crystal_vat"));
        assert_eq!(find_quest("s1_three_presses").unwrap().chip_item(), Some("baf2:press"));
        assert_eq!(find_quest("t1_glass").unwrap().chip_item(), Some("minecraft:glass"));
        assert_eq!(find_quest("t1_drills").unwrap().chip_item(), Some("baf2:burner_drill"));
        assert_eq!(find_quest("t1_feed_core").unwrap().chip_item(), None);
        // A quest that counts Assemblers or drilled deposits shows the machine to set down.
        assert_eq!(find_quest("s2_row_benches").unwrap().chip_item(), Some("baf2:assembler"));
        assert_eq!(find_quest("s2_second_gold").unwrap().chip_item(), Some("baf2:electric_drill"));
    }

    #[test]
    fn a_fresh_island_is_never_told_it_has_copper_or_wheat() {
        // Copper comes with Core T2 and wheat grows in the farms of the Wild.
        let t1_copper = MAIN_QUESTS.iter().find(|q| q.id == "t1_copper_wilds").unwrap();
        assert!(t1_copper.objective.contains("Wild"));
        let grove = WILDS_BIOMES.iter().find(|b| b.index == 0).unwrap();
        assert!(grove.loot_items.iter().any(|(id, _)| *id == "minecraft:wheat_seeds"));
        assert!(grove.loot_items.iter().any(|(id, _)| *id == "minecraft:raw_copper"));
        assert!(!grove.benefits.contains("graines de départ"));
    }

    #[test]
    fn recipes_cover_all_five_benches_and_phase_gating() {
        assert_eq!(recipes_for_bench("minecraft:crafting_table").len(), 23);
        assert_eq!(recipes_for_bench("baf2:machine_bench").len(), 55);
        assert_eq!(recipes_for_bench("baf2:parts_bench").len(), 15);
        assert_eq!(recipes_for_bench("baf2:tool_bench").len(), 39);
        let bench = recipes_for_bench("baf2:tool_bench");
        for name in ["voltplate_gauntlets", "nova_gauntlets"] {
            assert!(bench.iter().chain(recipes_for_bench("baf2:atomic_bench").iter()).any(|r| r.id == name));
            assert!(!bench.iter().any(|r| r.id == format!("repair_{name}")));
        }
        assert!(coupled_slot_refuses("baf2:coolant_mixer", 0, "baf2:cryo_cell"));
        assert!(!coupled_slot_refuses("baf2:coolant_mixer", 0, "baf2:biomass"));
        assert_eq!(
            recipes_for_bench("baf2:tool_bench")
                .iter()
                .filter(|r| r.id.starts_with("repair_"))
                .count(),
            13
        );
        assert_eq!(recipes_for_bench("baf2:atomic_bench").len(), 17);
        assert_eq!(ASSEMBLER_TARGETS.len(), 30);
        assert_eq!(WILDS_BIOMES.len(), 7);
        assert_eq!(MAIN_QUESTS.len(), 63);
        assert_eq!(SIDE_QUESTS.len(), 26);
        assert_eq!(SYNTHESIZER_PLANTS.len(), 36);
        // Phase 1 hides later crafts cleanly; Tier 15 unlocks all 55 machine recipes!
        let p1_machines = recipes_for_bench_unlocked("baf2:machine_bench", 1);
        let p15_machines = recipes_for_bench_unlocked("baf2:machine_bench", MAX_CORE_TIER);
        assert!(p1_machines.len() < p15_machines.len());
        assert!(p1_machines.iter().all(|r| r.min_tier == 1));
        assert_eq!(p15_machines.len(), 55);
        assert_eq!(classify_block("minecraft:crafting_table"), BlockCategory::CraftingTable);
        assert_eq!(classify_block("minecraft:water"), BlockCategory::Vanilla);
        assert_eq!(classify_block("baf2:graphite_block"), BlockCategory::ReactorPart);
        assert_eq!(classify_block("baf2:fuel_rod"), BlockCategory::ReactorPart);
        assert_eq!(classify_block("baf2:coolant_channel"), BlockCategory::ReactorPart);
        assert_eq!(classify_block("baf2:battery_cell"), BlockCategory::Battery);
        assert_eq!(classify_block("baf2:collider"), BlockCategory::Collider);
        assert_eq!(classify_block("baf2:wireless_terminal"), BlockCategory::Terminal);
        assert_eq!(classify_block("baf2:mob_farm"), BlockCategory::MobFarm);
        assert_eq!(classify_block("baf2:nova_trophy"), BlockCategory::Trophy);
        assert!(machine_pane_theme("baf2:burner_drill").is_some());
        assert!(machine_pane_theme("baf2:assembler").is_some());
        assert!(machine_pane_theme("baf2:condenser").is_some());
    // Minefactory machine UI routing matrix
        assert_eq!(modal_kind_for_block("baf2:charge_vault"), ModalKind::IslandPower);
        assert_eq!(modal_kind_for_block("baf2:charging_pad"), ModalKind::IslandPower);
        assert_eq!(modal_kind_for_block("baf2:solar_panel"), ModalKind::IslandPower);
        assert_eq!(modal_kind_for_block("baf2:reactor_frame"), ModalKind::Reactor);
        assert_eq!(modal_kind_for_block("baf2:reactor_blueprint"), ModalKind::Reactor);
        assert_eq!(modal_kind_for_block("baf2:battery_cell"), ModalKind::Battery);
        assert_eq!(modal_kind_for_block("baf2:collider"), ModalKind::Collider);
        assert_eq!(modal_kind_for_block("baf2:fluid_pipe"), ModalKind::WaterNetwork);
        assert_eq!(modal_kind_for_block("baf2:condenser"), ModalKind::Condenser);
        assert_eq!(machine_menu_for_block("baf2:smelter"), Some(MENU_BURNER_5));
        assert_eq!(machine_menu_for_block("baf2:assembler"), Some(MENU_ASSEMBLER_7));
        assert_eq!(machine_menu_for_block("baf2:mob_farm"), Some(MENU_MOB_7));
        assert_eq!(machine_menu_for_block("baf2:electric_drill"), Some(MENU_DRILL_3));
        assert_eq!(machine_menu_for_block("baf2:generator"), Some(MENU_GEN_1));
        // P0-05: 100% survival reachability guard — ZERO unobtainable `baf2:nova_core` or conflicting duplicates!
        for r in BENCH_RECIPES {
            assert_ne!(r.output_item, "baf2:nova_core", "obsolete nova_core output in {}", r.id);
            for &(ing, qty) in r.ingredients {
                assert!(qty > 0, "zero qty in {}", r.id);
                assert_ne!(ing, "baf2:nova_core", "unobtainable baf2:nova_core in {} (P0-05)", r.id);
            }
        }
        for piece in [
            "baf2:nova_helmet",
            "baf2:nova_chestplate",
            "baf2:nova_gauntlets",
            "baf2:nova_leggings",
            "baf2:nova_boots",
        ] {
            let rec = BENCH_RECIPES
                .iter()
                .find(|r| r.output_item == piece)
                .unwrap_or_else(|| panic!("missing Nova armor recipe {piece}"));
            assert_eq!(rec.min_tier, 15, "{piece} must unlock at tier 15");
            assert!(
                rec.ingredients.iter().any(|&(ing, _)| ing == "baf2:nova_matter"),
                "{piece} must use baf2:nova_matter"
            );
        }
        let colliders: Vec<_> = BENCH_RECIPES
            .iter()
            .filter(|r| r.output_item == "baf2:collider")
            .collect();
        assert_eq!(colliders.len(), 1);
        assert_eq!(colliders[0].min_tier, 14);
        let jetpacks: Vec<_> = BENCH_RECIPES
            .iter()
            .filter(|r| r.output_item == "baf2:jetpack")
            .collect();
        assert_eq!(jetpacks.len(), 1);
        assert_eq!(jetpacks[0].min_tier, 12);
        assert!(block_has_ui("baf2:solar_panel"));
        assert!(block_has_ui("baf2:charging_pad"));
        assert!(block_has_ui("baf2:charge_vault"));
        assert!(!block_has_ui("baf2:reactor_core"));
        assert!(!block_has_ui("baf2:conveyor_belt"));
        assert!(!block_has_ui("baf2:fast_belt"));
        assert!(!block_has_ui("baf2:express_belt"));
        assert!(!block_has_ui("baf2:splitter"));
        assert!(!block_has_ui("baf2:iron_deposit"));
        assert_eq!(machine_accordion_sections("baf2:smelter")[0].rows.len(), 12);
        assert_eq!(machine_accordion_sections("baf2:crusher")[0].rows.len(), 11);
        assert_eq!(machine_accordion_sections("baf2:recycler").len(), 2);
        assert_eq!(machine_accordion_sections("baf2:recycler")[0].rows.len(), 19);
        assert_eq!(machine_accordion_sections("baf2:recycler")[1].rows.len(), 7);
        // Exact 15-tier island & Battery math (2*r + 1 -> 23x23 at T1 up to 161x161 at Nova 5 >= 153!)
        assert_eq!(island_diameter_for_tier(1), 23);
        assert_eq!(island_diameter_for_tier(5), 85);
        assert_eq!(island_diameter_for_tier(10), 125);
        assert_eq!(island_diameter_for_tier(15), 161);
        assert!(island_diameter_for_tier(15) >= 153);
        // Strictly monotonically growing island radius across all 15 Core tiers
        for t in 1..MAX_CORE_TIER {
            assert!(
                island_radius_for_tier(t + 1) > island_radius_for_tier(t),
                "tier {} -> {} must grow island radius",
                t,
                t + 1
            );
        }
        // Every one of the 21 slot-bearing machines has an exact container spec & matching slot coords
        assert_eq!(ALL_SLOT_MACHINE_BLOCKS.len(), 21);
        assert_eq!(ALL_MACHINE_CONTAINER_SPECS.len(), 21);
        for spec in ALL_MACHINE_CONTAINER_SPECS {
            assert!(ALL_SLOT_MACHINE_BLOCKS.contains(&spec.block_id));
            assert_eq!(machine_menu_for_block(spec.block_id), Some(spec.menu_id));
            assert_eq!(slot_coords_for_menu(spec.menu_id).len(), spec.slots);
        }
        assert_eq!(tier_storage_cap(1), 64);
        assert_eq!(tier_storage_cap(3), 96);
        assert_eq!(tier_storage_cap(15), 680);
        assert_eq!(battery_multiblock_capacity(2, 2, 2), 200_000);
        assert_eq!(battery_multiblock_capacity(3, 3, 3), 843_750);
        assert_eq!(battery_multiblock_capacity(4, 4, 4), 2_400_000);
    }

    #[test]
    fn hud_sync_roundtrips_json() {
        let sync = HudSync {
            core_tier: 3,
            core_tier_name: "Electric Age".into(),
            island_power: 1200.0,
            island_power_cap: 5000.0,
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&sync).unwrap();
        let back: HudSync = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back, sync);
    }

    #[test]
    fn format_compact_rate_formats_all_ranges() {
        assert_eq!(format_compact_rate(0), "0");
        assert_eq!(format_compact_rate(705), "705");
        assert_eq!(format_compact_rate(999), "999");
        assert_eq!(format_compact_rate(1_000), "1k");
        assert_eq!(format_compact_rate(1_500), "1.5k");
        assert_eq!(format_compact_rate(58_000), "58k");
        assert_eq!(format_compact_rate(58_200), "58.2k");
        assert_eq!(format_compact_rate(99_950), "100k");
        assert_eq!(format_compact_rate(176_000), "176k");
        assert_eq!(format_compact_rate(421_000), "421k");
        assert_eq!(format_compact_rate(999_499), "999k");
        assert_eq!(format_compact_rate(999_500), "1M");
        assert_eq!(format_compact_rate(1_000_000), "1M");
        assert_eq!(format_compact_rate(1_250_000), "1.25M");
        assert_eq!(format_compact_rate(1_500_000), "1.5M");
        assert_eq!(format_compact_rate(12_500_000), "12.5M");
        assert_eq!(format_compact_rate(125_000_000), "125M");
        assert_eq!(format_compact_rate(999_500_000), "1B");
        assert_eq!(format_compact_rate(1_250_000_000), "1.25B");
    }

    #[test]
    fn fluid_kind_and_reactor_heat_helpers() {
        assert_eq!(fluid_kind_key(0), "empty");
        assert_eq!(fluid_kind_key(1), "water");
        assert_eq!(fluid_kind_key(2), "cryo");
        assert_eq!(fluid_kind_key(99), "cryo");

        assert_eq!(fluid_kind_label(0), "Empty");
        assert_eq!(fluid_kind_label(1), "Water");
        assert_eq!(fluid_kind_label(2), "Cryo Coolant");
        assert_eq!(fluid_kind_label(99), "Cryo Coolant");

        assert_eq!(reactor_heat_label(0), "cold");
        assert_eq!(reactor_heat_label(49), "cold");
        assert_eq!(reactor_heat_label(50), "warm");
        assert_eq!(reactor_heat_label(89), "warm");
        assert_eq!(reactor_heat_label(90), "hot");
        assert_eq!(reactor_heat_label(99), "hot");
        assert_eq!(reactor_heat_label(100), "critical");
        assert_eq!(reactor_heat_label(120), "critical");
    }

    #[test]
    fn reactor_snapshot_and_new_protocol_fields_roundtrip_json() {
        let snap = ReactorSnapshot {
            origin_pos: [10, 64, -4],
            min_pos: [8, 64, -6],
            dims: [5, 5, 5],
            valid: true,
            diagnostic: "OK".into(),
            running: true,
            overheating: false,
            control_rods: 20,
            temp_c: 640,
            max_safe_temp_c: 900,
            scram_temp_c: 1200,
            coolant_pct: 95,
            power_mw: 58_200,
            efficiency_pct: 100,
            uranium_blocks: 8,
            graphite_blocks: 12,
            water_blocks: 7,
            fuel_boost_ticks: 400,
            waste_stored: 12,
            ports: vec![ReactorPortInfo {
                pos: [10, 65, -6],
                facing: "north".into(),
                mode: 2,
            }],
            interior_dims: [3, 3, 3],
            interior_cells: vec![0, 1, 2, 3, 4, 5, 6],
            tutorial_step: 6,
            tutorial_checks: [true; 6],
            power_pct: 85,
            safe_power_pct: 92,
            overdrive: true,
            heat_pct: 74,
            fuel_pellets: 120,
            fuel_cap: 512,
            fuel_minutes_left: 48,
            pellets_per_min: 2.5,
            water_rate_per_s: 291,
            water_supply_per_s: 400,
            water_stored: 18_000,
            water_cap: 20_000,
            water_enough: true,
            coolant_kind: 2,
            max_power_mw: 421_000,
            power_store_full: true,
            rods_pct: 80,
            cooling_pct: 64,
            size_pct: 100,
            effective_rods: 14,
            bottleneck: "cooling".into(),
            bottleneck_hint: "Add more Water or Cryo Coolant around Uranium rods.".into(),
            energy_per_pellet: 176_000,
            waste_cap: 512,
            waste_minutes_to_full: 200,
            ..Default::default()
        };

        let bytes = serde_json::to_vec(&snap).unwrap();
        let back: ReactorSnapshot = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back, snap);

        // Backwards compatibility: legacy payload without extended Minefactory fields deserializes cleanly.
        let legacy_json = r#"{
            "origin_pos":[0,64,0],
            "min_pos":[0,64,0],
            "dims":[3,3,3],
            "valid":true,
            "diagnostic":"",
            "running":false,
            "overheating":false,
            "control_rods":0,
            "temp_c":25,
            "max_safe_temp_c":900,
            "scram_temp_c":1200,
            "coolant_pct":0,
            "power_mw":0,
            "efficiency_pct":0,
            "uranium_blocks":1,
            "graphite_blocks":0,
            "water_blocks":0,
            "fuel_boost_ticks":0,
            "waste_stored":0,
            "ports":[],
            "interior_dims":[1,1,1],
            "interior_cells":[1],
            "tutorial_step":0,
            "tutorial_checks":[false,false,false,false,false,false]
        }"#;
        let legacy: ReactorSnapshot = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.power_pct, 100);
        assert_eq!(legacy.safe_power_pct, 100);
        assert!(!legacy.overdrive);
        assert_eq!(legacy.heat_pct, 0);
        assert_eq!(legacy.bottleneck, "");

        // BlockSnapshot fluid fields roundtrip + legacy default compatibility.
        let pipe = BlockSnapshot {
            pos: [1, 65, 2],
            block_id: "baf2:fluid_pipe".into(),
            display_name: "Fluid Pipe".into(),
            category: BlockCategory::Fluid,
            fluid_kind: 1,
            fluid_stored: 500,
            fluid_cap: 1_000,
            fluid_rate: 705,
            ..Default::default()
        };
        let pipe_bytes = serde_json::to_vec(&pipe).unwrap();
        let pipe_back: BlockSnapshot = serde_json::from_slice(&pipe_bytes).unwrap();
        assert_eq!(pipe_back, pipe);

        // New UiAction variants roundtrip.
        let actions = [
            UiAction::ReactorSetPowerPct {
                pos: [10, 64, -4],
                power_pct: 75,
            },
            UiAction::ReactorToggleOverdrive { pos: [10, 64, -4] },
            UiAction::ReactorTakeApart { pos: [10, 64, -4] },
            UiAction::SetDynamicRenderDistance { enabled: true },
            UiAction::SetAutoStep { enabled: true },
            UiAction::OpenAchievements,
            UiAction::RequestPatchNotes,
        ];
        for action in actions {
            let enc = serde_json::to_vec(&action).unwrap();
            let dec: UiAction = serde_json::from_slice(&enc).unwrap();
            assert_eq!(dec, action);
        }
    }

    #[test]
    fn modded_achievements_and_soulbound_tools_invariants() {
        assert_eq!(BAF2_ACHIEVEMENTS.len(), 25);
        let mut seen = std::collections::HashSet::new();
        for a in BAF2_ACHIEVEMENTS {
            assert!(a.id.starts_with("baf2:"), "id must use baf2 namespace: {}", a.id);
            assert!(seen.insert(a.id), "duplicate achievement id: {}", a.id);
            assert!(!a.title.is_empty() && !a.description.is_empty());
            assert_eq!(achievement_def(a.id).unwrap().title, a.title);
        }
        assert!(is_soulbound_modded_tool("baf2:wrench"));
        assert!(is_soulbound_modded_tool("baf2:recall_beacon"));
        assert!(is_soulbound_modded_tool("baf2:ore_lens"));
        assert!(is_soulbound_modded_tool("baf2:nova_multitool"));
        assert!(!is_soulbound_modded_tool("minecraft:diamond"));
        assert!(!is_soulbound_modded_tool("baf2:voltplate_chestplate"));
        const {
            assert!(ISLAND_VOID_DARKEN_START_Y > ISLAND_VOID_WARP_Y);
            assert!(WILDS_SKYFALL_ENTRY_HEIGHT >= 50.0);
            assert!(WILDS_DROP_PAD_ENTRY_HEIGHT >= 12.0);
            assert!(WILDS_SKYFALL_VELOCITY_Y < -0.5);
            assert!(PVP_COMBAT_LOG_LOCK_TICKS >= 1200);
            assert!(PVP_BACK_REVENGE_LOCK_TICKS >= 1800);
        }
    }

    #[test]
    fn the_island_grid_and_the_biomes_of_the_wild_keep_their_invariants() {
        // Exact 192x192 chunk-aligned contiguous island cell math: 12x12 chunks, 161 max T15 diameter + 31 void gap = 192
        assert_eq!(ISLAND_CELL_SIZE, 192);
        assert_eq!(ISLAND_CELL_SIZE % 16, 0);
        assert_eq!(ISLAND_CELL_MIN_OFFSET % 16, 0);
        assert_eq!(ISLAND_CELL_MAX_OFFSET - ISLAND_CELL_MIN_OFFSET + 1, ISLAND_CELL_SIZE);
        assert_eq!(ISLAND_CELL_SIZE - (island_diameter_for_tier(MAX_CORE_TIER) as i32), 31);
        assert_eq!(dynamic_view_distance_for_dimension(DIM_HUB), VIEW_DIST_HUB);
        assert_eq!(dynamic_view_distance_for_dimension(DIM_ISLANDS), VIEW_DIST_ISLANDS);
        assert_eq!(dynamic_view_distance_for_dimension(DIM_WILDS_A), VIEW_DIST_WILDS);
        assert_eq!(dynamic_view_distance_for_dimension(DIM_WILDS_B), VIEW_DIST_WILDS);
        assert_eq!(dynamic_view_distance_for_dimension(DIM_WILDS_TRANSIT), VIEW_DIST_TRANSIT);

        // The biomes of the Wild: their order is the index every part of the game reads.
        for (i, b) in WILDS_BIOMES.iter().enumerate() {
            assert_eq!(usize::from(b.index), i);
            assert_eq!(b.pvp_enabled, wilds_biome_is_pvp(b.index));
            // What the HUD shows whole: the name on the transition card, the lines under it.
            assert!(b.name.chars().count() <= 22, "{}", b.name);
            assert!(b.subtitle.chars().count() <= 28, "{}", b.subtitle);
            assert!(b.benefits.chars().count() <= 54, "{}", b.benefits);
            assert!(!b.wonder.is_empty() && !b.loot_items.is_empty() && b.loot_items.len() <= 5);
        }
        // A player lands in a quiet biome and walks to the others: the far ones are the PvP ones.
        assert!(WILDS_BIOMES.iter().filter(|b| b.pvp_enabled).all(|b| wilds_biome_tier(b.index) >= 4));
        // The chests: five ranks, a key for the last three, and every key can be made.
        assert_eq!(wilds_chest_rank("baf2:wilds_chest_1"), Some(1));
        assert_eq!(wilds_chest_rank("baf2:wilds_chest_5"), Some(5));
        assert_eq!(wilds_chest_rank("minecraft:barrel"), None);
        assert_eq!(wilds_chest_key(2), None);
        assert_eq!(wilds_chest_key(3), Some("baf2:wilds_key_iron"));
        assert_eq!(wilds_chest_key(5), Some("baf2:wilds_key_star"));
        for key in WILDS_CHEST_KEYS {
            assert!(BENCH_RECIPES.iter().any(|r| r.output_item == key && r.bench == "baf2:tool_bench"), "{key} cannot be made");
        }
        assert!(WILDS_CHEST_CLICK_HINT.chars().count() <= 60);
    }
}
