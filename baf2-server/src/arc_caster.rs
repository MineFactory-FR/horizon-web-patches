//! The Arc Caster against creatures: what a shot does at each Core tier, and whom it hits.
//!
//! The tiers and the numbers are the ones `tier_gear_perk` announces, on a scale of 100 health for
//! a player; a player of this game has 20, hence [`GEAR_HEALTH_SCALE`]. Players are never a target:
//! a shot has no say in where fighting between players is allowed.

use mod_api::{ClipBlock, ClipFluid, EntityRef, Host, LevelRef, PlayerRef};

/// How far a shot reaches, in blocks.
pub const RANGE: f64 = 20.0;
/// How far a shot jumps from the creature it hit to another one.
const CHAIN_RANGE: f64 = 6.0;
/// How far off a creature's box the aim may be.
const AIM_MARGIN: f64 = 0.35;
/// Gear numbers count a player's health as 100, the game as 20.
const GEAR_HEALTH_SCALE: f32 = 5.0;

/// What one shot does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// Damage to each creature, in half hearts.
    pub damage: f32,
    /// How many creatures in a line it goes through.
    pub pierce: usize,
    /// Whether it jumps to one more creature near the first.
    pub chain: bool,
}

/// The shot of an island at `core_tier` with this Forge rank: each rank adds one damage.
pub fn shot(core_tier: u32, forge_rank: u32) -> Shot {
    let damage = match core_tier {
        13.. => 55,
        11.. => 50,
        8.. => 45,
        _ => 30,
    };
    Shot {
        damage: (damage + forge_rank) as f32 / GEAR_HEALTH_SCALE,
        pierce: if core_tier >= 7 { 2 } else { 1 },
        chain: core_tier >= 10,
    }
}

/// A creature a shot can hurt: alive, and neither a player nor an armour stand.
fn is_creature(host: &dyn Host, entity: EntityRef) -> bool {
    let kind = entity.kind(host).map(|kind| kind.id(host));
    !matches!(kind.as_deref(), None | Some("minecraft:player" | "minecraft:armor_stand"))
        && host
            .living(entity)
            .and_then(|living| living.health(host))
            .is_some_and(|health| health > 0.0)
}

/// The creatures a shot of `player` hits where they look, nearest first. Walls stop it, and it
/// goes past those `spared`.
pub fn targets(
    host: &dyn Host,
    level: LevelRef,
    player: PlayerRef,
    shot: Shot,
    spared: impl Fn(EntityRef) -> bool,
) -> Vec<EntityRef> {
    let shooter = EntityRef::from(player);
    let (Some(from), Some(look)) = (shooter.eye_position(host), shooter.view_vector(host)) else {
        return Vec::new();
    };
    let mut to = [0, 1, 2].map(|i| from[i] + look[i] * RANGE);
    if let Some(wall) = level.clip(host, from, to, ClipBlock::Collider, ClipFluid::None)
        && !wall.miss
    {
        to = wall.location;
    }
    let mut hit: Vec<EntityRef> = level
        .ray_trace_entities(host, from, to, AIM_MARGIN, Some(shooter))
        .unwrap_or_default()
        .into_iter()
        .map(|ray| ray.entity)
        .filter(|&entity| is_creature(host, entity) && !spared(entity))
        .take(shot.pierce)
        .collect();
    if shot.chain
        && let Some(at) = hit.first().and_then(|first| first.position(host))
    {
        let near = level
            .entities_in(host, at.map(|c| c - CHAIN_RANGE), at.map(|c| c + CHAIN_RANGE))
            .unwrap_or_default()
            .into_iter()
            .filter(|&entity| entity != shooter && !hit.contains(&entity) && is_creature(host, entity) && !spared(entity))
            .filter_map(|entity| {
                let to = entity.position(host)?;
                let gap: f64 = (0..3).map(|i| (to[i] - at[i]).powi(2)).sum();
                (gap <= CHAIN_RANGE * CHAIN_RANGE).then_some((gap, entity))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        hit.extend(near.map(|(_, entity)| entity));
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_baf2_proto::{MAX_CORE_TIER, tier_gear_perk};

    /// What the Core promises for a tier is what a shot does from that tier on.
    #[test]
    fn a_shot_does_what_the_core_announces() {
        for tier in 1..=MAX_CORE_TIER {
            let (before, now) = (shot(tier.saturating_sub(1), 0), shot(tier, 0));
            let perk = tier_gear_perk(tier);
            if let Some(said) = perk.strip_prefix("Arc Caster does ") {
                let said: f32 = said.trim_end_matches(" damage").parse().unwrap();
                assert_eq!(now.damage * GEAR_HEALTH_SCALE, said, "tier {tier}");
            } else {
                assert_eq!(now.damage, before.damage, "tier {tier} changes the damage unannounced");
            }
            assert_eq!(now.pierce > before.pierce, perk.contains("pierces 2"), "tier {tier}");
            assert_eq!(now.chain != before.chain, perk.contains("chains"), "tier {tier}");
        }
    }

    #[test]
    fn a_forge_rank_adds_one_damage() {
        assert_eq!(shot(15, 20).damage, 15.0);
        assert_eq!(shot(5, 0).damage, 6.0);
    }
}
