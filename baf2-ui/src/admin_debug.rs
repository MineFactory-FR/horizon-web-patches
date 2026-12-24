//! Staff Custom F3 Debug Entries (`baf2_ui:*`) & Toggleable 3D Wireframe Overlays (`ADR-0018`, Lot F).
//!
//! Security Invariant:
//! - `fill_debug_lines` emits Staff telemetry ONLY when `st.hud.staff.is_some()`.
//!   Regular players (`staff: None`) receive zero admin/perf/quarantine lines even with F3 enabled.
//! - 3D debug overlays (`192×192` cell bounds, Wilds PvP border, `34`/`56` culling ranges) render
//!   ONLY when `StaffHudState.debug_overlay_mask != 0`.

use crate::ClientUiState;
use horizon_baf2_proto::{
    DEBUG_OVERLAY_CELL_BOUNDS, DEBUG_OVERLAY_CULL_RANGES, DEBUG_OVERLAY_WILDS_PVP, HudSync,
    ISLAND_CELL_MAX_OFFSET, ISLAND_CELL_MIN_OFFSET, ISLAND_CELL_SIZE,
};
use mod_api::{
    DebugEntry, DebugEntryLinesEvent, DebugGroup, RegisterDebugEntriesEvent, RenderLevelStage,
    RenderLevelStageEvent, WorldDepth, WorldLine,
};
use std::sync::Mutex;

pub const F3_SERVER_PERF: &str = "baf2_ui:server_perf";
pub const F3_ISLAND_SLOT: &str = "baf2_ui:island_slot";
pub const F3_NETWORK_POWER: &str = "baf2_ui:network_power";
pub const F3_WILDS_ZONE: &str = "baf2_ui:wilds_zone";

/// Registers the 4 custom Minefactory F3 debug entries under the `baf2_ui` mod namespace.
pub fn register_debug_entries(event: &mut RegisterDebugEntriesEvent<'_>) {
    event.entries.extend([
        DebugEntry {
            id: F3_SERVER_PERF.to_owned(),
            group: DebugGroup::Memory,
        },
        DebugEntry {
            id: F3_ISLAND_SLOT.to_owned(),
            group: DebugGroup::Position,
        },
        DebugEntry {
            id: F3_NETWORK_POWER.to_owned(),
            group: DebugGroup::LookingAtBlock,
        },
        DebugEntry {
            id: F3_WILDS_ZONE.to_owned(),
            group: DebugGroup::ChunkGeneration,
        },
    ]);
}

/// Populates lines for an enabled F3 entry when the player holds an active Staff session.
pub fn fill_debug_lines(state: &Mutex<ClientUiState>, event: &mut DebugEntryLinesEvent<'_>) {
    let Ok(st) = state.lock() else {
        return;
    };
    if !st.has_sync {
        return;
    }
    let built = build_debug_lines_for_hud(&st.hud, event.id);
    event.lines.extend(built);
}

pub fn build_debug_lines_for_hud(hud: &HudSync, entry_id: &str) -> Vec<String> {
    let Some(ref staff) = hud.staff else {
        return Vec::new();
    };
    match entry_id {
        F3_SERVER_PERF => vec![
            format!(
                "§6[MF Perf]§r TPS: {:.1} · Tick: {:.2}ms · MaxIle: {:.2}ms",
                staff.server_tps, staff.tick_ms_avg, staff.island_tick_ms
            ),
            format!(
                "§6[MF Shard]§r Joueurs: {} · Iles: {} · Quarantaine: {} · Reports: {} · Lab: {}",
                staff.online_players,
                staff.active_islands,
                staff.quarantined_islands,
                staff.open_reports,
                if staff.lab_open { "ON" } else { "OFF" }
            ),
        ],
        F3_ISLAND_SLOT => vec![
            format!(
                "§b[MF Map]§r {} · Tier {} ({}x{}) · Role: {}",
                hud.current_map,
                hud.core_tier,
                hud.island_size,
                hud.island_size,
                staff.role.as_str()
            ),
            format!(
                "§b[MF Staff]§r mode={} vanish={} god={} edit_ov={}s lab={}",
                staff.staff_mode,
                staff.vanished,
                staff.god_mode,
                staff.edit_override_secs,
                staff.in_admin_lab
            ),
        ],
        F3_NETWORK_POWER => vec![format!(
            "§e[MF Power]§r {:.0}/{:.0} W ({:+.0} W/s) · Machines: {}/{} · Belts: {}/{}",
            hud.island_power,
            hud.island_power_cap,
            hud.island_power_net,
            hud.machine_count,
            hud.machine_cap,
            hud.belt_count,
            hud.belt_cap,
        )],
        F3_WILDS_ZONE => {
            if let Some(ref wh) = hud.wilds_hud {
                vec![format!(
                    "§a[MF Wilds]§r Biome: {} · PvP: {} · Reset: {}s · CombatTag: {}s",
                    wh.biome_name, wh.pvp_enabled, wh.reset_in_secs, hud.pvp_combat_secs
                )]
            } else {
                vec![format!(
                    "§a[MF Wilds]§r Hors Wilds · CombatTag: {}s",
                    hud.pvp_combat_secs
                )]
            }
        }
        _ => Vec::new(),
    }
}

/// Computes the exact chunk-aligned `[min_x, max_x, min_z, max_z]` of the `192×192` island cell containing `(cx, cz)`.
pub fn cell_bounds_for_pos(cx: f64, cz: f64) -> [f64; 4] {
    let bx = cx.floor() as i32;
    let bz = cz.floor() as i32;
    let sx = (bx - ISLAND_CELL_MIN_OFFSET).div_euclid(ISLAND_CELL_SIZE);
    let sz = (bz - ISLAND_CELL_MIN_OFFSET).div_euclid(ISLAND_CELL_SIZE);
    let anchor_x = sx * ISLAND_CELL_SIZE;
    let anchor_z = sz * ISLAND_CELL_SIZE;
    [
        (anchor_x + ISLAND_CELL_MIN_OFFSET) as f64,
        (anchor_x + ISLAND_CELL_MAX_OFFSET + 1) as f64,
        (anchor_z + ISLAND_CELL_MIN_OFFSET) as f64,
        (anchor_z + ISLAND_CELL_MAX_OFFSET + 1) as f64,
    ]
}

/// Collects 3D wireframe lines for all active Staff debug overlay bits.
pub fn collect_debug_3d_lines(cam: [f64; 3], mask: u8, current_map: &str) -> Vec<WorldLine> {
    if mask == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let base_y = cam[1].clamp(36.0, 128.0);

    // 1. Flush `192×192` island cell boundaries (cyan)
    if (mask & DEBUG_OVERLAY_CELL_BOUNDS) != 0 {
        let [min_x, max_x, min_z, max_z] = cell_bounds_for_pos(cam[0], cam[2]);
        let col = 0xCC22D3EE;
        for &y in &[64.05, 96.05] {
            push_rect_loop(&mut lines, min_x, max_x, min_z, max_z, y, col, 2.0);
        }
        for &(x, z) in &[(min_x, min_z), (max_x, min_z), (max_x, max_z), (min_x, max_z)] {
            lines.push(WorldLine::new([x, 36.0, z], [x, 128.0, z], col, 2.0, WorldDepth::Tested));
        }
    }

    // 2. Wilds biome/PvP rings (`R = 175` inner safe, `R = 435` outer PvP border) or
    //    Admin Lab Zone 3 Arena box (`[240..=272, -16..=16]`), gated strictly to matching dimensions.
    if (mask & DEBUG_OVERLAY_WILDS_PVP) != 0 {
        if current_map == "wilds" {
            push_circle(&mut lines, 0.0, 0.0, 175.0, base_y, 48, 0x9922C55E, 1.8);
            push_circle(&mut lines, 0.0, 0.0, 435.0, base_y, 64, 0xEEEF4444, 2.4);
        } else if current_map == "admin_lab" {
            push_rect_loop(&mut lines, 240.0, 273.0, -16.0, 17.0, 65.1, 0xEEEF4444, 2.4);
        }
    }

    // 3. Machine/belt (`56`) and hologram (`34`) culling radii around camera
    if (mask & DEBUG_OVERLAY_CULL_RANGES) != 0 {
        push_circle(&mut lines, cam[0], cam[2], 34.0, base_y - 0.5, 40, 0xCCF59E0B, 1.8);
        push_circle(&mut lines, cam[0], cam[2], 56.0, base_y - 0.5, 48, 0xCC22C55E, 1.8);
    }

    lines
}

/// Renders active Staff 3D debug overlays during `RenderLevelStage::AfterTranslucentBlocks`.
pub fn render_staff_debug_3d(
    event: &mut RenderLevelStageEvent<'_>,
    debug_mask: u8,
    current_map: &str,
) {
    if debug_mask == 0 || event.stage != RenderLevelStage::AfterTranslucentBlocks {
        return;
    }
    let lines = collect_debug_3d_lines(event.view.camera, debug_mask, current_map);
    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
}

fn push_rect_loop(
    lines: &mut Vec<WorldLine>,
    min_x: f64,
    max_x: f64,
    min_z: f64,
    max_z: f64,
    y: f64,
    col: u32,
    width: f32,
) {
    lines.push(WorldLine::new([min_x, y, min_z], [max_x, y, min_z], col, width, WorldDepth::Tested));
    lines.push(WorldLine::new([max_x, y, min_z], [max_x, y, max_z], col, width, WorldDepth::Tested));
    lines.push(WorldLine::new([max_x, y, max_z], [min_x, y, max_z], col, width, WorldDepth::Tested));
    lines.push(WorldLine::new([min_x, y, max_z], [min_x, y, min_z], col, width, WorldDepth::Tested));
}

fn push_circle(
    lines: &mut Vec<WorldLine>,
    cx: f64,
    cz: f64,
    radius: f64,
    y: f64,
    segments: usize,
    col: u32,
    width: f32,
) {
    let step = std::f64::consts::TAU / (segments as f64);
    for i in 0..segments {
        let a0 = (i as f64) * step;
        let a1 = ((i + 1) as f64) * step;
        let p0 = [cx + radius * a0.cos(), y, cz + radius * a0.sin()];
        let p1 = [cx + radius * a1.cos(), y, cz + radius * a1.sin()];
        lines.push(WorldLine::new(p0, p1, col, width, WorldDepth::Tested));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_baf2_proto::{StaffHudState, StaffRole};

    #[test]
    fn debug_lines_stay_empty_for_non_staff_and_populate_for_staff() {
        let mut hud = HudSync::default();
        // DA-16 stealth invariant: zero debug lines for regular players across all 4 entries,
        // and no registered F3+F6 entry ID exposes "admin" or "staff" terminology.
        for id in [F3_SERVER_PERF, F3_ISLAND_SLOT, F3_NETWORK_POWER, F3_WILDS_ZONE] {
            assert!(build_debug_lines_for_hud(&hud, id).is_empty(), "{id} leaked to non-staff");
            let low = id.to_ascii_lowercase();
            assert!(!low.contains("admin") && !low.contains("staff"), "{id} must stay stealthy");
        }

        hud.staff = Some(StaffHudState {
            role: StaffRole::Admin,
            server_tps: 19.9,
            tick_ms_avg: 3.4,
            online_players: 7,
            active_islands: 4,
            ..Default::default()
        });
        let perf = build_debug_lines_for_hud(&hud, F3_SERVER_PERF);
        assert_eq!(perf.len(), 2);
        assert!(perf[0].contains("19.9"));
        assert!(perf[1].contains("Joueurs: 7"));
    }

    #[test]
    fn cell_bounds_and_3d_layers_generate_exact_finite_geometry() {
        let b = cell_bounds_for_pos(12.0, -5.0);
        assert_eq!(b, [-96.0, 96.0, -96.0, 96.0]);
        let b2 = cell_bounds_for_pos(96.0, 0.0);
        assert_eq!(b2, [96.0, 288.0, -96.0, 96.0]);

        let all_mask = DEBUG_OVERLAY_CELL_BOUNDS | DEBUG_OVERLAY_WILDS_PVP | DEBUG_OVERLAY_CULL_RANGES;
        let lines = collect_debug_3d_lines([0.0, 66.0, 0.0], all_mask, "islands");
        assert!(lines.len() >= 100);
        // PvP/Arena wireframe stays strictly gated to `wilds` and `admin_lab` (never leaks onto islands!)
        assert!(collect_debug_3d_lines([0.0, 66.0, 0.0], DEBUG_OVERLAY_WILDS_PVP, "islands").is_empty());
        assert_eq!(
            collect_debug_3d_lines([256.0, 66.0, 0.0], DEBUG_OVERLAY_WILDS_PVP, "admin_lab").len(),
            4
        );
        assert_eq!(
            collect_debug_3d_lines([0.0, 66.0, 0.0], DEBUG_OVERLAY_WILDS_PVP, "wilds").len(),
            48 + 64
        );
        assert!(collect_debug_3d_lines([0.0, 66.0, 0.0], 0, "islands").is_empty());
    }
}
