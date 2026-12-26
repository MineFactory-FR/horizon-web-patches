//! Quest fact collection, state-driven advancement and quest banner dispatch.

use super::*;

pub(crate) fn is_player_on_sandbox(_rt: &FactoryRuntime, _uuid: u128) -> bool {
    false
}

pub(crate) fn effective_tier_for_player(rt: &FactoryRuntime, uuid: u128) -> u32 {
    if rt
        .player_dims
        .get(&uuid)
        .is_some_and(|d| d == horizon_baf2_proto::DIM_ADMIN_LAB)
    {
        return MAX_CORE_TIER;
    }
    rt.player_progress(uuid).core_tier.max(1)
}

/// Counts a [`QuestEvent`] for an island. The quest that waits for it completes at the next
/// pass of [`advance_quests`], within a second. This is the only way to raise an event.
pub(crate) fn record_quest_event(rt: &mut FactoryRuntime, island_id: &str, event: QuestEvent) {
    let prog = rt.island_progress.entry(island_id.to_owned()).or_default();
    rt.dirty |= quests::record_event(&mut prog.quest_events, event);
}

/// [`record_quest_event`] for the island of the player who did it, wherever they stand.
pub(crate) fn record_quest_event_by(rt: &mut FactoryRuntime, player: PlayerRef, event: QuestEvent) {
    if let Some(island_id) = rt.player_home_island.get(&player.uuid()).cloned() {
        record_quest_event(rt, &island_id, event);
    }
}

/// [`record_quest_event`] for the island a machine stands on.
pub(crate) fn record_quest_event_at(rt: &mut FactoryRuntime, pos: [i32; 3], event: QuestEvent) {
    if let Some(island_id) = rt.slots.island_at_world_pos(pos).map(|(id, _)| id.to_owned()) {
        record_quest_event(rt, &island_id, event);
    }
}

/// Everything a player carries, armour and off hand included, by item id.
pub(crate) fn inventory_item_counts(host: &dyn Host, player: PlayerRef) -> BTreeMap<String, u32> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    if let Some(slots) = player.inventory_slots(host) {
        for (_, stack) in slots {
            let count = counts.entry(stack.item().id(host)).or_default();
            *count = count.saturating_add(stack.count());
        }
    }
    counts
}

/// What stands on every loaded island, read for the quest evaluator in one pass over the
/// machines. `level` is the islands' level.
pub(crate) fn collect_island_quest_facts(
    host: &dyn Host,
    level: LevelRef,
    rt: &FactoryRuntime,
) -> HashMap<SlotCoord, quests::IslandQuestFacts> {
    let mut out: HashMap<SlotCoord, quests::IslandQuestFacts> = HashMap::new();
    for (&pos, block_id) in &rt.machines {
        let facts = out.entry(SlotCoord::from_world_xz(pos[0], pos[2])).or_default();
        if let Some(count) = facts.blocks.get_mut(block_id.as_str()) {
            *count += 1;
        } else {
            facts.blocks.insert(block_id.clone(), 1);
        }
        if matches!(
            block_id.as_str(),
            "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill"
        ) && let Some(below) = level
            .block(host, [pos[0], pos[1] - 1, pos[2]])
            .map(|k| k.id(host))
            && recipes::is_deposit_block(&below)
        {
            // One block above a deposit: a deposit never has two drills.
            *facts.drilled_deposits.entry(below).or_default() += 1;
        }
    }
    // A machine coupled before coupler levels were saved is only in `electrified`: it carries a
    // Power Coupler, the only one there was.
    let mut coupled: HashMap<[i32; 3], u8> =
        rt.persisted.electrified.iter().map(|&pos| (pos, 1)).collect();
    for (&pos, &coupler) in &rt.persisted.coupler_levels {
        if coupler > 0 {
            coupled.insert(pos, coupler.min(3));
        }
    }
    for (pos, coupler) in coupled {
        if rt.machines.contains_key(&pos) {
            out.entry(SlotCoord::from_world_xz(pos[0], pos[2]))
                .or_default()
                .coupled_by_level[usize::from(coupler - 1)] += 1;
        }
    }
    for (&pos, target) in &rt.persisted.assembler_targets {
        if rt.machines.contains_key(&pos) {
            *out.entry(SlotCoord::from_world_xz(pos[0], pos[2]))
                .or_default()
                .assembler_targets
                .entry(target.clone())
                .or_default() += 1;
        }
    }
    for (&pos, reactor) in &rt.persisted.reactors {
        let facts = out.entry(SlotCoord::from_world_xz(pos[0], pos[2])).or_default();
        facts.reactor_complete |= reactor.complete;
    }
    for (&pos, silo) in &rt.persisted.silos {
        if silo.count > 0 && rt.machines.contains_key(&pos) {
            let stored = out
                .entry(SlotCoord::from_world_xz(pos[0], pos[2]))
                .or_default()
                .stored
                .entry(silo.item.clone())
                .or_default();
            *stored = stored.saturating_add(silo.count);
        }
    }
    for (&pos, machine) in &rt.persisted.machine_slots {
        if machine.burn_ticks > 0
            && let Some(block_id) = rt.machines.get(&pos)
        {
            *out.entry(SlotCoord::from_world_xz(pos[0], pos[2]))
                .or_default()
                .burning
                .entry(block_id.clone())
                .or_default() += 1;
        }
    }
    for &pos in rt.persisted.mob_farm_mobs.keys() {
        if rt.machines.get(&pos).is_some_and(|id| id == "baf2:mob_farm") {
            out.entry(SlotCoord::from_world_xz(pos[0], pos[2]))
                .or_default()
                .stocked_mob_farms += 1;
        }
    }
    out
}

/// Completes every open quest whose goal is true, for each island with at least one online member
/// among `players`. Awards rewards, toasts, sounds, and achievements to ALL online Co-op members
/// of that island (`P0-23`). Called once a second; nothing else completes a quest (`quests.rs`).
pub(crate) fn advance_quests(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    players: &[PlayerRef],
) {
    let island_facts = collect_island_quest_facts(&*host, level, rt);
    let no_facts = quests::IslandQuestFacts::default();
    let mut island_members_online: BTreeMap<String, Vec<PlayerRef>> = BTreeMap::new();
    for &player in players {
        if shared_staff().is_quarantined_staff(player.uuid()) {
            continue;
        }
        if let Some(island_id) = rt.player_home_island.get(&player.uuid()).cloned() {
            if shared_staff().is_island_quarantined(&island_id).is_some() {
                continue;
            }
            island_members_online.entry(island_id).or_default().push(player);
        }
    }
    for (island_id, members) in island_members_online {
        let Some(slot) = rt.slots.slot_for_island(&island_id) else {
            continue;
        };
        // Combine carried inventories across all online members of this Co-op island.
        let mut combined_carried: BTreeMap<String, u32> = BTreeMap::new();
        for &member in &members {
            for (k, v) in inventory_item_counts(&*host, member) {
                let e = combined_carried.entry(k).or_insert(0);
                *e = e.saturating_add(v);
            }
        }
        let Some(prog) = rt.island_progress.get_mut(&island_id) else {
            continue;
        };
        let facts = quests::QuestFacts {
            core_tier: prog.core_tier,
            core_delivered: &prog.core_delivered,
            core_charge_elapsed: prog.core_charge_elapsed,
            core_charge_total: next_tier_spec(prog.core_tier).map_or(0, |next| next.charge_seconds),
            forge_deliveries: prog.star_forge_deliveries,
            events: &prog.quest_events,
            island: island_facts.get(&slot).unwrap_or(&no_facts),
            carried: &combined_carried,
        };
        let advanced = quests::advance(&mut prog.quest_counts, &mut prog.quest_completed, &facts);
        let mission_open = quests::has_open_main(&prog.quest_completed, prog.core_tier);
        let mut completed_ids: Vec<String> = if advanced.completed.is_empty() {
            Vec::new()
        } else {
            prog.quest_completed.iter().cloned().collect()
        };
        for &member in &members {
            let uuid = member.uuid();
            if rt.quest_new_due.get(&uuid).is_some_and(|&due| rt.tick >= due) {
                rt.quest_new_due.remove(&uuid);
                if mission_open && advanced.completed.is_empty() {
                    play_quest_cue(host, level, rt, member, "baf2:quest_new");
                }
            }
        }
        if !advanced.changed() {
            continue;
        }
        rt.dirty = true;
        if advanced.completed.is_empty() {
            if advanced.stepped {
                for &member in &members {
                    play_quest_cue(host, level, rt, member, "baf2:quest_step");
                }
            }
            continue;
        }
        completed_ids.sort();
        if let Some(db) = shared_world_db() {
            let _ = db.update_island_quest_completed(&island_id, &completed_ids);
        }
        let opens_the_core = advanced
            .completed
            .iter()
            .any(|quest| horizon_baf2_proto::CORE_TIER_MISSIONS.iter().any(|(_, id)| *id == quest.id));
        let toast = match advanced.completed.as_slice() {
            [quest] => format!(
                "{} terminee! +{}x {}",
                quest.title,
                quest.reward_count,
                short_name(quest.reward_item)
            ),
            many => format!("{} missions terminees! Recompenses dans l'inventaire.", many.len()),
        };
        let all_side = advanced.completed.iter().all(|quest| quest.is_side);
        let mut sorted_members = members.clone();
        sorted_members.sort_by_key(|m| m.uuid());
        for (idx, &member) in sorted_members.iter().enumerate() {
            let uuid = member.uuid();
            for quest in &advanced.completed {
                // D-BETA-05: Shared island rewards (materials, machines, trophies, Nova Matter)
                // are paid ONCE per island; personal equipment/tools are granted to every online co-op member.
                if idx == 0 || crate::recipes::is_personal_gear_reward(quest.reward_item) {
                    give_item(host, member, quest.reward_item, quest.reward_count);
                }
            }
            set_toast(rt, uuid, toast.clone());
            if all_side {
                play_quest_cue(host, level, rt, member, "baf2:quest_side_complete");
            } else {
                play_quest_cue(host, level, rt, member, "baf2:quest_complete");
                if mission_open {
                    announce_next_mission(rt, uuid, 60);
                }
            }
            grant_modded_achievement(host, level, rt, member, "baf2:first_quest");
            if completed_ids.len() >= 10 {
                grant_modded_achievement(host, level, rt, member, "baf2:ten_quests");
            }
            if let Some(ppos) = EntityRef::from(member).position(&*host) {
                spawn_particle(
                    host,
                    level,
                    |pal| pal.happy_villager,
                    [ppos[0], ppos[1] + 1.4, ppos[2]],
                    [0.5, 0.4, 0.5],
                    0.05,
                    12,
                );
            }
        }
        // The Core may have had all its items already, and waited for this mission only.
        if opens_the_core {
            try_complete_core_tier(host, level, rt, slot, members.first().copied());
        }
    }
}

/// Posts the "quest complete" banner to each online member of an island whose completed quests
/// grew since the last pass. It is read from the island's state, as the quests themselves are:
/// the evaluator has no hook for it, and a co-op partner sees the banner too. A player's first
/// pass (login, restart, another island) only takes note of what is already done.
pub(crate) fn post_quest_banners(rt: &mut FactoryRuntime, players: &[PlayerRef]) {
    for &player in players {
        let uuid = player.uuid();
        let Some(island_id) = rt.player_home_island.get(&uuid) else {
            continue;
        };
        let Some(prog) = rt.island_progress.get(island_id) else {
            continue;
        };
        let known = rt.quest_banner_seen.get(&uuid).filter(|seen| {
            seen.island_id == *island_id && rt.tick.saturating_sub(seen.tick) <= QUEST_BANNER_SEEN_GAP_TICKS
        });
        if let Some(seen) = known
            && seen.done.len() == prog.quest_completed.len()
        {
            // Nothing new: only the time of the pass moves.
            if let Some(seen) = rt.quest_banner_seen.get_mut(&uuid) {
                seen.tick = rt.tick;
            }
            continue;
        }
        let banner = known.and_then(|seen| {
            quests::banner_for(
                rt.quest_banner_seq.wrapping_add(1).max(1),
                &prog.quest_completed,
                &seen.done,
                prog.core_tier,
            )
        });
        let seen = QuestBannerSeen {
            island_id: island_id.clone(),
            tick: rt.tick,
            done: prog.quest_completed.clone(),
        };
        rt.quest_banner_seen.insert(uuid, seen);
        if let Some(banner) = banner {
            rt.quest_banner_seq = banner.seq;
            rt.quest_banners.insert(uuid, (banner, rt.tick + QUEST_BANNER_SYNC_TICKS));
        }
    }
}

/// True for the status line the quest pass writes when a quest completes: the banner says it,
/// in the game's language, so the line is not sent while the banner shows.
pub(crate) fn is_quest_complete_toast(text: &str) -> bool {
    text.contains(" terminee! +") || text.contains(" missions terminees!")
}

