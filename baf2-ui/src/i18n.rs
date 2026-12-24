//! Bilingual FR/EN helpers, localized server-line translation, and 1280×720-safe layout geometry
//! for Minefactory's `#C6C6C6` stone modals and HUD (`P0-27`, `D-BETA-08`).

use crate::quest_hud::{is_french, thing_name};
use mod_api::ClientHost;

/// Picks the French or English string based on the client's active language.
#[inline]
pub fn tr<'a>(fr: bool, french: &'a str, english: &'a str) -> &'a str {
    if fr { french } else { english }
}

/// Returns `true` if the active Horizon language is French.
#[inline]
pub fn client_is_french(host: &dyn ClientHost) -> bool {
    is_french(host)
}

/// Resolves an item/block display name in the active language using `fr_fr.json` / `en_us.json`
/// via `quest_hud::thing_name`.
pub fn item_label(host: &dyn ClientHost, fr: bool, id: &str) -> String {
    thing_name(host, fr, id)
}

/// Localized title for each of the 5 dedicated crafting benches.
pub fn bench_title(bench_id: &str, fr: bool) -> &'static str {
    match (bench_id, fr) {
        ("baf2:machine_bench", true) => "Établi à Machines",
        ("baf2:machine_bench", false) => "Machine Bench",
        ("baf2:parts_bench", true) => "Établi de Pièces",
        ("baf2:parts_bench", false) => "Parts Bench",
        ("baf2:tool_bench", true) => "Établi d'Outils",
        ("baf2:tool_bench", false) => "Tool Bench",
        ("baf2:atomic_bench", true) => "Établi Atomique",
        ("baf2:atomic_bench", false) => "Atomic Bench",
        (_, true) => "Fabrication à la main",
        (_, false) => "Hand Crafting",
    }
}

/// Clamps any modal window to `(sw - 8.0, sh - 8.0)` and centers it cleanly inside the viewport
/// (`x >= 4.0`, `y >= 4.0`) so `1280×720` (`guiScale:3` -> `427×240`) and `1024×768` NEVER clip
/// close buttons or bottom action bars (`P0-27`).
pub fn clamp_modal_rect(sw: f32, sh: f32, req_w: f32, req_h: f32) -> [f32; 4] {
    let max_w = (sw - 8.0).max(120.0);
    let max_h = (sh - 8.0).max(120.0);
    let w = req_w.min(max_w).floor();
    let h = req_h.min(max_h).floor();
    let x = ((sw - w) * 0.5).floor().max(4.0);
    let y = ((sh - h) * 0.5).floor().max(4.0);
    [x, y, w, h]
}

/// Computes `(x, w)` for the top-center WAILA pill while strictly respecting the top-left
/// Power Strip (`4..=142`, safe `146`) and top-right Quest Card (`CARD_W=158 + 8 = 166`)
/// so WAILA NEVER overlaps either HUD panel even at `1280×720` (`sw = 427`) (`P0-27`).
pub fn waila_layout(sw: f32, text_w: f32) -> (f32, f32) {
    const LEFT_SAFE: f32 = 146.0;
    const RIGHT_SAFE: f32 = 166.0;
    let lane_w = (sw - LEFT_SAFE - RIGHT_SAFE).max(96.0);
    let max_w = lane_w.min(196.0);
    let min_w = 96.0f32.min(max_w);
    let w = (text_w + 30.0).clamp(min_w, max_w).floor();
    let centered = ((sw - w) * 0.5).floor();
    let right_limit = (sw - RIGHT_SAFE - w).max(LEFT_SAFE);
    let x = centered.clamp(LEFT_SAFE, right_limit).floor();
    (x, w)
}

/// Whole sentences emitted in English by the server, mapped cleanly into French while preserving
/// every numeric figure in order.
const SENTENCES: &[(&str, &str)] = &[
    (
        "Out of Fuel: insert Uranium Pellets via Fuel Port or Fuel card.",
        "Plus de combustible : ajoute des Pastilles d'Uranium par un Port ou le bouton Combustible.",
    ),
    (
        "Size holds it to about {} of its {} Fuel Rods: make the reactor bigger.",
        "Sa taille limite à environ {} sur {} Barres : agrandis le réacteur.",
    ),
    (
        "Cooling limits output ({} channels): add Coolant Channels next to Fuel Rods or switch to Cryo.",
        "Le froid limite ({} canaux) : ajoute des Canaux près des Barres ou passe au Cryo.",
    ),
    (
        "Fuel Rods are the limit ({}): add Fuel Rods & Graphite Blocks inside.",
        "Les Barres limitent ({}) : ajoute des Barres Combustible et du Graphite.",
    ),
    ("1 block is in the wrong place: break the red one.", "1 bloc est mal placé : casse le bloc rouge."),
    ("{} blocks are in the wrong place: break the red ones.", "{} blocs sont mal placés : casse les rouges."),
    (
        "{} blocks left: place what the ghosts show, or press Fill Shell.",
        "Encore {} blocs : suis les fantômes ou clique sur Remplir.",
    ),
    (
        "Shell complete! Add Fuel Rods, Coolant Channels & Ports inside.",
        "Coque finie ! Ajoute dedans des Barres, Canaux et Ports.",
    ),
    ("On Hold — paused for Core Charge", "En pause pour la Charge du Cœur"),
    (
        "No Lasers (place 1-4 Lasers 1-3 blocks N/E/S/W)",
        "Aucun Laser (pose 1-4 Lasers à 1-3 blocs N/E/S/O)",
    ),
    ("Waiting for {} Star Alloy", "Il manque {} Alliage Stellaire"),
    ("Waiting for {} Glow Dust", "Il manque {} Poudre Luminescente"),
    ("Waiting for ⚡ {} power/s", "Il manque ⚡ {}/s de courant"),
    ("Output Full (16/16 Nova Matter)", "Sortie pleine (16/16 Matière Nova)"),
    ("Focusing Nova Matter ({}%)", "Focalisation Matière Nova ({} %)"),
    (
        "Star and Matter orders take turns: Matter order {} pays Nova Matter",
        "Commandes Étoile et Matière en alternance : Matière n°{} paie en Matière Nova",
    ),
];

fn match_sentence(line: &str, english: &str, french: &str) -> Option<String> {
    let mut fixed = english.split("{}");
    let mut rest = line.strip_prefix(fixed.next()?)?;
    let fixed: Vec<&str> = fixed.collect();
    let mut figures: Vec<&str> = Vec::with_capacity(fixed.len());
    for (i, part) in fixed.iter().enumerate() {
        let at = if i + 1 == fixed.len() {
            rest.strip_suffix(part)?.len()
        } else {
            rest.find(part)?
        };
        figures.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    if !rest.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut figures = figures.into_iter();
    for (i, part) in french.split("{}").enumerate() {
        if i > 0 {
            out.push_str(figures.next()?);
        }
        out.push_str(part);
    }
    Some(out)
}

/// Translates known English server status lines into French while preserving numbers and rates;
/// returns the line untouched when `fr == false` or unknown.
pub fn said(line: &str, fr: bool) -> String {
    if !fr {
        return line.to_owned();
    }
    if let Some(whole) = SENTENCES.iter().find_map(|(en, fr_t)| match_sentence(line, en, fr_t)) {
        return whole;
    }
    const WORDS: &[(&str, &str)] = &[
        ("full in", "plein dans"),
        ("empty in", "vide dans"),
        ("· full", "· plein"),
        ("steady", "stable"),
        ("no storage", "aucun réservoir"),
        (" running", " en marche"),
        ("idle", "à l'arrêt"),
        ("Base island store", "Réserve de base de l'île"),
        ("capacity each", "chacun"),
        ("Centrifuge / Synthesizer / Reactor", "Centrifugeuse, Synthétiseur, Réacteur"),
        ("Water/s", "eau/s"),
        ("water/s", "eau/s"),
        ("Needs Island power", "Manque de courant d'île"),
        ("Needs fuel", "Manque de combustible"),
        ("Needs water", "Manque d'eau"),
        ("Output full", "Sortie pleine"),
        ("No sky access", "Ciel obstrué"),
        ("Paused (waste full)", "En pause (déchets pleins)"),
        ("Running", "En marche"),
        ("Ready", "Prêt"),
    ];
    let mut out = line.to_owned();
    for (english, french) in WORDS {
        out = out.replace(english, french);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_modal_rect_and_waila_fit_1280x720() {
        // 1280x720 at guiScale=3 => sw=427, sh=240
        let [x, y, w, h] = clamp_modal_rect(427.0, 240.0, 412.0, 248.0);
        assert!(x >= 4.0 && y >= 4.0);
        assert!(x + w <= 423.0, "modal right edge {} exceeds 423", x + w);
        assert!(y + h <= 236.0, "modal bottom edge {} exceeds 236", y + h);

        // WAILA pill MUST stay strictly between top-left power strip (<=142) and right quest card (427-158-4=265)
        let (wx, ww) = waila_layout(427.0, 180.0);
        assert!(wx >= 146.0, "waila left {wx} overlaps power strip");
        assert!(wx + ww <= 427.0 - 166.0 + 0.5, "waila right {} overlaps quest card", wx + ww);
    }

    #[test]
    fn i18n_said_and_tr_parity() {
        assert_eq!(tr(true, "Fabriquer", "Craft"), "Fabriquer");
        assert_eq!(tr(false, "Fabriquer", "Craft"), "Craft");
        assert_eq!(said("+12/s · full in 3 min", true), "+12/s · plein dans 3 min");
        assert_eq!(said("Focusing Nova Matter (42%)", true), "Focalisation Matière Nova (42 %)");
        assert_eq!(said("Waiting for ⚡ 10k power/s", true), "Il manque ⚡ 10k/s de courant");
        assert_eq!(said("Waiting for 3 Star Alloy", false), "Waiting for 3 Star Alloy");
    }
}
