//! Paginate locally. Only an open home Core receives the latest move report
//! with live reconnection status (direct or bridged via belts/pipes <= 12 hops).
use super::*;
use crate::i18n::{item_label, tr};
use horizon_baf2_proto::CoreMoves;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_report(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    buttons: &mut Vec<HitButton>,
    mouse: [f32; 2],
    [x, y, w, h]: [f32; 4],
    report: &CoreMoves,
    page: usize,
    core_pos: Option<[i32; 3]>,
    fr: bool,
) {
    let count = report.links.len();
    let pending = report.links.iter().filter(|l| !l.repaired).count();
    let repaired = count.saturating_sub(pending);
    let per_page = ((h - 76.0) / 19.0).floor().max(1.0) as usize;
    let pages = (count + report.blocks.len()).div_ceil(per_page).max(1);
    let page = page.min(pages - 1);
    let link_summary = if count == 0 {
        tr(fr, "Aucun raccord rompu", "No broken links").to_owned()
    } else if pending == 0 {
        tr(fr, "Tous les raccords rétablis ✓", "All links restored ✓").to_owned()
    } else if repaired > 0 {
        format!(
            "{pending}/{count} {}",
            tr(fr, "raccords à refaire", "links left")
        )
    } else {
        format!(
            "{} {pending}",
            tr(fr, "Raccords à refaire", "Disconnected links")
        )
    };
    let title = format!(
        "{} {}   ·   {link_summary}   ·   {} {}",
        tr(fr, "Palier", "Tier"),
        report.tier,
        tr(fr, "Blocs déplacés", "Moved blocks"),
        report.blocks.len()
    );
    draw_scaled_text(
        draw,
        &title,
        [x + 10.0, y + 26.0],
        0.78,
        if count > 0 && pending == 0 {
            MC_GREEN_DARK
        } else {
            MC_TEXT_DARK
        },
        false,
        false,
    );
    let a = x + w * 0.44;
    let b = x + w * 0.725;
    for (col, text) in [
        (x + 10.0, tr(fr, "État / Bloc", "Status / Block")),
        (a, tr(fr, "Sortie / Avant", "Output / Before")),
        (b, tr(fr, "Entrée / Après", "Input / After")),
    ] {
        draw_scaled_text(draw, text, [col, y + 40.0], 0.72, MC_TEXT_SUB, false, false);
    }
    for i in 0..per_page {
        let n = page * per_page + i;
        let top = y + 50.0 + i as f32 * 19.0;
        let (name, from, to, color, coord_color) = if let Some(link) = report.links.get(n) {
            let kind = if link.fluid {
                tr(fr, "Tuyau", "Pipe")
            } else {
                tr(fr, "Objets", "Items")
            };
            if link.repaired {
                (
                    format!("✓ {kind} · {}", tr(fr, "Rétabli", "Restored")),
                    link.from,
                    link.to,
                    MC_GREEN_DARK,
                    MC_TEXT_SUB,
                )
            } else {
                (
                    format!("! {kind} · {}", tr(fr, "À refaire", "Reconnect")),
                    link.from,
                    link.to,
                    MC_AMBER_DARK,
                    MC_TEXT_DARK,
                )
            }
        } else if let Some(block) = report.blocks.get(n - count) {
            draw_item_id(host, draw, &block.id, [x + 10.0, top + 2.0], 14.0);
            (
                item_label(host, fr, &block.id),
                block.from,
                block.to,
                MC_TEXT_DARK,
                MC_TEXT_DARK,
            )
        } else {
            break;
        };
        draw_mc_divider(draw, x + 10.0, top, w - 20.0);
        let label_x = if n < count { x + 10.0 } else { x + 28.0 };
        let text = truncate_str(&name, ((a - label_x - 6.0) / 4.6).max(5.0) as usize);
        draw_scaled_text(
            draw,
            &text,
            [label_x, top + 6.0],
            0.75,
            color,
            false,
            false,
        );
        for (col, pos) in [(a, from), (b, to)] {
            let [px, py, pz] = pos;
            let text = format!("{px}  {py}  {pz}");
            let scale = 0.76_f32
                .min((w * 0.24 - 4.0) / scaled_text_width(draw, &text, 1.0, false).max(1.0));
            draw_scaled_text(
                draw,
                &text,
                [col, top + 6.0],
                scale,
                coord_color,
                false,
                false,
            );
        }
    }
    let footer = y + h - 25.0;
    let back_w = 90.0;
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 10.0, footer, back_w, 18.0],
        tr(fr, "Retour au Cœur", "Back to Core"),
        BxButtonStyle::Secondary,
        false,
        Some(ButtonAction::CoreMovesPage(None)),
    );
    let clear_label = tr(fr, "Effacer le bilan", "Clear report");
    let clear_w = (scaled_text_width(draw, clear_label, 0.78, false).ceil() + 14.0).clamp(84.0, 112.0);
    draw_bx_button(
        draw,
        buttons,
        mouse,
        [x + 10.0 + back_w + 6.0, footer, clear_w, 18.0],
        clear_label,
        if pending == 0 {
            BxButtonStyle::PrimaryGreen
        } else {
            BxButtonStyle::Secondary
        },
        core_pos.is_none(),
        core_pos.map(ButtonAction::DismissCoreMoves),
    );
    if pages > 1 {
        draw_scaled_text(
            draw,
            &format!("{} / {}", page + 1, pages),
            [x + w - 97.0, footer + 6.0],
            0.76,
            MC_TEXT_DARK,
            false,
            false,
        );
        for (dx, label, next, disabled) in [
            (132.0, "<", page.saturating_sub(1), page == 0),
            (38.0, ">", page + 1, page + 1 == pages),
        ] {
            draw_bx_button(
                draw,
                buttons,
                mouse,
                [x + w - dx, footer, 28.0, 18.0],
                label,
                BxButtonStyle::Secondary,
                disabled,
                Some(ButtonAction::CoreMovesPage(Some(next))),
            );
        }
    }
}
