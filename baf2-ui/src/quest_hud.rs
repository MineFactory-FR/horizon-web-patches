//! The quest HUD: the mission card, the side quest, the "mission accomplished" banner, the
//! marker over the guide's target and the pointer above the hotbar.
//!
//! Every text is drawn at the font's own size (scale 1): the smaller text the old tracker used
//! was the main reason it read badly. The card says one thing to do, as a verb, an object and a
//! place, in the game's language (French or English).

use crate::world_overlay::{
    HUD_KEYCAP_BG, HUD_KEYCAP_BORDER, HUD_MON_BG, HUD_MON_BORDER, HUD_MON_HAIR, HUD_MON_INSET,
    era_monitor_accent,
};
use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_LIME, BX_TEXT_WHITE, draw_item_id, draw_rect_outline,
    draw_scaled_text, scaled_text_width,
};
use horizon_baf2_proto::{
    ActiveQuestCard, HudSync, QUEST_CARD_FORGE, QUEST_CARD_SIDE, QuestBanner, QuestStep,
    StepVerb, find_quest, pretty_item_name,
};
use mod_api::{ClientHost, DrawContext};

/// Width of the floating right-docked Tactical Objective Ribbon, in GUI pixels.
pub const CARD_W: f32 = 162.0;
/// Width of the soft left feathered fade wing in front of the ribbon body.
const FEATHER_W: f32 = 10.0;
/// How long the "mission accomplished" banner stays, in ticks.
pub const BANNER_TICKS: u16 = 96;
/// The mission card is shown in full this long when the player joins...
const FULL_TICKS_FIRST: u16 = 160;
/// ...and this long when a new mission starts, the first part under a "new mission" header.
const FULL_TICKS_NEW: u16 = 240;
const NEW_TICKS: u16 = 120;
/// How long the side quest glows softly when it changes or moves forward.
const SIDE_OPEN_TICKS: u16 = 140;
const STEP_FLASH_TICKS: u8 = 24;
const GAIN_FLASH_TICKS: u8 = 30;
/// Duration of the fluid right-to-left glide-in when a new mission arrives (`200 ms`).
const SLIDE_IN_SECS: f32 = 0.20;
/// Duration of the luminous shimmer sweep along the progress ribbon (`550 ms`).
const SHIMMER_SECS: f32 = 0.55;

const INK: u32 = 0xFF1A_1300;
const PANEL: u32 = HUD_MON_BG;
const PANEL_EDGE: u32 = HUD_MON_BORDER;
const BOX: u32 = HUD_MON_INSET;
const TRACK: u32 = HUD_MON_INSET;
const TRACK_EDGE: u32 = HUD_MON_BORDER;
const MUTED: u32 = 0xFFA2_AEC6;

/// What changed on the quest HUD lately, plus 60+ FPS frame-rate-independent interpolation state
/// (smooth slide-in, lerped progress fill, shimmer sweep, and silky compass rotation).
#[derive(Clone, Debug)]
pub struct QuestHudAnim {
    seen: bool,
    main_key: String,
    main_step: (StepVerb, String, String),
    main_have: u32,
    side_key: String,
    side_have: u32,
    last_banner_seq: u32,
    /// The mission card shows in full while this runs, then folds to the step alone.
    pub full_ticks: u16,
    /// The header highlights briefly while a new mission starts.
    pub new_ticks: u16,
    /// The step just changed.
    pub step_flash: u8,
    /// The count just went up.
    pub gain_flash: u8,
    pub side_open_ticks: u16,
    pub banner: Option<QuestBanner>,
    pub banner_ticks: u16,
    /// Smoothly interpolated progress ratio `[0.0..=1.0]` at 60+ FPS.
    pub progress_display: f32,
    /// Smooth entrance slide `[0.0..=1.0]` (`1.0` = settled flush at screen edge).
    pub slide_in: f32,
    /// Luminous shimmer wave phase `[0.0..=1.0]` (`>= 1.0` = inactive).
    pub shimmer_phase: f32,
    /// Side-quest cyan shimmer wave phase `[0.0..=1.0]` (`>= 1.0` = inactive).
    pub side_shimmer_phase: f32,
    /// Smoothly interpolated compass heading in radians (`None` before first target).
    pub angle_display: Option<f32>,
    /// Last render frame timestamp for frame-rate-independent easing.
    last_frame: Option<horizon_os::time::Instant>,
}

impl Default for QuestHudAnim {
    fn default() -> Self {
        Self {
            seen: false,
            main_key: String::new(),
            main_step: (StepVerb::Objective, String::new(), String::new()),
            main_have: 0,
            side_key: String::new(),
            side_have: 0,
            last_banner_seq: 0,
            full_ticks: 0,
            new_ticks: 0,
            step_flash: 0,
            gain_flash: 0,
            side_open_ticks: 0,
            banner: None,
            banner_ticks: 0,
            progress_display: 0.0,
            slide_in: 1.0,
            shimmer_phase: 1.0,
            side_shimmer_phase: 1.0,
            angle_display: None,
            last_frame: None,
        }
    }
}

/// What identifies the thing a card tracks: a quest, or an Endless Forge order.
fn card_key(card: &ActiveQuestCard) -> String {
    if card.quest_id.is_empty() {
        format!("forge:{}", card.index)
    } else {
        card.quest_id.clone()
    }
}

/// A step's identity for "did the instruction change": the count moves while it is done.
fn step_key(step: &QuestStep) -> (StepVerb, String, String) {
    (step.verb, step.item.clone(), step.place.clone())
}

impl QuestHudAnim {
    /// Reads a fresh sync and starts what it calls for: a new mission, a new step, a gain.
    pub fn observe(&mut self, hud: &HudSync) {
        let main = hud.active_main_card.as_ref();
        let key = main.map(card_key).unwrap_or_default();
        let step = main.map(|c| step_key(&c.step)).unwrap_or_default();
        let have = main.map_or(0, |c| c.have);
        if !self.seen {
            self.full_ticks = FULL_TICKS_FIRST;
            let need = main.map_or(1, |c| c.need.max(1));
            self.progress_display = (have as f32 / need as f32).clamp(0.0, 1.0);
            self.slide_in = 0.0;
        } else if key != self.main_key {
            if !key.is_empty() {
                self.full_ticks = FULL_TICKS_NEW;
                self.new_ticks = NEW_TICKS;
                self.slide_in = 0.0;
                self.shimmer_phase = 0.0;
                let need = main.map_or(1, |c| c.need.max(1));
                self.progress_display = (have as f32 / need as f32).clamp(0.0, 1.0);
            }
        } else {
            if step != self.main_step {
                self.step_flash = STEP_FLASH_TICKS;
                self.shimmer_phase = 0.0;
            }
            if have > self.main_have {
                self.gain_flash = GAIN_FLASH_TICKS;
                self.shimmer_phase = 0.0;
            }
        }
        self.main_key = key;
        self.main_step = step;
        self.main_have = have;

        let side = hud.active_side_card.as_ref();
        let side_key = side.map(card_key).unwrap_or_default();
        let side_have = side.map_or(0, |c| c.have);
        if self.seen
            && !side_key.is_empty()
            && (side_key != self.side_key || side_have > self.side_have)
        {
            self.side_open_ticks = SIDE_OPEN_TICKS;
            self.side_shimmer_phase = 0.0;
        }
        self.side_key = side_key;
        self.side_have = side_have;
        self.seen = true;

        if let Some(banner) = hud.quest_banner.as_ref()
            && banner.seq != 0
            && banner.seq != self.last_banner_seq
        {
            self.last_banner_seq = banner.seq;
            self.banner = Some(banner.clone());
            self.banner_ticks = BANNER_TICKS;
        }
    }

    /// One client tick.
    pub fn tick(&mut self) {
        self.full_ticks = self.full_ticks.saturating_sub(1);
        self.new_ticks = self.new_ticks.saturating_sub(1);
        self.step_flash = self.step_flash.saturating_sub(1);
        self.gain_flash = self.gain_flash.saturating_sub(1);
        self.side_open_ticks = self.side_open_ticks.saturating_sub(1);
        self.banner_ticks = self.banner_ticks.saturating_sub(1);
        if self.banner_ticks == 0 {
            self.banner = None;
        }
    }

    /// Whether the banner is on screen (the top-centre block tooltip waits for it).
    pub fn banner_showing(&self) -> bool {
        self.banner_ticks > 0 && self.banner.is_some()
    }

    /// Advances 60+ FPS frame-rate-independent animations (`progress_display`, `slide_in`,
    /// `shimmer_phase`, `side_shimmer_phase`, `angle_display`).
    pub fn step_frame(&mut self, target_ratio: f32, target_angle: Option<f32>) {
        let now = horizon_os::time::Instant::now();
        let dt = self
            .last_frame
            .map_or(0.016, |prev| now.saturating_duration_since(prev).as_secs_f32())
            .clamp(0.001, 0.08);
        self.last_frame = Some(now);
        self.advance_dt(dt, target_ratio, target_angle);
    }

    /// Deterministic easing core tested cleanly in unit tests.
    pub(crate) fn advance_dt(&mut self, dt: f32, target_ratio: f32, target_angle: Option<f32>) {
        let target_ratio = target_ratio.clamp(0.0, 1.0);
        let prog_k = 1.0 - (-dt * 12.0).exp();
        if (self.progress_display - target_ratio).abs() < 0.002 {
            self.progress_display = target_ratio;
        } else {
            self.progress_display += (target_ratio - self.progress_display) * prog_k;
        }

        if self.slide_in < 1.0 {
            self.slide_in = (self.slide_in + dt / SLIDE_IN_SECS).min(1.0);
        }
        if self.shimmer_phase < 1.0 {
            self.shimmer_phase = (self.shimmer_phase + dt / SHIMMER_SECS).min(1.0);
        }
        if self.side_shimmer_phase < 1.0 {
            self.side_shimmer_phase = (self.side_shimmer_phase + dt / SHIMMER_SECS).min(1.0);
        }

        if let Some(target) = target_angle {
            match self.angle_display {
                Some(cur) => {
                    let mut delta = target - cur;
                    while delta > std::f32::consts::PI {
                        delta -= std::f32::consts::TAU;
                    }
                    while delta < -std::f32::consts::PI {
                        delta += std::f32::consts::TAU;
                    }
                    let ang_k = 1.0 - (-dt * 16.0).exp();
                    self.angle_display = Some(cur + delta * ang_k);
                }
                None => self.angle_display = Some(target),
            }
        } else {
            self.angle_display = None;
        }
    }
}

// ------------------------------------------------------------------------------------ words

/// Whether the game runs in French (`language.code` of the selected language).
pub fn is_french(host: &dyn ClientHost) -> bool {
    host.translate("language.code")
        .is_some_and(|code| code.to_ascii_lowercase().starts_with("fr"))
}

/// An item's or block's name as the player reads it elsewhere: the selected language's own
/// name in French, the HUD's English name otherwise.
pub fn thing_name(host: &dyn ClientHost, fr: bool, id: &str) -> String {
    if id.is_empty() {
        return String::new();
    }
    if fr {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        // The item first: Wheat is "Blé" as an item and "Plants de blé" as the crop block.
        for kind in ["item", "block"] {
            if let Some(name) = host.translate(&format!("{kind}.{ns}.{path}")) {
                return name;
            }
        }
    }
    pretty_item_name(id)
}

/// The verb of a step, in capitals.
pub fn verb_word(verb: StepVerb, fr: bool) -> &'static str {
    match (verb, fr) {
        (StepVerb::Objective, true) => "OBJECTIF",
        (StepVerb::Objective, false) => "OBJECTIVE",
        (StepVerb::Place, true) => "POSER",
        (StepVerb::Place, false) => "PLACE",
        (StepVerb::Open, true) => "OUVRIR",
        (StepVerb::Open, false) => "OPEN",
        (StepVerb::UseOn, true) => "UTILISER",
        (StepVerb::UseOn, false) => "USE",
        (StepVerb::Take, true) => "PRENDRE",
        (StepVerb::Take, false) => "TAKE",
        (StepVerb::Craft, true) => "FABRIQUER",
        (StepVerb::Craft, false) => "CRAFT",
        (StepVerb::Load, true) => "CHARGER",
        (StepVerb::Load, false) => "LOAD",
        (StepVerb::Collect, true) => "RÉCUPÉRER",
        (StepVerb::Collect, false) => "COLLECT",
        (StepVerb::Mine, true) => "MINER",
        (StepVerb::Mine, false) => "MINE",
        (StepVerb::Chop, true) => "COUPER",
        (StepVerb::Chop, false) => "CHOP",
        (StepVerb::Harvest, true) => "RÉCOLTER",
        (StepVerb::Harvest, false) => "HARVEST",
        (StepVerb::Deliver, true) => "LIVRER",
        (StepVerb::Deliver, false) => "DELIVER",
        (StepVerb::Deploy, true) => "ALLER DANS LE WILD",
        (StepVerb::Deploy, false) => "GO TO THE WILD",
        (StepVerb::Power, true) => "ALIMENTER L'ÎLE",
        (StepVerb::Power, false) => "POWER THE ISLAND",
        (StepVerb::Charge, true) => "MAINTENIR LA CHARGE",
        (StepVerb::Charge, false) => "HOLD THE CHARGE",
    }
}

/// The verb as the marker over the target writes it ("Poser").
fn verb_title(verb: StepVerb, fr: bool) -> String {
    let word = verb_word(verb, fr);
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_string() + &chars.as_str().to_lowercase(),
        None => String::new(),
    }
}

/// A hint key's wording; empty for a key this client does not know.
pub fn hint_word(key: &str, fr: bool) -> &'static str {
    match (key, fr) {
        ("back_to_tree", true) => "dos à un arbre",
        ("back_to_tree", false) => "its back to a tree",
        ("cuts_behind", true) => "il coupe l'arbre derrière lui",
        ("cuts_behind", false) => "it cuts the tree behind it",
        ("anywhere", true) => "où vous voulez",
        ("anywhere", false) => "anywhere you like",
        ("by_hand", true) => "ou touche K",
        ("by_hand", false) => "or press K",
        ("facing_collider", true) => "à 1-3 blocs, face au Collisionneur",
        ("facing_collider", false) => "1-3 blocks away, facing the Collider",
        ("fill_shell", true) => "coque à remplir",
        ("fill_shell", false) => "fill the shell",
        ("start_reactor", true) => "combustible, eau, démarrage",
        ("start_reactor", false) => "fuel, water, start",
        ("resize_reactor", true) => "à agrandir en mode Plan",
        ("resize_reactor", false) => "resize it in Plan Mode",
        ("on_deposit", true) => "sur un gisement",
        ("on_deposit", false) => "on an ore deposit",
        ("right_click_belt", true) => "clic droit : le tapis se vide",
        ("right_click_belt", false) => "right-click: the belt empties",
        ("growing_back", true) => "l'arbre repousse",
        ("growing_back", false) => "the tree is growing back",
        ("on_dirt", true) => "sur de la terre : un arbre y pousse",
        ("on_dirt", false) => "on dirt: a tree grows there",
        ("over_void", true) => "hors de l'île, au-dessus du vide",
        ("over_void", false) => "past the edge, over the void",
        ("ruin_fields", true) => "une ferme du Wild",
        ("ruin_fields", false) => "a farm of the Wild",
        ("copper_wilds", true) => "Mer de Sel",
        ("copper_wilds", false) => "Salt Sea",
        ("gold_wilds", true) => "Terres Ocres",
        ("gold_wilds", false) => "Ochre Badlands",
        ("deep_wilds", true) => "Monts Fendus",
        ("deep_wilds", false) => "Shattered Peaks",
        ("isotope_comet", true) => "Champ d'Impact",
        ("isotope_comet", false) => "Impact Field",
        ("forge_order", true) => "les objets de la commande",
        ("forge_order", false) => "the order's items",
        ("coal_to_drill", true) => "de la foreuse à charbon à celle du fer",
        ("coal_to_drill", false) => "from the coal drill to the iron drill",
        ("pick_product", true) => "choisissez ce qu'il fabrique",
        ("pick_product", false) => "pick what it makes",
        ("pick_plant", true) => "choisissez une plante",
        ("pick_plant", false) => "pick a plant",
        ("take_something", true) => "prenez-y quelque chose",
        ("take_something", false) => "take something out",
        ("field_behind", true) => "champ de 3x3 derrière elle",
        ("field_behind", false) => "the 3x3 field behind it",
        ("apart", true) => "à 3 blocs de tout autre gisement",
        ("apart", false) => "3 blocks from any other deposit",
        ("output_port", true) => "port réglé sur Sortie",
        ("output_port", false) => "a port set to Output",
        ("in_the_wilds", true) => "dans le Wild, puis chez vous",
        ("in_the_wilds", false) => "in the Wilds, then at home",
        ("on_a_creature", true) => "sur une créature",
        ("on_a_creature", false) => "on a creature",
        ("keep_flying", true) => "encore et encore pour monter",
        ("keep_flying", false) => "again and again to climb",
        ("old_works", true) => "un coffre de la Cité-Forge",
        ("old_works", false) => "a chest of the Cité-Forge",
        ("cool_reactor", true) => "à relier au réacteur",
        ("cool_reactor", false) => "pipe it to the reactor",
        ("overdrive", true) => "activez l'Overdrive",
        ("overdrive", false) => "switch Overdrive on",
        _ => "",
    }
}

/// A card's fixed words.
fn word(key: &str, fr: bool) -> &'static str {
    match (key, fr) {
        ("new", true) => "NOUVELLE MISSION",
        ("new", false) => "NEW MISSION",
        ("reward", true) => "Récompense",
        ("reward", false) => "Reward",
        ("side", true) => "QUÊTE ANNEXE",
        ("side", false) => "SIDE QUEST",
        ("done", true) => "MISSION ACCOMPLIE",
        ("done", false) => "MISSION COMPLETE",
        ("side_done", true) => "QUÊTE ANNEXE ACCOMPLIE",
        ("side_done", false) => "SIDE QUEST COMPLETE",
        ("next", true) => "Mission suivante",
        ("next", false) => "Next mission",
        ("forge", true) => "FORGE SANS FIN",
        ("forge", false) => "ENDLESS FORGE",
        _ => "",
    }
}

/// A quest's title in the game's language. The server sends the French one (`title_fr`); the
/// English one is the quest's own, else `fallback`.
pub fn quest_title(id: &str, fallback: &str, title_fr: &str, fr: bool) -> String {
    if fr && !title_fr.is_empty() {
        return title_fr.to_owned();
    }
    find_quest(id).map_or(fallback, |quest| quest.title).to_owned()
}

/// A card's objective sentence in the game's language.
pub(crate) fn card_objective(card: &ActiveQuestCard, fr: bool) -> String {
    if fr && !card.objective_fr.is_empty() {
        return card.objective_fr.clone();
    }
    find_quest(&card.quest_id).map_or("", |quest| quest.objective).to_owned()
}

/// A step put in words: what to do, to what, where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepWords {
    pub verb: String,
    pub object: String,
    pub place: String,
    pub hint: String,
    /// The item whose icon stands for the step.
    pub icon: String,
}

/// Words a step. `objective` is the sentence shown for a quest the guide has no step for.
pub fn step_words(host: &dyn ClientHost, fr: bool, step: &QuestStep, objective: &str) -> StepWords {
    if step.verb == StepVerb::Objective {
        return StepWords {
            verb: verb_word(step.verb, fr).to_owned(),
            object: objective.to_owned(),
            ..StepWords::default()
        };
    }
    let mut verb = verb_word(step.verb, fr).to_owned();
    if step.count > 1 {
        verb.push_str(&format!(" ×{}", step.count));
    }
    let item = thing_name(host, fr, &step.item);
    let place = thing_name(host, fr, &step.place);
    let with = thing_name(host, fr, &step.with);
    // A step about a place alone ("open the Core") has the place as its object.
    let (object, place) = if item.is_empty() {
        (place, String::new())
    } else if with.is_empty() {
        (item, place)
    } else {
        (format!("{with} + {item}"), place)
    };
    let hint = if step.hint == "by_hand" {
        let key = crate::keybinds::key_badge(crate::keybinds::KEY_DIRECT_CRAFT);
        if fr {
            format!("ou touche {key}")
        } else {
            format!("or press {key}")
        }
    } else {
        hint_word(&step.hint, fr).to_owned()
    };
    StepWords {
        verb,
        object,
        place,
        hint,
        icon: if step.item.is_empty() { step.place.clone() } else { step.item.clone() },
    }
}

// ---------------------------------------------------------------------------------- drawing

/// `argb` with its alpha multiplied by `mul`.
fn fade(argb: u32, mul: f32) -> u32 {
    let alpha = (((argb >> 24) & 0xFF) as f32 * mul.clamp(0.0, 1.0)).round() as u32;
    (alpha.min(255) << 24) | (argb & 0x00FF_FFFF)
}

/// A card's body: unified `#141824` Industrial Dark Monitor with crisp 1 px slate border.
fn panel(draw: &mut dyn DrawContext, r: [f32; 4], alpha: f32) {
    draw.fill(r, fade(PANEL, alpha));
    draw_rect_outline(draw, r, 1.0, fade(PANEL_EDGE, alpha));
}

/// A one-pixel frame.
fn frame(draw: &mut dyn DrawContext, r: [f32; 4], argb: u32) {
    draw.fill([r[0], r[1], r[2], 1.0], argb);
    draw.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], argb);
    draw.fill([r[0], r[1] + 1.0, 1.0, r[3] - 2.0], argb);
    draw.fill([r[0] + r[2] - 1.0, r[1] + 1.0, 1.0, r[3] - 2.0], argb);
}

/// `text` cut with an ellipsis so that it fits `max_w`.
fn fit(draw: &dyn DrawContext, text: &str, max_w: f32) -> String {
    fit_by(text, max_w, |s| draw.text_width(s))
}

/// [`fit`] over any way to measure a string.
fn fit_by(text: &str, max_w: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= max_w {
        return text.to_owned();
    }
    cut_by(text, max_w, width)
}

/// `text` ending with an ellipsis, shortened until both fit `max_w`.
fn cut_by(text: &str, max_w: f32, width: impl Fn(&str) -> f32) -> String {
    let mut out: String = text.to_owned();
    while !out.is_empty() && width(&format!("{}…", out.trim_end())) > max_w {
        out.pop();
    }
    format!("{}…", out.trim_end())
}

/// [`wrap_by`] over any way to measure a string.
fn wrap_by(text: &str, max_w: f32, max_lines: usize, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if max_lines == 0 {
        return lines;
    }
    for word in text.split_whitespace() {
        let joined = lines.last().map(|cur| format!("{cur} {word}"));
        match joined {
            Some(joined) if width(&joined) <= max_w => {
                if let Some(cur) = lines.last_mut() {
                    *cur = joined;
                }
            }
            _ if lines.len() < max_lines => lines.push(word.to_owned()),
            _ => {
                // Out of lines: the last one keeps its whole words and takes the ellipsis.
                if let Some(last) = lines.last_mut() {
                    *last = cut_by(last, max_w, &width);
                }
                break;
            }
        }
    }
    // A single word wider than the line is cut too.
    for line in &mut lines {
        if width(line) > max_w {
            *line = fit_by(line, max_w, &width);
        }
    }
    lines
}

/// Where the guide's target is for the player: how far, and how far to turn.
#[derive(Clone, Copy, Debug)]
pub struct TargetView {
    /// Blocks to the target, on the ground.
    pub dist: f32,
    /// Radians to turn to face it: positive to the right.
    pub angle: f32,
    /// Where it shows on screen, in GUI pixels; `None` out of view.
    pub screen: Option<[f32; 2]>,
}

/// Vertical world-space clearance above `target[1]` so the HUD label floats cleanly above the
/// 3D amber pointer pyramid (and stays clear of low foreground monuments such as the T1 Core).
pub(crate) fn target_marker_y_offset(dist: f64) -> f64 {
    let far = ((dist - 5.0) / 2.0).clamp(0.0, 1.0);
    let size = (dist / 10.0).clamp(1.0, 3.2);
    // Close by (`dist <= 5`): no 3D pointer is drawn -> float neatly above the block top.
    // Further away: clear the bobbing pyramid cap (`top + 0.32 + 0.43 * size`) with breathing room.
    0.95 + far * (0.45 + 0.36 * (size - 1.0))
}

/// Reads the target's place against the camera.
pub fn target_view(host: &dyn ClientHost, target: [f64; 3], size: [f32; 2]) -> Option<TargetView> {
    let cam = host.camera()?;
    let dx = target[0] - cam.position[0];
    let dz = target[2] - cam.position[2];
    let dist = (dx * dx + dz * dz).sqrt();
    let angle = turn_angle(f64::from(cam.yaw), dx, dz);
    let y_off = target_marker_y_offset(dist);
    let screen = host
        .project([target[0], target[1] + y_off, target[2]])
        .map(|ndc| [(ndc[0] + 1.0) * 0.5 * size[0], (1.0 - ndc[1]) * 0.5 * size[1]])
        .filter(|at| at[0] >= 10.0 && at[0] <= size[0] - 10.0 && at[1] >= 14.0 && at[1] <= size[1] - 44.0);
    Some(TargetView {
        dist: dist as f32,
        angle: angle as f32,
        screen,
    })
}

/// Radians to turn from yaw `yaw_deg` (Minecraft's: 0 looks south, +Z; 90 looks west) to face
/// the offset `(dx, dz)`: positive to the right, negative to the left.
pub fn turn_angle(yaw_deg: f64, dx: f64, dz: f64) -> f64 {
    let yaw = yaw_deg.to_radians();
    let forward = [-yaw.sin(), yaw.cos()];
    let right = [-yaw.cos(), -yaw.sin()];
    let ahead = dx * forward[0] + dz * forward[1];
    let side = dx * right[0] + dz * right[1];
    side.atan2(ahead)
}

/// A small arrow turned by `angle` (0 points up the screen, positive turns right), centred on `at`.
pub(crate) fn draw_arrow(draw: &mut dyn DrawContext, at: [f32; 2], angle: f32, size: f32, argb: u32) {
    let (sin, cos) = angle.sin_cos();
    let pt = |u: f32, v: f32| [at[0] + (u * cos + v * sin) * size, at[1] + (u * sin - v * cos) * size];
    // Head, then shaft: `v` runs along the arrow, `u` across it.
    draw.quad([pt(0.0, 1.0), pt(-0.9, -0.05), pt(0.0, 0.2), pt(0.9, -0.05)], argb);
    draw.quad([pt(-0.28, 0.2), pt(-0.28, -1.0), pt(0.28, -1.0), pt(0.28, 0.2)], argb);
}

/// Item chips of an Endless Forge order: each item and how many are in the bag.
pub(crate) fn draw_chips(host: &dyn ClientHost, draw: &mut dyn DrawContext, card: &ActiveQuestCard, x: f32, y: f32, w: f32) {
    let mut cx = x;
    for chip in card.chips.iter().take(4) {
        let done = chip.have >= chip.need;
        let label = format!("{}/{}", chip.have.min(chip.need), chip.need);
        let cw = 14.0 + draw.text_width(&label) + 3.0;
        if cx + cw > x + w {
            break;
        }
        draw.fill([cx, y, cw, 12.0], if done { 0xFF18_3824 } else { TRACK });
        frame(draw, [cx, y, cw, 12.0], if done { BX_LIME } else { TRACK_EDGE });
        draw_item_id(host, draw, &chip.item_id, [cx + 1.0, y + 1.0], 10.0);
        draw.text(&label, [cx + 13.0, y + 2.0], if done { BX_LIME } else { BX_TEXT_WHITE }, true);
        cx += cw + 2.0;
    }
}

/// The header's words and the card's title, by kind of card.
fn card_head(card: &ActiveQuestCard, fr: bool, new: bool) -> (String, String) {
    if card.kind == QUEST_CARD_FORGE {
        let title = match (fr, card.headline.contains("Matter")) {
            (true, true) => format!("Commande Matière n°{}", card.index),
            (true, false) => format!("Commande Étoile n°{}", card.index),
            (false, true) => format!("Matter order #{}", card.index),
            (false, false) => format!("Star order #{}", card.index),
        };
        return (word("forge", fr).to_owned(), title);
    }
    let header = if new {
        word("new", fr).to_owned()
    } else if card.total > 0 {
        format!("MISSION {}/{}", card.index, card.total)
    } else {
        "MISSION".to_owned()
    };
    (header, quest_title(&card.quest_id, &card.title, &card.title_fr, fr))
}

/// Draws a sleek integrated `[J]` keycap pill inside the ribbon eyebrow (skipped in Touch mode).
fn draw_keycap_pill(draw: &mut dyn DrawContext, key: &str, right_x: f32, y: f32) -> f32 {
    let tw = scaled_text_width(draw, key, 0.64, true);
    let kw = (tw + 6.0).max(11.0).ceil();
    let kx = right_x - kw;
    draw.fill([kx, y, kw, 9.5], HUD_KEYCAP_BG);
    draw_rect_outline(draw, [kx, y, kw, 9.5], 0.75, HUD_KEYCAP_BORDER);
    draw_scaled_text(
        draw,
        key,
        [kx + ((kw - tw) * 0.5).floor(), y + 1.6],
        0.64,
        BX_TEXT_WHITE,
        true,
        false,
    );
    kw
}

/// Converts a step's verb (`"FABRIQUER ×2"`) into readable title-case (`"Fabriquer ×2"`),
/// avoiding ALL-CAPS visual shouting while preserving count badges and readability.
fn verb_sentence_case(words: &StepWords) -> String {
    let mut chars = words.verb.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_string();
            for ch in chars {
                if ch == '×' {
                    out.push('×');
                } else {
                    for lc in ch.to_lowercase() {
                        out.push(lc);
                    }
                }
            }
            out
        }
        None => String::new(),
    }
}

/// Draws a silky borderless floating backdrop anchored to the right edge:
/// a 6-step feathered twilight fade on the left wing (`FEATHER_W`), transitioning seamlessly into
/// a uniform `#141824` body across `[x .. x + w]`, finished with a clean `2 px` luminous accent
/// spine on the right edge (`x + w - 2.0`). Zero rigid outer cage, zero internal halo bars!
fn draw_feathered_ribbon(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    accent: u32,
    base_alpha: f32,
    glow: f32,
) {
    // 6-step seamless feathered fade on the left wing (`[x - FEATHER_W .. x]`)
    const STEPS: usize = 6;
    const BODY_BG: u32 = 0xD414_1824;
    let step_w = FEATHER_W / STEPS as f32;
    for i in 0..STEPS {
        let frac = (i as f32 + 0.5) / STEPS as f32;
        let col = fade(BODY_BG, base_alpha * frac * frac);
        draw.fill([x - FEATHER_W + i as f32 * step_w, y, step_w + 0.5, h], col);
    }
    // Single uniform translucent dark monitor surface (zero mid-panel seam or hidden gradient bar)
    draw.fill([x, y, w, h], fade(BODY_BG, base_alpha));
    // Whisper-thin top edge hairline
    draw.fill([x, y, w, 0.75], fade(HUD_MON_HAIR, 0.45 * base_alpha));
    // Crisp 2px luminous right-edge spine
    let spine_col = if glow > 0.05 {
        blend_white(accent, glow * 0.45)
    } else {
        accent
    };
    draw.fill([x + w - 2.0, y, 2.0, h], fade(spine_col, base_alpha));
}

/// Lightens `argb` toward pure white by `t` (`0.0..=1.0`) for fluid shimmer & pulse accents.
fn blend_white(argb: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let a = (argb >> 24) & 0xFF;
    let ch = |shift: u32| -> u32 {
        let v = ((argb >> shift) & 0xFF) as f32;
        (v * inv + 255.0 * t).round().clamp(0.0, 255.0) as u32
    };
    (a << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// Draws a silky horizontal shimmer sweep across `[x, y, w, h]` at normalized `phase` (`0..1`).
fn draw_shimmer_sweep(draw: &mut dyn DrawContext, x: f32, y: f32, w: f32, h: f32, phase: f32, accent: u32) {
    if phase <= 0.0 || phase >= 1.0 {
        return;
    }
    let band_w = (w * 0.28).clamp(18.0, 44.0);
    let center = x - band_w * 0.5 + (w + band_w) * phase;
    let x0 = (center - band_w * 0.5).max(x);
    let x1 = (center + band_w * 0.5).min(x + w);
    if x1 <= x0 + 0.5 {
        return;
    }
    let env = (phase * std::f32::consts::PI).sin().clamp(0.0, 1.0);
    draw.fill([x0, y, x1 - x0, h], fade(blend_white(accent, 0.70), 0.75 * env));
}

/// Fluid Tactical Objective Ribbon (non-expanded right HUD):
/// - Borderless feathered twilight backdrop anchored to the right screen edge by a 2px Era spine
/// - Whisper eyebrow (`0.66×`) showing the FULL mission title (zero ugly truncation) + `[J]` pill
/// - Instant-clarity focal row: frameless floating `16×16` item icon over a soft diamond aura +
///   title-case Era verb + crisp pure-white hero target + right-aligned live counter (`0/2`)
/// - Contextual single-line cue (`◆ Établi` or hint) + silky 60 FPS rotating compass (`↗ 6 m`)
/// - Continuous 60 FPS lerped glowing progress hairline along the bottom edge with shimmer sweep.
#[allow(clippy::too_many_arguments)]
fn draw_main_ribbon(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    fr: bool,
    core_tier: u32,
    card: &ActiveQuestCard,
    anim: &QuestHudAnim,
    view: Option<TargetView>,
    base_x: f32,
    y: f32,
    tick: u32,
    touch_mode: bool,
) -> f32 {
    let w = CARD_W;
    let forge = card.kind == QUEST_CARD_FORGE;
    let accent = if forge { BX_GOLD } else { era_monitor_accent(core_tier) };
    let words = step_words(host, fr, &card.step, &card_objective(card, fr));
    let is_objective = card.step.verb == StepVerb::Objective;

    // Cubic ease-out slide-in from the right edge when a new mission starts
    let slide_rem = 1.0 - anim.slide_in.clamp(0.0, 1.0);
    let slide_px = (slide_rem * slide_rem * slide_rem * 16.0).round();
    let x = base_x + slide_px;
    let appear_alpha = (0.35 + 0.65 * anim.slide_in.clamp(0.0, 1.0)).clamp(0.0, 1.0);

    let tx = x + 28.0;
    let right_pad = 7.0;
    let text_w = (w - 28.0 - right_pad).max(60.0);

    // Measure hero target lines (1 crisp line for normal steps, up to 2 for freeform Objective text)
    let obj_lines = wrap_by(
        &words.object,
        text_w,
        if is_objective { 2 } else { 1 },
        |s| scaled_text_width(draw, s, 0.88, false),
    );
    let obj_h = (obj_lines.len().max(1) as f32) * 9.5;

    // Contextual footer row: Place / Hint on left + smooth compass distance on right
    let cue_text = if !words.place.is_empty() {
        Some((words.place.clone(), true))
    } else if !words.hint.is_empty() {
        Some((words.hint.clone(), false))
    } else {
        None
    };
    let has_cue_row = cue_text.is_some() || view.is_some();
    let forge_h = if forge { 14.5 } else { 0.0 };
    let cue_h = if has_cue_row { 9.5 } else { 0.0 };
    let body_h = (9.0 + obj_h + cue_h).max(22.0);
    let h = (14.5 + 3.0 + body_h + forge_h + 5.0).ceil();

    let step_flash = f32::from(anim.step_flash) / f32::from(STEP_FLASH_TICKS);
    let gain_flash = f32::from(anim.gain_flash) / f32::from(GAIN_FLASH_TICKS);
    let new_pulse = if anim.new_ticks > 0 {
        0.35 + 0.55 * ((tick as f32) * 0.22).sin().abs()
    } else {
        0.0
    };
    let glow = step_flash.max(gain_flash * 0.7).max(new_pulse * 0.65);

    draw_feathered_ribbon(draw, x, y, w, h, accent, appear_alpha, glow);

    // Band 1: Whisper Eyebrow — FULL mission title (0.66×) + sleek `[J]` pill
    let key_reserve = if !touch_mode {
        let key = crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS);
        draw_keycap_pill(draw, &key, x + w - 5.5, y + 2.2) + 4.5
    } else {
        0.0
    };
    let (_, title) = card_head(card, fr, false);
    let title_avail = (w - 8.5 - key_reserve).max(40.0);
    let title_fit = fit_by(&title, title_avail, |s| scaled_text_width(draw, s, 0.66, false));
    let eyebrow_col = if anim.new_ticks > 0 {
        blend_white(accent, 0.25)
    } else {
        0xFFA8_B8D2
    };
    draw_scaled_text(
        draw,
        &title_fit,
        [x + 4.0, y + 3.8],
        0.66,
        fade(eyebrow_col, appear_alpha),
        false,
        true,
    );

    // Subtle faded separator hairline (stronger near right spine, airy on left)
    draw.fill([x + 4.0, y + 13.5, w - 10.0, 0.75], fade(HUD_MON_HAIR, 0.45 * appear_alpha));

    // Band 2: Clean floating focal item icon (zero diamond/box background)
    let body_top = y + 16.5;
    let icon_cx = x + 14.5;
    let icon_cy = body_top + (body_h * 0.5).floor();
    draw_item_id(host, draw, &words.icon, [icon_cx - 8.0, icon_cy - 8.0], 16.0);

    // Row A: Readable Title-Case Era Verb (left) + crisp Counter `0/2` (right)
    let count_str = if !forge && card.need > 1 {
        Some(format!("{}/{}", card.have.min(card.need), card.need))
    } else {
        None
    };
    let count_w = count_str
        .as_deref()
        .map_or(0.0, |c| scaled_text_width(draw, c, 0.76, true) + 5.0);
    let verb_txt = verb_sentence_case(&words);
    let verb_fit = fit_by(&verb_txt, (text_w - count_w).max(32.0), |s| {
        scaled_text_width(draw, s, 0.72, true)
    });
    draw_scaled_text(
        draw,
        &verb_fit,
        [tx, body_top],
        0.72,
        fade(accent, appear_alpha),
        true,
        true,
    );
    if let Some(ref cstr) = count_str {
        let cw = scaled_text_width(draw, cstr, 0.76, true);
        let ccol = if gain_flash > 0.0 {
            BX_TEXT_WHITE
        } else if card.have > 0 {
            BX_LIME
        } else {
            0xFFD0_DCED
        };
        draw_scaled_text(
            draw,
            cstr,
            [x + w - right_pad - cw, body_top - 0.5],
            0.76,
            fade(ccol, appear_alpha),
            true,
            true,
        );
    }

    // Row B: Crisp Pure-White Hero Target (`Planches de chêne`)
    let mut cur_y = body_top + 9.0;
    for line in &obj_lines {
        draw_scaled_text(
            draw,
            line,
            [tx, cur_y],
            0.88,
            fade(BX_TEXT_WHITE, appear_alpha),
            false,
            true,
        );
        cur_y += 9.5;
    }

    // Row C: Contextual Place / Hint (left) + Smooth 60 FPS Rotating Compass Arrow & Distance (right)
    if has_cue_row {
        let mut right_edge = x + w - right_pad;
        if let Some(view) = view {
            let dtxt = format!("{} m", view.dist.round() as u32);
            let dw = scaled_text_width(draw, &dtxt, 0.70, true);
            right_edge -= dw;
            draw_scaled_text(
                draw,
                &dtxt,
                [right_edge, cur_y + 0.5],
                0.70,
                fade(BX_AMBER, appear_alpha),
                true,
                true,
            );
            right_edge -= 7.5;
            let smooth_ang = anim.angle_display.unwrap_or(view.angle);
            draw_arrow(
                draw,
                [right_edge + 2.5, cur_y + 3.8],
                smooth_ang,
                3.0,
                fade(BX_AMBER, appear_alpha),
            );
            right_edge -= 4.5;
        }
        if let Some((ref ctxt, is_place)) = cue_text {
            let avail = (right_edge - tx - if is_place { 7.0 } else { 0.0 }).max(24.0);
            let fitted = fit_by(ctxt, avail, |s| scaled_text_width(draw, s, 0.68, false));
            if is_place {
                let dcx = tx + 2.0;
                let dcy = cur_y + 3.2;
                draw.quad(
                    [[dcx, dcy - 2.0], [dcx + 2.0, dcy], [dcx, dcy + 2.0], [dcx - 2.0, dcy]],
                    fade(accent, 0.90 * appear_alpha),
                );
                draw_scaled_text(draw, &fitted, [tx + 6.5, cur_y + 0.5], 0.68, fade(MUTED, appear_alpha), false, true);
            } else {
                draw_scaled_text(draw, &fitted, [tx, cur_y + 0.5], 0.68, fade(MUTED, appear_alpha), false, true);
            }
        }
    }

    // Optional Endless Forge order item chips
    if forge {
        draw_chips(host, draw, card, x + 6.0, body_top + body_h + 1.5, w - 12.0);
    }

    // Bottom edge: Ultra-sleek 2.5px continuous 60 FPS lerped progress bar + shimmer sweep
    let bar_x = x + 4.0;
    let bar_y = y + h - 2.5;
    let bar_w = w - 6.0;
    if !forge && card.need > 1 {
        draw.fill([bar_x, bar_y, bar_w, 2.5], fade(0xCC09_0D18, appear_alpha));
        let fill_w = (bar_w * anim.progress_display.clamp(0.0, 1.0)).round();
        if fill_w > 0.5 {
            let fill_col = if gain_flash > 0.0 {
                blend_white(BX_LIME, gain_flash * 0.55)
            } else {
                BX_LIME
            };
            draw.fill([bar_x, bar_y, fill_w, 2.5], fade(fill_col, appear_alpha));
        }
        draw_shimmer_sweep(draw, bar_x, bar_y, bar_w, 2.5, anim.shimmer_phase, accent);
    } else {
        // Single-step or Forge quest: subtle luminous base accent hairline with shimmer sweep
        draw.fill([bar_x, bar_y + 1.0, bar_w, 1.5], fade(accent, 0.30 * appear_alpha));
        draw_shimmer_sweep(draw, bar_x, bar_y + 0.5, bar_w, 2.0, anim.shimmer_phase, accent);
    }

    h
}

/// Side quest as a whisper-light feathered twilight strip tucked cleanly below the main ribbon
/// (2px cyan right spine, glowing cyan diamond `◆`, title + `have/need`, smooth cyan shimmer).
#[allow(clippy::too_many_arguments)]
fn draw_side_ribbon(
    draw: &mut dyn DrawContext,
    fr: bool,
    card: &ActiveQuestCard,
    side_shimmer: f32,
    side_glow: f32,
    show_keycap: bool,
    x: f32,
    y: f32,
) -> f32 {
    let (w, h) = (CARD_W, 15.5);
    draw_feathered_ribbon(draw, x, y, w, h, BX_CYAN, 0.92, side_glow);

    // Tiny glowing cyan diamond on the left
    let dx = x + 7.5;
    let dy = y + h * 0.5;
    draw.quad(
        [[dx, dy - 2.3], [dx + 2.3, dy], [dx, dy + 2.3], [dx - 2.3, dy]],
        BX_CYAN,
    );

    let mut right = x + w - 6.0;
    if show_keycap {
        let key = crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS);
        let kw = draw_keycap_pill(draw, &key, right, y + 3.0);
        right -= kw + 4.5;
    }
    let count = format!("{}/{}", card.have.min(card.need), card.need.max(1));
    let cw = scaled_text_width(draw, &count, 0.72, true);
    draw_scaled_text(draw, &count, [right - cw, y + 4.5], 0.72, BX_CYAN, true, true);

    let title = quest_title(&card.quest_id, &card.title, &card.title_fr, fr);
    let avail = (right - cw - 5.5 - (x + 13.5)).max(24.0);
    let fitted = fit_by(&title, avail, |s| scaled_text_width(draw, s, 0.72, false));
    draw_scaled_text(draw, &fitted, [x + 13.5, y + 4.5], 0.72, 0xFFE2_ECF8, false, true);

    draw_shimmer_sweep(draw, x + 4.0, y + h - 1.5, w - 6.0, 1.5, side_shimmer, BX_CYAN);
    h
}

/// The fluid right-docked Tactical Objective Ribbon + Side Quest strip. Returns the stack's bottom.
#[allow(clippy::too_many_arguments)]
pub fn render_cards(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    hud: &HudSync,
    anim: &mut QuestHudAnim,
    view: Option<TargetView>,
    tick: u32,
    y: f32,
) -> f32 {
    let [sw, _] = draw.size();
    let fr = is_french(host);
    let touch_mode = horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH;
    let x = (sw - CARD_W - 3.0).floor();
    let target_ratio = hud
        .active_main_card
        .as_ref()
        .map_or(0.0, |c| c.have as f32 / c.need.max(1) as f32);
    anim.step_frame(target_ratio, view.map(|v| v.angle));

    let mut cy = y;
    let has_main = hud.active_main_card.is_some();
    if let Some(card) = hud.active_main_card.as_ref() {
        let h = draw_main_ribbon(
            host,
            draw,
            fr,
            hud.core_tier,
            card,
            anim,
            view,
            x,
            cy,
            tick,
            touch_mode,
        );
        cy += h + 3.5;
    }
    if let Some(card) = hud.active_side_card.as_ref().filter(|c| c.kind == QUEST_CARD_SIDE) {
        let side_glow = if anim.side_open_ticks > 0 {
            0.35 + 0.55 * ((tick as f32) * 0.24).sin().abs()
        } else {
            0.0
        };
        let h = draw_side_ribbon(
            draw,
            fr,
            card,
            anim.side_shimmer_phase,
            side_glow,
            !has_main && !touch_mode,
            x,
            cy,
        );
        cy += h + 3.0;
    }
    cy
}

/// The "mission accomplished" banner, top centre, while `anim.banner_ticks` runs.
#[allow(dead_code)]
pub fn render_banner(host: &dyn ClientHost, draw: &mut dyn DrawContext, anim: &QuestHudAnim) {
    render_banner_in_lane(host, draw, anim, 1, 0.0);
}

/// The "mission accomplished" banner centered inside `[0 .. sw - right_reserve]`.
pub fn render_banner_in_lane(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    anim: &QuestHudAnim,
    core_tier: u32,
    right_reserve: f32,
) {
    let Some(banner) = anim.banner.as_ref().filter(|_| anim.banner_ticks > 0) else {
        return;
    };
    let fr = is_french(host);
    let [sw, _] = draw.size();
    let lane_w = (sw - right_reserve).max(160.0);
    let age = f32::from(BANNER_TICKS - anim.banner_ticks);
    let left = f32::from(anim.banner_ticks);
    // In over 6 ticks, out over 12.
    let alpha = (age / 6.0).min(1.0).min(left / 12.0);
    let slide = (1.0 - (age / 7.0).min(1.0)).powi(2) * -10.0;
    let accent = if banner.is_side { BX_CYAN } else { era_monitor_accent(core_tier) };
    let ink = if banner.is_side { 0xFF06_1E26 } else { INK };
    let has_next = !banner.is_side && !banner.next_id.is_empty();
    let has_more = banner.more > 0;
    let w = 204.0_f32.min(lane_w - 12.0);
    let next_label = word("next", fr);
    let next_title = if has_next { quest_title(&banner.next_id, "", &banner.next_title_fr, fr) } else { String::new() };
    let next_inline = draw.text_width(next_label) + 5.0 + draw.text_width(&next_title) <= w - 12.0;
    let next_h = match (has_next, next_inline) {
        (false, _) => 0.0,
        (true, true) => 12.0,
        (true, false) => 22.0,
    };
    let h = 59.0 + next_h + if has_more { 10.0 } else { 0.0 };
    let x = ((lane_w - w) * 0.5).max(4.0).floor();
    let base_y = if horizon_os::active_input_mode() == horizon_os::INPUT_MODE_TOUCH {
        38.0
    } else {
        22.0
    };
    let y = base_y + slide.round();
    panel(draw, [x, y, w, h], alpha);
    draw.fill([x + 1.0, y + 1.0, w - 2.0, 19.0], fade(accent, alpha));
    let head = word(if banner.is_side { "side_done" } else { "done" }, fr);
    let scale = if scaled_text_width(draw, head, 1.5, true) <= w - 12.0 { 1.5 } else { 1.0 };
    let hw = scaled_text_width(draw, head, scale, true);
    let hy = y + if scale > 1.0 { 5.0 } else { 7.0 };
    draw_scaled_text(draw, head, [x + (w - hw) * 0.5, hy], scale, fade(ink, alpha), true, false);

    let title = fit(draw, &quest_title(&banner.quest_id, "", &banner.title_fr, fr), w - 12.0);
    let tw = draw.text_width(&title);
    draw.text(&title, [x + (w - tw) * 0.5, y + 25.0], fade(BX_TEXT_WHITE, alpha), true);

    let reward = fit(
        draw,
        &format!("+{} {}", banner.reward_count, thing_name(host, fr, &banner.reward_item)),
        w - 40.0,
    );
    let rw = draw.text_width(&reward) + 24.0;
    let rx = x + ((w - rw) * 0.5).floor();
    let ry = y + 37.0;
    draw.fill([rx, ry, rw, 16.0], fade(BOX, alpha));
    frame(draw, [rx, ry, rw, 16.0], fade(accent, alpha));
    if alpha > 0.6 {
        draw_item_id(host, draw, &banner.reward_item, [rx + 3.0, ry + 2.0], 12.0);
    }
    draw.text(&reward, [rx + 19.0, ry + 4.0], fade(BX_GOLD, alpha), true);

    let mut ly = y + 58.0;
    if has_more {
        let more = if fr {
            format!("+{} autre{} accomplie{}", banner.more, if banner.more > 1 { "s" } else { "" }, if banner.more > 1 { "s" } else { "" })
        } else {
            format!("+{} more complete", banner.more)
        };
        let mw = draw.text_width(&more);
        draw.text(&more, [x + (w - mw) * 0.5, ly], fade(MUTED, alpha), true);
        ly += 10.0;
    }
    if has_next {
        let lw = draw.text_width(next_label);
        let next = fit(draw, &next_title, w - 12.0);
        let nw = draw.text_width(&next);
        if next_inline {
            let nx = x + ((w - lw - 5.0 - nw) * 0.5).floor();
            draw.text(next_label, [nx, ly], fade(MUTED, alpha), true);
            draw.text(&next, [nx + lw + 5.0, ly], fade(BX_AMBER, alpha), true);
        } else {
            draw.text(next_label, [x + ((w - lw) * 0.5).floor(), ly], fade(MUTED, alpha), true);
            draw.text(&next, [x + ((w - nw) * 0.5).floor(), ly + 10.0], fade(BX_AMBER, alpha), true);
        }
    }
}

/// A little mouse with the button to press lit: left to dig, right to place or open.
fn draw_mouse(draw: &mut dyn DrawContext, x: f32, y: f32, left_button: bool) {
    draw.fill([x, y, 7.0, 10.0], 0xFFE8_ECF4);
    draw.fill([x + 1.0, y + 1.0, 5.0, 8.0], 0xFF14_1824);
    draw.fill([x + 1.0, y + 4.0, 5.0, 1.0], 0xFFE8_ECF4);
    draw.fill([x + 3.0, y + 1.0, 1.0, 3.0], 0xFFE8_ECF4);
    let bx = if left_button { x + 1.0 } else { x + 4.0 };
    draw.fill([bx, y + 1.0, 2.0, 3.0], BX_AMBER);
}

/// A double chevron pointing left or right, the "turn this way" of the edge marker: 11 wide,
/// 10 tall.
fn draw_chevrons(draw: &mut dyn DrawContext, x: f32, y: f32, to_right: bool, argb: u32) {
    for k in 0..2 {
        let ox = x + k as f32 * 5.0;
        // The stroke's x at the chevron's ends and at its point.
        let (ends, point) = if to_right { (ox, ox + 4.0) } else { (ox + 4.0, ox) };
        draw.quad([[ends, y], [ends + 2.0, y], [point + 2.0, y + 5.0], [point, y + 5.0]], argb);
        draw.quad([[point, y + 5.0], [point + 2.0, y + 5.0], [ends + 2.0, y + 10.0], [ends, y + 10.0]], argb);
    }
}

/// The marker of the guide's target on the HUD: a label over it while it is in view, a "turn
/// this way" tab at the screen's edge when it is not. `cards_bottom` keeps it off the cards.
pub fn render_target_marker(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    hud: &HudSync,
    view: TargetView,
    cards_bottom: f32,
    tick: u32,
) {
    render_target_marker_with_right(host, draw, hud, view, cards_bottom, CARD_W, false, tick);
}

/// Variant of [`render_target_marker`] that respects a full-height pinned right sidebar (`right_full_height`).
#[allow(clippy::too_many_arguments)]
pub fn render_target_marker_with_right(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    hud: &HudSync,
    view: TargetView,
    cards_bottom: f32,
    right_blocked_w: f32,
    right_full_height: bool,
    tick: u32,
) {
    let Some(wp) = hud.world_overlay.quest_waypoint.as_ref() else {
        return;
    };
    if view.dist < 1.6 || view.dist > 160.0 {
        return;
    }
    let fr = is_french(host);
    let [sw, sh] = draw.size();
    let words = step_words(host, fr, &wp.step, "");
    let dist_txt = format!("{} m", view.dist.round() as u32);
    if let Some(at) = view.screen {
        // In view: what stands there and how far, then what to do once close.
        let near = view.dist < 5.5 && wp.step.verb != StepVerb::Objective;
        let (lead, rest) = if near {
            (verb_title(wp.step.verb, fr), words.object.clone())
        } else if words.place.is_empty() {
            (words.object.clone(), dist_txt)
        } else {
            (words.place.clone(), dist_txt)
        };
        if lead.is_empty() {
            return;
        }
        let lead_w = draw.text_width(&lead);
        let pad = if near { 12.0 } else { 0.0 };
        let rest = fit(draw, &rest, (sw * 0.5 - lead_w - pad - 20.0).max(30.0));
        let w = 5.0 + pad + lead_w + 6.0 + draw.text_width(&rest) + 5.0;
        let max_x = if right_full_height {
            (sw - right_blocked_w - 6.0 - w).max(4.0)
        } else {
            (sw - w - 4.0).max(4.0)
        };
        let mut x = (at[0] - w * 0.5).round().clamp(4.0, max_x);
        let y = (at[1] - 15.0).round().clamp(16.0, sh - 60.0);
        // Never over the quest cards.
        if !right_full_height && y < cards_bottom && x + w > sw - right_blocked_w - 8.0 {
            x = (sw - right_blocked_w - 8.0 - w).max(4.0);
        }
        draw.fill([x - 1.0, y - 1.0, w + 2.0, 15.0], era_monitor_accent(hud.core_tier));
        draw.fill([x, y, w, 13.0], HUD_MON_BG);
        let mut tx = x + 5.0;
        if near {
            let left_button = matches!(wp.step.verb, StepVerb::Mine | StepVerb::Chop | StepVerb::Harvest);
            draw_mouse(draw, tx, y + 1.5, left_button);
            tx += pad;
        }
        draw.text(&lead, [tx, y + 3.0], era_monitor_accent(hud.core_tier), true);
        draw.text(&rest, [tx + lead_w + 6.0, y + 3.0], BX_TEXT_WHITE, true);
        return;
    }
    // Out of view: a tab on the side to turn to, with what is there and how far.
    let to_right = view.angle >= 0.0;
    let dw = draw.text_width(&dist_txt);
    let w = 5.0 + 11.0 + 4.0 + 12.0 + 3.0 + dw + 5.0;
    let h = 18.0;
    let nudge = ((tick as f32) * 0.35).sin().abs() * 2.0;
    let x = if to_right {
        let right_edge = if right_full_height { sw - right_blocked_w - 4.0 } else { sw };
        (right_edge - w - 4.0 + nudge).max(4.0)
    } else {
        4.0 - nudge
    };
    let mut y = (sh * 0.5 - h - 14.0).round();
    if to_right && !right_full_height && y < cards_bottom + 4.0 {
        y = cards_bottom + 4.0;
    }
    let accent = era_monitor_accent(hud.core_tier);
    draw.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], accent);
    draw.fill([x, y, w, h], HUD_MON_BG);
    let (chev_x, icon_x, text_x) = if to_right {
        (x + w - 5.0 - 10.0, x + 5.0, x + 5.0 + 12.0 + 3.0)
    } else {
        (x + 5.0, x + 5.0 + 11.0 + 4.0, x + 5.0 + 11.0 + 4.0 + 12.0 + 3.0)
    };
    draw_chevrons(draw, chev_x, y + 4.0, to_right, accent);
    draw_item_id(host, draw, &words.icon, [icon_x, y + 3.0], 12.0);
    draw.text(&dist_txt, [text_x, y + 5.0], accent, true);
}

/// Marks the hotbar slot that holds what the step needs in hand: an amber frame round the slot
/// and a pointer above the hearts, clear of the experience bar.
pub fn render_hotbar_marker(draw: &mut dyn DrawContext, slot: u8, tick: u32) {
    let Some(origin) = draw.hotbar_origin() else {
        return;
    };
    if slot > 8 {
        return;
    }
    let sx = origin[0] + 20.0 * f32::from(slot);
    let pulse = 0.55 + 0.45 * ((tick as f32) * 0.25).sin().abs();
    frame(draw, [sx, origin[1], 22.0, 22.0], fade(BX_AMBER, pulse));
    frame(draw, [sx + 1.0, origin[1] + 1.0, 20.0, 20.0], fade(BX_AMBER, pulse * 0.6));
    let cx = sx + 11.0;
    let bob = (((tick as f32) * 0.3).sin() * 1.5).round();
    let ty = origin[1] - 27.0 + bob;
    // A dark rim, then the amber point.
    draw.quad([[cx - 7.0, ty - 1.0], [cx, ty + 9.0], [cx, ty + 9.0], [cx + 7.0, ty - 1.0]], INK);
    draw.quad([[cx - 5.0, ty], [cx, ty + 7.0], [cx, ty + 7.0], [cx + 5.0, ty]], BX_AMBER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_baf2_proto::{MAIN_QUESTS, SIDE_QUESTS};

    fn card(quest_id: &str, step: QuestStep, have: u32) -> ActiveQuestCard {
        ActiveQuestCard {
            quest_id: quest_id.into(),
            step,
            have,
            need: 2,
            ..ActiveQuestCard::default()
        }
    }

    fn hud(main: Option<ActiveQuestCard>) -> HudSync {
        HudSync {
            active_main_card: main,
            ..HudSync::default()
        }
    }

    #[test]
    fn target_marker_clears_3d_pointer_and_foreground_core() {
        let close = target_marker_y_offset(3.0);
        let starter = target_marker_y_offset(9.8);
        let far = target_marker_y_offset(30.0);
        assert!((0.90..=1.0).contains(&close));
        // At ~10m, the 3D pyramid cap reaches `block_top + 0.75` (`target[1] + 1.25`).
        assert!(starter >= 1.38, "starter offset {starter} must clear 3D pointer pyramid");
        assert!(far > starter, "far offset {far} must scale smoothly with pointer size");
    }

    #[test]
    fn a_step_wraps_at_spaces_and_ends_with_an_ellipsis_when_cut() {
        // One unit of width a character: lines of at most 12 characters.
        let width = |s: &str| s.chars().count() as f32;
        assert_eq!(
            wrap_by("Next: Place the Tree Cutter", 12.0, 3, width),
            vec!["Next: Place", "the Tree", "Cutter"]
        );
        assert_eq!(
            wrap_by("Next: Place the Tree Cutter with its back to a tree", 12.0, 2, width),
            vec!["Next: Place", "the Tree…"]
        );
        assert_eq!(wrap_by("Short", 12.0, 3, width), vec!["Short"]);
        assert!(wrap_by("", 12.0, 3, width).is_empty());
        assert!(wrap_by("Anything", 12.0, 0, width).is_empty());
        // A cut line never runs past the width, ellipsis included.
        let cut = wrap_by("abcdefghijk lmnopqrstuv wxyz", 12.0, 1, width);
        assert_eq!(cut, vec!["abcdefghijk…"]);
        assert!(cut.iter().all(|l| width(l) <= 12.0));
    }

    #[test]
    fn joining_opens_the_card_without_calling_the_mission_new() {
        let mut anim = QuestHudAnim::default();
        anim.observe(&hud(Some(card("t1_drills", QuestStep::new(StepVerb::Craft, "baf2:burner_drill"), 0))));
        assert!(anim.full_ticks > 0);
        assert_eq!(anim.new_ticks, 0);
    }

    #[test]
    fn a_new_mission_a_new_step_and_a_gain_each_show() {
        let mut anim = QuestHudAnim::default();
        let craft = QuestStep::new(StepVerb::Craft, "baf2:burner_drill");
        anim.observe(&hud(Some(card("t1_drills", craft.clone(), 0))));
        for _ in 0..400 {
            anim.tick();
        }
        assert_eq!(anim.full_ticks, 0, "the card folds once read");

        // The count of a step moves while it is done: that is not a new instruction.
        anim.observe(&hud(Some(card("t1_drills", craft.clone().times(2), 0))));
        assert_eq!(anim.step_flash, 0);

        let place = QuestStep::new(StepVerb::Place, "baf2:burner_drill").at("baf2:iron_deposit");
        anim.observe(&hud(Some(card("t1_drills", place.clone(), 0))));
        assert!(anim.step_flash > 0, "a new instruction flashes");
        assert_eq!(anim.gain_flash, 0);

        anim.observe(&hud(Some(card("t1_drills", place.clone(), 1))));
        assert!(anim.gain_flash > 0, "a gain flashes");
        assert_eq!(anim.new_ticks, 0);

        anim.observe(&hud(Some(card("t1_first_line", place, 0))));
        assert!(anim.new_ticks > 0 && anim.full_ticks > 0, "the next mission opens as new");
    }

    #[test]
    fn a_banner_shows_once_per_number() {
        let mut anim = QuestHudAnim::default();
        let mut sync = hud(None);
        sync.quest_banner = Some(QuestBanner {
            seq: 7,
            quest_id: "t1_drills".into(),
            ..QuestBanner::default()
        });
        anim.observe(&sync);
        assert!(anim.banner_showing());
        for _ in 0..BANNER_TICKS {
            anim.tick();
        }
        assert!(!anim.banner_showing());
        // The server keeps sending it a little longer: it must not come back.
        anim.observe(&sync);
        assert!(!anim.banner_showing());
    }

    #[test]
    fn the_turn_angle_follows_the_game_s_yaw() {
        // Yaw 0 looks south (+Z): a target to the west (-X) is on the right.
        assert!(turn_angle(0.0, 0.0, 5.0).abs() < 1e-6);
        assert!(turn_angle(0.0, -5.0, 0.0) > 1.5);
        assert!(turn_angle(0.0, 5.0, 0.0) < -1.5);
        // Yaw 90 looks west: the same western target is straight ahead.
        assert!(turn_angle(90.0, -5.0, 0.0).abs() < 1e-6);
        // Behind is half a turn away.
        assert!(turn_angle(0.0, 0.0, -5.0).abs() > 3.1);
    }

    #[test]
    fn a_title_follows_the_games_language_and_every_verb_has_a_word() {
        for quest in MAIN_QUESTS.iter().chain(SIDE_QUESTS.iter()) {
            // French when the server sent it and the game is in French, the quest's own otherwise.
            assert_eq!(quest_title(quest.id, "", "Titre", true), "Titre");
            assert_eq!(quest_title(quest.id, "", "Titre", false), quest.title);
            assert_eq!(quest_title(quest.id, "", "", true), quest.title);
        }
        assert_eq!(quest_title("forge_order", "Forge Order", "", true), "Forge Order");
        for verb in [
            StepVerb::Objective,
            StepVerb::Place,
            StepVerb::Open,
            StepVerb::UseOn,
            StepVerb::Take,
            StepVerb::Craft,
            StepVerb::Load,
            StepVerb::Collect,
            StepVerb::Mine,
            StepVerb::Chop,
            StepVerb::Harvest,
            StepVerb::Deliver,
            StepVerb::Deploy,
            StepVerb::Power,
            StepVerb::Charge,
        ] {
            assert!(!verb_word(verb, true).is_empty() && !verb_word(verb, false).is_empty());
            assert_eq!(verb_title(verb, true).chars().count(), verb_word(verb, true).chars().count());
        }
        assert_eq!(verb_title(StepVerb::Place, true), "Poser");
        assert_eq!(verb_title(StepVerb::Collect, true), "Récupérer");
        // The server's word for "no place matters": the card must say so, nothing marks the world.
        assert!(!QuestStep::hint_en("anywhere").is_empty());
        for key in [
            "anywhere", "apart", "coal_to_drill", "pick_product", "pick_plant", "take_something", "field_behind",
            "output_port", "in_the_wilds", "on_a_creature", "keep_flying", "old_works", "cool_reactor", "overdrive",
        ] {
            assert!(!QuestStep::hint_en(key).is_empty(), "{key}");
            assert!(!hint_word(key, true).is_empty() && !hint_word(key, false).is_empty(), "{key}");
        }
    }

    #[test]
    fn fluid_ribbon_easing_and_sentence_case_behave_smoothly() {
        let mut anim = QuestHudAnim {
            slide_in: 0.0,
            shimmer_phase: 0.0,
            ..Default::default()
        };
        anim.advance_dt(0.05, 0.5, Some(3.0));
        assert!(anim.progress_display > 0.0 && anim.progress_display < 0.5);
        assert!(anim.slide_in > 0.0 && anim.slide_in < 1.0);
        assert!(anim.shimmer_phase > 0.0 && anim.shimmer_phase < 1.0);
        assert_eq!(anim.angle_display, Some(3.0));

        // Shortest-arc wrap across +PI -> -PI should move positively past PI, not backwards through 0
        anim.advance_dt(0.05, 0.5, Some(-3.0));
        assert!(anim.angle_display.unwrap().abs() > 2.8);

        for _ in 0..40 {
            anim.advance_dt(0.05, 1.0, Some(0.0));
        }
        assert!((anim.progress_display - 1.0).abs() < 1e-3);
        assert_eq!(anim.slide_in, 1.0);
        assert_eq!(anim.shimmer_phase, 1.0);

        let w = StepWords {
            verb: "FABRIQUER ×2".into(),
            ..StepWords::default()
        };
        assert_eq!(verb_sentence_case(&w), "Fabriquer ×2");
    }
}
