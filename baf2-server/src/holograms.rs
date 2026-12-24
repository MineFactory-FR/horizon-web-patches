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
use horizon_baf2_proto::DIM_ISLANDS;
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
    let eid = host.summon(
        DIM_ISLANDS,
        "minecraft:text_display",
        pos,
        Compound::new(),
    )?;
    let ent = host.entity(eid)?;
    if let Some(disp) = host.display(ent) {
        let _ = disp.set_text(host, Text::literal(label.to_owned()));
        disp.set_billboard(host, Billboard::Center);
        disp.set_background(host, SWISS_GRAPHITE_BG);
        disp.set_default_background(host, false);
        disp.set_text_shadow(host, false);
        disp.set_alignment(host, TextAlignment::Center);
        disp.set_line_width(host, 150);
        disp.set_brightness(host, Some((15, 15)));
        disp.set_view_range(host, 0.30);
        disp.set_interpolation_duration(host, 0);
        disp.set_transformation(
            host,
            Transformation {
                translation: [0.0, 0.0, 0.0],
                left_rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [0.52, 0.52, 0.52],
                right_rotation: [0.0, 0.0, 0.0, 1.0],
            },
        );
    }
    Some(eid)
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
