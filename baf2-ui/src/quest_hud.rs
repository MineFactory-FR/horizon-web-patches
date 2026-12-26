//! The quest HUD: the mission card, the side quest, the "mission accomplished" banner, the
//! marker over the guide's target and the pointer above the hotbar.
//!
//! Every text is drawn at the font's own size (scale 1): the smaller text the old tracker used
//! was the main reason it read badly. The card says one thing to do, as a verb, an object and a
//! place, in the game's language (French or English).

use crate::{
    BX_AMBER, BX_CYAN, BX_GOLD, BX_LIME, BX_TEXT_WHITE, draw_item_id, draw_scaled_text,
    scaled_text_width,
};
use horizon_baf2_proto::{
    ActiveQuestCard, HudSync, QUEST_CARD_FORGE, QUEST_CARD_SIDE, QuestBanner, QuestStep,
    StepVerb, find_quest, pretty_item_name,
};
use mod_api::{ClientHost, DrawContext};

/// Width of the quest cards, in GUI pixels.
pub const CARD_W: f32 = 158.0;
/// How long the "mission accomplished" banner stays, in ticks.
pub const BANNER_TICKS: u16 = 96;
/// The mission card is shown in full this long when the player joins...
const FULL_TICKS_FIRST: u16 = 160;
/// ...and this long when a new mission starts, the first part under a "new mission" header.
const FULL_TICKS_NEW: u16 = 240;
const NEW_TICKS: u16 = 120;
/// How long the side quest opens when it changes or moves forward.
const SIDE_OPEN_TICKS: u16 = 140;
const STEP_FLASH_TICKS: u8 = 24;
const GAIN_FLASH_TICKS: u8 = 30;

const INK: u32 = 0xFF1A_1300;
const PANEL: u32 = 0xF014_1A2E;
const PANEL_EDGE: u32 = 0xFF0A_0D17;
const BOX: u32 = 0xFF22_2B45;
const BOX_EDGE: u32 = 0xFF3B_4769;
const SLOT_BG: u32 = 0xFF10_141F;
const TRACK: u32 = 0xFF0B_0F1B;
const TRACK_EDGE: u32 = 0xFF2A_3350;
const MUTED: u32 = 0xFF9A_A6C0;
const LINE_H: f32 = 9.0;

/// What changed on the quest HUD lately, so the card can show it: kept between syncs.
#[derive(Clone, Debug, Default)]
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
    /// The header reads "new mission" while this runs.
    pub new_ticks: u16,
    /// The step just changed.
    pub step_flash: u8,
    /// The count just went up.
    pub gain_flash: u8,
    pub side_open_ticks: u16,
    pub banner: Option<QuestBanner>,
    pub banner_ticks: u16,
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
        } else if key != self.main_key {
            if !key.is_empty() {
                self.full_ticks = FULL_TICKS_NEW;
                self.new_ticks = NEW_TICKS;
            }
        } else {
            if step != self.main_step {
                self.step_flash = STEP_FLASH_TICKS;
            }
            if have > self.main_have {
                self.gain_flash = GAIN_FLASH_TICKS;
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
        ("copper_wilds", _) => "Mer de Sel",
        ("gold_wilds", _) => "Terres Ocres",
        ("deep_wilds", _) => "Monts Fendus",
        ("isotope_comet", _) => "Champ d'Impact",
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
fn card_objective(card: &ActiveQuestCard, fr: bool) -> String {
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

/// A rectangle with its four corner pixels cut, the cards' outline.
fn notched(draw: &mut dyn DrawContext, r: [f32; 4], argb: u32) {
    draw.fill([r[0] + 1.0, r[1], r[2] - 2.0, r[3]], argb);
    draw.fill([r[0], r[1] + 1.0, 1.0, r[3] - 2.0], argb);
    draw.fill([r[0] + r[2] - 1.0, r[1] + 1.0, 1.0, r[3] - 2.0], argb);
}

/// A card's body: a dark edge and the panel inside.
fn panel(draw: &mut dyn DrawContext, r: [f32; 4], alpha: f32) {
    notched(draw, r, fade(PANEL_EDGE, alpha));
    draw.fill([r[0] + 1.0, r[1] + 1.0, r[2] - 2.0, r[3] - 2.0], fade(PANEL, alpha));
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

/// Breaks `text` at spaces into at most `max_lines` lines no wider than `max_w`; what does not
/// fit ends the last line with an ellipsis.
fn wrap(draw: &dyn DrawContext, text: &str, max_w: f32, max_lines: usize) -> Vec<String> {
    wrap_by(text, max_w, max_lines, |s| draw.text_width(s))
}

/// [`wrap`] over any way to measure a string.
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

/// The lines of a step as the card stacks them, each with its colour.
fn step_lines(draw: &dyn DrawContext, words: &StepWords, max_w: f32, accent: u32) -> Vec<(String, u32, bool)> {
    let mut out: Vec<(String, u32, bool)> = Vec::new();
    out.push((fit(draw, &words.verb, max_w), accent, false));
    // An objective sentence is long: it gets the lines a place and a hint would take.
    let object_lines = if words.place.is_empty() && words.hint.is_empty() { 3 } else { 2 };
    for line in wrap(draw, &words.object, max_w, object_lines) {
        out.push((line, BX_TEXT_WHITE, false));
    }
    if !words.place.is_empty() {
        // The place sits behind a small marker, drawn by the caller: `true` asks for it.
        out.push((fit(draw, &words.place, max_w - 7.0), MUTED, true));
    }
    if !words.hint.is_empty() {
        out.push((fit(draw, &words.hint, max_w), MUTED, false));
    }
    out
}

/// Draws the step: its item in a slot, its lines to the right. Returns the height used.
#[allow(clippy::too_many_arguments)]
fn draw_step(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    words: &StepWords,
    x: f32,
    y: f32,
    w: f32,
    accent: u32,
    flash: f32,
) -> f32 {
    let lines = step_lines(draw, words, w - 25.0, accent);
    let h = (lines.len() as f32 * LINE_H).max(20.0);
    let slot_y = y + ((h - 20.0) * 0.5).floor();
    frame(draw, [x, slot_y, 20.0, 20.0], accent);
    draw.fill([x + 1.0, slot_y + 1.0, 18.0, 18.0], SLOT_BG);
    if flash > 0.0 {
        draw.fill([x + 1.0, slot_y + 1.0, 18.0, 18.0], fade(accent, 0.55 * flash));
    }
    draw_item_id(host, draw, &words.icon, [x + 2.0, slot_y + 2.0], 16.0);
    let tx = x + 25.0;
    let mut ty = y + ((h - lines.len() as f32 * LINE_H) * 0.5).floor() + 1.0;
    for (line, colour, marked) in &lines {
        if *marked {
            // A small diamond: "at this place".
            draw.fill([tx + 1.0, ty + 3.0, 3.0, 1.0], accent);
            draw.fill([tx + 2.0, ty + 2.0, 1.0, 3.0], accent);
            draw.text(line, [tx + 7.0, ty], *colour, true);
        } else {
            draw.text(line, [tx, ty], *colour, true);
        }
        ty += LINE_H;
    }
    h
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

/// Reads the target's place against the camera.
pub fn target_view(host: &dyn ClientHost, target: [f64; 3], size: [f32; 2]) -> Option<TargetView> {
    let cam = host.camera()?;
    let dx = target[0] - cam.position[0];
    let dz = target[2] - cam.position[2];
    let dist = (dx * dx + dz * dz).sqrt();
    let angle = turn_angle(f64::from(cam.yaw), dx, dz);
    let screen = host
        .project([target[0], target[1] + 0.85, target[2]])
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
fn draw_arrow(draw: &mut dyn DrawContext, at: [f32; 2], angle: f32, size: f32, argb: u32) {
    let (sin, cos) = angle.sin_cos();
    let pt = |u: f32, v: f32| [at[0] + (u * cos + v * sin) * size, at[1] + (u * sin - v * cos) * size];
    // Head, then shaft: `v` runs along the arrow, `u` across it.
    draw.quad([pt(0.0, 1.0), pt(-0.9, -0.05), pt(0.0, 0.2), pt(0.9, -0.05)], argb);
    draw.quad([pt(-0.28, 0.2), pt(-0.28, -1.0), pt(0.28, -1.0), pt(0.28, 0.2)], argb);
}

/// The count's bar, its figures and the distance to the target, on one row.
#[allow(clippy::too_many_arguments)]
fn draw_progress(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    w: f32,
    have: u32,
    need: u32,
    view: Option<TargetView>,
    gain: f32,
) {
    let mut right = x + w;
    if let Some(view) = view {
        let txt = format!("{} m", view.dist.round() as u32);
        let tw = draw.text_width(&txt);
        right -= tw;
        draw.text(&txt, [right, y], BX_AMBER, true);
        right -= 7.0;
        draw_arrow(draw, [right + 2.5, y + 4.0], view.angle, 3.4, BX_AMBER);
        right -= 5.0;
    }
    if need <= 1 {
        return;
    }
    let count = format!("{}/{}", have.min(need), need);
    let cw = draw.text_width(&count);
    right -= cw;
    draw.text(&count, [right, y], if gain > 0.0 { BX_TEXT_WHITE } else { BX_LIME }, true);
    let bar_w = right - 4.0 - x;
    if bar_w < 16.0 {
        return;
    }
    let (bx, by, bh) = (x, y + 1.0, 6.0);
    if need <= 10 {
        let gap = 2.0;
        let seg = ((bar_w - gap * (need - 1) as f32) / need as f32).floor().max(2.0);
        for i in 0..need {
            let sx = bx + i as f32 * (seg + gap);
            draw.fill([sx, by, seg, bh], TRACK_EDGE);
            let done = i < have;
            draw.fill([sx + 1.0, by + 1.0, seg - 2.0, bh - 2.0], if done { BX_LIME } else { TRACK });
            // The segment just won lights up white, then settles.
            if done && i + 1 == have && gain > 0.0 {
                draw.fill([sx + 1.0, by + 1.0, seg - 2.0, bh - 2.0], fade(0xFFFF_FFFF, gain));
            }
        }
    } else {
        let ratio = (have as f32 / need as f32).clamp(0.0, 1.0);
        draw.fill([bx, by, bar_w, bh], TRACK_EDGE);
        draw.fill([bx + 1.0, by + 1.0, bar_w - 2.0, bh - 2.0], TRACK);
        let fill_w = ((bar_w - 2.0) * ratio).round();
        if fill_w > 0.0 {
            draw.fill([bx + 1.0, by + 1.0, fill_w, bh - 2.0], BX_LIME);
            if gain > 0.0 {
                draw.fill([bx + 1.0, by + 1.0, fill_w, bh - 2.0], fade(0xFFFF_FFFF, gain * 0.8));
            }
        }
    }
}

/// The reward row: its label on the left, the item and its count on the right.
fn draw_reward(host: &dyn ClientHost, draw: &mut dyn DrawContext, fr: bool, card: &ActiveQuestCard, x: f32, y: f32, w: f32) {
    let name = thing_name(host, fr, &card.reward_item);
    let full = format!("{} × {}", card.reward_count, name);
    let head = word("reward", fr);
    // The reward's whole name matters more than the word "Reward": the word goes first.
    if draw.text_width(head) + 8.0 + 12.0 + draw.text_width(&full) <= w {
        draw.text(head, [x, y], MUTED, true);
    }
    let label = fit(draw, &full, w - 12.0);
    let lw = draw.text_width(&label);
    draw.text(&label, [x + w - lw, y], BX_GOLD, true);
    draw_item_id(host, draw, &card.reward_item, [x + w - lw - 11.0, y - 1.0], 10.0);
}

/// Item chips of an Endless Forge order: each item and how many are in the bag.
fn draw_chips(host: &dyn ClientHost, draw: &mut dyn DrawContext, card: &ActiveQuestCard, x: f32, y: f32, w: f32) {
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

/// The mission card in full: header, title, step, progress and reward. Returns its height.
#[allow(clippy::too_many_arguments)]
fn draw_main_full(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    fr: bool,
    card: &ActiveQuestCard,
    anim: &QuestHudAnim,
    view: Option<TargetView>,
    x: f32,
    y: f32,
    tick: u32,
) -> f32 {
    let w = CARD_W;
    let words = step_words(host, fr, &card.step, &card_objective(card, fr));
    let lines = step_lines(draw, &words, w - 14.0 - 25.0, BX_AMBER);
    let step_h = (lines.len() as f32 * LINE_H).max(20.0);
    let forge = card.kind == QUEST_CARD_FORGE;
    let box_h = step_h + 6.0;
    let new = anim.new_ticks > 0;
    let (header, title) = card_head(card, fr, new);
    let title_lines = wrap(draw, &title, w - 10.0, 2);
    let title_h = title_lines.len().max(1) as f32 * LINE_H;
    let h = 17.0 + title_h + box_h + 4.0 + 10.0 + if forge { 16.0 } else { 14.0 } + 3.0;
    if new {
        // A breathing halo while the mission is new.
        let pulse = 0.45 + 0.45 * ((tick as f32) * 0.22).sin().abs();
        frame(draw, [x - 2.0, y - 2.0, w + 4.0, h + 4.0], fade(BX_AMBER, pulse * 0.55));
        frame(draw, [x - 1.0, y - 1.0, w + 2.0, h + 2.0], fade(BX_AMBER, pulse));
    }
    panel(draw, [x, y, w, h], 1.0);
    draw.fill([x + 1.0, y + 1.0, w - 2.0, 11.0], BX_AMBER);
    draw.text(&header, [x + 5.0, y + 3.0], INK, false);
    // One pip per mission of the tier: done, the current one, to come.
    if !forge && card.total > 0 && card.total <= 14 {
        let mut px = x + w - 5.0 - card.total as f32 * 4.0 + 1.0;
        for i in 1..=card.total {
            let colour = if i < card.index {
                INK
            } else if i == card.index {
                0xFFFF_FFFF
            } else {
                0x5C1A_1300
            };
            draw.fill([px, y + 5.0, 3.0, 3.0], colour);
            px += 4.0;
        }
    }
    for (i, line) in title_lines.iter().enumerate() {
        draw.text(line, [x + 5.0, y + 15.0 + i as f32 * LINE_H], BX_TEXT_WHITE, true);
    }

    let (bx, by) = (x + 4.0, y + 17.0 + title_h);
    draw.fill([bx, by, w - 8.0, box_h], BOX_EDGE);
    draw.fill([bx + 1.0, by + 1.0, w - 10.0, box_h - 2.0], BOX);
    let flash = f32::from(anim.step_flash) / f32::from(STEP_FLASH_TICKS);
    if flash > 0.0 {
        frame(draw, [bx, by, w - 8.0, box_h], fade(BX_AMBER, flash));
    }
    draw_step(host, draw, &words, bx + 3.0, by + 3.0, w - 14.0, BX_AMBER, flash);

    let py = by + box_h + 4.0;
    let gain = f32::from(anim.gain_flash) / f32::from(GAIN_FLASH_TICKS);
    draw_progress(draw, x + 5.0, py, w - 10.0, card.have, card.need, view, gain);
    draw.fill([x + 4.0, py + 11.0, w - 8.0, 1.0], 0x30FF_FFFF);
    if forge {
        draw_chips(host, draw, card, x + 5.0, py + 14.0, w - 10.0);
    } else {
        draw_reward(host, draw, fr, card, x + 5.0, py + 15.0, w - 10.0);
    }
    h
}

/// The mission card folded to what to do now. Returns its height.
#[allow(clippy::too_many_arguments)]
fn draw_main_compact(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    fr: bool,
    card: &ActiveQuestCard,
    anim: &QuestHudAnim,
    view: Option<TargetView>,
    x: f32,
    y: f32,
) -> f32 {
    let w = CARD_W;
    let words = step_words(host, fr, &card.step, &card_objective(card, fr));
    let lines = step_lines(draw, &words, w - 10.0 - 25.0, BX_AMBER);
    let step_h = (lines.len() as f32 * LINE_H).max(20.0);
    let (_, title) = card_head(card, fr, false);
    let title_lines = wrap(draw, &title, w - 10.0, 2);
    let title_h = title_lines.len().max(1) as f32 * LINE_H;
    let h = 6.0 + step_h + 5.0 + title_h + 1.0 + 10.0 + 3.0;
    panel(draw, [x, y, w, h], 1.0);
    draw.fill([x + 1.0, y + 1.0, w - 2.0, 2.0], BX_AMBER);
    let flash = f32::from(anim.step_flash) / f32::from(STEP_FLASH_TICKS);
    if flash > 0.0 {
        frame(draw, [x, y, w, h], fade(BX_AMBER, flash));
    }
    draw_step(host, draw, &words, x + 5.0, y + 6.0, w - 10.0, BX_AMBER, flash);
    // The mission the step serves, over its own count: the count is the mission's, not the
    // step's ("craft 2 planks" under a mission at 0/2 drills).
    let ty = y + 6.0 + step_h + 3.0;
    draw.fill([x + 4.0, ty, w - 8.0, 1.0], 0x30FF_FFFF);
    for (i, line) in title_lines.iter().enumerate() {
        draw.text(line, [x + 5.0, ty + 3.0 + i as f32 * LINE_H], MUTED, true);
    }
    let gain = f32::from(anim.gain_flash) / f32::from(GAIN_FLASH_TICKS);
    draw_progress(draw, x + 5.0, ty + 4.0 + title_h, w - 10.0, card.have, card.need, view, gain);
    h
}

/// The side quest as one line: its title and its count. Returns its height.
fn draw_side_pill(draw: &mut dyn DrawContext, fr: bool, card: &ActiveQuestCard, x: f32, y: f32) -> f32 {
    let (w, h) = (CARD_W, 14.0);
    panel(draw, [x, y, w, h], 0.92);
    draw.fill([x + 5.0, y + 5.0, 4.0, 4.0], BX_CYAN);
    let count = format!("{}/{}", card.have.min(card.need), card.need.max(1));
    let cw = draw.text_width(&count);
    draw.text(&count, [x + w - 5.0 - cw, y + 3.0], BX_CYAN, true);
    let title = quest_title(&card.quest_id, &card.title, &card.title_fr, fr);
    draw.text(&fit(draw, &title, w - 24.0 - cw), [x + 13.0, y + 3.0], BX_TEXT_WHITE, true);
    h
}

/// The side quest opened: header, title, step and reward. Returns its height.
fn draw_side_open(host: &dyn ClientHost, draw: &mut dyn DrawContext, fr: bool, card: &ActiveQuestCard, x: f32, y: f32) -> f32 {
    let w = CARD_W;
    let words = step_words(host, fr, &card.step, &card_objective(card, fr));
    let lines = step_lines(draw, &words, w - 10.0 - 25.0, BX_CYAN);
    let step_h = (lines.len() as f32 * LINE_H).max(20.0);
    let h = 26.0 + step_h + 4.0 + 12.0 + 2.0;
    panel(draw, [x, y, w, h], 1.0);
    draw.fill([x + 1.0, y + 1.0, w - 2.0, 11.0], BX_CYAN);
    draw.text(word("side", fr), [x + 5.0, y + 3.0], 0xFF06_1E26, false);
    let count = format!("{}/{}", card.have.min(card.need), card.need.max(1));
    let cw = draw.text_width(&count);
    draw.text(&count, [x + w - 5.0 - cw, y + 3.0], 0xFF06_1E26, false);
    let title = quest_title(&card.quest_id, &card.title, &card.title_fr, fr);
    draw.text(&fit(draw, &title, w - 10.0), [x + 5.0, y + 15.0], BX_TEXT_WHITE, true);
    draw_step(host, draw, &words, x + 5.0, y + 26.0, w - 10.0, BX_CYAN, 0.0);
    let ry = y + 26.0 + step_h + 4.0;
    draw.fill([x + 4.0, ry - 2.0, w - 8.0, 1.0], 0x30FF_FFFF);
    draw_reward(host, draw, fr, card, x + 5.0, ry + 2.0, w - 10.0);
    h
}

/// The quest cards, stacked from `y` at the screen's right edge. Returns the stack's bottom.
#[allow(clippy::too_many_arguments)]
pub fn render_cards(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    hud: &HudSync,
    anim: &QuestHudAnim,
    view: Option<TargetView>,
    tick: u32,
    y: f32,
) -> f32 {
    let [sw, _] = draw.size();
    let fr = is_french(host);
    let x = (sw - CARD_W - 4.0).floor();
    let mut cy = y;
    if let Some(card) = hud.active_main_card.as_ref() {
        let h = if anim.full_ticks > 0 {
            draw_main_full(host, draw, fr, card, anim, view, x, cy, tick)
        } else {
            draw_main_compact(host, draw, fr, card, anim, view, x, cy)
        };
        cy += h + 3.0;
    }
    if let Some(card) = hud.active_side_card.as_ref().filter(|c| c.kind == QUEST_CARD_SIDE) {
        let h = if anim.side_open_ticks > 0 {
            draw_side_open(host, draw, fr, card, x, cy)
        } else {
            draw_side_pill(draw, fr, card, x, cy)
        };
        cy += h + 3.0;
    }
    if hud.active_main_card.is_some() || hud.active_side_card.is_some() {
        // The key that opens the quest journal (dynamically read from player's keybind!).
        let label = "Journal";
        let key = crate::keybinds::key_badge(crate::keybinds::KEY_QUESTS);
        let lw = draw.text_width(label);
        let kw = (draw.text_width(&key) + 6.0).max(11.0);
        let kx = sw - 4.0 - lw - 4.0 - kw;
        draw.fill([kx, cy, kw, 11.0], 0xFF8A_93A8);
        draw.fill([kx + 1.0, cy + 1.0, kw - 2.0, 9.0], 0xFF14_1824);
        let tx = kx + ((kw - draw.text_width(&key)) * 0.5).floor();
        draw.text(&key, [tx, cy + 2.0], BX_TEXT_WHITE, false);
        draw.text(label, [sw - 4.0 - lw, cy + 2.0], BX_TEXT_WHITE, true);
        cy += 14.0;
    }
    cy
}

/// The "mission accomplished" banner, top centre, while `anim.banner_ticks` runs.
pub fn render_banner(host: &dyn ClientHost, draw: &mut dyn DrawContext, anim: &QuestHudAnim) {
    let Some(banner) = anim.banner.as_ref().filter(|_| anim.banner_ticks > 0) else {
        return;
    };
    let fr = is_french(host);
    let [sw, _] = draw.size();
    let age = f32::from(BANNER_TICKS - anim.banner_ticks);
    let left = f32::from(anim.banner_ticks);
    // In over 6 ticks, out over 12.
    let alpha = (age / 6.0).min(1.0).min(left / 12.0);
    let slide = (1.0 - (age / 7.0).min(1.0)).powi(2) * -10.0;
    let accent = if banner.is_side { BX_CYAN } else { BX_AMBER };
    let ink = if banner.is_side { 0xFF06_1E26 } else { INK };
    let has_next = !banner.is_side && !banner.next_id.is_empty();
    let has_more = banner.more > 0;
    let w = 204.0_f32.min(sw - 16.0);
    let next_label = word("next", fr);
    let next_title = if has_next { quest_title(&banner.next_id, "", &banner.next_title_fr, fr) } else { String::new() };
    let next_inline = draw.text_width(next_label) + 5.0 + draw.text_width(&next_title) <= w - 12.0;
    let next_h = match (has_next, next_inline) {
        (false, _) => 0.0,
        (true, true) => 12.0,
        (true, false) => 22.0,
    };
    let h = 59.0 + next_h + if has_more { 10.0 } else { 0.0 };
    let x = ((sw - w) * 0.5).floor();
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
        let mut x = (at[0] - w * 0.5).round().clamp(4.0, sw - w - 4.0);
        let y = (at[1] - 15.0).round().clamp(16.0, sh - 60.0);
        // Never over the quest cards.
        if y < cards_bottom && x + w > sw - CARD_W - 8.0 {
            x = sw - CARD_W - 8.0 - w;
        }
        draw.fill([x - 1.0, y - 1.0, w + 2.0, 15.0], BX_AMBER);
        draw.fill([x, y, w, 13.0], 0xF00E_1220);
        let mut tx = x + 5.0;
        if near {
            let left_button = matches!(wp.step.verb, StepVerb::Mine | StepVerb::Chop | StepVerb::Harvest);
            draw_mouse(draw, tx, y + 1.5, left_button);
            tx += pad;
        }
        draw.text(&lead, [tx, y + 3.0], BX_AMBER, true);
        draw.text(&rest, [tx + lead_w + 6.0, y + 3.0], BX_TEXT_WHITE, true);
        return;
    }
    // Out of view: a tab on the side to turn to, with what is there and how far.
    let to_right = view.angle >= 0.0;
    let dw = draw.text_width(&dist_txt);
    let w = 5.0 + 11.0 + 4.0 + 12.0 + 3.0 + dw + 5.0;
    let h = 18.0;
    let nudge = ((tick as f32) * 0.35).sin().abs() * 2.0;
    let x = if to_right { sw - w - 4.0 + nudge } else { 4.0 - nudge };
    let mut y = (sh * 0.5 - h - 14.0).round();
    if to_right && y < cards_bottom + 4.0 {
        y = cards_bottom + 4.0;
    }
    draw.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], BX_AMBER);
    draw.fill([x, y, w, h], 0xF00E_1220);
    let (chev_x, icon_x, text_x) = if to_right {
        (x + w - 5.0 - 10.0, x + 5.0, x + 5.0 + 12.0 + 3.0)
    } else {
        (x + 5.0, x + 5.0 + 11.0 + 4.0, x + 5.0 + 11.0 + 4.0 + 12.0 + 3.0)
    };
    draw_chevrons(draw, chev_x, y + 4.0, to_right, BX_AMBER);
    draw_item_id(host, draw, &words.icon, [icon_x, y + 3.0], 12.0);
    draw.text(&dist_txt, [text_x, y + 5.0], BX_AMBER, true);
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
}
