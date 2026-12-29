//! What the chat looks like (`docs/CHAT.md`): colour codes players type, the colours they pick for
//! their name and their messages, and the cards for achievements, restarts and updates.
//!
//! Everything here builds `Text`; who may write is `chat_mod`'s job, and it reads the message with
//! its codes taken out ([`strip_codes`]), so a colour never hides a word or a link from it.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, RwLock};

use horizon_baf2_proto::chat::{
    CHAT_ACTION, CHAT_TEXT, CHAT_TEXT_DIM, CHAT_TEXT_SOFT, ChatCardKind, chat_hex, chat_mix, chat_readable,
};
use horizon_baf2_proto::{AchievementFrame, PatchNote};
use mod_api::text::{Text, TextClick, TextHover, TextStyle};

// ---------------------------------------------------------------------------------------------
// Colour codes in a message
// ---------------------------------------------------------------------------------------------

/// The game's sixteen colours, by their code (`&0` to `&f`).
const CODE_COLORS: [u32; 16] = [
    0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55,
    0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Code {
    Color(u32),
    Bold,
    Italic,
    Underlined,
    Strikethrough,
    Obfuscated,
    Reset,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Look {
    color: Option<u32>,
    bold: bool,
    italic: bool,
    underlined: bool,
    strikethrough: bool,
    obfuscated: bool,
}

impl Look {
    /// As in the game, a colour also ends the bold, italic… before it.
    fn with(self, code: Code, base: Self) -> Self {
        match code {
            Code::Color(rgb) => Self { color: Some(rgb), ..Self::default() },
            Code::Bold => Self { bold: true, ..self },
            Code::Italic => Self { italic: true, ..self },
            Code::Underlined => Self { underlined: true, ..self },
            Code::Strikethrough => Self { strikethrough: true, ..self },
            Code::Obfuscated => Self { obfuscated: true, ..self },
            Code::Reset => base,
        }
    }

    fn style(self) -> TextStyle {
        let on = |flag: bool| flag.then_some(true);
        let mut style = TextStyle::default();
        style.color = self.color.map(chat_hex);
        style.bold = on(self.bold);
        style.italic = on(self.italic);
        style.underlined = on(self.underlined);
        style.strikethrough = on(self.strikethrough);
        style.obfuscated = on(self.obfuscated);
        style
    }
}

fn parse_hex6(digits: &str) -> Option<u32> {
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
}

/// The code at the start of `rest` (which begins with `&`) and its length in bytes. Letters count in
/// lower case only, so "R&D" stays as it is written.
fn code_at(rest: &str) -> Option<(Code, usize)> {
    let after = rest.strip_prefix('&')?;
    if let Some(hex) = after.strip_prefix('#') {
        return parse_hex6(hex.get(..6)?).map(|rgb| (Code::Color(chat_readable(rgb)), 8));
    }
    let code = match after.chars().next()? {
        c @ ('0'..='9' | 'a'..='f') => Code::Color(chat_readable(CODE_COLORS[c.to_digit(16)? as usize])),
        'l' => Code::Bold,
        'o' => Code::Italic,
        'n' => Code::Underlined,
        'm' => Code::Strikethrough,
        'k' => Code::Obfuscated,
        'r' => Code::Reset,
        _ => return None,
    };
    Some((code, 2))
}

/// The message as pieces of one look each. `&&` is a plain `&`; a code stuck to the end of a word
/// ("rock&roll") counts only once the message has used a code.
fn parse_codes(raw: &str, base: Look) -> (Vec<(Look, String)>, bool) {
    let mut pieces: Vec<(Look, String)> = Vec::new();
    let mut look = base;
    let mut coded = false;
    let mut last = None;
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c == '&' {
            let in_word = !coded && last.is_some_and(char::is_alphanumeric);
            if !in_word && let Some((code, len)) = code_at(rest) {
                look = look.with(code, base);
                coded = true;
                rest = &rest[len..];
                continue;
            }
            if rest.starts_with("&&") {
                rest = &rest[1..];
            }
        }
        match pieces.last_mut() {
            Some((same, text)) if *same == look => text.push(c),
            _ => pieces.push((look, c.to_string())),
        }
        last = Some(c);
        rest = &rest[c.len_utf8()..];
    }
    (pieces, coded)
}

/// The message without its colour codes: what moderation reads and the reports keep.
pub fn strip_codes(raw: &str) -> String {
    parse_codes(raw, Look::default()).0.into_iter().map(|(_, text)| text).collect()
}

/// A player's message in the colours it asks for, starting from their own text colour. `None` when
/// there is nothing to colour. Only the staff may use `&k`: scrambled letters hide what is said.
pub fn player_text(raw: &str, color: Option<u32>, may_scramble: bool) -> Option<Text> {
    let base = Look { color, ..Look::default() };
    let (pieces, coded) = parse_codes(raw, base);
    if color.is_none() && !coded && !raw.contains("&&") {
        return None;
    }
    Some(pieces.into_iter().fold(Text::literal(""), |out, (mut look, text)| {
        look.obfuscated &= may_scramble;
        out.append(Text::literal(text).with_style(look.style()))
    }))
}

// ---------------------------------------------------------------------------------------------
// The colours a player picks
// ---------------------------------------------------------------------------------------------

/// The colours `/couleur` names: key typed in the command, label shown, colour.
pub const COLORS: &[(&str, &str, u32)] = &[
    ("rouge", "Rouge", 0xFF5C5C),
    ("orange", "Orange", 0xFF9A3D),
    ("or", "Or", 0xFFC83D),
    ("jaune", "Jaune", 0xFFF15C),
    ("citron", "Citron", 0xB6F23D),
    ("vert", "Vert", 0x5FE36A),
    ("turquoise", "Turquoise", 0x3FE0C0),
    ("cyan", "Cyan", 0x55DFFF),
    ("bleu", "Bleu", 0x5C9DFF),
    ("violet", "Violet", 0xB07BFF),
    ("rose", "Rose", 0xFF8AD1),
    ("gris", "Gris", 0xA9B2C0),
    ("blanc", "Blanc", 0xFFFFFF),
];

/// The gradients a name can wear: key, label, colours from the first letter to the last.
pub const GRADIENTS: &[(&str, &str, &[u32])] = &[
    ("fournaise", "Fournaise", &[0xFFE066, 0xFF8A1F, 0xFF4B3A]),
    ("ocean", "Océan", &[0x7DF0FF, 0x3F9CFF, 0x7A6CFF]),
    ("aurore", "Aurore", &[0x7DFFB2, 0x4FD8E0, 0xB07BFF]),
    ("foret", "Forêt", &[0xD6F26B, 0x5FD46A, 0x2FBF9A]),
    ("bonbon", "Bonbon", &[0xFFC1E6, 0xFF7ABB, 0xC77BFF]),
    ("glace", "Glace", &[0xFFFFFF, 0xA8E4FF, 0x6FB4FF]),
    ("arcenciel", "Arc-en-ciel", &[0xFF5C5C, 0xFFC83D, 0x5FE36A, 0x55DFFF, 0xB07BFF]),
];

/// A colour a player picked, as `player_prefs` keeps it ([`ChatColor::pref`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatColor {
    Solid(u32),
    /// Index in [`GRADIENTS`].
    Gradient(usize),
}

/// Lower case, without accents, spaces or dashes: "Arc-en-ciel" and "arc en ciel" are one name.
fn fold_key(raw: &str) -> String {
    raw.to_lowercase()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '\''))
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

impl ChatColor {
    /// A name of the palette, a gradient, `#RRGGBB`, or a code such as `&c`.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if let Some(rgb) = raw.strip_prefix('#').and_then(parse_hex6) {
            return Some(Self::Solid(chat_readable(rgb)));
        }
        if let Some((Code::Color(rgb), len)) = code_at(raw)
            && len == raw.len()
        {
            return Some(Self::Solid(rgb));
        }
        let key = fold_key(raw);
        if let Some(&(_, _, rgb)) = COLORS.iter().find(|(name, ..)| *name == key) {
            return Some(Self::Solid(rgb));
        }
        GRADIENTS.iter().position(|(name, ..)| *name == key).map(Self::Gradient)
    }

    /// The stored form, which [`ChatColor::parse`] reads back.
    pub fn pref(self) -> String {
        match self {
            Self::Solid(rgb) => chat_hex(rgb),
            Self::Gradient(at) => GRADIENTS[at].0.to_owned(),
        }
    }

    pub fn solid(self) -> Option<u32> {
        match self {
            Self::Solid(rgb) => Some(rgb),
            Self::Gradient(_) => None,
        }
    }

    /// `text` in this colour, inside a component that keeps `style`'s click, hover and the rest.
    fn paint(self, text: &str, mut style: TextStyle) -> Text {
        let stops = match self {
            Self::Solid(rgb) => {
                style.color = Some(chat_hex(rgb));
                return Text::literal(text).with_style(style);
            }
            Self::Gradient(at) => GRADIENTS[at].2,
        };
        let last = text.chars().count().saturating_sub(1).max(1) as f32;
        text.chars()
            .enumerate()
            .fold(Text::literal("").with_style(style), |out, (i, c)| {
                let along = i as f32 / last * (stops.len() - 1) as f32;
                let from = (along as usize).min(stops.len() - 2);
                let rgb = chat_mix(stops[from], stops[from + 1], along - from as f32);
                out.append(colored(c, rgb))
            })
    }
}

/// How a player looks in the chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatLook {
    pub name: Option<ChatColor>,
    pub text: Option<u32>,
}

/// The looks of the players seen since the start, by lower-case name: the engine asks for a name's
/// look with nothing but the name (`player_name_format`).
static LOOKS: LazyLock<RwLock<HashMap<String, ChatLook>>> = LazyLock::new(RwLock::default);

/// Sets how `name` looks from now on.
pub fn set_look(name: &str, look: ChatLook) {
    if let Ok(mut looks) = LOOKS.write() {
        if look == ChatLook::default() {
            looks.remove(&name.to_lowercase());
        } else {
            looks.insert(name.to_lowercase(), look);
        }
    }
}

pub fn look_of(name: &str) -> ChatLook {
    LOOKS
        .read()
        .ok()
        .and_then(|looks| looks.get(&name.to_lowercase()).copied())
        .unwrap_or_default()
}

/// `name` as the chat shows it, white when its player picked nothing.
pub fn name_text(name: &str) -> Text {
    look_of(name)
        .name
        .unwrap_or(ChatColor::Solid(0xFFFFFF))
        .paint(name, TextStyle::default())
}

/// First hex color of `name`'s custom chat color (if any), for native modals like Player Profile.
pub fn name_color_hex(name: &str) -> Option<String> {
    match look_of(name).name? {
        ChatColor::Solid(rgb) => Some(chat_hex(rgb)),
        ChatColor::Gradient(at) => GRADIENTS.get(at).and_then(|g| g.2.first().copied()).map(chat_hex),
    }
}

/// Clickable player name that opens the native Horizon Player Profile modal on click
/// (`/profile <name>`) and inserts `@<name> ` on Shift+Click.
pub fn clickable_player_name(name: &str) -> Text {
    let mut style = TextStyle::default();
    style.click = Some(TextClick::RunCommand(format!("/profile {name}")));
    style.insertion = Some(format!("@{name} "));
    style.hover = Some(TextHover::Text(Box::new(colored(
        format!("Cliquer : profil & actions de {name} · Shift+clic : @{name}"),
        CHAT_TEXT_SOFT,
    ))));
    look_of(name)
        .name
        .unwrap_or(ChatColor::Solid(0xFFFFFF))
        .paint(name, style)
}

/// Upgrades a bare player display name's click/hover/insertion so clicking any player name in chat
/// opens the native Horizon Player Profile modal (`/profile <username>`) and Shift+Click inserts
/// `@<username> `. Leaves custom prefixed names untouched.
pub fn apply_player_profile_click(username: &str, display: &mut Text) {
    if display.plain() == username && !username.is_empty() {
        display.style.click = Some(TextClick::RunCommand(format!("/profile {username}")));
        display.style.insertion = Some(format!("@{username} "));
        display.style.hover = Some(TextHover::Text(Box::new(colored(
            format!("Cliquer : profil & actions de {username} · Shift+clic : @{username}"),
            CHAT_TEXT_SOFT,
        ))));
    }
}

/// The name the player list (`U`) shows, or `None` for the game's own.
pub fn tab_list_name(name: &str) -> Option<Text> {
    look_of(name).name.map(|_| name_text(name))
}

static FOUNDER_BADGE_NAMES: LazyLock<RwLock<HashSet<String>>> =
    LazyLock::new(|| RwLock::new(HashSet::new()));

/// Registers or clears the cosmetic `[Fondateur]` chat prefix for an online player (`ADR-0020`).
pub fn set_founder_badge_for_name(username: &str, visible: bool) {
    let key = username.to_ascii_lowercase();
    if let Ok(mut set) = FOUNDER_BADGE_NAMES.write() {
        if visible {
            set.insert(key);
        } else {
            set.remove(&key);
        }
    }
}

pub fn has_founder_badge_for_name(username: &str) -> bool {
    FOUNDER_BADGE_NAMES
        .read()
        .map(|set| set.contains(&username.to_ascii_lowercase()))
        .unwrap_or(false)
}

/// Colours the display name the engine built for `username`, keeping its click and hover, and
/// prepends the optional cosmetic `[Fondateur]` tag when enabled by an entitled supporter.
pub fn restyle_display_name(username: &str, display: &mut Text) {
    if display.plain() != username {
        return;
    }
    if let Some(color) = look_of(username).name {
        *display = color.paint(username, display.style.clone());
    }
    if has_founder_badge_for_name(username) {
        let badge = clickable(
            bold("[Fondateur] ", 0xF59E0B),
            TextClick::RunCommand("/support".into()),
            "Minefactory Founder · 100% cosmetic / cosmétique",
        );
        let styled_name = display.clone();
        *display = line([badge, styled_name]);
    }
}

/// Bilingual native chat card linking to `minefactory.fr/support/` (`/support`, `/soutenir`, `/donate`).
pub fn support_card(fr: bool) -> Text {
    let url = if fr {
        "https://minefactory.fr/fr/support/"
    } else {
        "https://minefactory.fr/support/"
    };
    let heading = line([
        bold(if fr { "Soutenir Minefactory" } else { "Support Minefactory" }, 0xF59E0B),
        colored(if fr { " · 100 % non pay-to-win" } else { " · 100% non pay-to-win" }, CHAT_TEXT_DIM),
    ]);
    let body = colored(
        if fr {
            "Aide à financer les serveurs et débloque le badge cosmétique [Fondateur] (activable via /badge)."
        } else {
            "Help fund the servers and unlock the cosmetic [Fondateur] badge (toggle anytime with /badge)."
        },
        CHAT_TEXT,
    );
    let link_line = line([
        colored(if fr { "Ouvrir : " } else { "Open: " }, CHAT_TEXT_SOFT),
        colored(url, CHAT_ACTION),
    ]);
    clickable(
        card(ChatCardKind::Update, heading, [body, link_line]),
        TextClick::OpenUrl(url.into()),
        if fr {
            "Cliquer pour ouvrir la page Soutenir Minefactory dans le navigateur"
        } else {
            "Click to open the Minefactory Support page in your browser"
        },
    )
}

/// Bilingual native celebration card sent live when a connected player unlocks `[Fondateur]`.
pub fn founder_unlock_card(fr: bool) -> Text {
    let heading = bold(
        if fr {
            "Merci · Statut [Fondateur] activé !"
        } else {
            "Thank You · [Fondateur] Badge Unlocked!"
        },
        0xF59E0B,
    );
    let body = colored(
        if fr {
            "Ton soutien aide directement Minefactory. Utilise /badge pour afficher ou masquer ton badge en chat."
        } else {
            "Your support directly powers Minefactory. Use /badge anytime to show or hide your chat badge."
        },
        CHAT_TEXT,
    );
    card(ChatCardKind::Update, heading, [body])
}

/// Interactive bold action button `[label]` in chat (e.g. `[✓ Accepter]`, `[✕ Refuser]`, `[📋 Copier]`).
pub fn action_pill(label: &str, rgb: u32, click: TextClick, hover: &str) -> Text {
    clickable(bold(format!("[{label}]"), rgb), click, hover)
}

/// Interactive Wilds event alert line (supply drop / shooting star / tablet direction) with a
/// 1-click `[📍 Suivre]` button pinning the Wilds-only 3D + minimap waypoint.
pub fn wilds_waypoint_alert_line(
    message: &str,
    kind: horizon_baf2_proto::WildsWaypointKind,
    pos: [i32; 3],
    label: &str,
) -> Text {
    let (kind_key, accent_rgb) = match kind {
        horizon_baf2_proto::WildsWaypointKind::SupplyDrop => ("drop", 0x38BDF8),
        horizon_baf2_proto::WildsWaypointKind::ShootingStar => ("star", 0xFACC15),
        horizon_baf2_proto::WildsWaypointKind::Wonder => ("wonder", 0xC084FC),
        horizon_baf2_proto::WildsWaypointKind::Death => ("death", 0xF87171),
        horizon_baf2_proto::WildsWaypointKind::Site => ("site", 0x34D399),
    };
    let clean_label: String = label
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r'))
        .take(28)
        .collect();
    let cmd = format!(
        "/wp pin {} {} {} {} {}",
        kind_key, pos[0], pos[1], pos[2], clean_label
    );
    let follow = action_pill(
        "📍 Suivre",
        accent_rgb,
        TextClick::RunCommand(cmd),
        "Cliquer pour afficher le waypoint 3D & minimap dans The Wilds",
    );
    line([colored(message, CHAT_TEXT), Text::literal(" "), follow])
}

/// Wilds tablet message with an optional 1-click `[📍 Suivre]` waypoint button when the tablet
/// reveals the direction of a Wonder or site.
pub fn wilds_tablet_line(text: &str, target: Option<(&str, [i32; 3], bool)>) -> Text {
    let body = format!("Tablette : {text}");
    match target {
        Some((name, pos, is_wonder)) => wilds_waypoint_alert_line(
            &body,
            if is_wonder {
                horizon_baf2_proto::WildsWaypointKind::Wonder
            } else {
                horizon_baf2_proto::WildsWaypointKind::Site
            },
            pos,
            name,
        ),
        None => colored(body, CHAT_TEXT_SOFT),
    }
}

/// Wilds death waypoint confirmation with 1-click `[✕ Retirer]` pill.
pub fn wilds_death_waypoint_line(pos: [i32; 3]) -> Text {
    let clear = action_pill(
        "✕ Retirer",
        0x94A3B8,
        TextClick::RunCommand("/wp clear".to_owned()),
        "Retirer le waypoint de mort (/wp clear)",
    );
    line([
        colored(
            format!(
                "💀 Repère de mort activé dans The Wilds (x {}, z {}). ",
                pos[0], pos[2]
            ),
            0xFCA5A5,
        ),
        clear,
    ])
}

// ---------------------------------------------------------------------------------------------
// Pieces of a line
// ---------------------------------------------------------------------------------------------

fn colored(text: impl ToString, rgb: u32) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(chat_hex(rgb));
    Text::literal(text.to_string()).with_style(style)
}

fn bold(text: impl ToString, rgb: u32) -> Text {
    let mut out = colored(text, rgb);
    out.style.bold = Some(true);
    out
}

fn line(parts: impl IntoIterator<Item = Text>) -> Text {
    parts.into_iter().fold(Text::literal(""), Text::append)
}

fn clickable(mut text: Text, click: TextClick, hint: &str) -> Text {
    text.style.click = Some(click);
    text.style.hover = Some(TextHover::Text(Box::new(colored(hint, CHAT_TEXT_SOFT))));
    text
}

/// `* Joss danse`, with the player's colours, clickable profile name, and codes.
pub fn action_line(name: &str, action: &str, may_scramble: bool) -> Text {
    let color = look_of(name).text.unwrap_or(CHAT_TEXT_SOFT);
    let mut said = player_text(action, Some(color), may_scramble).unwrap_or_default();
    said.style.italic = Some(true);
    line([colored("* ", CHAT_TEXT_DIM), clickable_player_name(name), Text::literal(" "), said])
}

/// A private message with clickable peer name and one-click `[↩ Répondre]` pill.
/// Keeps a bare `[MP] ` first child so `baf2-ui/src/chat_style.rs` renders the magenta `[MP]` tag.
pub fn whisper_line(incoming: bool, peer: &str, from: &str, body: &str, may_scramble: bool) -> Text {
    let color = look_of(from).text.unwrap_or(CHAT_TEXT);
    let said = player_text(body, Some(color), may_scramble).unwrap_or_default();
    let dir = if incoming { "de " } else { "-> " };
    let reply = action_pill(
        "↩ Répondre",
        0xF29BFF,
        TextClick::SuggestCommand(format!("/msg {peer} ")),
        &format!("Cliquer pour écrire à {peer}"),
    );
    line([
        Text::literal("[MP] "),
        colored(dir, CHAT_TEXT_DIM),
        clickable_player_name(peer),
        colored(" » ", CHAT_TEXT_DIM),
        said,
        Text::literal(" "),
        reply,
    ])
}

pub fn tpa_received_line(sender: &str, here: bool) -> Text {
    let prompt = if here {
        " t'invite à le rejoindre (60s) "
    } else {
        " demande à se téléporter sur toi (60s) "
    };
    line([
        Text::literal("[TPA] "),
        clickable_player_name(sender),
        colored(prompt, CHAT_TEXT),
        action_pill(
            "✓ Accepter",
            0x6BE68D,
            TextClick::RunCommand(format!("/tpaccept {sender}")),
            &format!("Exécuter /tpaccept {sender}"),
        ),
        Text::literal(" "),
        action_pill(
            "✕ Refuser",
            0xFF7D73,
            TextClick::RunCommand(format!("/tpdeny {sender}")),
            &format!("Exécuter /tpdeny {sender}"),
        ),
    ])
}

pub fn tpa_sent_line(target: &str, here: bool) -> Text {
    let kind = if here {
        "Demande /tpahere envoyée à "
    } else {
        "Demande /tpa envoyée à "
    };
    line([
        Text::literal("[TPA] "),
        colored(kind, CHAT_TEXT_SOFT),
        clickable_player_name(target),
        colored(" (60s) ", CHAT_TEXT_DIM),
        action_pill(
            "✕ Annuler",
            0xF2B33D,
            TextClick::RunCommand("/tpcancel".into()),
            "Annuler la demande (/tpcancel)",
        ),
    ])
}

pub fn visit_received_line(requester: &str, island_name: &str) -> Text {
    line([
        Text::literal("[Visite] "),
        clickable_player_name(requester),
        colored(format!(" souhaite visiter {island_name} (lecture seule · 60s) "), CHAT_TEXT),
        action_pill(
            "✓ Accepter",
            0x6BE68D,
            TextClick::RunCommand(format!("/visit accept {requester}")),
            &format!("Accepter la visite de {requester}"),
        ),
        Text::literal(" "),
        action_pill(
            "✕ Refuser",
            0xFF7D73,
            TextClick::RunCommand(format!("/visit deny {requester}")),
            &format!("Refuser la visite de {requester}"),
        ),
    ])
}

pub fn visit_sent_line(host_name: &str, island_name: &str) -> Text {
    line([
        Text::literal("[Visite] "),
        colored("Demande envoyée à ", CHAT_TEXT_SOFT),
        clickable_player_name(host_name),
        colored(format!(" pour {island_name} (60s) "), CHAT_TEXT_DIM),
        action_pill(
            "✕ Annuler",
            0xF2B33D,
            TextClick::RunCommand("/visit cancel".into()),
            "Annuler la demande de visite",
        ),
    ])
}

pub fn visit_active_host_line(visitor: &str, island_name: &str) -> Text {
    line([
        Text::literal("[Visite] "),
        clickable_player_name(visitor),
        colored(format!(" visite maintenant {island_name} "), CHAT_TEXT),
        action_pill(
            "Expulser",
            0xFF7D73,
            TextClick::RunCommand(format!("/visit kick {visitor}")),
            &format!("Expulser {visitor} de l'île"),
        ),
    ])
}

pub fn trade_received_line(from: &str) -> Text {
    line([
        Text::literal("[Trade] "),
        clickable_player_name(from),
        colored(" propose un échange sécurisé (60s) ", CHAT_TEXT),
        action_pill(
            "✓ Accepter",
            0x6BE68D,
            TextClick::RunCommand("/trade_accept".into()),
            "Accepter l'échange (/trade_accept)",
        ),
        Text::literal(" "),
        action_pill(
            "✕ Refuser",
            0xFF7D73,
            TextClick::RunCommand("/trade_cancel".into()),
            "Refuser l'échange (/trade_cancel)",
        ),
    ])
}

pub fn trade_sent_line(target: &str) -> Text {
    line([
        Text::literal("[Trade] "),
        colored("Demande d'échange envoyée à ", CHAT_TEXT_SOFT),
        clickable_player_name(target),
        colored(" (60s) ", CHAT_TEXT_DIM),
        action_pill(
            "✕ Annuler",
            0xF2B33D,
            TextClick::RunCommand("/trade_cancel".into()),
            "Annuler l'échange",
        ),
    ])
}

pub fn trade_active_line(a: &str, b: &str) -> Text {
    line([
        Text::literal("[Trade] "),
        colored("Échange actif (", CHAT_TEXT_SOFT),
        clickable_player_name(a),
        colored(" <-> ", CHAT_TEXT_DIM),
        clickable_player_name(b),
        colored(") · Tiens un objet : ", CHAT_TEXT_SOFT),
        action_pill("+1", 0x6FD3FF, TextClick::RunCommand("/trade_add 1".into()), "Ajouter 1 item en main"),
        Text::literal(" "),
        action_pill("+64", 0x6FD3FF, TextClick::RunCommand("/trade_add 64".into()), "Ajouter 64 items en main"),
        Text::literal(" "),
        action_pill("✓ Confirmer", 0x6BE68D, TextClick::RunCommand("/trade_confirm".into()), "Confirmer l'échange"),
        Text::literal(" "),
        action_pill("✕ Annuler", 0xFF7D73, TextClick::RunCommand("/trade_cancel".into()), "Annuler l'échange"),
    ])
}

pub fn trade_offer_updated_line(count: u32, item_label: &str) -> Text {
    line([
        Text::literal("[Trade] "),
        colored(format!("Offre mise à jour (+{count}x {item_label}) "), CHAT_TEXT),
        action_pill("✓ Confirmer", 0x6BE68D, TextClick::RunCommand("/trade_confirm".into()), "Confirmer l'échange"),
        Text::literal(" "),
        action_pill("✕ Annuler", 0xFF7D73, TextClick::RunCommand("/trade_cancel".into()), "Annuler l'échange"),
    ])
}

pub fn coop_invite_line(code: &str, members: &[(String, String)]) -> Text {
    let join_cmd = format!("/coop_join {code}");
    let join_url = format!("https://play.minefactory.fr/?coop={code}");
    let mut parts = vec![
        Text::literal("[Co-op] "),
        colored(format!("Code (24h · 4 usages) : {code} "), CHAT_TEXT),
        action_pill(
            "Lien 1-clic",
            0xF2B33D,
            TextClick::CopyToClipboard(join_url),
            "Copier le lien direct (ton ami clique et arrive directement sur ton île)",
        ),
        Text::literal(" "),
        action_pill(
            "Copier",
            0x6FD3FF,
            TextClick::CopyToClipboard(join_cmd.clone()),
            "Copier /coop_join <code> dans le presse-papiers",
        ),
        Text::literal(" "),
        action_pill(
            "Partager",
            0x4FE0C6,
            TextClick::SuggestCommand(format!("Rejoins mon île avec : {join_cmd}")),
            "Pré-remplir le message d'invitation dans le chat",
        ),
    ];
    if !members.is_empty() {
        parts.push(colored(" · Membres : ", CHAT_TEXT_DIM));
        for (i, (mname, mrole)) in members.iter().enumerate() {
            if i > 0 {
                parts.push(colored(", ", CHAT_TEXT_DIM));
            }
            parts.push(clickable_player_name(mname));
            parts.push(colored(format!(" ({mrole})"), CHAT_TEXT_DIM));
        }
    }
    line(parts)
}

pub fn online_list_line(entries: &[(String, Option<String>)]) -> Text {
    let mut parts = vec![Text::literal(format!("[En ligne · {}] ", entries.len()))];
    if entries.is_empty() {
        parts.push(colored("Aucun joueur", CHAT_TEXT_SOFT));
    } else {
        for (i, (pname, map_opt)) in entries.iter().enumerate() {
            if i > 0 {
                parts.push(colored(", ", CHAT_TEXT_DIM));
            }
            parts.push(clickable_player_name(pname));
            if let Some(map_lbl) = map_opt {
                parts.push(colored(format!(" ({map_lbl})"), CHAT_TEXT_DIM));
            }
        }
    }
    line(parts)
}

/// Formats a player chat message with colour codes AND highlights `@<OnlineName>` mentions in
/// clickable warm gold (`#FFE066`), returning `(optional_styled_text, unique_mentioned_names)`.
pub fn style_player_message_with_mentions(
    raw: &str,
    base_color: Option<u32>,
    may_scramble: bool,
    online_names: &[String],
) -> (Option<Text>, Vec<String>) {
    let base = player_text(raw, base_color, may_scramble);
    if !raw.contains('@') || online_names.is_empty() {
        return (base, Vec::new());
    }
    // Sort longest first so `@AlexPro` matches before `@Alex`.
    let mut sorted_names: Vec<&str> = online_names
        .iter()
        .map(String::as_str)
        .filter(|n| !n.is_empty())
        .collect();
    sorted_names.sort_by_key(|a| std::cmp::Reverse(a.len()));

    let mut mentioned: Vec<String> = Vec::new();
    let source = base.unwrap_or_else(|| Text::literal(raw));
    let mut any_hit = false;

    fn rewrite_node(
        node: &Text,
        names: &[&str],
        mentioned: &mut Vec<String>,
        any_hit: &mut bool,
    ) -> Text {
        if let mod_api::text::TextContent::Literal(ref s) = node.content
            && node.children.is_empty()
            && s.contains('@')
        {
            let mut out_parts: Vec<Text> = Vec::new();
            let mut cursor = 0usize;
            let bytes = s.as_bytes();
            while cursor < s.len() {
                let Some(rel_at) = s[cursor..].find('@') else {
                    if cursor < s.len() {
                        out_parts.push(Text::literal(&s[cursor..]).with_style(node.style.clone()));
                    }
                    break;
                };
                let at = cursor + rel_at;
                let prev_ok = at == 0
                    || !s[..at]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_');
                let after = &s[at + 1..];
                let mut matched: Option<&str> = None;
                if prev_ok {
                    for &cand in names {
                        if after.len() >= cand.len()
                            && after.is_char_boundary(cand.len())
                            && after[..cand.len()].eq_ignore_ascii_case(cand)
                        {
                            let end_ok = after[cand.len()..]
                                .chars()
                                .next()
                                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                            if end_ok {
                                matched = Some(cand);
                                break;
                            }
                        }
                    }
                }
                if let Some(canon) = matched {
                    if at > cursor {
                        out_parts.push(Text::literal(&s[cursor..at]).with_style(node.style.clone()));
                    }
                    let mut mstyle = TextStyle::default();
                    mstyle.color = Some(chat_hex(0xFFE066));
                    mstyle.bold = Some(true);
                    mstyle.click = Some(TextClick::RunCommand(format!("/profile {canon}")));
                    mstyle.insertion = Some(format!("@{canon} "));
                    mstyle.hover = Some(TextHover::Text(Box::new(colored(
                        format!("Profil & actions de {canon}"),
                        CHAT_TEXT_SOFT,
                    ))));
                    out_parts.push(Text::literal(format!("@{canon}")).with_style(mstyle));
                    if !mentioned.iter().any(|m| m.eq_ignore_ascii_case(canon)) {
                        mentioned.push(canon.to_owned());
                    }
                    *any_hit = true;
                    cursor = at + 1 + canon.len();
                } else {
                    let next_char_len = s[at..].chars().next().map_or(1, char::len_utf8);
                    let next_pos = (at + next_char_len).min(bytes.len());
                    out_parts.push(Text::literal(&s[cursor..next_pos]).with_style(node.style.clone()));
                    cursor = next_pos;
                }
            }
            if !out_parts.is_empty() {
                return line(out_parts);
            }
        }
        if node.children.is_empty() {
            return node.clone();
        }
        let mut rebuilt = Text::literal("").with_style(node.style.clone());
        rebuilt.content = node.content.clone();
        for ch in &node.children {
            rebuilt = rebuilt.append(rewrite_node(ch, names, mentioned, any_hit));
        }
        rebuilt
    }

    let rewritten = rewrite_node(&source, &sorted_names, &mut mentioned, &mut any_hit);
    if any_hit {
        (Some(rewritten), mentioned)
    } else if player_text(raw, base_color, may_scramble).is_some() {
        (Some(source), Vec::new())
    } else {
        (None, Vec::new())
    }
}

// ---------------------------------------------------------------------------------------------
// Cards
// ---------------------------------------------------------------------------------------------

/// A card of `kind`: a heading, then its other lines (`horizon_baf2_proto::chat`).
fn card(kind: ChatCardKind, mut heading: Text, body: impl IntoIterator<Item = Text>) -> Text {
    heading.style.insertion = Some(kind.marker());
    body.into_iter()
        .fold(line([heading]), |out, next| out.append(Text::literal("\n")).append(next))
}

/// `Titre — détail`, the detail softer.
fn title_and_detail(title: &str, detail: &str) -> Text {
    let mut parts = vec![colored(title, CHAT_TEXT)];
    if !detail.is_empty() {
        parts.push(colored(" — ", CHAT_TEXT_DIM));
        parts.push(colored(detail, CHAT_TEXT_SOFT));
    }
    line(parts)
}

pub fn achievement_card(frame: AchievementFrame, name: &str, title: &str, description: &str) -> Text {
    let (kind, what, by) = match frame {
        AchievementFrame::Task => (ChatCardKind::Success, "Succès", " débloqué par "),
        AchievementFrame::Goal => (ChatCardKind::Goal, "Objectif", " atteint par "),
        AchievementFrame::Challenge => (ChatCardKind::Challenge, "Défi", " relevé par "),
    };
    let heading = line([bold(what, kind.accent()), colored(by, CHAT_TEXT_SOFT), clickable_player_name(name)]);
    card(kind, heading, [title_and_detail(title, description)])
}

pub fn patch_note_card(note: &PatchNote, fr: bool) -> Text {
    let kind = ChatCardKind::Update;
    let heading = line([
        bold(if fr { "Nouveautés" } else { "Patch Notes" }, kind.accent()),
        colored(format!(" · {}", note.heading_localized(fr)), CHAT_TEXT_DIM),
    ]);
    let read = if fr {
        line([
            colored("Touche ", CHAT_TEXT_SOFT),
            colored("N", CHAT_ACTION),
            colored(" ou ", CHAT_TEXT_SOFT),
            colored("/patchnotes", CHAT_ACTION),
            colored(" pour tout lire", CHAT_TEXT_SOFT),
        ])
    } else {
        line([
            colored("Press ", CHAT_TEXT_SOFT),
            colored("N", CHAT_ACTION),
            colored(" or ", CHAT_TEXT_SOFT),
            colored("/patchnotes", CHAT_ACTION),
            colored(" to read all", CHAT_TEXT_SOFT),
        ])
    };
    let hover = if fr {
        "Cliquer pour lire les nouveautés"
    } else {
        "Click to read patch notes"
    };
    clickable(
        card(kind, heading, [colored(note.title_localized(fr), CHAT_TEXT), read]),
        TextClick::RunCommand("/patchnotes".into()),
        hover,
    )
}

/// A server announcement read from its sentence: the same words come from the deploy script, the
/// admin console and the in-game panel (`rpc::MaintenanceAnnouncement`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    kind: ChatCardKind,
    heading: String,
    title: String,
    detail: String,
    /// Seconds left, when the sentence counts down.
    pub countdown: Option<u32>,
}

/// The countdown in `text` ("dans 30 s", "dans 60 secondes", "dans 2 minutes"): its seconds, and the
/// bytes it covers.
fn find_countdown(text: &str) -> Option<(u32, std::ops::Range<usize>)> {
    let start = text.find("dans ")?;
    let after = &text[start + "dans ".len()..];
    let digits = after.bytes().take_while(u8::is_ascii_digit).count();
    let count: u32 = after.get(..digits)?.parse().ok()?;
    let spaced = &after[digits..];
    let unit_at = spaced.len() - spaced.trim_start().len();
    let unit: String = spaced[unit_at..].chars().take_while(|c| c.is_alphabetic()).collect();
    let seconds = match unit.as_str() {
        "s" | "sec" | "seconde" | "secondes" => count,
        "m" | "min" | "minute" | "minutes" => count.checked_mul(60)?,
        _ => return None,
    };
    Some((seconds, start..start + "dans ".len() + digits + unit_at + unit.len()))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

impl Announcement {
    pub fn read(message: &str, urgent: bool) -> Self {
        // The sentence's own prefix goes: the card says who is speaking.
        let text = message.trim();
        let text = text
            .strip_prefix('[')
            .and_then(|t| t.split_once(']'))
            .map_or(text, |(_, rest)| rest.trim());
        let countdown = find_countdown(text);
        let lower = text.to_lowercase();
        let restart = lower.contains("redémarr");
        let (kind, name) = match (urgent, restart) {
            (true, true) => (ChatCardKind::Urgent, "Redémarrage"),
            (false, true) => (ChatCardKind::Restart, "Redémarrage"),
            _ if lower.contains("mise à jour") => (ChatCardKind::Update, "Mise à jour"),
            (true, false) => (ChatCardKind::Urgent, "Alerte"),
            _ if lower.contains("maintenance") => (ChatCardKind::Restart, "Maintenance"),
            _ => (ChatCardKind::Notice, "Annonce"),
        };
        let mut heading = name.to_owned();
        if let Some((seconds, _)) = &countdown {
            let left = if *seconds >= 120 && seconds.is_multiple_of(60) {
                format!("{} min", seconds / 60)
            } else {
                format!("{seconds} s")
            };
            heading.push_str(&format!(" dans {left}"));
        }
        // The heading already says "redémarrage dans 30 s": what the sentence adds is kept.
        let rest = match &countdown {
            Some((_, span)) if text[..span.start].trim_end().to_lowercase().ends_with("redémarrage") => {
                let before = text[..span.start].trim_end();
                let cut = before.char_indices().rev().nth("redémarrage".chars().count() - 1).map_or(0, |(i, _)| i);
                format!("{} — {}", &before[..cut], &text[span.end..])
            }
            _ => text.to_owned(),
        };
        let mut parts = rest
            .split(" — ")
            .map(|part| part.trim().trim_matches(|c| matches!(c, '(' | ')' | '.' | '—' | ' ')))
            .filter(|part| !part.is_empty() && !part.eq_ignore_ascii_case(name))
            .map(capitalized);
        Self {
            kind,
            heading,
            title: parts.next().unwrap_or_default(),
            detail: parts.collect::<Vec<_>>().join(" · "),
            countdown: countdown.map(|(seconds, _)| seconds),
        }
    }

    /// Whether the chat says it: under 5 seconds the banner and the bell count on their own, except
    /// for the last second, when the islands are saved.
    pub fn shows_in_chat(&self) -> bool {
        !self.countdown.is_some_and(|left| (2..5).contains(&left))
    }

    pub fn card(&self) -> Text {
        let heading = bold(&self.heading, self.kind.accent());
        // The last seconds take one line: the first announcement said the rest.
        if self.countdown.is_some_and(|left| left <= 10) {
            let last = if self.detail.is_empty() { &self.title } else { &self.detail };
            let last = (!last.is_empty()).then(|| colored(format!(" · {last}"), CHAT_TEXT_SOFT));
            return card(self.kind, line([heading].into_iter().chain(last)), []);
        }
        let body = (!self.title.is_empty()).then(|| title_and_detail(&self.title, &self.detail));
        card(self.kind, heading, body)
    }
}

/// A staff alert, which comes with its own title.
pub fn alert_card(title: &str, body: &str, urgent: bool, countdown_secs: Option<u64>) -> Text {
    let kind = Announcement::read(&format!("{title} — {body}"), urgent).kind;
    let mut heading = vec![bold(title, kind.accent())];
    if let Some(left) = countdown_secs {
        heading.push(colored(format!(" · dans {left} s"), CHAT_TEXT_SOFT));
    }
    let body = (!body.trim().is_empty()).then(|| colored(body.trim(), CHAT_TEXT));
    card(kind, line(heading), body)
}

// ---------------------------------------------------------------------------------------------
// `/couleur`
// ---------------------------------------------------------------------------------------------

/// What `/couleur` answers: the current look, and a palette to click.
pub fn palette(name: &str) -> Vec<Text> {
    let text_color = look_of(name).text;
    let swatches = |target: &'static str| {
        COLORS.iter().map(move |&(key, label, rgb)| swatch(colored(label, rgb), target, key))
    };
    let gradients = GRADIENTS.iter().enumerate().map(|(at, &(key, label, _))| {
        swatch(ChatColor::Gradient(at).paint(label, TextStyle::default()), "pseudo", key)
    });
    let row = |label: &str, choices: Vec<Text>| {
        let mut parts = vec![colored(format!("{label} : "), CHAT_TEXT_SOFT)];
        for (i, choice) in choices.into_iter().enumerate() {
            if i > 0 {
                parts.push(Text::literal(" "));
            }
            parts.push(choice);
        }
        line(parts)
    };
    let sample = |code: &str, rendered: Text| line([colored(format!("{code} "), CHAT_TEXT_DIM), rendered]);
    let mut decorated = [
        (colored("gras", CHAT_TEXT), "&l"),
        (colored("italique", CHAT_TEXT), "&o"),
        (colored("souligné", CHAT_TEXT), "&n"),
    ];
    decorated[0].0.style.bold = Some(true);
    decorated[1].0.style.italic = Some(true);
    decorated[2].0.style.underlined = Some(true);
    let mut codes = vec![
        sample("&c", colored("rouge", CODE_COLORS[12])),
        sample("&a", colored("vert", CODE_COLORS[10])),
        sample("&#FF8800", colored("au choix", 0xFF8800)),
    ];
    codes.extend(decorated.into_iter().map(|(text, code)| sample(code, text)));
    let reset = clickable(
        colored("tout remettre d'origine", CHAT_ACTION),
        TextClick::RunCommand("/couleur reset".into()),
        "Pseudo et messages redeviennent blancs",
    );
    vec![
        line([
            Text::literal("[Couleurs] "),
            name_text(name),
            colored(" » ", CHAT_TEXT_DIM),
            colored("tes messages ressemblent à ça", text_color.unwrap_or(0xFFFFFF)),
        ]),
        row("Pseudo", swatches("pseudo").collect()),
        row("Pseudo en dégradé", gradients.collect()),
        row("Messages", swatches("texte").collect()),
        row("Dans un message", codes),
        line([
            colored("Clique une couleur, tape /couleur pseudo #FF8800, ou ", CHAT_TEXT_SOFT),
            reset,
            colored(".", CHAT_TEXT_SOFT),
        ]),
    ]
}

/// The answer to a change of colour: the name and the messages as everyone sees them from now on.
pub fn look_preview(name: &str, saved: bool) -> Text {
    let color = look_of(name).text.unwrap_or(0xFFFFFF);
    let note = if saved { "" } else { " (pour cette session seulement)" };
    line([
        Text::literal("[Couleurs] "),
        name_text(name),
        colored(" » ", CHAT_TEXT_DIM),
        colored("voilà tes nouvelles couleurs", color),
        colored(note, CHAT_TEXT_DIM),
    ])
}

fn swatch(label: Text, target: &str, key: &str) -> Text {
    let command = format!("/couleur {target} {key}");
    clickable(label, TextClick::RunCommand(command.clone()), &command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors_of(text: &Text) -> Vec<(String, Option<String>)> {
        text.children.iter().map(|c| (c.plain(), c.style.color.clone())).collect()
    }

    #[test]
    fn codes_colour_what_follows_them() {
        let text = player_text("&cRouge &#00ff88menthe &rnormal", None, false).unwrap();
        assert_eq!(
            colors_of(&text),
            [
                ("Rouge ".into(), Some("#FF5555".into())),
                ("menthe ".into(), Some("#00FF88".into())),
                ("normal".into(), None),
            ]
        );
        assert_eq!(strip_codes("&cRouge &#00ff88menthe &rnormal"), "Rouge menthe normal");
    }

    #[test]
    fn a_colour_ends_the_bold_before_it() {
        let text = player_text("&lgras &6or", None, false).unwrap();
        assert_eq!(text.children[0].style.bold, Some(true));
        assert_eq!(text.children[1].style.bold, None);
    }

    #[test]
    fn ordinary_ampersands_are_not_codes() {
        for plain in ["R&D", "rock&roll", "m&ms", "toi & moi", "a &", "&", "&z", "&#12"] {
            assert_eq!(strip_codes(plain), plain);
            assert!(player_text(plain, None, false).is_none(), "{plain}");
        }
        assert_eq!(strip_codes("tape &&c"), "tape &c");
        // Once a message uses codes, one may sit inside a word.
        assert_eq!(strip_codes("&cR&6o&eu&age"), "Rouge");
    }

    /// Nothing typed can hide a link from the filter: what it reads is what the chat shows.
    #[test]
    fn moderation_reads_what_the_chat_shows() {
        for raw in ["&ahttps://evil.example", "&ahtt&bps://evil.example", "ht&atps://evil.example", "&&a&c!&r&"] {
            let shown = player_text(raw, Some(0xFFFFFF), false).unwrap().plain();
            assert_eq!(strip_codes(raw), shown);
        }
        assert_eq!(strip_codes("&ahtt&bps://evil.example"), "https://evil.example");
        assert_eq!(strip_codes("&c&l&r"), "");
    }

    #[test]
    fn only_the_staff_scrambles_letters() {
        let look = |staff| player_text("&kabc", None, staff).unwrap().children[0].style.obfuscated;
        assert_eq!(look(false), None);
        assert_eq!(look(true), Some(true));
    }

    #[test]
    fn a_players_text_colour_is_the_base_and_reset_returns_to_it() {
        let text = player_text("salut &ctoi &rencore", Some(0x55DFFF), false).unwrap();
        let shown: Vec<_> = colors_of(&text).into_iter().map(|(_, c)| c.unwrap()).collect();
        assert_eq!(shown, ["#55DFFF", "#FF5555", "#55DFFF"]);
    }

    #[test]
    fn dark_colours_stay_readable() {
        let text = player_text("&0noir", None, false).unwrap();
        assert_ne!(text.children[0].style.color.as_deref(), Some("#000000"));
    }

    #[test]
    fn a_colour_is_named_coded_or_hex_and_reads_back_from_its_pref() {
        assert_eq!(ChatColor::parse(" Rouge "), Some(ChatColor::Solid(0xFF5C5C)));
        assert_eq!(ChatColor::parse("#ff8800"), Some(ChatColor::Solid(0xFF8800)));
        assert_eq!(ChatColor::parse("&b"), Some(ChatColor::Solid(0x55FFFF)));
        assert_eq!(ChatColor::parse("Océan"), ChatColor::parse("ocean"));
        assert_eq!(ChatColor::parse("arc-en-ciel"), ChatColor::parse("Arc en ciel"));
        for bad in ["", "#12345", "#gggggg", "&l", "&cc", "mauve"] {
            assert_eq!(ChatColor::parse(bad), None, "{bad}");
        }
        let named = COLORS.iter().map(|(key, ..)| *key).chain(GRADIENTS.iter().map(|(key, ..)| *key));
        for key in named {
            let color = ChatColor::parse(key).unwrap();
            assert_eq!(ChatColor::parse(&color.pref()), Some(color), "{key}");
        }
    }

    #[test]
    fn the_palette_is_readable() {
        for &(key, _, rgb) in COLORS {
            assert_eq!(chat_readable(rgb), rgb, "{key}");
        }
        for (key, _, stops) in GRADIENTS {
            assert!(stops.len() >= 2 && stops.iter().all(|&rgb| chat_readable(rgb) == rgb), "{key}");
        }
    }

    #[test]
    fn a_display_name_keeps_its_click_when_coloured() {
        let shown = || {
            let mut text = Text::literal("CouleurTest");
            text.style.click = Some(TextClick::SuggestCommand("/tell CouleurTest ".into()));
            text
        };
        let mut plain = shown();
        restyle_display_name("CouleurTest", &mut plain);
        assert_eq!(plain, shown());

        set_look("CouleurTest", ChatLook { name: ChatColor::parse("fournaise"), text: None });
        let mut painted = shown();
        restyle_display_name("CouleurTest", &mut painted);
        assert_eq!(painted.plain(), "CouleurTest");
        assert_eq!(painted.style.click, shown().style.click);
        let colors = colors_of(&painted);
        assert_eq!(colors.first().unwrap().1.as_deref(), Some("#FFE066"));
        assert_eq!(colors.last().unwrap().1.as_deref(), Some("#FF4B3A"));

        let mut prefixed = Text::literal("[Equipe] ").append(shown());
        restyle_display_name("CouleurTest", &mut prefixed);
        assert_eq!(prefixed, Text::literal("[Equipe] ").append(shown()));
        assert!(tab_list_name("CouleurTest").is_some());
        set_look("couleurtest", ChatLook::default());
        assert_eq!(look_of("CouleurTest"), ChatLook::default());
        assert!(tab_list_name("CouleurTest").is_none());
    }

    fn kind_of(card: &Text) -> Option<ChatCardKind> {
        ChatCardKind::from_marker(card.children.first()?.style.insertion.as_deref()?)
    }

    #[test]
    fn an_achievement_card_reads_well_without_the_client() {
        let card = achievement_card(AchievementFrame::Challenge, "Joss", "Étoile", "Livrer la Star Forge");
        assert_eq!(kind_of(&card), Some(ChatCardKind::Challenge));
        assert_eq!(card.plain(), "Défi relevé par Joss\nÉtoile — Livrer la Star Forge");
    }

    /// The sentences of `ops/deploy_release.sh` and of the admin panel.
    #[test]
    fn restart_sentences_become_cards() {
        let read = |left: u32| {
            Announcement::read(
                &format!("[Minefactory] Mise à jour du serveur — redémarrage dans {left} s (îles sauvegardées)."),
                left <= 10,
            )
        };
        let first = read(60);
        assert_eq!((first.countdown, kind_of(&first.card())), (Some(60), Some(ChatCardKind::Restart)));
        assert_eq!(
            first.card().plain(),
            "Redémarrage dans 60 s\nMise à jour du serveur — Îles sauvegardées"
        );
        assert_eq!(kind_of(&read(10).card()), Some(ChatCardKind::Urgent));
        assert_eq!(read(10).card().plain(), "Redémarrage dans 10 s · Îles sauvegardées");
        let shown: Vec<u32> = [60, 30, 15, 10, 5, 3, 2].into_iter().filter(|&s| read(s).shows_in_chat()).collect();
        assert_eq!(shown, [60, 30, 15, 10, 5]);

        let last = Announcement::read(
            "[Minefactory] Mise à jour — redémarrage dans 1 s (sauvegarde automatique en cours).",
            true,
        );
        assert!(last.shows_in_chat());
        assert_eq!(last.card().plain(), "Redémarrage dans 1 s · Sauvegarde automatique en cours");
        let bare = Announcement::read("[Minefactory] Redémarrage dans 10 s.", true);
        assert_eq!(bare.card().plain(), "Redémarrage dans 10 s");
    }

    #[test]
    fn other_announcements_keep_all_their_words() {
        let read = |message: &str, urgent| {
            let card = Announcement::read(message, urgent).card();
            (kind_of(&card).unwrap(), card.plain())
        };
        assert_eq!(
            read("[Minefactory] Mise à jour du serveur en cours.", true),
            (ChatCardKind::Update, "Mise à jour\nMise à jour du serveur en cours".into())
        );
        assert_eq!(
            read("[Minefactory] Maintenance programmée dans 60 secondes — sauvegardez vos actions.", false),
            (
                ChatCardKind::Restart,
                "Maintenance dans 60 s\nMaintenance programmée dans 60 secondes — Sauvegardez vos actions".into()
            )
        );
        assert_eq!(
            read("Intervention technique urgente en cours — reconnexion dans quelques instants.", true),
            (
                ChatCardKind::Urgent,
                "Alerte\nIntervention technique urgente en cours — Reconnexion dans quelques instants".into()
            )
        );
        assert_eq!(
            read("Soirée construction au Hub à 21 h", false),
            (ChatCardKind::Notice, "Annonce\nSoirée construction au Hub à 21 h".into())
        );
        assert_eq!(read("Redémarrage dans 5 minutes", false).1, "Redémarrage dans 5 min");
        for odd in ["", "[", "[]", "dans ", "dans 9999999999 s", "redémarrage dans 3", "dans 4000000000 min"] {
            Announcement::read(odd, false).card();
        }
    }

    #[test]
    fn a_staff_alert_keeps_its_title() {
        let card = alert_card("Tournoi", "Rendez-vous au Hub.", false, Some(30));
        assert_eq!(kind_of(&card), Some(ChatCardKind::Notice));
        assert_eq!(card.plain(), "Tournoi · dans 30 s\nRendez-vous au Hub.");
    }

    #[test]
    fn patch_note_card_renders_in_french_and_english() {
        let note = PatchNote {
            id: "2026-12-24-journal",
            date: "2026-12-24",
            published_at: "2026-12-24T13:00Z",
            version: "",
            category: horizon_baf2_proto::PatchNoteCategory::Feature,
            title: "Journal bilingue",
            title_en: "Bilingual journal",
            lines: &["Ligne FR."],
            lines_en: &["EN line."],
        };
        let fr_card = patch_note_card(&note, true);
        assert_eq!(kind_of(&fr_card), Some(ChatCardKind::Update));
        assert!(fr_card.plain().contains("Nouveautés · 24 déc. 2026"));
        assert!(fr_card.plain().contains("Journal bilingue"));
        assert!(fr_card.plain().contains("Touche N ou /patchnotes"));

        let en_card = patch_note_card(&note, false);
        assert_eq!(kind_of(&en_card), Some(ChatCardKind::Update));
        assert!(en_card.plain().contains("Patch Notes · Dec 24, 2026"));
        assert!(en_card.plain().contains("Bilingual journal"));
        assert!(en_card.plain().contains("Press N or /patchnotes"));
    }

    #[test]
    fn every_colour_of_the_palette_is_one_click_away() {
        fn clicks(text: &Text, out: &mut Vec<String>) {
            if let Some(TextClick::RunCommand(command)) = &text.style.click {
                out.push(command.clone());
            }
            text.children.iter().for_each(|child| clicks(child, out));
        }
        let mut commands = Vec::new();
        palette("Joss").iter().for_each(|line| clicks(line, &mut commands));
        assert_eq!(commands.len(), COLORS.len() * 2 + GRADIENTS.len() + 1);
        for command in &commands {
            let mut words = command.splitn(3, ' ').skip(1);
            let (target, value) = (words.next().unwrap(), words.next());
            assert!(matches!(target, "pseudo" | "texte" | "reset"));
            assert!(value.is_none_or(|v| ChatColor::parse(v).is_some()), "{command}");
        }
    }

    #[test]
    fn clickable_social_lines_emit_profile_and_action_commands() {
        let mut disp = Text::literal("Alice");
        disp.style.click = Some(TextClick::SuggestCommand("/tell Alice ".into()));
        apply_player_profile_click("Alice", &mut disp);
        assert_eq!(disp.style.click, Some(TextClick::RunCommand("/profile Alice".into())));
        assert_eq!(disp.style.insertion.as_deref(), Some("@Alice "));

        let tpa = tpa_received_line("Alice", false);
        assert!(tpa.plain().contains("[TPA] Alice"));
        assert!(tpa.plain().contains("[✓ Accepter]"));
        assert!(tpa.plain().contains("[✕ Refuser]"));

        let visit = visit_received_line("Bob", "Île de Alice");
        assert!(visit.plain().contains("[Visite] Bob"));
        assert!(visit.plain().contains("[✓ Accepter]"));

        let trade = trade_received_line("Bob");
        assert!(trade.plain().contains("[Trade] Bob"));
        assert!(trade.plain().contains("[✓ Accepter]"));

        let mp = whisper_line(true, "Alice", "Alice", "salut", false);
        assert!(mp.plain().contains("[MP] de Alice » salut [↩ Répondre]"));
    }

    #[test]
    fn mentions_highlight_online_players_with_word_boundaries() {
        let online = vec!["Alex".to_owned(), "AlexPro".to_owned()];
        let (styled, hits) = style_player_message_with_mentions(
            "Salut @alexpro et @Alex! pas mail@alex.com",
            None,
            false,
            &online,
        );
        assert_eq!(hits, vec!["AlexPro".to_owned(), "Alex".to_owned()]);
        let txt = styled.expect("styled mentions");
        assert!(txt.plain().contains("@AlexPro"));
        assert!(txt.plain().contains("@Alex"));
        assert!(txt.plain().contains("mail@alex.com"));
    }
}
