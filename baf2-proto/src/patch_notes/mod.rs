//! Patch notes shown in game (`N` key, `/patchnotes`).
//!
//! One Markdown file per shipped change lives next to this module (`YYYY-MM-DD-slug.md`).
//! `build.rs` embeds the player-facing ones below, so a build always carries its own notes;
//! `ops/patch_notes.py` creates the files and is the gate that requires them (`AGENTS.md`).
//!
//! The client and the server are not always rebuilt by the same release. Each carries the notes
//! of its own build, the server sends its own when the journal opens (`HudSync::patch_notes`),
//! and the journal shows both sets merged: a note is readable as soon as either side ships it.

use serde::{Deserialize, Serialize};

/// How many notes the journal shows, and the server sends, at most.
pub const PATCH_NOTES_JOURNAL_MAX: usize = 30;

/// What a note announces. The label is what the player reads on the note's badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatchNoteCategory {
    #[default]
    Feature,
    Improvement,
    Fix,
    Balance,
}

impl PatchNoteCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Feature => "Nouveauté",
            Self::Improvement => "Amélioration",
            Self::Fix => "Correctif",
            Self::Balance => "Équilibrage",
        }
    }
}

/// One player-facing patch note.
#[derive(Clone, Copy, Debug)]
pub struct PatchNote {
    /// File name without `.md`: `YYYY-MM-DD-slug`.
    pub id: &'static str,
    /// `YYYY-MM-DD`.
    pub date: &'static str,
    /// Release tag (`v7.5.0`) when it was known as the note was written, else empty.
    pub version: &'static str,
    pub category: PatchNoteCategory,
    pub title: &'static str,
    pub lines: &'static [&'static str],
}

include!(concat!(env!("OUT_DIR"), "/patch_notes_data.rs"));

const MONTHS_FR: [&str; 12] =
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];

impl PatchNote {
    fn ymd(&self) -> Option<(i64, u32, u32)> {
        let mut parts = self.date.split('-');
        let year = parts.next()?.parse().ok()?;
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        ((1..=12).contains(&month) && (1..=31).contains(&day) && parts.next().is_none()).then_some((year, month, day))
    }

    /// `22 déc. 2026`, or the raw date if it is not a calendar date.
    pub fn date_label(&self) -> String {
        match self.ymd() {
            Some((year, month, day)) => format!("{day} {} {year}", MONTHS_FR[month as usize - 1]),
            None => self.date.to_owned(),
        }
    }

    /// `22 déc. 2026 · v7.5.0`, without the version when the note has none.
    pub fn heading(&self) -> String {
        if self.version.is_empty() { self.date_label() } else { format!("{} · {}", self.date_label(), self.version) }
    }

    /// Days between 1970-01-01 and the note's date.
    pub fn epoch_day(&self) -> Option<i64> {
        self.ymd().map(|(year, month, day)| epoch_day(year, month, day))
    }
}

/// The newest player-facing note.
pub fn latest_patch_note() -> Option<&'static PatchNote> {
    PATCH_NOTES.first()
}

/// A patch note as the journal draws it and as the server sends it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchNoteEntry {
    /// `YYYY-MM-DD-slug`: sorts by date, and names the same note on both sides.
    pub id: String,
    /// `22 déc. 2026 · v7.5.0`.
    pub heading: String,
    #[serde(default)]
    pub category: PatchNoteCategory,
    pub title: String,
    pub lines: Vec<String>,
}

impl From<&PatchNote> for PatchNoteEntry {
    fn from(note: &PatchNote) -> Self {
        Self {
            id: note.id.to_owned(),
            heading: note.heading(),
            category: note.category,
            title: note.title.to_owned(),
            lines: note.lines.iter().map(|line| (*line).to_owned()).collect(),
        }
    }
}

/// The notes of this build, newest first, as the journal shows them.
pub fn patch_note_entries() -> Vec<PatchNoteEntry> {
    PATCH_NOTES.iter().take(PATCH_NOTES_JOURNAL_MAX).map(PatchNoteEntry::from).collect()
}

/// `own` and `other` in one list, newest first, each note once. Where both sides have a note,
/// `other`'s wording is kept: it is passed the server's notes, and a corrected note reaches the
/// server with any release.
pub fn merge_patch_notes(own: Vec<PatchNoteEntry>, other: &[PatchNoteEntry]) -> Vec<PatchNoteEntry> {
    let mut merged: Vec<PatchNoteEntry> = other.to_vec();
    merged.extend(own.into_iter().filter(|note| other.iter().all(|sent| sent.id != note.id)));
    merged.sort_by(|a, b| b.id.cmp(&a.id));
    merged.dedup_by(|a, b| a.id == b.id);
    merged.truncate(PATCH_NOTES_JOURNAL_MAX);
    merged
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
    fn embedded_notes_are_newest_first_and_fit_the_in_game_journal() {
        assert!(!PATCH_NOTES.is_empty(), "the journal ships with at least one note");
        for pair in PATCH_NOTES.windows(2) {
            assert!(pair[0].id > pair[1].id, "{} must come before {}", pair[0].id, pair[1].id);
        }
        for note in PATCH_NOTES {
            assert!(note.id.starts_with(note.date) && note.epoch_day().is_some(), "bad date in {}", note.id);
            let title_len = note.title.chars().count();
            assert!((1..=64).contains(&title_len), "title of {} has {title_len} characters", note.id);
            assert!((1..=6).contains(&note.lines.len()), "{} has {} lines", note.id, note.lines.len());
            for line in note.lines {
                assert!(line.chars().count() <= 180, "a line of {} is too long", note.id);
            }
        }
        assert_eq!(latest_patch_note().map(|note| note.id), Some(PATCH_NOTES[0].id));
    }

    #[test]
    fn dates_read_as_french_labels_and_epoch_days() {
        assert_eq!(epoch_day(1970, 1, 1), 0);
        assert_eq!(epoch_day(2000, 2, 29), 11_016);
        assert_eq!(epoch_day(2026, 12, 22), 20_809);

        let mut note = PatchNote {
            id: "2026-12-22-exemple",
            date: "2026-12-22",
            version: "",
            category: PatchNoteCategory::Fix,
            title: "Exemple",
            lines: &["Une ligne."],
        };
        assert_eq!(note.date_label(), "22 déc. 2026");
        assert_eq!(note.heading(), "22 déc. 2026");
        assert_eq!(note.epoch_day(), Some(20_809));
        note.version = "v7.5.0";
        assert_eq!(note.heading(), "22 déc. 2026 · v7.5.0");
        note.date = "bientôt";
        assert_eq!(note.date_label(), "bientôt");
        assert_eq!(note.epoch_day(), None);
        assert_eq!(note.category.label(), "Correctif");
    }

    fn entry(id: &str, title: &str) -> PatchNoteEntry {
        PatchNoteEntry { id: id.to_owned(), title: title.to_owned(), ..Default::default() }
    }

    #[test]
    fn the_journal_merges_the_notes_of_the_client_and_of_the_server() {
        let own = patch_note_entries();
        assert_eq!(own.len(), PATCH_NOTES.len().min(PATCH_NOTES_JOURNAL_MAX));
        assert_eq!((own[0].id.as_str(), own[0].title.as_str()), (PATCH_NOTES[0].id, PATCH_NOTES[0].title));
        assert_eq!(own[0].heading, PATCH_NOTES[0].heading());
        assert_eq!(merge_patch_notes(own.clone(), &[]), own, "a server that sends nothing changes nothing");

        // The server was rebuilt last: it has a newer note, and a corrected wording of a shared one.
        let client = vec![entry("2026-12-22-b", "ancien titre"), entry("2026-12-20-a", "a")];
        let server = [entry("2026-12-24-c", "c"), entry("2026-12-22-b", "titre corrigé")];
        let ids_and_titles = |notes: &[PatchNoteEntry]| -> Vec<(String, String)> {
            notes.iter().map(|note| (note.id.clone(), note.title.clone())).collect()
        };
        assert_eq!(
            ids_and_titles(&merge_patch_notes(client.clone(), &server)),
            [("2026-12-24-c", "c"), ("2026-12-22-b", "titre corrigé"), ("2026-12-20-a", "a")]
                .map(|(id, title)| (id.to_owned(), title.to_owned()))
        );
        // The client was rebuilt last: the server only knows the older notes.
        let merged = merge_patch_notes(client, &[entry("2026-12-20-a", "a")]);
        assert_eq!(merged.iter().map(|note| note.id.as_str()).collect::<Vec<_>>(), ["2026-12-22-b", "2026-12-20-a"]);

        let many: Vec<PatchNoteEntry> = (0..40).map(|day| entry(&format!("2026-11-{:02}-x", day + 1), "x")).collect();
        let merged = merge_patch_notes(Vec::new(), &many);
        assert_eq!(merged.len(), PATCH_NOTES_JOURNAL_MAX);
        assert_eq!(merged[0].id, "2026-11-40-x");

        let wire = serde_json::to_vec(&server).unwrap();
        assert_eq!(serde_json::from_slice::<Vec<PatchNoteEntry>>(&wire).unwrap(), server);
    }
}
