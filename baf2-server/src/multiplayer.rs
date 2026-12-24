//! Multiplayer domain invariants (`ADR-0003` + `ADR-0010` 3-Map Architecture):
//! - Dimension-aware spatial zoning:
//!   - `minecraft:overworld` (`DIM_ISLANDS`): pure void holding ONLY dynamically loaded `184×184` player/Co-op island cells
//!   - `baf2_engine:hub` (`DIM_HUB`): protected anti-grief Community Hub (PvP OFF, fall damage OFF)
//!   - `baf2_engine:wilds_a` / `wilds_b` (`The Wilds`): unified `1536×1536` world with 7 organic biomes (Safe → PvP rings), reset every 3h
//!   - `baf2_engine:wilds_transit` (`DIM_WILDS_TRANSIT`): brief 3–4 s immersive reset transit scene (protected, invulnerable)
//! - Strict anti-grief authorization (Owner / Co-op inside their own `184×184` cell vs read-only Visitors; flush bridges meet cleanly at `+91 | +92`)
//! - Machine/automation placement guard inside `The Wilds` (mining & exploration blocks allowed, factory machines blocked)
//! - Safe capped offline catch-up (`<= 8h`, zero unattended reactor meltdown)
//! - Anti-dupe starter kit exclusion filter for Guest -> Account merge

use crate::island_store::SlotCoord;
use crate::slot_manager::SlotManager;
use crate::world_db::{MAX_OFFLINE_CATCHUP_SECS, RecoveryItem, WorldDb};
use horizon_baf2_proto::{
    DIM_HUB, DIM_ISLANDS, DIM_WILDS_TRANSIT, ISLAND_BUILD_MAX_Y, ISLAND_BUILD_MIN_Y,
    WILDS_RESET_INTERVAL_SECS, is_wilds_dimension, wilds_biome_is_pvp,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpatialZone {
    Hub,
    Transit,
    Wilds { biome_index: u8, pvp_enabled: bool },
    IslandCell { slot: SlotCoord },
}

pub fn allow_sandbox_island_from_env() -> bool {
    std::env::var("BAF2_ALLOW_SANDBOX_ISLAND")
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

/// Wilds full-world reset cadence in seconds (default: `10_800` = 3 hours, overridable via
/// `BAF2_WILDS_REGEN_SECS` down to 30 s for integration tests).
pub fn wilds_regen_interval_secs_from_env() -> i64 {
    std::env::var("BAF2_WILDS_REGEN_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map(|s| s.clamp(30, 7 * 86400))
        .unwrap_or(WILDS_RESET_INTERVAL_SECS)
}

/// Authoritative dimension-aware spatial classification.
pub fn classify_zone_in_dimension(dim_id: &str, pos: [i32; 3], wilds_seed: i64) -> SpatialZone {
    if dim_id == DIM_HUB {
        return SpatialZone::Hub;
    }
    if dim_id == DIM_WILDS_TRANSIT {
        return SpatialZone::Transit;
    }
    if is_wilds_dimension(dim_id) {
        let biome_index = crate::wilds_world::wilds_biome_at(pos[0], pos[2], wilds_seed);
        let pvp_enabled = wilds_biome_is_pvp(biome_index);
        return SpatialZone::Wilds {
            biome_index,
            pvp_enabled,
        };
    }
    SpatialZone::IslandCell {
        slot: SlotCoord::from_world_xz(pos[0], pos[2]),
    }
}

/// What a player is told when they come back from a death: nothing they carried was lost, in any
/// world (`ADR-0015`, D-04). Short enough to be shown whole above the hotbar.
pub const DEATH_KEEPS_ALL_MSG: &str = "Mort sans perte : tout votre inventaire est conservé.";

/// What a player is told when they try to break or place a block in the Wild: the line the
/// client also shows when it does not start a dig (`wilds_harvest::TOAST_MAX_CHARS`).
pub const WILDS_NO_EDIT_REASON: &str = horizon_baf2_proto::WILDS_NO_EDIT_HINT;

/// Authoritative anti-grief permission check for block breaking, placement, and machine/silo mutation.
/// Nobody edits the Wild (`docs/WORLDS.md`, D-10): its resources are harvested, not mined
/// (`wilds_harvest`).
pub fn can_player_edit_in_dimension(
    db: &WorldDb,
    slot_manager: &SlotManager,
    dim_id: &str,
    player_uuid: &str,
    pos: [i32; 3],
) -> Result<(), &'static str> {
    match classify_zone_in_dimension(dim_id, pos, 0) {
        SpatialZone::Hub => Err("Hub communautaire protégé (anti-grief)"),
        SpatialZone::Transit => Err("Zone de transit protégée"),
        SpatialZone::Wilds { .. } => Err(WILDS_NO_EDIT_REASON),
        SpatialZone::IslandCell { slot } => {
            if dim_id != DIM_ISLANDS {
                return Err("Dimension protégée");
            }
            if pos[1] < ISLAND_BUILD_MIN_Y || pos[1] > ISLAND_BUILD_MAX_Y {
                return Err("Hors limites verticales constructibles de l'île (Y 36–255)");
            }
            let Some(island_id) = slot_manager.island_at_slot(slot) else {
                return Err("Zone de vide hors île attribuée");
            };
            if !slot_manager.is_slot_strictly_active(slot) {
                return Err("Île en cours de chargement ou de fermeture — patientez un instant");
            }
            let role = db.get_member_role(island_id, player_uuid).ok().flatten();
            if role.is_some() {
                Ok(())
            } else {
                Err("Île protégée : visite en lecture seule (Owner/Co-op requis)")
            }
        }
    }
}

/// Authoritative PvP check: OFF everywhere except PvP-enabled biomes inside `The Wilds`
/// (`Monts Fendus` [2], `Plateau des Cendres` [5], `Champ d'Impact` [6]).
pub fn is_pvp_allowed_in(dim_id: &str, pos: [i32; 3], wilds_seed: i64) -> bool {
    matches!(
        classify_zone_in_dimension(dim_id, pos, wilds_seed),
        SpatialZone::Wilds {
            pvp_enabled: true,
            ..
        }
    )
}

/// Authoritative fall-damage gate: disabled in Hub, Transit, Islands, and Safe Wilds biomes;
/// enabled only in PvP endgame Wilds biomes (except during temporary sky-drop immunity!).
pub fn is_fall_damage_enabled_in(dim_id: &str, pos: [i32; 3], wilds_seed: i64) -> bool {
    is_pvp_allowed_in(dim_id, pos, wilds_seed)
}

#[derive(Clone, Debug, PartialEq)]
pub struct OfflineCatchupResult {
    pub effective_secs: u64,
    pub energy_gained: f64,
    pub final_power: f64,
    pub reactor_heat_clamped: u32,
}

/// Deterministic, bounded offline catch-up (`<= 8h`) with strict thermal clamp (`<= 89%`, NEVER
/// melting down offline while keeping safe `76..=89%` reactors running) and strict fuel-energy
/// ceiling (`D-BETA-04`: zero free-energy relog exploit!).
pub fn compute_safe_offline_catchup_bounded(
    raw_offline_secs: u64,
    current_power: f64,
    power_capacity: f64,
    net_power_per_sec: f64,
    current_reactor_heat: u32,
    max_stored_fuel_energy: Option<f64>,
) -> OfflineCatchupResult {
    let effective_secs = raw_offline_secs.min(MAX_OFFLINE_CATCHUP_SECS);
    // Conservative 50% offline efficiency factor for passive battery/grid recharge,
    // strictly bounded by BOTH battery capacity AND real stored fuel energy (`D-BETA-04`).
    let raw_gain = if net_power_per_sec > 0.0 {
        net_power_per_sec * 0.5 * (effective_secs as f64)
    } else {
        0.0
    };
    let fuel_bounded = match max_stored_fuel_energy {
        Some(limit) => raw_gain.min(limit.max(0.0)),
        None => raw_gain,
    };
    let gain = fuel_bounded.min((power_capacity - current_power).max(0.0));
    let final_power = (current_power + gain).clamp(0.0, power_capacity.max(current_power));
    // Clamp reactor heat safely at <= 89% (below HEAT_HOT_PCT=90% — zero unattended offline meltdown
    // while keeping safely operated 76..=89% reactors running on reconnect!).
    let reactor_heat_clamped = current_reactor_heat.min(89);
    OfflineCatchupResult {
        effective_secs,
        energy_gained: gain,
        final_power,
        reactor_heat_clamped,
    }
}

pub fn compute_safe_offline_catchup(
    raw_offline_secs: u64,
    current_power: f64,
    power_capacity: f64,
    net_power_per_sec: f64,
    current_reactor_heat: u32,
) -> OfflineCatchupResult {
    compute_safe_offline_catchup_bounded(
        raw_offline_secs,
        current_power,
        power_capacity,
        net_power_per_sec,
        current_reactor_heat,
        None,
    )
}

/// Anti-dupe filter for what a Guest's merge sends to the account's Recovery Chest: one starter
/// kit ([`crate::STARTER_KIT`]) is taken off, so disposable Guest sessions cannot farm kits.
/// The kit is counted once per item over every pile given (a silo, each item on a belt), and the
/// result holds one pile per item.
pub fn filter_non_starter_items(items: &[RecoveryItem]) -> Vec<RecoveryItem> {
    let mut totals: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    for item in items {
        if !item.item_id.is_empty() {
            let total = totals.entry(item.item_id.as_str()).or_insert(0);
            *total = total.saturating_add(item.count);
        }
    }
    totals
        .into_iter()
        .filter_map(|(item_id, total)| {
            let from_kit: u32 = crate::STARTER_KIT
                .iter()
                .filter(|(kit_id, _)| *kit_id == item_id)
                .map(|(_, count)| *count)
                .sum();
            let count = total.saturating_sub(from_kit);
            (count > 0).then(|| RecoveryItem {
                item_id: item_id.to_owned(),
                count,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_db::unix_now;
    use horizon_baf2_proto::DIM_WILDS_A;

    #[test]
    fn three_map_zones_and_pvp_rules_match_adr_0010() {
        let seed = 42_1337_i64;
        assert_eq!(
            classify_zone_in_dimension(DIM_HUB, [0, 65, 0], seed),
            SpatialZone::Hub
        );
        assert!(!is_pvp_allowed_in(DIM_HUB, [0, 65, 0], seed));
        assert!(!is_fall_damage_enabled_in(DIM_HUB, [0, 65, 0], seed));

        assert_eq!(
            classify_zone_in_dimension(DIM_WILDS_TRANSIT, [0, 100, 0], seed),
            SpatialZone::Transit
        );
        assert!(!is_pvp_allowed_in(DIM_WILDS_TRANSIT, [0, 100, 0], seed));

        assert_eq!(
            classify_zone_in_dimension(DIM_ISLANDS, [0, 65, 0], seed),
            SpatialZone::IslandCell {
                slot: SlotCoord::new(0, 0)
            }
        );
        assert!(!is_pvp_allowed_in(DIM_ISLANDS, [0, 65, 0], seed));

        // Each wonder stands in its own biome, whatever the map.
        let wonders = crate::wilds_plan::Plan::get(seed).layout.wonders;
        // A quiet biome (Bois du Foudroyé = 0) -> PvP OFF & Fall Damage OFF
        let (gx, gz) = (wonders[0].x, wonders[0].z);
        assert!(!is_pvp_allowed_in(DIM_WILDS_A, [gx, 70, gz], seed));
        assert!(!is_fall_damage_enabled_in(DIM_WILDS_A, [gx, 70, gz], seed));

        // The far biomes (Monts Fendus = 2, Plateau des Cendres = 5, Champ d'Impact = 6) -> PvP ON & Fall Damage ON
        for b in [2u8, 5, 6] {
            let (bx, bz) = (wonders[usize::from(b)].x, wonders[usize::from(b)].z);
            assert!(
                is_pvp_allowed_in(DIM_WILDS_A, [bx, 70, bz], seed),
                "biome {b} at ({bx},{bz}) must be PvP ON"
            );
            assert!(is_fall_damage_enabled_in(DIM_WILDS_A, [bx, 70, bz], seed));
        }
    }

    #[test]
    fn anti_grief_enforces_flush_192_cell_boundaries_and_owner_coop_roles() {
        let dir = std::env::temp_dir().join(format!("baf2-mp-test-{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = WorldDb::open(dir.join("world.sqlite")).unwrap();
        let mut slots = SlotManager::default();

        let owner = "11111111-1111-4111-8111-111111111111";
        let coop = "22222222-2222-4222-8222-222222222222";
        let neighbor = "33333333-3333-4333-8333-333333333333";

        let (isl_a, _) = db.ensure_player_island(owner, "Alice").unwrap();
        let code = db.create_coop_invite(&isl_a.island_id, owner, 1, 3600).unwrap();
        db.join_coop_by_code(&code, coop, "Bob").unwrap();
        let (isl_b, _) = db.ensure_player_island(neighbor, "Charlie").unwrap();

        slots.acquire_for_member(&isl_a.island_id, owner, None);
        let slot_a = slots.slot_for_island(&isl_a.island_id).unwrap();
        // While Loading, even the owner MUST be blocked from editing (`P0-04`)!
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_ISLANDS, owner, slot_a.anchor()).is_err());
        slots.mark_active(&isl_a.island_id);

        slots.acquire_for_member(&isl_b.island_id, neighbor, None);
        slots.mark_active(&isl_b.island_id);
        let slot_b = slots.slot_for_island(&isl_b.island_id).unwrap();

        // Hub & Transit always blocked
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_HUB, owner, [0, 65, 0]).is_err());
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_WILDS_TRANSIT, owner, [0, 100, 0]).is_err());

        // Owner & Co-op allowed inside their cell right up to exact flush edge (+95 / -96)
        let [ax, _, az] = slot_a.anchor();
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_ISLANDS, owner, [ax + 95, 64, az]).is_ok());
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_ISLANDS, coop, [ax - 96, 64, az]).is_ok());

        // Below Y=36 blocked even for owner
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_ISLANDS, owner, [ax, 35, az]).is_err());

        // Neighbor cannot edit slot_a, and owner cannot edit slot_b across the flush boundary!
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_ISLANDS, neighbor, [ax + 95, 64, az]).is_err());
        let [bx, _, bz] = slot_b.anchor();
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_ISLANDS, owner, [bx, 64, bz]).is_err());
        assert!(can_player_edit_in_dimension(&db, &slots, DIM_ISLANDS, neighbor, [bx, 64, bz]).is_ok());

        // Nobody edits the Wild, whatever their island or role.
        for who in [owner, coop, neighbor] {
            assert_eq!(
                can_player_edit_in_dimension(&db, &slots, DIM_WILDS_A, who, [160, 65, 0]),
                Err(WILDS_NO_EDIT_REASON)
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_catchup_caps_at_8h_bounds_fuel_and_prevents_reactor_meltdown() {
        let res = compute_safe_offline_catchup(24 * 3600, 100.0, 10_000.0, 20.0, 96);
        assert_eq!(res.effective_secs, MAX_OFFLINE_CATCHUP_SECS);
        assert_eq!(res.final_power, 10_000.0);
        assert!(res.reactor_heat_clamped <= 89, "must never melt down offline");

        // D-BETA-04: Zero stored fuel -> zero offline energy gained (blocks free-energy relog exploit!)
        let dry = compute_safe_offline_catchup_bounded(3600, 100.0, 10_000.0, 500.0, 82, Some(0.0));
        assert_eq!(dry.energy_gained, 0.0);
        assert_eq!(dry.final_power, 100.0);
        assert_eq!(dry.reactor_heat_clamped, 82, "safe 82% reactor must stay at 82%");

        let partial = compute_safe_offline_catchup_bounded(3600, 100.0, 10_000.0, 500.0, 72, Some(1_500.0));
        assert_eq!(partial.energy_gained, 1_500.0);
        assert_eq!(partial.final_power, 1_600.0);
    }

    #[test]
    fn starter_filter_prevents_guest_starter_kit_duping() {
        let pile = |item_id: &str, count: u32| RecoveryItem {
            item_id: item_id.into(),
            count,
        };
        let count_of = |items: &[RecoveryItem], item_id: &str| {
            items.iter().filter(|item| item.item_id == item_id).map(|item| item.count).sum::<u32>()
        };

        // The kit as it is given comes back as nothing, whatever it holds.
        let kit: Vec<RecoveryItem> = crate::STARTER_KIT.iter().map(|&(id, count)| pile(id, count)).collect();
        assert!(!kit.is_empty());
        assert!(filter_non_starter_items(&kit).is_empty());

        // It is taken off once per item, not once per pile: ten ingots riding a belt one by one
        // and twenty in a silo are thirty ingots, less the kit's.
        let kit_iron = crate::STARTER_KIT
            .iter()
            .find(|(id, _)| *id == "minecraft:iron_ingot")
            .map_or(0, |(_, count)| *count);
        assert!(kit_iron > 1, "the test wants a kit item given more than once");
        let mut piles: Vec<RecoveryItem> = (0..10).map(|_| pile("minecraft:iron_ingot", 1)).collect();
        piles.push(pile("minecraft:iron_ingot", 20));
        // What a player built or found is no part of the kit: it comes back whole.
        piles.push(pile("baf2:burner_drill", 2));
        piles.push(pile("baf2:conveyor_belt", 20));
        piles.push(pile("baf2:voltite_cell", 5));
        piles.push(pile("", 9));
        let filtered = filter_non_starter_items(&piles);
        assert_eq!(count_of(&filtered, "minecraft:iron_ingot"), 30 - kit_iron);
        assert_eq!(count_of(&filtered, "baf2:burner_drill"), 2);
        assert_eq!(count_of(&filtered, "baf2:conveyor_belt"), 20);
        assert_eq!(count_of(&filtered, "baf2:voltite_cell"), 5);
        // One pile per item, and nothing without a name.
        assert_eq!(filtered.len(), 4);
    }
}
