//! Unified `The Wilds` 3-hour Automatic Ping-Pong Lifecycle (`wilds_a` <-> `wilds_b`),
//! Immersive 3–4 s Transit Scene (`baf2_engine:wilds_transit`), and Debounced Biome Transition
//! Tracker (`ADR-0010`).
//!
//! Why 2-ID ping-pong (`wilds_a` <-> `wilds_b`)?
//! Horizon's `runtime_levels::leaked_level` caches each unique `(level_id, dimension_type)` pair
//! in a process-lifetime table (`O(1)` 2 entries forever instead of unbounded leak on fresh IDs).
//!
//! Reset flow:
//! 1. Broadcast progressive countdown warnings at `T-15m`, `T-5m`, `T-1m`, `T-10s`.
//! 2. At `T = 0`:
//!    - Snapshot every player currently inside the active Wilds instance + their `previous_biome_index`.
//!    - Teleport all Wilds players to `baf2_engine:wilds_transit` (`[0.5, 100.0, 0.5]`) with slow fall,
//!      cosmic particles, chime sound, and live `WildsTransitSnapshot` progress bar.
//!    - Queue `runtime_levels().delete(old_dim)` (guaranteed 0 `PlayersInside`) and
//!      `runtime_levels().open(new_dim, RuntimeLevel::new(DIM_WILDS_TEMPLATE, Mod(GEN_WILDS_ID), new_seed))`.
//! 3. After `70` ticks (`3.5 s`) AND once `runtime_levels().is_open(new_dim)` is `true`:
//!    - Sky-drop every transiting player from `surface + 24` directly into their **previous biome**
//!      in the brand-new seed (temporary 8 s fall immunity + arrival chime + native biome banner!).

use crate::wilds_world::{GEN_WILDS_ID, wilds_biome_at, wilds_biome_def, wilds_landing};
use crate::world_db::{WorldDb, unix_now};
use horizon_baf2_proto::{
    DIM_WILDS_A, DIM_WILDS_B, DIM_WILDS_TEMPLATE, DIM_WILDS_TRANSIT, WILDS_DROP_PAD_ENTRY_HEIGHT,
    WILDS_SKYFALL_ENTRY_HEIGHT, WILDS_SKYFALL_VELOCITY_Y, WildsHudSnapshot, WildsLootChip,
    WildsTransitSnapshot, is_wilds_dimension, wilds_biome_is_pvp, wilds_biome_tier,
};
use mod_api::{
    ChunkRequestTicket, ChunkTicketState, EntityRef, ParticleKey, ParticleOptions, PlayerRef,
    RuntimeGenerator, RuntimeLevel, ServerHost, SoundSource, Text, TicketController,
};
use std::collections::{HashMap, HashSet};

/// Minimum duration of the immersive Wilds reset transit scene (`3.5 s = 70 ticks`).
pub const TRANSIT_SCENE_TICKS: u64 = 70;
/// Temporary fall-damage immunity granted after any sky-drop (`12 s = 240 ticks`).
pub const SKY_DROP_IMMUNITY_TICKS: u64 = 240;
/// Spatial/temporal hysteresis before switching a walking player's Wilds banner (`8 ticks = 0.4 s`).
const BIOME_DEBOUNCE_TICKS: u32 = 8;

/// Active background Wilds landing chunk preload started while a player plunges into the abyss
/// off Map Îles (`Y < 54.0` -> `Y <= -28.0`), guaranteeing 0 chunk pop-in and 0 loading screen!
pub struct SkyfallPreload {
    pub seed: i64,
    pub biome_index: u8,
    pub landing: [f64; 3],
    pub surface_y: f32,
    pub tickets: Vec<ChunkRequestTicket>,
    pub started_tick: u64,
    pub release_after_tick: Option<u64>,
}

/// Pending Wilds entry (Drop Pad, `/wilds`, Comet Beacon, or `/back` into Wilds) preloading the
/// full `5×5` (25-chunk) landing grid BEFORE `teleport_to_level` so `server_travel` never holds
/// `g.landing = true` and the player never experiences rollback or double-fall!
pub struct PendingWildsDrop {
    pub seed: i64,
    pub biome_index: u8,
    pub landing: [f64; 3],
    pub sky_height_offset: f64,
    pub entry_vy: f64,
    pub rot: Option<[f32; 2]>,
    pub tickets: Vec<ChunkRequestTicket>,
    pub started_tick: u64,
    pub is_back_tp: bool,
}

/// Outcome returned by `tick_pending_drops` when a preloaded Wilds entry executes cleanly.
#[derive(Clone, Debug)]
pub struct CompletedWildsDrop {
    pub player_uuid: u128,
    pub biome_index: u8,
    pub is_back_tp: bool,
}

#[derive(Clone, Debug)]
pub struct PlayerWildsTracker {
    pub current_biome: u8,
    pub pending_biome: Option<(u8, u32)>,
    pub transition_seq: u32,
}

#[derive(Clone, Debug)]
pub enum WildsPhase {
    /// Waiting for initial startup runtime level (`wilds_a` or `wilds_b`) to report `is_open`.
    OpeningInitial,
    /// Normal running state until `next_reset_unix`.
    Running,
    /// Active 3–4 s immersive reset transition scene inside `baf2_engine:wilds_transit`.
    Transiting {
        old_dim: &'static str,
        new_dim: &'static str,
        new_seed: i64,
        started_tick: u64,
        delete_done: bool,
        open_queued: bool,
        /// `(player_uuid_u128, previous_biome_index)`
        players: Vec<(u128, u8)>,
    },
}

pub struct WildsLifecycle {
    pub active_is_b: bool,
    pub active_seed: i64,
    pub next_reset_unix: i64,
    pub interval_secs: i64,
    pub phase: WildsPhase,
    pub warned_thresholds: HashSet<i64>,
    pub player_biomes: HashMap<u128, PlayerWildsTracker>,
    pub sky_drop_immunity_until: HashMap<u128, u64>,
    pub skyfall_preloads: HashMap<u128, SkyfallPreload>,
    /// Preloading Drop Pad / `/wilds` / Comet Beacon / `/back` entries awaiting full 5×5 chunk ready.
    pub pending_drops: HashMap<u128, PendingWildsDrop>,
    /// Downward velocity applied in `player_changed_dimension` AFTER Horizon's `Respawn` +
    /// `PlayerPosition` settles (never wiped to `0` by `g.new_body(true)`!).
    pub pending_entry_velocity: HashMap<u128, f64>,
    /// The landings each player already had in the cycle `landings_of`, the last one at the end.
    landings_of: i64,
    landings_seen: HashMap<u128, Vec<[i32; 2]>>,
    next_transition_seq: u32,
    rng_state: u64,
    /// How many cycles the terrain of a season lasts before a new one is drawn.
    season_cycles: u32,
}

impl WildsLifecycle {
    pub fn load_or_init(db: &WorldDb, interval_secs: i64) -> Self {
        let now = unix_now();
        let active_is_b = db
            .get_meta("wilds_active_slot")
            .ok()
            .flatten()
            .is_some_and(|s| s == "b");
        let saved_seed = db
            .get_meta("wilds_active_seed")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok());
        // A new world starts on the first cycle of a season.
        let active_seed = saved_seed
            .unwrap_or_else(|| next_cycle_or_season_seed(0, 1, now as u64 ^ 0x5749_4C44_535F_3031));
        let mut next_reset_unix = db
            .get_meta("wilds_next_reset_unix")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&ts| ts > now && ts <= now + interval_secs + 60)
            .unwrap_or(now + interval_secs);
        // A Wild generated before the seed told the season from the cycle has no monument and
        // another ground than the one computed now: it turns over soon instead of in 3 hours.
        let layout_known = db.get_meta(SEED_LAYOUT_META_KEY).ok().flatten().as_deref() == Some(SEED_LAYOUT);
        if !layout_known {
            if saved_seed.is_some() {
                next_reset_unix = next_reset_unix.min(now + OLD_LAYOUT_RESET_SECS);
            }
            let _ = db.set_meta(SEED_LAYOUT_META_KEY, SEED_LAYOUT);
        }

        let _ = db.set_meta("wilds_active_slot", if active_is_b { "b" } else { "a" });
        let _ = db.set_meta("wilds_active_seed", &active_seed.to_string());
        let _ = db.set_meta("wilds_next_reset_unix", &next_reset_unix.to_string());

        Self {
            active_is_b,
            active_seed,
            next_reset_unix,
            interval_secs,
            phase: WildsPhase::OpeningInitial,
            warned_thresholds: HashSet::new(),
            player_biomes: HashMap::new(),
            sky_drop_immunity_until: HashMap::new(),
            skyfall_preloads: HashMap::new(),
            pending_drops: HashMap::new(),
            pending_entry_velocity: HashMap::new(),
            landings_of: active_seed,
            landings_seen: HashMap::new(),
            next_transition_seq: 1,
            rng_state: (now as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (active_seed as u64),
            season_cycles: season_cycles_from_env(),
        }
    }

    pub fn active_dim(&self) -> &'static str {
        if self.active_is_b {
            DIM_WILDS_B
        } else {
            DIM_WILDS_A
        }
    }

    pub fn inactive_dim(&self) -> &'static str {
        if self.active_is_b {
            DIM_WILDS_A
        } else {
            DIM_WILDS_B
        }
    }

    pub fn reset_in_secs(&self, now_unix: i64) -> u32 {
        (self.next_reset_unix - now_unix).max(0) as u32
    }

    #[allow(dead_code)]
    pub fn is_open(&self, host: &mut dyn ServerHost) -> bool {
        host.runtime_levels().is_open(self.active_dim())
    }

    pub fn has_sky_drop_immunity(&self, player_uuid: u128, tick: u64) -> bool {
        self.sky_drop_immunity_until
            .get(&player_uuid)
            .is_some_and(|&until| tick < until)
    }

    /// Returns `true` while `player_uuid` is actively plunging into the abyss, preloading a Wilds
    /// entry, or descending under sky-drop immunity — used by `player_move_check` to exempt
    /// legitimate high-speed vertical falls from `MoveFail::TooQuickly` rubber-banding.
    pub fn is_skyfall_move_exempt(&self, player_uuid: u128, tick: u64) -> bool {
        self.has_sky_drop_immunity(player_uuid, tick)
            || self.skyfall_preloads.contains_key(&player_uuid)
            || self.pending_drops.contains_key(&player_uuid)
    }

    pub fn has_pending_drop(&self, player_uuid: u128) -> bool {
        self.pending_drops.contains_key(&player_uuid)
    }

    pub fn take_pending_entry_velocity(&mut self, player_uuid: u128) -> Option<f64> {
        self.pending_entry_velocity.remove(&player_uuid)
    }

    pub fn grant_sky_drop_immunity(&mut self, player_uuid: u128, tick: u64) {
        self.sky_drop_immunity_until
            .insert(player_uuid, tick.saturating_add(SKY_DROP_IMMUNITY_TICKS));
    }

    /// Draws where a player enters the Wild (`docs/WORLDS.md`, D-23): one of the landing spots of
    /// the cycle, in a quiet biome and away from every place, that this player did not have yet
    /// and far from their last one. Returns the feet position, the height of the ground and the
    /// biome.
    pub fn pick_landing(&mut self, player_uuid: u128) -> ([f64; 3], i32, u8) {
        self.rng_state = splitmix64(self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15));
        if self.landings_of != self.active_seed {
            self.landings_of = self.active_seed;
            self.landings_seen.clear();
        }
        wilds_landing(self.rng_state, self.active_seed, self.landings_seen.entry(player_uuid).or_default())
    }

    /// Ensures the initial active Wilds runtime level is opened at startup.
    pub fn ensure_initial_open(&mut self, host: &mut dyn ServerHost) {
        let dim = self.active_dim();
        if host.runtime_levels().is_open(dim) {
            if matches!(self.phase, WildsPhase::OpeningInitial) {
                self.phase = WildsPhase::Running;
            }
            return;
        }
        let req = RuntimeLevel::new(
            DIM_WILDS_TEMPLATE,
            RuntimeGenerator::Mod(GEN_WILDS_ID.to_owned()),
            self.active_seed,
        );
        match host.runtime_levels().open(dim, req) {
            Ok(_) => {
                log::info!(
                    "baf2 wilds: queued opening initial runtime Wilds '{}' (seed={})",
                    dim,
                    self.active_seed
                );
            }
            Err(err) => {
                log::debug!("baf2 wilds: open('{dim}') returned {err:?}");
            }
        }
    }

    /// Begins pre-loading a 5×5 chunk grid around a randomly chosen safe Wilds landing anchor
    /// while the player falls off Map Îles (`Y < 54`), so chunks are 100% resident in RAM before
    /// the seamless peak-black swap at `Y <= -28` (`ADR-0012`).
    pub fn ensure_skyfall_preload(
        &mut self,
        host: &mut dyn ServerHost,
        player_uuid: u128,
        tick: u64,
        ctrl: TicketController,
    ) {
        // P0-26: Never preload chunks into a dying or transiting Wilds dimension!
        if !matches!(self.phase, WildsPhase::Running) {
            return;
        }
        if let Some(existing) = self.skyfall_preloads.get(&player_uuid)
            && existing.release_after_tick.is_none()
            && existing.seed == self.active_seed
        {
            return;
        }
        let dim = self.active_dim();
        if !host.runtime_levels().is_open(dim) {
            return;
        }
        let Some(wilds_level) = host.level(dim) else {
            return;
        };
        let (landing, surf_y, biome_index) = self.pick_landing(player_uuid);
        let cx = (landing[0].floor() as i32) >> 4;
        let cz = (landing[2].floor() as i32) >> 4;
        let mut tickets = Vec::with_capacity(25);
        for dx in -2..=2 {
            for dz in -2..=2 {
                if let Some(t) = wilds_level.request_chunk(host, [cx + dx, cz + dz], ctrl, true) {
                    tickets.push(t);
                }
            }
        }
        if let Some(old) = self.skyfall_preloads.insert(
            player_uuid,
            SkyfallPreload {
                seed: self.active_seed,
                biome_index,
                landing,
                surface_y: surf_y as f32,
                tickets,
                started_tick: tick,
                release_after_tick: None,
            },
        ) {
            for t in old.tickets {
                let _ = t.release(host);
            }
        }
    }

    /// Returns whether ALL 25 chunks (`5×5`) of a player's Wilds preload are loaded (or timed out
    /// after `70` ticks = 3.5 s). Matching Horizon's `arrive_server_trips` 5×5 check prevents
    /// `g.landing = true` from silently dropping client movement packets on arrival!
    pub fn is_skyfall_preload_ready(&self, host: &dyn ServerHost, player_uuid: u128, tick: u64) -> bool {
        let Some(pre) = self.skyfall_preloads.get(&player_uuid) else {
            return true;
        };
        if tick.saturating_sub(pre.started_tick) >= 70 {
            return true;
        }
        if pre.tickets.is_empty() {
            return true;
        }
        pre.tickets
            .iter()
            .all(|t| t.state(host) == Some(ChunkTicketState::Ready))
    }

    /// Releases expired or abandoned Wilds skyfall preload tickets cleanly (zero ticket leaks).
    pub fn tick_skyfall_preloads(&mut self, host: &mut dyn ServerHost, tick: u64) {
        let mut to_release = Vec::new();
        self.skyfall_preloads.retain(|_, pre| {
            let expired = match pre.release_after_tick {
                Some(until) => tick >= until,
                None => tick.saturating_sub(pre.started_tick) >= 160,
            };
            if expired {
                to_release.append(&mut pre.tickets);
                false
            } else {
                true
            }
        });
        for t in to_release {
            let _ = t.release(host);
        }
    }

    /// Executes the seamless peak-black abyssal void-fall -> The Wilds high-altitude sky-drop:
    /// teleports to `surface + 110` with continuous downward velocity (`vy = -1.65`) so the
    /// reverse `pitch black -> blue sky` reveal feels like one uninterrupted plunge (`ADR-0012`).
    pub fn execute_abyss_skyfall_drop(
        &mut self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        player_uuid: u128,
        tick: u64,
    ) -> Option<(u8, f32)> {
        // P0-26: Block new Wilds entries during rotation/startup so players never enter `old_dim`!
        if !matches!(self.phase, WildsPhase::Running) {
            return None;
        }
        let dim = self.active_dim();
        if !host.runtime_levels().is_open(dim) {
            return None;
        }
        let (biome_index, landing, surf_y) = if let Some(pre) = self
            .skyfall_preloads
            .get_mut(&player_uuid)
            // One that already served stays a while for its chunks: it is not drawn again.
            .filter(|pre| pre.seed == self.active_seed && pre.release_after_tick.is_none())
        {
            pre.release_after_tick = Some(tick.saturating_add(160));
            (pre.biome_index, pre.landing, pre.surface_y)
        } else {
            self.release_player_skyfall_preload(host, player_uuid);
            let (l, sy, b) = self.pick_landing(player_uuid);
            (b, l, sy as f32)
        };
        let drop_pos = [
            landing[0],
            landing[1] + WILDS_SKYFALL_ENTRY_HEIGHT,
            landing[2],
        ];
        // Pass `None` for rotation to preserve the player's exact live camera yaw & pitch seamlessly!
        if !EntityRef::from(player).teleport_to_level(host, dim, drop_pos, None) {
            return None;
        }
        // Defer downward entry velocity until `player_changed_dimension` runs AFTER Horizon's
        // `run_level_teleports` + `g.new_body(true)` + `PlayerPosition(delta=0)` settle!
        self.pending_entry_velocity
            .insert(player_uuid, WILDS_SKYFALL_VELOCITY_Y);
        self.grant_sky_drop_immunity(player_uuid, tick);
        self.force_set_player_biome(player_uuid, biome_index);
        Some((biome_index, surf_y))
    }

    /// Requests all 25 (`5×5`) landing chunks around `target` (or a freshly picked landing) before
    /// executing a Drop Pad / `/wilds` / Comet Beacon / `/back` teleport into The Wilds.
    /// - Returns `Ok(Some(biome))` if all 25 chunks were ALREADY resident & the drop ran immediately.
    /// - Returns `Ok(None)` if preloading was queued (auto-completes inside `tick_pending_drops`).
    /// - Returns `Err(reason)` if The Wilds is currently unavailable / transiting.
    #[allow(clippy::too_many_arguments)]
    pub fn queue_sky_drop_preload(
        &mut self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        player_uuid: u128,
        target: Option<[f64; 3]>,
        tick: u64,
        sky_height_offset: f64,
        entry_vy: f64,
        rot: Option<[f32; 2]>,
        ctrl: Option<TicketController>,
        is_back_tp: bool,
    ) -> Result<Option<u8>, &'static str> {
        if !matches!(self.phase, WildsPhase::Running) {
            return Err("Le Wild est en cours de génération : réessayez dans 2 s.");
        }
        let dim = self.active_dim();
        if !host.runtime_levels().is_open(dim) {
            return Err("Le Wild est en cours de génération : réessayez dans 2 s.");
        }
        let (landing, biome_index) = match target {
            Some(at) => (
                at,
                wilds_biome_at(at[0].floor() as i32, at[2].floor() as i32, self.active_seed),
            ),
            None => {
                let (landing, _, biome) = self.pick_landing(player_uuid);
                (landing, biome)
            }
        };

        let mut tickets = Vec::with_capacity(25);
        if let (Some(wilds_level), Some(ctrl)) = (host.level(dim), ctrl) {
            let cx = (landing[0].floor() as i32) >> 4;
            let cz = (landing[2].floor() as i32) >> 4;
            for dx in -2..=2 {
                for dz in -2..=2 {
                    if let Some(t) = wilds_level.request_chunk(host, [cx + dx, cz + dz], ctrl, true)
                    {
                        tickets.push(t);
                    }
                }
            }
        }
        let all_ready = tickets.is_empty()
            || tickets
                .iter()
                .all(|t| t.state(&*host) == Some(ChunkTicketState::Ready));
        if all_ready {
            // Keep the 5×5 preload tickets pinned for 6 seconds so chunks stay lit throughout descent.
            if !tickets.is_empty()
                && let Some(old) = self.skyfall_preloads.insert(
                    player_uuid,
                    SkyfallPreload {
                        seed: self.active_seed,
                        biome_index,
                        landing,
                        surface_y: landing[1] as f32,
                        tickets,
                        started_tick: tick,
                        release_after_tick: Some(tick.saturating_add(120)),
                    },
                )
            {
                for t in old.tickets {
                    let _ = t.release(host);
                }
            }
            let drop_pos = [landing[0], landing[1] + sky_height_offset, landing[2]];
            if !EntityRef::from(player).teleport_to_level(host, dim, drop_pos, rot) {
                return Err("Téléportation vers The Wilds impossible pour le moment.");
            }
            if entry_vy.abs() > 0.01 {
                self.pending_entry_velocity.insert(player_uuid, entry_vy);
            }
            self.grant_sky_drop_immunity(player_uuid, tick);
            self.force_set_player_biome(player_uuid, biome_index);
            let _ = player.play_sound(
                host,
                "minecraft:entity.enderman.teleport",
                SoundSource::Players,
                0.75,
                1.15,
            );
            return Ok(Some(biome_index));
        }

        if let Some(old) = self.pending_drops.insert(
            player_uuid,
            PendingWildsDrop {
                seed: self.active_seed,
                biome_index,
                landing,
                sky_height_offset,
                entry_vy,
                rot,
                tickets,
                started_tick: tick,
                is_back_tp,
            },
        ) {
            for t in old.tickets {
                let _ = t.release(host);
            }
        }
        Ok(None)
    }

    /// Steps pending preloaded Wilds drops every tick and executes them the instant all 25 (`5×5`)
    /// landing chunks report `Ready` (or after a 60-tick = 3 s safety timeout).
    pub fn tick_pending_drops(
        &mut self,
        host: &mut dyn ServerHost,
        tick: u64,
    ) -> Vec<CompletedWildsDrop> {
        if self.pending_drops.is_empty() {
            return Vec::new();
        }
        if !matches!(self.phase, WildsPhase::Running) {
            for (_, pd) in self.pending_drops.drain() {
                for t in pd.tickets {
                    let _ = t.release(host);
                }
            }
            return Vec::new();
        }
        let dim = self.active_dim();
        if !host.runtime_levels().is_open(dim) {
            return Vec::new();
        }
        let ready_ids: Vec<u128> = self
            .pending_drops
            .iter()
            .filter_map(|(&uid, pd)| {
                let timed_out = tick.saturating_sub(pd.started_tick) >= 60;
                let seed_mismatch = pd.seed != self.active_seed;
                let all_ready = pd.tickets.is_empty()
                    || pd
                        .tickets
                        .iter()
                        .all(|t| t.state(&*host) == Some(ChunkTicketState::Ready));
                (timed_out || seed_mismatch || all_ready).then_some(uid)
            })
            .collect();

        let mut completed = Vec::new();
        for uid in ready_ids {
            let Some(pd) = self.pending_drops.remove(&uid) else {
                continue;
            };
            if pd.seed != self.active_seed {
                for t in pd.tickets {
                    let _ = t.release(host);
                }
                continue;
            }
            let Some(player) = host.player(uid) else {
                for t in pd.tickets {
                    let _ = t.release(host);
                }
                continue;
            };
            if !pd.tickets.is_empty()
                && let Some(old) = self.skyfall_preloads.insert(
                    uid,
                    SkyfallPreload {
                        seed: self.active_seed,
                        biome_index: pd.biome_index,
                        landing: pd.landing,
                        surface_y: pd.landing[1] as f32,
                        tickets: pd.tickets,
                        started_tick: tick,
                        release_after_tick: Some(tick.saturating_add(120)),
                    },
                )
            {
                for t in old.tickets {
                    let _ = t.release(host);
                }
            }
            let drop_pos = [
                pd.landing[0],
                pd.landing[1] + pd.sky_height_offset,
                pd.landing[2],
            ];
            if EntityRef::from(player).teleport_to_level(host, dim, drop_pos, pd.rot) {
                if pd.entry_vy.abs() > 0.01 {
                    self.pending_entry_velocity.insert(uid, pd.entry_vy);
                }
                self.grant_sky_drop_immunity(uid, tick);
                self.force_set_player_biome(uid, pd.biome_index);
                let _ = player.play_sound(
                    host,
                    "minecraft:entity.enderman.teleport",
                    SoundSource::Players,
                    0.75,
                    1.15,
                );
                completed.push(CompletedWildsDrop {
                    player_uuid: uid,
                    biome_index: pd.biome_index,
                    is_back_tp: pd.is_back_tp,
                });
            }
        }
        completed
    }

    /// Sky-drops `player` into the active Wild (`surface + 24` drop, temporary fall immunity,
    /// immediate native biome banner trigger): at `target` when one is given (the feet position),
    /// at a landing drawn for them otherwise. Returns the biome they land in.
    #[allow(dead_code)]
    pub fn sky_drop_player(
        &mut self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        player_uuid: u128,
        target: Option<[f64; 3]>,
        tick: u64,
        sky_height_offset: f64,
    ) -> Option<u8> {
        // P0-26: Block manual Wilds entries while `Transiting` or `OpeningInitial`.
        if !matches!(self.phase, WildsPhase::Running) {
            return None;
        }
        self.sky_drop_player_unchecked(host, player, player_uuid, target, tick, sky_height_offset)
    }

    fn sky_drop_player_unchecked(
        &mut self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        player_uuid: u128,
        target: Option<[f64; 3]>,
        tick: u64,
        sky_height_offset: f64,
    ) -> Option<u8> {
        let dim = self.active_dim();
        if !host.runtime_levels().is_open(dim) {
            return None;
        }
        let (landing, biome_index) = match target {
            Some(at) => (at, wilds_biome_at(at[0].floor() as i32, at[2].floor() as i32, self.active_seed)),
            None => {
                let (landing, _, biome) = self.pick_landing(player_uuid);
                (landing, biome)
            }
        };
        let drop_pos = [landing[0], landing[1] + sky_height_offset, landing[2]];
        if !EntityRef::from(player).teleport_to_level(host, dim, drop_pos, Some([0.0, 15.0])) {
            return None;
        }
        self.grant_sky_drop_immunity(player_uuid, tick);
        self.force_set_player_biome(player_uuid, biome_index);
        let _ = player.play_sound(
            host,
            "minecraft:entity.enderman.teleport",
            SoundSource::Players,
            0.75,
            1.15,
        );
        Some(biome_index)
    }

    fn alloc_transition_seq(&mut self) -> u32 {
        self.next_transition_seq = self.next_transition_seq.wrapping_add(1).max(1);
        self.next_transition_seq
    }

    /// Immediately sets a player's current biome and bumps `transition_seq` so the native Horizon
    /// cinematic Wilds banner pops immediately upon landing or dimension change (even on re-entry!).
    pub fn force_set_player_biome(&mut self, player_uuid: u128, biome_index: u8) {
        let seq = self.alloc_transition_seq();
        let entry = self
            .player_biomes
            .entry(player_uuid)
            .or_insert(PlayerWildsTracker {
                current_biome: biome_index,
                pending_biome: None,
                transition_seq: seq,
            });
        entry.current_biome = biome_index;
        entry.pending_biome = None;
        entry.transition_seq = seq;
    }

    /// Updates walking biome tracking for a player currently in The Wilds with spatial/time
    /// hysteresis (`BIOME_DEBOUNCE_TICKS`) so walking along a biome border never spams the banner!
    /// Returns `Some(new_biome_index)` when a confirmed biome transition fires.
    pub fn tick_player_biome(
        &mut self,
        player_uuid: u128,
        world_pos: [i32; 3],
    ) -> Option<u8> {
        let sampled = wilds_biome_at(world_pos[0], world_pos[2], self.active_seed);
        if !self.player_biomes.contains_key(&player_uuid) {
            let seq = self.alloc_transition_seq();
            self.player_biomes.insert(
                player_uuid,
                PlayerWildsTracker {
                    current_biome: sampled,
                    pending_biome: None,
                    transition_seq: seq,
                },
            );
            return None;
        }
        let confirmed = {
            let entry = self.player_biomes.get_mut(&player_uuid)?;
            if sampled == entry.current_biome {
                entry.pending_biome = None;
                return None;
            }
            match entry.pending_biome {
                Some((b, ticks)) if b == sampled => {
                    if ticks + 1 >= BIOME_DEBOUNCE_TICKS {
                        entry.current_biome = sampled;
                        entry.pending_biome = None;
                        true
                    } else {
                        entry.pending_biome = Some((sampled, ticks + 1));
                        false
                    }
                }
                _ => {
                    entry.pending_biome = Some((sampled, 1));
                    false
                }
            }
        };
        if confirmed {
            let seq = self.alloc_transition_seq();
            if let Some(entry) = self.player_biomes.get_mut(&player_uuid) {
                entry.transition_seq = seq;
            }
            Some(sampled)
        } else {
            None
        }
    }

    pub fn release_player_skyfall_preload(&mut self, host: &mut dyn ServerHost, player_uuid: u128) {
        if let Some(pre) = self.skyfall_preloads.remove(&player_uuid) {
            for t in pre.tickets {
                let _ = t.release(host);
            }
        }
        if let Some(pd) = self.pending_drops.remove(&player_uuid) {
            for t in pd.tickets {
                let _ = t.release(host);
            }
        }
    }

    pub fn remove_transit_player(&mut self, player_uuid: u128) {
        if let WildsPhase::Transiting { players, .. } = &mut self.phase {
            players.retain(|(uid, _)| *uid != player_uuid);
        }
    }

    pub fn clear_player(&mut self, host: &mut dyn ServerHost, player_uuid: u128) {
        self.release_player_skyfall_preload(host, player_uuid);
        self.remove_transit_player(player_uuid);
        self.player_biomes.remove(&player_uuid);
        self.sky_drop_immunity_until.remove(&player_uuid);
        self.pending_entry_velocity.remove(&player_uuid);
    }

    /// Builds the native `WildsHudSnapshot` for a player currently standing inside `The Wilds`.
    pub fn build_hud_snapshot(
        &self,
        player_uuid: u128,
        fallback_pos: [i32; 3],
        now_unix: i64,
    ) -> WildsHudSnapshot {
        let (biome_index, transition_seq) = match self.player_biomes.get(&player_uuid) {
            Some(tr) => (tr.current_biome, tr.transition_seq),
            None => (
                wilds_biome_at(fallback_pos[0], fallback_pos[2], self.active_seed),
                1,
            ),
        };
        let def = wilds_biome_def(biome_index);
        let loot_chips = def
            .loot_items
            .iter()
            .map(|&(item_id, label)| WildsLootChip {
                item_id: item_id.to_owned(),
                label: label.to_owned(),
            })
            .collect();
        WildsHudSnapshot {
            in_wilds: true,
            biome_index: def.index,
            biome_name: def.name.to_owned(),
            benefits: def.benefits.to_owned(),
            pvp_enabled: wilds_biome_is_pvp(def.index),
            accent_argb: def.accent_argb,
            loot_items: loot_chips,
            transition_seq,
            reset_in_secs: self.reset_in_secs(now_unix),
            monument_hint: String::new(),
            streak: 0,
            wilds_seed: self.active_seed,
            biome_tier: wilds_biome_tier(def.index),
            minimap_markers: Vec::new(),
            active_waypoint: None,
            minimap_mode: 0,
            monument_name: String::new(),
            monument_target: None,
        }
    }

    /// Builds the immersive `WildsTransitSnapshot` while `player_uuid` is inside `wilds_transit`.
    pub fn build_transit_snapshot(
        &self,
        player_uuid: u128,
        current_tick: u64,
    ) -> Option<WildsTransitSnapshot> {
        let WildsPhase::Transiting {
            started_tick,
            players,
            ..
        } = &self.phase
        else {
            return None;
        };
        let biome_idx = players
            .iter()
            .find(|(uid, _)| *uid == player_uuid)
            .map(|(_, b)| *b)
            .unwrap_or(0);
        let def = wilds_biome_def(biome_idx);
        let elapsed = current_tick.saturating_sub(*started_tick);
        let progress = (elapsed as f32 / TRANSIT_SCENE_TICKS.max(1) as f32).clamp(0.0, 1.0);
        let subtitle = if progress < 0.40 {
            "Effondrement des anciens gisements..."
        } else if progress < 0.80 {
            "Génération des nouvelles Terres Sauvages..."
        } else {
            "Descente atmosphérique imminente !"
        };
        Some(WildsTransitSnapshot {
            active: true,
            headline: "Régénération de The Wilds".to_owned(),
            subtitle: subtitle.to_owned(),
            progress,
            returning_biome: def.name.to_owned(),
        })
    }

    /// Triggers an immediate Wilds ping-pong reset (called automatically every 3h or via admin `/wilds reset`).
    pub fn trigger_reset(
        &mut self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        current_tick: u64,
    ) -> bool {
        if matches!(self.phase, WildsPhase::Transiting { .. }) {
            return false;
        }
        let old_dim = self.active_dim();
        let new_dim = self.inactive_dim();
        self.rng_state = splitmix64(self.rng_state.wrapping_add(current_tick ^ 0xA5A5_5A5A));
        // Every cycle draws a new map (`docs/WORLDS.md`, D-22): the plan of the Wild is drawn from
        // the whole seed, cycle bits included. A season only counts the cycles.
        let new_seed = next_cycle_or_season_seed(self.active_seed, self.season_cycles, self.rng_state);

        // Snapshot all players currently inside `old_dim` and move them into `wilds_transit`
        let mut transiting_players = Vec::new();
        let players = host.players().server_players();
        for p in players {
            let p_dim = EntityRef::from(p)
                .level(&*host)
                .and_then(|lvl| lvl.dimension().id(&*host))
                .unwrap_or_default();
            if p_dim == old_dim {
                let uid = p.uuid();
                let pos = EntityRef::from(p).position(&*host).unwrap_or([0.0, 68.0, 0.0]);
                let prev_biome = self
                    .player_biomes
                    .get(&uid)
                    .map(|t| t.current_biome)
                    .unwrap_or_else(|| {
                        wilds_biome_at(
                            pos[0].floor() as i32,
                            pos[2].floor() as i32,
                            self.active_seed,
                        )
                    });
                transiting_players.push((uid, prev_biome));

                // Close any open Wilds chest/menu before moving into Transit (`T5`).
                host.close_menu(uid);
                // Move into the cosmic transit dimension!
                let _ = EntityRef::from(p).teleport_to_level(
                    host,
                    DIM_WILDS_TRANSIT,
                    [0.5, 100.0, 0.5],
                    Some([0.0, 0.0]),
                );
                let _ = p.play_sound(
                    host,
                    "minecraft:block.beacon.activate",
                    SoundSource::Players,
                    0.9,
                    1.15,
                );
                let _ = p.tell(
                    host,
                    Text::literal("✦ Le Wild se régénère : une nouvelle carte vous attend dans un instant..."),
                );
            }
        }

        // Release ALL pending skyfall preloads & pending drops tied to the old Wilds seed (`P0-26`)
        for (_, pre) in self.skyfall_preloads.drain() {
            for t in pre.tickets {
                let _ = t.release(host);
            }
        }
        for (_, pd) in self.pending_drops.drain() {
            for t in pd.tickets {
                let _ = t.release(host);
            }
        }
        self.pending_entry_velocity.clear();
        self.phase = WildsPhase::Transiting {
            old_dim,
            new_dim,
            new_seed,
            started_tick: current_tick,
            delete_done: false,
            open_queued: false,
            players: transiting_players,
        };
        self.warned_thresholds.clear();
        let now = unix_now();
        self.next_reset_unix = now + self.interval_secs;
        let _ = db.set_meta("wilds_next_reset_unix", &self.next_reset_unix.to_string());
        log::info!(
            "baf2 wilds: starting 3h ping-pong reset ({old_dim} -> {new_dim}, new_seed={new_seed})"
        );
        true
    }

    /// Ticks the 3-hour countdown warnings, transit scene ambiance, runtime level delete/open,
    /// and soft sky-drop return into each player's previous biome.
    ///
    /// Returns the UUIDs of players who just completed a full 3-hour Wilds reset return (for
    /// unlocking `baf2:survive_wilds_reset`).
    pub fn tick(
        &mut self,
        host: &mut dyn ServerHost,
        db: &WorldDb,
        current_tick: u64,
        transit_particle: Option<ParticleKey>,
    ) -> Vec<u128> {
        let mut completed_reset_players = Vec::new();
        match self.phase.clone() {
            WildsPhase::OpeningInitial => {
                if host.runtime_levels().is_open(self.active_dim()) {
                    // Pre-warm all 7 Wonders on initial Wilds boot so first arrival has 0 build hitch.
                    let plan = crate::wilds_plan::Plan::get(self.active_seed);
                    for site in plan.sites.iter().filter(|s| s.kind.is_wonder()) {
                        let _ = plan.built(site.id);
                    }
                    self.phase = WildsPhase::Running;
                    log::info!(
                        "baf2 wilds: runtime level '{}' is now OPEN (seed={})",
                        self.active_dim(),
                        self.active_seed
                    );
                } else if current_tick.is_multiple_of(20) {
                    self.ensure_initial_open(host);
                }
            }
            WildsPhase::Running => {
                // Only check wall clock once per second (20 ticks)
                if !current_tick.is_multiple_of(20) {
                    return completed_reset_players;
                }
                let now = unix_now();
                let remaining = self.next_reset_unix - now;

                // Broadcast progressive countdown warnings to players in The Wilds
                for &(secs, label) in &[
                    (900_i64, "15 minutes"),
                    (300, "5 minutes"),
                    (60, "1 minute"),
                    (10, "10 secondes"),
                ] {
                    if remaining <= secs && remaining > 0 && self.warned_thresholds.insert(secs) {
                        let active = self.active_dim();
                        for p in host.players().server_players() {
                            let in_wilds = EntityRef::from(p)
                                .level(&*host)
                                .and_then(|l| l.dimension().id(&*host))
                                .is_some_and(|d| d == active);
                            if in_wilds {
                                let _ = p.tell(
                                    host,
                                    Text::literal(format!(
                                        "⏳ Régénération de The Wilds dans {label} — vous serez redéposé automatiquement sur une nouvelle carte !"
                                    )),
                                );
                                if secs <= 60 {
                                    let _ = p.play_sound(
                                        host,
                                        "minecraft:block.note_block.pling",
                                        SoundSource::Players,
                                        0.7,
                                        if secs <= 10 { 1.4 } else { 1.0 },
                                    );
                                }
                            }
                        }
                    }
                }

                if remaining <= 0 {
                    self.trigger_reset(host, db, current_tick);
                }
            }
            WildsPhase::Transiting {
                old_dim,
                new_dim,
                new_seed,
                started_tick,
                mut delete_done,
                mut open_queued,
                players,
            } => {
                let elapsed = current_tick.saturating_sub(started_tick);

                // Keep transiting players gently floating at Y=100 with cosmic particles!
                if elapsed.is_multiple_of(4)
                    && let Some(transit_lvl) = host.level(DIM_WILDS_TRANSIT)
                {
                    for &(uid, _) in &players {
                        if let Some(p) = host.player(uid) {
                            let in_transit = EntityRef::from(p)
                                .level(&*host)
                                .and_then(|l| l.dimension().id(&*host))
                                .is_some_and(|d| d == DIM_WILDS_TRANSIT);
                            if !in_transit {
                                continue;
                            }
                            let ent = EntityRef::from(p);
                            let pos = ent.position(&*host).unwrap_or([0.5, 100.0, 0.5]);
                            if pos[1] < 96.0 {
                                ent.teleport_to(host, [0.5, 100.0, 0.5], None);
                            }
                            let _ = p.set_velocity(host, [0.0, 0.02, 0.0]);
                            if let Some(pk) = transit_particle {
                                let opts = ParticleOptions::simple(pk);
                                let _ = transit_lvl.send_particles(
                                    host,
                                    &opts,
                                    None,
                                    [pos[0], pos[1] + 0.8, pos[2]],
                                    [1.6, 0.9, 1.6],
                                    0.04,
                                    8,
                                );
                            }
                        }
                    }
                }

                // 1. Evacuate any stray players still in `old_dim` and delete it once empty (`P0-26`)
                if !delete_done {
                    if host.runtime_levels().is_open(old_dim) {
                        for p in host.players().server_players() {
                            let in_old = EntityRef::from(p)
                                .level(&*host)
                                .and_then(|l| l.dimension().id(&*host))
                                .is_some_and(|d| d == old_dim);
                            if in_old {
                                let _ = EntityRef::from(p).teleport_to_level(
                                    host,
                                    DIM_WILDS_TRANSIT,
                                    [0.5, 100.0, 0.5],
                                    Some([0.0, 0.0]),
                                );
                            }
                        }
                        match host.runtime_levels().delete(old_dim) {
                            Ok(()) => {
                                delete_done = true;
                                log::info!("baf2 wilds: queued delete of previous Wilds '{old_dim}'");
                            }
                            Err(err) => {
                                // Retry next tick if a player transfer is still settling
                                if elapsed % 10 == 0 {
                                    log::warn!("baf2 wilds: waiting to delete '{old_dim}': {err:?}");
                                }
                            }
                        }
                    } else {
                        delete_done = true;
                    }
                }

                // 2. Persist new slot/seed BEFORE opening the new ping-pong Wilds instance
                // (protects against crash split-brain during the 3.5s transition!) and pre-warm 7 Wonders.
                if !open_queued {
                    if host.runtime_levels().is_open(new_dim) {
                        open_queued = true;
                    } else {
                        let _ = db.set_meta(
                            "wilds_active_slot",
                            if new_dim == DIM_WILDS_B { "b" } else { "a" },
                        );
                        let _ = db.set_meta("wilds_active_seed", &new_seed.to_string());
                        let plan = crate::wilds_plan::Plan::get(new_seed);
                        for site in plan.sites.iter().filter(|s| s.kind.is_wonder()) {
                            let _ = plan.built(site.id);
                        }
                        let req = RuntimeLevel::new(
                            DIM_WILDS_TEMPLATE,
                            RuntimeGenerator::Mod(GEN_WILDS_ID.to_owned()),
                            new_seed,
                        );
                        match host.runtime_levels().open(new_dim, req) {
                            Ok(_) => {
                                open_queued = true;
                                log::info!(
                                    "baf2 wilds: queued opening new Wilds '{new_dim}' (seed={new_seed})"
                                );
                            }
                            Err(err) => {
                                if elapsed % 10 == 0 {
                                    log::warn!("baf2 wilds: waiting to open '{new_dim}': {err:?}");
                                }
                            }
                        }
                    }
                }

                let new_ready = host.runtime_levels().is_open(new_dim);
                // Pre-warm the full 5×5 landing grid in `new_dim` for every transiting player
                // during the 3.5s cosmic scene so the post-reset return drop has 0 rollback!
                if new_ready
                    && let (Some(new_lvl), Some(&ctrl)) =
                        (host.level(new_dim), crate::TICKET_CONTROLLER.get())
                {
                    for &(uid, _) in &players {
                        let already = self
                            .skyfall_preloads
                            .get(&uid)
                            .is_some_and(|pre| pre.seed == new_seed);
                        if already {
                            continue;
                        }
                        self.rng_state =
                            splitmix64(self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15));
                        let (landing, surf_y, biome_index) =
                            wilds_landing(self.rng_state, new_seed, &mut Vec::new());
                        let cx = (landing[0].floor() as i32) >> 4;
                        let cz = (landing[2].floor() as i32) >> 4;
                        let mut tickets = Vec::with_capacity(25);
                        for dx in -2..=2 {
                            for dz in -2..=2 {
                                if let Some(t) =
                                    new_lvl.request_chunk(host, [cx + dx, cz + dz], ctrl, true)
                                {
                                    tickets.push(t);
                                }
                            }
                        }
                        if let Some(old) = self.skyfall_preloads.insert(
                            uid,
                            SkyfallPreload {
                                seed: new_seed,
                                biome_index,
                                landing,
                                surface_y: surf_y as f32,
                                tickets,
                                started_tick: current_tick,
                                release_after_tick: None,
                            },
                        ) {
                            for t in old.tickets {
                                let _ = t.release(host);
                            }
                        }
                    }
                }
                let transit_chunks_ready = players.iter().all(|(uid, _)| {
                    self.skyfall_preloads.get(uid).is_none_or(|pre| {
                        pre.seed == new_seed
                            && pre
                                .tickets
                                .iter()
                                .all(|t| t.state(&*host) == Some(ChunkTicketState::Ready))
                    })
                });
                let delete_settled = delete_done || elapsed >= TRANSIT_SCENE_TICKS + 200;
                let chunks_settled = transit_chunks_ready || elapsed >= TRANSIT_SCENE_TICKS + 60;
                if elapsed >= TRANSIT_SCENE_TICKS && new_ready && delete_settled && chunks_settled {
                    if !delete_done {
                        log::error!(
                            "baf2 wilds: proceeding after timeout without delete confirmation for '{old_dim}'"
                        );
                    }
                    // Swap authoritative active slot & persist to SQLite
                    self.active_is_b = new_dim == DIM_WILDS_B;
                    self.active_seed = new_seed;
                    let _ = db.set_meta(
                        "wilds_active_slot",
                        if self.active_is_b { "b" } else { "a" },
                    );
                    let _ = db.set_meta("wilds_active_seed", &new_seed.to_string());
                    self.phase = WildsPhase::Running;

                    // Sky-drop ONLY players still inside `DIM_WILDS_TRANSIT` into their preloaded
                    // 5×5 landing in the new map (ZERO rollback!).
                    for (uid, _prev_biome) in &players {
                        if let Some(p) = host.player(*uid) {
                            let still_in_transit = EntityRef::from(p)
                                .level(&*host)
                                .and_then(|l| l.dimension().id(&*host))
                                .is_some_and(|d| d == DIM_WILDS_TRANSIT);
                            if !still_in_transit {
                                self.release_player_skyfall_preload(host, *uid);
                                continue;
                            }
                            let pre_target = self
                                .skyfall_preloads
                                .get_mut(uid)
                                .filter(|pre| pre.seed == new_seed)
                                .map(|pre| {
                                    pre.release_after_tick = Some(current_tick.saturating_add(120));
                                    pre.landing
                                });
                            if self
                                .sky_drop_player_unchecked(
                                    host,
                                    p,
                                    *uid,
                                    pre_target,
                                    current_tick,
                                    WILDS_DROP_PAD_ENTRY_HEIGHT,
                                )
                                .is_some()
                            {
                                self.pending_entry_velocity.insert(*uid, -0.35);
                            }
                            completed_reset_players.push(*uid);
                        }
                    }
                    log::info!(
                        "baf2 wilds: 3h reset complete -> active='{}' (seed={}, returned {} players)",
                        self.active_dim(),
                        self.active_seed,
                        completed_reset_players.len()
                    );
                } else {
                    self.phase = WildsPhase::Transiting {
                        old_dim,
                        new_dim,
                        new_seed,
                        started_tick,
                        delete_done,
                        open_queued,
                        players,
                    };
                }
            }
        }
        completed_reset_players
    }
}

/// Checks if a player currently inside The Wilds is pushing past `±766` and nudges them gently back
/// at or above true terrain surface height so mountains never suffocate the player (`P0-26`).
pub fn enforce_wilds_soft_border(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    dim_id: &str,
    wilds_seed: i64,
) -> bool {
    if !is_wilds_dimension(dim_id) {
        return false;
    }
    let Some(pos) = EntityRef::from(player).position(&*host) else {
        return false;
    };
    let max_pos = (horizon_baf2_proto::WILDS_HALF_SIZE - 2) as f64;
    if pos[0].abs() <= max_pos && pos[2].abs() <= max_pos {
        return false;
    }
    let clamped_x = pos[0].clamp(-max_pos, max_pos);
    let clamped_z = pos[2].clamp(-max_pos, max_pos);
    let surface_y = crate::wilds_world::wilds_surface_height(
        clamped_x.floor() as i32,
        clamped_z.floor() as i32,
        wilds_seed,
    ) as f64
        + 1.5;
    EntityRef::from(player).teleport_to(host, [clamped_x, pos[1].max(surface_y), clamped_z], None);
    let _ = player.tell(
        host,
        Text::literal("⛔ Frontière des Terres Sauvages (±768 blocs)"),
    );
    true
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Where the world database says which seed layout generated the Wild on disk.
const SEED_LAYOUT_META_KEY: &str = "wilds_seed_layout";
/// The layout of this code: season in the high bits, cycle in the low ones, and a map drawn
/// from all of them. A Wild saved by an older generator turns over soon after the server starts.
const SEED_LAYOUT: &str = "cycle-map-2";
/// How soon a Wild of an older layout turns over after the server starts, in seconds.
const OLD_LAYOUT_RESET_SECS: i64 = 120;

/// How many cycles a season of the Wild lasts by default: 56 cycles of 3 hours are 7 days.
pub const DEFAULT_SEASON_CYCLES: u32 = 56;

/// The season length set with `BAF2_WILDS_SEASON_CYCLES`, or the default.
fn season_cycles_from_env() -> u32 {
    std::env::var("BAF2_WILDS_SEASON_CYCLES")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|&n| n >= 1)
        .unwrap_or(DEFAULT_SEASON_CYCLES)
}

/// The seed of the cycle after `active`: the same season, so the same terrain, while the season
/// has cycles left, and the first cycle of a new season drawn from `entropy` after that.
pub fn next_cycle_or_season_seed(active: i64, season_cycles: u32, entropy: u64) -> i64 {
    let next = horizon_baf2_proto::wilds_next_cycle_seed(active);
    let spent = horizon_baf2_proto::wilds_cycle_number(next);
    if spent != 0 && spent < season_cycles.max(1) {
        return next;
    }
    let mut season = horizon_baf2_proto::wilds_season_seed(next_random_seed(entropy));
    // A season of the same terrain bits would not look new: draw again from the same entropy.
    if season == horizon_baf2_proto::wilds_season_bits(active) || season == 0 {
        season = horizon_baf2_proto::wilds_season_seed(next_random_seed(entropy ^ 0x5EA5_0000_0000_0001));
    }
    season.max(1 << horizon_baf2_proto::WILDS_CYCLE_BITS)
}

fn next_random_seed(entropy: u64) -> i64 {
    let s = splitmix64(entropy ^ 0xB4F2_1536_7680_0001);
    (s as i64).abs().max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cycle_keeps_the_terrain_and_a_spent_season_draws_a_new_one() {
        use horizon_baf2_proto::{wilds_cycle_number, wilds_season_seed, wilds_season_bits};
        let first = wilds_season_seed(next_random_seed(1));
        assert_eq!(wilds_cycle_number(first), 0);
        let mut seed = first;
        for cycle in 1..5u32 {
            seed = next_cycle_or_season_seed(seed, 5, 99);
            assert_eq!(wilds_season_bits(seed), wilds_season_bits(first), "cycle {cycle} changed the terrain");
            assert_eq!(wilds_cycle_number(seed), cycle);
        }
        // The fifth cycle of a season of five was the last: a new terrain, counted from zero.
        let next_season = next_cycle_or_season_seed(seed, 5, 99);
        assert_ne!(wilds_season_bits(next_season), wilds_season_bits(first));
        assert_eq!(wilds_cycle_number(next_season), 0);
        assert!(next_season > 0);
        // A seed saved before seasons existed has any cycle number: it starts a season.
        let old = 8_277_967_540_676_304_621_i64;
        let after_old = next_cycle_or_season_seed(old, DEFAULT_SEASON_CYCLES, 7);
        assert_eq!(wilds_cycle_number(after_old), 0);
        assert_ne!(wilds_season_bits(after_old), wilds_season_bits(old));
        // A season of one cycle changes the terrain every time, as before.
        assert_ne!(wilds_season_bits(next_cycle_or_season_seed(first, 1, 3)), wilds_season_bits(first));
    }
    use crate::world_db::unix_now;

    #[test]
    fn biome_debounce_prevents_border_walking_banner_spam() {
        let dir = std::env::temp_dir().join(format!("baf2-wilds-lc-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("world.sqlite")).unwrap();
        let mut lc = WildsLifecycle::load_or_init(&db, 10_800);
        let uid = 42u128;

        // The Struck Tree stands in biome 0 and the Broken Bridge in biome 2, whatever the map.
        let plan = crate::wilds_plan::Plan::get(lc.active_seed);
        let (grove, peaks) = (plan.layout.wonders[0], plan.layout.wonders[2]);
        let (gx, gz, bx, bz) = (grove.x, grove.z, peaks.x, peaks.z);
        assert_eq!((wilds_biome_at(gx, gz, lc.active_seed), wilds_biome_at(bx, bz, lc.active_seed)), (0, 2));
        lc.force_set_player_biome(uid, 0);

        // First 7 ticks in new biome must NOT fire transition (border hysteresis!)
        for _ in 0..(BIOME_DEBOUNCE_TICKS - 1) {
            assert_eq!(lc.tick_player_biome(uid, [bx, 70, bz]), None);
        }
        // Step back into biome 0 resets debounce cleanly
        assert_eq!(lc.tick_player_biome(uid, [gx, 70, gz]), None);

        // Full 8 consecutive ticks in biome 2 fires exactly ONCE!
        for _ in 0..(BIOME_DEBOUNCE_TICKS - 1) {
            assert_eq!(lc.tick_player_biome(uid, [bx, 70, bz]), None);
        }
        assert_eq!(lc.tick_player_biome(uid, [bx, 70, bz]), Some(2));
        // Staying in biome 2 emits None (no spam!)
        assert_eq!(lc.tick_player_biome(uid, [bx, 70, bz]), None);

        // Leaving Wilds and re-entering must issue a strictly newer transition_seq so banner re-triggers!
        let seq_before = lc.player_biomes[&uid].transition_seq;
        lc.player_biomes.remove(&uid);
        lc.sky_drop_immunity_until.remove(&uid);
        lc.force_set_player_biome(uid, 0);
        let seq_after = lc.player_biomes[&uid].transition_seq;
        assert!(seq_after > seq_before, "re-entering Wilds must allocate fresh transition_seq");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_player_lands_at_random_in_a_quiet_biome_away_from_every_place() {
        let dir = std::env::temp_dir().join(format!("baf2-wilds-safe-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("world.sqlite")).unwrap();
        let mut lc = WildsLifecycle::load_or_init(&db, 10_800);
        let plan = crate::wilds_plan::Plan::get(lc.active_seed);

        let mut seen = HashSet::new();
        for _ in 0..60 {
            let (at, ground, biome) = lc.pick_landing(7);
            let (x, z) = (at[0].floor() as i32, at[2].floor() as i32);
            assert!(!wilds_biome_is_pvp(biome), "a player must land where PvP is off");
            assert_eq!(at[1], f64::from(ground + 1));
            assert!(plan.site_at(x, z).is_none(), "a player landed inside a place");
            seen.insert((x, z));
        }
        assert!(seen.len() >= plan.landings.len().min(60), "only {} different landings in 60 entries", seen.len());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
