//! Patch notes shown in game (`N` key, `/patchnotes`) and mirrored on `minefactory.fr/changelog/`.
//!
//! One bilingual SSOT Markdown file per shipped player update lives next to this module
//! (`YYYY-MM-DD-slug.md`). `build.rs` embeds player-facing notes strictly ordered by UTC
//! `published_at`, so both the game and the website share the exact same chronology and copy.
//!
//! When client WASM and server builds differ, the server sends its authoritative manifest once
//! on journal open (`HudSync::patch_notes` + `HudSync::patch_notes_epoch`) and the client resolves
//! both sets cleanly without resurrecting archived/removed notes.

use serde::{Deserialize, Serialize};

/// How many notes the in-game journal shows, and the server sends, at most.
pub const PATCH_NOTES_JOURNAL_MAX: usize = 30;

/// What a note announces. Localized labels are drawn on the note's badge in game and on the web.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PatchNoteCategory {
    #[default]
    Feature,
    Improvement,
    Fix,
    Balance,
}

impl PatchNoteCategory {
    /// Localized badge label shown on the card (`fr == true` -> French, else English).
    pub fn label_localized(self, fr: bool) -> &'static str {
        match (self, fr) {
            (Self::Feature, true) => "Nouveauté",
            (Self::Feature, false) => "Feature",
            (Self::Improvement, true) => "Amélioration",
            (Self::Improvement, false) => "Improvement",
            (Self::Fix, true) => "Correctif",
            (Self::Fix, false) => "Fix",
            (Self::Balance, true) => "Équilibrage",
            (Self::Balance, false) => "Balance",
        }
    }

    /// Short plural tab label used in filter bars.
    pub fn tab_label(self, fr: bool) -> &'static str {
        match (self, fr) {
            (Self::Feature, true) => "Nouveautés",
            (Self::Feature, false) => "Features",
            (Self::Improvement, true) => "Amélior.",
            (Self::Improvement, false) => "Updates",
            (Self::Fix, true) => "Correctifs",
            (Self::Fix, false) => "Fixes",
            (Self::Balance, true) => "Équilibr.",
            (Self::Balance, false) => "Balance",
        }
    }

    /// French badge label (kept for backwards compatibility).
    pub fn label(self) -> &'static str {
        self.label_localized(true)
    }
}

/// One player-facing bilingual patch note embedded at build time.
#[derive(Clone, Copy, Debug)]
pub struct PatchNote {
    /// File name without `.md`: `YYYY-MM-DD-slug`.
    pub id: &'static str,
    /// `YYYY-MM-DD`.
    pub date: &'static str,
    /// Exact UTC timestamp `YYYY-MM-DDTHH:MMZ` used for strict chronological ordering.
    pub published_at: &'static str,
    /// Release tag (`v7.5.0`) when decided, else empty.
    pub version: &'static str,
    pub category: PatchNoteCategory,
    pub title: &'static str,
    pub title_en: &'static str,
    pub lines: &'static [&'static str],
    pub lines_en: &'static [&'static str],
}

include!(concat!(env!("OUT_DIR"), "/patch_notes_data.rs"));

const MONTHS_FR: [&str; 12] =
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
const MONTHS_EN: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn parse_ymd(date: &str) -> Option<(i64, u32, u32)> {
    let mut parts = date.split('-');
    let year = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    ((1..=12).contains(&month) && (1..=31).contains(&day) && parts.next().is_none()).then_some((year, month, day))
}

/// Formats `YYYY-MM-DD` cleanly in French (`24 déc. 2026`) or English (`Dec 24, 2026`).
pub fn format_date_label(date: &str, fr: bool) -> String {
    match parse_ymd(date) {
        Some((year, month, day)) if fr => format!("{day} {} {year}", MONTHS_FR[month as usize - 1]),
        Some((year, month, day)) => format!("{} {day}, {year}", MONTHS_EN[month as usize - 1]),
        None => date.to_owned(),
    }
}

/// Formats `date` + optional `version` in the chosen language.
pub fn format_heading(date: &str, version: &str, fr: bool) -> String {
    let d = format_date_label(date, fr);
    if version.is_empty() { d } else { format!("{d} · {version}") }
}

impl PatchNote {
    /// Localized title (`fr == true` -> French, else English with French fallback).
    pub fn title_localized(&self, fr: bool) -> &'static str {
        if fr || self.title_en.is_empty() { self.title } else { self.title_en }
    }

    /// Localized bullet lines (`fr == true` -> French, else English with French fallback).
    pub fn lines_localized(&self, fr: bool) -> &'static [&'static str] {
        if fr || self.lines_en.is_empty() { self.lines } else { self.lines_en }
    }

    /// Localized date label (`24 déc. 2026` / `Dec 24, 2026`).
    pub fn date_label_localized(&self, fr: bool) -> String {
        format_date_label(self.date, fr)
    }

    /// French date label (kept for backwards compatibility).
    pub fn date_label(&self) -> String {
        self.date_label_localized(true)
    }

    /// Localized heading (`24 déc. 2026 · v7.5.0` / `Dec 24, 2026 · v7.5.0`).
    pub fn heading_localized(&self, fr: bool) -> String {
        format_heading(self.date, self.version, fr)
    }

    /// French heading (kept for backwards compatibility).
    pub fn heading(&self) -> String {
        self.heading_localized(true)
    }

    /// Days between 1970-01-01 and the note's date.
    pub fn epoch_day(&self) -> Option<i64> {
        parse_ymd(self.date).map(|(year, month, day)| epoch_day(year, month, day))
    }
}

/// The newest player-facing note (strictly ordered by UTC `published_at`).
pub fn latest_patch_note() -> Option<&'static PatchNote> {
    PATCH_NOTES.first()
}

/// A patch note as the journal draws it and as the server sends it over `HudSync`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchNoteEntry {
    /// `YYYY-MM-DD-slug`: stable identifier on both sides and web anchor `#<id>`.
    pub id: String,
    /// `YYYY-MM-DD` (used for day grouping & client-side localization).
    #[serde(default)]
    pub date: String,
    /// Exact UTC timestamp `YYYY-MM-DDTHH:MMZ` (primary chronological sort key).
    #[serde(default)]
    pub published_at: String,
    /// Optional release tag (`v7.5.0`).
    #[serde(default)]
    pub version: String,
    /// Legacy pre-formatted French heading (kept for rolling-deploy wire compatibility).
    #[serde(default)]
    pub heading: String,
    #[serde(default)]
    pub category: PatchNoteCategory,
    /// French title.
    pub title: String,
    /// English title (falls back to `title` if empty on older servers).
    #[serde(default)]
    pub title_en: String,
    /// French bullet lines.
    pub lines: Vec<String>,
    /// English bullet lines (falls back to `lines` if empty on older servers).
    #[serde(default)]
    pub lines_en: Vec<String>,
}

impl PatchNoteEntry {
    /// Effective `YYYY-MM-DD` calendar date (derived from `date` or `id` for legacy payloads).
    pub fn effective_date(&self) -> &str {
        if !self.date.is_empty() {
            &self.date
        } else if self.id.len() >= 10 {
            &self.id[..10]
        } else {
            ""
        }
    }

    /// Effective chronological sort timestamp (`published_at`, else `YYYY-MM-DDT00:00Z`).
    pub fn sort_timestamp(&self) -> String {
        if !self.published_at.is_empty() {
            self.published_at.clone()
        } else {
            let d = self.effective_date();
            if d.len() == 10 { format!("{d}T00:00Z") } else { self.id.clone() }
        }
    }

    pub fn title_for(&self, fr: bool) -> &str {
        if fr || self.title_en.is_empty() { &self.title } else { &self.title_en }
    }

    pub fn lines_for(&self, fr: bool) -> &[String] {
        if fr || self.lines_en.is_empty() { &self.lines } else { &self.lines_en }
    }

    pub fn date_label_for(&self, fr: bool) -> String {
        let d = self.effective_date();
        if d.is_empty() { self.heading.clone() } else { format_date_label(d, fr) }
    }

    pub fn heading_for(&self, fr: bool) -> String {
        let d = self.effective_date();
        if d.is_empty() { self.heading.clone() } else { format_heading(d, &self.version, fr) }
    }
}

impl From<&PatchNote> for PatchNoteEntry {
    fn from(note: &PatchNote) -> Self {
        Self {
            id: note.id.to_owned(),
            date: note.date.to_owned(),
            published_at: note.published_at.to_owned(),
            version: note.version.to_owned(),
            heading: note.heading(),
            category: note.category,
            title: note.title.to_owned(),
            title_en: note.title_en.to_owned(),
            lines: note.lines.iter().map(|line| (*line).to_owned()).collect(),
            lines_en: note.lines_en.iter().map(|line| (*line).to_owned()).collect(),
        }
    }
}

/// The notes of this build, strictly newest first, as the journal shows them.
pub fn patch_note_entries() -> Vec<PatchNoteEntry> {
    PATCH_NOTES.iter().take(PATCH_NOTES_JOURNAL_MAX).map(PatchNoteEntry::from).collect()
}

fn epoch_timestamp(epoch: &str) -> &str {
    epoch.split('#').next().unwrap_or(epoch)
}

fn sort_entries_newest_first(entries: &mut Vec<PatchNoteEntry>) {
    entries.sort_by(|a, b| b.sort_timestamp().cmp(&a.sort_timestamp()).then_with(|| b.id.cmp(&a.id)));
    entries.dedup_by(|a, b| a.id == b.id);
    entries.truncate(PATCH_NOTES_JOURNAL_MAX);
}

/// Resolves client-embedded notes with server-sent notes without resurrecting archived/deleted
/// notes ("zombie notes") when the server is equal to or newer than the client build.
///
/// - No server notes yet (`server.is_empty()`): show `client` sorted newest first.
/// - Server epoch `>=` client epoch (or same timestamp with updated digest): **server is authoritative**,
///   so removing/archiving/renaming a note on the server immediately takes effect in game even if
///   WASM was not rebuilt.
/// - Client epoch strictly newer than server epoch (rare rolling window where WASM rebuilt before
///   server): keep all server notes plus client notes strictly newer than the server timestamp.
pub fn resolve_patch_notes(
    mut client: Vec<PatchNoteEntry>,
    client_epoch: &str,
    server: &[PatchNoteEntry],
    server_epoch: &str,
) -> Vec<PatchNoteEntry> {
    if server.is_empty() {
        sort_entries_newest_first(&mut client);
        return client;
    }
    let srv_ts = epoch_timestamp(server_epoch);
    let cli_ts = epoch_timestamp(client_epoch);

    // If the server sends a valid manifest epoch that is at least as recent as the client's
    // (the standard production case), trust the server snapshot verbatim (zero zombie notes).
    if !srv_ts.is_empty() && (cli_ts.is_empty() || srv_ts >= cli_ts) {
        let mut out = server.to_vec();
        sort_entries_newest_first(&mut out);
        return out;
    }

    // Client build is strictly newer than the server (or server is legacy with no epoch):
    // start from server wording and add only strictly newer client notes (or union for legacy).
    let mut merged: Vec<PatchNoteEntry> = server.to_vec();
    for note in client {
        if merged.iter().any(|sent| sent.id == note.id) {
            continue;
        }
        if srv_ts.is_empty() || note.sort_timestamp().as_str() > srv_ts {
            merged.push(note);
        }
    }
    sort_entries_newest_first(&mut merged);
    merged
}

/// Backwards-compatible merge helper (legacy callers without epochs).
pub fn merge_patch_notes(own: Vec<PatchNoteEntry>, other: &[PatchNoteEntry]) -> Vec<PatchNoteEntry> {
    resolve_patch_notes(own, "", other, "")
}

/// Days between 1970-01-01 and a Gregorian calendar date (Howard Hinnant's `days_from_civil`).
pub fn epoch_day(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_from_march = i64::from(if month > 2 { month - 3 } else { month + 9 });
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_notes_are_strictly_chronological_bilingual_and_fit_journal() {
        assert!(!PATCH_NOTES.is_empty(), "the journal ships with at least one note");
        assert!(PATCH_NOTES_MANIFEST_EPOCH.contains('#'));
        for pair in PATCH_NOTES.windows(2) {
            let a = (pair[0].published_at, pair[0].id);
            let b = (pair[1].published_at, pair[1].id);
            assert!(a > b, "{a:?} must come before {b:?}");
        }
        for note in PATCH_NOTES {
            assert!(note.id.starts_with(note.date) && note.epoch_day().is_some(), "bad date in {}", note.id);
            assert!(note.published_at.starts_with(note.date) && note.published_at.ends_with('Z'), "bad published_at in {}", note.id);
            assert!((1..=64).contains(&note.title.chars().count()), "FR title len in {}", note.id);
            assert!((1..=64).contains(&note.title_en.chars().count()), "EN title len in {}", note.id);
            assert!((1..=6).contains(&note.lines.len()), "FR lines count in {}", note.id);
            assert!((1..=6).contains(&note.lines_en.len()), "EN lines count in {}", note.id);
            for line in note.lines.iter().chain(note.lines_en.iter()) {
                assert!(line.chars().count() <= 180, "line too long in {}: {line}", note.id);
            }
        }
        assert_eq!(latest_patch_note().map(|note| note.id), Some(PATCH_NOTES[0].id));
    }

    #[test]
    fn dates_and_categories_localize_cleanly_in_fr_and_en() {
        assert_eq!(epoch_day(1970, 1, 1), 0);
        assert_eq!(epoch_day(2000, 2, 29), 11_016);
        assert_eq!(epoch_day(2026, 12, 24), 20_811);

        let mut note = PatchNote {
            id: "2026-12-24-exemple",
            date: "2026-12-24",
            published_at: "2026-12-24T13:00Z",
            version: "",
            category: PatchNoteCategory::Fix,
            title: "Exemple",
            title_en: "Example",
            lines: &["Une ligne."],
            lines_en: &["One line."],
        };
        assert_eq!(note.date_label_localized(true), "24 déc. 2026");
        assert_eq!(note.date_label_localized(false), "Dec 24, 2026");
        assert_eq!(note.heading_localized(true), "24 déc. 2026");
        assert_eq!(note.heading_localized(false), "Dec 24, 2026");
        note.version = "v7.5.0";
        assert_eq!(note.heading_localized(true), "24 déc. 2026 · v7.5.0");
        assert_eq!(note.heading_localized(false), "Dec 24, 2026 · v7.5.0");
        assert_eq!(note.title_localized(true), "Exemple");
        assert_eq!(note.title_localized(false), "Example");
        assert_eq!(PatchNoteCategory::Feature.label_localized(true), "Nouveauté");
        assert_eq!(PatchNoteCategory::Feature.label_localized(false), "Feature");
        assert_eq!(PatchNoteCategory::Balance.label_localized(true), "Équilibrage");
        assert_eq!(PatchNoteCategory::Balance.label_localized(false), "Balance");
    }

    fn entry(id: &str, published_at: &str, title: &str) -> PatchNoteEntry {
        PatchNoteEntry {
            id: id.to_owned(),
            date: id.get(..10).unwrap_or("").to_owned(),
            published_at: published_at.to_owned(),
            title: title.to_owned(),
            title_en: format!("EN {title}"),
            ..Default::default()
        }
    }

    #[test]
    fn resolve_orders_by_published_at_and_prevents_zombie_notes() {
        // Same-day notes: "alpha" shipped AFTER "zulu" must appear FIRST!
        let server = [
            entry("2026-12-24-zulu", "2026-12-24T01:00Z", "tôt"),
            entry("2026-12-24-alpha", "2026-12-24T12:30Z", "tard"),
        ];
        // Client WASM still carries an archived/removed "zombie" note from an earlier build.
        let client = vec![
            entry("2026-12-24-zombie-revert", "2026-12-24T02:00Z", "zombie"),
            entry("2026-12-24-zulu", "2026-12-24T01:00Z", "ancien texte"),
        ];
        let resolved = resolve_patch_notes(
            client.clone(),
            "2026-12-24T02:00Z#aaaa",
            &server,
            "2026-12-24T12:30Z#bbbb",
        );
        assert_eq!(
            resolved.iter().map(|n| (n.id.as_str(), n.title.as_str())).collect::<Vec<_>>(),
            [("2026-12-24-alpha", "tard"), ("2026-12-24-zulu", "tôt")],
            "newer server manifest must drop zombie notes and sort by published_at"
        );

        // Rare rolling case: client WASM is newer than the server -> keep server + strictly newer client note.
        let newer_client = vec![
            entry("2026-12-24-client-only", "2026-12-24T14:00Z", "client"),
            entry("2026-12-24-old-removed", "2026-12-24T00:30Z", "old"),
        ];
        let rolling = resolve_patch_notes(
            newer_client,
            "2026-12-24T14:00Z#cccc",
            &server,
            "2026-12-24T12:30Z#bbbb",
        );
        assert_eq!(
            rolling.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["2026-12-24-client-only", "2026-12-24-alpha", "2026-12-24-zulu"],
            "rolling newer client adds strictly newer notes without reviving old removed notes"
        );

        // Wire round-trip preserves bilingual fields & published_at.
        let wire = serde_json::to_vec(&server).unwrap();
        assert_eq!(serde_json::from_slice::<Vec<PatchNoteEntry>>(&wire).unwrap(), server);
    }
}
