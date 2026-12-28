//! Native 20 Hz synchronized 3D machine animations & live workpieces (`baf2:press`, `baf2:wire_mill`,
//! `baf2:crusher`) driven directly from real recipe progress (`0` idle entities, `0` packets at rest).
//!
//! - **`baf2:press`**: Displays the live ingot sliding onto the steel anvil (`Y = 0.255`, matching
//!   exact belt height), drives a native `minecraft:block_display` hydraulic die head downward onto
//!   the ingot during the impact stroke (`phase 0.42..0.72`), transforms the workpiece from ingot
//!   to plate (`iron_plate` / `gold_plate` / `graphite`) right at bottom dead center (`phase 0.62`),
//!   retracts the head, and slides the finished plate cleanly toward the exit belt/loader.
//! - **`baf2:wire_mill`**: Displays the copper ingot drawing into rotating `copper_wire` on the open
//!   deck between the two copper spools, gliding out at recipe completion.
//! - **`baf2:crusher`**: Displays the input ore/stone sinking and crushing inside the top hopper
//!   jaws before transforming into crushed grit/cobblestone.

use crate::belts::facing_delta;
use crate::island_store::SlotCoord;
use horizon_baf2_proto::MachineActivity as Activity;
use mod_api::{
    Compound, EntityRef, Host, Identifier, ItemDisplayContext, ItemStack, LevelRef, ServerHost,
    Transformation,
};
use std::collections::{HashMap, HashSet};

/// Entity tag attached to every machine animation display (`item_display` & `block_display`).
pub const MACHINE_ANIM_TAG: &str = "baf2_machine_anim";
/// Only spawn/update 3D machine animation displays within 40 blocks of a player.
const ANIM_RADIUS_SQ: f64 = 40.0 * 40.0;
const PRESS_RAM_RAISED_Y: f32 = 0.315;
const PRESS_RAM_BOTTOM_Y: f32 = 0.240;
const PRESS_RAM_HEIGHT: f32 = 0.120;

#[derive(Clone, Debug)]
pub struct MachineAnimInput<'a> {
    pub pos: [i32; 3],
    pub block_id: &'a str,
    pub block_facing: &'a str,
    pub flow_facing: &'a str,
    pub activity: Activity,
    pub phase: f32,
    pub input_item: Option<&'a str>,
    pub output_item: Option<&'a str>,
}

#[derive(Default)]
struct MachineAnimSlot {
    workpiece_id: Option<u32>,
    ram_id: Option<u32>,
    shown_item: String,
    last_workpiece: Option<([f64; 3], f32, f32)>,
    last_ram_pos: Option<[f64; 3]>,
}

#[derive(Default)]
pub struct MachineAnimController {
    slots: HashMap<[i32; 3], MachineAnimSlot>,
}

impl MachineAnimController {
    /// Discards all animation entities belonging to `pos` (when broken, relocated, or idle).
    pub fn remove(&mut self, host: &mut dyn ServerHost, pos: [i32; 3]) {
        if let Some(slot) = self.slots.remove(&pos) {
            discard_entity(host, slot.workpiece_id);
            discard_entity(host, slot.ram_id);
        }
    }

    /// Discards all animation entities inside `slot` (called on island unload).
    pub fn clear_slot(&mut self, host: &mut dyn ServerHost, slot: SlotCoord) {
        let positions: Vec<[i32; 3]> = self
            .slots
            .keys()
            .copied()
            .filter(|&p| slot.contains_xz(p))
            .collect();
        for pos in positions {
            self.remove(host, pos);
        }
    }

    /// Discards all tracked animation entities across the controller.
    pub fn clear_all(&mut self, host: &mut dyn ServerHost) {
        let positions: Vec<[i32; 3]> = self.slots.keys().copied().collect();
        for pos in positions {
            self.remove(host, pos);
        }
    }

    /// Synchronizes all active animated machines for the current 20 Hz tick in `dim`.
    /// Any previously tracked machine absent from `active` (idle, out of range, or broken)
    /// is immediately cleaned up (`0` idle entities).
    pub fn sync_dim(
        &mut self,
        host: &mut dyn ServerHost,
        _level: LevelRef,
        dim: &str,
        players: &[[f64; 3]],
        active: &[MachineAnimInput<'_>],
    ) {
        let mut keep: HashSet<[i32; 3]> = HashSet::with_capacity(active.len());
        for m in active {
            if !is_animated_machine(m.block_id) || !is_near_any_player(m.pos, players) {
                continue;
            }
            let Some((item_id, wp_pos, wp_yaw, wp_scale, ram_y)) = evaluate_pose(m) else {
                continue;
            };
            keep.insert(m.pos);
            let slot = self.slots.entry(m.pos).or_default();

            // 1. Live workpiece `minecraft:item_display`
            let mut need_transform = false;
            let wp_ent = slot.workpiece_id.and_then(|eid| host.entity(eid));
            if let Some(ent) = wp_ent {
                if slot.shown_item != item_id
                    && let Some(disp) = host.display(ent)
                    && let Some(stack) = make_stack(host, item_id)
                {
                    let _ = disp.set_item(host, Some(stack));
                    slot.shown_item = item_id.to_owned();
                }
                if slot.last_workpiece.map(|w| w.0) != Some(wp_pos) {
                    ent.teleport_to(host, wp_pos, None);
                }
                if slot
                    .last_workpiece
                    .is_none_or(|(_, y, s)| (y - wp_yaw).abs() > 1e-3 || (s - wp_scale).abs() > 1e-3)
                {
                    need_transform = true;
                }
                if need_transform
                    && let Some(disp) = host.display(ent)
                {
                    disp.set_transformation(host, flat_item_transform(wp_yaw, wp_scale));
                }
            } else {
                slot.workpiece_id =
                    spawn_workpiece_display(host, dim, item_id, wp_pos, wp_yaw, wp_scale);
                slot.shown_item = item_id.to_owned();
            }
            slot.last_workpiece = Some((wp_pos, wp_yaw, wp_scale));

            // 2. Live 3D hydraulic Press die head (`minecraft:block_display`)
            if let Some(ry) = ram_y {
                let (sx, sz) = match m.block_facing {
                    "east" | "west" => (0.58f32, 0.48f32),
                    _ => (0.48f32, 0.58f32),
                };
                let ram_pos = [
                    m.pos[0] as f64 + 0.5 - f64::from(sx) * 0.5,
                    m.pos[1] as f64 + f64::from(ry),
                    m.pos[2] as f64 + 0.5 - f64::from(sz) * 0.5,
                ];
                if let Some(ent) = slot.ram_id.and_then(|eid| host.entity(eid)) {
                    if slot.last_ram_pos != Some(ram_pos) {
                        ent.teleport_to(host, ram_pos, None);
                    }
                } else {
                    slot.ram_id = spawn_press_ram_display(host, dim, ram_pos, [sx, PRESS_RAM_HEIGHT, sz]);
                }
                slot.last_ram_pos = Some(ram_pos);
            } else if let Some(eid) = slot.ram_id.take() {
                discard_entity(host, Some(eid));
                slot.last_ram_pos = None;
            }
        }

        let stale: Vec<[i32; 3]> = self
            .slots
            .keys()
            .copied()
            .filter(|p| !keep.contains(p))
            .collect();
        for pos in stale {
            self.remove(host, pos);
        }
    }
}

pub fn is_animated_machine(block_id: &str) -> bool {
    matches!(block_id, "baf2:press" | "baf2:wire_mill" | "baf2:crusher")
}

/// Computes exact 20 Hz recipe phase `[0.0 .. 1.0)` aligned to the 10-tick processor checkpoint
/// so the animation stroke finishes on the exact tick the output exits onto the downstream belt!
pub fn cycle_phase(progress: u32, op_ticks: u32, step_per_10: u32, sub_tick: u32) -> f32 {
    let step = step_per_10.max(1);
    let sub = sub_tick.min(9);
    if op_ticks <= step {
        return (sub as f32 / 10.0).clamp(0.0, 0.99);
    }
    let windows = op_ticks.saturating_sub(step).div_ceil(step).max(1);
    let total_ticks = windows * 10;
    let done_windows = progress.saturating_sub(step) / step;
    let elapsed = done_windows.saturating_mul(10).saturating_add(sub);
    (elapsed as f32 / total_ticks as f32).clamp(0.0, 0.99)
}

/// Hydraulic Press ram Y height (`0.315` raised inside head, `0.240` slammed onto anvil).
pub fn press_ram_y(phase: f32) -> f32 {
    let p = phase.clamp(0.0, 1.0);
    if p < 0.42 {
        PRESS_RAM_RAISED_Y
    } else if p < 0.60 {
        let t = (p - 0.42) / 0.18;
        // Heavy cubic ease-in for hydraulic impact punch!
        let ease = t * t * t;
        PRESS_RAM_RAISED_Y + (PRESS_RAM_BOTTOM_Y - PRESS_RAM_RAISED_Y) * ease
    } else if p < 0.72 {
        PRESS_RAM_BOTTOM_Y
    } else if p < 0.84 {
        let t = (p - 0.72) / 0.12;
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        PRESS_RAM_BOTTOM_Y + (PRESS_RAM_RAISED_Y - PRESS_RAM_BOTTOM_Y) * ease
    } else {
        PRESS_RAM_RAISED_Y
    }
}

/// Evaluates `(item_id, world_pos, yaw_rad, scale, optional_press_ram_y)` for one animated machine.
fn evaluate_pose<'a>(
    m: &MachineAnimInput<'a>,
) -> Option<(&'a str, [f64; 3], f32, f32, Option<f32>)> {
    let [dx, _, dz] = facing_delta(m.flow_facing);
    let base_yaw = facing_yaw_rad(m.flow_facing);
    let cx = m.pos[0] as f64 + 0.5;
    let cy = m.pos[1] as f64;
    let cz = m.pos[2] as f64 + 0.5;

    if m.activity == Activity::OutputFull {
        // Show the finished item waiting visibly inside the Press/Wire Mill until the exit belt clears!
        let out = m.output_item?;
        return match m.block_id {
            "baf2:press" => Some((
                out,
                [cx + dx as f64 * 0.16, cy + 0.255, cz + dz as f64 * 0.16],
                base_yaw,
                0.38,
                Some(PRESS_RAM_RAISED_Y),
            )),
            "baf2:wire_mill" => Some((
                out,
                [cx + dx as f64 * 0.16, cy + 0.345, cz + dz as f64 * 0.16],
                base_yaw,
                0.36,
                None,
            )),
            _ => None,
        };
    }

    if m.activity != Activity::Running {
        return None;
    }

    let p = m.phase.clamp(0.0, 1.0);
    match m.block_id {
        "baf2:press" => {
            let stamped = p >= 0.62;
            let item = if stamped {
                m.output_item.or(m.input_item)?
            } else {
                m.input_item.or(m.output_item)?
            };
            // Slide in from belt (-0.36 -> 0.00), hold under die, slide out toward exit (0.00 -> +0.42)
            let along = if p < 0.24 {
                -0.36 + (p / 0.24) * 0.36
            } else if p < 0.84 {
                0.0
            } else {
                ((p - 0.84) / 0.16) * 0.42
            };
            let pos = [
                cx + dx as f64 * f64::from(along),
                cy + 0.255,
                cz + dz as f64 * f64::from(along),
            ];
            let scale = if stamped { 0.40 } else { 0.38 };
            Some((item, pos, base_yaw, scale, Some(press_ram_y(p))))
        }
        "baf2:wire_mill" => {
            let drawn = p >= 0.60;
            let item = if drawn {
                m.output_item.or(m.input_item)?
            } else {
                m.input_item.or(m.output_item)?
            };
            let along = if p < 0.20 {
                -0.34 + (p / 0.20) * 0.34
            } else if p < 0.82 {
                0.0
            } else {
                ((p - 0.82) / 0.18) * 0.40
            };
            let spin = if (0.20..0.82).contains(&p) {
                (p - 0.20) * std::f32::consts::TAU * 2.0
            } else {
                0.0
            };
            let pos = [
                cx + dx as f64 * f64::from(along),
                cy + 0.345,
                cz + dz as f64 * f64::from(along),
            ];
            Some((item, pos, base_yaw + spin, 0.36, None))
        }
        "baf2:crusher" => {
            let crushed = p >= 0.72;
            let item = if crushed {
                m.output_item.or(m.input_item)?
            } else {
                m.input_item.or(m.output_item)?
            };
            let y_off = 0.74 - p * 0.22;
            let wobble = (p * std::f32::consts::TAU * 5.0).sin() * 0.035;
            let scale = (0.40 - p * 0.12).max(0.24);
            let pos = [
                cx + f64::from(wobble) * dz.unsigned_abs().max(1) as f64,
                cy + f64::from(y_off),
                cz + f64::from(wobble) * dx.unsigned_abs().max(1) as f64,
            ];
            Some((item, pos, base_yaw + p * 1.4, scale, None))
        }
        _ => None,
    }
}

fn facing_yaw_rad(facing: &str) -> f32 {
    match facing {
        "south" => 0.0,
        "west" => std::f32::consts::FRAC_PI_2,
        "north" => std::f32::consts::PI,
        _ => -std::f32::consts::FRAC_PI_2,
    }
}

fn flat_item_transform(yaw_rad: f32, size: f32) -> Transformation {
    let (sy, cy) = (yaw_rad * 0.5).sin_cos();
    let (sx, cx) = (std::f32::consts::FRAC_PI_4).sin_cos();
    let left_rotation = [cy * sx, sy * cx, -sy * sx, cy * cx];
    Transformation {
        translation: [0.0, 0.0, 0.0],
        left_rotation,
        scale: [size; 3],
        right_rotation: [0.0, 0.0, 0.0, 1.0],
    }
}

fn spawn_workpiece_display(
    host: &mut dyn ServerHost,
    dim: &str,
    item_id: &str,
    pos: [f64; 3],
    yaw_rad: f32,
    size: f32,
) -> Option<u32> {
    let eid = host.summon(dim, "minecraft:item_display", pos, Compound::new())?;
    let ent = host.entity(eid)?;
    let _ = ent.add_tag(host, MACHINE_ANIM_TAG);
    if let Some(disp) = host.display(ent) {
        disp.set_item_context(host, ItemDisplayContext::Fixed);
        if let Some(stack) = make_stack(host, item_id) {
            let _ = disp.set_item(host, Some(stack));
        }
        disp.set_interpolation_duration(host, 0);
        disp.set_transformation(host, flat_item_transform(yaw_rad, size));
        disp.set_view_range(host, 0.45);
        disp.set_teleport_duration(host, 2);
    }
    Some(eid)
}

fn spawn_press_ram_display(
    host: &mut dyn ServerHost,
    dim: &str,
    pos: [f64; 3],
    scale: [f32; 3],
) -> Option<u32> {
    let state = host
        .block_state_id("minecraft:polished_deepslate")
        .or_else(|| host.block_state_id("minecraft:iron_block"))?;
    let eid = host.summon(dim, "minecraft:block_display", pos, Compound::new())?;
    let ent = host.entity(eid)?;
    let _ = ent.add_tag(host, MACHINE_ANIM_TAG);
    if let Some(disp) = host.display(ent) {
        disp.set_block_state(host, state);
        disp.set_interpolation_duration(host, 0);
        disp.set_transformation(
            host,
            Transformation {
                translation: [0.0, 0.0, 0.0],
                left_rotation: [0.0, 0.0, 0.0, 1.0],
                scale,
                right_rotation: [0.0, 0.0, 0.0, 1.0],
            },
        );
        disp.set_view_range(host, 0.45);
        disp.set_teleport_duration(host, 2);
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

fn discard_entity(host: &mut dyn ServerHost, eid: Option<u32>) {
    if let Some(id) = eid
        && let Some(ent) = host.entity(id)
    {
        let _: EntityRef = ent;
        let _ = ent.discard(host);
    }
}

fn is_near_any_player(pos: [i32; 3], players: &[[f64; 3]]) -> bool {
    let bx = pos[0] as f64 + 0.5;
    let bz = pos[2] as f64 + 0.5;
    players.iter().any(|p| {
        let dx = p[0] - bx;
        let dz = p[2] - bz;
        dx * dx + dz * dz <= ANIM_RADIUS_SQ
    })
}

/// A stopped tool shows what is on the tray, never a forecast of the next cycle.
pub(crate) fn display_product(
    activity: horizon_baf2_proto::MachineActivity,
    recipe: Option<&str>,
    stock: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if activity == horizon_baf2_proto::MachineActivity::Running
        && let Some(product) = recipe
    {
        return Some(product.to_owned());
    }
    stock()
}

#[cfg(test)]
mod tests {
    #[test]
    fn stopped_machine_displays_the_tray_even_with_the_next_recipe_loaded() {
        use horizon_baf2_proto::MachineActivity as A;
        for state in [A::OutputFull, A::Idle, A::NoPower, A::NoInput, A::Paused] {
            assert_eq!(
                super::display_product(state, Some("iron"), || Some("copper".into())).as_deref(),
                Some("copper")
            );
            assert!(super::display_product(state, Some("iron"), || None).is_none());
        }
        assert_eq!(
            super::display_product(A::Running, Some("iron"), || panic!()).as_deref(),
            Some("iron")
        );
    }

    use super::*;

    #[test]
    fn press_stroke_hits_anvil_and_transforms_ingot_into_plate_in_sync_with_cycle() {
        assert!((press_ram_y(0.0) - PRESS_RAM_RAISED_Y).abs() < 1e-4);
        assert!((press_ram_y(0.40) - PRESS_RAM_RAISED_Y).abs() < 1e-4);
        assert!(press_ram_y(0.55) < PRESS_RAM_RAISED_Y && press_ram_y(0.55) > PRESS_RAM_BOTTOM_Y);
        assert!((press_ram_y(0.62) - PRESS_RAM_BOTTOM_Y).abs() < 1e-4);
        assert!((press_ram_y(0.90) - PRESS_RAM_RAISED_Y).abs() < 1e-4);

        let before = evaluate_pose(&MachineAnimInput {
            pos: [0, 65, 0],
            block_id: "baf2:press",
            block_facing: "north",
            flow_facing: "east",
            activity: Activity::Running,
            phase: 0.45,
            input_item: Some("minecraft:iron_ingot"),
            output_item: Some("baf2:iron_plate"),
        })
        .unwrap();
        assert_eq!(before.0, "minecraft:iron_ingot");

        let after = evaluate_pose(&MachineAnimInput {
            pos: [0, 65, 0],
            block_id: "baf2:press",
            block_facing: "north",
            flow_facing: "east",
            activity: Activity::Running,
            phase: 0.65,
            input_item: Some("minecraft:iron_ingot"),
            output_item: Some("baf2:iron_plate"),
        })
        .unwrap();
        assert_eq!(after.0, "baf2:iron_plate");
        assert!((after.4.unwrap() - PRESS_RAM_BOTTOM_Y).abs() < 1e-4);

        let exiting = evaluate_pose(&MachineAnimInput {
            pos: [0, 65, 0],
            block_id: "baf2:press",
            block_facing: "north",
            flow_facing: "east",
            activity: Activity::Running,
            phase: 0.95,
            input_item: Some("minecraft:iron_ingot"),
            output_item: Some("baf2:iron_plate"),
        })
        .unwrap();
        assert_eq!(exiting.0, "baf2:iron_plate");
        assert!(exiting.1[0] > 0.75, "plate should glide toward east exit face");
    }

    #[test]
    fn cycle_phase_increases_monotonically_from_0_to_1_across_all_coupler_tiers() {
        for (op_ticks, step) in [(60u32, 10u32), (60, 20), (60, 40), (60, 80), (40, 20)] {
            let windows = op_ticks.saturating_sub(step).div_ceil(step).max(1);
            let mut prev = -1.0f32;
            for w in 0..windows {
                let prog = (w + 1) * step;
                for sub in 0..10 {
                    let ph = cycle_phase(prog, op_ticks, step, sub);
                    assert!(ph >= prev - 1e-5, "phase decreased for ({op_ticks},{step}): {prev} -> {ph}");
                    prev = ph;
                }
            }
            assert!(prev >= 0.85, "phase should reach near 1.0 before completion ({prev})");
        }
    }
}
