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
        ("baf2:machine_bench", true) => "Établi de Machines",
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

/// Localized display name for each of the 7 Wilds biomes (FR / EN).
pub fn wilds_biome_name(biome_index: u8, fallback: &str, fr: bool) -> String {
    if fr {
        if !fallback.is_empty() {
            return fallback.to_owned();
        }
        return horizon_baf2_proto::WILDS_BIOMES
            .get(usize::from(biome_index))
            .map_or_else(String::new, |b| b.name.to_owned());
    }
    match biome_index {
        0 => "Struck Woods".to_owned(),
        1 => "Salt Sea".to_owned(),
        2 => "Shattered Peaks".to_owned(),
        3 => "Forge Marsh".to_owned(),
        4 => "Ochre Badlands".to_owned(),
        5 => "Ashlands".to_owned(),
        6 => "Impact Field".to_owned(),
        _ => fallback.to_owned(),
    }
}

/// Localized concise biome benefits line for the Solar Pop Wilds biome transition ribbon.
pub fn wilds_biome_benefits(biome_index: u8, fallback: &str, fr: bool) -> String {
    if fr {
        if !fallback.is_empty() {
            return fallback.to_owned();
        }
        return horizon_baf2_proto::WILDS_BIOMES
            .get(usize::from(biome_index))
            .map_or_else(String::new, |b| b.benefits.to_owned());
    }
    match biome_index {
        0 => "Calm zone · Timber, coal, iron, farms & wheat".to_owned(),
        1 => "Calm zone · Abundant copper, iron & wrecks".to_owned(),
        2 => "PvP · Voltite & diamond (Vein Breaker), gold".to_owned(),
        3 => "Calm zone · Iron, copper, Dusk Moss & gold".to_owned(),
        4 => "Calm zone · Deep mines, gold (Iron Hammer)".to_owned(),
        5 => "PvP · Uranium (Starbore Drill), Voltite & lava".to_owned(),
        6 => "PvP · Comet shards & Uranium (Starbore Drill)".to_owned(),
        _ => fallback.to_owned(),
    }
}

/// Clamps any modal window to `(sw - 2*mx, sh - 2*my)` and centers it cleanly inside the viewport
/// (`x >= mx`, `y >= my`) so `1280×720` (`guiScale:3` -> `427×240`), `1024×768`, narrow mobile
/// landscape screens, and Smart TVs with 5% overscan (`ADR-0019`) NEVER clip close buttons or
/// bottom action bars (`P0-27`).
pub fn clamp_modal_rect(sw: f32, sh: f32, req_w: f32, req_h: f32) -> [f32; 4] {
    let (tv, overscan_pct) = horizon_os::tv_mode();
    let (mx, my) = if tv && overscan_pct > 0 {
        let frac = f32::from(overscan_pct.min(10)) / 100.0;
        ((sw * frac).max(4.0).floor(), (sh * frac).max(4.0).floor())
    } else {
        (4.0, 4.0)
    };
    let max_w = (sw - mx * 2.0).max(120.0);
    let max_h = (sh - my * 2.0).max(120.0);
    let w = req_w.min(max_w).floor();
    let h = req_h.min(max_h).floor();
    let x = ((sw - w) * 0.5).floor().max(mx);
    let y = ((sh - h) * 0.5).floor().max(my);
    [x, y, w, h]
}

/// Computes `(x, w)` for the top-center WAILA pill while strictly respecting the top-left
/// Power Strip (`4..=142`, safe `146`) and top-right Quest Card (`CARD_W=158 + 8 = 166`)
/// so WAILA NEVER overlaps either HUD panel even at `1280×720` (`sw = 427`) (`P0-27`).
#[allow(dead_code)]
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

/// Computes `(x, y, w)` for the top WAILA pill while respecting an arbitrary right-side reserve
/// (`166` for the standard Quest Card, or `sidebar_w + 6` when the full-height Quests Sidebar is
/// pinned). When the top corridor between Power Strip and Sidebar is narrower than `96 px`
/// (e.g. `1280×720` with pinned sidebar), drops cleanly below `fallback_y` left of the sidebar.
#[allow(dead_code)]
pub fn waila_layout_hud(
    sw: f32,
    text_w: f32,
    right_safe: f32,
    base_y: f32,
    fallback_y: f32,
) -> (f32, f32, f32) {
    waila_layout_hud_corridor(sw, text_w + 30.0, 146.0, right_safe, base_y, fallback_y)
}

/// Computes `(x, y, w)` for any top-center WAILA pill (1-line block, 2-line machine, or visual
/// mob pill) while strictly respecting dynamic `left_safe` and `right_safe` corridors.
/// Drops cleanly below `fallback_y` left of `right_safe` whenever the top lane is narrower than
/// the pill's comfortable width (`desired_w.min(96.0)`).
pub fn waila_layout_hud_corridor(
    sw: f32,
    desired_w: f32,
    left_safe: f32,
    right_safe: f32,
    base_y: f32,
    fallback_y: f32,
) -> (f32, f32, f32) {
    let top_lane_w = sw - left_safe - right_safe;
    let min_lane = desired_w.clamp(52.0, 96.0);
    if top_lane_w >= min_lane {
        let max_w = top_lane_w.min(204.0);
        let min_w = min_lane.min(max_w);
        let w = desired_w.clamp(min_w, max_w).floor();
        let centered = ((sw - w) * 0.5).floor();
        let right_limit = (sw - right_safe - w).max(left_safe);
        let x = centered.clamp(left_safe, right_limit).floor();
        return (x, base_y, w);
    }
    let free_w = (sw - right_safe - 8.0).max(52.0);
    let max_w = free_w.min(184.0);
    let min_w = min_lane.min(max_w);
    let w = desired_w.clamp(min_w, max_w).floor();
    let x = ((sw - right_safe - w) * 0.5)
        .clamp(4.0, (sw - right_safe - w - 4.0).max(4.0))
        .floor();
    (x, fallback_y.max(base_y), w)
}

/// Whole sentences emitted in English by the server, mapped cleanly into French while preserving
/// every numeric figure in order.
const SENTENCES: &[(&str, &str)] = &[
    ("Legacy block. No crafting recipe.", "Ancien bloc sans fabrication."),
    ("Nine units of Voltite Dust.", "Neuf unités de poudre de voltite."),
    ("Build a raised walkway.", "Crée une passerelle en hauteur."),
    (
        "Display this trophy on your island.",
        "Expose ce trophée sur ton île.",
    ),
    ("Mine with a Vein Breaker.", "Mine avec un Briseur de Filon."),
    ("Use an iron pickaxe or better.", "Pioche en fer ou mieux."),
    ("Mine with a Starbore Drill.", "Mine avec la Foreuse Stellaire."),
    (
        "Place a drill on top for Raw Voltite.",
        "Pose une foreuse dessus pour extraire de la voltite brute.",
    ),
    (
        "Place a drill on top for Raw Uranium.",
        "Pose une foreuse dessus pour extraire de l'uranium brut.",
    ),
    (
        "Place a drill on top for Raw Gold.",
        "Pose une foreuse dessus pour extraire de l'or brut.",
    ),
    (
        "Place a drill on top for Raw Copper.",
        "Pose une foreuse dessus pour extraire du cuivre brut.",
    ),
    (
        "Place a drill on top for Raw Iron.",
        "Pose une foreuse dessus pour extraire du fer brut.",
    ),
    (
        "Place a drill on top for Cobblestone.",
        "Pose une foreuse dessus pour extraire des pierres.",
    ),
    (
        "Place a drill on top for Coal.",
        "Pose une foreuse dessus pour extraire du charbon.",
    ),
    (
        "The heart of your island. Bring it what it needs to grow your island.",
        "Cœur de ton île · Livre pour l'agrandir.",
    ),
    (
        "Inlaid energy plinth of the Homestead Core. Right-click to open the Core.",
        "Socle énergétique du Cœur · Clic droit pour ouvrir.",
    ),
    (
        "Containment pylon of the Homestead Core. Right-click to open the Core.",
        "Pylône du Cœur · Clic droit pour ouvrir.",
    ),
    (
        "Energy spire of the Homestead Core. Right-click to open the Core.",
        "Flèche du Cœur · Clic droit pour ouvrir.",
    ),
    (
        "Crafts automated drills, belts, processors and endgame machines.",
        "Fabrique foreuses, convoyeurs et machines.",
    ),
    (
        "Crafts mechanical and electronic components for advanced machines.",
        "Fabrique engrenages, moteurs et composants.",
    ),
    (
        "Crafts factory tools, beacons, jetpacks, weapons and armor.",
        "Fabrique outils, balises, jetpacks et armures.",
    ),
    (
        "Crafts nuclear reactor parts, Battery Cells and atomic explosives.",
        "Fabrique réacteurs, batteries et pièces atomiques.",
    ),
    (
        "Mines the deposit beneath it. Burns Coal, Charcoal or Logs: 1 Coal digs 8 ores.",
        "Fore le gisement dessous · 1 charbon = 8 minerais.",
    ),
    (
        "Drops you into the Wild, at a new spot each time. In the Wild, a Return Relay takes you home.",
        "T'envoie dans les Wilds · Relais de Retour pour rentrer.",
    ),
    (
        "Drops you into The Wilds, at a new spot each time. In The Wilds, a Return Relay takes you home.",
        "T'envoie dans les Wilds · Relais de Retour pour rentrer.",
    ),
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
        ("Water Pump", "Pompe à Eau"),
        ("Coolant Mixer", "Mélangeur Cryo"),
        ("Condenser", "Condenseur"),
        ("Belt exit blocked", "Sortie du convoyeur bloquée"),
        ("Missing input", "Entrée manquante"),
        ("Place on an Ore Deposit", "Pose sur un gisement"),
        ("Reactor overheating", "Surchauffe du réacteur"),
        ("Paused", "En pause"),
        ("Cryo buffer full", "Réserve du réacteur pleine"),
        ("Cryo tank full", "Cuve de cryo pleine"),
        ("Connect a Cryo outlet", "Relie la sortie cryo"),
        ("Needs Biomass. Cryo flows through pipes.", "Biomasse requise, cryo par tuyau"),
        ("Can't process this item", "Objet incompatible"),
        ("No Island Power", "Manque de courant"),
        ("Needs adjacent water", "Eau requise contre une face"),
        ("Needs Water pipe", "Raccorde un tuyau d'eau"),
        ("Not enough Water", "Débit d'eau insuffisant"),
        ("Needs Voltite Cell", "Cellule de Voltite requise"),
        ("Needs Coal or Charcoal", "Charbon requis"),
        ("Insert a Caged creature", "Insère une créature en cage"),
        ("Needs Island power", "Manque de courant d'île"),
        ("Needs fuel", "Manque de combustible"),
        ("Needs water", "Manque d'eau"),
        ("Output full", "Sortie pleine"),
        ("Place it over the void", "Pose-le au-dessus du vide"),
        ("Needs open sky above", "Dégage le ciel au-dessus"),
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

        // At 1280x720 with pinned right Quests sidebar (w=188 -> right_safe=194), WAILA drops below
        // Power Strip and NEVER overlaps either Power Strip or the pinned sidebar!
        let (sx, sy, sw_p) = waila_layout_hud(427.0, 160.0, 194.0, 4.0, 45.0);
        assert!(sy >= 45.0, "narrow pinned WAILA must drop below power strip");
        assert!(sx >= 4.0 && sx + sw_p <= 427.0 - 194.0 + 0.5, "WAILA overlaps pinned sidebar");

        // At 1920x1080 with pinned right Quests sidebar (w=224 -> right_safe=230), WAILA fits top-center!
        let (hx, hy, hw_p) = waila_layout_hud(640.0, 160.0, 230.0, 4.0, 45.0);
        assert_eq!(hy, 4.0);
        assert!(hx >= 146.0 && hx + hw_p <= 640.0 - 230.0 + 0.5);

        // Smart TV 5% overscan safe margin (`ADR-0019`)
        horizon_os::set_tv_mode(true, 5);
        let [tx, ty, tw, th] = clamp_modal_rect(640.0, 360.0, 620.0, 340.0);
        assert!(tx >= 32.0, "tv modal left {tx} violates 5% overscan");
        assert!(ty >= 18.0, "tv modal top {ty} violates 5% overscan");
        assert!(tx + tw <= 608.0, "tv modal right {} violates 5% overscan", tx + tw);
        assert!(ty + th <= 342.0, "tv modal bottom {} violates 5% overscan", ty + th);
        horizon_os::set_tv_mode(false, 0);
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
