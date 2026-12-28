//! Minefactory — Vertical Native Minecraft `BlockEntity` Container Machines (`176×196` + `150×196` Drawer).
//!
//! Covers ALL 21 slot-bearing machines across the 7 native Horizon `MenuPart` layouts:
//! - Main Left Panel (`176×196`, authentic `#C6C6C6` Minecraft stone frame):
//!   - Machine block icon + `#404040` shadowless title + drawer toggle (`«`/`»`) + subtle stone `[×]`
//!   - Recessed `#141824` vertical Power & Water/Cryo gauges on the left
//!   - Native `#8B8B8B` recessed 3D slots with 2D ghost item guides & green/red electrified Coupler `FUEL` slot + yellow lightning bolt
//!   - Authentic Minecraft furnace flame (`lit_progress`) & animated progress arrow (`burn_progress`)
//!   - Clickable Coupler Upgrade pill (`+ Coupler` or installed Coupler badge)
//!   - Recessed dark telemetry status strip + shadowless `Inventory` label + aligned 3×9 + 1×9 native player inventory (`inv=(8, 112)`)
//! - Attached Collapsible Right Stone Drawer (`150×196`, open by default):
//!   - Scrollable Recipes accordion (`[!]` quest highlight + click-to-preview ghosts), Assembler `"Can make (30)"` picker,
//!     Synthesizer 6×6 Plant Grid, or Mob Farm Keep/Void Drop Filter
//!   - Compact Island Power / Water / Cryo mini-telemetry bar + native stone `Details` buttons.

use crate::{
    BX_CRYO, BX_CYAN, BX_DANGER_RED, BX_DRAIN_ORANGE, BX_GOLD, BX_SAFE_GREEN, BX_SLIDER_BLUE,
    BX_SURPLUS_GREEN, BX_TEXT_MUTED, ButtonAction, BxButtonStyle, ClientUiState, HitButton,
    MC_AMBER_DARK, MC_BG, MC_BG_INSET, MC_BG_LIGHT, MC_BLUE_DARK, MC_CYAN_DARK, MC_GREEN_DARK,
    MC_RED_DARK, MC_SLOT_BG, MC_SLOT_HI, MC_SLOT_LO, MC_TEXT_DARK, MC_TEXT_SUB, draw_bx_bar,
    draw_bx_button, draw_bx_close_btn, draw_dashed_outline, draw_item_id, draw_mc_divider,
    draw_mc_furnace_arrow, draw_mc_furnace_flame, draw_mc_monitor, draw_mc_panel_inset,
    draw_mc_slot, draw_mc_stone_card, draw_mc_window, draw_rect_outline, draw_scaled_text,
    draw_scrollbar, fit_scaled_ellipsis, point_in, scaled_text_width, truncate_str,
};
use crate::i18n::tr;
use horizon_baf2_proto::{
    ASSEMBLER_TARGETS, BENCH_RECIPES, BlockSnapshot, MENU_ASSEMBLER_7, MENU_BURNER_5, MENU_DRILL_3,
    MENU_DRILL_BURNER_4, MENU_ELEC_4, MENU_GEN_1, MENU_MOB_7, SYNTHESIZER_PLANTS, UiAction,
    assembler_target_min_tier, format_compact_rate, machine_accordion_sections, machine_row_min_tier,
    machine_rows_taking, mob_farm_spec, slot_coords_for_menu as proto_slot_coords_for_menu, tier_display_name,
};
use mod_api::{ClientHost, DrawContext, Text};

/// Returns the exact native container slot coordinates `(x, y, is_output)` for each of the 7 `MenuPart`s.
pub fn slot_coords_for_menu(menu_id: &str) -> &'static [(f32, f32, bool)] {
    proto_slot_coords_for_menu(menu_id)
}

/// The recipe row of the open machine that takes `item`: the selected one when it does, else the
/// first one open at `tier`, else (a row stands for several foods) the one that makes what the
/// server says it makes. `None` when the machine has nothing to make of it.
fn recipe_row_of(snap: &BlockSnapshot, item: &str, selected: usize, tier: u32) -> Option<usize> {
    let rows = || machine_rows_taking(&snap.block_id, item);
    let made = || {
        let (made, count) = snap.product.as_ref().filter(|_| snap.input_item.as_deref() == Some(item))?;
        machine_accordion_sections(&snap.block_id)
            .iter()
            .flat_map(|section| section.rows.iter())
            .position(|row| row.out_item == made && row.out_count == *count)
    };
    rows()
        .find(|(i, _)| *i == selected)
        .or_else(|| rows().find(|(_, row)| machine_row_min_tier(row) <= tier.max(1)))
        .or_else(|| rows().next())
        .map(|(i, _)| i)
        .or_else(made)
}

/// The first recipe row of `machine` that makes `item`.
fn row_making(machine: &str, item: &str) -> Option<usize> {
    machine_accordion_sections(machine)
        .iter()
        .flat_map(|section| section.rows.iter())
        .position(|row| row.out_item == item)
}

/// Renders the `176×196` vertical native Minecraft machine container + collapsible `150×196` right stone drawer.
pub fn render_horizontal_machine(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    rect: [f32; 4],
    menu_id: &str,
) -> Option<Vec<Text>> {
    let [x, y, _w, _h] = rect;
    let fr = crate::i18n::client_is_french(host);
    let mut tooltip: Option<Vec<Text>> = None;

    let snap = st.hud.open_block.clone().unwrap_or_else(|| BlockSnapshot {
        display_name: "Machine".into(),
        block_id: "baf2:smelter".into(),
        ..Default::default()
    });

    // Reset accordion scroll & auto-select quest-needed recipe row when opening a different machine
    if st.last_machine_pos != Some(snap.pos) {
        st.last_machine_pos = Some(snap.pos);
        st.accordion_scroll = 0.0;
        st.accordion_collapsed = false;
        let sections = machine_accordion_sections(&snap.block_id);
        let tier = st.hud.effective_tier.max(1);
        let rows = sections.iter().flat_map(|sec| sec.rows.iter());
        let open: Vec<usize> = rows
            .clone()
            .enumerate()
            .filter(|(_, r)| machine_row_min_tier(r) <= tier)
            .map(|(i, _)| i)
            .collect();
        let quest = rows
            .enumerate()
            .find(|(i, r)| open.contains(i) && st.hud.quest_highlight_items.iter().any(|h| h == r.out_item))
            .map(|(i, _)| i);
        st.selected_accordion_row = quest.or(open.first().copied()).unwrap_or(0);
    }

    // The recipe shown is the one of what is loaded: its products are the ones to expect.
    let has_rows = matches!(menu_id, MENU_BURNER_5 | MENU_ELEC_4)
        && snap.block_id != "baf2:crop_harvester"
        && !machine_accordion_sections(&snap.block_id).is_empty();
    let loaded = has_rows
        .then(|| crate::open_menu_item(host, Some(0)).or_else(|| snap.input_item.clone()))
        .flatten();
    let loaded_row = loaded
        .as_deref()
        .map(|item| recipe_row_of(&snap, item, st.selected_accordion_row, st.hud.effective_tier));
    // A drill has no choice to make: its recipe is the one of the vein under it.
    let vein_row = snap
        .deposit_yield
        .as_deref()
        .and_then(|vein| row_making(&snap.block_id, deposit_yield_to_item_id(Some(vein))));
    if let Some(row) = loaded_row.flatten().or(vein_row) {
        st.selected_accordion_row = row;
    }

    // =========================================================================
    // 1. MAIN LEFT PANEL (`176×196`) — AUTHENTIC MINECRAFT `#C6C6C6` STONE FRAME
    // =========================================================================
    let main_w = 176.0;
    let main_h = 196.0;
    draw_mc_window(draw, [x, y, main_w, main_h], "");

    // Header bar: block icon + shadowless `#404040` title + drawer toggle (`«`/`»`) + subtle stone `[×]`
    draw_item_id(host, draw, &snap.block_id, [x + 6.0, y + 4.0], 14.0);
    let mach_title = crate::i18n::item_label(host, fr, &snap.block_id);
    let hdr_name = if mach_title.is_empty() {
        snap.display_name.as_str()
    } else {
        mach_title.as_str()
    };
    let room = 116.0;
    let title_scale = (room / scaled_text_width(draw, hdr_name, 1.0, false).max(1.0)).clamp(0.68, 0.90);
    let label = fit_scaled_ellipsis(draw, hdr_name, room, title_scale, false);
    if label != hdr_name && point_in(mouse, [x + 22.0, y + 4.0, room, 13.0]) {
        tooltip = Some(vec![Text::literal(hdr_name.to_owned())]);
    }
    draw_scaled_text(
        draw,
        &label,
        [x + 22.0, y + 7.5],
        title_scale,
        MC_TEXT_DARK,
        false,
        false,
    );
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 141.0, y + 4.0, 14.0, 13.0],
        if st.accordion_collapsed { "»" } else { "«" },
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::ToggleAccordion),
    );
    if point_in(mouse, [x + 141.0, y + 4.0, 14.0, 13.0]) {
        tooltip = Some(vec![Text::literal(if st.accordion_collapsed {
            crate::i18n::tr(fr, "Ouvrir le tiroir (Recettes & Détails)", "Open Machine Drawer (Recipes & Details)")
        } else {
            crate::i18n::tr(fr, "Fermer le tiroir machine", "Collapse Machine Drawer")
        })]);
    }
    draw_bx_close_btn(
        draw,
        buttons,
        mouse,
        [x + 157.0, y + 4.0, 13.0, 13.0],
        ButtonAction::CloseContainerScreen,
    );
    draw_mc_divider(draw, x + 6.0, y + 20.0, main_w - 12.0);

    // Surgical protection: protect non-slot chrome while leaving ALL machine slots & 36 player inv slots 100% native!
    st.machine_protected_rects.push([x, y, main_w, 22.0]);
    st.machine_protected_rects.push([x, y + 22.0, 29.0, 60.0]);
    st.machine_protected_rects.push([x, y + 82.0, main_w, 28.0]);

    // =========================================================================
    // 2. RECESSED VERTICAL INDUSTRIAL GAUGES (`x + 8..x + 27`, `y + 24..y + 79`)
    // =========================================================================
    let is_electrified = snap.electrified || snap.coupler_level > 0;
    let show_power = snap.power_rate != 0
        || is_electrified
        || matches!(snap.block_id.as_str(), "baf2:generator" | "baf2:volt_engine");
    let show_water = matches!(
        snap.block_id.as_str(),
        "baf2:centrifuge" | "baf2:synthesizer" | "baf2:coolant_mixer"
    );

    if show_power {
        let g_rect = [x + 8.0, y + 24.0, 8.0, 54.0];
        let p_ratio = if st.hud.island_power_cap > 0.0 {
            (st.hud.island_power / st.hud.island_power_cap).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        draw_vertical_gauge(draw, g_rect, p_ratio, BX_GOLD);
        buttons.push(HitButton {
            rect: g_rect,
            kind: ButtonAction::Send(UiAction::OpenIslandPower),
        });
        if point_in(mouse, g_rect) {
            tooltip = Some(vec![
                Text::literal(format!(
                    "{} · {}/{}",
                    tr(fr, "Énergie de l’île", "Island power"),
                    format_compact_rate(st.hud.island_power.round() as u32),
                    format_compact_rate(st.hud.island_power_cap.round() as u32)
                )),
                Text::literal(tr(fr, "Voir l’énergie de l’île", "Click for Island Power Details")),
            ]);
        }
    }

    if show_water {
        let w_rect = [x + 18.0, y + 24.0, 8.0, 54.0];
        let wr = if snap.water_in_cap > 0 {
            (snap.water_in_stored as f32 / snap.water_in_cap as f32).clamp(0.0, 1.0)
        } else if snap.water_connected {
            1.0
        } else {
            0.0
        };
        draw_vertical_gauge(
            draw,
            w_rect,
            wr,
            if snap.block_id == "baf2:coolant_mixer" {
                BX_SLIDER_BLUE
            } else {
                BX_CYAN
            },
        );
        buttons.push(HitButton {
            rect: w_rect,
            kind: ButtonAction::Send(UiAction::OpenWaterDetails {
                pos: snap.pos,
                cryo: false,
            }),
        });
        if point_in(mouse, w_rect) {
            tooltip = Some(vec![
                Text::literal(if snap.block_id == "baf2:coolant_mixer" {
                    format!(
                        "{} · {}/{}",
                        tr(fr, "Arrivée d’eau", "Water in"),
                        snap.water_in_stored,
                        snap.water_in_cap
                    )
                } else {
                    format!(
                        "{} · {}",
                        tr(fr, "Eau", "Water"),
                        if snap.water_connected {
                            tr(fr, "Raccordée", "Connected")
                        } else {
                            tr(fr, "Sans tuyau", "Not piped")
                        }
                    )
                }),
                Text::literal(tr(fr, "Voir le réseau d’eau", "Click for Water Network Details")),
            ]);
        }
    }

    // Coolant Mixer also shows right-side Cryo Out vertical gauge!
    if snap.block_id == "baf2:coolant_mixer" {
        let c_rect = [x + 158.0, y + 24.0, 8.0, 54.0];
        st.machine_protected_rects.push([x + 156.0, y + 22.0, 14.0, 60.0]);
        let cr = if snap.cryo_out_cap > 0 {
            (snap.cryo_out_stored as f32 / snap.cryo_out_cap as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        draw_vertical_gauge(draw, c_rect, cr, BX_CRYO);
        buttons.push(HitButton {
            rect: c_rect,
            kind: ButtonAction::Send(UiAction::OpenWaterDetails {
                pos: snap.pos,
                cryo: true,
            }),
        });
        if point_in(mouse, c_rect) {
            tooltip = Some(vec![
                Text::literal(format!(
                    "{} · {}/{}",
                    tr(fr, "Sortie cryo", "Cryo out"),
                    snap.cryo_out_stored,
                    snap.cryo_out_cap
                )),
                Text::literal(tr(
                    fr,
                    "Voir le circuit de refroidissement",
                    "Click for Cryo Coolant Network Details",
                )),
            ]);
        }
    }

    // =========================================================================
    // 3. NATIVE `#8B8B8B` CONTAINER SLOT WELLS + 2D GHOSTS + ELECTRIFIED FUEL
    // =========================================================================
    let coords = slot_coords_for_menu(menu_id);
    let stalled_no_power = snap
        .stalled_reason
        .as_deref()
        .is_some_and(|r| r.to_ascii_lowercase().contains("power"));
    let island_powered = st.hud.island_power >= 1.0 && !stalled_no_power;
    let elec_fuel_slot_idx: Option<usize> = if is_electrified {
        match menu_id {
            MENU_BURNER_5 => Some(1),
            MENU_DRILL_BURNER_4 => Some(0),
            _ => None,
        }
    } else {
        None
    };
    let ghost_locked = machine_accordion_sections(&snap.block_id)
        .iter()
        .flat_map(|sec| sec.rows.iter())
        .nth(st.selected_accordion_row)
        .is_some_and(|r| machine_row_min_tier(r) > st.hud.effective_tier.max(1));
    // What the machine does not process makes nothing: no product is promised for it.
    let slot_ghosts = if ghost_locked || loaded_row == Some(None) {
        Vec::new()
    } else {
        compute_machine_slot_ghosts(menu_id, &snap, st.selected_accordion_row, is_electrified, st.hud.effective_tier)
    };

    for (slot_idx, &(sx, sy, is_out)) in coords.iter().enumerate() {
        let well = [x + sx - 1.0, y + sy - 1.0, 18.0, 18.0];
        let is_elec_fuel = elec_fuel_slot_idx == Some(slot_idx);
        if snap.couplable && horizon_baf2_proto::fuel_slot_of(&snap.block_id) == Some(slot_idx) {
            st.coupler_drop_rects.push(well);
        }
        if is_elec_fuel {
            // Lock electrified FUEL slot so clicking cannot dump coal onto the lightning bolt!
            st.machine_protected_rects.push(well);
            // Coupler-electrified FUEL slot: GREEN when Island Power is live, RED when unpowered!
            let (fill_c, rim_c) = if island_powered {
                (0xFF1E7E44, 0xFF56E882)
            } else {
                (0xFFB3242C, 0xFFFF5A5A)
            };
            draw_mc_slot(draw, well, Some(fill_c));
            draw_rect_outline(draw, [well[0] + 1.0, well[1] + 1.0, 16.0, 16.0], 1.0, rim_c);
            draw_lightning_bolt_icon(draw, [x + sx, y + sy]);
            if point_in(mouse, well) {
                tooltip = Some(vec![
                    Text::literal(if island_powered {
                        crate::i18n::tr(fr, "CARBURANT (Électrifié — Actif)", "FUEL (Electrified — Online)")
                    } else {
                        crate::i18n::tr(fr, "CARBURANT (Électrifié — Hors courant !)", "FUEL (Electrified — OFF / No Island Power!)")
                    }),
                    Text::literal(if island_powered {
                        crate::i18n::tr(fr, "Le Coupleur utilise le courant d'île", "Coupler draws Island Power instead of coal")
                    } else {
                        crate::i18n::tr(fr, "Ajoute Générateurs, Panneaux ou Réacteur", "Add Generators, Solar Panels, or Reactor power")
                    }),
                ]);
            }
        } else {
            draw_mc_slot(draw, well, None);
            if is_out {
                // Subtle golden top micro-accent marking output slots without breaking vanilla slot look
                draw.fill([well[0] + 1.0, well[1] + 1.0, 16.0, 1.0], 0x88F2C94C);
            }
            // Translucent greyed-out 2D ghost item preview whenever this container slot is empty!
            let slot_empty = (snap.slot_occupied_mask & (1u16 << slot_idx)) == 0;
            if slot_empty
                && let Some((_, ghost_id, qty)) = slot_ghosts.iter().find(|(i, _, _)| *i == slot_idx)
            {
                draw_item_id(host, draw, ghost_id, [x + sx, y + sy], 16.0);
                // Soft stone-grey translucency veil matching `#8B8B8B` slot well -> crisp ghost guide!
                draw.fill([x + sx, y + sy, 16.0, 16.0], 0x828B8B8B);
                if *qty > 1 {
                    let ql = format!("{qty}");
                    let qw = scaled_text_width(draw, &ql, 0.62, false);
                    draw_scaled_text(
                        draw,
                        &ql,
                        [x + sx + 15.5 - qw, y + sy + 10.0],
                        0.62,
                        0xD8FFFFFF,
                        false,
                        true,
                    );
                }
                if point_in(mouse, well) && tooltip.is_none() {
                    let qty_s = if *qty > 1 { format!(" (x{qty})") } else { String::new() };
                    tooltip = Some(vec![
                        Text::literal(format!("Guide : {}{qty_s}", crate::i18n::item_label(host, fr, ghost_id))),
                        Text::literal(if is_out {
                            crate::i18n::tr(fr, "Sortie attendue", "Expected output item")
                        } else {
                            crate::i18n::tr(fr, "Insère cet objet ici", "Insert this item here")
                        }),
                    ]);
                }
            }
        }
    }

    // =========================================================================
    // 4. NATIVE FURNACE FLAME, PROGRESS ARROW & COMPACT COUPLER PILL
    // =========================================================================
    let prog = if snap.max_progress > 0 {
        (snap.progress as f32 / snap.max_progress as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let burn_ratio = if snap.burn_ticks > 0 {
        // One Coal in a burner is 640 burn ticks: a full flame is a fresh Coal.
        (snap.burn_ticks as f32 / 640.0).clamp(0.12, 1.0)
    } else {
        0.0
    };

    match menu_id {
        MENU_BURNER_5 => {
            if is_electrified {
                // Compact electrified status pip between input & electrified FUEL slot
                let pip = [x + 48.0, y + 48.0, 12.0, 9.0];
                draw_mc_monitor(draw, pip, None);
                draw.fill(
                    [pip[0] + 2.0, pip[1] + 2.0, 8.0, 5.0],
                    if island_powered { BX_SURPLUS_GREEN } else { BX_DANGER_RED },
                );
            } else {
                draw_mc_furnace_flame(draw, [x + 47.0, y + 45.0], burn_ratio);
            }
            draw_mc_furnace_arrow(draw, [x + 70.0, y + 45.0], prog);
        }
        MENU_ELEC_4 => {
            let in_lbl = match snap.block_id.as_str() {
                "baf2:crop_harvester" => crate::i18n::tr(fr, "Engrais", "Fertiliser"),
                "baf2:synthesizer" => crate::i18n::tr(fr, "Biomasse", "Biomass"),
                _ => crate::i18n::tr(fr, "Entrée", "Input"),
            };
            let lw = scaled_text_width(draw, in_lbl, 0.68, false);
            draw_scaled_text(draw, in_lbl, [x + 54.0 - lw * 0.5, y + 34.0], 0.68, MC_TEXT_SUB, false, false);
            draw_mc_furnace_arrow(draw, [x + 70.0, y + 45.0], prog);
        }
        MENU_ASSEMBLER_7 => {
            if let Some(ref tgt) = snap.assembler_target {
                draw_item_id(host, draw, tgt, [x + 78.0, y + 26.0], 14.0);
            }
            draw_mc_furnace_arrow(draw, [x + 73.0, y + 45.0], prog);
        }
        MENU_MOB_7 => {
            draw_scaled_text(draw, "Cage", [x + 32.0, y + 34.0], 0.68, MC_TEXT_SUB, false, false);
            draw_mc_furnace_arrow(draw, [x + 56.0, y + 45.0], prog);
            let mob_lbl = snap
                .mob_cage_type
                .as_deref()
                .unwrap_or(tr(fr, "Aucune créature", "No Creature"));
            draw_scaled_text(
                draw,
                &truncate_str(mob_lbl, 16),
                [x + 31.0, y + 71.0],
                0.70,
                MC_TEXT_DARK,
                false,
                false,
            );
        }
        MENU_DRILL_3 => {
            let sub = if snap.block_id == "baf2:sky_tap" {
                tr(fr, "Extracteur du vide", "Sky Tap · Wilds").to_owned()
            } else {
                format!("{} · {}", crate::i18n::tr(fr, "Filon", "Vein"), snap.deposit_yield.as_deref().unwrap_or("—"))
            };
            draw_scaled_text(draw, &truncate_str(&sub, 14), [x + 30.0, y + 29.0], 0.72, MC_TEXT_DARK, false, false);
            draw_mc_furnace_arrow(draw, [x + 56.0, y + 45.0], prog);
        }
        MENU_DRILL_BURNER_4 => {
            if is_electrified {
                let pip = [x + 48.0, y + 30.0, 12.0, 9.0];
                draw_mc_monitor(draw, pip, None);
                draw.fill(
                    [pip[0] + 2.0, pip[1] + 2.0, 8.0, 5.0],
                    if island_powered { BX_SURPLUS_GREEN } else { BX_DANGER_RED },
                );
            } else {
                draw_mc_furnace_flame(draw, [x + 47.0, y + 27.0], burn_ratio);
            }
            draw_mc_furnace_arrow(draw, [x + 70.0, y + 45.0], prog);
            let sub = if snap.block_id == "baf2:tree_cutter" {
                crate::i18n::tr(fr, "Bûche par bûche", "Cuts log by log").to_owned()
            } else {
                format!("{} · {}", crate::i18n::tr(fr, "Filon", "Vein"), snap.deposit_yield.as_deref().unwrap_or("—"))
            };
            draw_scaled_text(draw, &truncate_str(&sub, 18), [x + 46.0, y + 69.0], 0.68, MC_TEXT_SUB, false, false);
        }
        MENU_GEN_1 => {
            let bar_r = if snap.block_id == "baf2:coolant_mixer" {
                prog
            } else {
                (snap.burn_ticks as f32 / snap.max_progress.max(1) as f32).clamp(0.0, 1.0)
            };
            if snap.block_id == "baf2:coolant_mixer" {
                draw_bx_bar(draw, [x + 60.0, y + 30.0, 54.0, 6.0], bar_r, BX_CRYO);
            } else {
                draw_mc_furnace_flame(draw, [x + 80.0, y + 27.0], bar_r);
            }
            let rate = 12 * horizon_baf2_proto::coupler_multiplier(snap.coupler_level);
            let mixer_lbl = format!("{} · {rate} Cryo/s", crate::i18n::tr(fr, "Biomasse", "Biomass"));
            let rate_lbl = match snap.block_id.as_str() {
                "baf2:volt_engine" => crate::i18n::tr(fr, "Cellule · +100/s", "Voltite Cell · +100/s"),
                "baf2:coolant_mixer" => mixer_lbl.as_str(),
                _ => crate::i18n::tr(fr, "Charbon · +20/s", "Coal / Charcoal · +20/s"),
            };
            let rw = scaled_text_width(draw, rate_lbl, 0.72, false);
            draw_scaled_text(
                draw,
                rate_lbl,
                [x + 87.0 - rw * 0.5, y + 68.0],
                0.72,
                MC_GREEN_DARK,
                false,
                false,
            );
        }
        _ => {}
    }

    // Compact Clickable Coupler Upgrade Pill (top-right of machine bay, zero overlap with any slot!)
    if snap.couplable {
        let ux = if menu_id == MENU_DRILL_3 { x + 93.0 } else { x + 101.0 };
        let urect = [ux, y + 23.0, 66.0, 16.0];
        st.machine_protected_rects.push(urect);
        st.coupler_drop_rects.push(urect);
        let uhov = point_in(mouse, urect);
        draw_mc_panel_inset(
            draw,
            urect,
            Some(if uhov { 0xFFC0D4DC } else if snap.coupler_level > 0 { 0xFFAEC7D4 } else { MC_BG_INSET }),
            None,
        );
        draw_dashed_outline(
            draw,
            urect,
            if snap.coupler_level > 0 { MC_CYAN_DARK } else { MC_TEXT_SUB },
        );
        if snap.coupler_level > 0 {
            let (cid, short_name, speed) = match snap.coupler_level {
                3 => ("baf2:nova_coupler", "Nova", "8x"),
                2 => ("baf2:advanced_coupler", "Adv.", "4x"),
                _ => ("baf2:power_coupler", "Power", "2x"),
            };
            draw_item_id(host, draw, cid, [urect[0] + 2.0, urect[1] + 2.0], 12.0);
            draw_scaled_text(
                draw,
                &format!("{short_name} {speed}"),
                [urect[0] + 16.0, urect[1] + 4.5],
                0.70,
                MC_BLUE_DARK,
                false,
                false,
            );
            buttons.push(HitButton {
                rect: urect,
                kind: ButtonAction::Send(UiAction::RemoveCoupler { pos: snap.pos }),
            });
            if uhov {
                let header = if fr {
                    format!("Coupleur {short_name} (vitesse {speed})")
                } else {
                    format!("{short_name} Coupler ({speed} speed)")
                };
                tooltip = Some(vec![
                    Text::literal(header),
                    Text::literal(crate::i18n::tr(
                        fr,
                        "Clic : le reprendre. Déposez-en un autre pour l'échanger",
                        "Click to take it back. Drop another one here to swap",
                    )),
                ]);
            }
        } else {
            draw_scaled_text(
                draw,
                crate::i18n::tr(fr, "+ Coupleur", "+ Coupler"),
                [urect[0] + 10.0, urect[1] + 4.5],
                0.72,
                MC_TEXT_DARK,
                false,
                false,
            );
            buttons.push(HitButton {
                rect: urect,
                kind: ButtonAction::Send(UiAction::InstallCoupler { pos: snap.pos }),
            });
            if uhov {
                tooltip = Some(vec![
                    Text::literal(tr(
                        fr,
                        "Coupleur classique, avancé ou Nova",
                        "Upgrade Slot (Power / Advanced / Nova Coupler)",
                    )),
                    Text::literal(crate::i18n::tr(
                        fr,
                        "Déposez un Coupleur ici, ou cliquez pour poser le meilleur de l'inventaire",
                        "Drop a Coupler here, or click to fit the best one you carry",
                    )),
                ]);
            }
        }
    }

    // =========================================================================
    // 5. RECESSED TELEMETRY STATUS STRIP (`y + 83..y + 96`) + `Inventory` BAY
    // =========================================================================
    let (pill_txt, pill_col) = if let Some(ref st_err) = snap.stalled_reason {
        (crate::i18n::said(st_err, fr), BX_DRAIN_ORANGE)
    } else if snap.block_id == "baf2:crop_harvester" {
        (
            if fr {
                format!("Champ : {} planté(s) · {} mûr(s)", snap.field_planted, snap.field_ripe)
            } else {
                format!("Field: {} planted · {} ripe", snap.field_planted, snap.field_ripe)
            },
            BX_SURPLUS_GREEN,
        )
    } else if snap.activity.map_or(snap.progress > 0 || snap.burn_ticks > 0,
        |status| status == horizon_baf2_proto::MachineActivity::Running) {
        (crate::i18n::tr(fr, "En marche", "Running").to_owned(), BX_SURPLUS_GREEN)
    } else {
        (crate::i18n::tr(fr, "À l'arrêt — prêt", "Idle — ready").to_owned(), BX_TEXT_MUTED)
    };
    let status_r = [x + 8.0, y + 83.0, 160.0, 13.0];
    draw_mc_monitor(draw, status_r, Some(pill_col));
    let status = fit_scaled_ellipsis(draw, &pill_txt, status_r[2] - 12.0, 0.72, false);
    if status != pill_txt && point_in(mouse, status_r) {
        tooltip = Some(vec![Text::literal(pill_txt)]);
    }
    draw_scaled_text(
        draw,
        &status,
        [status_r[0] + 6.0, status_r[1] + 3.5],
        0.72,
        pill_col,
        false,
        false,
    );

    // Classic Minecraft shadowless `Inventory` label (`#404040`) right above the 3×9 + 1×9 player grid!
    draw_scaled_text(
        draw,
        crate::i18n::tr(fr, "Inventaire", "Inventory"),
        [x + 8.0, y + 100.5],
        0.86,
        MC_TEXT_DARK,
        false,
        false,
    );

    // Exact 3×9 + 1×9 native `#8B8B8B` recessed slot wells aligned 1:1 with `inventory_x=8.0, inventory_y=112.0`!
    for r in 0..3 {
        for c in 0..9 {
            draw_mc_slot(draw, [x + 7.0 + (c as f32) * 18.0, y + 111.0 + (r as f32) * 18.0, 18.0, 18.0], None);
        }
    }
    for c in 0..9 {
        draw_mc_slot(draw, [x + 7.0 + (c as f32) * 18.0, y + 169.0, 18.0, 18.0], None);
    }

    // =========================================================================
    // 6. ATTACHED COLLAPSIBLE RIGHT STONE DRAWER (`[x + 178, y, 150, 196]`)
    // =========================================================================
    if st.accordion_collapsed {
        st.accordion_clip_rect = None;
        return tooltip;
    }

    let drawer = [x + 178.0, y, 150.0, main_h];
    st.machine_protected_rects.push([x + 176.0, y, 152.0, main_h]);
    draw_mc_window(draw, drawer, "");

    let content_area = [drawer[0] + 6.0, drawer[1] + 6.0, drawer[2] - 12.0, 148.0];
    st.accordion_clip_rect = Some(content_area);

    if snap.block_id == "baf2:assembler" {
        if let Some(tip) = render_assembler_picker(host, draw, st, buttons, mouse, content_area, &snap) {
            tooltip = Some(tip);
        }
    } else if snap.block_id == "baf2:synthesizer" {
        if let Some(tip) = render_synthesizer_grid(host, draw, st, buttons, mouse, content_area, &snap) {
            tooltip = Some(tip);
        }
    } else if snap.block_id == "baf2:mob_farm" {
        if let Some(tip) = render_mob_farm_drops(host, draw, buttons, mouse, content_area, &snap) {
            tooltip = Some(tip);
        }
    } else if let Some(tip) = render_recipe_accordion(host, draw, st, buttons, mouse, content_area, &snap) {
        tooltip = Some(tip);
    }

    // Drawer Bottom Network Telemetry Footer (`y + 157..y + 190`): mini Power bar + Details buttons!
    draw_mc_divider(draw, drawer[0] + 6.0, drawer[1] + 156.0, drawer[2] - 12.0);
    let p_ratio = if st.hud.island_power_cap > 0.0 {
        (st.hud.island_power / st.hud.island_power_cap).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let net_i = st.hud.island_power_net.round() as i32;
    let net_lbl = if net_i >= 0 { format!("+{net_i}/s") } else { format!("{net_i}/s") };
    draw_scaled_text(draw, crate::i18n::tr(fr, "Courant", "Power"), [drawer[0] + 7.0, drawer[1] + 160.0], 0.72, MC_TEXT_DARK, false, false);
    let nlw = scaled_text_width(draw, &net_lbl, 0.70, false);
    draw_scaled_text(
        draw,
        &net_lbl,
        [drawer[0] + drawer[2] - nlw - 7.0, drawer[1] + 160.0],
        0.70,
        if net_i >= 0 { MC_GREEN_DARK } else { MC_RED_DARK },
        false,
        false,
    );
    draw_bx_bar(draw, [drawer[0] + 7.0, drawer[1] + 169.0, drawer[2] - 14.0, 5.0], p_ratio, BX_GOLD);

    // Two clean native stone action buttons at the bottom of the drawer
    let btn_y = drawer[1] + 176.0;
    let half_w = (drawer[2] - 18.0) * 0.5;
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [drawer[0] + 7.0, btn_y, half_w, 14.0],
        crate::i18n::tr(fr, "Courant", "Power"),
        BxButtonStyle::PrimaryGold,
        false,
        Some(ButtonAction::Send(UiAction::OpenIslandPower)),
    );
    if show_water {
        let is_cryo = snap.block_id == "baf2:coolant_mixer";
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [drawer[0] + 11.0 + half_w, btn_y, half_w, 14.0],
            if is_cryo {
                crate::i18n::tr(fr, "Réseau Cryo", "Cryo Net")
            } else {
                crate::i18n::tr(fr, "Réseau Eau", "Water Net")
            },
            BxButtonStyle::PrimaryBlue,
            false,
            Some(ButtonAction::Send(UiAction::OpenWaterDetails {
                pos: snap.pos,
                cryo: is_cryo,
            })),
        );
    } else {
        let quest_lbl = format!(
            "{} [{}]",
            crate::i18n::tr(fr, "Quêtes", "Quests"),
            crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS)
        );
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [drawer[0] + 11.0 + half_w, btn_y, half_w, 14.0],
            &quest_lbl,
            BxButtonStyle::PrimaryBlue,
            false,
            Some(ButtonAction::Send(UiAction::OpenQuests)),
        );
    }

    tooltip
}

fn draw_vertical_gauge(draw: &mut dyn DrawContext, rect: [f32; 4], ratio: f32, fill_col: u32) {
    draw_mc_monitor(draw, rect, None);
    let r = ratio.clamp(0.0, 1.0);
    let inner_h = (rect[3] - 2.0).max(1.0);
    let fh = (inner_h * r).round();
    if fh > 0.0 {
        draw.fill(
            [rect[0] + 1.0, rect[1] + 1.0 + (inner_h - fh), rect[2] - 2.0, fh],
            fill_col,
        );
    }
    // Subtle dark scale tick lines every 25%
    for q in 1..4 {
        let ty = rect[1] + rect[3] * (q as f32 * 0.25);
        draw.fill([rect[0] + 1.0, ty, rect[2] - 2.0, 1.0], 0x55000000);
    }
}

fn render_recipe_accordion(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    area: [f32; 4],
    snap: &BlockSnapshot,
) -> Option<Vec<Text>> {
    let fr = crate::i18n::client_is_french(host);
    let sections = machine_accordion_sections(&snap.block_id);
    if sections.is_empty() {
        draw_scaled_text(draw, tr(fr, "Fonctionnement", "Machine guide"), [area[0] + 2.0, area[1] + 2.0], 0.80, MC_TEXT_DARK, false, false);
        draw_mc_panel_inset(draw, [area[0], area[1] + 15.0, area[2], area[3] - 16.0], None, None);
        let lines: &[(&str, &str)] = match snap.block_id.as_str() {
            "baf2:coolant_mixer" => &[
                ("Entrée", "Input"), ("Biomasse dans la case", "Biomass in slot"), ("Débit d’eau suffisant", "Sufficient water flow"),
                ("Sortie", "Output"), ("Cryo liquide", "Liquid Cryo"), ("Vers cuve ou réacteur", "To tank or reactor"),
                ("Aucune cellule", "No cells"), ("La sortie doit rester", "Keep the outlet"), ("libre pour produire.", "open to produce."),
            ],
            "baf2:generator" => &[("Combustible", "Fuel"), ("Charbon ou charbon", "Coal or charcoal"), ("de bois", "in the slot"), ("Sortie", "Output"), ("Courant de l’île", "Island power")],
            "baf2:volt_engine" => &[("Combustible", "Fuel"), ("Cellule de voltite", "Voltite cell"), ("Une par cycle", "One per cycle"), ("Sortie", "Output"), ("Courant de l’île", "Island power")],
            "baf2:sky_tap" => &[("Position", "Position"), ("Vide sous la base", "Void below"), ("Ciel dégagé", "Open sky above")],
            "baf2:tree_cutter" => &[("Bois", "Timber"), ("Arbre devant la lame", "Tree ahead of blade"), ("Gardez la sortie libre", "Keep output free")],
            _ => &[("Machine automatique", "Automated machine")],
        };
        for (i, &(f, en)) in lines.iter().enumerate() {
            let y = area[1] + 24.0 + i as f32 * 12.0 + (i / 3) as f32 * 6.0;
            if y + 9.0 > area[1] + area[3] - 3.0 { break; }
            draw_scaled_text(draw, tr(fr, f, en), [area[0] + 6.0, y], 0.71,
                if i % 3 == 0 { MC_GREEN_DARK } else { MC_TEXT_DARK }, false, false);
        }
        if let Some(ref dep) = snap.deposit_yield {
            draw_scaled_text(
                draw,
                &truncate_str(&format!("{} · {dep}", tr(fr, "Filon", "Deposit")), 22),
                [area[0] + 6.0, area[1] + 38.0],
                0.72,
                MC_TEXT_DARK,
                false,
                false,
            );
        }
        return None;
    }

    let mut tooltip: Option<Vec<Text>> = None;
    let section_title = |index: usize| {
        let section = &sections[index];
        let count = section.rows.len();
        let name = match snap.block_id.as_str() {
            "baf2:tree_cutter" => tr(fr, "Coupe et replante", "Cut and replant"),
            "baf2:crop_harvester" => tr(fr, "Récolte arrière 3×3", "Rear harvest 3×3"),
            "baf2:sky_tap" => tr(fr, "Ciel dégagé", "Open sky"),
            "baf2:burner_drill" | "baf2:electric_drill" | "baf2:deep_drill" => tr(fr, "Sous la foreuse", "Below drill"),
            "baf2:recycler" if index == 0 => tr(fr, "Pièces recyclées", "Recycled parts"),
            "baf2:recycler" => tr(fr, "Graines recyclées", "Recycled seeds"),
            _ => tr(fr, "Recettes", "Recipes"),
        };
        let seconds = section
            .header
            .split_once(" · ")
            .and_then(|(_, suffix)| suffix.split_whitespace().next()?.parse::<u32>().ok());
        match seconds {
            Some(t) => format!("{name} ({count}) · {t} s"),
            None => format!("{name} ({count})"),
        }
    };
    let hdr_txt = fit_scaled_ellipsis(draw, &section_title(0), area[2] - 4.0, 0.74, false);
    draw_scaled_text(
        draw,
        &hdr_txt,
        [area[0] + 2.0, area[1] + 2.5],
        0.74,
        MC_TEXT_DARK,
        false,
        false,
    );

    let list_rect = [area[0], area[1] + 14.0, area[2], area[3] - 26.0];
    draw_mc_panel_inset(draw, list_rect, Some(0xFFA2A2A2), None);

    let row_h = 18.0;
    let mut total_h = 2.0f32;
    for (si, sec) in sections.iter().enumerate() {
        if si > 0 {
            total_h += 12.0;
        }
        total_h += (sec.rows.len() as f32) * row_h;
    }
    st.accordion_max_scroll = (total_h - list_rect[3]).max(0.0);
    st.accordion_scroll = st.accordion_scroll.clamp(0.0, st.accordion_max_scroll);

    let clip_inner = [list_rect[0] + 1.0, list_rect[1] + 1.0, list_rect[2] - 8.0, list_rect[3] - 2.0];
    let _ = draw.push_clip(clip_inner);
    let mut cy = list_rect[1] + 2.0 - st.accordion_scroll;
    let mut flat_idx = 0usize;
    let mut quest_marker_visible = false;
    for (si, sec) in sections.iter().enumerate() {
        if si > 0 {
            if cy + 12.0 >= list_rect[1] && cy <= list_rect[1] + list_rect[3] {
                draw_scaled_text(
                    draw,
                    &section_title(si),
                    [clip_inner[0] + 3.0, cy + 2.0],
                    0.68,
                    MC_BLUE_DARK,
                    false,
                    false,
                );
            }
            cy += 12.0;
        }
        for r in sec.rows {
            let row_i = flat_idx;
            flat_idx += 1;
            let r = &horizon_baf2_proto::visible_row(r, st.hud.effective_tier);
            let unlock_tier = machine_row_min_tier(r);
            if unlock_tier > st.hud.effective_tier.max(1) {
                if cy + row_h >= list_rect[1] && cy <= list_rect[1] + list_rect[3] {
                    let rrect = [clip_inner[0] + 1.0, cy, clip_inner[2] - 2.0, row_h - 1.5];
                    if draw_locked_row(draw, rrect, unlock_tier, mouse, clip_inner, fr) {
                        tooltip = Some(locked_tooltip(unlock_tier, fr));
                    }
                }
                cy += row_h;
                continue;
            }
            if cy + row_h >= list_rect[1] && cy <= list_rect[1] + list_rect[3] {
                let rrect = [clip_inner[0] + 1.0, cy, clip_inner[2] - 2.0, row_h - 1.5];
                let need_quest = st.hud.quest_highlight_items.iter().any(|h| h == r.out_item);
                let sel = row_i == st.selected_accordion_row;
                let hov = point_in(mouse, rrect) && point_in(mouse, clip_inner);
                let row_bg = if sel {
                    0xFFDDE7F5
                } else if hov {
                    0xFFE4E4E4
                } else if need_quest {
                    0xFFF0E4C4
                } else {
                    MC_BG_LIGHT
                };
                draw_mc_stone_card(
                    draw,
                    rrect,
                    Some(row_bg),
                    if sel {
                        Some(MC_BLUE_DARK)
                    } else if need_quest {
                        Some(MC_AMBER_DARK)
                    } else {
                        None
                    },
                    None,
                );
                if let Some(hr) = crate::clip_hit_rect(rrect, clip_inner) {
                    buttons.push(HitButton {
                        rect: hr,
                        kind: ButtonAction::SelectAccordionRow(row_i),
                    });
                }

                // Input icon (+ count) -> arrow -> Output icon (+ count / bonus)
                draw_item_id(host, draw, r.in_item, [rrect[0] + 2.0, rrect[1] + 2.0], 12.0);
                if r.in_count > 1 {
                    draw_scaled_text(
                        draw,
                        &format!("x{}", r.in_count),
                        [rrect[0] + 14.0, rrect[1] + 5.0],
                        0.64,
                        MC_TEXT_DARK,
                        false,
                        false,
                    );
                }
                let arr_x = if r.in_count > 1 { rrect[0] + 26.0 } else { rrect[0] + 16.0 };
                draw_scaled_text(draw, "→", [arr_x, rrect[1] + 4.5], 0.72, MC_TEXT_SUB, false, false);
                let out_x = arr_x + 9.0;
                draw_item_id(host, draw, r.out_item, [out_x, rrect[1] + 2.0], 12.0);
                let localized = if fr {
                    crate::i18n::item_label(host, fr, r.out_item)
                } else {
                    r.out_label.to_owned()
                };
                // Reserve the odds and quest marker before fitting the localized name.
                let y = rrect[1] + 4.5;
                let mut right = rrect[0] + rrect[2] - 3.0;
                if need_quest {
                    quest_marker_visible = true;
                    right -= scaled_text_width(draw, "[!]", 0.68, false);
                    draw_scaled_text(draw, "[!]", [right, y], 0.68, MC_AMBER_DARK, false, false);
                    right -= 2.0;
                }
                if !r.bonus_text.is_empty() {
                    let odds = if fr { r.bonus_text.replace('.', ",") } else { r.bonus_text.to_owned() };
                    right -= scaled_text_width(draw, &odds, 0.66, false);
                    draw_scaled_text(draw, &odds, [right, y], 0.66, MC_TEXT_DARK, false, false);
                    right -= 3.0;
                }
                let name = if r.out_count > 1 {
                    format!("x{} {}", r.out_count, localized)
                } else {
                    localized.clone()
                };
                let left = out_x + 14.0;
                let label = fit_scaled_ellipsis(draw, &name, right - left, 0.66, false);
                draw_scaled_text(draw, &label, [left, y], 0.66, MC_TEXT_DARK, false, false);
                if hov {
                    let mut lines = vec![Text::literal(format!(
                        "{}x {} -> {}x {}",
                        r.in_count,
                        crate::i18n::item_label(host, fr, r.in_item),
                        r.out_count,
                        localized
                    ))];
                    if let Some(bi) = r.bonus_item {
                        lines.push(Text::literal(format!(
                            "Bonus {}: {}",
                            r.bonus_text,
                            crate::i18n::item_label(host, fr, bi)
                        )));
                    }
                    if !r.footnote.is_empty() {
                        lines.push(Text::literal(match (r.footnote, fr) {
                            ("Fertiliser before Atomic 1", true) => "Engrais avant le palier 11",
                            ("From Atomic 1 it gives Biomass instead", true) => "Biomasse dès le palier 11",
                            ("Only at Core tiers 1 and 2", true) => "Uniquement aux paliers 1 et 2",
                            ("Odds from Core tier 5", true) => "Probabilité à partir du palier 5",
                            ("From Core tier 5", true) => "À partir du palier 5",
                            ("Each ripe wheat: Wheat and a seed", true) => "Un blé mûr donne un blé et une graine.",
                            ("With Fertiliser, harvested crops grow back twice as fast", true) => {
                                "L’engrais accélère la repousse des cultures par deux."
                            }
                            ("15/min under any drill", true) => "15/min sous toute foreuse",
                            (note, true) if note.starts_with("Plant a sapling") => {
                                "Plantez sur la terre à l’arrière. L’arbre pousse en une minute environ."
                            }
                            _ => r.footnote,
                        }));
                    }
                    if need_quest {
                        lines.push(Text::literal(tr(
                            fr,
                            "[!] Requis pour votre quête",
                            "[!] Your quest needs this",
                        )));
                    }
                    tooltip = Some(lines);
                }
            }
            cy += row_h;
        }
    }
    let _ = draw.pop_clip();

    draw_scrollbar(
        draw,
        [list_rect[0] + list_rect[2] - 6.0, list_rect[1] + 1.0, 5.0, list_rect[3] - 2.0],
        st.accordion_scroll,
        st.accordion_max_scroll,
    );

    if quest_marker_visible {
        draw_scaled_text(
            draw,
            tr(fr, "[!] Requis pour votre quête", "[!] Your quest needs this"),
            [area[0] + 2.0, area[1] + area[3] - 9.0],
            0.66,
            MC_AMBER_DARK,
            false,
            false,
        );
    }
    tooltip
}

/// A recipe the player has not unlocked yet: a greyed row laid out like a real one, with a flat
/// shadow tile where each item would be, no name and no ingredient, and a padlock on the right,
/// so nothing of the later game shows. Not clickable. Returns whether the mouse is over it.
fn draw_locked_row(
    draw: &mut dyn DrawContext,
    rrect: [f32; 4],
    unlock_tier: u32,
    mouse: [f32; 2],
    clip: [f32; 4],
    fr: bool,
) -> bool {
    const CARD: u32 = 0xFFB4B4B8;
    const SHADOW: u32 = 0xFF55555E;
    const SHADOW_DEEP: u32 = 0xFF34343C;
    const GREY_TEXT: u32 = 0xFF6E6E76;
    draw_mc_stone_card(draw, rrect, Some(CARD), None, None);
    let [x, y] = [rrect[0] + 2.0, rrect[1] + 2.0];
    // Same places as the input and output icons of an unlocked row.
    for tile_x in [x, x + 23.0] {
        draw.fill([tile_x, y, 12.0, 12.0], SHADOW);
        draw.fill([tile_x + 1.0, y + 1.0, 10.0, 10.0], SHADOW_DEEP);
    }
    draw_scaled_text(draw, "→", [x + 14.0, rrect[1] + 4.5], 0.72, GREY_TEXT, false, false);
    // "Tier 3" / "Palier 3", "Stage 5" / "Stade 5", "Atomic 1" / "Atomique 1": when it opens, never what it is.
    let label_owned: String;
    let label = if unlock_tier == u32::MAX {
        tr(fr, "Verrouillé", "Locked")
    } else {
        let raw = tier_display_name(unlock_tier).split(':').next().unwrap_or("Locked").trim();
        if fr {
            label_owned = raw
                .replace("Tier ", "Palier ")
                .replace("Stage ", "Stade ")
                .replace("Atomic ", "Atomique ");
            label_owned.as_str()
        } else {
            raw
        }
    };
    draw_scaled_text(draw, label, [x + 38.0, rrect[1] + 4.5], 0.66, GREY_TEXT, false, false);
    // Padlock: shackle, body, keyhole.
    let [px, py] = [rrect[0] + rrect[2] - 11.0, rrect[1] + 3.0];
    draw.fill([px + 1.0, py, 5.0, 1.0], SHADOW);
    draw.fill([px + 1.0, py + 1.0, 1.0, 3.0], SHADOW);
    draw.fill([px + 5.0, py + 1.0, 1.0, 3.0], SHADOW);
    draw.fill([px, py + 4.0, 7.0, 6.0], SHADOW_DEEP);
    draw.fill([px + 3.0, py + 6.0, 1.0, 2.0], CARD);
    point_in(mouse, rrect) && point_in(mouse, clip)
}

fn locked_tooltip(unlock_tier: u32, fr: bool) -> Vec<Text> {
    let mut lines = vec![Text::literal(tr(fr, "Recette verrouillée", "Locked recipe"))];
    if unlock_tier != u32::MAX {
        lines.push(Text::literal(format!(
            "{} {unlock_tier}",
            tr(fr, "Disponible au palier", "Unlocks at tier")
        )));
    }
    lines
}

fn render_assembler_picker(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    area: [f32; 4],
    snap: &BlockSnapshot,
) -> Option<Vec<Text>> {
    let fr = crate::i18n::client_is_french(host);
    let mut tooltip = None;
    let cur = snap.assembler_target.as_deref().unwrap_or(ASSEMBLER_TARGETS[0]);
    let tier = st.hud.effective_tier.max(1);
    let open_targets = ASSEMBLER_TARGETS.iter().filter(|t| assembler_target_min_tier(t) <= tier).count();
    draw_scaled_text(
        draw,
        &format!(
            "{} ({open_targets}/{})",
            tr(fr, "Fabrications", "Can make"),
            ASSEMBLER_TARGETS.len()
        ),
        [area[0] + 2.0, area[1] + 2.0],
        0.80,
        MC_TEXT_DARK,
        false,
        false,
    );
    let list_rect = [area[0], area[1] + 14.0, area[2], area[3] - 16.0];
    draw_mc_panel_inset(draw, list_rect, Some(0xFFA2A2A2), None);

    let row_h = 17.0;
    st.accordion_max_scroll = ((ASSEMBLER_TARGETS.len() as f32) * row_h + 4.0 - list_rect[3]).max(0.0);
    st.accordion_scroll = st.accordion_scroll.clamp(0.0, st.accordion_max_scroll);

    let clip_inner = [list_rect[0] + 1.0, list_rect[1] + 1.0, list_rect[2] - 8.0, list_rect[3] - 2.0];
    let _ = draw.push_clip(clip_inner);
    let mut cy = list_rect[1] + 2.0 - st.accordion_scroll;
    for &tid in ASSEMBLER_TARGETS {
        let unlock_tier = assembler_target_min_tier(tid);
        if unlock_tier > tier {
            if cy + row_h >= list_rect[1] && cy <= list_rect[1] + list_rect[3] {
                let rrect = [clip_inner[0] + 1.0, cy, clip_inner[2] - 2.0, row_h - 1.5];
                if draw_locked_row(draw, rrect, unlock_tier, mouse, clip_inner, fr) {
                    tooltip = Some(locked_tooltip(unlock_tier, fr));
                }
            }
            cy += row_h;
            continue;
        }
        if cy + row_h >= list_rect[1] && cy <= list_rect[1] + list_rect[3] {
            let rrect = [clip_inner[0] + 1.0, cy, clip_inner[2] - 2.0, row_h - 1.5];
            let sel = tid == cur;
            let hov = point_in(mouse, rrect) && point_in(mouse, clip_inner);
            draw_mc_stone_card(
                draw,
                rrect,
                Some(if sel { 0xFFD2EED8 } else if hov { 0xFFE6E6E6 } else { MC_BG_LIGHT }),
                if sel { Some(MC_GREEN_DARK) } else { None },
                None,
            );
            draw_item_id(host, draw, tid, [rrect[0] + 2.0, rrect[1] + 1.5], 12.0);
            let name = crate::i18n::item_label(host, fr, tid);
            let label = fit_scaled_ellipsis(draw, &name, rrect[2] - 19.0, 0.68, false);
            draw_scaled_text(
                draw,
                &label,
                [rrect[0] + 16.0, rrect[1] + 4.5],
                0.68,
                if sel { MC_GREEN_DARK } else { MC_TEXT_DARK },
                false,
                false,
            );
            if let Some(hr) = crate::clip_hit_rect(rrect, clip_inner) {
                buttons.push(HitButton {
                    rect: hr,
                    kind: ButtonAction::Send(UiAction::SetAssemblerTarget {
                        pos: snap.pos,
                        target_id: tid.to_owned(),
                    }),
                });
            }
            if hov {
                tooltip = Some(vec![
                    Text::literal(name),
                    Text::literal(tr(
                        fr,
                        "Apprendre cette recette à l’assembleur",
                        "Click to teach this recipe to the Assembler",
                    )),
                ]);
            }
        }
        cy += row_h;
    }
    let _ = draw.pop_clip();
    draw_scrollbar(
        draw,
        [list_rect[0] + list_rect[2] - 6.0, list_rect[1] + 1.0, 5.0, list_rect[3] - 2.0],
        st.accordion_scroll,
        st.accordion_max_scroll,
    );
    tooltip
}

fn render_synthesizer_grid(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    _st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    area: [f32; 4],
    snap: &BlockSnapshot,
) -> Option<Vec<Text>> {
    let fr = crate::i18n::client_is_french(host);
    let mut tooltip = None;
    let cur = snap.synth_plant.as_deref().unwrap_or("baf2:dusk_moss");
    draw_scaled_text(
        draw,
        &format!(
            "{} ({})",
            tr(fr, "Plantes", "Plants"),
            horizon_baf2_proto::SYNTHESIZER_PLANTS.len()
        ),
        [area[0] + 2.0, area[1] + 2.0],
        0.80,
        MC_TEXT_DARK,
        false,
        false,
    );
    let plant = crate::i18n::item_label(host, fr, cur);
    let plant = fit_scaled_ellipsis(draw, &plant, area[2] - 4.0, 0.70, false);
    draw_scaled_text(
        draw,
        &plant,
        [area[0] + 2.0, area[1] + 12.0],
        0.70,
        MC_GREEN_DARK,
        false,
        false,
    );

    // 6×6 native `#8B8B8B` recessed slot grid (`20px` step -> `120px` centered inside `138px`)
    let gx0 = area[0] + 9.0;
    let gy0 = area[1] + 23.0;
    for (idx, &pid) in SYNTHESIZER_PLANTS.iter().take(36).enumerate() {
        let col = (idx % 6) as f32;
        let row = (idx / 6) as f32;
        let cell = [gx0 + col * 20.0, gy0 + row * 19.0, 18.0, 18.0];
        let sel = pid == cur;
        let hov = point_in(mouse, cell);
        draw_mc_slot(
            draw,
            cell,
            if sel {
                Some(0xFF4F8C5F)
            } else if hov {
                Some(0xFFA2A2A2)
            } else {
                None
            },
        );
        if sel {
            draw_rect_outline(draw, cell, 1.0, BX_GOLD);
        }
        draw_item_id(host, draw, pid, [cell[0] + 1.0, cell[1] + 1.0], 16.0);
        buttons.push(HitButton {
            rect: cell,
            kind: ButtonAction::Send(UiAction::SynthSetPlant {
                pos: snap.pos,
                item_id: pid.to_owned(),
            }),
        });
        if hov {
            tooltip = Some(vec![
                Text::literal(crate::i18n::item_label(host, fr, pid)),
                Text::literal(tr(
                    fr,
                    "Choisir cette plante à synthétiser",
                    "Click to set Synthesizer target plant",
                )),
            ]);
        }
    }
    draw_scaled_text(
        draw,
        crate::i18n::tr(crate::i18n::client_is_french(host), "1 Biomasse · 20 W/s · 2 Eau/s", "1 Biomass · 20 W/s · 2 Water/s"),
        [area[0] + 4.0, area[1] + area[3] - 9.0],
        0.64,
        MC_CYAN_DARK,
        false,
        false,
    );
    tooltip
}

fn render_mob_farm_drops(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    area: [f32; 4],
    snap: &BlockSnapshot,
) -> Option<Vec<Text>> {
    let fr = crate::i18n::client_is_french(host);
    let mut tooltip = None;
    let mob = snap.mob_cage_type.as_deref().unwrap_or(crate::i18n::tr(fr, "Vide", "Empty"));
    draw_scaled_text(draw, crate::i18n::tr(fr, "Filtre de butin", "Drop Filter"), [area[0] + 2.0, area[1] + 2.0], 0.80, MC_TEXT_DARK, false, false);
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [area[0], area[1] + 14.0, area[2], 15.0],
        &format!(
            "{}: {}",
            if snap.mob_cage_type.is_some() {
                crate::i18n::tr(fr, "Changer", "Swap")
            } else {
                crate::i18n::tr(fr, "Charger", "Load")
            },
            truncate_str(mob, 12)
        ),
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::Send(UiAction::MobFarmLoadCage { pos: snap.pos })),
    );

    let drops: &[&str] = match snap.mob_cage_type.as_deref() {
        Some(caged) => mob_farm_spec(caged).2,
        None => &[],
    };

    if drops.is_empty() {
        draw_scaled_text(
            draw,
            tr(fr, "Insérez une cage occupée", "Insert a filled Mob Cage"),
            [area[0] + 2.0, area[1] + 38.0],
            0.70,
            MC_TEXT_SUB,
            false,
            false,
        );
    }

    let mut cy = area[1] + 34.0;
    for (di, &did) in drops.iter().enumerate() {
        let voided = (snap.mob_void_mask & (1u32 << di)) != 0;
        let row = [area[0], cy, area[2], 21.0];
        let hov = point_in(mouse, row);
        draw_mc_stone_card(
            draw,
            row,
            Some(if voided {
                0xFFE4C4C4
            } else if hov {
                0xFFE2EFE4
            } else {
                0xFFD4E6D6
            }),
            Some(if voided { MC_RED_DARK } else { MC_GREEN_DARK }),
            None,
        );
        draw_item_id(host, draw, did, [row[0] + 3.0, row[1] + 3.5], 14.0);
        draw_scaled_text(
            draw,
            &truncate_str(&crate::i18n::item_label(host, fr, did), 12),
            [row[0] + 19.0, row[1] + 7.0],
            0.70,
            if voided { MC_TEXT_SUB } else { MC_TEXT_DARK },
            false,
            false,
        );
        let badge = if voided {
            tr(fr, "JETER", "VOID")
        } else {
            tr(fr, "GARDER", "KEEP")
        };
        draw_scaled_text(
            draw,
            badge,
            [row[0] + row[2] - 25.0, row[1] + 7.0],
            0.70,
            if voided { MC_RED_DARK } else { MC_GREEN_DARK },
            false,
            false,
        );
        buttons.push(HitButton {
            rect: row,
            kind: ButtonAction::Send(UiAction::MobFarmToggleVoid {
                pos: snap.pos,
                drop_idx: di as u8,
            }),
        });
        if hov {
            tooltip = Some(vec![
                Text::literal(crate::i18n::item_label(host, fr, did)),
                Text::literal(if voided {
                    tr(fr, "Cliquez pour garder ce butin", "Click to KEEP this drop")
                } else {
                    tr(fr, "Cliquez pour détruire ce butin", "Click to VOID this drop")
                }),
            ]);
        }
        cy += 24.0;
    }
    tooltip
}

/// Crisp centered pixel-art yellow electricity bolt inside an electrified `16×16` Fuel slot.
fn draw_lightning_bolt_icon(draw: &mut dyn DrawContext, at: [f32; 2]) {
    let [sx, sy] = at;
    const SPANS: &[(f32, f32, f32, f32)] = &[
        (8.0, 2.0, 4.0, 2.0),
        (6.0, 4.0, 4.0, 2.0),
        (4.0, 6.0, 8.0, 2.5),
        (7.0, 8.5, 4.0, 2.0),
        (5.5, 10.5, 3.5, 2.0),
        (4.0, 12.5, 3.0, 1.5),
    ];
    for &(dx, dy, w, h) in SPANS {
        draw.fill([sx + dx + 1.0, sy + dy + 1.0, w, h], 0xAA101412);
    }
    for &(dx, dy, w, h) in SPANS {
        draw.fill([sx + dx, sy + dy, w, h], 0xFFFFDF2E);
    }
    draw.fill([sx + 8.0, sy + 2.0, 2.5, 1.0], 0xFFFFFAAB);
    draw.fill([sx + 6.0, sy + 4.0, 2.0, 1.0], 0xFFFFFAAB);
    draw.fill([sx + 4.5, sy + 6.0, 5.0, 1.0], 0xFFFFFAAB);
}

fn deposit_yield_to_item_id(deposit_yield: Option<&str>) -> &'static str {
    let Some(y) = deposit_yield else {
        return "minecraft:raw_iron";
    };
    let lower = y.to_ascii_lowercase();
    if lower.contains("copper") {
        "minecraft:raw_copper"
    } else if lower.contains("gold") {
        "minecraft:raw_gold"
    } else if lower.contains("coal") {
        "minecraft:coal"
    } else if lower.contains("diamond") {
        "minecraft:diamond"
    } else if lower.contains("voltite") {
        "baf2:raw_voltite"
    } else if lower.contains("uranium") {
        "baf2:raw_uranium"
    } else if lower.contains("moonstone") {
        "baf2:moonstone"
    } else if lower.contains("comet") {
        "baf2:comet_shard"
    } else if lower.contains("stone") || lower.contains("cobble") {
        "minecraft:cobblestone"
    } else {
        "minecraft:raw_iron"
    }
}

/// Computes `(slot_index, item_id, count)` translucent 2D ghost hints for empty machine slots
/// based on the machine's current selected recipe, target, plant, mob cage, or deposit.
fn compute_machine_slot_ghosts(
    menu_id: &str,
    snap: &BlockSnapshot,
    selected_row: usize,
    is_electrified: bool,
    tier: u32,
) -> Vec<(usize, String, u32)> {
    let mut out: Vec<(usize, String, u32)> = Vec::new();
    match menu_id {
        MENU_ASSEMBLER_7 => {
            let tgt = snap.assembler_target.as_deref().unwrap_or(ASSEMBLER_TARGETS[0]);
            if let Some(rec) = BENCH_RECIPES.iter().find(|r| r.output_item == tgt) {
                for (i, &(iid, need)) in rec.ingredients.iter().take(4).enumerate() {
                    out.push((i, iid.to_owned(), need));
                }
                out.push((4, tgt.to_owned(), rec.output_count));
            } else {
                out.push((4, tgt.to_owned(), 1));
            }
        }
        MENU_MOB_7 => {
            let mob = snap.mob_cage_type.as_deref().unwrap_or("Cave Golem");
            let cage_id = match mob {
                "Cow" => "baf2:caged_cow",
                "Pig" => "baf2:caged_pig",
                "Sheep" => "baf2:caged_sheep",
                "Draugr Zombie" => "baf2:caged_draugr_zombie",
                "Draugr Skeleton" => "baf2:caged_draugr_skeleton",
                "Magma Golem" => "baf2:caged_magma_golem",
                "Cave Golem" => "baf2:caged_cave_golem",
                _ => "baf2:mob_cage",
            };
            out.push((0, cage_id.to_owned(), 1));
            for (di, &did) in mob_farm_spec(mob).2.iter().take(6).enumerate() {
                out.push((1 + di, did.to_owned(), 1));
            }
        }
        MENU_ELEC_4 => {
            if snap.block_id == "baf2:synthesizer" {
                let plant = snap.synth_plant.as_deref().unwrap_or("baf2:dusk_moss");
                out.push((0, "baf2:biomass".to_owned(), 1));
                out.push((1, plant.to_owned(), 1));
            } else if snap.block_id == "baf2:crop_harvester" {
                out.push((0, "baf2:fertiliser".to_owned(), 1));
                out.push((1, "minecraft:wheat".to_owned(), 1));
                out.push((2, "minecraft:wheat_seeds".to_owned(), 1));
            } else {
                let sections = machine_accordion_sections(&snap.block_id);
                let rows: Vec<_> = sections.iter().flat_map(|s| s.rows.iter()).collect();
                if let Some(r) = rows.get(selected_row).or_else(|| rows.first()) {
                    out.push((0, r.in_item.to_owned(), r.in_count));
                    out.push((1, r.out_item.to_owned(), r.out_count));
                    if let Some(bi) = r.bonus_item {
                        out.push((2, bi.to_owned(), 1));
                    }
                }
            }
        }
        MENU_BURNER_5 => {
            let sections = machine_accordion_sections(&snap.block_id);
            let rows: Vec<_> = sections.iter().flat_map(|s| s.rows.iter()).collect();
            if let Some(r) = rows.get(selected_row).or_else(|| rows.first()) {
                out.push((0, r.in_item.to_owned(), r.in_count));
                let r = horizon_baf2_proto::visible_row(r, tier);
                out.push((2, r.out_item.to_owned(), r.out_count));
                if let Some(bi) = r.bonus_item {
                    out.push((3, bi.to_owned(), 1));
                }
            }
            if !is_electrified {
                out.push((1, "minecraft:coal".to_owned(), 1));
            }
        }
        MENU_DRILL_BURNER_4 => {
            if !is_electrified {
                out.push((0, "minecraft:coal".to_owned(), 1));
            }
            let out_item = if snap.block_id == "baf2:tree_cutter" {
                "minecraft:oak_log"
            } else {
                deposit_yield_to_item_id(snap.deposit_yield.as_deref())
            };
            out.push((1, out_item.to_owned(), 1));
        }
        MENU_DRILL_3 => {
            let out_item = if snap.block_id == "baf2:sky_tap" {
                "baf2:raw_voltite"
            } else {
                deposit_yield_to_item_id(snap.deposit_yield.as_deref())
            };
            out.push((0, out_item.to_owned(), 1));
        }
        MENU_GEN_1 => {
            let fuel = match snap.block_id.as_str() {
                "baf2:volt_engine" => "baf2:voltite_cell",
                "baf2:coolant_mixer" => "baf2:biomass",
                _ => "minecraft:coal",
            };
            out.push((0, fuel.to_owned(), 1));
        }
        _ => {}
    }
    out
}

#[allow(dead_code)]
const _KEEP_STONE_CONSTS: (u32, u32, u32, u32, u32) = (MC_BG, MC_SLOT_BG, MC_SLOT_HI, MC_SLOT_LO, BX_SAFE_GREEN);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_shows_the_recipe_of_what_the_machine_holds() {
        let snap = |input: &str| BlockSnapshot {
            block_id: "baf2:crusher".to_owned(),
            input_item: Some(input.to_owned()),
            ..BlockSnapshot::default()
        };
        let made = |input: &str, selected| {
            let row = recipe_row_of(&snap(input), input, selected, 15)?;
            let mut rows = machine_accordion_sections("baf2:crusher").iter().flat_map(|section| section.rows.iter());
            rows.nth(row).map(|row| row.out_item)
        };
        // Whatever was selected before, Raw Voltite never shows the grit of another ore.
        for selected in 0..8 {
            assert_eq!(made("baf2:raw_voltite", selected), Some("baf2:voltite_dust"), "row {selected}");
            assert_eq!(made("minecraft:raw_gold", selected), Some("baf2:gold_grit"), "row {selected}");
        }
        assert_eq!(made("minecraft:stick", 0), None);
    }

    #[test]
    fn a_drill_shows_the_recipe_of_the_vein_under_it() {
        for drill in ["baf2:burner_drill", "baf2:electric_drill", "baf2:deep_drill"] {
            let rows: Vec<_> = machine_accordion_sections(drill).iter().flat_map(|section| section.rows.iter()).collect();
            assert!(!rows.is_empty(), "{drill} has no recipe");
            for row in rows {
                let vein = deposit_yield_to_item_id(Some(&horizon_baf2_proto::pretty_item_name(row.out_item)));
                assert_eq!(vein, row.out_item, "{drill}");
                let shown = row_making(drill, vein).expect(drill);
                let mut all = machine_accordion_sections(drill).iter().flat_map(|section| section.rows.iter());
                assert_eq!(all.nth(shown).map(|r| r.out_item), Some(row.out_item), "{drill}");
            }
        }
    }
}
