//! Centralized Minefactory keybind registry & dynamic matcher (`admin_ssot.json` SSOT).
//!
//! All 13 Minefactory keybinds (7 player bindings + 6 Staff-only bindings) are registered with
//! Horizon's official Controls -> Key Binds screen (`horizon-mods.txt`, synced cross-device).
//! - Regular players see ONLY the 7 player bindings (`key.categories.baf2_ui`).
//! - Staff-only bindings (`key.categories.baf2_ui_staff`, including `admin_panel` default `V`)
//!   are stealth-hidden (`DA-16`) by `horizon-client-render` whenever `!horizon_os::staff_ui_visible()`
//!   and refused here whenever `!allow_staff`.

use horizon_baf2_proto::{KEY_CATEGORY_MINEFACTORY, KEY_CATEGORY_MINEFACTORY_STAFF};
use mod_api::{KeyConflictContext, KeyRegistration, Registrar};

pub const KEY_ISLANDS: &str = "islands";
pub const KEY_QUESTS: &str = "quests";
pub const KEY_DIRECT_CRAFT: &str = "direct_craft";
pub const KEY_ACHIEVEMENTS: &str = "achievements";
pub const KEY_PATCH_NOTES: &str = "patch_notes";
pub const KEY_INTERACT_BLOCK: &str = "interact_block";
pub const KEY_ZOOM: &str = "zoom";
pub const KEY_WILDS_MINIMAP: &str = "wilds_minimap";
pub const KEY_ADMIN_PANEL: &str = "admin_panel";
pub const KEY_STAFF_MODE: &str = "staff_mode";
pub const KEY_STAFF_FLY: &str = "staff_fly";
pub const KEY_STAFF_VANISH: &str = "staff_vanish";
pub const KEY_STAFF_LAB: &str = "staff_lab";
pub const KEY_STAFF_DEBUG_3D: &str = "staff_debug_3d";

#[derive(Clone, Copy, Debug)]
pub struct KeybindSpec {
    pub id: &'static str,
    pub default_binding: &'static str,
    pub label_i18n: &'static str,
    pub category_i18n: &'static str,
    pub context: KeyConflictContext,
    pub staff_only: bool,
}

/// Complete ordered list of all 14 Minefactory keybinds (1:1 mirror of `admin_ssot.json`).
pub const ALL_KEYBINDS: &[KeybindSpec] = &[
    KeybindSpec {
        id: KEY_ISLANDS,
        default_binding: "key.keyboard.b",
        label_i18n: "key.baf2_ui.islands",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::Universal,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_QUESTS,
        default_binding: "key.keyboard.j",
        label_i18n: "key.baf2_ui.quests",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::Universal,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_DIRECT_CRAFT,
        default_binding: "key.keyboard.k",
        label_i18n: "key.baf2_ui.direct_craft",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::InGame,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_ACHIEVEMENTS,
        default_binding: "key.keyboard.l",
        label_i18n: "key.baf2_ui.achievements",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::Universal,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_PATCH_NOTES,
        default_binding: "key.keyboard.n",
        label_i18n: "key.baf2_ui.patch_notes",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::Universal,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_INTERACT_BLOCK,
        default_binding: "key.keyboard.g",
        label_i18n: "key.baf2_ui.interact_block",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::InGame,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_ZOOM,
        default_binding: "key.keyboard.x",
        label_i18n: "key.baf2_ui.zoom",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::InGame,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_WILDS_MINIMAP,
        default_binding: "key.keyboard.m",
        label_i18n: "key.baf2_ui.wilds_minimap",
        category_i18n: KEY_CATEGORY_MINEFACTORY,
        context: KeyConflictContext::InGame,
        staff_only: false,
    },
    KeybindSpec {
        id: KEY_ADMIN_PANEL,
        default_binding: "key.keyboard.v",
        label_i18n: "key.baf2_ui.admin_panel",
        category_i18n: KEY_CATEGORY_MINEFACTORY_STAFF,
        context: KeyConflictContext::Universal,
        staff_only: true,
    },
    KeybindSpec {
        id: KEY_STAFF_MODE,
        default_binding: "key.keyboard.unknown",
        label_i18n: "key.baf2_ui.staff_mode",
        category_i18n: KEY_CATEGORY_MINEFACTORY_STAFF,
        context: KeyConflictContext::InGame,
        staff_only: true,
    },
    KeybindSpec {
        id: KEY_STAFF_FLY,
        default_binding: "key.keyboard.unknown",
        label_i18n: "key.baf2_ui.staff_fly",
        category_i18n: KEY_CATEGORY_MINEFACTORY_STAFF,
        context: KeyConflictContext::InGame,
        staff_only: true,
    },
    KeybindSpec {
        id: KEY_STAFF_VANISH,
        default_binding: "key.keyboard.unknown",
        label_i18n: "key.baf2_ui.staff_vanish",
        category_i18n: KEY_CATEGORY_MINEFACTORY_STAFF,
        context: KeyConflictContext::InGame,
        staff_only: true,
    },
    KeybindSpec {
        id: KEY_STAFF_LAB,
        default_binding: "key.keyboard.unknown",
        label_i18n: "key.baf2_ui.staff_lab",
        category_i18n: KEY_CATEGORY_MINEFACTORY_STAFF,
        context: KeyConflictContext::InGame,
        staff_only: true,
    },
    KeybindSpec {
        id: KEY_STAFF_DEBUG_3D,
        default_binding: "key.keyboard.unknown",
        label_i18n: "key.baf2_ui.staff_debug_3d",
        category_i18n: KEY_CATEGORY_MINEFACTORY_STAFF,
        context: KeyConflictContext::InGame,
        staff_only: true,
    },
];

/// Registers every Minefactory keybind into Horizon's native KeyBinds screen.
pub fn register_all_keybinds(registrar: &mut dyn Registrar) {
    for spec in ALL_KEYBINDS {
        registrar.register_key_mapping(
            KeyRegistration::new(spec.id, spec.default_binding)
                .label(spec.label_i18n)
                .category(spec.category_i18n)
                .context(spec.context),
        );
    }
}

/// Resolves the active `(key, modifiers)` binding for `id` (from Horizon's live settings bridge,
/// falling back to the SSOT default key when not yet bound).
pub fn resolve_binding(id: &str) -> (String, u32) {
    if let Some(pair) = horizon_os::baf2_keybind(id) {
        return pair;
    }
    let def = ALL_KEYBINDS
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.default_binding)
        .unwrap_or("key.keyboard.unknown");
    (def.to_owned(), 0)
}

/// Matches an incoming `(key, modifiers)` press against the live Minefactory bindings.
/// `zoom` is evaluated via `ClientHost::is_down` in `Hooks::zoom` and skipped here.
/// Staff-only bindings are strictly ignored whenever `!allow_staff`.
pub fn match_keybind(key: &str, modifiers: u32, allow_staff: bool) -> Option<&'static str> {
    if key.is_empty() || key == "key.keyboard.unknown" {
        return None;
    }
    let mods = modifiers & 0x7;
    let mut fallback_unmodified: Option<&'static str> = None;
    for spec in ALL_KEYBINDS {
        if spec.id == KEY_ZOOM {
            continue;
        }
        if spec.staff_only && !allow_staff {
            continue;
        }
        let (bound_key, bound_mods) = resolve_binding(spec.id);
        if bound_key == "key.keyboard.unknown" || bound_key != key {
            continue;
        }
        let req_mods = bound_mods & 0x7;
        if req_mods == mods {
            return Some(spec.id);
        }
        // If binding requires no modifiers, allow exact match first; only prefer chorded bindings.
        if req_mods == 0 && mods == 0 {
            fallback_unmodified = Some(spec.id);
        }
    }
    fallback_unmodified
}

/// Resolves a dynamic non-keyboard glyph for `id` when driven by Gamepad, TV Remote, or Touch
/// (`ADR-0019`: never displays stale `B`/`J`/`K` keyboard letters to controller/TV/mobile players).
pub fn active_input_glyph(id: &str) -> Option<&'static str> {
    let mode = horizon_os::active_input_mode();
    match mode {
        horizon_os::INPUT_MODE_GAMEPAD => {
            let brand = horizon_os::gamepad_brand();
            match (id, brand) {
                (KEY_INTERACT_BLOCK, horizon_os::GAMEPAD_BRAND_PLAYSTATION) => Some("L2"),
                (KEY_INTERACT_BLOCK, horizon_os::GAMEPAD_BRAND_NINTENDO) => Some("ZL"),
                (KEY_INTERACT_BLOCK, _) => Some("LT"),
                (KEY_DIRECT_CRAFT, horizon_os::GAMEPAD_BRAND_PLAYSTATION) => Some("Tri"),
                (KEY_DIRECT_CRAFT, horizon_os::GAMEPAD_BRAND_NINTENDO) => Some("X"),
                (KEY_DIRECT_CRAFT, _) => Some("Y"),
                (KEY_QUESTS, _) => Some("D-R"),
                (KEY_ISLANDS, _) => Some("D-L"),
                (KEY_ACHIEVEMENTS, _) => Some("D-U"),
                (KEY_PATCH_NOTES, horizon_os::GAMEPAD_BRAND_PLAYSTATION) => Some("Opt"),
                (KEY_PATCH_NOTES, horizon_os::GAMEPAD_BRAND_NINTENDO) => Some("+"),
                (KEY_PATCH_NOTES, _) => Some("Start"),
                (KEY_ZOOM, horizon_os::GAMEPAD_BRAND_PLAYSTATION | horizon_os::GAMEPAD_BRAND_NINTENDO) => Some("R3"),
                (KEY_ZOOM, _) => Some("RS"),
                (KEY_WILDS_MINIMAP, _) => Some("D-D"),
                _ => None,
            }
        }
        horizon_os::INPUT_MODE_TV_REMOTE => match id {
            KEY_INTERACT_BLOCK | KEY_DIRECT_CRAFT => Some("OK"),
            KEY_ISLANDS => Some("MENU"),
            KEY_QUESTS => Some("CH+"),
            KEY_ACHIEVEMENTS => Some("CH-"),
            KEY_PATCH_NOTES => Some("INFO"),
            KEY_WILDS_MINIMAP => Some("GUIDE"),
            _ => None,
        },
        horizon_os::INPUT_MODE_TOUCH => match id {
            KEY_INTERACT_BLOCK
            | KEY_DIRECT_CRAFT
            | KEY_ISLANDS
            | KEY_QUESTS
            | KEY_ACHIEVEMENTS
            | KEY_PATCH_NOTES
            | KEY_WILDS_MINIMAP => Some("TAP"),
            _ => None,
        },
        _ => None,
    }
}

/// Formats a compact human-readable key badge for HUD strips & modal buttons (e.g. `V`, `Shift+V`, `F8`, `?`),
/// dynamically switching to Xbox/PlayStation/Nintendo/TV/Touch glyphs when not using Keyboard+Mouse.
pub fn key_badge(id: &str) -> String {
    if let Some(glyph) = active_input_glyph(id) {
        return glyph.to_owned();
    }
    let (key, mods) = resolve_binding(id);
    format_key_badge(&key, mods)
}

pub fn format_key_badge(key: &str, modifiers: u32) -> String {
    if key.is_empty() || key == "key.keyboard.unknown" {
        return "?".to_owned();
    }
    let mut prefix = String::new();
    if modifiers & 2 != 0 {
        prefix.push_str("Ctrl+");
    }
    if modifiers & 4 != 0 {
        prefix.push_str("Alt+");
    }
    if modifiers & 1 != 0 {
        prefix.push_str("Shift+");
    }
    let short = if let Some(rest) = key.strip_prefix("key.keyboard.") {
        match rest {
            "space" => "SPC".to_owned(),
            "tab" => "TAB".to_owned(),
            "enter" | "keypad.enter" => "ENT".to_owned(),
            "escape" => "ESC".to_owned(),
            "left.shift" => "LSHF".to_owned(),
            "right.shift" => "RSHF".to_owned(),
            "left.control" => "LCTL".to_owned(),
            "right.control" => "RCTL".to_owned(),
            "left.alt" => "LALT".to_owned(),
            "right.alt" => "RALT".to_owned(),
            "grave.accent" => "`".to_owned(),
            "minus" => "-".to_owned(),
            "equal" => "=".to_owned(),
            "left.bracket" => "[".to_owned(),
            "right.bracket" => "]".to_owned(),
            "semicolon" => ";".to_owned(),
            "apostrophe" => "'".to_owned(),
            "comma" => ",".to_owned(),
            "period" => ".".to_owned(),
            "slash" => "/".to_owned(),
            "backslash" => "\\".to_owned(),
            other => other.to_ascii_uppercase(),
        }
    } else if let Some(rest) = key.strip_prefix("key.mouse.") {
        match rest {
            "left" => "M1".to_owned(),
            "right" => "M2".to_owned(),
            "middle" => "M3".to_owned(),
            other => format!("M{}", other.to_ascii_uppercase()),
        }
    } else {
        key.to_ascii_uppercase()
    };
    format!("{prefix}{short}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keybinds_match_and_gate_staff_cleanly() {
        horizon_os::set_baf2_keybinds(Vec::new());
        assert_eq!(ALL_KEYBINDS.len(), 14);
        assert_eq!(match_keybind("key.keyboard.b", 0, false), Some(KEY_ISLANDS));
        assert_eq!(match_keybind("key.keyboard.j", 0, false), Some(KEY_QUESTS));
        assert_eq!(match_keybind("key.keyboard.k", 0, false), Some(KEY_DIRECT_CRAFT));
        assert_eq!(match_keybind("key.keyboard.l", 0, false), Some(KEY_ACHIEVEMENTS));
        assert_eq!(match_keybind("key.keyboard.n", 0, false), Some(KEY_PATCH_NOTES));
        assert_eq!(match_keybind("key.keyboard.g", 0, false), Some(KEY_INTERACT_BLOCK));
        assert_eq!(match_keybind("key.keyboard.m", 0, false), Some(KEY_WILDS_MINIMAP));
        // Zoom is handled via `ClientHost::is_down`, not `match_keybind`
        assert_eq!(match_keybind("key.keyboard.x", 0, false), None);

        // Staff `V` key is strictly invisible / inactive for regular players!
        assert_eq!(match_keybind("key.keyboard.v", 0, false), None);
        assert_eq!(match_keybind("key.keyboard.v", 0, true), Some(KEY_ADMIN_PANEL));

        // Unbound Staff shortcuts never match unknown key
        assert_eq!(match_keybind("key.keyboard.unknown", 0, true), None);

        // Rebinding `admin_panel` to `Shift+F8` works live and updates badge
        horizon_os::set_baf2_keybinds(vec![(
            KEY_ADMIN_PANEL.into(),
            "key.keyboard.f8".into(),
            1,
        )]);
        assert_eq!(match_keybind("key.keyboard.v", 0, true), None);
        assert_eq!(match_keybind("key.keyboard.f8", 0, true), None);
        assert_eq!(match_keybind("key.keyboard.f8", 1, true), Some(KEY_ADMIN_PANEL));
        assert_eq!(match_keybind("key.keyboard.f8", 1, false), None);
        assert_eq!(key_badge(KEY_ADMIN_PANEL), "Shift+F8");
        assert_eq!(format_key_badge("key.keyboard.v", 0), "V");
        assert_eq!(format_key_badge("key.keyboard.unknown", 0), "?");

        // Reset shared test state
        horizon_os::set_baf2_keybinds(Vec::new());
    }

    #[test]
    fn dynamic_input_glyphs_switch_by_mode_and_brand() {
        horizon_os::set_active_input_mode(horizon_os::INPUT_MODE_KBM);
        assert_eq!(key_badge(KEY_DIRECT_CRAFT), "K");

        horizon_os::set_active_input_mode(horizon_os::INPUT_MODE_GAMEPAD);
        horizon_os::set_gamepad_brand(horizon_os::GAMEPAD_BRAND_XBOX);
        assert_eq!(key_badge(KEY_DIRECT_CRAFT), "Y");
        assert_eq!(key_badge(KEY_INTERACT_BLOCK), "LT");

        horizon_os::set_gamepad_brand(horizon_os::GAMEPAD_BRAND_PLAYSTATION);
        assert_eq!(key_badge(KEY_DIRECT_CRAFT), "Tri");
        assert_eq!(key_badge(KEY_INTERACT_BLOCK), "L2");

        horizon_os::set_gamepad_brand(horizon_os::GAMEPAD_BRAND_NINTENDO);
        assert_eq!(key_badge(KEY_DIRECT_CRAFT), "X");
        assert_eq!(key_badge(KEY_INTERACT_BLOCK), "ZL");

        horizon_os::set_active_input_mode(horizon_os::INPUT_MODE_TV_REMOTE);
        assert_eq!(key_badge(KEY_ISLANDS), "MENU");

        horizon_os::set_active_input_mode(horizon_os::INPUT_MODE_TOUCH);
        assert_eq!(key_badge(KEY_QUESTS), "TAP");

        horizon_os::set_active_input_mode(horizon_os::INPUT_MODE_KBM);
        horizon_os::set_gamepad_brand(horizon_os::GAMEPAD_BRAND_GENERIC);
    }
}
