//! The in-game journal of patch notes (`N` key, `/patchnotes`, `/nouveautes`, `Mon Île` menu).
//!
//! Native Horizon stone-grey (`#C6C6C6`) modal matching Minefactory's industrial UI:
//! - Strictly chronological (`published_at` UTC), grouped by calendar day.
//! - 100% bilingual French / English (window chrome, category filters, badges, dates, copy).
//! - Category filter tabs with counts (`All / Features / Updates / Fixes / Balance`).
//! - Authoritative server resolution (`resolve_patch_notes`) so archived/removed notes never
//!   resurrect from older WASM builds.
//! - Scroll wheel, draggable/clickable native scrollbar, and keyboard navigation
//!   (`Up`/`Down`/`PageUp`/`PageDown`/`Home`/`End`, `Left`/`Right` for category tabs).

use crate::{
    ButtonAction, BxButtonStyle, ClientUiState, HitButton, MC_AMBER_DARK, MC_BEVEL_HI,
    MC_BEVEL_LO, MC_BLUE_DARK, MC_GREEN_DARK, MC_TEXT_DARK, MC_TEXT_SUB, draw_bx_button,
    draw_bx_close_btn, draw_mc_divider, draw_mc_panel_inset, draw_mc_stone_card, draw_mc_window,
    draw_scaled_text, draw_scrollbar, scaled_text_width,
};
use horizon_baf2_proto::{
    PATCH_NOTES_MANIFEST_EPOCH, PatchNoteCategory, PatchNoteEntry, patch_note_entries,
    resolve_patch_notes,
};
use mod_api::{DrawContext, Text};

const META_SCALE: f32 = 0.62;
const TITLE_SCALE: f32 = 0.78;
const BODY_SCALE: f32 = 0.68;
const DAY_HEADER_SCALE: f32 = 0.66;
const DAY_HEADER_H: f32 = 12.5;
const META_ROW_H: f32 = 11.0;
const TITLE_LINE_H: f32 = 9.5;
const TITLE_BODY_GAP: f32 = 2.0;
const BODY_LINE_H: f32 = 8.0;
const CARD_PAD_Y: f32 = 5.0;
const CARD_GAP: f32 = 4.0;
const GROUP_GAP: f32 = 3.0;
const CARD_TEXT_X: f32 = 8.0;
const CARD_TEXT_RIGHT: f32 = 6.0;
const BULLET_INDENT: f32 = 7.0;
const LIST_PAD: f32 = 5.0;
const FOOTER_H: f32 = 16.0;
const MC_VIOLET_DARK: u32 = 0xFF5B2A86;
const MC_GOLD_NEW: u32 = 0xFFB4690E;

/// Filter tabs: `0 = All`, `1 = Feature`, `2 = Improvement`, `3 = Fix`, `4 = Balance`.
pub const PATCH_NOTES_TAB_COUNT: u8 = 5;

pub fn tab_category(tab: u8) -> Option<PatchNoteCategory> {
    match tab {
        1 => Some(PatchNoteCategory::Feature),
        2 => Some(PatchNoteCategory::Improvement),
        3 => Some(PatchNoteCategory::Fix),
        4 => Some(PatchNoteCategory::Balance),
        _ => None,
    }
}

/// One note card, wrapped for the journal's width and active language.
pub struct NoteCard {
    pub note: PatchNoteEntry,
    pub is_latest: bool,
    pub badge: &'static str,
    pub heading: String,
    pub title: Vec<String>,
    /// Wrapped body rows, `true` on the first row of each bullet.
    pub body: Vec<(bool, String)>,
    pub height: f32,
}

/// One visual item inside the scrollable journal panel.
pub enum JournalRow {
    DayHeader {
        label: String,
        count: usize,
        height: f32,
    },
    Card(NoteCard),
    Footer {
        text: String,
        height: f32,
    },
}

/// The wrapped journal, valid for one `(text_w, fr, category_tab)` and manifest snapshot.
pub struct JournalLayout {
    pub text_w: f32,
    pub fr: bool,
    pub category_tab: u8,
    pub counts: [usize; 5],
    pub rows: Vec<JournalRow>,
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

/// Counts notes per filter tab `[All, Feature, Improvement, Fix, Balance]`.
pub fn category_counts(notes: &[PatchNoteEntry]) -> [usize; 5] {
    let mut counts = [notes.len(), 0, 0, 0, 0];
    for n in notes {
        match n.category {
            PatchNoteCategory::Feature => counts[1] += 1,
            PatchNoteCategory::Improvement => counts[2] += 1,
            PatchNoteCategory::Fix => counts[3] += 1,
            PatchNoteCategory::Balance => counts[4] += 1,
        }
    }
    counts
}

/// Wraps and groups `notes` by calendar day for a card whose text area is `text_w` wide.
pub fn layout_journal(
    notes: Vec<PatchNoteEntry>,
    text_w: f32,
    fr: bool,
    category_tab: u8,
    width: &dyn Fn(&str, f32, bool) -> f32,
) -> JournalLayout {
    let counts = category_counts(&notes);
    let latest_id = notes.first().map(|n| n.id.clone());
    let wanted = tab_category(category_tab);
    let filtered: Vec<PatchNoteEntry> = notes
        .into_iter()
        .filter(|n| wanted.is_none_or(|c| n.category == c))
        .collect();

    let mut rows: Vec<JournalRow> = Vec::new();
    let mut content_h = LIST_PAD * 2.0;

    // Group contiguous entries sharing the same calendar day (`YYYY-MM-DD`).
    let mut idx = 0;
    while idx < filtered.len() {
        let day_key = filtered[idx].effective_date().to_owned();
        let mut end = idx + 1;
        while end < filtered.len() && filtered[end].effective_date() == day_key {
            end += 1;
        }
        let group_count = end - idx;
        let day_label = filtered[idx].date_label_for(fr);
        if !rows.is_empty() {
            content_h += GROUP_GAP;
        }
        rows.push(JournalRow::DayHeader {
            label: day_label,
            count: group_count,
            height: DAY_HEADER_H,
        });
        content_h += DAY_HEADER_H + CARD_GAP * 0.5;

        for note in &filtered[idx..end] {
            let is_latest = latest_id.as_deref() == Some(note.id.as_str());
            let title_src = note.title_for(fr);
            let title = wrap_text(title_src, text_w, &|row| width(row, TITLE_SCALE, true));
            let mut body = Vec::new();
            for line in note.lines_for(fr) {
                let wrapped = wrap_text(line, text_w - BULLET_INDENT, &|row| width(row, BODY_SCALE, false));
                body.extend(wrapped.into_iter().enumerate().map(|(row_index, row)| (row_index == 0, row)));
            }
            let height = CARD_PAD_Y * 2.0
                + META_ROW_H
                + title.len() as f32 * TITLE_LINE_H
                + TITLE_BODY_GAP
                + body.len() as f32 * BODY_LINE_H;
            let heading = note.heading_for(fr);
            let badge = note.category.label_localized(fr);
            rows.push(JournalRow::Card(NoteCard {
                note: note.clone(),
                is_latest,
                badge,
                heading,
                title,
                body,
                height,
            }));
            content_h += height + CARD_GAP;
        }
        idx = end;
    }

    if !filtered.is_empty() {
        let footer_text = if fr {
            "Historique complet & RSS : minefactory.fr/fr/changelog/ · Flèches / Page pour défiler".to_owned()
        } else {
            "Full history & RSS: minefactory.fr/changelog/ · Arrow / Page keys to scroll".to_owned()
        };
        rows.push(JournalRow::Footer {
            text: footer_text,
            height: FOOTER_H,
        });
        content_h += FOOTER_H;
    }

    JournalLayout {
        text_w,
        fr,
        category_tab,
        counts,
        rows,
        content_h,
    }
}

fn accent(category: PatchNoteCategory) -> u32 {
    match category {
        PatchNoteCategory::Feature => MC_GREEN_DARK,
        PatchNoteCategory::Improvement => MC_BLUE_DARK,
        PatchNoteCategory::Fix => MC_AMBER_DARK,
        PatchNoteCategory::Balance => MC_VIOLET_DARK,
    }
}

fn draw_day_header(draw: &mut dyn DrawContext, label: &str, count: usize, fr: bool, rect: [f32; 4]) {
    let [x, y, w, _h] = rect;
    let suffix = if fr {
        if count > 1 { format!("{label}  ·  {count} notes") } else { label.to_owned() }
    } else if count > 1 {
        format!("{label}  ·  {count} updates")
    } else {
        label.to_owned()
    };
    let text_w = scaled_text_width(draw, &suffix, DAY_HEADER_SCALE, true);
    draw_scaled_text(draw, &suffix, [x + 2.0, y + 3.0], DAY_HEADER_SCALE, MC_TEXT_DARK, true, false);
    let line_x = x + text_w + 8.0;
    if line_x + 12.0 < x + w {
        let line_w = (x + w - line_x - 2.0).max(0.0);
        draw.fill([line_x, y + 6.0, line_w, 1.0], MC_BEVEL_LO);
        draw.fill([line_x, y + 7.0, line_w, 1.0], MC_BEVEL_HI);
    }
}

fn draw_card(draw: &mut dyn DrawContext, card: &NoteCard, fr: bool, rect: [f32; 4]) {
    let accent = accent(card.note.category);
    draw_mc_stone_card(draw, rect, None, None, Some(accent));
    let tx = rect[0] + CARD_TEXT_X;
    let mut ty = rect[1] + CARD_PAD_Y;

    let chip_w = scaled_text_width(draw, card.badge, META_SCALE, false) + 7.0;
    draw.fill([tx, ty, chip_w, 8.5], accent);
    draw_scaled_text(draw, card.badge, [tx + 3.5, ty + 1.8], META_SCALE, 0xFFFF_FFFF, false, false);

    let mut meta_x = tx + chip_w + 4.0;
    if card.is_latest {
        let new_lbl = if fr { "NOUVEAU" } else { "NEW" };
        let new_w = scaled_text_width(draw, new_lbl, META_SCALE, true) + 6.0;
        draw.fill([meta_x, ty, new_w, 8.5], MC_GOLD_NEW);
        draw_scaled_text(draw, new_lbl, [meta_x + 3.0, ty + 1.8], META_SCALE, 0xFFFF_FFFF, true, false);
        meta_x += new_w + 4.0;
    }
    draw_scaled_text(draw, &card.heading, [meta_x + 1.0, ty + 1.8], META_SCALE, MC_TEXT_SUB, false, false);
    ty += META_ROW_H;

    for row in &card.title {
        draw_scaled_text(draw, row, [tx, ty], TITLE_SCALE, MC_TEXT_DARK, true, false);
        ty += TITLE_LINE_H;
    }
    ty += TITLE_BODY_GAP;

    for (starts_bullet, row) in &card.body {
        if *starts_bullet {
            // Drawn pixel square: crisp and independent of font glyphs.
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
    let rect = crate::i18n::clamp_modal_rect(sw, sh, 368.0, 224.0);
    let [x, y, w, h] = rect;

    draw_mc_window(draw, rect, crate::i18n::tr(fr, "Nouveautés — Minefactory", "Patch Notes — Minefactory"));
    draw_bx_close_btn(draw, buttons, mouse, [x + w - 19.0, y + 5.5, 13.0, 13.0], ButtonAction::CloseModScreen);
    draw_mc_divider(draw, x + 8.0, y + 21.5, w - 16.0);

    // Subtitle left + web changelog mirror right
    draw_scaled_text(
        draw,
        crate::i18n::tr(
            fr,
            "Mises à jour récentes, de la plus nouvelle à la plus ancienne.",
            "Recent updates, strictly newest first.",
        ),
        [x + 10.0, y + 25.5],
        0.64,
        MC_TEXT_SUB,
        false,
        false,
    );
    let web_hint = crate::i18n::tr(fr, "minefactory.fr/fr/changelog/", "minefactory.fr/changelog/");
    let web_w = scaled_text_width(draw, web_hint, 0.62, false);
    if w >= 290.0 {
        draw_scaled_text(draw, web_hint, [x + w - 10.0 - web_w, y + 25.5], 0.62, MC_BLUE_DARK, false, false);
    }

    let list_y = y + 52.0;
    let list = [x + 10.0, list_y, w - 26.0, (h - (list_y - y) - 10.0).max(60.0)];
    let card_w = list[2] - LIST_PAD * 2.0;
    let text_w = (card_w - CARD_TEXT_X - CARD_TEXT_RIGHT).max(60.0);
    let active_tab = st.patch_notes_tab.min(PATCH_NOTES_TAB_COUNT - 1);

    let needs_layout = st.patch_notes_layout.as_ref().is_none_or(|layout| {
        (layout.text_w - text_w).abs() > 0.5 || layout.fr != fr || layout.category_tab != active_tab
    });
    if needs_layout {
        let notes = resolve_patch_notes(
            patch_note_entries(),
            PATCH_NOTES_MANIFEST_EPOCH,
            &st.server_patch_notes,
            &st.server_patch_notes_epoch,
        );
        let layout = layout_journal(notes, text_w, fr, active_tab, &|text, scale, bold| {
            scaled_text_width(&*draw, text, scale, bold)
        });
        st.patch_notes_layout = Some(layout);
    }

    let counts = st.patch_notes_layout.as_ref().map(|l| l.counts).unwrap_or([0; 5]);

    // Native Horizon category filter tabs row (`Tout | Nouveautés | Amélior. | Correctifs | Équilibr.`)
    let tabs_x = x + 10.0;
    let tabs_y = y + 35.0;
    let tabs_total_w = w - 20.0;
    let tab_gap = 3.0;
    let tab_w = ((tabs_total_w - tab_gap * (PATCH_NOTES_TAB_COUNT as f32 - 1.0)) / PATCH_NOTES_TAB_COUNT as f32).floor();
    for tab_idx in 0..PATCH_NOTES_TAB_COUNT {
        let base_lbl = match tab_category(tab_idx) {
            None => crate::i18n::tr(fr, "Tout", "All"),
            Some(cat) => cat.tab_label(fr),
        };
        let label = format!("{base_lbl} ({})", counts[tab_idx as usize]);
        let tx = tabs_x + (tab_idx as f32) * (tab_w + tab_gap);
        let style = if tab_idx == active_tab {
            BxButtonStyle::ActiveTab
        } else {
            BxButtonStyle::Secondary
        };
        draw_bx_button(
            draw,
            buttons,
            mouse,
            [tx, tabs_y, tab_w, 13.5],
            &label,
            style,
            false,
            Some(ButtonAction::SelectPatchNotesTab(tab_idx)),
        );
    }

    draw_mc_panel_inset(draw, list, None, None);
    st.modal_clip_rect = Some(list);

    let Some(layout) = st.patch_notes_layout.as_ref() else {
        return (rect, None);
    };

    st.modal_max_scroll = (layout.content_h - list[3]).max(0.0);
    st.modal_scroll = st.modal_scroll.clamp(0.0, st.modal_max_scroll);
    let (scroll, max_scroll) = (st.modal_scroll, st.modal_max_scroll);

    let _ = draw.push_clip([list[0] + 2.0, list[1] + 2.0, list[2] - 4.0, list[3] - 4.0]);
    if layout.rows.is_empty() {
        let empty = crate::i18n::tr(
            fr,
            "Aucune mise à jour dans cette catégorie pour le moment.",
            "No updates in this category yet.",
        );
        let ew = scaled_text_width(draw, empty, 0.74, false);
        draw_scaled_text(
            draw,
            empty,
            [list[0] + (list[2] - ew) * 0.5, list[1] + list[3] * 0.45],
            0.74,
            MC_TEXT_SUB,
            false,
            false,
        );
    } else {
        let mut top = list[1] + LIST_PAD - scroll;
        let mut prev_was_card = false;
        for row in &layout.rows {
            match row {
                JournalRow::DayHeader { label, count, height } => {
                    if prev_was_card {
                        top += GROUP_GAP;
                    }
                    if top + *height >= list[1] && top <= list[1] + list[3] {
                        draw_day_header(draw, label, *count, fr, [list[0] + LIST_PAD, top, card_w, *height]);
                    }
                    top += *height + CARD_GAP * 0.5;
                    prev_was_card = false;
                }
                JournalRow::Card(card) => {
                    if top + card.height >= list[1] && top <= list[1] + list[3] {
                        draw_card(draw, card, fr, [list[0] + LIST_PAD, top, card_w, card.height]);
                    }
                    top += card.height + CARD_GAP;
                    prev_was_card = true;
                }
                JournalRow::Footer { text, height } => {
                    if top + *height >= list[1] && top <= list[1] + list[3] {
                        let fw = scaled_text_width(draw, text, 0.60, false);
                        draw_scaled_text(
                            draw,
                            text,
                            [list[0] + ((list[2] - fw) * 0.5).max(LIST_PAD), top + 4.0],
                            0.60,
                            MC_TEXT_SUB,
                            false,
                            false,
                        );
                    }
                    top += *height;
                    prev_was_card = false;
                }
            }
        }
    }
    let _ = draw.pop_clip();

    if max_scroll > 0.5 {
        let sb_rect = [x + w - 14.0, list[1], 7.0, list[3]];
        draw_scrollbar(draw, sb_rect, scroll, max_scroll);
        st.modal_scrollbar_rect = Some(sb_rect);
    } else {
        st.modal_scrollbar_rect = None;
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

        let rows = wrap_text("Dans The Wilds : du nouveau", 90.0, &six_px);
        assert!(rows.iter().all(|row| !row.starts_with(':')), "{rows:?}");
        let rows = wrap_text("Le mode « Pure Void » arrive", 54.0, &six_px);
        assert!(rows.iter().all(|row| !row.ends_with('«') && !row.starts_with('»')), "{rows:?}");
    }

    #[test]
    fn layout_groups_by_day_filters_by_category_and_localizes_fr_and_en() {
        let notes = patch_note_entries();
        let measure = |text: &str, scale: f32, bold: bool| {
            (six_px(text) + if bold { text.chars().count() as f32 } else { 0.0 }) * scale
        };

        let fr_all = layout_journal(notes.clone(), 300.0, true, 0, &measure);
        let en_all = layout_journal(notes.clone(), 300.0, false, 0, &measure);

        assert_eq!(fr_all.counts[0], notes.len());
        assert_eq!(fr_all.counts[1] + fr_all.counts[2] + fr_all.counts[3] + fr_all.counts[4], notes.len());

        let fr_cards: Vec<&NoteCard> = fr_all
            .rows
            .iter()
            .filter_map(|r| match r {
                JournalRow::Card(c) => Some(c),
                _ => None,
            })
            .collect();
        let en_cards: Vec<&NoteCard> = en_all
            .rows
            .iter()
            .filter_map(|r| match r {
                JournalRow::Card(c) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(fr_cards.len(), notes.len());
        assert_eq!(en_cards.len(), notes.len());
        assert!(fr_cards[0].is_latest);
        assert!(fr_cards[1..].iter().all(|c| !c.is_latest));
        assert_ne!(fr_cards[0].title, en_cards[0].title, "FR and EN titles must differ");
        assert_ne!(fr_cards[0].badge, en_cards[0].badge, "FR and EN category badges must differ");
        assert!(fr_cards[0].heading.contains("déc."));
        assert!(en_cards[0].heading.contains("Dec"));

        // Category filter keeps only matching notes and updates row count cleanly.
        let features_only = layout_journal(notes, 300.0, true, 1, &measure);
        let feat_cards = features_only
            .rows
            .iter()
            .filter(|r| matches!(r, JournalRow::Card(_)))
            .count();
        assert_eq!(feat_cards, features_only.counts[1]);
        assert!(feat_cards > 0);
    }
}
