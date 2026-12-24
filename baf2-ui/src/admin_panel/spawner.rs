//! Tab 5 — Quarantine-Locked Lab Item Spawner & Audited Recovery Chest Grant (Admin Only).
//!
//! Dynamically builds its deduplicated item catalog from `baf2-proto` SSOT tables
//! (`ALL_SLOT_MACHINE_BLOCKS`, `BENCH_RECIPES`, `ASSEMBLER_TARGETS`, `SORTING_FILTER_PRESETS`)
//! plus curated Vanilla building/testing items — renders real `#8B8B8B` Minecraft slots,
//! real `baf2.hmod` icons (`draw_item_id`), and native hover tooltips.

use super::{
    AdminAction, AdminInputField, clip_hit_rect, draw_admin_input, draw_clipped_button,
    draw_empty_monitor, draw_section_title, rect_visible_in,
};
use crate::{
    BX_AMBER, BX_GOLD, BX_TEXT_WHITE, ButtonAction, BxButtonStyle, ClientUiState, HitButton,
    MC_AMBER_DARK, MC_TEXT_DARK, MC_TEXT_SUB, draw_item_id, draw_mc_slot, draw_mc_stone_card,
    draw_scaled_text, point_in, truncate_str,
};
use horizon_baf2_proto::{
    ALL_SLOT_MACHINE_BLOCKS, ASSEMBLER_TARGETS, AdminLabZone, AdminUiAction, BENCH_RECIPES,
    SORTING_FILTER_PRESETS, StaffHudState, UiAction, pretty_item_name,
};
use mod_api::{ClientHost, DrawContext, Text};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct SpawnerItem {
    pub id: String,
    pub name: String,
    /// `1=Machines, 2=Logistique, 3=Énergie, 4=Outils/Armures, 5=Ressources, 6=Vanilla`
    pub category: u8,
}

const VANILLA_ESSENTIALS: &[&str] = &[
    "minecraft:stone",
    "minecraft:cobblestone",
    "minecraft:oak_planks",
    "minecraft:glass",
    "minecraft:iron_ingot",
    "minecraft:gold_ingot",
    "minecraft:diamond",
    "minecraft:emerald",
    "minecraft:netherite_ingot",
    "minecraft:redstone",
    "minecraft:coal",
    "minecraft:copper_ingot",
    "minecraft:chest",
    "minecraft:hopper",
    "minecraft:barrel",
    "minecraft:furnace",
    "minecraft:crafting_table",
    "minecraft:water_bucket",
    "minecraft:lava_bucket",
    "minecraft:torch",
    "minecraft:glowstone",
    "minecraft:obsidian",
    "minecraft:cooked_beef",
    "minecraft:golden_apple",
    "minecraft:diamond_pickaxe",
    "minecraft:diamond_sword",
    "minecraft:elytra",
    "minecraft:firework_rocket",
];

fn classify_spawner_item(id: &str) -> u8 {
    if id.starts_with("minecraft:") {
        return 6;
    }
    let lc = id.to_ascii_lowercase();
    if lc.contains("belt")
        || lc.contains("pipe")
        || lc.contains("splitter")
        || lc.contains("sorting")
        || lc.contains("silo")
        || lc.contains("terminal")
        || lc.contains("drop_pad")
        || lc.contains("pump")
        || lc.contains("condenser")
    {
        2
    } else if lc.contains("reactor")
        || lc.contains("battery")
        || lc.contains("solar")
        || lc.contains("wind")
        || lc.contains("turbine")
        || lc.contains("generator")
        || lc.contains("power")
        || lc.contains("charge")
        || lc.contains("capacitor")
        || lc.contains("energy")
    {
        3
    } else if lc.contains("pickaxe")
        || lc.contains("sword")
        || lc.contains("axe")
        || lc.contains("wrench")
        || lc.contains("jetpack")
        || lc.contains("caster")
        || lc.contains("helmet")
        || lc.contains("chestplate")
        || lc.contains("leggings")
        || lc.contains("boots")
        || lc.contains("armor")
        || lc.contains("tool")
    {
        4
    } else if ALL_SLOT_MACHINE_BLOCKS.contains(&id)
        || lc.contains("core")
        || lc.contains("bench")
        || lc.contains("furnace")
        || lc.contains("crusher")
        || lc.contains("drill")
        || lc.contains("assembler")
        || lc.contains("collider")
        || lc.contains("forge")
        || lc.contains("synthesizer")
        || lc.contains("farm")
    {
        1
    } else {
        5
    }
}

pub fn spawner_catalog() -> &'static [SpawnerItem] {
    static CATALOG: OnceLock<Vec<SpawnerItem>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<SpawnerItem> = Vec::new();
        let mut push_id = |raw: &str| {
            let id = raw.trim();
            if id.is_empty() || !seen.insert(id.to_owned()) {
                return;
            }
            out.push(SpawnerItem {
                id: id.to_owned(),
                name: pretty_item_name(id),
                category: classify_spawner_item(id),
            });
        };

        push_id("baf2:homestead_core");
        for &b in ALL_SLOT_MACHINE_BLOCKS {
            push_id(b);
        }
        for r in BENCH_RECIPES {
            push_id(r.output_item);
        }
        for &t in ASSEMBLER_TARGETS {
            push_id(t);
        }
        for &p in SORTING_FILTER_PRESETS {
            push_id(p);
        }
        for &v in VANILLA_ESSENTIALS {
            push_id(v);
        }
        out
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_spawner_tab(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    staff: &StaffHudState,
    st: &ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    inner: [f32; 4],
    clip: [f32; 4],
    scroll: f32,
) -> (f32, Option<Vec<Text>>) {
    let [ix, iy, iw, _] = inner;
    let mut cy = iy - scroll;
    let mut tooltip: Option<Vec<Text>> = None;
    let half = ((iw - 4.0) * 0.5).floor();

    // Mode switch: Quarantine Lab Spawner vs Audited Recovery Chest Grant
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, half, 15.0],
        "Spawner Admin Lab",
        if !st.admin.spawner_recovery_mode { BxButtonStyle::ActiveTab } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Admin(AdminAction::SetSpawnerMode(false))),
    );
    draw_clipped_button(
        draw,
        buttons,
        mouse,
        clip,
        [ix + half + 4.0, cy, half, 15.0],
        "Don Coffre Recovery",
        if st.admin.spawner_recovery_mode { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
        false,
        Some(ButtonAction::Admin(AdminAction::SetSpawnerMode(true))),
    );
    cy += 19.0;

    // Context guard banner
    let can_click_slots = if !st.admin.spawner_recovery_mode {
        if !staff.in_admin_lab {
            let banner = [ix, cy, iw, 26.0];
            if rect_visible_in(banner, clip) {
                draw_mc_stone_card(draw, banner, Some(0xFFE6D8B8), Some(BX_AMBER), Some(BX_GOLD));
                draw_scaled_text(
                    draw,
                    "Spawner verrouillé hors Admin Lab (quarantaine anti-dupe).",
                    [banner[0] + 6.0, banner[1] + 4.0],
                    0.66,
                    MC_AMBER_DARK,
                    true,
                    false,
                );
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [banner[0] + 6.0, banner[1] + 13.0, 128.0, 11.0],
                    "Aller en Admin Lab (Sandbox)",
                    BxButtonStyle::PrimaryBlue,
                    false,
                    Some(ButtonAction::Send(UiAction::Admin(AdminUiAction::EnterAdminLab(
                        AdminLabZone::Sandbox,
                    )))),
                );
            }
            cy += 30.0;
            false
        } else {
            true
        }
    } else {
        // Inline target player selector right inside Spawner > Don Recovery (no detour to Joueurs!)
        let roster_names: Vec<String> = if !staff.online_roster.is_empty() {
            staff.online_roster.iter().map(|p| p.name.clone()).collect()
        } else {
            staff.recent_players.clone()
        };
        draw_section_title(
            draw,
            clip,
            ix,
            cy,
            &format!(
                "Cible Recovery : {} (audit + confirm 5s)",
                st.admin.selected_player.as_deref().unwrap_or("Choisir ci-dessous")
            ),
        );
        cy += 11.0;
        if roster_names.is_empty() {
            draw_empty_monitor(
                draw,
                clip,
                [ix, cy, iw, 18.0],
                "Aucun joueur connecté (pour un joueur hors-ligne : admin.minefactory.fr).",
            );
            cy += 21.0;
        } else {
            let mut cx = ix;
            let chip_h = 13.0;
            for name in roster_names.iter().take(12) {
                let short = truncate_str(name, 16);
                let cw = (short.len() as f32 * 4.5 + 10.0).clamp(40.0, iw);
                if cx > ix && cx + cw > ix + iw {
                    cx = ix;
                    cy += chip_h + 2.0;
                }
                let is_sel = st.admin.selected_player.as_deref() == Some(name.as_str());
                draw_clipped_button(
                    draw,
                    buttons,
                    mouse,
                    clip,
                    [cx, cy, cw, chip_h],
                    &short,
                    if is_sel { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
                    false,
                    Some(ButtonAction::Admin(AdminAction::SelectPlayer(name.clone()))),
                );
                cx += cw + 3.0;
            }
            cy += chip_h + 4.0;
        }

        if st.admin.selected_player.is_some() {
            draw_admin_input(
                draw,
                buttons,
                mouse,
                clip,
                [ix, cy, iw, 14.0],
                AdminInputField::RecoveryReason,
                &st.admin.recovery_reason,
                "Motif du don Recovery (ex: Compensation bug)…",
                st.admin.focused == AdminInputField::RecoveryReason,
                st.tick_counter,
            );
            cy += 17.0;
            true
        } else {
            false
        }
    };

    // Search + Quantity selector (`x1`, `x16`, `x64`)
    let qty_w = 88.0;
    let search_w = (iw - qty_w - 4.0).max(80.0);
    draw_admin_input(
        draw,
        buttons,
        mouse,
        clip,
        [ix, cy, search_w, 15.0],
        AdminInputField::SpawnerSearch,
        &st.admin.spawner_search,
        "Rechercher un item ou bloc BAF2…",
        st.admin.focused == AdminInputField::SpawnerSearch,
        st.tick_counter,
    );
    let qb = ((qty_w - 4.0) / 3.0).floor();
    for (i, &qty) in [1u32, 16, 64].iter().enumerate() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + search_w + 4.0 + (i as f32) * (qb + 2.0), cy, qb, 15.0],
            &format!("×{qty}"),
            if st.admin.spawner_qty == qty { BxButtonStyle::PrimaryGold } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Admin(AdminAction::SetSpawnerQty(qty))),
        );
    }
    cy += 18.0;

    // 7 Category Filter Chips
    let cats = [
        (0u8, "Tous"),
        (1, "Mach."),
        (2, "Logist."),
        (3, "Énerg."),
        (4, "Outils"),
        (5, "Ress."),
        (6, "Vanil."),
    ];
    let cw = ((iw - 12.0) / 7.0).floor();
    for (i, &(cid, lbl)) in cats.iter().enumerate() {
        draw_clipped_button(
            draw,
            buttons,
            mouse,
            clip,
            [ix + (i as f32) * (cw + 2.0), cy, cw, 13.0],
            lbl,
            if st.admin.spawner_category == cid { BxButtonStyle::ActiveTab } else { BxButtonStyle::Secondary },
            false,
            Some(ButtonAction::Admin(AdminAction::SetSpawnerCategory(cid))),
        );
    }
    cy += 17.0;

    let q = st.admin.spawner_search.trim().to_ascii_lowercase();
    let filtered: Vec<&SpawnerItem> = spawner_catalog()
        .iter()
        .filter(|it| {
            (st.admin.spawner_category == 0 || it.category == st.admin.spawner_category)
                && (q.is_empty()
                    || it.id.to_ascii_lowercase().contains(&q)
                    || it.name.to_ascii_lowercase().contains(&q))
        })
        .collect();

    if rect_visible_in([ix, cy, iw, 9.0], clip) {
        draw_scaled_text(
            draw,
            &format!("{} objets — cliquez un slot pour donner ×{}", filtered.len(), st.admin.spawner_qty),
            [ix, cy],
            0.64,
            MC_TEXT_SUB,
            false,
            false,
        );
    }
    cy += 10.0;

    // Authentic Minecraft 18x18 `#8B8B8B` Slot Grid
    let slot_sz = 18.0;
    let gap = 2.0;
    let cols = (((iw + gap) / (slot_sz + gap)).floor() as usize).max(6);
    for (idx, item) in filtered.iter().enumerate() {
        let col = (idx % cols) as f32;
        let row = (idx / cols) as f32;
        let sx = ix + col * (slot_sz + gap);
        let sy = cy + row * (slot_sz + gap);
        let r = [sx, sy, slot_sz, slot_sz];
        if !rect_visible_in(r, clip) {
            continue;
        }
        draw_mc_slot(draw, r, if can_click_slots { None } else { Some(0xFF6B6B6B) });
        draw_item_id(host, draw, &item.id, [sx + 1.0, sy + 1.0], 16.0);
        if st.admin.spawner_qty > 1 {
            let qt = st.admin.spawner_qty.to_string();
            draw_scaled_text(
                draw,
                &qt,
                [sx + slot_sz - (qt.len() as f32 * 3.8) - 1.5, sy + slot_sz - 6.0],
                0.58,
                BX_TEXT_WHITE,
                true,
                true,
            );
        }
        if point_in(mouse, clip) && point_in(mouse, r) {
            draw.fill([sx + 1.0, sy + 1.0, 16.0, 16.0], if can_click_slots { 0x55FFFFFF } else { 0x33FF4040 });
            let hint = if !can_click_slots {
                if st.admin.spawner_recovery_mode {
                    "Sélectionnez une cible dans 1. Joueurs".to_owned()
                } else {
                    "Entrez dans l'Admin Lab pour spawner".to_owned()
                }
            } else if st.admin.spawner_recovery_mode {
                format!("Clic : Don Recovery ×{}", st.admin.spawner_qty)
            } else {
                format!("Clic : Spawn Lab ×{}", st.admin.spawner_qty)
            };
            tooltip = Some(vec![
                Text::literal(truncate_str(&item.name, 40)),
                Text::literal(item.id.clone()),
                Text::literal(hint),
            ]);
        }
        if can_click_slots && let Some(hr) = clip_hit_rect(r, clip) {
            buttons.push(HitButton {
                rect: hr,
                kind: ButtonAction::Admin(AdminAction::SpawnerClickItem(item.id.clone())),
            });
        }
    }

    let rows_cnt = filtered.len().div_ceil(cols);
    cy += (rows_cnt as f32) * (slot_sz + gap) + 6.0;
    if filtered.is_empty() && rect_visible_in([ix, cy, iw, 12.0], clip) {
        draw_scaled_text(draw, "Aucun objet trouvé.", [ix, cy], 0.70, MC_TEXT_DARK, false, false);
        cy += 14.0;
    }

    ((cy + scroll - iy).max(10.0), tooltip)
}
