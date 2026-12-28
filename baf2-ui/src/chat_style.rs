//! The look of the chat (`docs/CHAT.md`): cards for achievements and announcements, a coloured tag
//! for `[Trade]`, `[Visite]`…, commands to click, and `Nom » message` for players.
//!
//! The chat draws text and nothing else, so a card is written with the game's own font
//! (`baf2-mod/chat_font.py`): box characters first, a step back, then the words over them. The
//! server's text stays readable as it is, and is left alone wherever a box would not hold.

use horizon_baf2_proto::chat::{
    CHAT_ACTION, CHAT_CARD_MARKER, CHAT_FONT, CHAT_TEXT, CHAT_TEXT_DIM, CHAT_TEXT_SOFT, ChatCardKind,
    PLAYER_CHAT_TYPE, chat_hex, chat_mix,
};
use mod_api::text::{Text, TextClick, TextContent, TextHover, TextStyle};
use mod_api::{ClientChatReceivedEvent, ClientHost};

/// How text measures and wraps, so a layout can be checked without a game.
trait Ruler {
    fn width(&self, text: &Text) -> Option<i32>;
    fn split(&self, text: &Text, width: i32) -> Option<Vec<Text>>;
}

struct GameFont<'a>(&'a dyn ClientHost);

impl Ruler for GameFont<'_> {
    fn width(&self, text: &Text) -> Option<i32> {
        self.0.text_width(text).ok()
    }

    fn split(&self, text: &Text, width: i32) -> Option<Vec<Text>> {
        self.0.text_split(text, width).ok()
    }
}

/// Restyles a line the client is about to show.
pub(crate) fn restyle(host: &dyn ClientHost, event: &mut ClientChatReceivedEvent<'_>) {
    let options = host.chat_options();
    if event.overlay || !options.colors {
        return;
    }
    if !event.system {
        if event.chat_type == Some(PLAYER_CHAT_TYPE)
            && let Some(line) = player_line(event.message)
        {
            *event.message = line;
        }
        return;
    }
    let ruler = GameFont(host);
    // Without the font (an old content pack), the words alone are better than empty squares.
    if ruler.width(&glyphs(BOX_CHARS.to_string(), 0)) != Some(2) {
        return;
    }
    let wrap = ((options.width * 280.0 + 40.0).floor() / options.scale.max(0.01)).floor() as i32;
    let fr = crate::i18n::client_is_french(host);
    let styled = match read_card(event.message) {
        // A gap between lines would cut a box in slices.
        Some(_) if options.line_spacing > 0.0 => None,
        Some(card) => card.draw(&ruler, wrap),
        None => tagged_line(event.message, &ruler, fr).or_else(|| bare_line(event.message, fr)),
    };
    if let Some(styled) = styled {
        *event.message = styled;
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing with characters
// ---------------------------------------------------------------------------------------------

/// First box character of the font; one row of 16 per [`Part`], then 1, 2, 4 … 64 pixels wide.
const BOX_CHARS: char = '\u{E100}';
const TAG_ENDS: [char; 2] = ['\u{E1F0}', '\u{E1F1}'];
const ICONS: u32 = 0xE200;

#[derive(Clone, Copy)]
enum Part {
    Fill,
    TopEdge,
    BottomEdge,
    Solid,
    Tag,
}

fn colored(text: impl Into<String>, rgb: u32) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(chat_hex(rgb));
    Text::literal(text).with_style(style)
}

/// Characters of the chat font, without the shadow every letter has.
fn glyphs(chars: String, rgb: u32) -> Text {
    let mut out = colored(chars, rgb);
    out.style.font = Some(CHAT_FONT.into());
    out.style.shadow_color = Some(0);
    // What the text around it wears must not thicken or slant a box.
    out.style.bold = Some(false);
    out.style.italic = Some(false);
    out
}

/// The characters that move the pen by `px`.
fn step_chars(px: i32) -> impl Iterator<Item = char> {
    let first = if px < 0 { 0xE010 } else { 0xE000 };
    (0..10u32)
        .filter(move |bit| px.unsigned_abs() >> bit & 1 == 1)
        .filter_map(move |bit| char::from_u32(first + bit))
}

/// Writes one line piece by piece, and knows where its pen is.
#[derive(Default)]
struct Pen {
    x: i32,
    parts: Vec<Text>,
}

impl Pen {
    fn go(&mut self, x: i32) {
        if x != self.x {
            self.parts.push(glyphs(step_chars(x - self.x).collect(), 0xFFFFFF));
            self.x = x;
        }
    }

    /// `width` pixels of `part` from the pen, leaving it on the pixel after them.
    fn fill(&mut self, part: Part, width: i32, rgb: u32) {
        let mut chars = String::new();
        for bit in (0..7u32).rev() {
            let one = 1 << bit;
            let count = if bit == 6 { width / one } else { width / one % 2 };
            for _ in 0..count {
                // Each character advances one pixel more than it covers.
                chars.extend(char::from_u32(BOX_CHARS as u32 + part as u32 * 16 + bit));
                chars.extend(step_chars(-1));
            }
        }
        self.parts.push(glyphs(chars, rgb));
        self.x += width;
    }

    /// A band whose colour follows `rgb`, asked for each step of 16 pixels.
    fn band(&mut self, part: Part, width: i32, rgb: impl Fn(f32) -> u32) {
        const STEP: i32 = 16;
        let mut done = 0;
        while done < width {
            let step = STEP.min(width - done);
            self.fill(part, step, rgb((done as f32 + step as f32 / 2.0) / width as f32));
            done += step;
        }
    }

    fn icon(&mut self, glyph: u32, width: i32) {
        self.parts
            .push(glyphs(char::from_u32(ICONS + glyph).into_iter().collect(), 0xFFFFFF));
        self.x += width + 1;
    }

    fn write(&mut self, text: Text, width: i32) {
        self.parts.push(text);
        self.x += width;
    }

    fn finish(self) -> Text {
        self.parts.into_iter().fold(Text::literal(""), Text::append)
    }
}

// ---------------------------------------------------------------------------------------------
// Cards
// ---------------------------------------------------------------------------------------------

struct Card {
    kind: ChatCardKind,
    lines: Vec<Text>,
    /// The click and hover of the whole card.
    click: Option<TextClick>,
    hover: Option<TextHover>,
}

/// `style` with what it leaves unset taken from the component `above`.
fn inherited(mut style: TextStyle, above: &TextStyle) -> TextStyle {
    fn fill<T: Clone>(own: &mut Option<T>, above: &Option<T>) {
        if own.is_none() {
            own.clone_from(above);
        }
    }
    fill(&mut style.color, &above.color);
    fill(&mut style.shadow_color, &above.shadow_color);
    fill(&mut style.bold, &above.bold);
    fill(&mut style.italic, &above.italic);
    fill(&mut style.underlined, &above.underlined);
    fill(&mut style.strikethrough, &above.strikethrough);
    fill(&mut style.obfuscated, &above.obfuscated);
    fill(&mut style.click, &above.click);
    fill(&mut style.hover, &above.hover);
    fill(&mut style.insertion, &above.insertion);
    fill(&mut style.font, &above.font);
    style
}

/// The pieces of `message` one after the other, each with everything it inherits. The game moves
/// a styled container one level down when the line arrives, so nesting says nothing here.
fn runs(message: &Text) -> Vec<Text> {
    fn walk(text: &Text, above: &TextStyle, out: &mut Vec<Text>) {
        let style = inherited(text.style.clone(), above);
        if text.content != TextContent::Literal(String::new()) {
            let mut run = Text::new(text.content.clone());
            run.style = style.clone();
            out.push(run);
        }
        for child in &text.children {
            walk(child, &style, out);
        }
    }
    let mut out = Vec::new();
    walk(message, &TextStyle::default(), &mut out);
    out
}

/// The card the server marked in `message`, or `None` for an ordinary line.
fn read_card(message: &Text) -> Option<Card> {
    let mut runs = runs(message);
    let first = &runs.first()?.style;
    let kind = ChatCardKind::from_marker(first.insertion.as_deref()?)?;
    // Only a click on the whole card reaches its heading.
    let (click, hover) = (first.click.clone(), first.hover.clone());
    for run in &mut runs {
        // The marker has done its work: a shift-click must not type it.
        if run.style.insertion.as_deref().is_some_and(|i| i.starts_with(CHAT_CARD_MARKER)) {
            run.style.insertion = None;
        }
    }
    let lines = runs
        .split(|run| run.content == TextContent::Literal("\n".into()))
        .map(|line| line.iter().cloned().fold(Text::literal(""), Text::append))
        .collect();
    Some(Card { kind, lines, click, hover })
}

impl Card {
    /// Where the card starts: against the grey bar the chat puts beside the game's own lines.
    const LEFT: i32 = -2;
    const BAR: i32 = 2;
    const ICON: i32 = 16;
    const SMALL_ICON: i32 = 9;
    const PADDING: i32 = 6;
    /// Two cards in a row line up when their texts are short.
    const MIN_WIDTH: i32 = 170;

    fn draw(&self, ruler: &dyn Ruler, wrap: i32) -> Option<Text> {
        let compact = self.lines.len() == 1;
        let icon = if compact { Self::SMALL_ICON } else { Self::ICON };
        let text_at = Self::LEFT + Self::BAR + 4 + icon + 4;
        // The chat breaks a line whose pen ever passes its width, and the box is drawn first.
        let right_most = wrap - 2;
        let room = right_most - Self::PADDING - text_at;
        if room < 60 {
            return None;
        }
        let mut rows: Vec<(Text, i32)> = Vec::new();
        for line in &self.lines {
            for row in ruler.split(line, room)? {
                let width = ruler.width(&row)?;
                rows.push((row, width));
            }
        }
        let widest = rows.iter().map(|&(_, width)| width).max()?;
        let floor = if compact { 0 } else { Self::MIN_WIDTH + Self::LEFT };
        let right = (text_at + widest + Self::PADDING).max(floor).min(right_most);

        let (near, far) = (self.kind.accent(), self.kind.accent_far());
        let accent = |along: f32| chat_mix(near, far, along);
        // Dark enough for white words when the game behind is a bright floor.
        let back = |along: f32| chat_mix(accent(along), 0x000000, 0.35 + along * 0.25);
        // Darker than the heading, which touches it and has the same colour.
        let edge = |along: f32| chat_mix(accent(along), 0x000000, 0.45);
        let count = rows.len();
        let mut out = Text::literal("");
        out.style.click = self.click.clone();
        out.style.hover = self.hover.clone();
        for (at, (row, width)) in rows.into_iter().enumerate() {
            let mut pen = Pen::default();
            let inner = Self::LEFT + Self::BAR;
            pen.go(inner);
            pen.band(Part::Fill, right - inner, back);
            for (here, part) in [(at == 0, Part::TopEdge), (at + 1 == count, Part::BottomEdge)] {
                if here {
                    pen.go(inner);
                    pen.band(part, right - inner, edge);
                }
            }
            pen.go(Self::LEFT);
            pen.fill(Part::Solid, Self::BAR, near);
            if let Some(glyph) = self.icon_glyph(at, count) {
                pen.go(inner + 4);
                pen.icon(glyph, icon);
            }
            pen.go(text_at);
            pen.write(row, width);
            if at > 0 {
                out = out.append(Text::literal("\n"));
            }
            out = out.append(pen.finish());
        }
        Some(out)
    }

    /// The strip of the icon on row `at` of `count`: the picture spans the first two or three rows.
    fn icon_glyph(&self, at: usize, count: usize) -> Option<u32> {
        let kind = ChatCardKind::ALL.iter().position(|&kind| kind == self.kind)? as u32 * 16;
        let at = at as u32;
        match count {
            1 if self.lines.len() == 1 => Some(kind + 8),
            // A one-line card too long for its line keeps the small icon on the first.
            _ if self.lines.len() == 1 => (at == 0).then_some(kind + 8),
            2 => Some(kind + at),
            _ => (at < 3).then_some(kind + 2 + at),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Lines
// ---------------------------------------------------------------------------------------------

/// The colour of a `[tag]`, by its first word.
fn tag_color(label: &str) -> u32 {
    let word = label.split([' ', '·']).next().unwrap_or(label);
    match word {
        "Minefactory" => ChatCardKind::Notice.accent(),
        "Succès" | "Île" => ChatCardKind::Success.accent(),
        "Trade" => 0xFFD166,
        "Visite" => 0x6FD3FF,
        "TPA" => 0x9BB0FF,
        "MP" => 0xF29BFF,
        "Co-op" | "Recovery" | "Progression" => 0x4FE0C6,
        "Social" | "En" | "Equipe" | "Communauté" => 0x9FC8FF,
        "Couleurs" => 0xFF9AD5,
        "PvP" | "Sécurité" | "Modération" | "Signalement" => 0xFF7D73,
        "Wilds" => 0xC9A5FF,
        "Admin" | "Staff" | "StaffChat" | "InvSee" | "Unstuck" => 0xFFA98A,
        _ => CHAT_TEXT_SOFT,
    }
}

fn is_plain(style: &TextStyle) -> bool {
    *style == TextStyle::default()
}

/// `[Label] rest` in one bare piece of text.
fn split_tag(text: &str) -> Option<(&str, &str)> {
    let (label, rest) = text.strip_prefix('[')?.split_once("] ")?;
    // A bracket around a whole sentence is not a tag.
    (!label.is_empty() && label.chars().count() <= 40 && !label.contains('[')).then_some((label, rest))
}

/// `[Trade] …` with its label on a coloured tag. What follows keeps the colours it came with.
fn tagged_line(message: &Text, ruler: &dyn Ruler, fr: bool) -> Option<Text> {
    if !is_plain(&message.style) {
        return None;
    }
    let TextContent::Literal(own) = &message.content else {
        return None;
    };
    let (label, rest, after) = if message.children.is_empty() {
        let (label, rest) = split_tag(own)?;
        (label, rest, &message.children[..])
    } else {
        let (first, after) = message.children.split_first()?;
        let TextContent::Literal(text) = &first.content else {
            return None;
        };
        if !own.is_empty() || !is_plain(&first.style) || !first.children.is_empty() {
            return None;
        }
        let (label, rest) = split_tag(text)?;
        (label, rest, after)
    };
    let color = tag_color(label);
    let words = colored(label, chat_mix(color, 0xFFFFFF, 0.25));
    let width = ruler.width(&words)?;
    let mut pen = Pen::default();
    let box_width = width + 5;
    pen.parts.push(glyphs(TAG_ENDS[0].to_string(), color));
    pen.x = 2;
    pen.go(1);
    pen.fill(Part::Tag, box_width, color);
    pen.parts.push(glyphs(TAG_ENDS[1].to_string(), color));
    pen.x += 2;
    let end = pen.x - 1;
    pen.go(4);
    pen.write(words, width);
    pen.go(end + 4);
    let line = highlighted(rest, fr).into_iter().fold(pen.finish(), Text::append);
    Some(after.iter().cloned().fold(line, Text::append))
}

/// A line without a tag that names a command, or a `=== heading ===`.
fn bare_line(message: &Text, fr: bool) -> Option<Text> {
    let TextContent::Literal(text) = &message.content else {
        return None;
    };
    if !message.children.is_empty() || !is_plain(&message.style) {
        return None;
    }
    if let Some(title) = text.strip_prefix("=== ").and_then(|t| t.strip_suffix(" ===")) {
        let mut heading = colored(title, ChatCardKind::Notice.accent());
        heading.style.bold = Some(true);
        return Some(heading);
    }
    let pieces = highlighted(text, fr);
    (pieces.len() > 1).then(|| pieces.into_iter().fold(Text::literal(""), Text::append))
}

/// Words that belong to the command before them.
const SUBCOMMANDS: [&str; 11] = [
    "accept", "deny", "cancel", "kick", "public", "private", "on", "off", "mode", "recovery", "edit_override",
];
/// Commands followed by a name or a code when the line answers a request…
const NAMING: [&str; 5] = ["/tpaccept", "/tpdeny", "/visit accept", "/visit deny", "/coop_join"];
/// … unless the sentence goes on.
const SENTENCE: [&str; 8] = ["ou", "et", "pour", "puis", "requis", "est", "afin", "avant"];

/// The command at the start of `text`: what to type, and the bytes it covers.
fn command_at(text: &str) -> Option<(String, usize)> {
    let is_root = |c: char| c.is_ascii_lowercase() || c == '_';
    let root = text.strip_prefix('/')?;
    let len = root.find(|c| !is_root(c)).unwrap_or(root.len());
    if len == 0 {
        return None;
    }
    let mut end = 1 + len;
    while let Some(rest) = text[end..].strip_prefix(' ') {
        let len = rest
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-')))
            .unwrap_or(rest.len());
        let word = &rest[..len];
        let named = NAMING.contains(&&text[..end]) && !SENTENCE.contains(&word);
        let number = !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit());
        if word.is_empty() || !(SUBCOMMANDS.contains(&word) || named || number) {
            break;
        }
        end += 1 + len;
    }
    let mut typed = text[..end].to_owned();
    if text[end..].starts_with(" <") {
        typed.push(' ');
    }
    Some((typed, end))
}

/// A key such as `[N]` at the start of `text`, and the bytes it covers.
fn key_at(text: &str) -> Option<usize> {
    let key = text.strip_prefix('[')?.split_once(']')?.0;
    ((1..=3).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        .then_some(key.len() + 2)
}

/// A sentence with its commands clickable and its keys coloured.
fn highlighted(text: &str, fr: bool) -> Vec<Text> {
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut at = 0;
    let hover_tip = if fr { "Cliquer pour l'écrire" } else { "Click to insert" };
    while let Some(c) = text[at..].chars().next() {
        let starts_word = text[..at].chars().next_back().is_none_or(|p| matches!(p, ' ' | '(' | '`' | '·' | '|'));
        let found = if !starts_word {
            None
        } else if let Some((typed, len)) = command_at(&text[at..]) {
            let mut command = colored(&text[at..at + len], CHAT_ACTION);
            command.style.hover = Some(TextHover::Text(Box::new(colored(hover_tip, CHAT_TEXT_SOFT))));
            command.style.click = Some(TextClick::SuggestCommand(typed));
            Some((command, len))
        } else {
            key_at(&text[at..]).map(|len| (colored(&text[at..at + len], CHAT_ACTION), len))
        };
        match found {
            Some((piece, len)) => {
                if !plain.is_empty() {
                    pieces.push(colored(std::mem::take(&mut plain), CHAT_TEXT));
                }
                pieces.push(piece);
                at += len;
            }
            None => {
                plain.push(c);
                at += c.len_utf8();
            }
        }
    }
    if !plain.is_empty() {
        pieces.push(colored(plain, CHAT_TEXT));
    }
    pieces
}

/// `<Nom> message` as `Nom » message`, both with the colours they came with.
fn player_line(message: &Text) -> Option<Text> {
    let TextContent::Translatable { key, arguments, .. } = &message.content else {
        return None;
    };
    let [name, said] = &arguments[..] else {
        return None;
    };
    if key != "chat.type.text" {
        return None;
    }
    let mut line = Text::literal("")
        .append(name.clone())
        .append(colored(" » ", CHAT_TEXT_DIM))
        .append(said.clone());
    line.style = message.style.clone();
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Six pixels a letter, and the chat font's own characters as `chat_font.py` measures them.
    struct SixPixels;

    fn advance(c: char) -> i32 {
        match c as u32 {
            code @ 0xE000..=0xE009 => 1 << (code - 0xE000),
            code @ 0xE010..=0xE019 => -(1 << (code - 0xE010)),
            code @ 0xE100..=0xE146 => (1 << (code & 15)) + 1,
            0xE1F0 | 0xE1F1 => 2,
            code @ 0xE200..=0xE268 if code & 15 == 8 => 10,
            0xE200..=0xE264 => 17,
            code => {
                assert!(!(0xE000..0xF900).contains(&code), "U+{code:X} is not in the font");
                6
            }
        }
    }

    impl Ruler for SixPixels {
        fn width(&self, text: &Text) -> Option<i32> {
            Some(text.plain().chars().map(advance).sum())
        }

        fn split(&self, text: &Text, width: i32) -> Option<Vec<Text>> {
            let mut rows = vec![String::new()];
            for word in text.plain().split(' ') {
                let row = rows.last_mut().unwrap();
                if row.is_empty() {
                    row.push_str(word);
                } else if ((row.chars().count() + 1 + word.chars().count()) * 6) as i32 <= width {
                    row.push(' ');
                    row.push_str(word);
                } else {
                    rows.push(word.to_owned());
                }
            }
            Some(rows.into_iter().map(Text::literal).collect())
        }
    }

    /// Where the pen goes at most, and the ink of the box and of the letters, on one drawn line.
    fn trace(line: &str) -> (i32, [i32; 2], [i32; 2]) {
        let (mut x, mut furthest) = (0, 0);
        let (mut boxed, mut letters) = ([i32::MAX, i32::MIN], [i32::MAX, i32::MIN]);
        for c in line.chars() {
            let ink = match c as u32 {
                0xE000..=0xE019 => None,
                0xE100..=0xE1F1 => Some(&mut boxed),
                _ => Some(&mut letters),
            };
            if let Some(ink) = ink {
                *ink = [ink[0].min(x), ink[1].max(x + advance(c) - 1)];
            }
            x += advance(c);
            furthest = furthest.max(x);
        }
        (furthest, boxed, letters)
    }

    fn card(kind: ChatCardKind, lines: &[&str]) -> Text {
        let mut heading = Text::literal(lines[0]);
        heading.style.insertion = Some(kind.marker());
        lines[1..].iter().fold(Text::literal("").append(heading), |out, line| {
            out.append(Text::literal("\n")).append(Text::literal(*line))
        })
    }

    #[test]
    fn a_card_holds_its_words_at_every_chat_width() {
        let long = "Livrer la Star Forge avec tout ce que demande le Core du dernier palier";
        for wrap in [120, 180, 240, 320, 640] {
            for lines in [&["Redémarrage dans 5 s"][..], &["Succès débloqué par Joss", "Titre"], &["Défi", long]] {
                let drawn = read_card(&card(ChatCardKind::Goal, lines)).unwrap().draw(&SixPixels, wrap).unwrap();
                let text = drawn.plain();
                let rows: Vec<_> = text.split('\n').map(trace).collect();
                let boxes: Vec<_> = rows.iter().map(|&(_, boxed, _)| boxed).collect();
                assert!(boxes.windows(2).all(|two| two[0] == two[1]), "{wrap}: {boxes:?}");
                for (furthest, boxed, letters) in rows {
                    assert!(furthest <= wrap, "{wrap}: the chat would break the line at {furthest}");
                    assert_eq!(boxed[0], Card::LEFT);
                    assert!(letters[0] > boxed[0] && letters[1] < boxed[1], "{wrap}: {letters:?} in {boxed:?}");
                }
            }
        }
    }

    /// A line as the game hands it over: each piece takes the style it inherits, and a styled
    /// container becomes the first child of a bare one (`component::to_text`, `Text::push`).
    fn received(text: &Text) -> Text {
        fn rebuild(text: &Text, above: &TextStyle) -> Text {
            let style = inherited(text.style.clone(), above);
            let mut own = Text::new(text.content.clone());
            own.style = style.clone();
            if text.children.is_empty() {
                return own;
            }
            let base = if is_plain(&style) { own } else { Text::literal("").append(own) };
            text.children.iter().map(|child| rebuild(child, &style)).fold(base, Text::append)
        }
        rebuild(text, &TextStyle::default())
    }

    #[test]
    fn a_card_is_read_however_the_game_nests_it() {
        let marker = Some(ChatCardKind::Success.marker());
        let mut heading = Text::literal("")
            .append(colored("Succès", 0x7CE38B))
            .append(colored(" débloqué par ", CHAT_TEXT_SOFT))
            .append(Text::literal("Joss"));
        heading.style.insertion = marker;
        let title = Text::literal("").append(Text::literal("Titre")).append(Text::literal(" — détail"));
        let mut sent = Text::literal("").append(heading).append(Text::literal("\n")).append(title);
        for click in [None, Some(TextClick::RunCommand("/patchnotes".into()))] {
            sent.style.click = click.clone();
            for message in [sent.clone(), received(&sent)] {
                let card = read_card(&message).expect("a card");
                assert!(card.kind == ChatCardKind::Success);
                let lines: Vec<_> = card.lines.iter().map(Text::plain).collect();
                assert_eq!(lines, ["Succès débloqué par Joss", "Titre — détail"]);
                assert_eq!(card.lines[0].children[0].style.color, colored("", 0x7CE38B).style.color);
                assert_eq!(card.click, click);
            }
        }
        // The shape itself: without it the test above proves nothing.
        sent.style.click = None;
        assert!(received(&sent).children[0].style.insertion.is_none());
    }

    #[test]
    fn a_chat_too_narrow_for_a_card_keeps_the_words() {
        assert!(read_card(&card(ChatCardKind::Update, &["Mise à jour"])).unwrap().draw(&SixPixels, 60).is_none());
    }

    #[test]
    fn a_card_keeps_its_click_and_loses_its_marker() {
        fn markers(text: &Text) -> usize {
            usize::from(text.style.insertion.is_some()) + text.children.iter().map(markers).sum::<usize>()
        }
        let mut message = card(ChatCardKind::Update, &["Nouveautés", "Le chat en couleurs"]);
        message.style.click = Some(TextClick::RunCommand("/patchnotes".into()));
        let drawn = read_card(&message).unwrap().draw(&SixPixels, 320).unwrap();
        assert_eq!(drawn.style.click, message.style.click);
        assert_eq!(markers(&drawn), 0);
        assert!(read_card(&Text::literal("[Trade] ok")).is_none());
    }

    #[test]
    fn a_tag_goes_under_its_label_only() {
        let line = tagged_line(&Text::literal("[Trade] Tapez /trade_accept ou /trade_cancel (60s)"), &SixPixels, true).unwrap();
        let text = line.plain();
        let start = text.find("Tapez").unwrap();
        let (_, boxed, letters) = trace(&text[..start]);
        assert_eq!(boxed[0], 0);
        assert!(letters[0] > boxed[0] && letters[1] < boxed[1], "{letters:?} in {boxed:?}");
        let before: i32 = text[..start].chars().map(advance).sum();
        assert!(before > boxed[1], "the sentence starts after the tag");
        assert!(text.ends_with("Tapez /trade_accept ou /trade_cancel (60s)"));
    }

    #[test]
    fn a_tag_keeps_the_colours_after_it_and_only_bare_brackets_make_one() {
        let said = colored("coucou", 0x55DFFF);
        let whisper = Text::literal("").append(Text::literal("[MP de Joss] ")).append(said.clone());
        let line = tagged_line(&whisper, &SixPixels, true).unwrap();
        assert_eq!(line.children.last(), Some(&said));

        let own = colored("[Trade] peint par quelqu'un", 0xFF0000);
        assert!(tagged_line(&own, &SixPixels, true).is_none());
        for text in ["bonjour", "[N", "[]", "[N]ouveau", "a [Trade] b"] {
            assert!(tagged_line(&Text::literal(text), &SixPixels, true).is_none(), "{text}");
        }
    }

    fn commands(text: &str) -> Vec<String> {
        highlighted(text, true)
            .into_iter()
            .filter_map(|piece| match piece.style.click {
                Some(TextClick::SuggestCommand(command)) => Some(command),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn commands_in_a_sentence_are_clickable_whole() {
        assert_eq!(
            commands("Joss souhaite visiter Île (lecture seule) ! Tapez /visit accept Joss ou /visit deny Joss (60s)."),
            ["/visit accept Joss", "/visit deny Joss"]
        );
        assert_eq!(commands("(expire dans 60s · /visit cancel pour annuler)"), ["/visit cancel"]);
        assert_eq!(commands("Tapez /help 2 pour la page suivante."), ["/help 2"]);
        assert_eq!(commands("Usage : /msg <joueur> <message>"), ["/msg "]);
        assert_eq!(commands("Demandes activées (/visit accept requis)."), ["/visit accept"]);
        assert_eq!(commands("(/home · /hub · /wilds)"), ["/home", "/hub", "/wilds"]);
        assert_eq!(commands("5/min, et/ou, https://play.minefactory.fr/wiki, /"), Vec::<String>::new());
        let en = highlighted("Type /home now", false);
        let cmd = en.iter().find(|t| t.plain() == "/home").unwrap();
        match &cmd.style.hover {
            Some(TextHover::Text(h)) => assert_eq!(h.plain(), "Click to insert"),
            other => panic!("expected EN hover tooltip, got {other:?}"),
        }
    }

    #[test]
    fn styling_a_sentence_never_changes_its_words() {
        for text in ["touche [L] pour ouvrir", "", "é/à [ [N] /", "Tapez /tpaccept Zoé_9 ou /tpdeny Zoé_9 (60s)."] {
            assert_eq!(highlighted(text, true).iter().map(Text::plain).collect::<String>(), text);
        }
        assert!(bare_line(&Text::literal("Vous dormez."), true).is_none());
        assert_eq!(bare_line(&Text::literal("=== Aide — Page 1/3 ==="), true).unwrap().plain(), "Aide — Page 1/3");
    }

    #[test]
    fn a_player_line_shows_name_then_message() {
        let mut name = colored("Joss", 0xFF8A1F);
        name.style.click = Some(TextClick::SuggestCommand("/tell Joss ".into()));
        let line = Text::translate("chat.type.text", vec![name.clone(), Text::literal("salut")]);
        let shown = player_line(&line).unwrap();
        assert_eq!(shown.plain(), "Joss » salut");
        assert_eq!(shown.children[0], name);
        assert!(player_line(&Text::translate("chat.type.emote", vec![name, Text::literal("salut")])).is_none());
    }

    /// The characters used here are the ones the content pack ships.
    #[test]
    fn the_font_has_every_character() {
        let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let font = "baf2-mod/project/assets/baf2/font/chat.json";
        let Some(source) = crate_dir.ancestors().find_map(|dir| std::fs::read_to_string(dir.join(font)).ok()) else {
            return;
        };
        let font: serde_json::Value = serde_json::from_str(&source).unwrap();
        let mut known: std::collections::HashMap<char, Option<i64>> = Default::default();
        for provider in font["providers"].as_array().unwrap() {
            if let Some(advances) = provider["advances"].as_object() {
                known.extend(advances.iter().map(|(c, px)| (c.chars().next().unwrap(), px.as_i64())));
            }
            for row in provider["chars"].as_array().into_iter().flatten() {
                known.extend(row.as_str().unwrap().chars().map(|c| (c, None)));
            }
        }
        let mut used = String::new();
        for kind in ChatCardKind::ALL {
            for lines in [&["Un"][..], &["Un", "Deux"], &["Un", "Deux", "Trois"]] {
                used.push_str(&read_card(&card(kind, lines)).unwrap().draw(&SixPixels, 320).unwrap().plain());
            }
        }
        used.push_str(&tagged_line(&Text::literal("[Trade] ok"), &SixPixels, true).unwrap().plain());
        used.extend(step_chars(1023).chain(step_chars(-1023)));
        for c in used.chars().filter(|c| ('\u{E000}'..'\u{F900}').contains(c)) {
            let px = known.get(&c).unwrap_or_else(|| panic!("U+{:X} is not in the font", c as u32));
            assert!(px.is_none_or(|px| px == i64::from(advance(c))), "U+{:X}", c as u32);
        }
    }
}
