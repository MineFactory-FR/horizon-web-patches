//! Chat cards and shared chat colours (`docs/CHAT.md`).
//!
//! The server sends a card as an ordinary coloured component: one child per line, separated by
//! line breaks, the first line carrying [`ChatCardKind::marker`] in its style. A client that knows
//! the marker redraws the lines in a box with an icon; any other client reads the coloured text.

/// Prefix of the marker a card's first line carries (`TextStyle::insertion`).
pub const CHAT_CARD_MARKER: &str = "baf2:card/";

/// The game's font for chat boxes, icons and pixel offsets (`assets/baf2/font/chat.json`,
/// drawn by `baf2-mod/chat_font.py`).
pub const CHAT_FONT: &str = "baf2:chat";

/// The registry name of the chat type player messages use.
pub const PLAYER_CHAT_TYPE: &str = "minecraft:chat";

/// Neutral text colours of the chat, from the strongest to the faintest.
pub const CHAT_TEXT: u32 = 0xF2F4F8;
pub const CHAT_TEXT_SOFT: u32 = 0xC3CAD6;
pub const CHAT_TEXT_DIM: u32 = 0x8D97A8;
/// A command or a key the player can use.
pub const CHAT_ACTION: u32 = 0xFFD75E;

/// What a card announces; it sets the card's icon and colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatCardKind {
    /// An ordinary achievement.
    Success,
    /// An achievement that marks a stage.
    Goal,
    /// The hardest achievements.
    Challenge,
    /// The server is about to restart.
    Restart,
    /// Something players must react to now.
    Urgent,
    /// A new version, or its patch note.
    Update,
    /// Any other announcement from the server.
    Notice,
}

impl ChatCardKind {
    /// In the order of the icons in the chat font.
    pub const ALL: [Self; 7] = [
        Self::Success,
        Self::Goal,
        Self::Challenge,
        Self::Restart,
        Self::Urgent,
        Self::Update,
        Self::Notice,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Goal => "goal",
            Self::Challenge => "challenge",
            Self::Restart => "restart",
            Self::Urgent => "urgent",
            Self::Update => "update",
            Self::Notice => "notice",
        }
    }

    /// The colour of the card's border and heading.
    pub const fn accent(self) -> u32 {
        match self {
            Self::Success => 0x7BE36A,
            Self::Goal => 0x5CC8FF,
            Self::Challenge => 0xD08BFF,
            Self::Restart => 0xFFB13D,
            Self::Urgent => 0xFF6259,
            Self::Update => 0x4FE0C6,
            Self::Notice => 0xFF9A4D,
        }
    }

    /// The colour the card's background turns to on its right side.
    pub const fn accent_far(self) -> u32 {
        match self {
            Self::Success => 0x1F8F6B,
            Self::Goal => 0x4A5CE0,
            Self::Challenge => 0xE0478F,
            Self::Restart => 0xD9482B,
            Self::Urgent => 0x8E1F4F,
            Self::Update => 0x2C7BE0,
            Self::Notice => 0xB8443A,
        }
    }

    pub fn marker(self) -> String {
        format!("{CHAT_CARD_MARKER}{}", self.id())
    }

    pub fn from_marker(marker: &str) -> Option<Self> {
        let id = marker.strip_prefix(CHAT_CARD_MARKER)?;
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }
}

/// `0xRRGGBB` as a component colour.
pub fn chat_hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

/// The colour `t` of the way from `a` to `b` (0 to 1).
pub fn chat_mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    [16u32, 8, 0].into_iter().fold(0, |out, shift| {
        let (from, to) = ((a >> shift & 0xFF) as f32, (b >> shift & 0xFF) as f32);
        out | ((from + (to - from) * t).round() as u32) << shift
    })
}

/// The relative luminance of a colour (WCAG), 0 for black and 1 for white.
fn luminance(rgb: u32) -> f32 {
    let channel = |shift: u32| {
        let c = (rgb >> shift & 0xFF) as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// The darkest a chat colour may be: 4 to 1 against the black behind the chat.
const MIN_LUMINANCE: f32 = 0.15;

/// `rgb` as it is when it reads on the chat's dark background, otherwise lightened just enough.
pub fn chat_readable(rgb: u32) -> u32 {
    (0..=32)
        .map(|step| chat_mix(rgb, 0xFFFFFF, step as f32 / 32.0))
        .find(|&c| luminance(c) >= MIN_LUMINANCE)
        .unwrap_or(0xFFFFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cards_marker_names_its_kind() {
        for kind in ChatCardKind::ALL {
            assert_eq!(ChatCardKind::from_marker(&kind.marker()), Some(kind));
        }
        assert_eq!(ChatCardKind::from_marker("baf2:card/unknown"), None);
        assert_eq!(ChatCardKind::from_marker("Steve"), None);
    }

    #[test]
    fn dark_colours_are_lightened_until_they_read_and_others_stay() {
        for dark in [0x000000, 0x0000AA, 0xAA0000, 0x101020] {
            let shown = chat_readable(dark);
            assert_ne!(shown, dark);
            assert!(luminance(shown) >= MIN_LUMINANCE, "{shown:06X}");
        }
        // The hue survives: a dark blue stays blue.
        let blue = chat_readable(0x0000AA);
        assert!(blue & 0xFF > (blue >> 16 & 0xFF) + 40);
        for bright in [0xFF5555, 0xFFAA00, 0x55FF55, 0xFFFFFF] {
            assert_eq!(chat_readable(bright), bright);
        }
    }

    #[test]
    fn mixing_reaches_both_ends() {
        assert_eq!(chat_mix(0x102030, 0xF0E0D0, 0.0), 0x102030);
        assert_eq!(chat_mix(0x102030, 0xF0E0D0, 1.0), 0xF0E0D0);
        assert_eq!(chat_mix(0x000000, 0xFFFFFF, 0.5), 0x808080);
        assert_eq!(chat_hex(0x00FF7F), "#00FF7F");
    }

    #[test]
    fn headings_read_on_the_chat_background() {
        for kind in ChatCardKind::ALL {
            assert_eq!(chat_readable(kind.accent()), kind.accent(), "{}", kind.id());
        }
    }
}
