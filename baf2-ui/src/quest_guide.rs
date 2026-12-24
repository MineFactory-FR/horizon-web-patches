//! The quest guide in the world: chevrons on the ground leading to the target, a halo on the
//! block to act on, a preview of the block to set down, a pointer and a shaft of light over a
//! far target, and an arrow in front of the player when the target is out of view.
//!
//! All of it is flat-coloured geometry (`WorldQuad`, `WorldLine`): the engine draws a model
//! only opaque, so the block to set down is previewed as a tinted volume, not as its model.

use crate::quest_hud::turn_angle;
use horizon_baf2_proto::{QuestWaypoint3D, StepVerb};
use mod_api::{WorldDepth, WorldLine, WorldQuad};

const AMBER: u32 = 0x00FF_B914;
const AMBER_LIGHT: u32 = 0x00FF_D447;
const AMBER_PALE: u32 = 0x00FF_E9A0;
const AMBER_DARK: u32 = 0x00B8_7A00;
const INK: u32 = 0x001A_1300;
/// The guide shows no farther than this, in blocks.
const MAX_DIST: f64 = 160.0;

/// `rgb` with alpha `alpha` (0 to 1).
fn with_alpha(rgb: u32, alpha: f64) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    (a << 24) | (rgb & 0x00FF_FFFF)
}

/// The six faces of the box from `lo` to `hi`.
fn push_box_faces(quads: &mut Vec<WorldQuad>, lo: [f64; 3], hi: [f64; 3], color: u32, depth: WorldDepth) {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let faces = [
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
        [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
    ];
    for face in faces {
        quads.push(WorldQuad::new(face, color, depth));
    }
}

/// The twelve edges of the box from `lo` to `hi`.
fn push_box_edges(lines: &mut Vec<WorldLine>, lo: [f64; 3], hi: [f64; 3], color: u32, width: f32, depth: WorldDepth) {
    let corner = |i: usize| {
        [
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        ]
    };
    for i in 0..8usize {
        for bit in [1usize, 2, 4] {
            if i & bit == 0 {
                lines.push(WorldLine::new(corner(i), corner(i | bit), color, width, depth));
            }
        }
    }
}

/// Corner brackets round the box from `lo` to `hi`: three short strokes at each corner.
fn push_brackets(lines: &mut Vec<WorldLine>, lo: [f64; 3], hi: [f64; 3], len: f64, color: u32, width: f32) {
    for i in 0..8usize {
        let at = [
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        ];
        for axis in 0..3usize {
            let inward = if i & (1 << axis) == 0 { len } else { -len };
            let mut to = at;
            to[axis] += inward;
            lines.push(WorldLine::new(at, to, color, width, WorldDepth::ThroughWalls));
        }
    }
}

/// Faces sorted far to near, so the near ones blend over the far ones (nothing writes depth).
fn far_first(faces: &mut [([[f64; 3]; 4], u32)], cam: [f64; 3]) {
    let dist2 = |face: &[[f64; 3]; 4]| {
        let mut c = [0.0; 3];
        for p in face {
            for k in 0..3 {
                c[k] += p[k] * 0.25;
            }
        }
        (c[0] - cam[0]).powi(2) + (c[1] - cam[1]).powi(2) + (c[2] - cam[2]).powi(2)
    };
    faces.sort_by(|a, b| dist2(&b.0).total_cmp(&dist2(&a.0)));
}

/// Adds the quest guide for `wp` to the frame's geometry. `cam` is the camera's position,
/// `cam_look` its heading and pitch in degrees when the engine gives them, `time_s` the game clock.
pub fn push_quest_guide(
    quads: &mut Vec<WorldQuad>,
    lines: &mut Vec<WorldLine>,
    cam: [f64; 3],
    cam_look: Option<(f32, f32)>,
    wp: &QuestWaypoint3D,
    time_s: f64,
) {
    let dx = wp.target[0] - cam[0];
    let dz = wp.target[2] - cam[2];
    let dist = (dx * dx + dz * dz).sqrt();
    if !dist.is_finite() || dist > MAX_DIST {
        return;
    }
    let block = [wp.target[0].floor(), wp.target[1].floor(), wp.target[2].floor()];
    let top = block[1] + 1.0;
    let centre = [block[0] + 0.5, block[2] + 0.5];
    let pulse = 0.5 + 0.5 * (time_s * 3.2).sin();
    let place = wp.step.verb == StepVerb::Place;

    // 1. Chevrons on the ground, running from the player to the target.
    if dist > 3.2 {
        let dir = [dx / dist, dz / dist];
        let perp = [-dir[1], dir[0]];
        let ground = (cam[1] - 1.62).min(wp.target[1] - 0.42) + 0.06;
        let spacing = 1.3;
        let phase = (time_s * 1.5) % spacing;
        let steps = ((dist - 2.4) / spacing).floor().clamp(0.0, 20.0) as i32;
        for i in 0..=steps {
            let d = 1.5 + phase + f64::from(i) * spacing;
            if d >= dist - 0.9 {
                break;
            }
            let c = [cam[0] + dir[0] * d, cam[2] + dir[1] * d];
            let fade = (1.0 - (d / dist) * 0.4).clamp(0.4, 1.0);
            let wave = 0.6 + 0.4 * ((time_s * 4.5 - f64::from(i) * 0.55).sin() * 0.5 + 0.5);
            // The chevron grows a little near the camera's feet so the path reads at a glance.
            let pt = |along: f64, across: f64, y: f64| [c[0] + dir[0] * along + perp[0] * across, y, c[1] + dir[1] * along + perp[1] * across];
            for (grow, y, color) in [
                (0.07, ground - 0.004, with_alpha(INK, 0.55 * fade * wave)),
                (0.0, ground, with_alpha(AMBER, 0.92 * fade * wave)),
            ] {
                let tip = pt(0.30 + grow, 0.0, y);
                let mid = pt(0.02 - grow, 0.0, y);
                quads.push(WorldQuad::new(
                    [tip, pt(-0.16, 0.36 + grow, y), pt(-0.34 - grow, 0.27 + grow, y), mid],
                    color,
                    WorldDepth::Tested,
                ));
                quads.push(WorldQuad::new(
                    [tip, mid, pt(-0.34 - grow, -0.27 - grow, y), pt(-0.16, -0.36 - grow, y)],
                    color,
                    WorldDepth::Tested,
                ));
            }
        }
    }

    // 2. The target block: a tinted volume where a block is to be set down, a faint glow on a
    //    block to act on, and corner brackets that show through walls either way.
    let (grow, fill) = if place {
        (-0.02, with_alpha(AMBER, 0.16 + 0.14 * pulse))
    } else {
        (0.012, with_alpha(AMBER_LIGHT, 0.07 + 0.08 * pulse))
    };
    let lo = [block[0] - grow, block[1] - grow, block[2] - grow];
    let hi = [block[0] + 1.0 + grow, top + grow, block[2] + 1.0 + grow];
    push_box_faces(quads, lo, hi, fill, WorldDepth::Tested);
    if place {
        push_box_edges(lines, lo, hi, with_alpha(AMBER_LIGHT, 0.9), 2.0, WorldDepth::ThroughWalls);
        // Two rings spreading on the ground: "here".
        for k in 0..2 {
            let t = (time_s * 0.6 + f64::from(k) * 0.5).fract();
            let half = 0.62 + t * 0.5;
            let y = block[1] + 0.03;
            let color = with_alpha(AMBER, (1.0 - t) * 0.85);
            let ring = [
                [centre[0] - half, y, centre[1] - half],
                [centre[0] + half, y, centre[1] - half],
                [centre[0] + half, y, centre[1] + half],
                [centre[0] - half, y, centre[1] + half],
            ];
            for j in 0..4 {
                lines.push(WorldLine::new(ring[j], ring[(j + 1) % 4], color, 2.0, WorldDepth::Tested));
            }
        }
    }
    let (blo, bhi) = (
        [block[0] - 0.04, block[1] - 0.04, block[2] - 0.04],
        [block[0] + 1.04, top + 0.04, block[2] + 1.04],
    );
    push_brackets(lines, blo, bhi, 0.27, with_alpha(INK, 0.8), 5.0);
    push_brackets(lines, blo, bhi, 0.27, with_alpha(AMBER, 1.0), 3.0);

    // 3. Over a target a few blocks away: a pointer that turns and bobs, sized to stay readable.
    // Close by, the label on screen says what to do there: the pointer makes way for it.
    let far = ((dist - 5.0) / 2.0).clamp(0.0, 1.0);
    if far > 0.02 {
        let size = (dist / 10.0).clamp(1.0, 3.2);
        let bob = (time_s * 2.4).sin() * 0.07 * size;
        let apex = [centre[0], top + 0.32 + bob, centre[1]];
        let base_y = apex[1] + 0.36 * size;
        let turn = time_s * 1.3;
        let corner = |i: usize| {
            let a = turn + (i as f64) * std::f64::consts::FRAC_PI_2;
            [centre[0] + 0.21 * size * a.cos(), base_y, centre[1] + 0.21 * size * a.sin()]
        };
        let mut sides: Vec<([[f64; 3]; 4], u32)> = (0..4)
            .map(|i| {
                let shade = if i % 2 == 0 { AMBER } else { AMBER_DARK };
                ([corner(i), corner((i + 1) % 4), apex, apex], with_alpha(shade, 0.92 * far))
            })
            .collect();
        far_first(&mut sides, cam);
        let cap = ([corner(0), corner(1), corner(2), corner(3)], with_alpha(AMBER_PALE, 0.92 * far));
        // The cap is behind the sides seen from below, in front of them seen from above.
        if cam[1] <= base_y {
            quads.push(WorldQuad::new(cap.0, cap.1, WorldDepth::ThroughWalls));
        }
        for (face, color) in sides {
            quads.push(WorldQuad::new(face, color, WorldDepth::ThroughWalls));
        }
        if cam[1] > base_y {
            quads.push(WorldQuad::new(cap.0, cap.1, WorldDepth::ThroughWalls));
        }
    }

    // 4. A shaft of light over a far target, seen from across the island.
    let shaft = ((dist - 12.0) / 6.0).clamp(0.0, 1.0);
    if shaft > 0.02 {
        let (y0, y1) = (top + 1.4, top + 30.0);
        for (half, color) in [
            (0.30, with_alpha(AMBER_LIGHT, 0.13 * shaft)),
            (0.10, with_alpha(AMBER_PALE, 0.22 * shaft)),
        ] {
            for (ax, az) in [(half, 0.0), (0.0, half)] {
                quads.push(WorldQuad::new(
                    [
                        [centre[0] - ax, y1, centre[1] - az],
                        [centre[0] - ax, y0, centre[1] - az],
                        [centre[0] + ax, y0, centre[1] + az],
                        [centre[0] + ax, y1, centre[1] + az],
                    ],
                    color,
                    WorldDepth::Tested,
                ));
            }
        }
    }

    // 5. The target is out of view: an arrow floats in front of the player and points the way.
    let Some((yaw, pitch)) = cam_look else {
        return;
    };
    if dist < 4.0 {
        return;
    }
    let off = turn_angle(f64::from(yaw), dx, dz).abs();
    let show = ((off - 0.8) / 0.3).clamp(0.0, 1.0);
    if show < 0.02 {
        return;
    }
    let (yaw_r, pitch_r) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    // Where the camera looks and its own "up": the arrow sits under the crosshair whatever the
    // pitch, so it never covers what the player aims at. It stays flat and points in the world.
    let look = [-yaw_r.sin() * pitch_r.cos(), -pitch_r.sin(), yaw_r.cos() * pitch_r.cos()];
    let up = [-yaw_r.sin() * pitch_r.sin(), pitch_r.cos(), yaw_r.cos() * pitch_r.sin()];
    let dir = [dx / dist, dz / dist];
    let perp = [-dir[1], dir[0]];
    let slide = 0.04 * (time_s * 5.0).sin();
    let c = [
        cam[0] + look[0] * 1.7 - up[0] * 0.56,
        cam[1] + look[1] * 1.7 - up[1] * 0.56,
        cam[2] + look[2] * 1.7 - up[2] * 0.56,
    ];
    let pt = |along: f64, across: f64, y: f64| {
        [
            c[0] + dir[0] * (along + slide) + perp[0] * across,
            y,
            c[2] + dir[1] * (along + slide) + perp[1] * across,
        ]
    };
    let (tail, neck, tip, shaft_half, head_half) = (-0.24, 0.03, 0.27, 0.05, 0.15);
    let (y_top, y_bot) = (c[1], c[1] - 0.04);
    // The arrow's outline seen from above, in order round it.
    let outline = [
        (tail, -shaft_half),
        (neck, -shaft_half),
        (neck, -head_half),
        (tip, 0.0),
        (neck, head_half),
        (neck, shaft_half),
        (tail, shaft_half),
    ];
    let mut walls: Vec<([[f64; 3]; 4], u32)> = (0..outline.len())
        .map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            (
                [pt(a.0, a.1, y_top), pt(a.0, a.1, y_bot), pt(b.0, b.1, y_bot), pt(b.0, b.1, y_top)],
                with_alpha(AMBER_DARK, 0.95 * show),
            )
        })
        .collect();
    far_first(&mut walls, cam);
    for (face, color) in walls {
        quads.push(WorldQuad::new(face, color, WorldDepth::ThroughWalls));
    }
    let top_color = with_alpha(AMBER, 0.97 * show);
    quads.push(WorldQuad::new(
        [
            pt(tail, -shaft_half, y_top),
            pt(tail, shaft_half, y_top),
            pt(neck, shaft_half, y_top),
            pt(neck, -shaft_half, y_top),
        ],
        top_color,
        WorldDepth::ThroughWalls,
    ));
    quads.push(WorldQuad::new(
        [pt(neck, -head_half, y_top), pt(neck, head_half, y_top), pt(tip, 0.0, y_top), pt(tip, 0.0, y_top)],
        top_color,
        WorldDepth::ThroughWalls,
    ));
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        lines.push(WorldLine::new(
            pt(a.0, a.1, y_top),
            pt(b.0, b.1, y_top),
            with_alpha(INK, 0.9 * show),
            2.0,
            WorldDepth::ThroughWalls,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_baf2_proto::QuestStep;

    fn guide(cam: [f64; 3], yaw: Option<f32>, target: [f64; 3], verb: StepVerb) -> (Vec<WorldQuad>, Vec<WorldLine>) {
        guide_at_pitch(cam, yaw, 20.0, target, verb)
    }

    fn guide_at_pitch(
        cam: [f64; 3],
        yaw: Option<f32>,
        pitch: f32,
        target: [f64; 3],
        verb: StepVerb,
    ) -> (Vec<WorldQuad>, Vec<WorldLine>) {
        let wp = QuestWaypoint3D::step(target, QuestStep::new(verb, "baf2:burner_drill"));
        let (mut quads, mut lines) = (Vec::new(), Vec::new());
        push_quest_guide(&mut quads, &mut lines, cam, yaw.map(|yaw| (yaw, pitch)), &wp, 3.7);
        (quads, lines)
    }

    fn finite(quads: &[WorldQuad], lines: &[WorldLine]) -> bool {
        quads.iter().all(|q| q.corners.iter().flatten().all(|v| v.is_finite()))
            && lines.iter().all(|l| l.from.iter().chain(l.to.iter()).all(|v| v.is_finite()) && l.width > 0.0)
    }

    #[test]
    fn the_guide_draws_finite_geometry_at_every_distance() {
        // The engine refuses a whole batch for one bad coordinate: none may slip in, on the
        // target, far from it, or beyond the guide's range.
        for dz in [0.0, 0.4, 2.0, 5.0, 14.0, 60.0, 159.0, 400.0] {
            for yaw in [None, Some(0.0), Some(180.0), Some(-93.0)] {
                for verb in [StepVerb::Place, StepVerb::Open] {
                    for pitch in [-90.0, -35.0, 0.0, 30.0, 90.0] {
                        let (quads, lines) =
                            guide_at_pitch([0.5, 66.62, 0.5], yaw, pitch, [0.5, 65.5, 0.5 + dz], verb);
                        assert!(finite(&quads, &lines), "bad geometry at {dz} blocks, yaw {yaw:?}, pitch {pitch}");
                        assert_eq!(quads.is_empty() && lines.is_empty(), dz > MAX_DIST);
                    }
                }
            }
        }
    }

    #[test]
    fn a_block_to_set_down_gets_its_preview_and_any_target_its_brackets() {
        let cam = [0.5, 66.62, 0.5];
        let (_, open_lines) = guide(cam, Some(0.0), [0.5, 65.5, 2.5], StepVerb::Open);
        let (_, place_lines) = guide(cam, Some(0.0), [0.5, 65.5, 2.5], StepVerb::Place);
        // Brackets: 8 corners, 3 strokes, drawn twice (dark rim, amber).
        assert_eq!(open_lines.len(), 48);
        // The preview adds the box's 12 edges and two rings of 4.
        assert_eq!(place_lines.len(), 48 + 12 + 8);
    }

    #[test]
    fn the_arrow_shows_only_while_the_target_is_out_of_view() {
        let cam = [0.5, 66.62, 0.5];
        // Yaw 0 looks south (+Z): the target is straight ahead, then straight behind.
        let (ahead, _) = guide(cam, Some(0.0), [0.5, 65.5, 20.5], StepVerb::Open);
        let (behind, _) = guide(cam, Some(0.0), [0.5, 65.5, -19.5], StepVerb::Open);
        let through = |quads: &[WorldQuad]| quads.iter().filter(|q| q.depth == WorldDepth::ThroughWalls).count();
        // Ahead: only the pointer over the target shows through walls (4 sides and a cap).
        assert_eq!(through(&ahead), 5);
        // Behind: the arrow's 7 walls and 2 top faces join it.
        assert_eq!(through(&behind), 5 + 9);
        // Without the camera's heading there is no arrow, and nothing breaks.
        let (blind, _) = guide(cam, None, [0.5, 65.5, -19.5], StepVerb::Open);
        assert_eq!(through(&blind), 5);
    }

    #[test]
    fn the_arrow_stays_under_the_crosshair_whatever_the_pitch() {
        // Looking at the ground or at the sky, the arrow must not cover what the player aims at:
        // it sits ahead of the camera and below its line of sight.
        let cam = [0.5, 66.62, 0.5];
        for pitch in [-70.0_f32, -20.0, 0.0, 30.0, 70.0] {
            let (with, _) = guide_at_pitch(cam, Some(0.0), pitch, [0.5, 65.5, -19.5], StepVerb::Open);
            let (without, _) = guide_at_pitch(cam, None, pitch, [0.5, 65.5, -19.5], StepVerb::Open);
            let arrow = &with[without.len()..];
            assert_eq!(arrow.len(), 9);
            let p = f64::from(pitch).to_radians();
            // Yaw 0: the camera looks along (0, -sin p, cos p), its "up" is (0, cos p, sin p).
            for quad in arrow {
                for corner in quad.corners {
                    let rel = [corner[0] - cam[0], corner[1] - cam[1], corner[2] - cam[2]];
                    let ahead = -rel[1] * p.sin() + rel[2] * p.cos();
                    let above = rel[1] * p.cos() + rel[2] * p.sin();
                    assert!(ahead > 1.0, "pitch {pitch}: {ahead} blocks ahead");
                    assert!(above < -0.2, "pitch {pitch}: {above} above the line of sight");
                }
            }
        }
    }
}
