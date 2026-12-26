//! Multi-island profiles, 3-mode visitor access, customizable emblems, and on-demand `(B)` Hub
//! snapshot contracts (`ADR-0021`).

use serde::{Deserialize, Serialize};

/// Maximum owned islands for a registered permanent account (`ADR-0021`, 0% P2W).
pub const MAX_OWNED_ISLANDS_ACCOUNT: u8 = 3;
/// Maximum joined Co-op islands for a registered permanent account (`ADR-0021`).
pub const MAX_COOP_ISLANDS_ACCOUNT: u8 = 3;
/// Maximum total islands (owned or co-op) for an unlinked Guest session (`ADR-0021`).
pub const MAX_ISLANDS_GUEST: u8 = 1;
/// Anti-spam cooldown between player-initiated island deletes or resets (`1 hour`).
pub const ISLAND_DELETE_COOLDOWN_SECS: i64 = 3600;
/// Maximum display length for an island custom name.
pub const ISLAND_NAME_MAX_CHARS: usize = 32;
/// Maximum display length for an optional island tagline / short description.
pub const ISLAND_TAGLINE_MAX_CHARS: usize = 64;
/// Default native item emblem for newly created islands.
pub const DEFAULT_ISLAND_ICON_ITEM: &str = "baf2:homestead_core";

/// Curated list of native Minefactory / vanilla item emblems selectable per island (`(item_id, fr, en)`).
pub const ISLAND_ICON_PRESETS: &[(&str, &str, &str)] = &[
    ("baf2:homestead_core", "Cœur", "Core"),
    ("baf2:burner_drill", "Foreuse", "Drill"),
    ("baf2:smelter", "Fonderie", "Smelter"),
    ("baf2:solar_panel", "Solaire", "Solar"),
    ("baf2:voltite_cell", "Voltite", "Voltite"),
    ("baf2:reactor_frame", "Réacteur", "Reactor"),
    ("baf2:star_forge", "Forge", "Forge"),
    ("baf2:collider", "Collision.", "Collider"),
    ("baf2:storage_silo", "Silo", "Silo"),
    ("baf2:comet_shard", "Comète", "Comet"),
    ("baf2:nova_matter", "Nova", "Nova"),
    ("minecraft:oak_sapling", "Nature", "Nature"),
];

/// Validates `raw` against [`ISLAND_ICON_PRESETS`], falling back to [`DEFAULT_ISLAND_ICON_ITEM`].
pub fn sanitize_island_icon(raw: &str) -> &'static str {
    let trimmed = raw.trim();
    ISLAND_ICON_PRESETS
        .iter()
        .find(|&&(id, _, _)| id == trimmed)
        .map_or(DEFAULT_ISLAND_ICON_ITEM, |&(id, _, _)| id)
}

/// Sanitizes an optional island tagline (strips control/formatting chars, trims, caps at 64 chars).
pub fn sanitize_island_tagline(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| !c.is_control() && c != '§')
        .collect();
    cleaned
        .trim()
        .chars()
        .take(ISLAND_TAGLINE_MAX_CHARS)
        .collect()
}

/// Sanitizes an island display name (strips control/formatting chars, trims, caps at 32 chars).
pub fn sanitize_island_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| !c.is_control() && c != '§')
        .collect();
    cleaned
        .trim()
        .chars()
        .take(ISLAND_NAME_MAX_CHARS)
        .collect()
}

/// Three explicit visitor privacy levels per island (`ADR-0021` D3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandAccessMode {
    /// No non-member visitors allowed (Co-op and Staff only).
    Private,
    /// Consent-only visits via `/visit` approval (`ADR-0012` default).
    #[default]
    Request,
    /// Owner opt-in read-only open doors while the island is online/active (`docs/WORLDS.md` §5.2).
    Open,
}

impl IslandAccessMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Request => "request",
            Self::Open => "open",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "private" | "prive" | "privée" | "privee" | "off" | "closed" => Some(Self::Private),
            "request" | "ask" | "demande" | "public" | "on" => Some(Self::Request),
            "open" | "ouverte" | "ouvert" | "portes_ouvertes" | "direct" => Some(Self::Open),
            _ => None,
        }
    }

    /// Reconstructs the mode cleanly from legacy `allow_visitors` + additive `access_mode` column.
    pub fn from_db(access_mode: Option<&str>, allow_visitors: bool) -> Self {
        match access_mode.and_then(Self::parse_str) {
            Some(m) => m,
            None => {
                if allow_visitors {
                    Self::Request
                } else {
                    Self::Private
                }
            }
        }
    }

    pub const fn allows_visitors(self) -> bool {
        !matches!(self, Self::Private)
    }

    pub const fn allows_direct_visit(self) -> bool {
        matches!(self, Self::Open)
    }

    pub const fn label(self, fr: bool) -> &'static str {
        match (self, fr) {
            (Self::Private, true) => "Privée",
            (Self::Private, false) => "Private",
            (Self::Request, true) => "Sur demande",
            (Self::Request, false) => "On Request",
            (Self::Open, true) => "Portes ouvertes",
            (Self::Open, false) => "Open Doors",
        }
    }
}

/// Summary card of one owned or Co-op island profile inside the `(B)` console.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IslandProfileCard {
    pub island_id: String,
    pub name: String,
    #[serde(default = "default_icon")]
    pub icon_item: String,
    #[serde(default)]
    pub tagline: String,
    pub owner_uuid: String,
    pub owner_name: String,
    pub is_owner: bool,
    pub is_active: bool,
    pub loaded: bool,
    #[serde(default)]
    pub access_mode: IslandAccessMode,
    pub core_tier: u32,
    pub island_size: u32,
    pub power: f64,
    pub power_cap: f64,
    pub power_net: f64,
    pub machines: u32,
    pub belts: u32,
    pub member_count: u8,
    pub online_members: u8,
    pub last_active_at: i64,
}

fn default_icon() -> String {
    DEFAULT_ISLAND_ICON_ITEM.to_owned()
}

/// Team member row shared between `(B) Équipe & Accès` and `(V) Staff → Îles Détail`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandMemberView {
    pub uuid: String,
    pub name: String,
    pub is_owner: bool,
    pub online: bool,
}

/// Active Co-op invite code row visible to the island owner inside `(B)`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandInviteCodeView {
    pub code: String,
    pub uses_count: u32,
    pub max_uses: u32,
    pub expires_in_secs: u64,
}

/// Live non-member visitor currently standing on the player's active island.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandVisitorView {
    pub name: String,
    pub uuid: String,
}

/// Incoming `/visit`, `/tpa`, or `/tpahere` request actionable in 1 click inside `(B)`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSocialRequestView {
    /// `"visit" | "tpa" | "tpahere"`
    pub kind: String,
    pub requester_name: String,
    pub expires_in_secs: u64,
}

/// Online player row shown in `(B) Voyages` (strictly filtered against Staff Vanish `DA-16`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlinePlayerTravelView {
    pub name: String,
    pub map_label: String,
    pub island_id: String,
    pub island_name: String,
    #[serde(default = "default_icon")]
    pub island_icon: String,
    pub island_tier: u32,
    #[serde(default)]
    pub access_mode: IslandAccessMode,
    pub island_loaded: bool,
    pub is_self: bool,
}

/// Top-10 industrial island row shown in `(B) Voyages`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderboardIslandView {
    pub rank: u8,
    pub island_id: String,
    pub name: String,
    #[serde(default = "default_icon")]
    pub icon_item: String,
    #[serde(default)]
    pub tagline: String,
    pub owner_name: String,
    pub core_tier: u32,
    pub star_forge_deliveries: u32,
    pub member_count: u8,
    #[serde(default)]
    pub access_mode: IslandAccessMode,
    pub online_visitable: bool,
    pub is_own_island: bool,
}

/// On-demand payload powering the revamped native `(B)` console (`ModalKind::Islands`).
/// Sent ONLY when requested (`UiAction::RequestIslandHub`) or after a `(B)` mutation — NEVER
/// bloated into the periodic 2 Hz `HudSync` heartbeat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IslandHubSnapshot {
    pub active_island_id: String,
    #[serde(default)]
    pub owned_islands: Vec<IslandProfileCard>,
    #[serde(default)]
    pub coop_islands: Vec<IslandProfileCard>,
    pub owned_max: u8,
    pub coop_max: u8,
    pub is_guest: bool,
    pub delete_cooldown_secs: u32,
    pub unclaimed_recovery_batches: u32,
    #[serde(default)]
    pub active_members: Vec<IslandMemberView>,
    #[serde(default)]
    pub active_invites: Vec<IslandInviteCodeView>,
    #[serde(default)]
    pub active_visitors: Vec<IslandVisitorView>,
    #[serde(default)]
    pub pending_requests: Vec<PendingSocialRequestView>,
    pub hub_players_count: u16,
    pub wilds_players_count: u16,
    pub wilds_regen_secs: u64,
    #[serde(default)]
    pub online_players: Vec<OnlinePlayerTravelView>,
    #[serde(default)]
    pub leaderboard: Vec<LeaderboardIslandView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_mode_parses_legacy_and_explicit_variants() {
        assert_eq!(IslandAccessMode::parse_str("private"), Some(IslandAccessMode::Private));
        assert_eq!(IslandAccessMode::parse_str("request"), Some(IslandAccessMode::Request));
        assert_eq!(IslandAccessMode::parse_str("public"), Some(IslandAccessMode::Request));
        assert_eq!(IslandAccessMode::parse_str("open"), Some(IslandAccessMode::Open));
        assert_eq!(IslandAccessMode::from_db(None, true), IslandAccessMode::Request);
        assert_eq!(IslandAccessMode::from_db(None, false), IslandAccessMode::Private);
        assert_eq!(IslandAccessMode::from_db(Some("open"), true), IslandAccessMode::Open);
        assert!(IslandAccessMode::Open.allows_direct_visit());
        assert!(!IslandAccessMode::Request.allows_direct_visit());
        assert!(!IslandAccessMode::Private.allows_visitors());
    }

    #[test]
    fn icon_and_tagline_sanitizers_enforce_bounds_and_whitelist() {
        assert_eq!(sanitize_island_icon("baf2:reactor_frame"), "baf2:reactor_frame");
        assert_eq!(sanitize_island_icon("minecraft:command_block"), DEFAULT_ISLAND_ICON_ITEM);
        assert_eq!(sanitize_island_tagline("  §aUsine\nPropre  "), "aUsinePropre");
        let long = "a".repeat(120);
        assert_eq!(sanitize_island_tagline(&long).chars().count(), ISLAND_TAGLINE_MAX_CHARS);
        assert_eq!(sanitize_island_name(&long).chars().count(), ISLAND_NAME_MAX_CHARS);
    }
}
