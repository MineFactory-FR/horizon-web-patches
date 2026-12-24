//! The in-game journal of patch notes (`N` key, `/patchnotes`, `Mon Île` menu).
//!
//! It shows the notes this client was built with, merged with the ones the server sends when
//! the journal opens: a release that rebuilds only one of the two still shows its notes.
//! Word wrap is computed once per window width and set of notes, not on every frame.

use crate::{
    ButtonAction, ClientUiState, HitButton, MC_AMBER_DARK, MC_BLUE_DARK, MC_GREEN_DARK,
    MC_TEXT_DARK, MC_TEXT_SUB, draw_bx_close_btn, draw_mc_divider, draw_mc_panel_inset,
    draw_mc_stone_card, draw_mc_window, draw_scaled_text, draw_scrollbar, scaled_text_width,
};
use horizon_baf2_proto::{PatchNoteCategory, PatchNoteEntry, merge_patch_notes, patch_note_entries};
use mod_api::{DrawContext, Text};

const META_SCALE: f32 = 0.62;
const TITLE_SCALE: f32 = 0.80;
const BODY_SCALE: f32 = 0.68;
const META_ROW_H: f32 = 11.0;
const TITLE_LINE_H: f32 = 9.5;
const TITLE_BODY_GAP: f32 = 2.0;
const BODY_LINE_H: f32 = 8.0;
const CARD_PAD_Y: f32 = 5.0;
const CARD_GAP: f32 = 4.0;
const CARD_TEXT_X: f32 = 8.0;
const CARD_TEXT_RIGHT: f32 = 6.0;
const BULLET_INDENT: f32 = 7.0;
const LIST_PAD: f32 = 5.0;
const MC_VIOLET_DARK: u32 = 0xFF5B2A86;

/// One note, wrapped for the journal's width.
pub struct NoteCard {
    pub note: PatchNoteEntry,
    pub title: Vec<String>,
    /// Wrapped body rows, `true` on the first row of each bullet.
    pub body: Vec<(bool, String)>,
    pub height: f32,
}

/// The wrapped journal, valid for one text width.
pub struct JournalLayout {
    pub text_w: f32,
    pub cards: Vec<NoteCard>,
    pub content_h: f32,
}

/// Greedy word wrap. `width` measures a candidate row; a word wider than `max_w` is cut.
/// French punctuation that is written after a space (` : ; ! ? »`) stays with its word.
pub fn wrap_text(text: &str, max_w: f32, width: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for token in text.split_whitespace() {
        let after_opening_quote = words.last().is_some_and(|prev| prev.ends_with('«'));
        match words.last_mut() {
            Some(prev) if after_opening_quote || matches!(token, ":" | ";" | "!" | "?" | "»") => {
                prev.push(' ');
                prev.push_str(token);
            }
            _ => words.push(token.to_owned()),
        }
    }

    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    for word in &words {
        let candidate = if row.is_empty() { word.clone() } else { format!("{row} {word}") };
        if width(&candidate) <= max_w {
            row = candidate;
            continue;
        }
        if !row.is_empty() {
            rows.push(std::mem::take(&mut row));
        }
        // The word starts its own row, cut where it does not fit even alone.
        for ch in word.chars() {
            row.push(ch);
            if width(&row) > max_w && row.chars().count() > 1 {
                row.pop();
                rows.push(std::mem::replace(&mut row, ch.to_string()));
            }
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

/// Wraps `notes` for a card whose text area is `text_w` wide. `width(text, scale, bold)`.
pub fn layout_journal(
    notes: Vec<PatchNoteEntry>,
    text_w: f32,
    width: &dyn Fn(&str, f32, bool) -> f32,
) -> JournalLayout {
    let mut content_h = LIST_PAD * 2.0;
    let mut cards = Vec::with_capacity(notes.len());
    for (index, note) in notes.into_iter().enumerate() {
        let title = wrap_text(&note.title, text_w, &|row| width(row, TITLE_SCALE, true));
        let mut body = Vec::new();
        for line in &note.lines {
            let rows = wrap_text(line, text_w - BULLET_INDENT, &|row| width(row, BODY_SCALE, false));
            body.extend(rows.into_iter().enumerate().map(|(row_index, row)| (row_index == 0, row)));
        }
        let height = CARD_PAD_Y * 2.0
            + META_ROW_H
            + title.len() as f32 * TITLE_LINE_H
            + TITLE_BODY_GAP
            + body.len() as f32 * BODY_LINE_H;
        content_h += height + if index == 0 { 0.0 } else { CARD_GAP };
        cards.push(NoteCard { note, title, body, height });
    }
    JournalLayout { text_w, cards, content_h }
}

fn accent(category: PatchNoteCategory) -> u32 {
    match category {
        PatchNoteCategory::Feature => MC_GREEN_DARK,
        PatchNoteCategory::Improvement => MC_BLUE_DARK,
        PatchNoteCategory::Fix => MC_AMBER_DARK,
        PatchNoteCategory::Balance => MC_VIOLET_DARK,
    }
}

fn draw_card(draw: &mut dyn DrawContext, card: &NoteCard, rect: [f32; 4]) {
    let accent = accent(card.note.category);
    draw_mc_stone_card(draw, rect, None, None, Some(accent));
    let tx = rect[0] + CARD_TEXT_X;
    let mut ty = rect[1] + CARD_PAD_Y;

    let label = card.note.category.label();
    let chip_w = scaled_text_width(draw, label, META_SCALE, false) + 7.0;
    draw.fill([tx, ty, chip_w, 8.5], accent);
    draw_scaled_text(draw, label, [tx + 3.5, ty + 1.8], META_SCALE, 0xFFFF_FFFF, false, false);
    draw_scaled_text(draw, &card.note.heading, [tx + chip_w + 5.0, ty + 1.8], META_SCALE, MC_TEXT_SUB, false, false);
    ty += META_ROW_H;

    for row in &card.title {
        draw_scaled_text(draw, row, [tx, ty], TITLE_SCALE, MC_TEXT_DARK, true, false);
        ty += TITLE_LINE_H;
    }
    ty += TITLE_BODY_GAP;

    for (starts_bullet, row) in &card.body {
        if *starts_bullet {
            // A drawn square: the bullet does not depend on a glyph of the font.
            draw.fill([tx + 1.0, ty + 1.8, 2.0, 2.0], accent);
        }
        draw_scaled_text(draw, row, [tx + BULLET_INDENT, ty], BODY_SCALE, MC_TEXT_DARK, false, false);
        ty += BODY_LINE_H;
    }
}

pub fn render_patch_notes_modal(
    host: &dyn mod_api::ClientHost,
    draw: &mut dyn DrawContext,
    st: &mut ClientUiState,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    sw: f32,
    sh: f32,
) -> ([f32; 4], Option<Vec<Text>>) {
    let fr = crate::i18n::client_is_french(host);
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 346.0, 216.0);
    let [x, y, w, h] = rect;

    draw_mc_window(draw, rect, crate::i18n::tr(fr, "Nouveautés — Minefactory", "Patch Notes — Minefactory"));
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 22.0, w - 16.0);
    draw_scaled_text(
        draw,
        crate::i18n::tr(
            fr,
            "Ce qui change en jeu, de la mise à jour la plus récente à la plus ancienne.",
            "Recent game updates, newest first.",
        ),
        [x + 10.0, y + 26.5],
        0.66,
        MC_TEXT_SUB,
        false,
        false,
    );

    let list = [x + 10.0, y + 37.0, w - 26.0, (h - 47.0).max(60.0)];
    draw_mc_panel_inset(draw, list, None, None);
    st.modal_clip_rect = Some(list);

    let card_w = list[2] - LIST_PAD * 2.0;
    let text_w = card_w - CARD_TEXT_X - CARD_TEXT_RIGHT;
    if st.patch_notes_layout.as_ref().is_none_or(|layout| (layout.text_w - text_w).abs() > 0.5) {
        let notes = merge_patch_notes(patch_note_entries(), &st.server_patch_notes);
        let layout = layout_journal(notes, text_w, &|text, scale, bold| scaled_text_width(&*draw, text, scale, bold));
        st.patch_notes_layout = Some(layout);
    }
    let Some(layout) = st.patch_notes_layout.as_ref() else {
        return (rect, None);
    };

    st.modal_max_scroll = (layout.content_h - list[3]).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);
    let (scroll, max_scroll) = (st.modal_scroll, st.modal_max_scroll);

    let _ = draw.push_clip([list[0] + 2.0, list[1] + 2.0, list[2] - 4.0, list[3] - 4.0]);
    let mut top = list[1] + LIST_PAD - scroll;
    for card in &layout.cards {
        if top + card.height >= list[1] && top <= list[1] + list[3] {
            draw_card(draw, card, [list[0] + LIST_PAD, top, card_w, card.height]);
        }
        top += card.height + CARD_GAP;
    }
    let _ = draw.pop_clip();
    if max_scroll > 0.5 {
        draw_scrollbar(draw, [x + w - 14.0, list[1], 6.0, list[3]], scroll, max_scroll);
    }
    (rect, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Six pixels a character, like most glyphs of the game's font.
    fn six_px(text: &str) -> f32 {
        text.chars().count() as f32 * 6.0
    }

    #[test]
    fn rows_break_between_words_and_never_exceed_the_width() {
        assert_eq!(wrap_text("Un journal en jeu", 600.0, &six_px), ["Un journal en jeu"]);
        assert!(wrap_text("", 600.0, &six_px).is_empty());

        let rows = wrap_text("Appuyez sur N pour lire ce qui a changé dans la dernière mise à jour", 120.0, &six_px);
        assert!(rows.len() > 2);
        assert!(rows.iter().all(|row| six_px(row) <= 120.0), "{rows:?}");
        assert_eq!(rows.join(" "), "Appuyez sur N pour lire ce qui a changé dans la dernière mise à jour");
    }

    #[test]
    fn a_word_wider_than_the_row_is_cut_and_french_punctuation_stays_with_its_word() {
        let rows = wrap_text("anticonstitutionnellement vite", 60.0, &six_px);
        assert_eq!(rows, ["anticonsti", "tutionnell", "ement vite"]);

        // `Wilds :` would fit the first row only without its colon.
        let rows = wrap_text("Dans The Wilds : du nouveau", 90.0, &six_px);
        assert!(rows.iter().all(|row| !row.starts_with(':')), "{rows:?}");
        let rows = wrap_text("Le mode « Pure Void » arrive", 54.0, &six_px);
        assert!(rows.iter().all(|row| !row.ends_with('«') && !row.starts_with('»')), "{rows:?}");
    }

    #[test]
    fn every_embedded_note_gets_a_card_whose_height_matches_its_rows() {
        let notes = patch_note_entries();
        let layout = layout_journal(notes.clone(), 300.0, &|text, scale, bold| {
            (six_px(text) + if bold { text.chars().count() as f32 } else { 0.0 }) * scale
        });
        assert_eq!(layout.cards.len(), notes.len());
        let mut expected_h = LIST_PAD * 2.0 + CARD_GAP * (layout.cards.len() as f32 - 1.0);
        for card in &layout.cards {
            assert!(!card.title.is_empty(), "{} has no title row", card.note.id);
            assert_eq!(card.body.iter().filter(|(starts, _)| *starts).count(), card.note.lines.len());
            assert!(card.title.iter().all(|row| six_px(row) * TITLE_SCALE * 7.0 / 6.0 <= 300.0));
            assert!(card.body.iter().all(|(_, row)| six_px(row) * BODY_SCALE <= 300.0 - BULLET_INDENT));
            expected_h += card.height;
        }
        assert!((layout.content_h - expected_h).abs() < 0.01);
    }
}
