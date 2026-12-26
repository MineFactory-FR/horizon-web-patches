//! Dynamic Skyblock Island expansion, Core Monument evolution, and Protected Community Hub
//! builder (`ADR-0010`).
//!
//! Zero permanent `/forceload`:
//! - Fresh player islands are provisioned via `island_store::build_fresh_starter_snapshot` +
//!   `IslandLoadJob` (`ChunkRequestTicket` + bulk `host.edit_blocks`).
//! - Tier 2..15 physical island expansions (`IslandExpansionJob`) operate relative to any dynamic
//!   `184×184` `SlotCoord` anchor using transient `ChunkRequestTicket`s and NEVER exceed `r = 80`
//!   (`161×161`), strictly preserving the exact 23-block void gap between adjacent max-tier islands.
//! - Community Hub Plaza is built once inside the dedicated `baf2_engine:hub` dimension.

use crate::island_store::SlotCoord;
use horizon_baf2_proto::{ISLAND_BUILD_MIN_Y, MAX_CORE_TIER, island_radius_for_tier};
use mod_api::{
    BlockUpdateFlags, ChunkRequestTicket, ChunkTicketState, LevelRef, ServerHost, TicketController,
};

pub const FRESH_ISLAND_INDEX: u8 = 0;
pub const ALL_SANDBOX_ISLAND_INDEX: u8 = 1;

/// Anchor (`min_pos`) of the live 10x11x10 showcase Nuclear Reactor on Island #1 (`ALL Sandbox`).
pub fn all_sandbox_reactor_anchor() -> [i32; 3] {
    let [ox, oy, oz] = island_origin(ALL_SANDBOX_ISLAND_INDEX);
    [ox - 19, oy + 1, oz + 7]
}

/// Anchor (`min_pos`) of the 4x4x4 Reactor Plan Mode demo (with 1 red misplaced block!) on Island #1.
pub fn all_sandbox_reactor_plan_anchor() -> [i32; 3] {
    let [ox, oy, oz] = island_origin(ALL_SANDBOX_ISLAND_INDEX);
    [ox + 13, oy + 1, oz + 12]
}

/// Anchor (`min_pos`) of the 2x2x2 Battery Plan Mode demo on Island #1.
pub fn all_sandbox_battery_plan_anchor() -> [i32; 3] {
    let [ox, oy, oz] = island_origin(ALL_SANDBOX_ISLAND_INDEX);
    [ox - 15, oy + 1, oz - 5]
}

pub fn island_origin(index: u8) -> [i32; 3] {
    [(index as i32) * 512, 64, 0]
}

fn place(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state_str: &str) -> bool {
    let Some(state) = host.block_state_id(state_str) else {
        log::warn!("baf2 world_gen: unknown block state '{state_str}'");
        return false;
    };
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE;
    match level.set_block(host, pos, state, flags) {
        Ok(_) => true,
        Err(err) => {
            log::warn!("baf2 world_gen: set_block({pos:?}, {state_str}) failed: {err:?}");
            false
        }
    }
}

fn is_air_at(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    level.block(host, pos).is_none_or(|k| {
        matches!(
            k.id(host).as_str(),
            "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
        )
    })
}

fn place_if_air(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state_str: &str) -> bool {
    if !is_air_at(&*host, level, pos) {
        return false;
    }
    place(host, level, pos, state_str)
}

fn is_core_monument_material(block_id: &str) -> bool {
    matches!(
        block_id,
        "minecraft:air"
            | "minecraft:cave_air"
            | "minecraft:void_air"
            | "minecraft:smooth_stone"
            | "minecraft:polished_andesite"
            | "minecraft:quartz_block"
            | "minecraft:copper_block"
            | "minecraft:iron_block"
            | "minecraft:gold_block"
            | "minecraft:sea_lantern"
            | "minecraft:lantern"
            | "minecraft:diorite_wall"
            | "minecraft:polished_deepslate"
            | "minecraft:amethyst_block"
            | "minecraft:beacon"
            | "minecraft:cyan_stained_glass"
            | "minecraft:lime_stained_glass"
            | "minecraft:white_stained_glass"
            | "baf2:uranium_glass"
            | "baf2:glow_lamp"
            | "baf2:homestead_core"
    )
}

fn place_monument_block(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    state_str: &str,
) {
    let safe = level
        .block(&*host, pos)
        .is_none_or(|k| is_core_monument_material(&k.id(&*host)));
    if safe {
        place(host, level, pos, state_str);
    }
}

/// Evolves the physical size, posture, glowing crown, and native blockstate texture
/// (`baf2:homestead_core[tier=t1..t15]`) of an island's Homestead Core at `origin` without ever
/// overwriting player-built machines or blocking the 4 clickable cardinal sides of the Core!
pub fn evolve_homestead_core_at(
    host: &mut dyn ServerHost,
    level: LevelRef,
    origin: [i32; 3],
    tier: u32,
) {
    let t = tier.clamp(1, MAX_CORE_TIER);
    let [ox, oy, oz] = origin;
    let core_state = format!("baf2:homestead_core[tier=t{t}]");
    place(host, level, [ox, oy + 1, oz], &core_state);

    // Map 15 tiers cleanly into 6 escalating architectural monument classes
    let arch_stage = match t {
        1 => 1,
        2 => 2,
        3 => 3,
        4..=5 => 4,
        6..=10 => 5,
        _ => 6,
    };

    // 1. Evolving 3x3 inlaid floor plinth at `y = oy`
    let (plinth_edge, plinth_corner) = match arch_stage {
        1 => ("minecraft:smooth_stone", "minecraft:polished_andesite"),
        2 => ("minecraft:polished_andesite", "minecraft:copper_block"),
        3 => ("minecraft:quartz_block", "minecraft:iron_block"),
        4 => ("minecraft:polished_deepslate", "baf2:voltite_block"),
        5 => ("minecraft:polished_deepslate", "minecraft:gold_block"),
        _ => ("minecraft:quartz_block", "baf2:glow_lamp"),
    };
    for dx in -1i32..=1 {
        for dz in -1i32..=1 {
            if dx == 0 && dz == 0 {
                let under = if arch_stage >= 5 {
                    "minecraft:sea_lantern"
                } else if arch_stage >= 3 {
                    "minecraft:quartz_block"
                } else {
                    "minecraft:polished_andesite"
                };
                place_monument_block(host, level, [ox, oy, oz], under);
            } else if dx.abs() == 1 && dz.abs() == 1 {
                place_monument_block(host, level, [ox + dx, oy, oz + dz], plinth_corner);
            } else {
                place_monument_block(host, level, [ox + dx, oy, oz + dz], plinth_edge);
            }
        }
    }

    // 2. Evolving 3D posture & overhead spire (all 4 cardinal faces at y = oy+1 stay 100% open & clickable!)
    for dy in 2..=6 {
        for dx in -1i32..=1 {
            for dz in -1i32..=1 {
                place_monument_block(host, level, [ox + dx, oy + dy, oz + dz], "minecraft:air");
            }
        }
    }

    match arch_stage {
        1 => {
            for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                place_monument_block(host, level, [ox + dx, oy + 1, oz + dz], "minecraft:air");
            }
        }
        2 => {
            for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                place_monument_block(host, level, [ox + dx, oy + 1, oz + dz], "minecraft:diorite_wall");
            }
            place_monument_block(host, level, [ox, oy + 2, oz], "minecraft:lantern");
        }
        3 => {
            for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                place_monument_block(host, level, [ox + dx, oy + 1, oz + dz], "minecraft:diorite_wall");
                place_monument_block(host, level, [ox + dx, oy + 2, oz + dz], "minecraft:lantern");
            }
            place_monument_block(host, level, [ox, oy + 2, oz], "minecraft:quartz_block");
            place_monument_block(host, level, [ox, oy + 3, oz], "minecraft:sea_lantern");
        }
        4 => {
            for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                place_monument_block(host, level, [ox + dx, oy + 1, oz + dz], "minecraft:diorite_wall");
                place_monument_block(host, level, [ox + dx, oy + 2, oz + dz], "minecraft:diorite_wall");
                place_monument_block(host, level, [ox + dx, oy + 3, oz + dz], "baf2:voltite_block");
            }
            place_monument_block(host, level, [ox, oy + 2, oz], "minecraft:cyan_stained_glass");
            place_monument_block(host, level, [ox, oy + 3, oz], "minecraft:sea_lantern");
            place_monument_block(host, level, [ox, oy + 4, oz], "baf2:voltite_block");
        }
        5 => {
            // Starwright S1-S5 Golden Spire
            for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                place_monument_block(host, level, [ox + dx, oy + 1, oz + dz], "minecraft:diorite_wall");
                place_monument_block(host, level, [ox + dx, oy + 2, oz + dz], "minecraft:gold_block");
                place_monument_block(host, level, [ox + dx, oy + 3, oz + dz], "minecraft:sea_lantern");
                place_monument_block(host, level, [ox + dx, oy + 4, oz + dz], "minecraft:polished_deepslate");
            }
            place_monument_block(host, level, [ox, oy + 2, oz], "minecraft:white_stained_glass");
            place_monument_block(host, level, [ox, oy + 3, oz], "minecraft:gold_block");
            place_monument_block(host, level, [ox, oy + 4, oz], "minecraft:sea_lantern");
            place_monument_block(host, level, [ox, oy + 5, oz], "minecraft:beacon");
        }
        _ => {
            // Atomic A1-A5 Grand Nova Monument
            let glass = if t >= 15 {
                "minecraft:white_stained_glass"
            } else {
                "baf2:uranium_glass"
            };
            for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                place_monument_block(host, level, [ox + dx, oy + 1, oz + dz], "minecraft:quartz_block");
                place_monument_block(host, level, [ox + dx, oy + 2, oz + dz], glass);
                place_monument_block(host, level, [ox + dx, oy + 3, oz + dz], "minecraft:gold_block");
                place_monument_block(host, level, [ox + dx, oy + 4, oz + dz], "baf2:glow_lamp");
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                place_monument_block(host, level, [ox + dx, oy + 4, oz + dz], "minecraft:gold_block");
            }
            place_monument_block(host, level, [ox, oy + 2, oz], glass);
            place_monument_block(host, level, [ox, oy + 3, oz], "baf2:glow_lamp");
            place_monument_block(host, level, [ox, oy + 4, oz], "minecraft:gold_block");
            place_monument_block(host, level, [ox, oy + 5, oz], "minecraft:beacon");
            place_monument_block(host, level, [ox, oy + 6, oz], "minecraft:sea_lantern");
        }
    }
}

/// Octagonal chamfer threshold for a given island radius `r`.
/// Along both cardinal axes (`x=0` or `z=0`), `|x| + |z| == r <= chamfer(r)` so the island
/// always spans the FULL `2 * r + 1` block diameter (`23` at Tier 1 up to `161` at Nova 5 >= 153!).
fn chamfer_for_radius(r: i32) -> i32 {
    if r <= 24 {
        r * 2 - 4
    } else {
        r * 2 - (r / 4).max(6)
    }
}

/// Asynchronous chunk-row island expansion job ticked inside `level_tick_post` of the islands (2 chunk rows/tick,
/// using transient `ChunkRequestTicket`s — ZERO permanent `/forceload` bloat!).
#[derive(Clone, Debug)]
pub struct IslandExpansionJob {
    pub island_id: String,
    pub slot: SlotCoord,
    pub from_r: i32,
    pub to_r: i32,
    pub from_tier: u32,
    pub target_tier: u32,
    pub next_cz: i32,
    pub max_cz: i32,
    pub active_tickets: Vec<ChunkRequestTicket>,
    pub deposits_requested: bool,
    pub deposit_tickets: Vec<ChunkRequestTicket>,
}

/// Creates a non-blocking chunk-row expansion job growing `island_id` on `slot` from `from_r` to `to_r`
/// (clamped strictly to `r <= 80` -> `161×161` diameter, preserving the exact 23-block void gap!).
pub fn create_expansion_job(
    island_id: String,
    slot: SlotCoord,
    from_r: i32,
    to_r: i32,
    from_tier: u32,
    target_tier: u32,
) -> IslandExpansionJob {
    let clamped_to = to_r.min(island_radius_for_tier(MAX_CORE_TIER));
    let [_, _, oz] = slot.anchor();
    let min_cz = (oz - clamped_to).div_euclid(16);
    let max_cz = (oz + clamped_to).div_euclid(16);
    IslandExpansionJob {
        island_id,
        slot,
        from_r,
        to_r: clamped_to,
        from_tier: from_tier.clamp(1, MAX_CORE_TIER),
        target_tier: target_tier.clamp(1, MAX_CORE_TIER),
        next_cz: min_cz,
        max_cz,
        active_tickets: Vec::new(),
        deposits_requested: false,
        deposit_tickets: Vec::new(),
    }
}

/// Steps an `IslandExpansionJob` by 1 chunk row (`16` blocks in Z) using transient `ChunkRequestTicket`s.
/// Returns `true` when complete (releasing every ticket).
pub fn step_expansion_job(
    host: &mut dyn ServerHost,
    level: LevelRef,
    controller: TicketController,
    job: &mut IslandExpansionJob,
) -> bool {
    let [ox, oy, oz] = job.slot.anchor();
    let to_r = job.to_r;
    let from_r = job.from_r;
    let chamfer = chamfer_for_radius(to_r);
    let prev_chamfer = chamfer_for_radius(from_r.max(11));

    let cz = job.next_cz;
    let x0 = ox - to_r;
    let x1 = ox + to_r;
    let min_cx = x0.div_euclid(16);
    let max_cx = x1.div_euclid(16);

    if cz <= job.max_cz {
        if job.active_tickets.is_empty() {
            for cx in min_cx..=max_cx {
                if let Some(t) = level.request_chunk(host, [cx, cz], controller, true) {
                    job.active_tickets.push(t);
                }
            }
        }

        let all_ready = job.active_tickets.iter().all(|t| {
            matches!(
                t.state(&*host),
                Some(ChunkTicketState::Ready | ChunkTicketState::Absent)
            )
        });
        if !all_ready {
            return false;
        }

        let z0 = (cz * 16).max(oz - to_r);
        let z1 = (cz * 16 + 15).min(oz + to_r);

        for z in z0..=z1 {
            let dz = z - oz;
            for x in x0..=x1 {
                let dx = x - ox;
                let max_d = dx.abs().max(dz.abs());
                let manhattan = dx.abs() + dz.abs();
                if manhattan > chamfer {
                    continue;
                }
                // Skip strictly interior columns already built in earlier tiers (never touch player builds!)
                if max_d < from_r && manhattan <= prev_chamfer {
                    continue;
                }

                let on_edge = max_d == to_r || manhattan >= chamfer - 1;
                let on_boulevard = dx.abs() <= 2 || dz.abs() <= 2;
                let top_block = if on_edge {
                    "minecraft:mossy_cobblestone"
                } else if on_boulevard {
                    if dx.abs() == 2 || dz.abs() == 2 {
                        "minecraft:polished_andesite"
                    } else if (dx + dz).rem_euclid(8) == 0 {
                        "minecraft:quartz_block"
                    } else {
                        "minecraft:smooth_stone"
                    }
                } else if (dx * 7 + dz * 13).rem_euclid(19) == 0 {
                    "minecraft:moss_block"
                } else {
                    "minecraft:grass_block"
                };

                let cur_is_old_border = max_d == from_r
                    && level
                        .block(&*host, [x, oy, z])
                        .is_some_and(|k| k.id(&*host) == "minecraft:mossy_cobblestone");
                if cur_is_old_border {
                    place(host, level, [x, oy, z], top_block);
                } else {
                    place_if_air(host, level, [x, oy, z], top_block);
                }

                let depth = if max_d <= to_r - 2 { 2 } else { 1 };
                for d in 1..=depth {
                    let b = if d == 1 {
                        "minecraft:dirt"
                    } else {
                        "minecraft:stone"
                    };
                    place_if_air(host, level, [x, oy - d, z], b);
                }

                // Clear previous tier's cardinal gate lantern pillar when expanding past `from_r`
                if from_r > 11
                    && ((dx.abs() == from_r - 1 && dz == 0) || (dz.abs() == from_r - 1 && dx == 0))
                    && level
                        .block(&*host, [x, oy + 1, z])
                        .is_some_and(|k| k.id(&*host) == "minecraft:diorite_wall")
                    && level
                        .block(&*host, [x, oy + 2, z])
                        .is_some_and(|k| k.id(&*host) == "minecraft:lantern")
                {
                    place(host, level, [x, oy + 1, z], "minecraft:air");
                    place(host, level, [x, oy + 2, z], "minecraft:air");
                }

                // Cardinal Gate Lantern Beacons at the exact outer perimeter (`±(to_r - 1)`)
                if ((dx.abs() == to_r - 1 && dz == 0) || (dz.abs() == to_r - 1 && dx == 0))
                    && is_air_at(&*host, level, [x, oy + 1, z])
                {
                    place(host, level, [x, oy + 1, z], "minecraft:diorite_wall");
                    place(host, level, [x, oy + 2, z], "minecraft:lantern");
                }

                // Scenic sparse Oak Trees in outer expansion quadrants (ONLY when full 3×3×6 canopy is clear of player builds!)
                if dx.abs() >= 26
                    && dz.abs() >= 26
                    && dx.abs() % 28 == 10
                    && dz.abs() % 28 == 10
                    && max_d <= to_r - 6
                    && manhattan <= chamfer - 8
                    && is_air_at(&*host, level, [x, oy + 1, z])
                    && is_air_at(&*host, level, [x, oy + 2, z])
                    && is_air_at(&*host, level, [x, oy + 3, z])
                    && is_air_at(&*host, level, [x, oy + 4, z])
                {
                    place_oak_tree(host, level, x, oy + 1, z);
                }
            }
        }

        // Release row tickets!
        for t in job.active_tickets.drain(..) {
            let _ = t.release(host);
        }

        job.next_cz = cz + 1;
        if job.next_cz <= job.max_cz {
            return false;
        }
    }

    // Spawn new tier deposits cleanly: request all deposit chunk tickets and WAIT for
    // `ChunkTicketState::Ready` before placing blocks so deposits are NEVER lost on unloaded rows (`P1`)!
    let start_t = (job.from_tier + 1).max(2);
    if !job.deposits_requested {
        let mut wanted_chunks: Vec<[i32; 2]> = Vec::new();
        for t in start_t..=job.target_tier {
            let spec = crate::recipes::core_tier_spec(t);
            for &(_, [dx, dz]) in spec.new_deposits {
                let cp = [
                    (ox + dx.clamp(-(to_r - 3), to_r - 3)).div_euclid(16),
                    (oz + dz.clamp(-(to_r - 3), to_r - 3)).div_euclid(16),
                ];
                if !wanted_chunks.contains(&cp) {
                    wanted_chunks.push(cp);
                }
            }
        }
        // Also ensure anchor chunk is ready for `evolve_homestead_core_at`!
        let anchor_cp = [ox.div_euclid(16), oz.div_euclid(16)];
        if !wanted_chunks.contains(&anchor_cp) {
            wanted_chunks.push(anchor_cp);
        }
        for cp in wanted_chunks {
            if let Some(tk) = level.request_chunk(host, cp, controller, true) {
                job.deposit_tickets.push(tk);
            }
        }
        job.deposits_requested = true;
    }
    let deposits_ready = job.deposit_tickets.iter().all(|t| {
        matches!(
            t.state(&*host),
            Some(ChunkTicketState::Ready | ChunkTicketState::Absent)
        )
    });
    if !deposits_ready {
        return false;
    }
    for t in start_t..=job.target_tier {
        let spec = crate::recipes::core_tier_spec(t);
        for &(dep_id, [dx, dz]) in spec.new_deposits {
            let cx = dx.clamp(-(to_r - 3), to_r - 3);
            let cz_blk = dz.clamp(-(to_r - 3), to_r - 3);
            let wx = ox + cx;
            let wz = oz + cz_blk;
            let safe_target = level.block(&*host, [wx, oy, wz]).is_none_or(|k| {
                matches!(
                    k.id(&*host).as_str(),
                    "minecraft:air"
                        | "minecraft:grass_block"
                        | "minecraft:dirt"
                        | "minecraft:stone"
                        | "minecraft:smooth_stone"
                        | "minecraft:polished_andesite"
                        | "minecraft:cobblestone"
                )
            });
            if safe_target {
                place(host, level, [wx, oy, wz], dep_id);
            } else {
                // Player already built on the nominal deposit tile -> place on nearest safe ground tile!
                'fallback: for rad in 1..=6i32 {
                    for fx in -rad..=rad {
                        for fz in -rad..=rad {
                            if fx.abs() != rad && fz.abs() != rad {
                                continue;
                            }
                            let cand = [wx + fx, oy, wz + fz];
                            if job.slot.contains_xz(cand)
                                && level.block(&*host, cand).is_some_and(|k| {
                                    matches!(
                                        k.id(&*host).as_str(),
                                        "minecraft:grass_block"
                                            | "minecraft:dirt"
                                            | "minecraft:stone"
                                            | "minecraft:smooth_stone"
                                    )
                                })
                            {
                                place(host, level, cand, dep_id);
                                break 'fallback;
                            }
                        }
                    }
                }
            }
        }
    }
    for t in job.deposit_tickets.drain(..) {
        let _ = t.release(host);
    }

    evolve_homestead_core_at(host, level, [ox, oy, oz], job.target_tier);
    let diam = horizon_baf2_proto::island_diameter_for_tier(job.target_tier);
    log::info!(
        "baf2_engine: Island {} on slot ({},{}) physically expanded to Tier {} ({diam}x{diam}, radius={to_r})!",
        job.island_id,
        job.slot.x,
        job.slot.z,
        job.target_tier
    );
    true
}

/// A grown Oak whose lowest log is at `base_y`, as the tree rules grow one: natural leaves that
/// fall when the trunk is cut, on a stump that replants itself.
fn place_oak_tree(host: &mut dyn ServerHost, level: LevelRef, x: i32, base_y: i32, z: i32) {
    for (off, part) in crate::trees::tree_template(5) {
        place(
            host,
            level,
            [x + off[0], base_y + off[1], z + off[2]],
            crate::trees::oak_state(part),
        );
    }
}

/// Provisions a Skyblock Island at `(index * 512, 64, 0)`.
/// - `index == 0`: **Île Neuve (0% — A à Z)** (clean starter island, zero pre-built machines)
/// - `index == 1`: **Île ALL (100% — Sandbox)** (ALL 64 native blocks, live 60 FPS lines, Nuclear Reactor)
/// - `index >= 2`: Personal expansion island
#[allow(dead_code)]
pub fn provision_island(host: &mut dyn ServerHost, level: LevelRef, index: u8) -> bool {
    if index == ALL_SANDBOX_ISLAND_INDEX {
        return provision_all_sandbox_island(host, level);
    }
    let origin = island_origin(index);
    let ok = provision_island_at_origin(host, level, origin);
    if index == FRESH_ISLAND_INDEX {
        host.commands().run_command("setworldspawn 0 65 4");
        host.commands().run_command("gamerule keep_inventory true");
        host.commands().run_command("gamerule advance_weather false");
        host.commands().run_command("weather clear 1000000");
        host.commands().run_command("gamerule spawn_mobs false");
        host.commands().run_command("time set 6000");
    }
    ok
}

/// Configures global world rules cleanly (no Hub or Wilds on `minecraft:overworld`!).
pub fn configure_global_gamerules(host: &mut dyn ServerHost) {
    // A death drops nothing, in any world (`ADR-0015`, D-04): the `living_drops` hook takes what
    // the player carried and gives it back when they respawn. Never announce vanilla advancements!
    host.commands().run_command("gamerule keep_inventory false");
    host.commands().run_command("gamerule announce_advancements false");
    // P0-15: enforce MC 26.3 canonical gamerule names & lock down Nether portals, TNT,
    // fire spread, vine spread, and mob griefing.
    host.commands().run_command("gamerule natural_health_regeneration true");
    host.commands().run_command("gamerule advance_weather false");
    host.commands().run_command("weather clear 1000000");
    host.commands().run_command("gamerule spawn_mobs false");
    host.commands().run_command("gamerule allow_entering_nether_using_portals false");
    host.commands().run_command("gamerule tnt_explodes false");
    host.commands().run_command("gamerule fire_spread_radius_around_player 0");
    host.commands().run_command("gamerule mob_griefing false");
    host.commands().run_command("gamerule spread_vines false");
    // Place overworld fallback spawn far from Slot (0,0) so newly connecting players never stream Slot (0,0) (`P1-07`)!
    host.commands().run_command("setworldspawn -10000 128 -10000");
    host.commands().run_command("time set 6000");
}

/// Provisions a clean 0% Skyblock Island synchronously at `origin` (fallback only; normal runtime
/// uses `IslandLoadJob` + `edit_blocks` with zero `/forceload`).
#[allow(dead_code)]
pub fn provision_island_at_origin(host: &mut dyn ServerHost, level: LevelRef, origin: [i32; 3]) -> bool {
    let [ox, oy, oz] = origin;
    log::info!(
        "baf2_engine: provisioning isolated 0% Skyblock Island at ({ox}, {oy}, {oz})..."
    );

    // Clear air volume above island
    for x in -14..=14 {
        for z in -14..=14 {
            for y in (oy + 1)..=(oy + 14) {
                place(host, level, [ox + x, y, oz + z], "minecraft:air");
            }
        }
    }

    // Floating Aero-Ceramic deck framed by lush grass perimeter
    for x in -11i32..=11 {
        for z in -11i32..=11 {
            if x.abs() + z.abs() > 20 {
                continue;
            }
            let edge = x.abs() == 11 || z.abs() == 11;
            let top_block = if x.abs() <= 7 && z.abs() <= 7 {
                if x.abs() == 7 || z.abs() == 7 {
                    "minecraft:polished_andesite"
                } else if (x + z).rem_euclid(5) == 0 {
                    "minecraft:quartz_block"
                } else {
                    "minecraft:smooth_stone"
                }
            } else if edge {
                "minecraft:mossy_cobblestone"
            } else {
                "minecraft:grass_block"
            };
            place(host, level, [ox + x, oy, oz + z], top_block);

            let dist = x.abs().max(z.abs());
            let depth = if dist <= 5 {
                4
            } else if dist <= 8 {
                3
            } else if dist <= 10 {
                2
            } else {
                1
            };
            for d in 1..=depth {
                let b = if d == 1 {
                    "minecraft:dirt"
                } else if d == 2 {
                    "minecraft:cobblestone"
                } else {
                    "minecraft:stone"
                };
                place(host, level, [ox + x, oy - d, oz + z], b);
            }
        }
    }

    // Corner lighting beacons
    for (x, z) in [(-7, -7), (7, -7), (-7, 7), (7, 7)] {
        place(host, level, [ox + x, oy + 1, oz + z], "minecraft:diorite_wall");
        place(host, level, [ox + x, oy + 2, oz + z], "minecraft:lantern");
    }

    // --- AUTHENTIC 0% STARTER ELEMENTS (ZERO PRE-BUILT FACTORY MACHINES!) ---
    place(host, level, [ox, oy + 1, oz], "baf2:homestead_core");
    place(host, level, [ox - 2, oy + 1, oz - 2], "minecraft:crafting_table");
    place(host, level, [ox - 1, oy + 1, oz - 2], "minecraft:chest");
    place(host, level, [ox + 2, oy + 1, oz - 2], "baf2:drop_pad");

    // --- STARTER INFINITE DEPOSITS (right inside reach for Phase 1!) ---
    place(host, level, [ox - 5, oy, oz + 2], "baf2:stone_deposit");
    place(host, level, [ox - 3, oy, oz + 3], "baf2:coal_deposit");
    place(host, level, [ox + 3, oy, oz + 3], "baf2:iron_deposit");
    // No Copper Deposit (Core T2 grants it) and no wheat (it grows wild in the Wilds).

    // 3 Oak Trees
    place_oak_tree(host, level, ox - 9, oy + 1, oz - 9);
    place_oak_tree(host, level, ox + 9, oy + 1, oz - 9);
    place_oak_tree(host, level, ox - 9, oy + 1, oz + 9);

    level
        .block(&*host, [ox, oy + 1, oz])
        .is_some_and(|k| k.id(&*host) == "baf2:homestead_core")
}

/// Provisions **Island #1 — `Ile ALL (100% — Sandbox)`** at `(512, 64, 0)`.
/// Showcases **ALL 64 native `baf2:*` blocks** actively running in organized districts:
/// - Central Command Hub (Core + all 4 native Benches + Direct Crafting Table + Drop Pad)
/// - Live 60 FPS Iron Processing Line (Drill -> Belts -> Crusher -> Belts -> Smelter -> Fast Belts -> Silo)
/// - Live 60 FPS Copper Wire, Sorting Gate & Splitter Line (Electric Drill -> Wire Mill -> Sorting Gate -> Splitter -> Silo)
/// - Advanced Alloy, Press & Assembler Wing (Deep Drill -> Shatter Mill -> Alloy Kiln -> Press -> Assembler -> Belt Loader -> Silo)
/// - Vertical & Tunnel Logistics Demo (Belt Lift, Belt Drop, Belt Tunnel pair)
/// - Complete Energy & Nuclear District (Solar, Generator, Volt Engine, Charge Vault, Battery Cell, Charging Pad, Water Pump -> Fluid Pipe -> Fluid Tank -> Coolant Mixer -> Centrifuge -> complete 3x3x3 Nuclear Reactor Multiblock)
/// - Endgame Orbital Wing (Star Forge, Forge Hopper, Particle Collider, Sky Tap, Crystal Vat, Tree Cutter, Crop Harvester, Recycler)
/// - Complete Geological & Crystal Gallery (all 7 deposits + all 8 ores/rare blocks + Scaffolding tower)
#[allow(dead_code)]
pub fn provision_all_sandbox_island(host: &mut dyn ServerHost, level: LevelRef) -> bool {
    provision_all_sandbox_at(host, level, island_origin(ALL_SANDBOX_ISLAND_INDEX))
}

/// Provisions the complete 100% ALL Showcase Factory centered at `origin` (used inside `DIM_ADMIN_LAB` Zone 1).
pub fn provision_all_sandbox_at(
    host: &mut dyn ServerHost,
    level: LevelRef,
    origin: [i32; 3],
) -> bool {
    let [ox, oy, oz] = origin;
    log::info!(
        "baf2_engine: provisioning ALL 100% Sandbox Showcase Island at ({ox}, {oy}, {oz})..."
    );

    // Clear air volume (-22..=22)
    for x in -22..=22 {
        for z in -22..=22 {
            for y in (oy + 1)..=(oy + 16) {
                place(host, level, [ox + x, y, oz + z], "minecraft:air");
            }
        }
    }

    // Expanded Aero-Ceramic Orbital Platform (-21..=21)
    for x in -21i32..=21 {
        for z in -21i32..=21 {
            if x.abs() + z.abs() > 38 {
                continue;
            }
            let edge = x.abs() == 21 || z.abs() == 21;
            let top_block = if x.abs() <= 16 && z.abs() <= 16 {
                if x.abs() == 16 || z.abs() == 16 {
                    "minecraft:polished_andesite"
                } else if (x + z).rem_euclid(6) == 0 {
                    "minecraft:quartz_block"
                } else {
                    "minecraft:smooth_stone"
                }
            } else if edge {
                "minecraft:mossy_cobblestone"
            } else {
                "minecraft:grass_block"
            };
            place(host, level, [ox + x, oy, oz + z], top_block);

            let dist = x.abs().max(z.abs());
            let depth = if dist <= 10 {
                4
            } else if dist <= 16 {
                3
            } else if dist <= 19 {
                2
            } else {
                1
            };
            for d in 1..=depth {
                let b = if d == 1 {
                    "minecraft:dirt"
                } else if d == 2 {
                    "minecraft:cobblestone"
                } else {
                    "minecraft:stone"
                };
                place(host, level, [ox + x, oy - d, oz + z], b);
            }
        }
    }

    // Corner beacons
    for (x, z) in [(-12, -12), (12, -12), (-12, 12), (12, 12)] {
        place(host, level, [ox + x, oy + 1, oz + z], "minecraft:diorite_wall");
        place(host, level, [ox + x, oy + 2, oz + z], "minecraft:lantern");
    }

    // === 1. CENTRAL COMMAND HUB (Tier 15 Atomic 5: Nova Core Monument!) ===
    evolve_homestead_core_at(host, level, [ox, oy, oz], 15);
    place(host, level, [ox - 4, oy + 1, oz - 3], "minecraft:crafting_table");
    place(host, level, [ox - 3, oy + 1, oz - 3], "minecraft:chest");
    place(host, level, [ox - 2, oy + 1, oz - 3], "minecraft:furnace[facing=south]");
    place(host, level, [ox - 1, oy + 1, oz - 3], "baf2:machine_bench");
    place(host, level, [ox, oy + 1, oz - 3], "baf2:parts_bench");
    place(host, level, [ox + 1, oy + 1, oz - 3], "baf2:tool_bench");
    place(host, level, [ox + 2, oy + 1, oz - 3], "baf2:atomic_bench");
    place(host, level, [ox + 3, oy + 1, oz - 3], "baf2:wireless_terminal[facing=south]");
    place(host, level, [ox + 4, oy + 1, oz - 3], "baf2:drop_pad");
    // 5 Starwright & Atomic Trophies flanking the Central Hub!
    place(host, level, [ox - 3, oy + 1, oz], "baf2:iron_trophy");
    place(host, level, [ox - 2, oy + 1, oz], "baf2:gold_trophy");
    place(host, level, [ox + 2, oy + 1, oz], "baf2:diamond_trophy");
    place(host, level, [ox + 3, oy + 1, oz], "baf2:moonstone_trophy");
    place(host, level, [ox + 4, oy + 1, oz], "baf2:nova_trophy");

    // === 2. LIVE 60 FPS IRON REFINERY LINE (z = -6, right in front of spawn!) ===
    place(host, level, [ox - 6, oy, oz - 6], "baf2:iron_deposit");
    place(host, level, [ox - 6, oy + 1, oz - 6], "baf2:burner_drill[facing=east]");
    place(host, level, [ox - 5, oy + 1, oz - 6], "baf2:conveyor_belt[facing=east]");
    place(host, level, [ox - 4, oy + 1, oz - 6], "baf2:conveyor_belt[facing=east]");
    place(host, level, [ox - 3, oy + 1, oz - 6], "baf2:crusher[facing=east]");
    place(host, level, [ox - 2, oy + 1, oz - 6], "baf2:conveyor_belt[facing=east]");
    place(host, level, [ox - 1, oy + 1, oz - 6], "baf2:conveyor_belt[facing=east]");
    place(host, level, [ox, oy + 1, oz - 6], "baf2:smelter[facing=east]");
    place(host, level, [ox + 1, oy + 1, oz - 6], "baf2:fast_belt[facing=east]");
    place(host, level, [ox + 2, oy + 1, oz - 6], "baf2:fast_belt[facing=east]");
    place(host, level, [ox + 3, oy + 1, oz - 6], "baf2:storage_silo");

    // === 3. LIVE 60 FPS COPPER + WIRE + SORTING + SPLITTER LINE (East, x = 7) ===
    place(host, level, [ox + 7, oy, oz - 4], "baf2:copper_deposit");
    place(host, level, [ox + 7, oy + 1, oz - 4], "baf2:electric_drill[facing=south]");
    place(host, level, [ox + 7, oy + 1, oz - 3], "baf2:conveyor_belt[facing=south]");
    place(host, level, [ox + 7, oy + 1, oz - 2], "baf2:wire_mill[facing=south]");
    place(host, level, [ox + 7, oy + 1, oz - 1], "baf2:conveyor_belt[facing=south]");
    place(host, level, [ox + 7, oy + 1, oz], "baf2:sorting_gate[facing=south]");
    place(host, level, [ox + 8, oy + 1, oz], "baf2:fast_belt[facing=east]");
    place(host, level, [ox + 9, oy + 1, oz], "baf2:storage_silo");
    place(host, level, [ox + 7, oy + 1, oz + 1], "baf2:splitter[facing=south]");
    place(host, level, [ox + 7, oy + 1, oz + 2], "baf2:fast_belt[facing=south]");
    place(host, level, [ox + 7, oy + 1, oz + 3], "baf2:storage_silo");

    // === 4. ADVANCED ALLOY, PRESS & ASSEMBLER LINE (North, z = -10) ===
    place(host, level, [ox - 6, oy, oz - 10], "baf2:gold_deposit");
    place(host, level, [ox - 6, oy + 1, oz - 10], "baf2:deep_drill[facing=east]");
    place(host, level, [ox - 5, oy + 1, oz - 10], "baf2:fast_belt[facing=east]");
    place(host, level, [ox - 4, oy + 1, oz - 10], "baf2:shatter_mill[facing=east]");
    place(host, level, [ox - 3, oy + 1, oz - 10], "baf2:alloy_kiln[facing=east]");
    place(host, level, [ox - 2, oy + 1, oz - 10], "baf2:press[facing=east]");
    place(host, level, [ox - 1, oy + 1, oz - 10], "baf2:fast_belt[facing=east]");
    place(host, level, [ox, oy + 1, oz - 10], "baf2:assembler[facing=east]");
    place(host, level, [ox + 1, oy + 1, oz - 10], "baf2:storage_silo");
    place(host, level, [ox + 2, oy + 1, oz - 10], "baf2:belt_loader[facing=east]");
    place(host, level, [ox + 3, oy + 1, oz - 10], "baf2:fast_belt[facing=east]");
    place(host, level, [ox + 4, oy + 1, oz - 10], "baf2:storage_silo");

    // === 5. LOGISTICS VERTICAL LIFT/DROP + CONNECTED L-CORNER BELT SHOWCASE (North-East) ===
    place(host, level, [ox + 6, oy + 1, oz - 10], "baf2:belt_tunnel[facing=east]");
    place(host, level, [ox + 9, oy + 1, oz - 10], "baf2:belt_tunnel[facing=east]");
    // Continuous closed Vertical Lift -> High Bridge -> Fixed Downhill Drop -> 4-Corner Curved Loop!
    place(host, level, [ox + 10, oy + 1, oz - 8], "baf2:fast_belt[facing=south,turn=left]");
    place(host, level, [ox + 10, oy + 1, oz - 7], "baf2:belt_lift[facing=south]");
    place(host, level, [ox + 10, oy + 2, oz - 6], "baf2:fast_belt[facing=south]");
    place(host, level, [ox + 10, oy + 1, oz - 5], "baf2:belt_drop[facing=south]");
    place(host, level, [ox + 10, oy + 1, oz - 4], "baf2:fast_belt[facing=east,turn=left]");
    place(host, level, [ox + 11, oy + 1, oz - 4], "baf2:fast_belt[facing=east]");
    place(host, level, [ox + 12, oy + 1, oz - 4], "baf2:fast_belt[facing=north,turn=left]");
    place(host, level, [ox + 12, oy + 1, oz - 5], "baf2:fast_belt[facing=north]");
    place(host, level, [ox + 12, oy + 1, oz - 6], "baf2:fast_belt[facing=north]");
    place(host, level, [ox + 12, oy + 1, oz - 7], "baf2:fast_belt[facing=north]");
    place(host, level, [ox + 12, oy + 1, oz - 8], "baf2:fast_belt[facing=west,turn=left]");
    place(host, level, [ox + 11, oy + 1, oz - 8], "baf2:fast_belt[facing=west]");
    // Dedicated Express 2x2 clockwise L-corner showcase (`turn=right`) right beside it!
    place(host, level, [ox + 14, oy + 1, oz - 7], "baf2:express_belt[facing=east,turn=right]");
    place(host, level, [ox + 15, oy + 1, oz - 7], "baf2:express_belt[facing=south,turn=right]");
    place(host, level, [ox + 15, oy + 1, oz - 6], "baf2:express_belt[facing=west,turn=right]");
    place(host, level, [ox + 14, oy + 1, oz - 6], "baf2:express_belt[facing=north,turn=right]");

    // === 6. ENERGY CLUSTER + 2x2x2 BATTERY MULTIBLOCK (West, x = -9..-6) ===
    place(host, level, [ox - 8, oy + 1, oz - 2], "baf2:solar_panel");
    place(host, level, [ox - 7, oy + 1, oz - 2], "baf2:solar_panel");
    place(host, level, [ox - 8, oy + 1, oz], "baf2:generator[facing=east]");
    place(host, level, [ox - 6, oy + 1, oz], "baf2:volt_engine[facing=east]");
    place(host, level, [ox - 6, oy + 1, oz + 2], "baf2:charging_pad");
    place(host, level, [ox - 6, oy + 1, oz - 2], "baf2:charge_vault");
    // Real 3x3x3 Battery Cell Multiblock (843,750 stored capacity!)
    for by in 1..=3 {
        for bz in 1..=3 {
            for bx in -10..=-8 {
                place(host, level, [ox + bx, oy + by, oz + bz], "baf2:battery_cell");
            }
        }
    }
    // 2x2x2 Battery Plan Mode Demo (1 single Battery Cell -> shows 7 ghost cells & Fill Shell!)
    let bplan = all_sandbox_battery_plan_anchor();
    place(host, level, bplan, "baf2:battery_cell");

    // === 7. MULTI-FLUID 3-STATE PIPE SHOWCASE (Condenser -> Water | Cryo | Empty) & LIVE 5x5x5 NUCLEAR REACTOR ===
    // 7a. Blue Water Pipe Line (`fluid=water`): Condenser -> Fluid Pipe -> Fluid Tank -> Fluid Pipe -> Coolant Port
    place(host, level, [ox - 9, oy, oz + 5], "minecraft:water");
    place(host, level, [ox - 9, oy + 1, oz + 5], "baf2:condenser[facing=east]");
    place(host, level, [ox - 8, oy + 1, oz + 5], "baf2:fluid_pipe");
    place(host, level, [ox - 7, oy + 1, oz + 5], "baf2:fluid_tank");
    place(host, level, [ox - 6, oy + 1, oz + 5], "baf2:fluid_pipe");
    place(host, level, [ox - 5, oy + 1, oz + 5], "baf2:fluid_pipe");
    place(host, level, [ox - 5, oy + 2, oz + 5], "baf2:fluid_pipe");
    // 7b. Luminous Cyan Cryo Pipe Line (`fluid=cryo`): Coolant Mixer -> Cryo Pipes -> Cryo Tank
    place(host, level, [ox - 6, oy + 1, oz + 4], "baf2:coolant_mixer[facing=north]");
    place(host, level, [ox - 6, oy + 1, oz + 3], "baf2:fluid_pipe");
    place(host, level, [ox - 5, oy + 1, oz + 3], "baf2:fluid_pipe");
    place(host, level, [ox - 4, oy + 1, oz + 3], "baf2:fluid_tank");
    // 7c. Empty Transparent Black Glass Pipe Showcase (`fluid=empty`): 1-block air gap at `ox-3`
    place(host, level, [ox - 3, oy + 1, oz + 3], "minecraft:air");
    place(host, level, [ox - 3, oy + 1, oz + 4], "minecraft:air");
    place(host, level, [ox - 2, oy + 1, oz + 3], "baf2:fluid_pipe");
    place(host, level, [ox - 2, oy + 1, oz + 4], "baf2:fluid_pipe");
    place(host, level, [ox - 8, oy + 1, oz + 7], "baf2:centrifuge[facing=east]");
    place(host, level, [ox - 8, oy + 1, oz + 8], "baf2:synthesizer[facing=east]");

    // 10x11x10 Nuclear Reactor Multiblock (reference 58.2k/s, 72% warm)
    // min = [ox - 19, oy + 1, oz + 7], max = [ox - 10, oy + 11, oz + 16]
    let [rmin_x, rmin_y, rmin_z] = all_sandbox_reactor_anchor();
    for dy in 0i32..11 {
        for dz in 0i32..10 {
            for dx in 0i32..10 {
                let on_x = dx == 0 || dx == 9;
                let on_y = dy == 0 || dy == 10;
                let on_z = dz == 0 || dz == 9;
                let axes = (on_x as u8) + (on_y as u8) + (on_z as u8);
                if axes == 0 {
                    continue;
                }
                let p = [rmin_x + dx, rmin_y + dy, rmin_z + dz];
                if dx == 4 && dy == 0 && dz == 0 {
                    place(host, level, p, "baf2:reactor_blueprint[facing=north]");
                } else if axes >= 2 || dy == 0 {
                    place(host, level, p, "baf2:reactor_frame[active=true]");
                } else if dx == 5 && dy == 1 && dz == 0 {
                    place(host, level, p, "baf2:reactor_port[facing=north,mode=coolant]");
                } else if dx == 9 && dy == 1 && dz == 4 {
                    place(host, level, p, "baf2:reactor_port[facing=east,mode=power]");
                } else if dx == 0 && dy == 1 && dz == 4 {
                    place(host, level, p, "baf2:reactor_port[facing=west,mode=input]");
                } else if dx == 4 && dy == 1 && dz == 9 {
                    place(host, level, p, "baf2:reactor_port[facing=south,mode=output]");
                } else {
                    place(host, level, p, "baf2:reactor_glass");
                }
            }
        }
    }
    // Pass B: Fill 8x9x8 interior chamber (576 blocks): 67 active Coolant Channels (80.4k/s cooling),
    // 6 Graphite Blocks, 503 Fuel Rods -> EXACT `58.2k/s`, `Heat 72% warm` equilibrium (ZERO critical overheat!).
    for ly in 1i32..10 {
        for lz in 1i32..9 {
            for lx in 1i32..9 {
                let p = [rmin_x + lx, rmin_y + ly, rmin_z + lz];
                let is_coolant = ((lx == 4 || lx == 5) && (lz == 4 || lz == 5))
                    || ((lx == 3 || lx == 6) && (lz == 3 || lz == 6) && ly <= 7)
                    || (lx == 7 && lz == 2 && ly <= 3);
                let block = if is_coolant {
                    "baf2:coolant_channel"
                } else if lx == 5 && lz == 2 && ly <= 6 {
                    "baf2:graphite_block"
                } else {
                    "baf2:fuel_rod"
                };
                place(host, level, p, block);
            }
        }
    }
    // 4x4x4 Reactor Plan Mode Demo (`reactor-plan-mode.png`) with 1 misplaced cobblestone -> RED highlight + Fill Shell!
    let rplan = all_sandbox_reactor_plan_anchor();
    place(host, level, rplan, "baf2:reactor_blueprint[facing=north]");
    place(host, level, [rplan[0] + 1, rplan[1] + 1, rplan[2] + 1], "minecraft:cobblestone");
    // Connect water pipe straight to the 10x11x10 Reactor coolant port at `[rmin_x + 5, rmin_y + 1, rmin_z]`!
    place(host, level, [rmin_x + 5, oy, rmin_z - 3], "minecraft:water");
    place(host, level, [rmin_x + 5, oy + 1, rmin_z - 3], "baf2:condenser[facing=south]");
    place(host, level, [rmin_x + 5, oy + 1, rmin_z - 2], "baf2:fluid_tank");
    place(host, level, [rmin_x + 5, oy + 1, rmin_z - 1], "baf2:fluid_pipe");

    // === 8. FARM (with REAL Tree behind Tree Cutter & REAL 3x3 Wheat behind Crop Harvester!), MOB FARM, COLLIDER + 4 LASERS ===
    place(host, level, [ox - 10, oy + 1, oz + 1], "baf2:tree_cutter[facing=east]");
    place(host, level, [ox - 11, oy, oz + 1], "minecraft:grass_block");
    place_oak_tree(host, level, ox - 11, oy + 1, oz + 1);
    place(host, level, [ox - 10, oy + 1, oz + 5], "baf2:crop_harvester[facing=east]");
    for fdx in -3i32..=-1 {
        for fdz in -1i32..=1 {
            place(host, level, [ox - 10 + fdx, oy, oz + 5 + fdz], "minecraft:farmland[moisture=7]");
            place(host, level, [ox - 10 + fdx, oy + 1, oz + 5 + fdz], "minecraft:wheat[age=7]");
        }
    }
    place(host, level, [ox - 10, oy + 1, oz - 2], "baf2:mob_farm[facing=east]");
    place(host, level, [ox - 10, oy + 1, oz - 4], "baf2:recycler[facing=east]");
    // A Sky Tap works over the void only: the ground is open under this one.
    for y in ISLAND_BUILD_MIN_Y..=oy {
        place(host, level, [ox + 1, y, oz + 6], "minecraft:air");
    }
    place(host, level, [ox + 1, oy + 1, oz + 6], "baf2:sky_tap");
    place(host, level, [ox + 1, oy + 1, oz + 8], "baf2:crystal_vat");
    // Real Particle Collider + 4 Aimed Lasers at distance 2 (N/E/S/W -> 8,000 focus/s!)
    place(host, level, [ox + 5, oy + 1, oz + 6], "baf2:collider[facing=north]");
    place(host, level, [ox + 5, oy + 1, oz + 4], "baf2:laser[facing=south]");
    place(host, level, [ox + 7, oy + 1, oz + 6], "baf2:laser[facing=west]");
    place(host, level, [ox + 5, oy + 1, oz + 8], "baf2:laser[facing=north]");
    place(host, level, [ox + 3, oy + 1, oz + 6], "baf2:laser[facing=east]");
    place(host, level, [ox + 3, oy + 1, oz + 9], "baf2:star_forge");
    place(host, level, [ox + 2, oy + 1, oz + 9], "baf2:forge_hopper[facing=east]");
    // Full 3-Tier Belt Loader + Green Express Belt + Dense Silo showcase (1x / 2x / 3x matched speeds!)
    place(host, level, [ox + 9, oy + 1, oz + 2], "baf2:storage_silo");
    place(host, level, [ox + 10, oy + 1, oz + 2], "baf2:belt_loader[facing=east]");
    place(host, level, [ox + 11, oy + 1, oz + 2], "baf2:conveyor_belt[facing=east]");
    place(host, level, [ox + 9, oy + 1, oz + 3], "baf2:storage_silo");
    place(host, level, [ox + 10, oy + 1, oz + 3], "baf2:fast_loader[facing=east]");
    place(host, level, [ox + 11, oy + 1, oz + 3], "baf2:fast_belt[facing=east]");
    place(host, level, [ox + 9, oy + 1, oz + 4], "baf2:dense_silo");
    place(host, level, [ox + 10, oy + 1, oz + 4], "baf2:express_loader[facing=east]");
    place(host, level, [ox + 11, oy + 1, oz + 4], "baf2:express_belt[facing=east]");
    place(host, level, [ox + 12, oy + 1, oz + 4], "baf2:express_belt[facing=south,turn=left]");
    place(host, level, [ox + 12, oy + 1, oz + 5], "baf2:express_belt[facing=south]");
    place(host, level, [ox + 11, oy + 1, oz + 6], "baf2:glow_lamp");
    place(host, level, [ox + 11, oy + 1, oz + 7], "baf2:uranium_glass");

    // Climbable Iron Scaffolding observation tower
    place(host, level, [ox - 10, oy + 1, oz - 6], "baf2:scaffolding");
    place(host, level, [ox - 10, oy + 2, oz - 6], "baf2:scaffolding");
    place(host, level, [ox - 10, oy + 3, oz - 6], "baf2:scaffolding");

    // === 9. GEOLOGICAL & RARE CRYSTAL GALLERY (Remaining deposits + all 8 ores/crystals) ===
    place(host, level, [ox - 1, oy, oz + 8], "baf2:stone_deposit");
    place(host, level, [ox, oy, oz + 8], "baf2:coal_deposit");
    place(host, level, [ox - 1, oy, oz + 10], "baf2:voltite_deposit");
    place(host, level, [ox, oy, oz + 10], "baf2:uranium_deposit");
    let gallery = [
        "baf2:graphite_block",
        "baf2:voltite_block",
        "baf2:uranium_block",
        "baf2:voltite_ore",
        "baf2:uranium_ore",
        "baf2:comet_ore",
        "baf2:comet_heart",
        "baf2:isotope_comet_block",
        "baf2:dusk_moss_stone",
    ];
    for (i, blk) in gallery.iter().enumerate() {
        place(host, level, [ox + 1 + i as i32, oy + 1, oz + 11], blk);
    }

    // === 10. SANDBOX SHOWCASE SILOS (South-East Row — pre-filled in main.rs!) ===
    for i in 0..4 {
        place(host, level, [ox + 8, oy + 1, oz + 5 + i], "baf2:storage_silo");
    }

    // Decorative perimeter oak trees
    place_oak_tree(host, level, ox - 14, oy + 1, oz - 14);
    place_oak_tree(host, level, ox + 14, oy + 1, oz - 14);
    place_oak_tree(host, level, ox + 16, oy + 1, oz + 16);

    level
        .block(&*host, [ox, oy + 1, oz])
        .is_some_and(|k| k.id(&*host) == "baf2:homestead_core")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Core may grow while its island is empty (its people are in the Wild) or right before a
    /// disconnection: the ground is owed until it is built, and asked for only while the island is
    /// in the world.
    #[test]
    fn an_island_is_owed_the_ground_its_core_opened_until_it_is_built() {
        let mut rt = crate::FactoryRuntime::default();
        rt.slots.acquire_for_member("isl", "ada", Some(1));
        let progress = rt.island_progress.entry("isl".to_owned()).or_default();
        (progress.core_tier, progress.expanded_tier) = (7, 5);
        assert!(crate::owed_expansion(&rt).is_none(), "the island is still loading");

        rt.slots.mark_active("isl");
        let job = crate::owed_expansion(&rt).expect("two tiers of ground are missing");
        assert_eq!((job.from_tier, job.target_tier), (5, 7));
        assert_eq!((job.from_r, job.to_r), (island_radius_for_tier(5), island_radius_for_tier(7)));

        rt.island_progress.get_mut("isl").unwrap().expanded_tier = 7;
        assert!(crate::owed_expansion(&rt).is_none(), "the ground is there");
    }
}
