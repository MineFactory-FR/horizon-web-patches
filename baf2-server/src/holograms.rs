//! In-World 3D Machine Data Holograms (`HologramManager`) — Minefactory.
//!
//! Displays crisp floating 3D `minecraft:item_display` icons + Swiss Graphite
//! `minecraft:text_display` telemetry readouts above key factory blocks:
//! - **Storage Silo**: Stored item 3D icon + `"Iron Ingot · 128"` (or `"Silo Vide"`)
//! - **Generators / Solar / Volt Engine / Reactor Core**: Fuel/energy icon + `"+32 E/s"` / `"+320 MW · 420C"`
//! - **Drills (`burner_drill`, `electric_drill`, `deep_drill`, `sky_tap`)**: Mined ore icon + status
//! - **Assembler**: Target component 3D icon + component label
//! - **Sorting Gate**: Filtered item 3D icon + `"Filtre: ..."`
//! - **Homestead Core**: Phase/Sandbox readout (`"CORE T1"` / `"SANDBOX ALL · P6"`)
//!
//! Zero packet spam & zero leaks:
//! - Strictly diff-cached (`last_item`, `last_text`) so static machines emit 0 packets!
//! - Proximity-culled (`<= 34` blocks from nearest player) and immediately discarded when
//!   a block is broken or players teleport to another island.

use crate::island_store::SlotCoord;
use crate::world_db::LeaderboardRow;
use horizon_baf2_proto::{DIM_HUB, DIM_ISLANDS, ISLAND_SURFACE_Y};
use mod_api::{
    Billboard, Compound, EntityRef, Host, Identifier, ItemDisplayContext, ItemStack, ServerHost,
    Text, TextAlignment, Transformation,
};
use std::collections::{HashMap, HashSet};

const HOLOGRAM_RADIUS_SQ: f64 = 34.0 * 34.0;
/// Semi-opaque Minefactory dark-navy pill (`#1F253E` at 87% opacity).
const SWISS_GRAPHITE_BG: i32 = 0xDE1F253E_u32 as i32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HologramSpec {
    pub item_id: Option<String>,
    pub text: String,
    pub y_offset: i32, // tenths of a block above pos[1] (e.g. 13 = +1.30 blocks)
}

#[derive(Clone, Debug)]
struct LiveHologram {
    item_eid: Option<u32>,
    text_eid: Option<u32>,
    last_item: Option<String>,
    last_text: String,
    y_offset: i32,
}

#[derive(Default)]
pub struct HologramManager {
    entries: HashMap<[i32; 3], LiveHologram>,
}

impl HologramManager {
    /// Synchronizes all desired machine holograms near `player_positions`, updating only
    /// changed readouts and discarding any broken or out-of-range holograms.
    pub fn sync(
        &mut self,
        host: &mut dyn ServerHost,
        player_positions: &[[f64; 3]],
        desired: HashMap<[i32; 3], HologramSpec>,
    ) {
        let mut keep: HashSet<[i32; 3]> = HashSet::new();

        for (pos, spec) in desired {
            if !is_near_any_player(pos, player_positions) {
                continue;
            }
            keep.insert(pos);

            let base_y = pos[1] as f64 + (spec.y_offset as f64) * 0.1;
            let item_pos = [pos[0] as f64 + 0.5, base_y, pos[2] as f64 + 0.5];
            let text_pos = [
                pos[0] as f64 + 0.5,
                if spec.item_id.is_some() {
                    base_y + 0.34
                } else {
                    base_y + 0.06
                },
                pos[2] as f64 + 0.5,
            ];

            if let Some(live) = self.entries.get_mut(&pos) {
                // Verify entity liveness (chunk reloads can discard displays)
                let item_alive = live
                    .item_eid
                    .is_some_and(|eid| host.entity(eid).is_some());
                let text_alive = live
                    .text_eid
                    .is_some_and(|eid| host.entity(eid).is_some());

                // Sync 3D Item Icon
                if spec.item_id != live.last_item || (spec.item_id.is_some() && !item_alive) {
                    if let Some(ref iid) = spec.item_id {
                        if let Some(eid) = live.item_eid
                            && let Some(ent) = host.entity(eid)
                            && let Some(disp) = host.display(ent)
                        {
                            if let Some(st) = make_stack(&*host, iid) {
                                let _ = disp.set_item(host, Some(st));
                            }
                        } else {
                            discard(host, live.item_eid.take());
                            live.item_eid = spawn_icon_display(host, iid, item_pos);
                        }
                    } else {
                        discard(host, live.item_eid.take());
                    }
                    live.last_item = spec.item_id.clone();
                }

                // Sync Text Telemetry Badge
                if spec.text != live.last_text || !text_alive || spec.y_offset != live.y_offset {
                    if let Some(eid) = live.text_eid
                        && let Some(ent) = host.entity(eid)
                    {
                        if spec.y_offset != live.y_offset {
                            ent.teleport_to(host, text_pos, None);
                        }
                        if let Some(disp) = host.display(ent) {
                            let _ = disp.set_text(host, Text::literal(spec.text.clone()));
                        }
                    } else {
                        discard(host, live.text_eid.take());
                        live.text_eid = spawn_text_display(host, &spec.text, text_pos);
                    }
                    live.last_text = spec.text;
                    live.y_offset = spec.y_offset;
                }
            } else {
                let item_eid = spec
                    .item_id
                    .as_deref()
                    .and_then(|iid| spawn_icon_display(host, iid, item_pos));
                let text_eid = spawn_text_display(host, &spec.text, text_pos);
                self.entries.insert(
                    pos,
                    LiveHologram {
                        item_eid,
                        text_eid,
                        last_item: spec.item_id,
                        last_text: spec.text,
                        y_offset: spec.y_offset,
                    },
                );
            }
        }

        // Clean up any stale / out-of-range / broken block holograms
        let stale: Vec<[i32; 3]> = self
            .entries
            .keys()
            .copied()
            .filter(|p| !keep.contains(p))
            .collect();
        for pos in stale {
            self.remove(host, pos);
        }
    }

    /// Immediately removes and discards the hologram for a broken/replaced block.
    pub fn remove(&mut self, host: &mut dyn ServerHost, pos: [i32; 3]) {
        if let Some(live) = self.entries.remove(&pos) {
            discard(host, live.item_eid);
            discard(host, live.text_eid);
        }
    }

    /// Discards every hologram inside `slot` when an island unloads (zero leaked displays!).
    pub fn clear_slot(&mut self, host: &mut dyn ServerHost, slot: SlotCoord) {
        let doomed: Vec<[i32; 3]> = self
            .entries
            .keys()
            .copied()
            .filter(|&p| slot.contains_xz(p))
            .collect();
        for pos in doomed {
            self.remove(host, pos);
        }
    }
}

fn is_near_any_player(pos: [i32; 3], players: &[[f64; 3]]) -> bool {
    let bx = pos[0] as f64 + 0.5;
    let bz = pos[2] as f64 + 0.5;
    players.iter().any(|p| {
        let dx = p[0] - bx;
        let dz = p[2] - bz;
        dx * dx + dz * dz <= HOLOGRAM_RADIUS_SQ
    })
}

fn spawn_icon_display(host: &mut dyn ServerHost, item_id: &str, pos: [f64; 3]) -> Option<u32> {
    let eid = host.summon(
        DIM_ISLANDS,
        "minecraft:item_display",
        pos,
        Compound::new(),
    )?;
    let ent = host.entity(eid)?;
    if let Some(disp) = host.display(ent) {
        disp.set_item_context(host, ItemDisplayContext::Fixed);
        if let Some(stack) = make_stack(&*host, item_id) {
            let _ = disp.set_item(host, Some(stack));
        }
        disp.set_billboard(host, Billboard::Vertical);
        disp.set_brightness(host, Some((15, 15)));
        disp.set_view_range(host, 0.34);
        disp.set_interpolation_duration(host, 0);
        disp.set_transformation(
            host,
            Transformation {
                translation: [0.0, 0.0, 0.0],
                left_rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [0.40, 0.40, 0.40],
                right_rotation: [0.0, 0.0, 0.0, 1.0],
            },
        );
    }
    Some(eid)
}

fn spawn_text_display(host: &mut dyn ServerHost, label: &str, pos: [f64; 3]) -> Option<u32> {
    spawn_text_display_in(host, DIM_ISLANDS, label, pos, 0.52, 150, 0.30)
}

fn spawn_text_display_in(
    host: &mut dyn ServerHost,
    dim: &str,
    label: &str,
    pos: [f64; 3],
    scale: f32,
    line_width: i32,
    view_range: f32,
) -> Option<u32> {
    let eid = host.summon(dim, "minecraft:text_display", pos, Compound::new())?;
    let ent = host.entity(eid)?;
    if let Some(disp) = host.display(ent) {
        let _ = disp.set_text(host, Text::literal(label.to_owned()));
        disp.set_billboard(host, Billboard::Center);
        disp.set_background(host, SWISS_GRAPHITE_BG);
        disp.set_default_background(host, false);
        disp.set_text_shadow(host, false);
        disp.set_alignment(host, TextAlignment::Center);
        disp.set_line_width(host, line_width);
        disp.set_brightness(host, Some((15, 15)));
        disp.set_view_range(host, view_range);
        disp.set_interpolation_duration(host, 0);
        disp.set_transformation(
            host,
            Transformation {
                translation: [0.0, 0.0, 0.0],
                left_rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [scale, scale, scale],
                right_rotation: [0.0, 0.0, 0.0, 1.0],
            },
        );
    }
    Some(eid)
}

/// Static + live floating `TextDisplay` hologram spec inside `DIM_HUB` (`Hub v1 Launch`).
#[derive(Clone, Debug, PartialEq)]
pub struct HubHologramSpec {
    pub key: &'static str,
    pub pos: [f64; 3],
    pub text: String,
    pub scale: f32,
    pub line_width: i32,
}

#[derive(Clone, Debug)]
struct LiveHubHologram {
    eid: Option<u32>,
    last_text: String,
    pos: [f64; 3],
}

/// Manages all Community Hub floating orientation holograms & Live Top-10 Podium displays.
/// Zero overhead when Hub is empty: discards every entity as soon as `hub_active == false`.
#[derive(Default)]
pub struct HubHologramManager {
    entries: HashMap<&'static str, LiveHubHologram>,
}

impl HubHologramManager {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn all_spawned(&self) -> bool {
        !self.entries.is_empty() && self.entries.values().all(|live| live.eid.is_some())
    }

    pub fn sync(
        &mut self,
        host: &mut dyn ServerHost,
        hub_active: bool,
        desired: Vec<HubHologramSpec>,
    ) {
        if !hub_active {
            if !self.entries.is_empty() {
                let keys: Vec<&'static str> = self.entries.keys().copied().collect();
                for k in keys {
                    if let Some(live) = self.entries.remove(k) {
                        discard(host, live.eid);
                    }
                }
            }
            return;
        }

        let mut keep: HashSet<&'static str> = HashSet::with_capacity(desired.len());
        for spec in desired {
            keep.insert(spec.key);
            if let Some(live) = self.entries.get_mut(spec.key) {
                let alive = live.eid.is_some_and(|eid| host.entity(eid).is_some());
                if !alive || live.last_text != spec.text {
                    if alive
                        && let Some(eid) = live.eid
                        && let Some(ent) = host.entity(eid)
                        && let Some(disp) = host.display(ent)
                    {
                        let _ = disp.set_text(host, Text::literal(spec.text.clone()));
                    } else {
                        discard(host, live.eid.take());
                        live.eid = spawn_text_display_in(
                            host,
                            DIM_HUB,
                            &spec.text,
                            spec.pos,
                            spec.scale,
                            spec.line_width,
                            1.0,
                        );
                    }
                    live.last_text = spec.text;
                    live.pos = spec.pos;
                }
            } else {
                let eid = spawn_text_display_in(
                    host,
                    DIM_HUB,
                    &spec.text,
                    spec.pos,
                    spec.scale,
                    spec.line_width,
                    1.0,
                );
                self.entries.insert(
                    spec.key,
                    LiveHubHologram {
                        eid,
                        last_text: spec.text,
                        pos: spec.pos,
                    },
                );
            }
        }

        let stale: Vec<&'static str> = self
            .entries
            .keys()
            .copied()
            .filter(|k| !keep.contains(k))
            .collect();
        for k in stale {
            if let Some(live) = self.entries.remove(k) {
                discard(host, live.eid);
            }
        }
    }
}

fn compact_power(power: f64) -> String {
    let p = power.max(0.0);
    if p >= 1_000_000.0 {
        format!("{:.1}M E", p / 1_000_000.0)
    } else if p >= 1_000.0 {
        format!("{:.1}k E", p / 1_000.0)
    } else {
        format!("{:.0} E", p)
    }
}

fn truncate_chars(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Formats the Live Top-10 Industrial Leaderboard hologram mounted above the North Podium.
pub fn format_hub_podium_hologram(rows: &[LeaderboardRow]) -> String {
    let mut lines = vec!["§6§lPODIUM INDUSTRIEL · TOP 10".to_owned()];
    if rows.is_empty() {
        lines.push("§7Aucune usine classée pour l'instant".to_owned());
        lines.push("§fLancez votre île avec §e/is §f!".to_owned());
        return lines.join("\n");
    }
    for (idx, row) in rows.iter().take(10).enumerate() {
        let rank = idx + 1;
        let medal = match rank {
            1 => "§6§l#1",
            2 => "§f§l#2",
            3 => "§c§l#3",
            _ => "§7#",
        };
        let rank_lbl = if rank <= 3 {
            medal.to_owned()
        } else {
            format!("{medal}{rank}")
        };
        let owner = truncate_chars(&row.owner_name, 14);
        let star_suffix = if row.star_forge_deliveries > 0 {
            format!(" §d★{}", row.star_forge_deliveries)
        } else {
            String::new()
        };
        lines.push(format!(
            "{rank_lbl} §f{owner} §8· §bT{} §8· §e{}{star_suffix}",
            row.core_tier,
            compact_power(row.power)
        ));
    }
    lines.join("\n")
}

/// Formats the floating nameplate above each physical #1 / #2 / #3 trophy plinth.
pub fn format_hub_podium_slot_label(rank: usize, row: Option<&LeaderboardRow>) -> String {
    let prefix = match rank {
        1 => "§6§l#1",
        2 => "§f§l#2",
        _ => "§c§l#3",
    };
    match row {
        Some(r) => format!(
            "{prefix} §f{}\n§bPalier {} §8· §e{}",
            truncate_chars(&r.owner_name, 16),
            r.core_tier,
            compact_power(r.power)
        ),
        None => format!("{prefix} §7Place libre"),
    }
}

/// Formats the live The Wilds portal hologram with remaining cycle countdown.
pub fn format_hub_wilds_hologram(reset_in_secs: u32) -> String {
    let hrs = reset_in_secs / 3600;
    let mins = (reset_in_secs % 3600) / 60;
    let secs = reset_in_secs % 60;
    let countdown = if hrs > 0 {
        format!("{hrs}h {:02}m", mins)
    } else {
        format!("{mins}m {:02}s", secs)
    };
    format!(
        "§b§lTHE WILDS §8· §f7 Biomes\n§7Récolte par joueur · PvP zones externes\n§eProchaine carte : {countdown}\n§fCliquez le Drop Pad ou tapez §b/wilds"
    )
}

/// Builds the complete set of crisp orientation & live telemetry holograms for Hub v1.
pub fn build_hub_holograms(rows: &[LeaderboardRow], wilds_reset_in_secs: u32) -> Vec<HubHologramSpec> {
    let oy = ISLAND_SURFACE_Y as f64;
    vec![
        HubHologramSpec {
            key: "hub_welcome",
            pos: [0.5, oy + 3.4, 0.5],
            text: "§6§lMINEFACTORY\n§fUsines T1→T15 · The Wilds · Co-op\n§e/is §8· §b/wilds §8· §a/coop §8· §9/discord".to_owned(),
            scale: 0.78,
            line_width: 240,
        },
        HubHologramSpec {
            key: "hub_podium_board",
            pos: [0.5, oy + 6.4, -11.4],
            text: format_hub_podium_hologram(rows),
            scale: 0.68,
            line_width: 280,
        },
        HubHologramSpec {
            key: "hub_podium_1",
            pos: [0.5, oy + 4.8, -9.5],
            text: format_hub_podium_slot_label(1, rows.first()),
            scale: 0.56,
            line_width: 180,
        },
        HubHologramSpec {
            key: "hub_podium_2",
            pos: [-2.5, oy + 3.8, -9.5],
            text: format_hub_podium_slot_label(2, rows.get(1)),
            scale: 0.52,
            line_width: 180,
        },
        HubHologramSpec {
            key: "hub_podium_3",
            pos: [3.5, oy + 3.8, -9.5],
            text: format_hub_podium_slot_label(3, rows.get(2)),
            scale: 0.52,
            line_width: 180,
        },
        HubHologramSpec {
            key: "hub_wilds_portal",
            pos: [0.5, oy + 5.7, 12.2],
            text: format_hub_wilds_hologram(wilds_reset_in_secs),
            scale: 0.66,
            line_width: 250,
        },
        HubHologramSpec {
            key: "hub_factory_station",
            pos: [-7.5, oy + 3.2, 0.5],
            text: "§e§lSTATION USINE\n§fTerminal Silos · Drop Pad · Établi [K]\n§7Accès direct à votre usine depuis le Hub".to_owned(),
            scale: 0.60,
            line_width: 230,
        },
        HubHologramSpec {
            key: "hub_community_pad",
            pos: [8.5, oy + 3.2, 0.5],
            text: "§a§lMON ÎLE & COMMUNAUTÉ\n§f/is §7Retourner sur votre île\n§7/visit · /trade · §9/discord".to_owned(),
            scale: 0.60,
            line_width: 230,
        },
    ]
}

fn make_stack(host: &dyn Host, item_id: &str) -> Option<ItemStack> {
    let ident = if let Some((ns, path)) = item_id.split_once(':') {
        Identifier::from_parts(ns, path).ok()?
    } else {
        Identifier::from_parts("minecraft", item_id).ok()?
    };
    let key = host.item_key(&ident)?;
    ItemStack::new(key, 1)
}

fn discard(host: &mut dyn ServerHost, eid: Option<u32>) {
    if let Some(id) = eid
        && let Some(ent) = host.entity(id)
    {
        let _: EntityRef = ent;
        let _ = ent.discard(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_row(name: &str, tier: u32, power: f64, forge: u32) -> LeaderboardRow {
        LeaderboardRow {
            island_id: format!("isl_{name}"),
            name: format!("Usine de {name}"),
            owner_uuid: "00000000-0000-0000-0000-000000000001".into(),
            owner_name: name.into(),
            core_tier: tier,
            star_forge_deliveries: forge,
            power,
            member_count: 1,
            allow_visitors: true,
            access_mode: horizon_baf2_proto::IslandAccessMode::Request,
            icon_item: horizon_baf2_proto::DEFAULT_ISLAND_ICON_ITEM.into(),
            tagline: String::new(),
            grid_x: 0,
            grid_z: 0,
        }
    }

    #[test]
    fn hub_podium_hologram_handles_empty_and_caps_at_top_10() {
        let empty = format_hub_podium_hologram(&[]);
        assert!(empty.contains("PODIUM INDUSTRIEL"));
        assert!(empty.contains("/is"));

        let rows: Vec<LeaderboardRow> = (1..=14)
            .map(|i| sample_row(&format!("Player{i}"), (i % 15) + 1, i as f64 * 1250.0, i / 4))
            .collect();
        let text = format_hub_podium_hologram(&rows);
        assert!(text.contains("#1"));
        assert!(text.contains("Player10"));
        assert!(!text.contains("Player11"), "Podium board must cap strictly at Top 10");
        assert!(text.contains("★"), "Star Forge deliveries should render medal star");
    }

    #[test]
    fn hub_podium_slot_labels_and_wilds_countdown_format_cleanly() {
        let r1 = sample_row("VeryLongFounderUsername", 15, 2_450_000.0, 9);
        let l1 = format_hub_podium_slot_label(1, Some(&r1));
        assert!(l1.contains("#1"));
        assert!(l1.contains("Palier 15"));
        assert!(l1.contains("2.5M E") || l1.contains("2.4M E"));
        assert!(format_hub_podium_slot_label(3, None).contains("Place libre"));

        let w_long = format_hub_wilds_hologram(7_380);
        assert!(w_long.contains("2h 03m"));
        assert!(w_long.contains("/wilds"));
        let w_short = format_hub_wilds_hologram(95);
        assert!(w_short.contains("1m 35s"));
    }

    #[test]
    fn hub_holograms_cover_all_wings_with_unique_keys_and_clear_spawn() {
        let specs = build_hub_holograms(&[sample_row("Lucas", 6, 42_000.0, 2)], 3_600);
        assert_eq!(specs.len(), 8);
        let keys: HashSet<&str> = specs.iter().map(|s| s.key).collect();
        assert_eq!(keys.len(), 8);
        // None of the floating holograms should sit right inside the player's spawn head at (0.5, 66.5, 4.5)
        for s in &specs {
            let dx = s.pos[0] - 0.5;
            let dz = s.pos[2] - 4.5;
            assert!(
                dx * dx + dz * dz >= 9.0,
                "Hologram {} is too close to Hub spawn: {:?}",
                s.key,
                s.pos
            );
        }
    }
}
