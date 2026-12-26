//! Live Wilds harvest tracking, chests, levers, animal tending, comets and mob ticking.

use super::*;

/// Where the harvest counts of the running Wild cycle are kept in `world_meta`.
pub(crate) const WILDS_HARVEST_META_KEY: &str = "wilds_harvest_book";
/// Ticks between a dig on a node and the moment its emptied look is sent: the game's own answer
/// to the dig (the real block, then the acknowledgement) goes out first.
pub(crate) const WILDS_SHOW_DELAY_TICKS: u64 = 2;
/// How often each player is shown again the nodes they emptied around them (2 s): a chunk the
/// game sends again shows the real blocks.
pub(crate) const WILDS_RESHOW_TICKS: u64 = 40;
/// How far around a player those nodes are shown again, in blocks along the ground.
pub(crate) const WILDS_RESHOW_RADIUS: i32 = 96;
/// How often the harvest counts are written to the world database when they changed (60 s —
/// 6x lower SQLite WAL write amplification under 15 concurrent players; also flushed immediately
/// on shutdown, cycle reset, and Guest merge).
pub(crate) const WILDS_HARVEST_SAVE_TICKS: u64 = 1200;

/// Shows `player`, and nobody else, the node at `pos` as they emptied it. The world keeps the
/// real block.
pub(crate) fn show_emptied_node(host: &mut dyn ServerHost, rt: &FactoryRuntime, player: PlayerRef, pos: [i32; 3]) {
    let wuid = islands_hub::wilds_profile_uid(rt, player.uuid());
    if let Some(look) = rt.wilds_harvest.emptied_look(wuid, pos)
        && let Some(state) = host.block_state_id(look)
    {
        let _ = player.show_block(host, pos, state);
    }
}

/// Writes the harvest counts of the running Wild cycle to the world database when they changed.
pub(crate) fn save_wilds_harvest(rt: &mut FactoryRuntime) {
    if rt.wilds_harvest.unsaved()
        && let Some(db) = shared_world_db()
    {
        match db.set_meta(WILDS_HARVEST_META_KEY, &rt.wilds_harvest.to_text()) {
            Ok(()) => rt.wilds_harvest.mark_saved(),
            Err(e) => log::warn!("baf2 wilds: harvest counts not saved: {e}"),
        }
    }
    if rt.wilds_expedition.unsaved()
        && let Some(db) = shared_world_db()
    {
        match db.set_meta(WILDS_EXPEDITION_META_KEY, &rt.wilds_expedition.to_text()) {
            Ok(()) => rt.wilds_expedition.mark_saved(),
            Err(e) => log::warn!("baf2 wilds: expedition streaks not saved: {e}"),
        }
    }
    if rt.wilds_chests.unsaved()
        && let Some(db) = shared_world_db()
    {
        match db.set_meta(WILDS_CHESTS_META_KEY, &rt.wilds_chests.to_text()) {
            Ok(()) => rt.wilds_chests.mark_saved(),
            Err(e) => log::warn!("baf2 wilds: chests not saved: {e}"),
        }
    }
}

/// The key the expedition streaks are saved under in the world database.
pub(crate) const WILDS_EXPEDITION_META_KEY: &str = "wilds_expedition_book";
/// The key the chests each player opened are saved under in the world database.
pub(crate) const WILDS_CHESTS_META_KEY: &str = "wilds_chest_book";
/// A chest stays shut while a keeper of its place stands this close to it, in blocks.
pub(crate) const WILDS_CHEST_KEEPER_RADIUS: i32 = 14;

/// A gate of a place of the Wild that a lever opened.
pub(crate) struct WildsGate {
    /// Its lever, shown pulled while the gate is open.
    lever: [i32; 3],
    /// The blocks the gate is made of: they are put back when it closes.
    blocks: Vec<([i32; 3], mod_api::BlockState)>,
    /// The last tick a player was in the place.
    last_inside: u64,
}

/// The stacks of a chest's window: what the player has not taken yet, each in its slot.
pub(crate) fn wilds_chest_stacks(
    host: &dyn Host,
    lines: &[wilds_places::ChestLine],
    state: wilds_places::ChestState,
) -> Vec<Option<ItemStack>> {
    let mut stacks: Vec<Option<ItemStack>> = vec![None; 27];
    for (i, line) in lines.iter().enumerate() {
        if state.taken & (1 << i) == 0 && line.slot < stacks.len() {
            stacks[line.slot] = make_stack(host, line.item, line.count);
        }
    }
    stacks
}

/// A click on the chest of `rank` at `pos` (`docs/WORLDS.md`, D-25). The first one of a cycle
/// opens it for this player: no keeper may stand near, and a chest of rank 3 or more uses up
/// its key. Returns the stacks of its window, or `None` when it stays shut or is empty: the
/// player is then told why.
pub(crate) fn wilds_chest_window(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    pos: [i32; 3],
    rank: u8,
) -> Option<(u8, Vec<Option<ItemStack>>)> {
    let uuid = player.uuid();
    let wuid = islands_hub::wilds_profile_uid(rt, uuid);
    let seed = rt.wilds_seed();
    rt.wilds_chests.begin_cycle(seed);
    rt.wilds_expedition.begin_cycle(seed);
    let biome = wilds_world::wilds_biome_at(pos[0], pos[2], seed);
    let state = match rt.wilds_chests.state(wuid, pos) {
        Some(state) => state,
        None => {
            let keepers = rt
                .wilds_mobs
                .keepers_near(pos, WILDS_CHEST_KEEPER_RADIUS)
                .max(rt.wilds_mobs.unfallen_keepers_near(seed, pos, WILDS_CHEST_KEEPER_RADIUS));
            if keepers > 0 {
                set_toast(rt, uuid, wilds_expedition::chest_sealed_message(keepers));
                return None;
            }
            if let Some((key, _)) = wilds_expedition::chest_key(rank)
                && consume_items_from_inventory(host, player, key, 1) == 0
            {
                play_oneshot(host, level, rt, player, "minecraft:block.chest.locked", 0.9, 1.0);
                set_toast(rt, uuid, wilds_expedition::chest_locked_message(rank));
                return None;
            }
            // The streak that was running sets what this chest holds; opening it makes the
            // streak one longer.
            let streak = rt.wilds_expedition.streak(wuid);
            rt.wilds_chests.open(wuid, pos, streak);
            let streak = rt.wilds_expedition.chest_opened(wuid);
            play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.8, 1.1);
            set_toast(rt, uuid, wilds_expedition::chest_message(rank, streak));
            if wilds_plan::Plan::get(seed).site_at(pos[0], pos[2]).is_some_and(|site| site.kind.is_forge_city()) {
                record_quest_event_by(rt, player, QuestEvent::OldWorksOpened);
            }
            log::info!("baf2 wilds: chest of rank {rank} at {pos:?} (biome {biome}) opened, streak {streak}");
            rt.wilds_chests.state(wuid, pos).unwrap_or_default()
        }
    };
    let lines = wilds_places::chest_lines(seed, pos, wuid, rank, biome, state.streak);
    if state.emptied(lines.len()) {
        set_toast(rt, uuid, wilds_expedition::MSG_CHEST_EMPTY);
        return None;
    }
    Some((biome, wilds_chest_stacks(&*host, &lines, state)))
}

/// A click on a lever of a place of the Wild: its gate opens, and stays open while a player is
/// in the place (`docs/WORLDS.md`, D-28).
pub(crate) fn wilds_pull_lever(host: &mut dyn ServerHost, level: LevelRef, rt: &mut FactoryRuntime, player: PlayerRef, pos: [i32; 3]) {
    use wilds_kit::MarkKind;
    let uuid = player.uuid();
    let plan = wilds_plan::Plan::get(rt.wilds_seed());
    let Some(site) = plan.site_at(pos[0], pos[2]) else {
        return;
    };
    let marks = plan.marks(site.id);
    let Some(gate) = marks.iter().find_map(|m| match m.kind {
        MarkKind::Lever { gate } if m.pos == pos => Some(gate),
        _ => None,
    }) else {
        return;
    };
    if rt.wilds_gates.contains_key(&(site.id, gate)) {
        set_toast(rt, uuid, "Le passage est déjà ouvert.");
        return;
    }
    let Some(air) = host.block_state_id("minecraft:air") else {
        return;
    };
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    let built = plan.built(site.id);
    let mut blocks = Vec::new();
    for m in marks.iter().filter(|m| m.kind == MarkKind::Gate { gate }) {
        // The block that stands there; after a restart that found the gate open, the one the
        // place was built with.
        let standing = level.block_state(&*host, m.pos).filter(|state| *state != air);
        let state = standing.or_else(|| {
            let [ox, oy, oz] = built.origin;
            let code = built.canvas.get(m.pos[0] - ox, m.pos[1] - oy, m.pos[2] - oz);
            wilds_kit::SPECS.get(usize::from(code)).and_then(|spec| host.block_state_id(spec.id))
        });
        if let Some(state) = state {
            blocks.push((m.pos, state));
            let _ = level.set_block(host, m.pos, air, flags);
        }
    }
    if let Some(pulled) = host.block_state_id("minecraft:lever[face=floor,facing=north,powered=true]") {
        let _ = level.set_block(host, pos, pulled, flags);
    }
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]), f64::from(pos[2]) + 0.5];
    level.play_sound(host, "minecraft:block.iron_door.open", at, SoundSource::Blocks, 1.0, 0.7);
    level.play_sound(host, "minecraft:block.piston.contract", at, SoundSource::Blocks, 0.8, 0.6);
    rt.wilds_gates.insert((site.id, gate), WildsGate { lever: pos, blocks, last_inside: rt.tick });
    set_toast(rt, uuid, "Un passage s'ouvre. Il se refermera après votre départ.");
}

/// The places of the Wild, once a second: an open gate closes once nobody has been in its place
/// for a while, and a player who steps on a trap wakes an ambush.
pub(crate) fn tick_wilds_places(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    dim: &str,
    seed: i64,
    tick: u64,
    players: &[(PlayerRef, [f64; 3], bool)],
) {
    let plan = wilds_plan::Plan::get(seed);
    let Some(level) = host.level(dim) else {
        return;
    };
    if rt.wilds_gates.keys().any(|(site, _)| usize::from(*site) >= plan.sites.len()) {
        // The gates of another cycle went with its world.
        rt.wilds_gates.clear();
        rt.wilds_traps.clear();
    }
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    let mut closed = Vec::new();
    for (&(site_id, gate), open) in rt.wilds_gates.iter_mut() {
        let site = &plan.sites[usize::from(site_id)];
        let inside = players.iter().any(|(_, at, _)| {
            (at[0].floor() as i32 - site.x).abs() <= site.half[0] + 8 && (at[2].floor() as i32 - site.z).abs() <= site.half[1] + 8
        });
        if inside {
            open.last_inside = tick;
        } else if tick.saturating_sub(open.last_inside) > wilds_places::GATE_CLOSE_TICKS {
            // P0-13: Require `Ok(true)` inside `level_tick_post` so unloaded chunks retry when a player returns.
            let written = open
                .blocks
                .iter()
                .all(|(pos, state)| matches!(level.set_block(host, *pos, *state, flags), Ok(true)));
            if written {
                if let Some(lever) = host.block_state_id("minecraft:lever[face=floor,facing=north,powered=false]") {
                    let _ = level.set_block(host, open.lever, lever, flags);
                }
                closed.push((site_id, gate));
            }
        }
    }
    for key in closed {
        rt.wilds_gates.remove(&key);
    }

    let staff = shared_staff();
    for (player, at, settled) in players {
        if !settled || staff.is_mob_immune_staff(player.uuid()) {
            continue;
        }
        let (px, pz) = (at[0].floor() as i32, at[2].floor() as i32);
        let Some(site) = plan.site_at(px, pz) else {
            continue;
        };
        let sprung = plan.marks(site.id).into_iter().find(|m| {
            m.kind == wilds_kit::MarkKind::Trap
                && (at[0] - f64::from(m.pos[0]) - 0.5).hypot(at[2] - f64::from(m.pos[2]) - 0.5) <= wilds_places::TRAP_REACH[0]
                && (at[1] - f64::from(m.pos[1])).abs() <= wilds_places::TRAP_REACH[1]
                && rt.wilds_traps.get(&m.pos).is_none_or(|last| tick.saturating_sub(*last) > wilds_places::TRAP_SLEEP_TICKS)
        });
        if let Some(trap) = sprung {
            rt.wilds_traps.insert(trap.pos, tick);
            if rt.wilds_mobs.ambush(host, dim, seed, site.biome, trap.pos) > 0 {
                level.play_sound(host, "minecraft:entity.zombie.break_wooden_door", *at, SoundSource::Hostile, 0.9, 0.7);
                set_toast(rt, player.uuid(), "Une embuscade ! Le sol a cédé sous vos pas.");
            }
        }
    }
}

/// Tending an animal of a farm of the Wild (`docs/WORLDS.md`, D-26): a hit or a click gives
/// what it gives and leaves it unharmed, a set number of times per player and per cycle.
pub(crate) fn tend_wilds_animal(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    kind: u8,
    post: [i32; 3],
) {
    let uuid = player.uuid();
    let wuid = islands_hub::wilds_profile_uid(rt, uuid);
    let seed = rt.wilds_seed();
    rt.wilds_harvest.begin_cycle(seed);
    let yields = &wilds_expedition::ANIMAL_YIELDS[usize::from(kind).min(wilds_expedition::ANIMAL_YIELDS.len() - 1)];
    let msg = match rt.wilds_harvest.take(wuid, post, wilds_expedition::ANIMAL_CHARGES) {
        Some(taken) => {
            let mut gained: Vec<(String, u32)> = Vec::new();
            for (item, count) in yields.drops {
                give_item(host, player, item, *count);
                gained.push((short_name(item), *count));
            }
            play_oneshot(host, level, rt, player, "minecraft:entity.item.pickup", 0.7, 1.1);
            wilds_expedition::animal_message(&gained, taken.left)
        }
        None => wilds_expedition::MSG_ANIMAL_EMPTY.to_owned(),
    };
    set_toast(rt, uuid, msg);
    push_hud_sync(host, level, rt, player);
}

/// A comet called with a Comet Beacon, on its way to the ground of the Wild `seed` names.
pub(crate) struct FallingComet {
    pub(crate) seed: i64,
    pub(crate) heart: [i32; 3],
    pub(crate) caller: u128,
}

/// The blocks of a called comet: its heart, on top of its stone. A block of the Wild stays where
/// it is once harvested, so a heart closed in by the stone could never be reached.
pub(crate) fn called_comet_blocks([x, y, z]: [i32; 3]) -> [([i32; 3], &'static str); 6] {
    const STONE: &str = "baf2:isotope_comet_block";
    [
        ([x, y, z], "baf2:isotope_comet_heart"),
        ([x, y - 1, z], STONE),
        ([x + 1, y - 1, z], STONE),
        ([x - 1, y - 1, z], STONE),
        ([x, y - 1, z + 1], STONE),
        ([x, y - 1, z - 1], STONE),
    ]
}

/// Sets down the comets whose ground is loaded. The engine only writes a block in the level it is
/// ticking, in a chunk that is loaded, and a refusal is easy to miss: this runs in the tick of the
/// Wild itself, and a comet waits there for its caller to arrive.
pub(crate) fn land_comets(host: &mut dyn ServerHost, level: LevelRef, dim: &str, rt: &mut FactoryRuntime) {
    if rt.falling_comets.is_empty() {
        return;
    }
    let Some(seed) = rt.wilds.as_ref().filter(|w| w.active_dim() == dim).map(|w| w.active_seed) else {
        return;
    };
    // The comets of another cycle went with its world.
    rt.falling_comets.retain(|comet| comet.seed == seed);
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    for comet in std::mem::take(&mut rt.falling_comets) {
        let blocks = called_comet_blocks(comet.heart);
        if blocks.iter().any(|(at, _)| level.block_state(host, *at).is_none()) {
            rt.falling_comets.push(comet);
            continue;
        }
        // A comet called down is a new one for its caller, even where another fell this cycle.
        rt.wilds_harvest.begin_cycle(seed);
        for (at, id) in blocks {
            if let Some(state) = host.block_state_id(id) {
                let _ = level.set_block(host, at, state, flags);
            }
            // The caller may still see the last comet as they emptied it: where the block
            // written is the one already there, nothing tells their client, so say it again.
            rt.wilds_harvest.recharge(comet.caller, at);
            level.send_block_updated(host, at);
        }
        log::info!("baf2 wilds: called comet down at {:?}", comet.heart);
    }
}

/// Runs Wilds block-mutating systems (`tick_wilds_places` + `wilds_events`) strictly inside
/// `hook_level_tick_post` while the active Wilds dimension is the ticking level (`P0-13`!).
pub(crate) fn tick_wilds_level_world(
    host: &mut dyn ServerHost,
    dim: &str,
    rt: &mut FactoryRuntime,
    tick: u64,
) {
    if !tick.is_multiple_of(wilds_mobs::DIRECTOR_TICKS) {
        return;
    }
    let Some(active_dim) = rt.wilds.as_ref().map(|w| w.active_dim()) else {
        return;
    };
    if active_dim != dim {
        return;
    }
    let seed = rt.wilds_seed();
    let players: Vec<(PlayerRef, [f64; 3], bool)> = host
        .players()
        .server_players()
        .into_iter()
        .filter(|p| player_dim_id(&*host, *p) == dim)
        .filter_map(|p| {
            let at = EntityRef::from(p).position(&*host)?;
            let settled = rt.wilds.as_ref().is_none_or(|w| !w.has_sky_drop_immunity(p.uuid(), tick));
            Some((p, at, settled))
        })
        .collect();
    tick_wilds_places(host, rt, dim, seed, tick, &players);
    let alerts = rt.wilds_events.tick(host, dim, seed, tick, &players);
    for alert in alerts {
        if let Some(player) = host.player(alert.recipient) {
            let line = chat_text::wilds_waypoint_alert_line(
                &alert.message,
                alert.kind,
                alert.pos,
                &alert.label,
            );
            let _ = player.tell(host, line);
        }
    }
    let woken = rt.wilds_events.take_ambushes();
    for (biome, at) in woken {
        rt.wilds_mobs.ambush(host, dim, seed, biome, at);
    }
    tick_wilds_mobs(host, rt, dim, seed, tick, &players);
}

/// The creatures of the Wild, once a second: guards take their posts near players, roaming
/// creatures come and go with theirs. The engine creates and finds an entity only in the level
/// it is ticking, and says nothing when it refuses: this belongs to the tick of the Wild itself,
/// never to `server_tick`, where the level in place is the one of the islands as soon as
/// somebody is at home.
fn tick_wilds_mobs(
    host: &mut dyn ServerHost,
    rt: &mut FactoryRuntime,
    dim: &str,
    seed: i64,
    tick: u64,
    players: &[(PlayerRef, [f64; 3], bool)],
) {
    let restless = rt.wilds_events.storming();
    let started = std::time::Instant::now();
    rt.wilds_mobs.tick(host, dim, seed, tick, players, restless);
    let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
    let mobs_total = rt.wilds_mobs.tracked_count();
    if let Ok(mut g) = shared_staff().inner.lock() {
        g.wilds_mobs_total = mobs_total;
        g.wilds_ai_tick_ms_avg = if g.wilds_ai_tick_ms_avg <= 0.0 {
            elapsed_ms
        } else {
            g.wilds_ai_tick_ms_avg * 0.8 + elapsed_ms * 0.2
        };
    }
}

/// The Wild as each player sees it, once per tick: the nodes they emptied are shown emptied to
/// them alone, and the harvest counts are saved with the world.
pub(crate) fn tick_wilds_harvest(host: &mut dyn ServerHost, rt: &mut FactoryRuntime, tick: u64) {
    // No cycle is known while the Wild's lifecycle is away (no world database): keep the book.
    if rt.wilds.is_some() {
        let seed = rt.wilds_seed();
        rt.wilds_harvest.begin_cycle(seed);
    }

    let mut due: Vec<(u128, [i32; 3])> = Vec::new();
    rt.wilds_show_queue.retain(|(at, uuid, pos)| {
        let now = *at <= tick;
        if now {
            due.push((*uuid, *pos));
        }
        !now
    });
    for (uuid, pos) in due {
        if let Some(player) = host.player(uuid)
            && is_wilds_dimension(&player_dim_id(&*host, player))
        {
            show_emptied_node(host, rt, player, pos);
        }
    }

    // Stagger periodic emptied-node reshow across ticks (`uuid % 40`) & cache BlockState lookups
    // so 15 concurrent Wilds players NEVER spike one tick with thousands of `show_block` calls!
    let mut look_cache: HashMap<&'static str, mod_api::BlockState> = HashMap::new();
    for player in host.players().server_players() {
        let slot_offset = (player.uuid() as u64) % WILDS_RESHOW_TICKS;
        if !(tick + slot_offset).is_multiple_of(WILDS_RESHOW_TICKS) {
            continue;
        }
        if !is_wilds_dimension(&player_dim_id(&*host, player)) {
            continue;
        }
        let Some(at) = EntityRef::from(player).position(&*host) else {
            continue;
        };
        let center = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
        let wuid = islands_hub::wilds_profile_uid(rt, player.uuid());
        for (pos, look) in rt.wilds_harvest.emptied_near(wuid, center, WILDS_RESHOW_RADIUS) {
            let state = match look_cache.get(look) {
                Some(&st) => Some(st),
                None => host.block_state_id(look).inspect(|&st| {
                    look_cache.insert(look, st);
                }),
            };
            if let Some(st) = state {
                let _ = player.show_block(host, pos, st);
            }
        }
    }

    if tick.is_multiple_of(WILDS_HARVEST_SAVE_TICKS) {
        save_wilds_harvest(rt);
    }
}

/// What one harvest in the Wild gave, for the message shown to the player.
#[derive(Default)]
pub(crate) struct WildsHarvestTally {
    /// Items given, in the order they were first given.
    pub(crate) items: Vec<(&'static str, u32)>,
    /// Blocks that gave something.
    pub(crate) blocks: u32,
    /// Harvests left on the block that was hit, and how many it allows per cycle.
    pub(crate) hit: Option<(u8, u8)>,
    /// The block that was hit had nothing left for this player.
    pub(crate) hit_empty: bool,
}

impl WildsHarvestTally {
    pub(crate) fn add(&mut self, item: &'static str, count: u32) {
        match self.items.iter_mut().find(|(id, _)| *id == item) {
            Some((_, n)) => *n += count,
            None => self.items.push((item, count)),
        }
    }

    /// The line shown to the player, or `None` when nothing happened.
    pub(crate) fn message(&self) -> Option<String> {
        if self.blocks == 0 {
            return self.hit_empty.then(|| wilds_harvest::MSG_NODE_EMPTY.to_owned());
        }
        let gained: Vec<(String, u32)> = self.items.iter().map(|(id, n)| (short_name(id), *n)).collect();
        Some(wilds_harvest::harvest_message(&gained, self.blocks, self.hit))
    }
}

/// Harvests the Wild block at `pos` for `player` without touching the block (`wilds_harvest.rs`).
/// Answers whether the block gave something.
#[allow(clippy::too_many_arguments)]
pub(crate) fn harvest_wilds_block(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    pos: [i32; 3],
    block_id: &str,
    multiplier: u32,
    tally: &mut WildsHarvestTally,
    is_hit: bool,
) -> bool {
    let uuid = player.uuid();
    let wuid = islands_hub::wilds_profile_uid(rt, uuid);
    let seed = rt.wilds_seed();
    rt.wilds_harvest.begin_cycle(seed);
    let multiplier = multiplier.max(1);

    // A deposit standing in the Wild: its raw ore, like on an island, but a set number of times.
    if let Some(raw_ore) = recipes::deposit_to_raw_ore(block_id) {
        let charges = wilds_harvest::DEPOSIT_CHARGES;
        let Some(taken) = rt.wilds_harvest.take(wuid, pos, charges) else {
            tally.hit_empty |= is_hit;
            return false;
        };
        give_item(host, player, raw_ore, multiplier);
        tally.add(raw_ore, multiplier);
        tally.blocks += 1;
        if is_hit {
            tally.hit = Some((taken.left, charges));
        }
        return true;
    }

    let Some(def) = wilds_harvest::node_def(block_id) else {
        return false;
    };
    let Some(taken) = rt.wilds_harvest.take(wuid, pos, def.charges) else {
        tally.hit_empty |= is_hit;
        // The dig the game refused sent the real block back: show the emptied one again.
        rt.wilds_show_queue.push((rt.tick + WILDS_SHOW_DELAY_TICKS, uuid, pos));
        return false;
    };
    if taken.left == 0 {
        rt.wilds_harvest.set_emptied(wuid, pos, def.emptied);
        rt.wilds_show_queue.push((rt.tick + WILDS_SHOW_DELAY_TICKS, uuid, pos));
    }
    for (item, count) in def.drops {
        give_item(host, player, item, count * multiplier);
        tally.add(item, count * multiplier);
    }
    if taken.first
        && let Some((extra, one_in)) = def.carried
        && wilds_harvest::carries_extra(pos, seed, one_in)
    {
        give_item(host, player, extra, 1);
        tally.add(extra, 1);
    }
    tally.blocks += 1;
    if is_hit {
        tally.hit = Some((taken.left, def.charges));
    }
    if def.rare {
        grant_modded_achievement(host, level, rt, player, "baf2:mine_rare_ore");
    }
    if block_id == "baf2:isotope_comet_heart" {
        record_quest_event_by(rt, player, QuestEvent::CometHeartBroken);
    }
    true
}

/// Whether `player` can still harvest the Wild block at `pos` this cycle.
pub(crate) fn wilds_block_has_harvest_left(rt: &FactoryRuntime, player: u128, pos: [i32; 3], block_id: &str) -> bool {
    let wuid = islands_hub::wilds_profile_uid(rt, player);
    wilds_harvest::charges_of(block_id).is_some_and(|charges| rt.wilds_harvest.left(wuid, pos, charges) > 0)
}

/// The harvest of a dig finished on the Wild block at `pos`: that block, and with a tool that
/// reaches further, the blocks of the same kind around it. Tells the player what they got. True when
/// it gave something: the dig wears the tool.
#[allow(clippy::too_many_arguments)]
pub(crate) fn harvest_wilds_dig(
    host: &mut dyn ServerHost,
    level: LevelRef,
    rt: &mut FactoryRuntime,
    player: PlayerRef,
    pos: [i32; 3],
    block_id: &str,
    held_id: &str,
    crouching: bool,
) -> bool {
    let uuid = player.uuid();
    // A chest is opened with a click: a hit says so.
    if horizon_baf2_proto::wilds_chest_rank(block_id).is_some() {
        set_toast(rt, uuid, horizon_baf2_proto::WILDS_CHEST_CLICK_HINT);
        push_hud_sync(host, level, rt, player);
        return false;
    }
    // An ore gives nothing to a tool too weak for it (docs/WORLDS.md, D-24).
    if let Some(need) = wilds_harvest::tool_missing(block_id, held_id) {
        play_oneshot(host, level, rt, player, "minecraft:block.anvil.land", 0.25, 1.6);
        set_toast(rt, uuid, wilds_harvest::tool_missing_message(need));
        push_hud_sync(host, level, rt, player);
        return false;
    }
    let is_deposit = recipes::is_deposit_block(block_id);
    if !is_deposit && wilds_harvest::node_def(block_id).is_none() {
        set_toast(rt, uuid, multiplayer::WILDS_NO_EDIT_REASON);
        push_hud_sync(host, level, rt, player);
        return false;
    }

    // Crouching on a deposit takes its Deposit Seed, once per cycle, and leaves the deposit.
    if is_deposit && crouching {
        let seed = rt.wilds_seed();
        rt.wilds_harvest.begin_cycle(seed);
        let wuid = islands_hub::wilds_profile_uid(rt, uuid);
        let (msg, got) = match recipes::deposit_to_seed(block_id) {
            Some(seed_item) if rt.wilds_harvest.take_seed(wuid, pos) => {
                give_item(host, player, seed_item, 1);
                play_oneshot(host, level, rt, player, "baf2:craft_chime", 0.7, 1.2);
                (format!("+1 {}", short_name(seed_item)), true)
            }
            _ => (wilds_harvest::MSG_SEED_TAKEN.to_owned(), false),
        };
        set_toast(rt, uuid, msg);
        push_hud_sync(host, level, rt, player);
        return got;
    }

    let multiplier = wilds_harvest::tool_multiplier(held_id);
    let mut tally = WildsHarvestTally::default();
    harvest_wilds_block(host, level, rt, player, pos, block_id, multiplier, &mut tally, true);

    let reach = wilds_harvest::tool_reach(held_id);
    if reach > 0 && !is_deposit {
        // Bounded connected-vein BFS (`<= 32` blocks) instead of scanning `17x7x17 = 2,023` blocks
        // per swing with Nova Multitool (60x faster on 2 OCPU ARM64!).
        const MAX_VEIN_HARVEST_BLOCKS: usize = 32;
        let height = reach.min(wilds_harvest::TOOL_REACH_HEIGHT);
        let mut seen: HashSet<[i32; 3]> = HashSet::with_capacity(MAX_VEIN_HARVEST_BLOCKS * 2);
        let mut queue: VecDeque<[i32; 3]> = VecDeque::new();
        seen.insert(pos);
        queue.push_back(pos);
        let mut extra_count = 0usize;
        while let Some(cur) = queue.pop_front() {
            if extra_count >= MAX_VEIN_HARVEST_BLOCKS {
                break;
            }
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if dx == 0 && dy == 0 && dz == 0 {
                            continue;
                        }
                        let near = [cur[0] + dx, cur[1] + dy, cur[2] + dz];
                        if (near[0] - pos[0]).abs() > reach
                            || (near[1] - pos[1]).abs() > height
                            || (near[2] - pos[2]).abs() > reach
                            || !seen.insert(near)
                        {
                            continue;
                        }
                        if level
                            .block(&*host, near)
                            .is_some_and(|k| k.id(&*host) == block_id)
                        {
                            harvest_wilds_block(
                                host, level, rt, player, near, block_id, multiplier, &mut tally, false,
                            );
                            extra_count += 1;
                            if extra_count >= MAX_VEIN_HARVEST_BLOCKS {
                                break;
                            }
                            queue.push_back(near);
                        }
                    }
                    if extra_count >= MAX_VEIN_HARVEST_BLOCKS {
                        break;
                    }
                }
                if extra_count >= MAX_VEIN_HARVEST_BLOCKS {
                    break;
                }
            }
        }
    }

    if tally.blocks > 0 {
        play_oneshot(host, level, rt, player, "baf2:press_snap", 0.5, 1.25);
    }
    if let Some(msg) = tally.message() {
        set_toast(rt, uuid, msg);
    }
    push_hud_sync(host, level, rt, player);
    tally.blocks > 0
}

