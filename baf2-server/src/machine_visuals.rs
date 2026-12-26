//! One visual decision per simulated step. The game already owns the facing, slots and
//! recipe. Only change the visual property of the same block in the same loaded level.
use super::*;
use horizon_baf2_proto::MachineActivity as Activity;

pub(super) fn charge(stored: f64, cap: f64) -> Activity {
    if cap <= 0.0 || stored <= 0.0 {
        Activity::Idle
    } else if stored >= cap {
        Activity::Full
    } else if stored * 2.0 >= cap {
        Activity::High
    } else if stored * 4.0 >= cap {
        Activity::Mid
    } else {
        Activity::Low
    }
}

fn key(activity: Activity) -> &'static str {
    match activity {
        Activity::Idle => "idle",
        Activity::Running => "running",
        Activity::NoPower => "power",
        Activity::NoInput => "input",
        Activity::OutputFull => "full_output",
        Activity::Paused => "paused",
        Activity::Danger => "danger",
        Activity::Low => "low",
        Activity::Mid => "mid",
        Activity::High => "high",
        Activity::Full => "full",
    }
}

fn state_name(id: &str, facing: Option<&str>, activity: Activity) -> String {
    let value = key(activity);
    match facing {
        Some(dir) => format!("{id}[activity={value},facing={dir}]"),
        None => format!("{id}[activity={value}]"),
    }
}

// Do not mark an unloaded block or a failed write as synchronized. A later
// step must retry it, even if the operation has not changed in the meantime.
fn sync_if_changed(
    visuals: &mut HashMap<[i32; 3], Activity>,
    pos: [i32; 3],
    activity: Activity,
    apply: impl FnOnce() -> Option<()>,
) {
    if visuals.get(&pos) != Some(&activity) && apply().is_some() {
        visuals.insert(pos, activity);
    }
}

pub(super) fn sync(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    pos: [i32; 3],
    activity: Activity,
) {
    sync_if_changed(&mut rt.live.visuals, pos, activity, || {
        let id = rt.machines.get(&pos)?;
        let block = level.block(&*host, pos)?;
        if block.id(&*host) != *id {
            return None;
        }
        let current = level.block_property(&*host, pos, "activity")?;
        if current == key(activity) {
            return Some(());
        }
        let facing = level.block_property(&*host, pos, "facing");
        let next = host.block_state_id(&state_name(id, facing.as_deref(), activity))?;
        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
        level.set_block(host, pos, next, flags).ok()?.then_some(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_steps_do_no_world_io_and_failed_transitions_retry() {
        let mut live = machine_ops::MachineLive::default();
        let pos = [0, 64, 0];
        let mut writes = 0;
        for _ in 0..1000 {
            sync_if_changed(&mut live.visuals, pos, Activity::Running, || {
                writes += 1;
                Some(())
            });
        }
        assert_eq!(writes, 1);
        sync_if_changed(&mut live.visuals, pos, Activity::NoPower, || None);
        assert_eq!(live.visuals[&pos], Activity::Running);
        sync_if_changed(&mut live.visuals, pos, Activity::NoPower, || Some(()));
        assert_eq!(live.visuals[&pos], Activity::NoPower);
        live.retain(|p| *p != pos);
        assert!(live.visuals.is_empty());
    }

    #[test]
    fn charge_reflects_the_whole_island_at_boundaries() {
        for (value, expected) in [
            (0, Activity::Idle),
            (1, Activity::Low),
            (25, Activity::Mid),
            (50, Activity::High),
            (99, Activity::High),
            (100, Activity::Full),
        ] {
            assert_eq!(charge(f64::from(value), 100.0), expected);
        }
        assert_eq!(charge(1.0, 0.0), Activity::Idle);
    }

    #[test]
    fn activity_changes_keep_facing_and_never_invent_it_for_storage() {
        for facing in ["east", "west", "north", "south"] {
            assert_eq!(
                state_name("baf2:press", Some(facing), Activity::NoPower),
                format!("baf2:press[activity=power,facing={facing}]")
            );
        }
        assert_eq!(
            state_name("baf2:battery_cell", None, Activity::Mid),
            "baf2:battery_cell[activity=mid]"
        );
    }
}

#[test]
fn the_workshop_is_available_to_builders_without_using_machine_capacity() {
    let kit: Vec<_> = horizon_baf2_proto::recipes_for_bench_unlocked("baf2:machine_bench", 1)
        .into_iter()
        .filter(|r| r.tab == "Atelier")
        .collect();
    assert_eq!(kit.len(), 8);
    for recipe in kit {
        let id = recipe.output_item;
        assert!(id.starts_with("baf2:workshop_"));
        assert!(!is_tracked_machine(id));
        assert_eq!(security::block_cap_kind(id), None);
        assert!(!horizon_baf2_proto::block_has_ui(id));
        assert!(!reactor::is_nuclear_block(id));
        assert!(!horizon_baf2_proto::ASSEMBLER_TARGETS.contains(&id));
        assert!(!recipe.ingredients.is_empty());
        assert!(
            recipe
                .ingredients
                .iter()
                .all(|&(i, n)| i.starts_with("minecraft:") && n > 0)
        );
    }
}
