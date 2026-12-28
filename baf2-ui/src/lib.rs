//! Minefactory — 100% Native Horizon / Minecraft WebGPU UI (`baf2_ui`).
//!
//! - **Global Visual Identity**: Authentic Minecraft stone-grey (`#C6C6C6`) beveled frames,
//!   shadowless `#404040` labels, `#8B8B8B` recessed 3D slots, genuine Horizon nine-slice widgets
//!   (`widget/button`, `widget/text_field`, `widget/slider`, `widget/checkbox`, `widget/scroller`),
//!   native furnace flame/progress sprites, native `gui_tooltip`, `blur_behind()`, and real
//!   `minecraft:ui.button.click` audio feedback.
//! - **Recessed Industrial Monitors (`#141824`)**: Mekanism/Create/AE2-style dark recessed screens
//!   embedded cleanly inside `#C6C6C6` frames for luminous telemetry (Reactor 2D slice & thermometer,
//!   Particle Collider 7×7 radar, Battery, Island Power & Water Network graphs).
//! - **21 Slot-Bearing Machines**: Classic Vertical `176×196` Minecraft container (`inventory=(8, 112)`)
//!   with an attached collapsible `150×196` right stone drawer (Recipes accordion, Assembler picker,
//!   Synthesizer 6×6 grid, Mob Farm filter, Power/Water Details).
//! - **5 Dedicated Crafting Benches & 14 Specialized Modals**: Pure `ModScreen` without inventory
//!   clutter; each bench shows strictly its own recipes (no cross-bench tabs).
//! - **Semi-Transparent Native HUD + 3D World Overlays**: Translucent BossBar/Jade/Scoreboard HUD.

mod admin_debug;
mod admin_panel;
mod chat_style;
mod i18n;
mod islands_panel;
mod keybinds;
mod machines;
mod modals;
mod patch_notes;
mod player_profile;
mod quest_guide;
mod quest_hud;
mod quest_sidebar;
mod wilds_minimap;
mod world_overlay;
mod zoom;

use horizon_baf2_proto::{
    ALL_MACHINE_CONTAINER_SPECS, ALL_MACHINE_MENUS, ALL_SLOT_MACHINE_BLOCKS, AdminLabZone,
    AdminUiAction, BAF2_MACHINES_MOD_ID, BAF2_MACHINES_VERSION, BAF2_SYNC_CHANNEL,
    BAF2_UI_MOD_ID, DEBUG_OVERLAY_CELL_BOUNDS, DIM_HUB, DIM_ISLANDS, DIM_WILDS_A, DIM_WILDS_B,
    DIM_WILDS_TRANSIT, HudSync, ISLAND_VOID_DARKEN_START_Y, ISLAND_VOID_WARP_Y, MENU_BURNER_5,
    MAX_CRAFT_TIMES, MENU_DRILL_BURNER_4, ModalKind, PatchNoteEntry, UiAction, WILDS_NODE_EMPTY_HINT,
    WILDS_NO_EDIT_HINT, coupled_slot_refuses, is_baf2_machine_menu,
    is_public_ui_block_in_map, is_wilds_harvest_block, machine_menu_for_block,
    slot_coords_for_menu,
};
use mod_api::__private::native::BuiltMod;
use mod_api::client::hud_layout::PoseOp;
use mod_api::{
    AddPackFindersEvent, BlockEntityPart, BlockPart, ClientChatReceivedEvent, ClientHost,
    ClientLevelUnloadEvent, ClientMiningPredictEvent, ClientPlayerLoggingOutEvent,
    ClientTickPreEvent, CrosshairTarget,
    DimensionTransition, DimensionTransitionScreen, DimensionTransitionScreenDrawEvent,
    DrawContext, Flow, GuiDraw, GuiLayerPostEvent, Hooks, Host, HostSide, IPayloadContext,
    IPayloadHandler, Identifier, InputKeyEvent, KeyAction, MenuContainer, MenuPart, MenuScreenEvent,
    MenuSlotRulesEvent, ModContainer, ModEntry, MouseScrollingEvent, PackFinderError, PackFinders, PackPosition,
    PackRegistration, PackType, PayloadBytes, PayloadHandleError, PayloadId,
    RegisterDimensionTransitionScreenEvent, Registrar, RegistrationContext, RenderLevelStage,
    RenderLevelStageEvent, RightClickBlockEvent, Screen, ScreenCharTypedPreEvent, ScreenEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderBackgroundEvent,
    ScreenRenderPostEvent, Side, SoundPlay, Text, ToastAddEvent, ToastKind, TriState, Zoom,
    ZoomEvent,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub const BUILT: &[BuiltMod] = &[
    BuiltMod {
        id: BAF2_UI_MOD_ID,
        version: BAF2_MACHINES_VERSION,
        side: Side::Client,
    },
    BuiltMod {
        id: BAF2_MACHINES_MOD_ID,
        version: BAF2_MACHINES_VERSION,
        side: Side::Both,
    },
];

// --- NATIVE HORIZON / MINECRAFT STONE-GREY DESIGN SYSTEM + INDUSTRIAL MONITOR ACCENTS ---
pub const MC_BG: u32 = 0xFFC6C6C6;
pub const MC_BG_LIGHT: u32 = 0xFFD8D8D8;
pub const MC_BG_INSET: u32 = 0xFFB4B4B4;
pub const MC_BEVEL_HI: u32 = 0xFFFFFFFF;
pub const MC_BEVEL_LO: u32 = 0xFF555555;
pub const MC_BORDER: u32 = 0xFF000000;
pub const MC_TEXT_DARK: u32 = 0xFF404040;
pub const MC_TEXT_SUB: u32 = 0xFF5A5A5A;
pub const MC_SLOT_BG: u32 = 0xFF8B8B8B;
pub const MC_SLOT_LO: u32 = 0xFF373737;
pub const MC_SLOT_HI: u32 = 0xFFFFFFFF;
pub const MC_SLOT_RED: u32 = 0xFF8A383E;
pub const MC_SLOT_RED_HOV: u32 = 0xFF9C3E45;
pub const MC_SLOT_RED_SEL: u32 = 0xFFA6343C;
pub const MC_MONITOR_BG: u32 = 0xFF141824;
pub const MC_MONITOR_CARD: u32 = 0xFF1D2436;
pub const MC_MONITOR_BORDER: u32 = 0xFF333F59;
pub const MC_SCRIM: u32 = 0x72080A10;

// Official vanilla Horizon GUI sprite keys (verified against horizon-client-render/graphics_style/vanilla.rs)
pub const SPR_BTN: &str = "gui/sprites/widget/button";
pub const SPR_BTN_HI: &str = "gui/sprites/widget/button_highlighted";
pub const SPR_BTN_DIS: &str = "gui/sprites/widget/button_disabled";
pub const SPR_TEXT_FIELD: &str = "gui/sprites/widget/text_field";
pub const SPR_TEXT_FIELD_HI: &str = "gui/sprites/widget/text_field_highlighted";
pub const SPR_CHECKBOX: &str = "gui/sprites/widget/checkbox";
pub const SPR_CHECKBOX_HI: &str = "gui/sprites/widget/checkbox_highlighted";
pub const SPR_CHECKBOX_SEL: &str = "gui/sprites/widget/checkbox_selected";
pub const SPR_CHECKBOX_SEL_HI: &str = "gui/sprites/widget/checkbox_selected_highlighted";
pub const SPR_SLIDER: &str = "gui/sprites/widget/slider";
pub const SPR_SLIDER_HI: &str = "gui/sprites/widget/slider_highlighted";
pub const SPR_SLIDER_HANDLE: &str = "gui/sprites/widget/slider_handle";
pub const SPR_SLIDER_HANDLE_HI: &str = "gui/sprites/widget/slider_handle_highlighted";
pub const SPR_SCROLLER: &str = "gui/sprites/widget/scroller";
pub const SPR_SCROLLER_BG: &str = "gui/sprites/widget/scroller_background";
pub const SPR_SLOT: &str = "gui/sprites/container/slot";
pub const SPR_FURNACE_LIT: &str = "gui/sprites/container/furnace/lit_progress";
pub const SPR_FURNACE_BURN: &str = "gui/sprites/container/furnace/burn_progress";

// Semantic industrial telemetry accents (used inside recessed #141824 monitors & translucent HUD)
pub const BX_STROKE_DARK: u32 = 0xFF101010;
pub const BX_BG_OUTER: u32 = 0xFF1D2540;
pub const BX_BG_HEADER: u32 = 0xFF2E3A66;
pub const BX_CARD_BG: u32 = 0xFF232B40;
pub const BX_CARD_BORDER: u32 = 0xFF424F6D;
pub const BX_INSET_DARK: u32 = 0xFF141824;
pub const BX_SCRIM: u32 = MC_SCRIM;

pub const BX_AMBER: u32 = 0xFFFFB914;
pub const BX_LIME: u32 = 0xFFB6FF3B;
pub const BX_SURPLUS_GREEN: u32 = 0xFF6FE37E;
pub const BX_DRAIN_ORANGE: u32 = 0xFFFF9F52;
pub const BX_CELL_U_WARM: u32 = 0xFFDBFE7B;
pub const BX_CELL_U_MED: u32 = 0xFFB6DE5A;
pub const BX_CELL_U_COOL: u32 = 0xFF98C248;
pub const BX_CELL_GRAPHITE: u32 = 0xFF56585D;
pub const BX_CELL_WATER: u32 = 0xFF3FD0F0;
pub const BX_CELL_AIR: u32 = 0xFF202638;

pub const BX_CYAN: u32 = 0xFF3FD0F0;
pub const BX_CRYO: u32 = 0xFFA8F0FF;
pub const BX_GOLD: u32 = 0xFFF2C94C;
pub const BX_VIOLET: u32 = 0xFF9C4FE8;

pub const BX_SLIDER_BLUE: u32 = 0xFF467EE6;
pub const BX_SLIDER_BLUE_HI: u32 = 0xFF689CF2;
pub const BX_SLIDER_BLUE_LIP: u32 = 0xFF2E5CB3;

pub const BX_SAFE_GREEN: u32 = 0xFF56C96E;
pub const BX_BTN_GREEN: u32 = 0xFF48B86B;
pub const BX_BTN_GREEN_HI: u32 = 0xFF6CD18B;
pub const BX_BTN_GREEN_LIP: u32 = 0xFF2F8C4C;

pub const BX_DANGER_RED: u32 = 0xFFD94C45;
pub const BX_DANGER_RED_HI: u32 = 0xFFE36E6A;
pub const BX_DANGER_RED_LIP: u32 = 0xFFAF322C;

pub const BX_HEAT_BLUE: u32 = 0xFF6192DA;
pub const BX_HEAT_AMBER: u32 = 0xFFD39D43;
pub const BX_HEAT_ORANGE: u32 = 0xFFCE723F;
pub const BX_HEAT_RED: u32 = 0xFFCB463B;

pub const BX_TEXT_WHITE: u32 = 0xFFF4F7FC;
pub const BX_TEXT_MUTED: u32 = 0xFFA6B2C8;
pub const BX_TEXT_DISABLED: u32 = 0xFFA0A0A0;

// High-contrast dark semantic text accents legible on #C6C6C6 Minecraft stone-grey
pub const MC_GREEN_DARK: u32 = 0xFF1A6B2A;
pub const MC_RED_DARK: u32 = 0xFF9E1F1F;
pub const MC_AMBER_DARK: u32 = 0xFF8A5200;
pub const MC_BLUE_DARK: u32 = 0xFF194B8C;
pub const MC_CYAN_DARK: u32 = 0xFF0E5E73;

fn sync_payload_id() -> PayloadId {
    PayloadId(BAF2_SYNC_CHANNEL.to_owned())
}

/// Ensures the adjacent native mod manifests (`baf2_ui` + `baf2_machines`) exist beside the executable
/// (native OS & `wasm32` in-memory VFS).
pub fn ensure_manifest_beside_exe() {
    let exe = horizon_os::env::current_exe().unwrap_or_else(|_| PathBuf::from("/horizon-client"));
    let root = exe.with_file_name("horizon-native-mods");

    let ui_dir = root.join(BAF2_UI_MOD_ID);
    let _ = horizon_os::fs::create_dir_all(ui_dir.join("src"));
    let ui_toml = format!(
        "id = \"{BAF2_UI_MOD_ID}\"\n\
         name = \"Minefactory Native UI\"\n\
         version = \"{BAF2_MACHINES_VERSION}\"\n\
         api = \"0.2\"\n\
         side = \"client\"\n\
         capabilities = [\"registries\"]\n\
         namespaces = [\"baf2_sync\"]\n\n\
         [native]\n\
         game = \"26.3\"\n\
         horizon = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"\n\
         mixins = \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"\n"
    );
    let ui_cargo = format!("[package]\nname = \"{BAF2_UI_MOD_ID}\"\nversion = \"{BAF2_MACHINES_VERSION}\"\n");
    let _ = horizon_os::fs::write(ui_dir.join("horizon-mod.toml"), ui_toml.as_bytes());
    let _ = horizon_os::fs::write(ui_dir.join("Cargo.toml"), ui_cargo.as_bytes());
    let _ = horizon_os::fs::write(ui_dir.join("src/lib.rs"), b"// Built into horizon-game.\n");

    // Shared both-side native mod declaring `baf2_machines:machine` BlockEntityType + 21 ModContainers
    let mach_dir = root.join(BAF2_MACHINES_MOD_ID);
    let _ = horizon_os::fs::create_dir_all(mach_dir.join("src"));
    let mach_toml = format!(
        "id = \"{BAF2_MACHINES_MOD_ID}\"\n\
         name = \"Minefactory Machine Entities\"\n\
         version = \"{BAF2_MACHINES_VERSION}\"\n\
         api = \"0.2\"\n\
         side = \"both\"\n\
         capabilities = [\"registries\"]\n\n\
         [native]\n\
         game = \"26.3\"\n\
         horizon = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"\n\
         mixins = \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"\n"
    );
    let mach_cargo = format!("[package]\nname = \"{BAF2_MACHINES_MOD_ID}\"\nversion = \"{BAF2_MACHINES_VERSION}\"\n");
    let _ = horizon_os::fs::write(mach_dir.join("horizon-mod.toml"), mach_toml.as_bytes());
    let _ = horizon_os::fs::write(mach_dir.join("Cargo.toml"), mach_cargo.as_bytes());
    let _ = horizon_os::fs::write(mach_dir.join("src/lib.rs"), b"// Built into horizon-game.\n");
}

pub fn mod_entry() -> ModEntry {
    ModEntry::new(BAF2_UI_MOD_ID, Box::<Baf2UiMod>::default())
}

pub fn machines_mod_entry() -> ModEntry {
    ModEntry::new(BAF2_MACHINES_MOD_ID, Box::<Baf2MachinesMod>::default())
}

/// Shared `BlockEntityPart` supplying the exact `328x196` vertical native Minecraft container
/// screen geometry (`176x196` main panel + `150x196` attached side drawer, `inv=(8, 112)`)
/// for all 21 slot-bearing BAF2 machines.
struct Baf2MachineScreenPart;

#[mod_api::horizon_part]
impl BlockPart for Baf2MachineScreenPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for Baf2MachineScreenPart {
    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        let menu_id = machine_menu_for_block(event.block)?;
        let slots = slot_coords_for_menu(menu_id)
            .iter()
            .map(|&(sx, sy, _)| Some([sx, sy]))
            .collect();
        Some(Screen {
            width: 328.0,
            height: 196.0,
            slots,
            inventory_x: 8.0,
            inventory_y: 112.0,
            own_labels: true,
            own_background: true,
            ..Default::default()
        })
    }
}

/// Machines with a Coupler whose window is open here. The slot rules read it: they are asked in the
/// middle of a click, on the server and in the client's own guess of it.
static OPEN_COUPLED: Mutex<Vec<([i32; 3], String)>> = Mutex::new(Vec::new());

/// Acquires a mutex without invoking `Atomics.wait` on the browser main thread (`wasm32` `+atomics`),
/// preventing `RuntimeError: Atomics.wait cannot be called in this context` when `ClientSyncHandler`
/// updates UI state concurrently from the network thread.
pub(crate) fn lock_sync<T: ?Sized>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    horizon_os::sync::lock(mutex).unwrap_or_else(|e| e.into_inner())
}

/// Keeps fuel out of a machine that runs on power, so a shift-click never tries its fuel slot.
struct CoupledSlots;

#[mod_api::horizon_part]
impl MenuPart for CoupledSlots {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        let Some(pos) = event.context.pos else {
            return;
        };
        let coupled = lock_sync(&OPEN_COUPLED);
        let Some((_, block_id)) = coupled.iter().find(|(p, _)| *p == pos) else {
            return;
        };
        if coupled_slot_refuses(block_id, event.slot, &event.stack.item().id(host)) {
            event.may_place = false;
        }
    }
}

/// Shared `side = "both"` native mod registering `baf2_machines:machine` `BlockEntityType`
/// and exact `ModContainer` slots for ALL 21 slot-bearing machines identically on client & server!
#[derive(Default)]
struct Baf2MachinesMod;

#[mod_api::__subscriptions]
impl Hooks for Baf2MachinesMod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = registrar
            .block_entity_type("machine")
            .blocks(ALL_SLOT_MACHINE_BLOCKS)
            .build();
        let _ = registrar.block_entity_part(&kind, Baf2MachineScreenPart);
        for menu in [MENU_BURNER_5, MENU_DRILL_BURNER_4] {
            registrar.menu_part(menu, CoupledSlots);
        }
        for spec in ALL_MACHINE_CONTAINER_SPECS {
            let block_key = registrar.block_key(spec.block_id);
            let all_slots: Vec<usize> = (0..spec.slots).collect();
            let mc = ModContainer {
                slots: spec.slots,
                faces: std::array::from_fn(|_| all_slots.clone()),
                inputs: spec.inputs.to_vec(),
                outputs: spec.outputs.to_vec(),
                menu: Some(spec.menu_id.to_owned()),
            };
            registrar.block_container(&block_key, mc);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BxButtonStyle {
    Secondary,
    PrimaryGreen,
    PrimaryBlue,
    PrimaryGold,
    DangerRed,
    ActiveTab,
}

#[derive(Clone)]
pub struct HitButton {
    pub rect: [f32; 4],
    pub kind: ButtonAction,
}

#[derive(Clone)]
pub enum ButtonAction {
    CoreMovesPage(Option<usize>),
    DismissCoreMoves([i32; 3]),
    Send(UiAction),
    ToggleAccordion,
    SelectAccordionRow(usize),
    SwitchBench(String),
    SelectBenchRecipe(&'static str),
    BenchTimesDelta(i32),
    BenchTimesMax(u32),
    ToggleBenchReadyFirst,
    SetBenchRepairTab(bool),
    FocusSearch,
    ClearSearch,
    TerminalCategory(u8),
    TerminalSetStoreMode(bool),
    TerminalToggleSort,
    SelectTerminalItem(usize),
    SelectQuestTier(u32),
    /// Pins/unpins the full-height Quests Sidebar so it stays visible while playing.
    ToggleQuestSidebarPin,
    /// Closes the Quests Sidebar completely (unpins & closes interactive screen).
    QuestSidebarClose,
    /// Toggles accordion expansion for a specific quest card inside the Quests Sidebar.
    ToggleQuestExpanded(String),
    /// Expands or collapses the completed quests section at the bottom of an open tier.
    ToggleQuestCompletedSection,
    SelectAchievementTab(u8),
    /// Switches the open `ModScreen` to the patch notes journal.
    OpenPatchNotes,
    /// Switches the active category filter tab inside `ModalKind::PatchNotes` (`0..=4`).
    SelectPatchNotesTab(u8),
    /// Opens the role-filtered Staff & Admin Lab panel (`F8`, Staff only).
    OpenAdminPanel,
    /// Switches the active section in `ModalKind::AdminPanel` (0..=6).
    SelectAdminTab(u8),
    /// Internal interactive action inside `ModalKind::AdminPanel` V2.
    Admin(admin_panel::AdminAction),
    /// Internal interactive action inside the revamped native `(B)` Multi-Island Console (`ADR-0021`).
    IslandPanel(islands_panel::IslandPanelAction),
    /// Switches between Social (0) and Staff/Admin (1) tabs inside `ModalKind::PlayerProfile`.
    SelectProfileTab(u8),
    /// Closes the native modal and opens Horizon's `ChatScreen` prefilled with `String`.
    ProfileOpenChatPrefill(String),
    /// Expands or collapses the 1-click Report reason drawer inside `ModalKind::PlayerProfile`.
    ProfileToggleReportDrawer,
    /// Two-click guarded quick sanction inside the Staff/Admin tab of `ModalKind::PlayerProfile`.
    ProfileQuickSanction {
        target: String,
        kind: String,
        duration_secs: Option<u64>,
        reason: String,
    },
    /// Jumps directly to `ModalKind::AdminPanel` Players tab pre-targeted at `String`.
    ProfileOpenAdminTargeted(String),
    /// Jumps directly to `ModalKind::AdminPanel` Islands tab and requests snapshots for `island_id`.
    ProfileInspectIsland(String),
    ReactorLayerDelta(i32),
    ReactorTakeApartClick([i32; 3]),
    BatteryTakeApartClick([i32; 3]),
    CloseModScreen,
    CloseContainerScreen,
}

/// Seamless Map Îles -> The Wilds abyssal free-fall visual illusion phase (`ADR-0012`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SkyfallPhase {
    #[default]
    Idle,
    /// Descending below the Skyblock islands on Map Îles: smooth `blue sky -> pitch black`.
    IslandsDescent,
    /// Holding pure pitch-black `#000000` for ~8 ticks after dimension swap so nearby Wilds chunks
    /// finish meshing on the GPU before the reverse sky reveal starts (zero flash, zero pop-in!).
    WildsHold { ticks_left: u8, surface_y: f32 },
    /// Reverse free-fall in The Wilds (`surface+110 -> surface+34`): smooth `pitch black -> blue sky`.
    WildsReveal { surface_y: f32, elapsed_ticks: u16 },
}

pub const ABYSS_SKYFALL_SCREEN_ID: &str = "baf2_ui:abyss_skyfall";

/// Solar Pop, the game's own look for base-game blocks, items and HUD: a resource pack that
/// `baf2-mod/generate_baf2_hmod.py` embeds in `baf2.hmod` (`texture-pack/build.py`, `EMBED`).
/// A mod may not ship files under `assets/minecraft/`, so the pack lives in the mod's own
/// namespace and is registered here as a bundled pack.
pub const SOLAR_POP_PACK: &str = "baf2:assets/baf2/resourcepacks/solar_pop";

/// A warning where it can be read: the browser's console in the web client (std's stderr goes
/// nowhere there), stderr on native.
fn warn(message: &str) {
    #[cfg(all(target_arch = "wasm32", any(target_feature = "atomics", horizon_web_single_thread)))]
    horizon_os::web::console(2, message);
    #[cfg(not(all(target_arch = "wasm32", any(target_feature = "atomics", horizon_web_single_thread))))]
    eprintln!("{message}");
}

/// Registers Solar Pop as an always-active, hidden client pack: every player gets it with
/// nothing to install or select, and it cannot be switched off in Resource Packs. It enters
/// at the bottom of the selection, so a pack the player adds themselves still wins.
pub fn register_solar_pop<P: PackFinders + ?Sized>(packs: &mut P) -> Result<(), PackFinderError> {
    if packs.pack_type() != PackType::ClientResources {
        return Ok(());
    }
    let location = Identifier::parse(SOLAR_POP_PACK).map_err(|_| PackFinderError::InvalidPath)?;
    let title = Text::literal("Solar Pop");
    let mut pack = PackRegistration::new(location, PackType::ClientResources, title);
    pack.always_active = true;
    pack.hidden = true;
    pack.position = PackPosition::Bottom;
    packs.add_pack_finders(pack)
}

pub struct ClientUiState {
    pub core_moves_page: Option<usize>,
    pub hud: HudSync,
    pub has_sync: bool,
    pub active_modal: ModalKind,
    pub last_modal_seq: u32,
    pub active_bench_id: String,
    /// The recipe shown at the bench; `None` picks the first of the list, the mission's.
    pub bench_selected: Option<&'static str>,
    pub bench_times: u32,
    pub bench_ready_first: bool,
    pub bench_repair_tab: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub modal_scroll: f32,
    pub modal_max_scroll: f32,
    pub modal_clip_rect: Option<[f32; 4]>,
    pub modal_scrollbar_rect: Option<[f32; 4]>,
    pub dragging_modal_scrollbar: bool,
    pub accordion_scroll: f32,
    pub accordion_max_scroll: f32,
    pub accordion_collapsed: bool,
    pub accordion_clip_rect: Option<[f32; 4]>,
    pub selected_accordion_row: usize,
    pub last_machine_pos: Option<[i32; 3]>,
    pub terminal_category: u8,
    pub terminal_store_mode: bool,
    pub terminal_sort_alpha: bool,
    pub terminal_selected: usize,
    pub quest_tier_tab: u32,
    pub reactor_layer: usize,
    pub reactor_max_layer: usize,
    pub take_apart_confirm_ticks: u8,
    pub battery_take_apart_ticks: u8,
    pub dragging_reactor_slider: bool,
    pub reactor_slider_preview_pct: Option<u8>,
    pub reactor_slider_hold_ticks: u8,
    pub reactor_slider_rect: Option<[f32; 4]>,
    pub reactor_slider_track_x: f32,
    pub reactor_slider_track_w: f32,
    pub reactor_origin_pos: Option<[i32; 3]>,
    pub active_buttons: Vec<HitButton>,
    /// Spatial D-pad / keyboard-only focus index over `active_buttons` (`ADR-0019` gamepad/TV/a11y).
    pub focused_button_idx: Option<usize>,
    pub machine_protected_rects: Vec<[f32; 4]>,
    /// Where a Coupler held on the cursor can be dropped in the open machine: its pill and the fuel
    /// slot it takes over.
    pub coupler_drop_rects: Vec<[f32; 4]>,
    pub docked_inv_rect: Option<[f32; 4]>,
    pub swallowed_press: bool,
    pub flash_rect: Option<([f32; 4], u8)>,
    pub pending_tooltip: Option<(Vec<Text>, [f32; 2])>,
    pub pending_actions: Vec<UiAction>,
    pub close_mod_screen: bool,
    pub close_container_screen: bool,
    pub open_mod_screen_now: bool,
    pub open_mod_guard_ticks: u8,
    pub last_hover_pos: Option<[i32; 3]>,
    pub last_hover_entity: Option<u32>,
    pub tick_counter: u32,
    pub last_wilds_transition_seq: u32,
    pub wilds_banner_ticks: u16,
    pub deferred_wilds_banner: bool,
    pub last_achievement_seq: u32,
    pub achievement_toast_ticks: u16,
    /// Ticks left of the local anti-grief hint shown when this client suppresses a ghost dig
    /// or block placement in a protected zone.
    pub wilds_hint_ticks: u16,
    /// That local anti-grief hint text (cleared cleanly once `wilds_hint_ticks` expires).
    pub wilds_hint: String,
    pub achievement_category_tab: u8,
    /// The patch notes of the server's build, as last sent (`HudSync::patch_notes`).
    pub server_patch_notes: Vec<PatchNoteEntry>,
    /// Authoritative manifest epoch accompanying `server_patch_notes`.
    pub server_patch_notes_epoch: String,
    /// Active category filter tab in `ModalKind::PatchNotes` (`0 = All`, `1..=4 = categories`).
    pub patch_notes_tab: u8,
    /// Word-wrapped patch notes journal, kept until width/language/filter/manifest changes.
    pub patch_notes_layout: Option<patch_notes::JournalLayout>,
    pub skyfall_phase: SkyfallPhase,
    pub skyfall_abyss: f32,
    pub skyfall_veil: f32,
    pub last_skyfall_reveal_seq: u32,
    pub last_synced_dynamic_rd: Option<(bool, u64)>,
    pub last_synced_auto_step: Option<(bool, u64)>,
    pub last_synced_quest_guide_3d: Option<(bool, u64)>,
    pub last_synced_quest_sounds: Option<bool>,
    /// What changed on the quest HUD lately: a new mission, a new step, a gain, a banner.
    pub quest_anim: quest_hud::QuestHudAnim,
    /// Full-height right-docked Quests Sidebar animation, pin & accordion state.
    pub quest_sidebar: quest_sidebar::QuestSidebarState,
    /// Active section index in `ModalKind::AdminPanel` (Staff only, `0..=6`, default `0 = Moi`).
    pub admin_tab: u8,
    /// Full-frame In-Game Admin Console V2 state (inputs, selection, inline 5s confirm).
    pub admin: admin_panel::AdminConsoleState,
    /// Revamped native `(B)` Multi-Island & Travel Console V2 state (`ADR-0021`).
    pub islands_ui: islands_panel::IslandPanelState,
    /// Active tab in `ModalKind::PlayerProfile` (`0 = Social`, `1 = Staff/Admin` for Mod/Admin).
    pub profile_tab: u8,
    /// Whether the 1-click quick-report drawer is expanded in `ModalKind::PlayerProfile`.
    pub profile_report_open: bool,
    /// Two-click confirmation state `(kind, duration_secs, ticks_left)` for Staff quick sanctions.
    pub profile_confirm_sanction: Option<(String, Option<u64>, u8)>,
    /// Smooth camera zoom state (`key.baf2_ui.zoom`, default `X`).
    pub zoom: zoom::ZoomState,
    /// Active display mode of the native Wilds minimap (`Compact` default -> `Normal` -> `Dezoom`,
    /// cycled by `[M]` and persisted in SQLite `player_prefs`).
    pub wilds_minimap_mode: wilds_minimap::WildsMinimapMode,
    /// True once the persisted server `wilds_minimap_mode` has been hydrated for the session.
    pub wilds_minimap_mode_hydrated: bool,
    /// Short anti-flicker grace ticks after a local `[M]` toggle so in-flight HUD packets never revert it.
    pub wilds_minimap_mode_lock_ticks: u16,
    /// Cached `BiomeMap` & coalesced span tables for the native Wilds minimap.
    pub wilds_minimap_cache: wilds_minimap::WildsMinimapCache,
}

impl Default for ClientUiState {
    fn default() -> Self {
        Self {
            hud: HudSync::default(),
            has_sync: false,
            active_modal: ModalKind::Islands,
            last_modal_seq: 0,
            active_bench_id: "minecraft:crafting_table".into(),
            bench_selected: None,
            bench_times: 1,
            bench_ready_first: true,
            bench_repair_tab: false,
            search_query: String::new(),
            search_focused: false,
            modal_scroll: 0.0,
            modal_max_scroll: 0.0,
            modal_clip_rect: None,
            modal_scrollbar_rect: None,
            dragging_modal_scrollbar: false,
            accordion_scroll: 0.0,
            accordion_max_scroll: 0.0,
            accordion_collapsed: false,
            accordion_clip_rect: None,
            selected_accordion_row: 0,
            last_machine_pos: None,
            terminal_category: 0,
            terminal_store_mode: false,
            terminal_sort_alpha: false,
            terminal_selected: 0,
            quest_tier_tab: 1,
            reactor_layer: 0,
            reactor_max_layer: 0,
            take_apart_confirm_ticks: 0,
            battery_take_apart_ticks: 0,
            dragging_reactor_slider: false,
            reactor_slider_preview_pct: None,
            reactor_slider_hold_ticks: 0,
            reactor_slider_rect: None,
            reactor_slider_track_x: 0.0,
            reactor_slider_track_w: 160.0,
            reactor_origin_pos: None,
            active_buttons: Vec::new(),
            focused_button_idx: None,
            machine_protected_rects: Vec::new(),
            coupler_drop_rects: Vec::new(),
            docked_inv_rect: None,
            swallowed_press: false,
            flash_rect: None,
            pending_tooltip: None,
            pending_actions: Vec::new(),
            close_mod_screen: false,
            close_container_screen: false,
            open_mod_screen_now: false,
            open_mod_guard_ticks: 0,
            last_hover_pos: None,
            last_hover_entity: None,
            tick_counter: 0,
            last_wilds_transition_seq: 0,
            wilds_banner_ticks: 0,
            deferred_wilds_banner: false,
            last_achievement_seq: 0,
            achievement_toast_ticks: 0,
            wilds_hint_ticks: 0,
            wilds_hint: String::new(),
            achievement_category_tab: 0,
            server_patch_notes: Vec::new(),
            server_patch_notes_epoch: String::new(),
            patch_notes_tab: 0,
            core_moves_page: None,
            patch_notes_layout: None,
            skyfall_phase: SkyfallPhase::Idle,
            skyfall_abyss: 0.0,
            skyfall_veil: 0.0,
            last_skyfall_reveal_seq: 0,
            last_synced_dynamic_rd: None,
            last_synced_auto_step: None,
            last_synced_quest_guide_3d: None,
            last_synced_quest_sounds: None,
            quest_anim: quest_hud::QuestHudAnim::default(),
            quest_sidebar: quest_sidebar::QuestSidebarState::default(),
            admin_tab: 0,
            admin: admin_panel::AdminConsoleState::default(),
            islands_ui: islands_panel::IslandPanelState::default(),
            profile_tab: 0,
            profile_report_open: false,
            profile_confirm_sanction: None,
            zoom: zoom::ZoomState::default(),
            wilds_minimap_mode: wilds_minimap::WildsMinimapMode::Compact,
            wilds_minimap_mode_hydrated: false,
            wilds_minimap_mode_lock_ticks: 0,
            wilds_minimap_cache: wilds_minimap::WildsMinimapCache::default(),
        }
    }
}

impl ClientUiState {
    /// Cleanly resets all session/account UI & skyfall state on disconnect/logout (`P1-36`).
    pub fn reset_session(&mut self) {
        *self = Self::default();
        horizon_os::set_skyfall_abyss(0.0);
        horizon_os::set_mod_text_input_active(false);
        horizon_os::set_staff_ui_visible(false);
    }
}

// A finished hand-delivery dismisses its own panel. Partial deposits, other
// viewers, and a different panel opened in the meantime stay where they are.
fn reveal_core(active: ModalKind, previous: &HudSync, next: &HudSync) -> bool {
    active == ModalKind::HomesteadCore
        && previous.open_modal == ModalKind::HomesteadCore
        && next.open_modal == ModalKind::None
        && next.core_tier > previous.core_tier
}

struct ClientSyncHandler {
    state: Arc<Mutex<ClientUiState>>,
}

impl IPayloadHandler for ClientSyncHandler {
    fn handle(
        &self,
        payload: PayloadBytes,
        _: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        let mut sync: HudSync = serde_json::from_slice(&payload.0)
            .map_err(|e| PayloadHandleError::Failed(format!("bad HudSync json: {e}")))?;
        *lock_sync(&OPEN_COUPLED) = sync
            .open_block
            .iter()
            .filter(|open| open.block_id == "baf2:coolant_mixer" || open.electrified || open.coupler_level > 0)
            .map(|open| (open.pos, open.block_id.clone()))
            .collect();
        {
            let mut st = lock_sync(&self.state);
            // Sent once when the journal opens: an empty list means "not sent", not "no notes".
            let sent_notes = std::mem::take(&mut sync.patch_notes);
            let sent_epoch = std::mem::take(&mut sync.patch_notes_epoch);
            if !sent_notes.is_empty()
                && (sent_notes != st.server_patch_notes || sent_epoch != st.server_patch_notes_epoch)
            {
                st.server_patch_notes = sent_notes;
                st.server_patch_notes_epoch = sent_epoch;
                st.patch_notes_layout = None;
            }
            // Steady 2 Hz HUD syncs omit the 89-quest list when unchanged for this island (`P0-17`):
            // carry forward the previously received list when `sync.quests` is empty.
            if sync.quests.is_empty() && !st.hud.quests.is_empty() {
                sync.quests = std::mem::take(&mut st.hud.quests);
            }
            if reveal_core(st.active_modal, &st.hud, &sync) {
                st.open_mod_screen_now = false;
                st.open_mod_guard_ticks = 0;
                st.close_mod_screen = true;
            }
            let seq_changed = sync.open_modal_seq != st.last_modal_seq && sync.open_modal != ModalKind::None;
            if seq_changed {
                st.core_moves_page = None;
                st.last_modal_seq = sync.open_modal_seq;
                st.active_modal = sync.open_modal;
                if !sync.open_bench_id.is_empty() {
                    st.active_bench_id = sync.open_bench_id.clone();
                }
                if sync.open_modal == ModalKind::Quests {
                    let mut tab = st.quest_tier_tab;
                    let mut scroll = st.modal_scroll;
                    st.quest_sidebar
                        .on_open_interactive(sync.core_tier, &mut tab, &mut scroll);
                    st.quest_tier_tab = tab;
                    st.modal_scroll = scroll;
                } else {
                    st.modal_scroll = 0.0;
                }
                st.search_query.clear();
                st.search_focused = false;
                horizon_os::set_mod_text_input_active(false);
                st.bench_selected = None;
                st.bench_times = 1;
                st.bench_repair_tab = false;
                st.terminal_selected = 0;
                st.flash_rect = None;
                st.focused_button_idx = None;
                if sync.open_modal == ModalKind::PlayerProfile {
                    st.profile_tab = 0;
                    st.profile_report_open = false;
                    st.profile_confirm_sanction = None;
                }
                if sync.open_modal == ModalKind::Islands {
                    st.islands_ui.reset_transient_on_close();
                    if sync.island_hub.is_none() {
                        st.pending_actions.push(UiAction::RequestIslandHub);
                    }
                }
                st.open_mod_screen_now = true;
                st.open_mod_guard_ticks = 4;
            }
            if sync.skyfall_reveal_seq != 0 && sync.skyfall_reveal_seq != st.last_skyfall_reveal_seq {
                st.last_skyfall_reveal_seq = sync.skyfall_reveal_seq;
                let surf = if sync.skyfall_surface_y > 1.0 {
                    sync.skyfall_surface_y
                } else {
                    68.0
                };
                if !matches!(st.skyfall_phase, SkyfallPhase::WildsReveal { .. }) {
                    st.skyfall_phase = SkyfallPhase::WildsHold {
                        ticks_left: 4,
                        surface_y: surf,
                    };
                    st.skyfall_abyss = 1.0;
                    st.skyfall_veil = 1.0;
                    horizon_os::set_skyfall_abyss(1.0);
                }
            }
            if let Some(ref wh) = sync.wilds_hud
                && wh.in_wilds
            {
                if !st.wilds_minimap_mode_hydrated || st.wilds_minimap_mode_lock_ticks == 0 {
                    st.wilds_minimap_mode = wilds_minimap::WildsMinimapMode::from_u8(wh.minimap_mode);
                    st.wilds_minimap_mode_hydrated = true;
                }
                if wh.transition_seq != 0 && wh.transition_seq != st.last_wilds_transition_seq {
                    st.last_wilds_transition_seq = wh.transition_seq;
                    if matches!(
                        st.skyfall_phase,
                        SkyfallPhase::WildsHold { .. } | SkyfallPhase::WildsReveal { .. }
                    ) && st.skyfall_abyss > 0.25
                    {
                        st.deferred_wilds_banner = true;
                        st.wilds_banner_ticks = 0;
                    } else {
                        st.deferred_wilds_banner = false;
                        st.wilds_banner_ticks = world_overlay::WILDS_BANNER_DURATION_TICKS;
                    }
                }
            } else {
                st.wilds_banner_ticks = 0;
                st.deferred_wilds_banner = false;
                st.last_wilds_transition_seq = 0;
            }
            if let Some(ref toast) = sync.achievement_toast
                && toast.seq != 0
                && toast.seq != st.last_achievement_seq
            {
                st.last_achievement_seq = toast.seq;
                st.achievement_toast_ticks = world_overlay::ACHIEVEMENT_TOAST_DURATION_TICKS;
            }
            st.quest_anim.observe(&sync);
            {
                let mut tab = st.quest_tier_tab;
                let mut scroll = st.modal_scroll;
                st.quest_sidebar.observe_sync(&sync, &mut tab, &mut scroll);
                st.quest_tier_tab = tab;
                st.modal_scroll = scroll;
            }
            horizon_os::set_staff_ui_visible(sync.staff.is_some());
            // `island_hub` is pushed on demand (`UiAction::RequestIslandHub`): preserve the latest
            // rich snapshot across periodic 2 Hz `HudSync` ticks where `island_hub` is `None`.
            if sync.island_hub.is_none() {
                sync.island_hub = st.hud.island_hub.take();
            }
            st.hud = sync;
            st.has_sync = true;
            if st.wilds_hint_ticks > 0 && st.hud.status_toast.is_none() {
                st.hud.status_toast = Some(st.wilds_hint.to_owned());
            }
        }
        Ok(())
    }
}

/// How long the Wild's "nothing is broken here" line stays up after a dig that was not started
/// (2.5 s).
const WILDS_HINT_TICKS: u16 = 50;

impl ClientUiState {
    /// Whether the server last said this player stands in the Wild.
    fn in_wilds(&self) -> bool {
        self.hud.wilds_hud.as_ref().is_some_and(|wh| wh.in_wilds)
            || self.hud.current_map == "wilds"
    }

    /// Shows a short client-side anti-grief toast without overwriting a live server toast.
    fn show_local_antigrief_hint(&mut self, hint: &str) {
        if !horizon_os::minefactory_options().antigrief_toasts {
            return;
        }
        if self.hud.status_toast.is_none()
            || self.hud.status_toast.as_deref() == Some(self.wilds_hint.as_str())
        {
            self.hud.status_toast = Some(hint.to_owned());
        }
        self.wilds_hint.clear();
        self.wilds_hint.push_str(hint);
        self.wilds_hint_ticks = WILDS_HINT_TICKS;
    }
}

/// Evaluates whether the client should suppress local ghost block breaking/placing at `pos`
/// based on the latest authoritative `HudSync::edit_permission` (with clean fallback to
/// `current_map` when connected to an older server).
pub(crate) fn client_edit_refusal_at(hud: &HudSync, pos: [i32; 3]) -> Option<&str> {
    if let Some(ref perm) = hud.edit_permission {
        return perm.refusal_at(pos);
    }
    match hud.current_map.as_str() {
        "hub" => Some("Hub communautaire protégé (anti-grief)"),
        "transit" => Some("Zone de transit protégée"),
        "wilds" => Some(WILDS_NO_EDIT_HINT),
        _ => None,
    }
}

fn client_block_id_at(host: &dyn ClientHost, current_map: &str, pos: [i32; 3]) -> Option<String> {
    let dims: &[&str] = match current_map {
        "hub" => &[DIM_HUB],
        "transit" => &[DIM_WILDS_TRANSIT],
        "wilds" => &[DIM_WILDS_A, DIM_WILDS_B],
        "islands" => &[DIM_ISLANDS],
        _ => &[DIM_ISLANDS, DIM_HUB, DIM_WILDS_A, DIM_WILDS_B, DIM_WILDS_TRANSIT],
    };
    dims.iter()
        .find_map(|dim| host.level(dim))
        .and_then(|lvl| lvl.block(host, pos))
        .map(|k| k.id(host))
}

/// Vertical Native Horizon `BlockEntity` Machine `MenuPart` (`328x196`, `inventory=(8, 112)`).
struct Baf2HorizontalMenuPart(&'static str);

#[mod_api::horizon_part]
impl MenuPart for Baf2HorizontalMenuPart {
    fn menu_screen(&self, _: &dyn ClientHost, event: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        if event.menu != self.0 {
            return None;
        }
        let slots = slot_coords_for_menu(self.0)
            .iter()
            .map(|&(sx, sy, _)| Some([sx, sy]))
            .collect();
        Some(Screen {
            width: 328.0,
            height: 196.0,
            slots,
            inventory_x: 8.0,
            inventory_y: 112.0,
            own_labels: true,
            own_background: true,
            ..Default::default()
        })
    }
}

#[derive(Default)]
struct Baf2UiMod {
    state: Arc<Mutex<ClientUiState>>,
}

fn send_now(host: &mut dyn ClientHost, action: &UiAction) {
    if let Ok(bytes) = serde_json::to_vec(action) {
        let _ = host.send_payload_to_server(&sync_payload_id(), PayloadBytes(bytes));
    }
}

fn push_reactor_power_pct(actions: &mut Vec<UiAction>, pos: [i32; 3], pct: u8) {
    actions.retain(|a| !matches!(a, UiAction::ReactorSetPowerPct { .. }));
    actions.push(UiAction::ReactorSetPowerPct { pos, power_pct: pct });
}

// =========================================================================
// SHARED DRAWING PRIMITIVES
// =========================================================================

pub fn point_in(p: [f32; 2], r: [f32; 4]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
}

pub fn fmt_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() && max_chars >= 2 {
        let trimmed: String = out.chars().take(max_chars - 1).collect();
        format!("{trimmed}…")
    } else {
        out
    }
}

pub fn scaled_text_width(draw: &dyn DrawContext, text: &str, scale: f32, bold: bool) -> f32 {
    let base = draw.text_width(text) + if bold { text.chars().count() as f32 } else { 0.0 };
    base * scale
}

/// Fit a native label by the font metrics at the scale it will be drawn.
pub(crate) fn fit_scaled_ellipsis(
    draw: &dyn DrawContext,
    text: &str,
    max_w: f32,
    scale: f32,
    bold: bool,
) -> String {
    if scaled_text_width(draw, text, scale, bold) <= max_w {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    while !out.is_empty() && scaled_text_width(draw, &format!("{}…", out.trim_end()), scale, bold) > max_w {
        out.pop();
    }
    format!("{}…", out.trim_end())
}

pub fn draw_scaled_text(
    draw: &mut dyn DrawContext,
    text: &str,
    at: [f32; 2],
    scale: f32,
    argb: u32,
    bold: bool,
    shadow: bool,
) {
    if text.is_empty() {
        return;
    }
    if (scale - 1.0).abs() < 0.01 && !bold {
        draw.text(text, at, argb, shadow);
        return;
    }
    let mut comp = Text::literal(text);
    if bold {
        comp.style.bold = Some(true);
    }
    let draws = [
        GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)]),
        GuiDraw::Text {
            text: comp,
            x: 0,
            y: 0,
            color: argb,
            shadow,
        },
        GuiDraw::Pop,
    ];
    let _ = draw.gui_paint(&draws);
}

pub fn draw_item_id(host: &dyn ClientHost, draw: &mut dyn DrawContext, id: &str, at: [f32; 2], size: f32) {
    let ident = if let Some((ns, path)) = id.split_once(':') {
        Identifier::from_parts(ns, path).ok()
    } else {
        Identifier::from_parts("minecraft", id).ok()
    };
    if let Some(ident) = ident
        && let Some(key) = host.item_key(&ident)
    {
        let _ = draw.item(key, at, size);
    }
}

pub fn draw_rect_outline(draw: &mut dyn DrawContext, r: [f32; 4], t: f32, col: u32) {
    draw.fill([r[0], r[1], r[2], t], col);
    draw.fill([r[0], r[1] + r[3] - t, r[2], t], col);
    draw.fill([r[0], r[1], t, r[3]], col);
    draw.fill([r[0] + r[2] - t, r[1], t, r[3]], col);
}

pub fn draw_dashed_outline(draw: &mut dyn DrawContext, r: [f32; 4], col: u32) {
    let step: f32 = 6.0;
    let dash: f32 = 3.5;
    let mut cx = r[0];
    while cx < r[0] + r[2] {
        let w = dash.min(r[0] + r[2] - cx);
        draw.fill([cx, r[1], w, 1.0], col);
        draw.fill([cx, r[1] + r[3] - 1.0, w, 1.0], col);
        cx += step;
    }
    let mut cy = r[1];
    while cy < r[1] + r[3] {
        let h = dash.min(r[1] + r[3] - cy);
        draw.fill([r[0], cy, 1.0, h], col);
        draw.fill([r[0] + r[2] - 1.0, cy, 1.0, h], col);
        cy += step;
    }
}

// =========================================================================
// NATIVE HORIZON / MINECRAFT #C6C6C6 DRAWING PRIMITIVES
// =========================================================================

/// Authentic Minecraft beveled stone-grey (`#C6C6C6`) container window with notched 1px `#000000`
/// outer edge, 2px `#FFFFFF` top/left highlight, 2px `#555555` bottom/right shadow, and optional
/// shadowless `#404040` title.
pub fn draw_mc_window(draw: &mut dyn DrawContext, rect: [f32; 4], title: &str) {
    let [x, y, w, h] = rect;
    // Outer 1px black Minecraft rounded-corner border
    draw.fill([x + 2.0, y, w - 4.0, 1.0], MC_BORDER);
    draw.fill([x + 2.0, y + h - 1.0, w - 4.0, 1.0], MC_BORDER);
    draw.fill([x, y + 2.0, 1.0, h - 4.0], MC_BORDER);
    draw.fill([x + w - 1.0, y + 2.0, 1.0, h - 4.0], MC_BORDER);
    // Corner pixels
    draw.fill([x + 1.0, y + 1.0, 1.0, 1.0], MC_BORDER);
    draw.fill([x + w - 2.0, y + 1.0, 1.0, 1.0], MC_BORDER);
    draw.fill([x + 1.0, y + h - 2.0, 1.0, 1.0], MC_BORDER);
    draw.fill([x + w - 2.0, y + h - 2.0, 1.0, 1.0], MC_BORDER);

    // Stone-grey body
    draw.fill([x + 1.0, y + 2.0, w - 2.0, h - 4.0], MC_BG);
    draw.fill([x + 2.0, y + 1.0, w - 4.0, h - 2.0], MC_BG);

    // 2px crisp white top & left bevel highlight
    draw.fill([x + 2.0, y + 1.0, w - 4.0, 2.0], MC_BEVEL_HI);
    draw.fill([x + 1.0, y + 2.0, 2.0, h - 4.0], MC_BEVEL_HI);

    // 2px crisp dark-grey bottom & right bevel shadow
    draw.fill([x + 2.0, y + h - 3.0, w - 4.0, 2.0], MC_BEVEL_LO);
    draw.fill([x + w - 3.0, y + 2.0, 2.0, h - 4.0], MC_BEVEL_LO);
    // Clean neutral stone blend at bottom-left & top-right bevel junctions
    draw.fill([x + 1.0, y + h - 3.0, 2.0, 1.0], MC_BG);
    draw.fill([x + w - 3.0, y + 1.0, 1.0, 2.0], MC_BG);

    if !title.is_empty() {
        draw_scaled_text(draw, title, [x + 8.0, y + 7.0], 0.94, MC_TEXT_DARK, false, false);
    }
}

/// Recessed stone groove inside a `#C6C6C6` window (`#B4B4B4` interior, `#555555` top/left, `#FFFFFF` bottom/right).
pub fn draw_mc_panel_inset(draw: &mut dyn DrawContext, rect: [f32; 4], fill_override: Option<u32>, rail: Option<u32>) {
    let [x, y, w, h] = rect;
    draw.fill(rect, fill_override.unwrap_or(MC_BG_INSET));
    draw.fill([x, y, w, 1.0], MC_BEVEL_LO);
    draw.fill([x, y, 1.0, h], MC_BEVEL_LO);
    draw.fill([x, y + h - 1.0, w, 1.0], MC_BEVEL_HI);
    draw.fill([x + w - 1.0, y, 1.0, h], MC_BEVEL_HI);
    if let Some(rc) = rail {
        draw.fill([x + 1.0, y + 1.0, 2.5, (h - 2.0).max(1.0)], rc);
    }
}

/// Raised light-stone card inside a `#C6C6C6` window (for interactive list entries & quest rows).
pub fn draw_mc_stone_card(
    draw: &mut dyn DrawContext,
    rect: [f32; 4],
    bg_override: Option<u32>,
    border_override: Option<u32>,
    rail: Option<u32>,
) {
    let [x, y, w, h] = rect;
    draw.fill(rect, bg_override.unwrap_or(MC_BG_LIGHT));
    if let Some(bc) = border_override {
        draw_rect_outline(draw, rect, 1.0, bc);
    } else {
        draw.fill([x, y, w, 1.0], MC_BEVEL_HI);
        draw.fill([x, y, 1.0, h], MC_BEVEL_HI);
        draw.fill([x, y + h - 1.0, w, 1.0], MC_BEVEL_LO);
        draw.fill([x + w - 1.0, y, 1.0, h], MC_BEVEL_LO);
    }
    if let Some(rc) = rail {
        draw.fill([x + 1.0, y + 1.0, 2.5, (h - 2.0).max(1.0)], rc);
    }
}

/// Recessed dark industrial monitor (`#141824` bordered by Minecraft `#373737`/`#FFFFFF` inset bevel)
/// embedded inside a `#C6C6C6` frame (Mekanism / Create / AE2 style) for luminous telemetry.
pub fn draw_mc_monitor(draw: &mut dyn DrawContext, rect: [f32; 4], rail: Option<u32>) {
    let [x, y, w, h] = rect;
    draw.fill(rect, MC_MONITOR_BG);
    draw.fill([x, y, w, 1.0], MC_SLOT_LO);
    draw.fill([x, y, 1.0, h], MC_SLOT_LO);
    draw.fill([x, y + h - 1.0, w, 1.0], MC_SLOT_HI);
    draw.fill([x + w - 1.0, y, 1.0, h], MC_SLOT_HI);
    if let Some(rc) = rail {
        draw.fill([x + 1.0, y + 1.0, 2.5, (h - 2.0).max(1.0)], rc);
    }
}

/// Authentic Minecraft recessed 3D slot (`#8B8B8B` interior, `#373737` top/left, `#FFFFFF` bottom/right).
/// Uses vanilla `gui/sprites/container/slot` when standard `18×18` untinted, or crisp beveled tint for special states.
pub fn draw_mc_slot(draw: &mut dyn DrawContext, rect: [f32; 4], bg_override: Option<u32>) {
    let [x, y, w, h] = rect;
    if bg_override.is_none()
        && (w - 18.0).abs() < 0.2
        && (h - 18.0).abs() < 0.2
        && draw.sprite(SPR_SLOT, [0.0, 0.0, 18.0, 18.0], rect, None)
    {
        return;
    }
    draw.fill(rect, bg_override.unwrap_or(MC_SLOT_BG));
    draw.fill([x, y, w - 1.0, 1.0], MC_SLOT_LO);
    draw.fill([x, y, 1.0, h - 1.0], MC_SLOT_LO);
    draw.fill([x + 1.0, y + h - 1.0, w - 1.0, 1.0], MC_SLOT_HI);
    draw.fill([x + w - 1.0, y + 1.0, 1.0, h - 1.0], MC_SLOT_HI);
    // Corner blend pixels matching vanilla slot sprite
    draw.fill([x + w - 1.0, y, 1.0, 1.0], bg_override.unwrap_or(MC_SLOT_BG));
    draw.fill([x, y + h - 1.0, 1.0, 1.0], bg_override.unwrap_or(MC_SLOT_BG));
}

/// Subtle horizontal stone groove divider inside `#C6C6C6` windows.
pub fn draw_mc_divider(draw: &mut dyn DrawContext, x: f32, y: f32, w: f32) {
    draw.fill([x, y, w, 1.0], MC_BEVEL_LO);
    draw.fill([x, y + 1.0, w, 1.0], MC_BEVEL_HI);
}

/// Native Minecraft furnace flame (`gui/sprites/container/furnace/lit_progress`, 14×14px).
pub fn draw_mc_furnace_flame(draw: &mut dyn DrawContext, at: [f32; 2], ratio: f32) {
    let [x, y] = at;
    // Subtle recessed unlit flame silhouette on #C6C6C6 stone
    draw.fill([x + 5.0, y + 2.0, 4.0, 10.0], 0x44555555);
    draw.fill([x + 2.0, y + 6.0, 10.0, 6.0], 0x44555555);
    let r = ratio.clamp(0.0, 1.0);
    if r > 0.01 {
        let fh = (r * 13.0).ceil().clamp(1.0, 14.0);
        let ok = draw.sprite(
            SPR_FURNACE_LIT,
            [0.0, 14.0 - fh, 14.0, fh],
            [x, y + 14.0 - fh, 14.0, fh],
            None,
        );
        if !ok {
            draw.fill([x + 3.0, y + 14.0 - fh, 8.0, fh], BX_AMBER);
        }
    }
}

/// Native Minecraft furnace progress arrow (`gui/sprites/container/furnace/burn_progress`, 24×16px).
pub fn draw_mc_furnace_arrow(draw: &mut dyn DrawContext, at: [f32; 2], ratio: f32) {
    let [x, y] = at;
    // Recessed empty arrow track on #C6C6C6 stone
    draw.fill([x + 1.0, y + 5.0, 14.0, 6.0], 0xFF8B8B8B);
    draw.fill([x + 15.0, y + 2.0, 2.0, 12.0], 0xFF8B8B8B);
    draw.fill([x + 17.0, y + 4.0, 2.0, 8.0], 0xFF8B8B8B);
    draw.fill([x + 19.0, y + 6.0, 2.0, 4.0], 0xFF8B8B8B);
    draw.fill([x + 1.0, y + 5.0, 14.0, 1.0], MC_SLOT_LO);
    let r = ratio.clamp(0.0, 1.0);
    if r > 0.01 {
        let fw = (r * 24.0).ceil().clamp(1.0, 24.0);
        let ok = draw.sprite(
            SPR_FURNACE_BURN,
            [0.0, 0.0, fw, 16.0],
            [x, y, fw, 16.0],
            None,
        );
        if !ok {
            draw.fill([x + 1.0, y + 5.0, (fw - 2.0).max(1.0), 6.0], BX_TEXT_WHITE);
        }
    }
}

/// Native Horizon `widget/text_field` input box (`gui_nine_slice`) with focus highlight, caret & clear button.
#[allow(clippy::too_many_arguments)]
pub fn draw_mc_text_field(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    rect: [f32; 4],
    query: &str,
    placeholder: &str,
    focused: bool,
    tick: u32,
) {
    let sprite = if focused || point_in(mouse, rect) {
        SPR_TEXT_FIELD_HI
    } else {
        SPR_TEXT_FIELD
    };
    draw.fill(rect, MC_BORDER);
    draw.gui_nine_slice(sprite, rect, 0xFFFFFFFF);
    let disp = if query.is_empty() {
        placeholder.to_owned()
    } else if focused && (tick / 10).is_multiple_of(2) {
        format!("{query}|")
    } else {
        query.to_owned()
    };
    let max_ch = ((rect[2] - 24.0) / 4.6).max(10.0) as usize;
    draw_scaled_text(
        draw,
        &truncate_str(&disp, max_ch),
        [rect[0] + 5.0, rect[1] + (rect[3] - 6.5) * 0.5],
        0.78,
        if query.is_empty() { 0xFF9E9E9E } else { BX_TEXT_WHITE },
        false,
        true,
    );
    buttons.push(HitButton {
        rect,
        kind: ButtonAction::FocusSearch,
    });
    if !query.is_empty() {
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [rect[0] + rect[2] - 14.0, rect[1] + 1.0, 13.0, rect[3] - 2.0],
            "×",
            BxButtonStyle::Secondary,
            false,
            Some(ButtonAction::ClearSearch),
        );
    }
}

/// Native Horizon `widget/checkbox` (`13×13` vanilla sprite) + shadowless `#404040` label (or custom color).
#[allow(clippy::too_many_arguments)]
pub fn draw_mc_checkbox(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    hit_rect: [f32; 4],
    box_at: [f32; 2],
    checked: bool,
    label: &str,
    label_col: u32,
    action: ButtonAction,
) {
    let hov = point_in(mouse, hit_rect);
    let spr = match (checked, hov) {
        (true, true) => SPR_CHECKBOX_SEL_HI,
        (true, false) => SPR_CHECKBOX_SEL,
        (false, true) => SPR_CHECKBOX_HI,
        (false, false) => SPR_CHECKBOX,
    };
    let box_r = [box_at[0], box_at[1], 13.0, 13.0];
    if !draw.sprite(spr, [0.0, 0.0, 20.0, 20.0], box_r, None) {
        draw_mc_slot(draw, box_r, Some(MC_MONITOR_BG));
        if checked {
            draw_scaled_text(draw, "✓", [box_at[0] + 3.0, box_at[1] + 2.5], 0.85, BX_TEXT_WHITE, true, false);
        }
    }
    if !label.is_empty() {
        draw_scaled_text(
            draw,
            label,
            [box_at[0] + 16.0, box_at[1] + 3.0],
            0.80,
            label_col,
            false,
            false,
        );
    }
    buttons.push(HitButton {
        rect: hit_rect,
        kind: action,
    });
}

/// Native Horizon `widget/slider` + `widget/slider_handle` (`gui_nine_slice`).
pub fn draw_mc_slider(
    draw: &mut dyn DrawContext,
    rect: [f32; 4],
    ratio: f32,
    hovered: bool,
    center_label: Option<&str>,
) {
    let r = ratio.clamp(0.0, 1.0);
    let track_spr = if hovered { SPR_SLIDER_HI } else { SPR_SLIDER };
    let handle_spr = if hovered { SPR_SLIDER_HANDLE_HI } else { SPR_SLIDER_HANDLE };
    draw.gui_nine_slice(track_spr, rect, 0xFFFFFFFF);
    // Subtle translucent blue fill inside track showing active percentage
    if r > 0.01 {
        draw.fill(
            [rect[0] + 1.5, rect[1] + 1.5, (rect[2] - 3.0) * r, (rect[3] - 3.0).max(1.0)],
            0x66467EE6,
        );
    }
    let handle_w = 8.0;
    let hx = rect[0] + (rect[2] - handle_w) * r;
    draw.gui_nine_slice(handle_spr, [hx, rect[1], handle_w, rect[3]], 0xFFFFFFFF);
    if let Some(lbl) = center_label {
        let tw = scaled_text_width(draw, lbl, 0.78, false);
        draw_scaled_text(
            draw,
            lbl,
            [rect[0] + (rect[2] - tw) * 0.5, rect[1] + (rect[3] - 6.5) * 0.5],
            0.78,
            if hovered { 0xFFFFFFA0 } else { BX_TEXT_WHITE },
            false,
            true,
        );
    }
}

pub fn draw_bx_window(draw: &mut dyn DrawContext, rect: [f32; 4], title: &str, _hdr_h: f32) {
    draw_mc_window(draw, rect, title);
}

pub fn draw_bx_card(draw: &mut dyn DrawContext, rect: [f32; 4], border: u32, rail: Option<u32>) {
    draw.fill(rect, MC_MONITOR_CARD);
    draw_rect_outline(draw, rect, 1.0, border);
    if let Some(rc) = rail {
        draw.fill([rect[0] + 1.0, rect[1] + 1.0, 2.5, rect[3] - 2.0], rc);
    }
}

pub fn draw_bx_bar(draw: &mut dyn DrawContext, rect: [f32; 4], ratio: f32, fill_col: u32) {
    let [x, y, w, h] = rect;
    draw.fill(rect, MC_MONITOR_BG);
    let r = ratio.clamp(0.0, 1.0);
    if r > 0.0 {
        draw.fill([x + 1.0, y + 1.0, (w - 2.0) * r, (h - 2.0).max(1.0)], fill_col);
    }
    draw.fill([x, y, w, 1.0], MC_SLOT_LO);
    draw.fill([x, y, 1.0, h], MC_SLOT_LO);
    draw.fill([x, y + h - 1.0, w, 1.0], 0xAAFFFFFF);
    draw.fill([x + w - 1.0, y, 1.0, h], 0xAAFFFFFF);
}

/// Native Horizon vertical scrollbar using `widget/scroller_background` & `widget/scroller`.
pub fn draw_scrollbar(draw: &mut dyn DrawContext, track: [f32; 4], scroll: f32, max_scroll: f32) {
    if max_scroll <= 1.0 {
        return;
    }
    let w = track[2].max(5.0);
    let tr = [track[0], track[1], w, track[3]];
    draw.gui_nine_slice(SPR_SCROLLER_BG, tr, 0xFFFFFFFF);
    let ratio = (tr[3] / (tr[3] + max_scroll)).clamp(0.18, 0.85);
    let thumb_h = (tr[3] * ratio).max(14.0);
    let pos_frac = (scroll / max_scroll).clamp(0.0, 1.0);
    let ty = tr[1] + (tr[3] - thumb_h) * pos_frac;
    draw.gui_nine_slice(SPR_SCROLLER, [tr[0], ty, w, thumb_h], 0xFFFFFFFF);
}

/// Authentic Horizon/Minecraft `widget/button` nine-slice with subtle semantic tinting
/// and vanilla white / hover-yellow / disabled-grey shadowed text.
#[allow(clippy::too_many_arguments)]
pub fn draw_bx_button(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    rect: [f32; 4],
    label: &str,
    style: BxButtonStyle,
    disabled: bool,
    action: Option<ButtonAction>,
) {
    let hov = !disabled && point_in(mouse, rect);
    let sprite = if disabled {
        SPR_BTN_DIS
    } else if hov || style == BxButtonStyle::ActiveTab {
        SPR_BTN_HI
    } else {
        SPR_BTN
    };
    let (tint, txt_col) = if disabled {
        (0xFFFFFFFF, 0xFFA0A0A0)
    } else {
        let base_txt = if hov { 0xFFFFFFA0 } else { 0xFFFFFFFF };
        match style {
            BxButtonStyle::PrimaryGreen => (0xFFBDF5C8, base_txt),
            BxButtonStyle::PrimaryBlue => (0xFFBAD8FF, base_txt),
            BxButtonStyle::PrimaryGold => (0xFFFFE599, if hov { 0xFFFFFFCC } else { 0xFFFFFFFF }),
            BxButtonStyle::DangerRed => (0xFFFFB2AE, base_txt),
            BxButtonStyle::ActiveTab => (0xFFCCE2FF, 0xFFFFFFA0),
            BxButtonStyle::Secondary => (0xFFFFFFFF, base_txt),
        }
    };
    draw.gui_nine_slice(sprite, rect, tint);
    let scale = if rect[3] < 13.0 {
        0.68
    } else if rect[3] < 16.5 {
        0.74
    } else {
        0.80
    };
    let tw = scaled_text_width(draw, label, scale, false);
    draw_scaled_text(
        draw,
        label,
        [
            rect[0] + (rect[2] - tw) * 0.5,
            rect[1] + (rect[3] - 8.0 * scale) * 0.5 - 0.3,
        ],
        scale,
        txt_col,
        false,
        true,
    );
    if !disabled && let Some(act) = action {
        buttons.push(HitButton { rect, kind: act });
    }
}

/// Subtle small native stone `[×]` close button in the top-right corner of every window.
pub fn draw_bx_close_btn(
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    rect: [f32; 4],
    action: ButtonAction,
) {
    let hov = point_in(mouse, rect);
    draw.gui_nine_slice(if hov { SPR_BTN_HI } else { SPR_BTN }, rect, 0xFFFFFFFF);
    let scale = if rect[3] <= 13.5 { 0.72 } else { 0.78 };
    let tw = scaled_text_width(draw, "×", scale, false);
    draw_scaled_text(
        draw,
        "×",
        [
            rect[0] + (rect[2] - tw) * 0.5,
            rect[1] + (rect[3] - 8.0 * scale) * 0.5 - 0.3,
        ],
        scale,
        if hov { 0xFFFFB0A8 } else { 0xFFE8E8E8 },
        false,
        true,
    );
    buttons.push(HitButton { rect, kind: action });
}

fn draw_screen_toast(draw: &mut dyn DrawContext, hud: &HudSync, sw: f32, sh: f32, right_reserve: f32) {
    if let Some(ref msg) = hud.status_toast {
        let lane_w = (sw - right_reserve).max(120.0);
        let clipped = truncate_str(msg, 60);
        let tw = (draw.text_width(&clipped) * 0.82 + 18.0).min(lane_w - 12.0);
        let tx = ((lane_w - tw) * 0.5).max(4.0).floor();
        let ty = (sh - 19.0).max(4.0);
        draw.fill([tx, ty, tw, 15.0], 0xCC121218);
        draw_rect_outline(draw, [tx, ty, tw, 15.0], 1.0, 0xAA6A6A78);
        draw.fill([tx + 1.0, ty + 1.0, 2.5, 13.0], BX_SAFE_GREEN);
        draw_scaled_text(draw, &clipped, [tx + 7.0, ty + 4.0], 0.82, BX_TEXT_WHITE, false, true);
    }
}

// =========================================================================
// HORIZON MOD HOOKS
// =========================================================================

/// The item in slot `slot` of the menu this player has open, or on the cursor for `None`.
pub(crate) fn open_menu_item(host: &dyn ClientHost, slot: Option<usize>) -> Option<String> {
    let player = host.local_player()?;
    let host: &dyn Host = host;
    let menu = player.container_menu(host)?;
    let stack = match slot {
        Some(slot) => menu.slot(host, slot)?,
        None => menu.carried(host)?,
    };
    Some(stack?.item().id(host))
}

impl Baf2UiMod {
    /// Asks the server to fit the Coupler held on the cursor when the mouse is over the place of
    /// the open machine that takes one.
    fn drop_coupler(&self, host: &dyn ClientHost, mouse: [f32; 2]) -> bool {
        let mut st = lock_sync(&self.state);
        if !st.coupler_drop_rects.iter().any(|&rect| point_in(mouse, rect)) {
            return false;
        }
        let Some(pos) = st.hud.open_block.as_ref().map(|open| open.pos) else {
            return false;
        };
        if !open_menu_item(host, None).is_some_and(|id| id.starts_with("baf2:") && id.ends_with("_coupler")) {
            return false;
        }
        let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
        st.pending_actions.push(UiAction::InstallCoupler { pos });
        true
    }
}

#[mod_api::__subscriptions]
impl Hooks for Baf2UiMod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        for &menu_id in ALL_MACHINE_MENUS {
            registrar.menu_part(menu_id, Baf2HorizontalMenuPart(menu_id));
        }
        keybinds::register_all_keybinds(registrar);
        let client_handler = Arc::new(ClientSyncHandler {
            state: self.state.clone(),
        });
        registrar
            .payload_handlers()
            .registrar("2")
            .optional()
            .play_bidirectional(sync_payload_id(), client_handler.clone(), Some(client_handler));
    }

    fn add_pack_finders(&self, _: HostSide<'_>, event: &mut AddPackFindersEvent<'_>) {
        // Discovery runs at startup and on every pack reload. A package built without the
        // embedded pack keeps the default look rather than stopping the client.
        if let Err(error) = register_solar_pop(&mut *event.packs) {
            warn(&format!("baf2-ui: Solar Pop not registered ({SOLAR_POP_PACK}): {error}"));
        }
    }

    fn register_dimension_transition_screen(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterDimensionTransitionScreenEvent<'_>,
    ) {
        // Seamless transition into The Wilds from Map Îles, Hub, or 3h Transit: pure pitch-black
        // screen with ZERO vanilla loading bar, ZERO menu text, ZERO panorama flash (`ADR-0012`).
        for from in [DIM_ISLANDS, DIM_HUB, DIM_WILDS_TRANSIT] {
            for to in [DIM_WILDS_A, DIM_WILDS_B] {
                event.screens.push(DimensionTransitionScreen {
                    screen: ABYSS_SKYFALL_SCREEN_ID.into(),
                    transition: DimensionTransition::Conditional {
                        to: to.into(),
                        from: from.into(),
                    },
                });
            }
        }
    }

    fn dimension_transition_screen_draw(
        &self,
        _: &dyn ClientHost,
        event: &mut DimensionTransitionScreenDrawEvent<'_>,
    ) {
        if event.screen != ABYSS_SKYFALL_SCREEN_ID {
            return;
        }
        let [sw, sh] = event.draw.size();
        event.draw.fill([0.0, 0.0, sw, sh], 0xFF00_0000);
        horizon_os::set_skyfall_abyss(1.0);
        let mut st = lock_sync(&self.state);
        if !matches!(st.skyfall_phase, SkyfallPhase::WildsReveal { .. }) {
            let surf = if st.hud.skyfall_surface_y > 1.0 {
                st.hud.skyfall_surface_y
            } else {
                68.0
            };
            st.skyfall_abyss = 1.0;
            st.skyfall_veil = 1.0;
            // Never reset an active countdown back to 8 — only arm `WildsHold` once!
            if !matches!(st.skyfall_phase, SkyfallPhase::WildsHold { .. }) {
                st.skyfall_phase = SkyfallPhase::WildsHold {
                    ticks_left: 4,
                    surface_y: surf,
                };
            }
        }
    }

    fn client_chat_received(&self, host: &mut dyn ClientHost, event: &mut ClientChatReceivedEvent<'_>) -> Flow {
        chat_style::restyle(&*host, event);
        Flow::Continue
    }

    fn toast_add(&self, _: &dyn ClientHost, event: &mut ToastAddEvent<'_>) -> Flow {
        match event.kind {
            // Suppress all vanilla advancements and noisy vanilla tutorial hints ("Social Interactions: Press P").
            // Modded Minefactory achievements render through our native toast + global chat broadcast.
            ToastKind::Advancement | ToastKind::Tutorial => Flow::Cancel,
            ToastKind::System => {
                let raw = format!("{:?}", event.title.content).to_ascii_lowercase();
                if raw.contains("unsecureserver")
                    || raw.contains("can't be verified")
                    || raw.contains("ne peuvent pas")
                {
                    Flow::Cancel
                } else {
                    Flow::Continue
                }
            }
            _ => Flow::Continue,
        }
    }

    /// Suppresses ghost block-breaking prediction in every anti-grief protected zone (Hub,
    /// Transit, visited read-only islands, quarantined islands, `/staff` mode, outside own
    /// island cell bounds, and non-resource blocks in The Wilds).
    fn client_mining_predict(&self, host: &dyn ClientHost, event: &mut ClientMiningPredictEvent) -> Flow {
        let mut st = lock_sync(&self.state);
        if !st.has_sync {
            return Flow::Continue;
        }
        if st.in_wilds() {
            let block = client_block_id_at(host, "wilds", event.prediction.pos);
            // A block this client cannot read is left to the server.
            if block.is_none_or(|id| is_wilds_harvest_block(&id)) {
                return Flow::Continue;
            }
            // The server names the block this player looks at, with the harvests it still holds for
            // them (`progress`). When it names one that gives something where this client sees another
            // block, the player emptied it for this cycle; if the server still counts harvests there,
            // this client shows an old block, and the dig goes through so the server puts it right.
            let node = st
                .hud
                .waila
                .as_ref()
                .filter(|w| w.pos == event.prediction.pos && is_wilds_harvest_block(&w.block_id));
            if node.is_some_and(|w| w.progress > 0) {
                return Flow::Continue;
            }
            let hint = if node.is_some() { WILDS_NODE_EMPTY_HINT } else { WILDS_NO_EDIT_HINT };
            st.show_local_antigrief_hint(hint);
            return Flow::Cancel;
        }
        if let Some(reason) = client_edit_refusal_at(&st.hud, event.prediction.pos).map(str::to_owned) {
            st.show_local_antigrief_hint(&reason);
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Client(host) = host else {
            return Flow::Continue;
        };
        let pos = event.click.pos;
        let face = event.click.hit.face;
        let placed_pos = [pos[0] + face[0], pos[1] + face[1], pos[2] + face[2]];

        let (has_sync, current_map, in_wilds, refusal) = {
            let st = lock_sync(&self.state);
            let refusal = client_edit_refusal_at(&st.hud, pos)
                .or_else(|| client_edit_refusal_at(&st.hud, placed_pos))
                .map(str::to_owned);
            (st.has_sync, st.hud.current_map.clone(), st.in_wilds(), refusal)
        };

        let clicked_block = client_block_id_at(&*host, &current_map, pos);

        if has_sync {
            let is_public_ui = clicked_block
                .as_deref()
                .is_some_and(|bid| is_public_ui_block_in_map(&current_map, bid));
            if is_public_ui {
                // Public Hub/Wilds UI blocks (Core, Terminals, Crafting Table, Drop Pad, chests, tablets):
                // never predict placing/consuming the held item while opening the UI!
                *event.use_item = TriState::False;
            } else if let Some(reason) = refusal {
                // Protected anti-grief zone (Hub, Transit, Wilds, visited island, quarantine,
                // `/staff` mode, or cell border): suppress client ghost placement, hotbar
                // `consume_held` flicker, and ghost block toggles while still letting air-usable
                // items (food, bows, Arc Caster, Pocket Terminal) fall through cleanly.
                *event.use_item = TriState::False;
                if !in_wilds {
                    *event.use_block = TriState::False;
                }
                let held_id = event
                    .click
                    .stack
                    .map(|s| s.item().id(&*host))
                    .unwrap_or_default();
                let holding_block = !held_id.is_empty() && host.block_state_id(&held_id).is_some();
                if holding_block {
                    lock_sync(&self.state).show_local_antigrief_hint(&reason);
                }
            }
        }

        if clicked_block.as_deref() == Some("baf2:fluid_pipe") {
            let crouching = host
                .local_player()
                .and_then(|p| p.is_secondary_use_active(&*host))
                .unwrap_or(false);
            if !crouching {
                // Prevent client-side ghost pipe placement when right-clicking an existing Fluid Pipe;
                // only owned pipes placed on ground/machines or via Crouch+Right-Click are placed.
                *event.use_item = TriState::False;
            }
        }
        Flow::Continue
    }

    fn zoom(&self, host: &dyn ClientHost, _event: &mut ZoomEvent) -> Option<Zoom> {
        let key_down = host.is_down(BAF2_UI_MOD_ID, zoom::ZOOM_KEY_ID);
        let playing = host.playing();
        lock_sync(&self.state).zoom.evaluate(playing, key_down)
    }

    fn mouse_scrolling(
        &self,
        host: &mut dyn ClientHost,
        event: &mut MouseScrollingEvent,
    ) -> Flow {
        let key_down = host.is_down(BAF2_UI_MOD_ID, zoom::ZOOM_KEY_ID);
        let playing = host.playing();
        if lock_sync(&self.state)
            .zoom
            .handle_scroll(playing, key_down, event.scroll[1])
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        if event.action != KeyAction::Press {
            return;
        }
        let in_mod = host.mod_screen() == Some(BAF2_UI_MOD_ID);
        if !host.playing() && !in_mod {
            return;
        }
        // Don't hijack shortcuts while user is typing into a live Search or Admin Console text box!
        if in_mod {
            let st = lock_sync(&self.state);
            if st.search_focused
                || (st.active_modal == ModalKind::AdminPanel && st.admin.is_typing())
                || (st.active_modal == ModalKind::Islands && st.islands_ui.is_typing())
            {
                return;
            }
        }
        let is_staff = lock_sync(&self.state).hud.staff.is_some();
        let Some(action_id) = keybinds::match_keybind(event.key, event.modifiers, is_staff) else {
            return;
        };
        match action_id {
            keybinds::KEY_ISLANDS => {
                let same = in_mod && lock_sync(&self.state).active_modal == ModalKind::Islands;
                if same {
                    lock_sync(&self.state).islands_ui.reset_transient_on_close();
                    host.mod_screen_close(BAF2_UI_MOD_ID);
                    send_now(host, &UiAction::CloseMenu);
                } else {
                    {
                        let mut st = lock_sync(&self.state);
                        st.active_modal = ModalKind::Islands;
                        st.search_focused = false;
                        st.modal_scroll = 0.0;
                        st.flash_rect = None;
                        st.islands_ui.reset_transient_on_close();
                    }
                    if !in_mod {
                        host.mod_screen_open(BAF2_UI_MOD_ID);
                    }
                    send_now(host, &UiAction::RequestSync);
                    send_now(host, &UiAction::RequestIslandHub);
                    if is_staff {
                        send_now(host, &UiAction::Admin(AdminUiAction::RefreshAdminVault));
                    }
                }
            }
            keybinds::KEY_QUESTS => {
                let same = in_mod && lock_sync(&self.state).active_modal == ModalKind::Quests;
                if same {
                    host.mod_screen_close(BAF2_UI_MOD_ID);
                    send_now(host, &UiAction::CloseMenu);
                } else {
                    {
                        let mut st = lock_sync(&self.state);
                        st.active_modal = ModalKind::Quests;
                        let core_tier = st.hud.core_tier;
                        let mut tab = st.quest_tier_tab;
                        let mut scroll = st.modal_scroll;
                        st.quest_sidebar
                            .on_open_interactive(core_tier, &mut tab, &mut scroll);
                        st.quest_tier_tab = tab;
                        st.modal_scroll = scroll;
                        st.search_focused = false;
                        st.flash_rect = None;
                        st.focused_button_idx = None;
                    }
                    if !in_mod {
                        host.mod_screen_open(BAF2_UI_MOD_ID);
                    }
                    send_now(host, &UiAction::RequestSync);
                    if is_staff {
                        send_now(host, &UiAction::Admin(AdminUiAction::RefreshAdminVault));
                    }
                }
            }
            keybinds::KEY_DIRECT_CRAFT if host.playing() => {
                send_now(host, &UiAction::OpenDirectCraft);
            }
            keybinds::KEY_ACHIEVEMENTS => {
                let same =
                    in_mod && lock_sync(&self.state).active_modal == ModalKind::Achievements;
                if same {
                    host.mod_screen_close(BAF2_UI_MOD_ID);
                    send_now(host, &UiAction::CloseMenu);
                } else {
                    {
                        let mut st = lock_sync(&self.state);
                        st.active_modal = ModalKind::Achievements;
                        st.search_focused = false;
                        st.modal_scroll = 0.0;
                        st.flash_rect = None;
                    }
                    if !in_mod {
                        host.mod_screen_open(BAF2_UI_MOD_ID);
                    }
                    send_now(host, &UiAction::RequestSync);
                    if is_staff {
                        send_now(host, &UiAction::Admin(AdminUiAction::RefreshAdminVault));
                    }
                }
            }
            keybinds::KEY_ADMIN_PANEL if is_staff => {
                let same =
                    in_mod && lock_sync(&self.state).active_modal == ModalKind::AdminPanel;
                if same {
                    host.mod_screen_close(BAF2_UI_MOD_ID);
                    send_now(host, &UiAction::CloseMenu);
                } else {
                    {
                        let mut st = lock_sync(&self.state);
                        st.active_modal = ModalKind::AdminPanel;
                        st.search_focused = false;
                        st.admin.unfocus();
                        st.modal_scroll = 0.0;
                        st.flash_rect = None;
                    }
                    if !in_mod {
                        host.mod_screen_open(BAF2_UI_MOD_ID);
                    }
                    send_now(host, &UiAction::RequestSync);
                    send_now(host, &UiAction::Admin(AdminUiAction::RefreshAdminVault));
                }
            }
            keybinds::KEY_STAFF_MODE if is_staff && host.playing() => {
                send_now(host, &UiAction::Admin(AdminUiAction::ToggleStaffMode));
            }
            keybinds::KEY_STAFF_FLY if is_staff && host.playing() => {
                send_now(host, &UiAction::Admin(AdminUiAction::ToggleFly));
            }
            keybinds::KEY_STAFF_VANISH if is_staff && host.playing() => {
                send_now(host, &UiAction::Admin(AdminUiAction::ToggleVanish));
            }
            keybinds::KEY_STAFF_LAB if is_staff && host.playing() => {
                let zone = match horizon_os::minefactory_options().staff_default_lab_zone {
                    1 => AdminLabZone::Sandbox,
                    2 => AdminLabZone::BugClone,
                    3 => AdminLabZone::CombatWilds,
                    4 => AdminLabZone::QaShowroom,
                    _ => AdminLabZone::Hub,
                };
                send_now(host, &UiAction::Admin(AdminUiAction::EnterAdminLab(zone)));
            }
            keybinds::KEY_STAFF_DEBUG_3D if is_staff && host.playing() => {
                send_now(
                    host,
                    &UiAction::Admin(AdminUiAction::ToggleDebugMask(
                        DEBUG_OVERLAY_CELL_BOUNDS,
                    )),
                );
            }
            keybinds::KEY_PATCH_NOTES => {
                let same =
                    in_mod && lock_sync(&self.state).active_modal == ModalKind::PatchNotes;
                if same {
                    host.mod_screen_close(BAF2_UI_MOD_ID);
                    send_now(host, &UiAction::CloseMenu);
                } else {
                    {
                        let mut st = lock_sync(&self.state);
                        st.active_modal = ModalKind::PatchNotes;
                        st.search_focused = false;
                        st.modal_scroll = 0.0;
                        st.flash_rect = None;
                    }
                    if !in_mod {
                        host.mod_screen_open(BAF2_UI_MOD_ID);
                    }
                    send_now(host, &UiAction::RequestPatchNotes);
                }
            }
            keybinds::KEY_INTERACT_BLOCK if host.playing() => {
                if let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target() {
                    send_now(host, &UiAction::InteractBlock { pos: [pos.x, pos.y, pos.z] });
                }
            }
            keybinds::KEY_WILDS_MINIMAP if host.playing() => {
                let next_mode_u8 = {
                    let mut st = lock_sync(&self.state);
                    if st.in_wilds() {
                        let next = st.wilds_minimap_mode.next();
                        st.wilds_minimap_mode = next;
                        st.wilds_minimap_mode_hydrated = true;
                        st.wilds_minimap_mode_lock_ticks = 30;
                        Some(next.as_u8())
                    } else {
                        None
                    }
                };
                if let Some(mode) = next_mode_u8 {
                    send_now(host, &UiAction::SetWildsMinimapMode { mode });
                    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
                }
            }
            _ => {}
        }
    }

    fn client_player_logging_out(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientPlayerLoggingOutEvent,
    ) {
        lock_sync(&self.state).reset_session();
    }

    fn client_level_unload(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut ClientLevelUnloadEvent<'_>,
    ) {
        {
            let mut st = lock_sync(&self.state);
            // Clear transient modal/hover/slider state when switching worlds; preserve `WildsHold`
            // ONLY during an active Map Îles / Hub / Transit -> Wilds plunge (`P1-36`).
            let keep_hold = matches!(
                event.dimension,
                DIM_ISLANDS | DIM_HUB | DIM_WILDS_TRANSIT
            ) && matches!(st.skyfall_phase, SkyfallPhase::WildsHold { .. });
            st.last_hover_pos = None;
            st.last_hover_entity = None;
            st.dragging_reactor_slider = false;
            st.reactor_slider_rect = None;
            st.search_focused = false;
            st.admin.unfocus();
            st.zoom.reset();
            horizon_os::set_mod_text_input_active(false);
            if !keep_hold {
                st.skyfall_phase = SkyfallPhase::Idle;
                st.skyfall_abyss = 0.0;
                st.skyfall_veil = 0.0;
                horizon_os::set_skyfall_abyss(0.0);
            }
        }
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        let is_playing = host.playing();
        let (want_close_mod, want_close_cont, want_open_mod, need_sync, actions, hover_upd, hover_ent_upd) = {
            let mut st = lock_sync(&self.state);
            st.tick_counter = st.tick_counter.wrapping_add(1);
            st.quest_anim.tick();
            st.wilds_banner_ticks = st.wilds_banner_ticks.saturating_sub(1);
            st.wilds_minimap_mode_lock_ticks = st.wilds_minimap_mode_lock_ticks.saturating_sub(1);
            st.achievement_toast_ticks = st.achievement_toast_ticks.saturating_sub(1);
            st.admin.tick();
            st.islands_ui.tick();
            if st.wilds_hint_ticks > 0 {
                st.wilds_hint_ticks -= 1;
                if st.wilds_hint_ticks == 0
                    && st.hud.status_toast.as_deref() == Some(st.wilds_hint.as_str())
                {
                    st.hud.status_toast = None;
                }
            }
            // Advance abyssal sky-fall hold & reveal timers cleanly (`ADR-0012`)
            if !is_playing && !matches!(st.skyfall_phase, SkyfallPhase::WildsHold { .. }) {
                if !st.has_sync {
                    st.skyfall_phase = SkyfallPhase::Idle;
                    st.skyfall_abyss = 0.0;
                    st.skyfall_veil = 0.0;
                    horizon_os::set_skyfall_abyss(0.0);
                }
            } else {
                match st.skyfall_phase {
                    SkyfallPhase::WildsHold {
                        mut ticks_left,
                        surface_y,
                    } => {
                        st.skyfall_abyss = 1.0;
                        st.skyfall_veil = 1.0;
                        horizon_os::set_skyfall_abyss(1.0);
                        // Always count down (even briefly while loading) so `WildsHold` can never stick black (`P1-36`)!
                        ticks_left = ticks_left.saturating_sub(1);
                        if ticks_left == 0 {
                            st.skyfall_phase = SkyfallPhase::WildsReveal {
                                surface_y,
                                elapsed_ticks: 0,
                            };
                        } else {
                            st.skyfall_phase = SkyfallPhase::WildsHold {
                                ticks_left,
                                surface_y,
                            };
                        }
                    }
                    SkyfallPhase::WildsReveal {
                        surface_y,
                        elapsed_ticks,
                    } => {
                        let next_t = elapsed_ticks.saturating_add(1);
                        // P1-36: Hard cap at 70 ticks (3.5s) so hovering/jetpacking above `surface_y + 30`
                        // can NEVER leave the screen permanently darkened!
                        if (st.hud.current_map != "wilds" && next_t > 12) || next_t >= 70 {
                            st.skyfall_phase = SkyfallPhase::Idle;
                            st.skyfall_abyss = 0.0;
                            st.skyfall_veil = 0.0;
                            horizon_os::set_skyfall_abyss(0.0);
                            if st.deferred_wilds_banner {
                                st.deferred_wilds_banner = false;
                                st.wilds_banner_ticks =
                                    world_overlay::WILDS_BANNER_DURATION_TICKS;
                            }
                        } else {
                            st.skyfall_phase = SkyfallPhase::WildsReveal {
                                surface_y,
                                elapsed_ticks: next_t,
                            };
                            if st.deferred_wilds_banner && st.skyfall_abyss < 0.25 {
                                st.deferred_wilds_banner = false;
                                st.wilds_banner_ticks =
                                    world_overlay::WILDS_BANNER_DURATION_TICKS;
                            }
                            if st.skyfall_abyss <= 0.01 && next_t >= 26 {
                                st.skyfall_phase = SkyfallPhase::Idle;
                                st.skyfall_abyss = 0.0;
                                st.skyfall_veil = 0.0;
                                horizon_os::set_skyfall_abyss(0.0);
                                if st.deferred_wilds_banner {
                                    st.deferred_wilds_banner = false;
                                    st.wilds_banner_ticks =
                                        world_overlay::WILDS_BANNER_DURATION_TICKS;
                                }
                            }
                        }
                    }
                    SkyfallPhase::IslandsDescent => {
                        if st.hud.current_map != "islands" {
                            if st.hud.current_map == "wilds" {
                                let surf = if st.hud.skyfall_surface_y > 1.0 {
                                    st.hud.skyfall_surface_y
                                } else {
                                    68.0
                                };
                                st.skyfall_phase = SkyfallPhase::WildsHold {
                                    ticks_left: 6,
                                    surface_y: surf,
                                };
                                st.skyfall_abyss = 1.0;
                                st.skyfall_veil = 1.0;
                                horizon_os::set_skyfall_abyss(1.0);
                            } else {
                                st.skyfall_phase = SkyfallPhase::Idle;
                                st.skyfall_abyss = 0.0;
                                st.skyfall_veil = 0.0;
                                horizon_os::set_skyfall_abyss(0.0);
                            }
                        }
                    }
                    SkyfallPhase::Idle => {}
                }
            }
            if let Some((r, rem)) = st.flash_rect {
                st.flash_rect = (rem > 1).then_some((r, rem - 1));
            }
            st.take_apart_confirm_ticks = st.take_apart_confirm_ticks.saturating_sub(1);
            st.battery_take_apart_ticks = st.battery_take_apart_ticks.saturating_sub(1);
            if let Some((_, _, ref mut rem)) = st.profile_confirm_sanction {
                if *rem <= 1 {
                    st.profile_confirm_sanction = None;
                } else {
                    *rem -= 1;
                }
            }
            if !st.dragging_reactor_slider && st.reactor_slider_hold_ticks > 0 {
                st.reactor_slider_hold_ticks -= 1;
                if st.reactor_slider_hold_ticks == 0 {
                    st.reactor_slider_preview_pct = None;
                }
            }
            let mod_open = host.mod_screen() == Some(BAF2_UI_MOD_ID);
            if !mod_open {
                st.dragging_reactor_slider = false;
                st.reactor_slider_rect = None;
                st.dragging_modal_scrollbar = false;
                st.modal_scrollbar_rect = None;
                st.search_focused = false;
                st.admin.unfocus();
                st.islands_ui.unfocus();
            }
            // Clear hitboxes/protected rects ONLY when playing (no screen open), NEVER at 20 Hz
            // while a native machine container or survival inventory screen is open (`P1` dead-click fix)!
            if is_playing {
                st.active_buttons.clear();
                st.machine_protected_rects.clear();
                st.coupler_drop_rects.clear();
                st.docked_inv_rect = None;
                st.swallowed_press = false;
                st.pending_tooltip = None;
            }
            let admin_typing =
                mod_open && st.active_modal == ModalKind::AdminPanel && st.admin.is_typing();
            let islands_typing =
                mod_open && st.active_modal == ModalKind::Islands && st.islands_ui.is_typing();
            horizon_os::set_mod_text_input_active(
                (mod_open && st.search_focused) || admin_typing || islands_typing,
            );
            if !st.has_sync || !is_playing {
                st.last_synced_dynamic_rd = None;
                st.last_synced_auto_step = None;
                st.last_synced_quest_guide_3d = None;
                st.last_synced_quest_sounds = None;
            } else {
                let drd = horizon_os::dynamic_render_distance_pref();
                if st.last_synced_dynamic_rd != Some(drd) {
                    let should_push = st.last_synced_dynamic_rd.is_some() || drd.1 > 0 || !drd.0;
                    st.last_synced_dynamic_rd = Some(drd);
                    if should_push {
                        st.pending_actions
                            .push(UiAction::SetDynamicRenderDistance { enabled: drd.0 });
                    }
                }
                let step = horizon_os::auto_step_pref();
                if st.last_synced_auto_step != Some(step) {
                    let should_push = st.last_synced_auto_step.is_some() || step.1 > 0 || !step.0;
                    st.last_synced_auto_step = Some(step);
                    if should_push {
                        st.pending_actions
                            .push(UiAction::SetAutoStep { enabled: step.0 });
                    }
                }
                let qg = horizon_os::quest_guide_3d_pref();
                if st.last_synced_quest_guide_3d != Some(qg) {
                    let should_push =
                        st.last_synced_quest_guide_3d.is_some() || qg.1 > 0 || !qg.0;
                    st.last_synced_quest_guide_3d = Some(qg);
                    if should_push {
                        st.pending_actions
                            .push(UiAction::SetQuestGuide { enabled: qg.0 });
                    }
                }
                let qs = horizon_os::minefactory_options().quest_sounds;
                if st.last_synced_quest_sounds != Some(qs) {
                    let should_push = st.last_synced_quest_sounds.is_some() || !qs;
                    st.last_synced_quest_sounds = Some(qs);
                    if should_push {
                        st.pending_actions
                            .push(UiAction::SetQuestSounds { enabled: qs });
                    }
                }
            }
            let cm = std::mem::take(&mut st.close_mod_screen);
            let cc = std::mem::take(&mut st.close_container_screen);
            if cm {
                st.open_mod_guard_ticks = 0;
            }
            let om = std::mem::take(&mut st.open_mod_screen_now)
                || (st.open_mod_guard_ticks > 0 && is_playing && !cm);
            st.open_mod_guard_ticks = st.open_mod_guard_ticks.saturating_sub(1);
            let ns = !st.has_sync && st.tick_counter % 20 == 1;
            let acts = std::mem::take(&mut st.pending_actions);
            let (hu, he) = if is_playing {
                let (cur_pos, cur_ent) = match host.crosshair_target() {
                    Some(CrosshairTarget::Block { pos, .. }) => (Some([pos.x, pos.y, pos.z]), None),
                    Some(CrosshairTarget::Entity { entity, .. }) => (None, Some(entity.id())),
                    _ => (None, None),
                };
                let pos_upd = if cur_pos != st.last_hover_pos {
                    st.last_hover_pos = cur_pos;
                    Some(cur_pos)
                } else {
                    None
                };
                let ent_upd = if cur_ent != st.last_hover_entity {
                    st.last_hover_entity = cur_ent;
                    Some(cur_ent)
                } else {
                    None
                };
                (pos_upd, ent_upd)
            } else {
                (None, None)
            };
            (cm, cc, om, ns, acts, hu, he)
        };

        for act in actions {
            send_now(host, &act);
        }
        if want_close_mod {
            host.mod_screen_close(BAF2_UI_MOD_ID);
            send_now(host, &UiAction::CloseMenu);
        }
        if want_close_cont {
            host.close_screen();
            send_now(host, &UiAction::CloseMenu);
        }
        if want_open_mod && host.mod_screen() != Some(BAF2_UI_MOD_ID) {
            host.close_screen();
            host.mod_screen_open(BAF2_UI_MOD_ID);
        }
        if let Some(pos_opt) = hover_upd {
            send_now(host, &UiAction::HoverPos { pos: pos_opt });
        }
        if let Some(ent_opt) = hover_ent_upd {
            send_now(host, &UiAction::HoverEntity { entity_id: ent_opt });
        }
        if need_sync && is_playing {
            send_now(host, &UiAction::RequestSync);
        }
    }

    fn gui_layer_post(&self, host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        if event.layer != "minecraft:hotbar" || !host.playing() {
            return;
        }
        let mut st = lock_sync(&self.state);
        if !st.has_sync {
            return;
        }
        let [sw, sh] = event.draw.size();
        let mode = st.wilds_minimap_mode;
        let hud_clone = st.hud.clone();
        let wilds_banner_ticks = st.wilds_banner_ticks;
        let achievement_toast_ticks = st.achievement_toast_ticks;
        let skyfall_abyss = st.skyfall_abyss;
        let skyfall_veil = st.skyfall_veil;
        let tick_counter = st.tick_counter;
        let wilds_banner_active =
            wilds_banner_ticks > 0 && hud_clone.wilds_hud.as_ref().is_some_and(|wh| wh.in_wilds);
        let show_pinned_sidebar =
            st.quest_sidebar.is_hud_visible() && !wilds_banner_active && skyfall_veil < 0.96;
        let sidebar_right_w = if show_pinned_sidebar {
            quest_sidebar::sidebar_rect(sw, sh)[2]
        } else {
            0.0
        };
        let ClientUiState {
            ref mut quest_anim,
            ref mut wilds_minimap_cache,
            ..
        } = *st;
        world_overlay::render_hud_overlays(
            host,
            &mut *event.draw,
            &hud_clone,
            quest_anim,
            wilds_banner_ticks,
            achievement_toast_ticks,
            skyfall_abyss,
            skyfall_veil,
            tick_counter,
            mode,
            wilds_minimap_cache,
            sidebar_right_w,
        );
        if show_pinned_sidebar {
            quest_sidebar::render_quests_sidebar_hud(host, &mut *event.draw, &mut st, sw, sh);
        }
        // Subtle zoom readout ONLY when the player tuned zoom magnification via scroll wheel.
        if let Some(badge) = st.zoom.hud_badge() {
            let [sw, sh] = event.draw.size();
            let scale = 0.80f32;
            let tw = event.draw.text_width(&badge) * scale;
            let bw = (tw + 12.0).ceil();
            let bh = 13.0;
            let bx = ((sw - bw) * 0.5).floor();
            let by = (sh * 0.5 + 16.0).floor();
            event.draw.fill([bx, by, bw, bh], world_overlay::HUD_MON_BG);
            draw_rect_outline(&mut *event.draw, [bx, by, bw, bh], 1.0, world_overlay::HUD_MON_BORDER);
            draw_scaled_text(&mut *event.draw, &badge, [bx + 6.0, by + 3.0], scale, 0xFFE8_F0FF, true, true);
        }
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        let (overlay, staff_debug_mask, current_map, wilds_waypoint) = {
            let mut st = lock_sync(&self.state);
            if !st.has_sync {
                return;
            }
            if event.stage == RenderLevelStage::AfterTranslucentBlocks {
                let cam_y = event.view.camera[1];
                update_skyfall_visuals_frame(&mut st, cam_y);
            }
            let mask = st.hud.staff.as_ref().map(|s| s.debug_overlay_mask).unwrap_or(0);
            let wp = st
                .hud
                .wilds_hud
                .as_ref()
                .filter(|w| w.in_wilds)
                .and_then(|w| w.active_waypoint.clone());
            (st.hud.world_overlay.clone(), mask, st.hud.current_map.clone(), wp)
        };
        let cam_look = if overlay.quest_waypoint.is_some() {
            host.camera().map(|camera| (camera.yaw, camera.pitch))
        } else {
            None
        };
        world_overlay::render_world_overlay(event, &overlay, cam_look, wilds_waypoint.as_ref());
        admin_debug::render_staff_debug_3d(event, staff_debug_mask, &current_map);
    }

    fn screen_render_background(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenRenderBackgroundEvent<'_>,
    ) {
        // 1. Native Stone-Grey `#C6C6C6` Quick-Action Dock beside `[Tab]` Survival Inventory.
        //    Drawn in `screen_render_background` so vanilla hovered item tooltips render ON TOP!
        if event.screen.id == "inventory" && event.screen.menu.is_none() {
            let mut st = lock_sync(&self.state);
            if !st.has_sync {
                return;
            }
            let [sw, _sh] = event.draw.size();
            let [ix, iy, iw, _ih] = event.screen.rect;
            let pw = 98.0;
            let ph = 88.0;
            let px = (ix + iw + 4.0).min((sw - pw - 2.0).max(2.0)).floor();
            let py = iy.floor();
            let mouse = event.screen.mouse;
            let fr = i18n::client_is_french(host);
            let mut buttons = Vec::new();
            draw_mc_window(&mut *event.draw, [px, py, pw, ph], i18n::tr(fr, "Usine", "Factory"));
            draw_mc_divider(&mut *event.draw, px + 6.0, py + 18.0, pw - 12.0);
            let craft_lbl = format!(
                "{} [{}]",
                i18n::tr(fr, "Fabrication", "Hand Craft"),
                keybinds::key_badge(keybinds::KEY_DIRECT_CRAFT)
            );
            let quest_lbl = format!(
                "{} [{}]",
                i18n::tr(fr, "Quêtes", "Quests"),
                keybinds::key_badge(keybinds::KEY_QUESTS)
            );
            draw_bx_button(&mut *event.draw, &mut buttons, mouse, [px + 6.0, py + 23.0, pw - 12.0, 18.0], &craft_lbl, BxButtonStyle::PrimaryGreen, false, Some(ButtonAction::Send(UiAction::OpenDirectCraft)));
            draw_bx_button(&mut *event.draw, &mut buttons, mouse, [px + 6.0, py + 44.0, pw - 12.0, 18.0], i18n::tr(fr, "Courant d'île", "Island power"), BxButtonStyle::PrimaryGold, false, Some(ButtonAction::Send(UiAction::OpenIslandPower)));
            draw_bx_button(&mut *event.draw, &mut buttons, mouse, [px + 6.0, py + 65.0, pw - 12.0, 18.0], &quest_lbl, BxButtonStyle::PrimaryBlue, false, Some(ButtonAction::Send(UiAction::OpenQuests)));
            st.docked_inv_rect = Some([px, py, pw, ph]);
            st.active_buttons = buttons;
            return;
        }

        // 2. All 21 Slot-Bearing Machines (`176x196` vertical native stone + collapsible drawer)
        let Some(menu_id) = event.screen.menu else {
            return;
        };
        if !is_baf2_machine_menu(menu_id) {
            return;
        }
        let mut st = lock_sync(&self.state);
        st.active_buttons.clear();
        st.machine_protected_rects.clear();
        st.coupler_drop_rects.clear();
        st.pending_tooltip = None;
        let mouse = event.screen.mouse;
        let rect = event.screen.rect;
        let mut buttons = Vec::new();

        let tip = machines::render_horizontal_machine(
            host,
            &mut *event.draw,
            &mut st,
            &mut buttons,
            mouse,
            rect,
            menu_id,
        );
        if let Some(lines) = tip {
            st.pending_tooltip = Some((lines, mouse));
        }
        horizon_os::set_mod_screen_scrollable(!st.accordion_collapsed && st.accordion_max_scroll > 0.5);
        st.active_buttons = buttons;
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        let [sw, sh] = event.draw.size();
        let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;

        // 1. Top-layer toast + tooltip on our 7 native Machine containers
        if let Some(menu_id) = event.screen.menu
            && is_baf2_machine_menu(menu_id)
        {
            let mut st = lock_sync(&self.state);
            if let Some((frect, _)) = st.flash_rect {
                event.draw.fill(frect, 0x38FFFFFF);
            }
            draw_screen_toast(&mut *event.draw, &st.hud, sw, sh, 0.0);
            if let Some((lines, at)) = st.pending_tooltip.take()
                && !(touch_mode && st.flash_rect.is_some())
            {
                let _ = event.draw.gui_tooltip(&lines, at);
            }
            return;
        }

        // 2. All 15 Pure Horizon `ModScreen` Modals!
        if event.screen.id != "mod" || host.mod_screen() != Some(BAF2_UI_MOD_ID) {
            return;
        }
        let mut st = lock_sync(&self.state);
        st.active_buttons.clear();
        st.docked_inv_rect = None;
        st.modal_scrollbar_rect = None;
        st.modal_max_scroll = 0.0;
        let mouse = event.screen.mouse;
        let mut buttons = Vec::new();
        let (_rect, tip) = modals::render_mod_screen(host, &mut *event.draw, &mut st, &mut buttons, mouse, sw, sh);
        horizon_os::set_mod_screen_scrollable(st.modal_max_scroll > 0.5);
        if let Some((frect, _)) = st.flash_rect {
            event.draw.fill(frect, 0x38FFFFFF);
        }
        // Clamp and draw crisp golden focus outline for Gamepad / TV Remote / Keyboard-only focus (`ADR-0019`).
        if let Some(idx) = st.focused_button_idx {
            if idx < buttons.len() {
                let r = buttons[idx].rect;
                let col = 0xFFF2B33D;
                event.draw.fill([r[0] - 1.5, r[1] - 1.5, r[2] + 3.0, 1.5], col);
                event.draw.fill([r[0] - 1.5, r[1] + r[3], r[2] + 3.0, 1.5], col);
                event.draw.fill([r[0] - 1.5, r[1] - 1.5, 1.5, r[3] + 3.0], col);
                event.draw.fill([r[0] + r[2], r[1] - 1.5, 1.5, r[3] + 3.0], col);
            } else {
                st.focused_button_idx = None;
            }
        }
        let toast_right_reserve = if st.active_modal == ModalKind::Quests {
            quest_sidebar::sidebar_rect(sw, sh)[2]
        } else {
            0.0
        };
        draw_screen_toast(&mut *event.draw, &st.hud, sw, sh, toast_right_reserve);
        if let Some(lines) = tip
            && !(touch_mode && st.flash_rect.is_some())
        {
            let _ = event.draw.gui_tooltip(&lines, mouse);
        }
        st.active_buttons = buttons;
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        let is_mod = host.mod_screen() == Some(BAF2_UI_MOD_ID);
        let is_machine = event.screen.menu.is_some_and(is_baf2_machine_menu);
        let is_inv = event.screen.id == "inventory" && event.screen.menu.is_none();
        if !is_mod && !is_machine && !is_inv {
            return Flow::Continue;
        }
        let mouse = event.screen.mouse;

        // Reactor Power Slider drag start inside pure ModScreen Reactor!
        if is_mod && event.button == 0 {
            let mut st = lock_sync(&self.state);
            if st.active_modal == ModalKind::Reactor
                && let Some(srect) = st.reactor_slider_rect
                && point_in(mouse, srect)
            {
                let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
                st.dragging_reactor_slider = true;
                st.swallowed_press = true;
                let pct = (((mouse[0] - st.reactor_slider_track_x) / st.reactor_slider_track_w.max(1.0))
                    .clamp(0.0, 1.0)
                    * 100.0)
                    .round() as u8;
                st.reactor_slider_preview_pct = Some(pct);
                if let Some(pos) = st.reactor_origin_pos {
                    push_reactor_power_pct(&mut st.pending_actions, pos, pct);
                }
                return Flow::Cancel;
            }
            // Draggable / track-clickable native modal scrollbar (Patch Notes, etc.)
            if st.modal_max_scroll > 0.5
                && let Some(sbrect) = st.modal_scrollbar_rect
                && point_in(mouse, [sbrect[0] - 2.0, sbrect[1], sbrect[2] + 4.0, sbrect[3]])
            {
                let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
                st.dragging_modal_scrollbar = true;
                st.swallowed_press = true;
                let ratio = (sbrect[3] / (sbrect[3] + st.modal_max_scroll)).clamp(0.18, 0.85);
                let thumb_h = (sbrect[3] * ratio).max(14.0);
                let travel = (sbrect[3] - thumb_h).max(1.0);
                let frac = ((mouse[1] - sbrect[1] - thumb_h * 0.5) / travel).clamp(0.0, 1.0);
                st.modal_scroll = frac * st.modal_max_scroll;
                return Flow::Cancel;
            }
        }

        if is_machine && self.drop_coupler(host, mouse) {
            lock_sync(&self.state).swallowed_press = true;
            return Flow::Cancel;
        }

        let (hit, inside_protected) = {
            let st = lock_sync(&self.state);
            let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
            let h = if event.button == 0 {
                hit_test_button(&st.active_buttons, mouse, touch_mode)
                    .map(|b| (b.rect, b.kind.clone()))
            } else {
                None
            };
            let prot = is_mod
                || (is_inv && st.docked_inv_rect.is_some_and(|r| point_in(mouse, r)))
                || (is_machine && st.machine_protected_rects.iter().any(|&r| point_in(mouse, r)));
            (h, prot)
        };

        let Some((btn_rect, action)) = hit else {
            if inside_protected {
                let mut st = lock_sync(&self.state);
                // Clicking on the live 3D world to the left of the Quests Sidebar immediately
                // exits cursor focus (returning to live play if pinned, or closing if unpinned).
                if is_mod
                    && st.active_modal == ModalKind::Quests
                    && st.quest_sidebar.last_rect.is_some_and(|r| !point_in(mouse, r))
                {
                    st.close_mod_screen = true;
                    st.swallowed_press = true;
                    return Flow::Cancel;
                }
                st.swallowed_press = true;
                st.search_focused = false;
                st.admin.unfocus();
                horizon_os::set_mod_text_input_active(false);
                st.take_apart_confirm_ticks = 0;
                st.battery_take_apart_ticks = 0;
                return Flow::Cancel;
            }
            return Flow::Continue;
        };

        let mut st = lock_sync(&self.state);
        // Authentic Minecraft UI click sound on every button, tab, checkbox & tile click!
        if !matches!(
            action,
            ButtonAction::FocusSearch
                | ButtonAction::Admin(admin_panel::AdminAction::FocusInput(_))
        ) {
            let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
        }
        st.swallowed_press = true;
        let opens_other_screen = matches!(
            action,
            ButtonAction::Send(
                UiAction::OpenDirectCraft
                    | UiAction::OpenIslandPower
                    | UiAction::OpenQuests
                    | UiAction::OpenWaterDetails { .. }
            )
        );
        st.flash_rect = if opens_other_screen { None } else { Some((btn_rect, 4)) };
        if !matches!(action, ButtonAction::ReactorTakeApartClick(_)) {
            st.take_apart_confirm_ticks = 0;
        }
        if !matches!(action, ButtonAction::BatteryTakeApartClick(_)) {
            st.battery_take_apart_ticks = 0;
        }
        if !matches!(action, ButtonAction::ProfileQuickSanction { .. }) {
            st.profile_confirm_sanction = None;
        }
        if !matches!(
            action,
            ButtonAction::FocusSearch
                | ButtonAction::Admin(admin_panel::AdminAction::FocusInput(_))
        ) {
            st.search_focused = false;
            st.admin.unfocus();
            horizon_os::set_mod_text_input_active(false);
        }

        apply_button_action(&mut st, action);
        Flow::Cancel
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        let is_mod = host.mod_screen() == Some(BAF2_UI_MOD_ID);
        let is_machine = event.screen.menu.is_some_and(is_baf2_machine_menu);
        if !is_mod && !is_machine {
            return Flow::Continue;
        }
        let mouse = event.screen.mouse;
        let mut st = lock_sync(&self.state);
        if is_mod && st.dragging_modal_scrollbar {
            if let Some(sbrect) = st.modal_scrollbar_rect
                && st.modal_max_scroll > 0.5
            {
                let ratio = (sbrect[3] / (sbrect[3] + st.modal_max_scroll)).clamp(0.18, 0.85);
                let thumb_h = (sbrect[3] * ratio).max(14.0);
                let travel = (sbrect[3] - thumb_h).max(1.0);
                let frac = ((mouse[1] - sbrect[1] - thumb_h * 0.5) / travel).clamp(0.0, 1.0);
                st.modal_scroll = frac * st.modal_max_scroll;
            }
            return Flow::Cancel;
        }
        if is_mod && st.dragging_reactor_slider {
            let pct = (((mouse[0] - st.reactor_slider_track_x) / st.reactor_slider_track_w.max(1.0))
                .clamp(0.0, 1.0)
                * 100.0)
                .round() as u8;
            if st.reactor_slider_preview_pct != Some(pct) {
                st.reactor_slider_preview_pct = Some(pct);
                if let Some(pos) = st.reactor_origin_pos {
                    push_reactor_power_pct(&mut st.pending_actions, pos, pct);
                }
            }
            return Flow::Cancel;
        }
        if st.swallowed_press || is_mod {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        let is_mod = host.mod_screen() == Some(BAF2_UI_MOD_ID);
        let is_machine = event.screen.menu.is_some_and(is_baf2_machine_menu);
        if !is_mod && !is_machine {
            return Flow::Continue;
        }
        // A Coupler dragged with the button held is let go over its place.
        let fitted_on_press = lock_sync(&self.state).swallowed_press;
        if is_machine && !fitted_on_press && self.drop_coupler(host, event.screen.mouse) {
            return Flow::Cancel;
        }
        let mut st = lock_sync(&self.state);
        if st.dragging_modal_scrollbar {
            st.dragging_modal_scrollbar = false;
            st.swallowed_press = false;
            return Flow::Cancel;
        }
        if st.dragging_reactor_slider {
            st.dragging_reactor_slider = false;
            st.reactor_slider_hold_ticks = 6;
            st.swallowed_press = false;
            if let (Some(pos), Some(pct)) = (st.reactor_origin_pos, st.reactor_slider_preview_pct) {
                push_reactor_power_pct(&mut st.pending_actions, pos, pct);
            }
            return Flow::Cancel;
        }
        if st.swallowed_press {
            st.swallowed_press = false;
            return Flow::Cancel;
        }
        if is_mod {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        let dy = event.scroll[1];
        if dy.abs() < 0.01 {
            return Flow::Continue;
        }
        let is_mod = host.mod_screen() == Some(BAF2_UI_MOD_ID);
        let is_machine = event.screen.menu.is_some_and(is_baf2_machine_menu);
        if !is_mod && !is_machine {
            return Flow::Continue;
        }
        let mouse = event.screen.mouse;
        let mut st = lock_sync(&self.state);

        if is_machine {
            if st.accordion_clip_rect.is_some_and(|r| point_in(mouse, r)) {
                st.accordion_scroll = (st.accordion_scroll - (dy as f32) * 18.0).clamp(0.0, st.accordion_max_scroll);
                return Flow::Cancel;
            }
            return Flow::Continue;
        }

        if is_mod {
            if st.active_modal == ModalKind::Reactor {
                if st.reactor_slider_rect.is_some_and(|r| point_in(mouse, r)) {
                    let cur = st
                        .reactor_slider_preview_pct
                        .or_else(|| st.hud.open_reactor.as_ref().map(|r| r.power_pct))
                        .unwrap_or(100);
                    let next = if dy > 0.0 { cur.saturating_add(5).min(100) } else { cur.saturating_sub(5) };
                    st.reactor_slider_preview_pct = Some(next);
                    st.reactor_slider_hold_ticks = 6;
                    if let Some(pos) = st.reactor_origin_pos {
                        push_reactor_power_pct(&mut st.pending_actions, pos, next);
                    }
                    return Flow::Cancel;
                }
                if dy > 0.0 {
                    st.reactor_layer = st.reactor_layer.saturating_add(1).min(st.reactor_max_layer);
                } else {
                    st.reactor_layer = st.reactor_layer.saturating_sub(1);
                }
                return Flow::Cancel;
            }
            st.modal_scroll = (st.modal_scroll - (dy as f32) * 22.0).clamp(0.0, st.modal_max_scroll);
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_char_typed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(BAF2_UI_MOD_ID) {
            return Flow::Continue;
        }
        let mut st = lock_sync(&self.state);
        if st.active_modal == ModalKind::AdminPanel {
            let mut scroll = st.modal_scroll;
            if st.admin.handle_char(event.c, &mut scroll) {
                st.modal_scroll = scroll;
                return Flow::Cancel;
            }
        }
        if st.active_modal == ModalKind::Islands {
            let mut scroll = st.modal_scroll;
            if st.islands_ui.handle_char(event.c, &mut scroll) {
                st.modal_scroll = scroll;
                return Flow::Cancel;
            }
        }
        if st.search_focused
            && matches!(st.active_modal, ModalKind::Bench | ModalKind::WirelessTerminal)
        {
            let c = event.c;
            if !c.is_control() && st.search_query.len() < 28 {
                st.search_query.push(c);
                st.modal_scroll = 0.0;
                st.bench_selected = None;
                st.terminal_selected = 0;
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(BAF2_UI_MOD_ID) {
            return Flow::Continue;
        }
        let mut st = lock_sync(&self.state);
        if st.active_modal == ModalKind::AdminPanel {
            let mut scroll = st.modal_scroll;
            let mut extra = Vec::new();
            if st.admin.handle_key(event.key, &mut scroll, &mut extra) {
                st.modal_scroll = scroll;
                st.pending_actions.extend(extra);
                horizon_os::set_mod_text_input_active(st.admin.is_typing());
                return Flow::Cancel;
            }
        }
        if st.active_modal == ModalKind::Islands {
            let mut scroll = st.modal_scroll;
            let mut extra = Vec::new();
            if st.islands_ui.handle_key(event.key, &mut scroll, &mut extra) {
                st.modal_scroll = scroll;
                st.pending_actions.extend(extra);
                horizon_os::set_mod_text_input_active(st.islands_ui.is_typing());
                return Flow::Cancel;
            }
        }
        match event.key {
            "key.keyboard.escape" => {
                if st.search_focused {
                    st.search_focused = false;
                    horizon_os::set_mod_text_input_active(false);
                    if !st.search_query.is_empty() {
                        st.search_query.clear();
                        st.modal_scroll = 0.0;
                    }
                } else if !st.search_query.is_empty() {
                    st.search_query.clear();
                    st.modal_scroll = 0.0;
                } else {
                    st.close_mod_screen = true;
                }
                Flow::Cancel
            }
            "key.keyboard.enter" | "key.keyboard.keypad.enter" if st.search_focused => {
                st.search_focused = false;
                horizon_os::set_mod_text_input_active(false);
                Flow::Cancel
            }
            "key.keyboard.tab" => {
                st.search_focused = false;
                horizon_os::set_mod_text_input_active(false);
                st.close_mod_screen = true;
                Flow::Cancel
            }
            "key.keyboard.backspace"
                if st.search_focused
                    && matches!(st.active_modal, ModalKind::Bench | ModalKind::WirelessTerminal) =>
            {
                st.search_query.pop();
                st.modal_scroll = 0.0;
                st.bench_selected = None;
                st.terminal_selected = 0;
                Flow::Cancel
            }
            // Keyboard arrow shortcuts for PatchNotes/Reactor/Quests; Gamepad & TV-Remote D-pad
            // fall through to `step_spatial_focus` so every button inside those modals stays reachable!
            "key.keyboard.up"
                if st.active_modal == ModalKind::PatchNotes
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.modal_scroll = (st.modal_scroll - 24.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.down"
                if st.active_modal == ModalKind::PatchNotes
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.modal_scroll = (st.modal_scroll + 24.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.page.up" if st.active_modal == ModalKind::PatchNotes => {
                st.modal_scroll = (st.modal_scroll - 120.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.page.down" if st.active_modal == ModalKind::PatchNotes => {
                st.modal_scroll = (st.modal_scroll + 120.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.home" if st.active_modal == ModalKind::PatchNotes => {
                st.modal_scroll = 0.0;
                Flow::Cancel
            }
            "key.keyboard.end" if st.active_modal == ModalKind::PatchNotes => {
                st.modal_scroll = st.modal_max_scroll;
                Flow::Cancel
            }
            "key.keyboard.left"
                if st.active_modal == ModalKind::PatchNotes
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.patch_notes_tab = if st.patch_notes_tab == 0 {
                    patch_notes::PATCH_NOTES_TAB_COUNT - 1
                } else {
                    st.patch_notes_tab - 1
                };
                st.modal_scroll = 0.0;
                Flow::Cancel
            }
            "key.keyboard.right"
                if st.active_modal == ModalKind::PatchNotes
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.patch_notes_tab = (st.patch_notes_tab + 1) % patch_notes::PATCH_NOTES_TAB_COUNT;
                st.modal_scroll = 0.0;
                Flow::Cancel
            }
            "key.keyboard.up"
                if st.active_modal == ModalKind::Reactor
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.reactor_layer = st.reactor_layer.saturating_add(1).min(st.reactor_max_layer);
                Flow::Cancel
            }
            "key.keyboard.down"
                if st.active_modal == ModalKind::Reactor
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.reactor_layer = st.reactor_layer.saturating_sub(1);
                Flow::Cancel
            }
            "key.keyboard.left"
                if st.active_modal == ModalKind::Quests
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.quest_tier_tab = st.quest_tier_tab.saturating_sub(1).max(1);
                st.modal_scroll = 0.0;
                st.quest_sidebar.scroll_display = 0.0;
                st.quest_sidebar.expanded_quest_id = None;
                Flow::Cancel
            }
            "key.keyboard.right"
                if st.active_modal == ModalKind::Quests
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.quest_tier_tab = (st.quest_tier_tab + 1).min(15);
                st.modal_scroll = 0.0;
                st.quest_sidebar.scroll_display = 0.0;
                st.quest_sidebar.expanded_quest_id = None;
                Flow::Cancel
            }
            "key.keyboard.up"
                if st.active_modal == ModalKind::Quests
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.modal_scroll = (st.modal_scroll - 26.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.down"
                if st.active_modal == ModalKind::Quests
                    && !matches!(
                        horizon_os::active_input_mode(),
                        horizon_os::INPUT_MODE_GAMEPAD | horizon_os::INPUT_MODE_TV_REMOTE
                    ) =>
            {
                st.modal_scroll = (st.modal_scroll + 26.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.page.up" if st.active_modal == ModalKind::Quests => {
                st.modal_scroll = (st.modal_scroll - 110.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.page.down" if st.active_modal == ModalKind::Quests => {
                st.modal_scroll = (st.modal_scroll + 110.0).clamp(0.0, st.modal_max_scroll);
                Flow::Cancel
            }
            "key.keyboard.home" if st.active_modal == ModalKind::Quests => {
                st.modal_scroll = 0.0;
                Flow::Cancel
            }
            "key.keyboard.end" if st.active_modal == ModalKind::Quests => {
                st.modal_scroll = st.modal_max_scroll;
                Flow::Cancel
            }
            "key.keyboard.up" | "key.keyboard.down" | "key.keyboard.left" | "key.keyboard.right"
                if !st.search_focused && !st.active_buttons.is_empty() =>
            {
                let (dx, dy) = match event.key {
                    "key.keyboard.up" => (0, -1),
                    "key.keyboard.down" => (0, 1),
                    "key.keyboard.left" => (-1, 0),
                    _ => (1, 0),
                };
                st.focused_button_idx =
                    step_spatial_focus(&st.active_buttons, st.focused_button_idx, dx, dy);
                Flow::Cancel
            }
            "key.keyboard.enter" | "key.keyboard.keypad.enter" | "key.keyboard.space"
                if !st.search_focused =>
            {
                if let Some(idx) = st.focused_button_idx
                    && let Some(btn) = st.active_buttons.get(idx).cloned()
                {
                    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
                    st.flash_rect = Some((btn.rect, 4));
                    apply_button_action(&mut st, btn.kind);
                    return Flow::Cancel;
                }
                Flow::Continue
            }
            _ => Flow::Continue,
        }
    }

    fn register_debug_entries(
        &self,
        _ctx: &mod_api::RegistrationContext,
        event: &mut mod_api::RegisterDebugEntriesEvent<'_>,
    ) {
        admin_debug::register_debug_entries(event);
    }

    fn debug_entry_lines(
        &self,
        _host: &dyn ClientHost,
        event: &mut mod_api::DebugEntryLinesEvent<'_>,
    ) {
        admin_debug::fill_debug_lines(&self.state, event);
    }
}

fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Clips a scrolled button rectangle against its scroll viewport (`clip`) so widgets remain
/// clickable on first mobile touch regardless of the prior cursor position, while offscreen
/// scrolled-out widgets never intercept clicks outside the viewport.
pub(crate) fn clip_hit_rect(rect: [f32; 4], clip: [f32; 4]) -> Option<[f32; 4]> {
    let left = rect[0].max(clip[0]);
    let right = (rect[0] + rect[2]).min(clip[0] + clip[2]);
    let top = rect[1].max(clip[1]);
    let bot = (rect[1] + rect[3]).min(clip[1] + clip[3]);
    if right - left < 2.0 || bot - top < 2.0 {
        return None;
    }
    Some([left, top, right - left, bot - top])
}

/// Hit-tests `active_buttons` with exact match first, and generous touch hit-slop expansion
/// (`>= 22 GUI px` -> `>= 44 CSS pt` at scale 2–3) when `touch_mode` is active (`ADR-0019`).
pub fn hit_test_button(
    buttons: &[HitButton],
    mouse: [f32; 2],
    touch_mode: bool,
) -> Option<&HitButton> {
    if let Some(exact) = buttons.iter().rev().find(|b| point_in(mouse, b.rect)) {
        return Some(exact);
    }
    if !touch_mode {
        return None;
    }
    let mut best: Option<(&HitButton, f32)> = None;
    for btn in buttons.iter().rev() {
        let r = btn.rect;
        let pad_x = ((22.0 - r[2]) * 0.5).max(3.0);
        let pad_y = ((22.0 - r[3]) * 0.5).max(3.0);
        let expanded = [r[0] - pad_x, r[1] - pad_y, r[2] + pad_x * 2.0, r[3] + pad_y * 2.0];
        if point_in(mouse, expanded) {
            let cx = r[0] + r[2] * 0.5;
            let cy = r[1] + r[3] * 0.5;
            let d2 = (mouse[0] - cx).powi(2) + (mouse[1] - cy).powi(2);
            if best.is_none_or(|(_, bd2)| d2 < bd2) {
                best = Some((btn, d2));
            }
        }
    }
    best.map(|(b, _)| b)
}

/// Directional spatial focus navigation over `active_buttons` for Gamepad D-pad, Smart TV
/// remote, and keyboard-only users (`ADR-0019`).
pub fn step_spatial_focus(
    buttons: &[HitButton],
    current: Option<usize>,
    dx: i32,
    dy: i32,
) -> Option<usize> {
    if buttons.is_empty() {
        return None;
    }
    let Some(cur_idx) = current.filter(|&i| i < buttons.len()) else {
        return Some(0);
    };
    let cr = buttons[cur_idx].rect;
    let cx = cr[0] + cr[2] * 0.5;
    let cy = cr[1] + cr[3] * 0.5;

    let mut best: Option<(usize, f32)> = None;
    for (i, b) in buttons.iter().enumerate() {
        if i == cur_idx {
            continue;
        }
        let r = b.rect;
        let bx = r[0] + r[2] * 0.5;
        let by = r[1] + r[3] * 0.5;
        let vx = bx - cx;
        let vy = by - cy;
        let (primary, cross) = if dy < 0 {
            (-vy, vx.abs())
        } else if dy > 0 {
            (vy, vx.abs())
        } else if dx < 0 {
            (-vx, vy.abs())
        } else {
            (vx, vy.abs())
        };
        if primary <= 1.0 {
            continue;
        }
        let score = primary + cross * 2.5;
        if best.is_none_or(|(_, bs)| score < bs) {
            best = Some((i, score));
        }
    }
    if let Some((next, _)) = best {
        return Some(next);
    }
    // Wrap cleanly along list order when pressing past an edge.
    let n = buttons.len();
    if dy > 0 || dx > 0 {
        Some((cur_idx + 1) % n)
    } else {
        Some((cur_idx + n - 1) % n)
    }
}

fn apply_button_action(st: &mut ClientUiState, action: ButtonAction) {
    match action {
        ButtonAction::Send(ui_act) => {
            let close_after = matches!(
                ui_act,
                UiAction::SwitchIsland { .. }
                    | UiAction::CreateIsland
                    | UiAction::TeleportWilds { .. }
                    | UiAction::TeleportHome
                    | UiAction::TeleportHub
            );
            st.pending_actions.push(ui_act);
            if close_after {
                st.close_mod_screen = true;
            }
        }
        ButtonAction::ToggleAccordion => {
            st.accordion_collapsed = !st.accordion_collapsed;
        }
        ButtonAction::SelectAccordionRow(row_idx) => {
            st.selected_accordion_row = row_idx;
        }
        ButtonAction::SwitchBench(bid) => {
            st.active_bench_id = bid;
            st.bench_selected = None;
            st.bench_times = 1;
            st.bench_repair_tab = false;
            st.modal_scroll = 0.0;
        }
        ButtonAction::SelectBenchRecipe(id) => {
            st.bench_selected = Some(id);
            st.bench_times = 1;
        }
        ButtonAction::BenchTimesDelta(delta) => {
            if delta < 0 {
                st.bench_times = st.bench_times.saturating_sub(delta.unsigned_abs()).max(1);
            } else {
                st.bench_times = st.bench_times.saturating_add(delta as u32).clamp(1, MAX_CRAFT_TIMES);
            }
        }
        ButtonAction::BenchTimesMax(max_n) => {
            st.bench_times = max_n.clamp(1, MAX_CRAFT_TIMES);
        }
        ButtonAction::ToggleBenchReadyFirst => {
            st.bench_ready_first = !st.bench_ready_first;
            st.bench_selected = None;
            st.bench_times = 1;
            st.modal_scroll = 0.0;
        }
        ButtonAction::SetBenchRepairTab(repair) => {
            st.bench_repair_tab = repair;
            st.bench_selected = None;
            st.bench_times = 1;
            st.modal_scroll = 0.0;
        }
        ButtonAction::FocusSearch => {
            st.search_focused = true;
            horizon_os::set_mod_text_input_active(true);
        }
        ButtonAction::ClearSearch => {
            st.search_query.clear();
            st.modal_scroll = 0.0;
            st.bench_selected = None;
        }
        ButtonAction::TerminalCategory(c) => {
            st.terminal_category = c;
            st.modal_scroll = 0.0;
            st.terminal_selected = 0;
        }
        ButtonAction::TerminalSetStoreMode(store) => {
            st.terminal_store_mode = store;
            st.modal_scroll = 0.0;
            st.terminal_selected = 0;
        }
        ButtonAction::TerminalToggleSort => {
            st.terminal_sort_alpha = !st.terminal_sort_alpha;
        }
        ButtonAction::SelectTerminalItem(idx) => {
            st.terminal_selected = idx;
        }
        ButtonAction::SelectQuestTier(t) => {
            st.quest_tier_tab = t.clamp(1, 15);
            st.modal_scroll = 0.0;
            st.quest_sidebar.scroll_display = 0.0;
            st.quest_sidebar.expanded_quest_id = None;
            st.focused_button_idx = None;
        }
        ButtonAction::ToggleQuestSidebarPin => {
            if horizon_os::active_input_mode() != horizon_os::INPUT_MODE_TOUCH {
                st.quest_sidebar.pinned = !st.quest_sidebar.pinned;
            }
            st.focused_button_idx = None;
        }
        ButtonAction::QuestSidebarClose => {
            st.quest_sidebar.pinned = false;
            st.focused_button_idx = None;
            st.close_mod_screen = true;
        }
        ButtonAction::ToggleQuestExpanded(id) => {
            if st.quest_sidebar.expanded_quest_id.as_deref() == Some(id.as_str()) {
                st.quest_sidebar.expanded_quest_id = None;
            } else {
                st.quest_sidebar.expanded_quest_id = Some(id);
            }
            st.focused_button_idx = None;
        }
        ButtonAction::ToggleQuestCompletedSection => {
            st.quest_sidebar.completed_expanded = !st.quest_sidebar.completed_expanded;
            st.focused_button_idx = None;
        }
        ButtonAction::SelectAchievementTab(tab) => {
            st.achievement_category_tab = tab.min(5);
            st.modal_scroll = 0.0;
        }
        ButtonAction::OpenPatchNotes => {
            st.active_modal = ModalKind::PatchNotes;
            st.modal_scroll = 0.0;
            st.flash_rect = None;
            st.focused_button_idx = None;
            st.pending_actions.push(UiAction::RequestPatchNotes);
        }
        ButtonAction::SelectPatchNotesTab(tab) => {
            st.patch_notes_tab = tab.min(patch_notes::PATCH_NOTES_TAB_COUNT - 1);
            st.modal_scroll = 0.0;
        }
        ButtonAction::OpenAdminPanel => {
            if st.hud.staff.is_some() {
                st.active_modal = ModalKind::AdminPanel;
                st.modal_scroll = 0.0;
                st.flash_rect = None;
                st.focused_button_idx = None;
                st.pending_actions.push(UiAction::RequestSync);
                st.pending_actions
                    .push(UiAction::Admin(AdminUiAction::RefreshAdminVault));
            }
        }
        ButtonAction::SelectAdminTab(tab) => {
            st.admin_tab = tab.min(6);
            st.admin.confirm_pending = None;
            st.admin.unfocus();
            st.modal_scroll = 0.0;
        }
        ButtonAction::Admin(admin_act) => {
            let mut tab = st.admin_tab;
            let mut scroll = st.modal_scroll;
            let mut extra = Vec::new();
            st.admin.handle_action(admin_act, &mut tab, &mut scroll, &mut extra);
            st.admin_tab = tab;
            st.modal_scroll = scroll;
            st.pending_actions.extend(extra);
            horizon_os::set_mod_text_input_active(st.admin.is_typing());
        }
        ButtonAction::IslandPanel(isl_act) => {
            let mut scroll = st.modal_scroll;
            let mut extra = Vec::new();
            st.islands_ui.handle_action(isl_act, &mut scroll, &mut extra);
            st.modal_scroll = scroll;
            st.pending_actions.extend(extra);
            horizon_os::set_mod_text_input_active(st.islands_ui.is_typing());
        }
        ButtonAction::SelectProfileTab(tab) => {
            if tab == 0 || st.hud.staff.is_some() {
                st.profile_tab = tab.min(1);
                st.profile_confirm_sanction = None;
            }
        }
        ButtonAction::ProfileOpenChatPrefill(text) => {
            st.close_mod_screen = true;
            st.profile_report_open = false;
            st.profile_confirm_sanction = None;
            horizon_os::request_open_chat_prefill(text);
        }
        ButtonAction::ProfileToggleReportDrawer => {
            st.profile_report_open = !st.profile_report_open;
        }
        ButtonAction::ProfileQuickSanction {
            target,
            kind,
            duration_secs,
            reason,
        } => {
            let armed = st
                .profile_confirm_sanction
                .as_ref()
                .is_some_and(|(k, d, _)| k == &kind && *d == duration_secs);
            if armed {
                st.profile_confirm_sanction = None;
                st.pending_actions.push(UiAction::Admin(
                    horizon_baf2_proto::AdminUiAction::ApplyInGameSanction {
                        target,
                        kind,
                        duration_secs,
                        reason,
                    },
                ));
            } else {
                st.profile_confirm_sanction = Some((kind, duration_secs, 100));
            }
        }
        ButtonAction::ProfileOpenAdminTargeted(target) => {
            if st.hud.staff.is_some() {
                st.active_modal = ModalKind::AdminPanel;
                st.admin_tab = 1; // Joueurs
                st.admin.selected_player = Some(target);
                st.modal_scroll = 0.0;
                st.profile_confirm_sanction = None;
            }
        }
        ButtonAction::ProfileInspectIsland(island_id) => {
            if st.hud.staff.is_some() && !island_id.is_empty() {
                st.active_modal = ModalKind::AdminPanel;
                st.admin_tab = 5; // Îles
                st.admin.selected_island_id = Some(island_id.clone());
                st.admin.island_detail_open = true;
                st.modal_scroll = 0.0;
                st.profile_confirm_sanction = None;
                st.pending_actions.push(UiAction::Admin(
                    horizon_baf2_proto::AdminUiAction::RequestIslandSnapshots(island_id),
                ));
            }
        }
        ButtonAction::ReactorLayerDelta(d) => {
            if d < 0 {
                st.reactor_layer = st.reactor_layer.saturating_sub(1);
            } else {
                st.reactor_layer = st.reactor_layer.saturating_add(1).min(st.reactor_max_layer);
            }
        }
        ButtonAction::ReactorTakeApartClick(pos) => {
            if st.take_apart_confirm_ticks > 0 {
                st.take_apart_confirm_ticks = 0;
                st.pending_actions.push(UiAction::ReactorTakeApart { pos });
                st.close_mod_screen = true;
            } else {
                st.take_apart_confirm_ticks = 80;
            }
        }
        ButtonAction::BatteryTakeApartClick(pos) => {
            if st.battery_take_apart_ticks > 0 {
                st.battery_take_apart_ticks = 0;
                st.pending_actions.push(UiAction::BatteryTakeApart { pos });
                st.close_mod_screen = true;
            } else {
                st.battery_take_apart_ticks = 80;
            }
        }
        ButtonAction::CoreMovesPage(page) => st.core_moves_page = page,
        ButtonAction::DismissCoreMoves(pos) => {
            st.core_moves_page = None;
            st.pending_actions.push(UiAction::CoreDismissMoves { pos });
        }
        ButtonAction::CloseModScreen => {
            st.close_mod_screen = true;
        }
        ButtonAction::CloseContainerScreen => {
            st.close_container_screen = true;
        }
    }
}

/// 60 FPS continuous abyssal sky-fall darkening & reverse Wilds reveal driver (`ADR-0012`).
/// Drives both the 3D WebGPU sky/fog/celestial blackout (`horizon_os::set_skyfall_abyss`) and
/// the smooth peak-black depth veil so Map Îles -> The Wilds feels like one uninterrupted fall.
fn update_skyfall_visuals_frame(st: &mut ClientUiState, cam_y: f64) {
    match st.skyfall_phase {
        SkyfallPhase::Idle | SkyfallPhase::IslandsDescent => {
            if st.hud.current_map == "islands" && cam_y < ISLAND_VOID_DARKEN_START_Y {
                st.skyfall_phase = SkyfallPhase::IslandsDescent;
                let span = (ISLAND_VOID_DARKEN_START_Y - (ISLAND_VOID_WARP_Y + 2.0)).max(16.0);
                let raw = ((ISLAND_VOID_DARKEN_START_Y - cam_y) / span) as f32;
                let target_abyss = smoothstep(raw);
                let target_veil = if target_abyss > 0.62 {
                    smoothstep((target_abyss - 0.62) / 0.38)
                } else {
                    0.0
                };
                // Fast silky approach during descent (zero stutter, pixel-smooth gradient)
                st.skyfall_abyss += (target_abyss - st.skyfall_abyss) * 0.32;
                st.skyfall_veil += (target_veil - st.skyfall_veil) * 0.35;
                if target_abyss >= 0.985 {
                    st.skyfall_abyss = 1.0;
                    st.skyfall_veil = 1.0;
                }
                horizon_os::set_skyfall_abyss(st.skyfall_abyss);
            } else {
                // Smoothly recover back to normal sky if player ascended or teleported back home
                if st.skyfall_abyss > 0.005 || st.skyfall_veil > 0.005 {
                    st.skyfall_abyss *= 0.80;
                    st.skyfall_veil *= 0.72;
                    if st.skyfall_abyss < 0.005 {
                        st.skyfall_abyss = 0.0;
                        st.skyfall_veil = 0.0;
                        st.skyfall_phase = SkyfallPhase::Idle;
                    }
                    horizon_os::set_skyfall_abyss(st.skyfall_abyss);
                } else if st.skyfall_phase == SkyfallPhase::IslandsDescent {
                    st.skyfall_phase = SkyfallPhase::Idle;
                    horizon_os::set_skyfall_abyss(0.0);
                }
            }
        }
        SkyfallPhase::WildsHold { .. } => {
            st.skyfall_abyss = 1.0;
            st.skyfall_veil = 1.0;
            horizon_os::set_skyfall_abyss(1.0);
        }
        SkyfallPhase::WildsReveal {
            surface_y,
            elapsed_ticks,
        } => {
            // Exact inverse curve calibrated to `WILDS_SKYFALL_ENTRY_HEIGHT = 65.0`:
            // pitch-black sky smoothly opens into azure Wilds sky during the smooth single plunge!
            let y_norm = (((cam_y as f32) - (surface_y + 18.0)) / 48.0).clamp(0.0, 1.0);
            let time_floor = (1.0 - (elapsed_ticks as f32 / 28.0)).clamp(0.0, 1.0);
            let target_abyss = smoothstep(y_norm.max(time_floor * 0.85));
            // Depth veil opens FIRST so the player sees the pitch-black sky & rushing terrain,
            // then the sky itself smoothly brightens from black -> indigo -> bright Wilds blue!
            let target_veil = if target_abyss > 0.56 {
                smoothstep((target_abyss - 0.56) / 0.44)
            } else {
                0.0
            };
            st.skyfall_abyss += (target_abyss - st.skyfall_abyss) * 0.16;
            st.skyfall_veil += (target_veil - st.skyfall_veil) * 0.20;
            if st.skyfall_abyss < 0.008 && target_abyss < 0.008 {
                st.skyfall_abyss = 0.0;
                st.skyfall_veil = 0.0;
            }
            horizon_os::set_skyfall_abyss(st.skyfall_abyss);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_baf2_proto::{
        MENU_ASSEMBLER_7, MENU_BURNER_5, MENU_DRILL_3, MENU_DRILL_BURNER_4, MENU_ELEC_4,
        MENU_GEN_1, MENU_MOB_7,
    };

    #[test]
    fn only_a_completed_local_core_delivery_reveals_the_island() {
        let core = ModalKind::HomesteadCore;
        let old = HudSync { core_tier: 4, open_modal: core, ..HudSync::default() };
        let next = HudSync { core_tier: 5, open_modal: ModalKind::None, ..HudSync::default() };
        assert!(reveal_core(core, &old, &next));
        assert!(!reveal_core(ModalKind::Quests, &old, &next));
        assert!(!reveal_core(core, &old, &old));
        assert!(!reveal_core(core, &old, &HudSync { open_modal: core, ..next.clone() }));
        assert!(!reveal_core(core, &old, &HudSync { core_tier: 4, ..next.clone() }));
        assert!(!reveal_core(core, &old, &HudSync { core_tier: 3, ..next.clone() }));
        assert!(!reveal_core(core, &HudSync::default(), &next));
    }

    struct Repository {
        kind: PackType,
        packs: Vec<PackRegistration>,
    }
    impl PackFinders for Repository {
        fn pack_type(&self) -> PackType {
            self.kind
        }
        fn add_pack_finders(&mut self, pack: PackRegistration) -> Result<(), PackFinderError> {
            self.packs.push(pack);
            Ok(())
        }
    }

    #[test]
    fn solar_pop_is_a_required_hidden_client_pack_inside_the_mod_package() {
        let mut client = Repository { kind: PackType::ClientResources, packs: Vec::new() };
        register_solar_pop(&mut client).unwrap();
        let [pack] = client.packs.as_slice() else {
            panic!("one pack expected, got {}", client.packs.len());
        };
        assert_eq!(pack.pack_type, PackType::ClientResources);
        assert!(pack.always_active && pack.hidden);
        assert_eq!(pack.position, PackPosition::Bottom);
        // The engine resolves the namespace to a loaded mod package: it must be the content
        // mod `baf2` (baf2.hmod), and the path the one `texture-pack/build.py` writes (`EMBED`).
        assert_eq!(pack.location.namespace(), "baf2");
        assert_eq!(pack.location.path(), "assets/baf2/resourcepacks/solar_pop");

        // The server's data-pack repository asks too: nothing is added there.
        let mut server = Repository { kind: PackType::ServerData, packs: Vec::new() };
        register_solar_pop(&mut server).unwrap();
        assert!(server.packs.is_empty());
    }

    #[test]
    fn all_seven_vertical_machine_menus_fit_cleanly_in_176x196() {
        let expected = [
            (MENU_BURNER_5, 5usize),
            (MENU_ELEC_4, 4),
            (MENU_ASSEMBLER_7, 7),
            (MENU_MOB_7, 7),
            (MENU_DRILL_3, 3),
            (MENU_DRILL_BURNER_4, 4),
            (MENU_GEN_1, 1),
        ];
        for (mid, cnt) in expected {
            let coords = machines::slot_coords_for_menu(mid);
            assert_eq!(coords.len(), cnt, "slot count mismatch for {mid}");
            for &(sx, sy, _) in coords {
                assert!(sx >= 30.0 && sx + 16.0 <= 166.0, "{mid} slot x={sx} overflows 176px vertical panel");
                assert!(sy >= 24.0 && sy + 16.0 <= 82.0, "{mid} slot y={sy} collides with header or player inventory");
            }
        }
    }

    #[test]
    fn client_edit_refusal_respects_all_anti_grief_zones_and_island_bounds() {
        use horizon_baf2_proto::EditPermissionHint;
        let mut hud = HudSync {
            current_map: "hub".into(),
            edit_permission: None,
            ..HudSync::default()
        };
        assert!(client_edit_refusal_at(&hud, [0, 64, 0]).is_some());

        hud.current_map = "islands".into();
        hud.edit_permission = Some(EditPermissionHint::ReadOnly {
            reason: "Île protégée : visite en lecture seule".into(),
        });
        assert!(client_edit_refusal_at(&hud, [10, 64, 10]).is_some());

        hud.edit_permission = Some(EditPermissionHint::EditableBox {
            min_x: -92,
            max_x: 91,
            min_y: 36,
            max_y: 255,
            min_z: -92,
            max_z: 91,
        });
        assert!(client_edit_refusal_at(&hud, [0, 64, 0]).is_none());
        assert!(client_edit_refusal_at(&hud, [91, 255, -92]).is_none());
        assert!(client_edit_refusal_at(&hud, [92, 64, 0]).is_some());
        assert!(client_edit_refusal_at(&hud, [0, 35, 0]).is_some());

        hud.edit_permission = Some(EditPermissionHint::Unrestricted);
        assert!(client_edit_refusal_at(&hud, [5000, 10, -5000]).is_none());

        assert!(is_public_ui_block_in_map("hub", "baf2:homestead_core"));
        assert!(is_public_ui_block_in_map("hub", "baf2:wireless_terminal"));
        assert!(!is_public_ui_block_in_map("islands", "baf2:homestead_core"));
        assert!(is_public_ui_block_in_map("wilds", "baf2:drop_pad"));
        assert!(is_public_ui_block_in_map("wilds", "baf2:wilds_chest_3"));
        assert!(is_public_ui_block_in_map("wilds", "baf2:wilds_tablet"));
        assert!(is_public_ui_block_in_map("wilds", "minecraft:lever"));
        assert!(!is_public_ui_block_in_map("hub", "baf2:wilds_chest_1"));
    }

    #[test]
    fn touch_hit_slop_and_spatial_dpad_focus_work_cleanly() {
        let buttons = vec![
            HitButton {
                rect: [20.0, 20.0, 12.0, 12.0],
                kind: ButtonAction::ToggleAccordion,
            },
            HitButton {
                rect: [100.0, 20.0, 40.0, 16.0],
                kind: ButtonAction::CloseModScreen,
            },
            HitButton {
                rect: [20.0, 60.0, 40.0, 16.0],
                kind: ButtonAction::OpenPatchNotes,
            },
        ];
        // Slight miss near small 12x12 button: KBM returns None, Touch mode catches via hit-slop!
        assert!(hit_test_button(&buttons, [17.0, 17.0], false).is_none());
        assert!(matches!(
            hit_test_button(&buttons, [17.0, 17.0], true).map(|b| &b.kind),
            Some(ButtonAction::ToggleAccordion)
        ));

        // Spatial 4-way D-pad focus navigation
        assert_eq!(step_spatial_focus(&buttons, None, 0, 1), Some(0));
        assert_eq!(step_spatial_focus(&buttons, Some(0), 1, 0), Some(1));
        assert_eq!(step_spatial_focus(&buttons, Some(0), 0, 1), Some(2));
        assert_eq!(step_spatial_focus(&buttons, Some(2), 0, -1), Some(0));
        assert_eq!(step_spatial_focus(&buttons, Some(1), -1, 0), Some(0));

        // Scrolled list buttons remain clipped to the visible viewport (clickable on first tap
        // regardless of prior cursor position, and never intercepting clicks when scrolled out)
        let clip = [10.0, 20.0, 100.0, 80.0];
        assert_eq!(clip_hit_rect([12.0, 25.0, 80.0, 16.0], clip), Some([12.0, 25.0, 80.0, 16.0]));
        assert_eq!(clip_hit_rect([12.0, 14.0, 80.0, 16.0], clip), Some([12.0, 20.0, 80.0, 10.0]));
        assert_eq!(clip_hit_rect([12.0, 0.0, 80.0, 16.0], clip), None);
        assert_eq!(clip_hit_rect([12.0, 105.0, 80.0, 16.0], clip), None);
    }
}
