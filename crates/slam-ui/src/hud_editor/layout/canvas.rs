//! What is drawn over the picture: the elements' boxes, the selection with its handles, the
//! snap lines and the rubber band.

use slam_render::Color;

use super::{Build, EditorLayout, HANDLE, Layer, Paint, rect};
use crate::hud_editor::labels::NAME_SLOT;
use crate::hud_editor::{Guide, Held, Id, Snapshot, component_name_key, component_of};
use crate::hud_layout::Anchor;
use crate::menu::Rect;
use crate::theme::faded;

/// The corner handles and the two rotation handles of a selection's `bounds` (canvas
/// pixels), in window pixels.
pub(super) fn handles(bounds: Rect, canvas: Rect, s: f32) -> [(Held, [f32; 2]); 6] {
    let x0 = canvas.x + bounds.x;
    let y0 = canvas.y + bounds.y;
    let (x1, y1) = (x0 + bounds.width, y0 + bounds.height);
    let out = 14.0 * s;
    [
        (Held::Scale(Anchor::TopLeft), [x0, y0]),
        (Held::Scale(Anchor::TopRight), [x1, y0]),
        (Held::Scale(Anchor::BottomLeft), [x0, y1]),
        (Held::Scale(Anchor::BottomRight), [x1, y1]),
        (Held::Rotate, [x0 - out, y0 - out]),
        (Held::Rotate, [x0 - out, y1 + out]),
    ]
}

pub(super) fn canvas(b: &mut Build<'_>, layout: &mut EditorLayout, snapshot: &Snapshot) {
    let t = b.theme;
    let s = b.s;
    let area = layout.canvas_settled();
    let at = |p: [f32; 2]| [area.x + p[0], area.y + p[1]];
    let dash = faded(t.text, 0.35);
    for (i, info) in snapshot.elements.iter().enumerate() {
        let quad = info.quad.map(at);
        if info.empty {
            // Nothing is drawn: a plate says so where it would be.
            let name = b.l.t(component_name_key(&info.element));
            let content =
                b.l.t(match component_of(&info.element) {
                    Some(_) => "hud-editor-empty-plate",
                    None => "hud-editor-undrawn-plate",
                })
                .replace(NAME_SLOT, name);
            let line = b.line(&content, 13.0, 650, 160.0 * s);
            let (w, h) = (
                line.layout.width() + 24.0 * s,
                line.layout.height() + 20.0 * s,
            );
            let origin = at(info.origin);
            let [fx, fy] = info.element.origin.fraction();
            let plate = rect(
                (origin[0] - fx * w).clamp(area.x, (area.x + area.width - w).max(area.x)),
                (origin[1] - fy * h).clamp(area.y, (area.y + area.height - h).max(area.y)),
                w,
                h,
            );
            b.push(
                plate,
                Id::Plate(i as u16),
                Paint::Fill {
                    colour: Color {
                        a: 0.14,
                        ..t.warning
                    },
                    radius: 6.0,
                },
            );
            b.push(
                plate,
                Id::None,
                Paint::Dashed {
                    quad: corners(plate),
                    colour: t.warning,
                },
            );
            b.centred(line, plate, t.warning);
        } else if !info.selected && info.quad[0] != info.quad[2] {
            b.push(
                Rect::default(),
                Id::None,
                Paint::Dashed { quad, colour: dash },
            );
        }
    }
    for guide in snapshot.guides.into_iter().flatten() {
        let (from, to) = match guide {
            Guide::X(x) => (at([x, 0.0]), at([x, snapshot.canvas.height])),
            Guide::Y(y) => (at([0.0, y]), at([snapshot.canvas.width, y])),
        };
        b.segment(from, to, s.max(1.0), faded(t.primary_light, 0.9));
    }
    if let Some([anchor, origin]) = snapshot.tether {
        b.segment(at(anchor), at(origin), s.max(1.0), faded(t.primary, 0.8));
        b.circle(at(anchor), 4.0 * s, t.primary, 0.0);
        b.circle(at(origin), 3.0 * s, t.primary_light, 0.0);
    }
    if let Some(bounds) = snapshot.bounds {
        let [x, y] = at([bounds.x, bounds.y]);
        let r = rect(x, y, bounds.width, bounds.height);
        b.fill(r, faded(t.primary, 0.12), 0.0);
        let q = corners(r);
        for k in 0..4 {
            b.segment(q[k], q[(k + 1) % 4], 2.0 * s, t.primary);
        }
        for (held, point) in handles(bounds, area, s) {
            if held == Held::Rotate {
                b.circle(point, 6.0 * s, Color::WHITE, 2.0 * s);
            } else {
                let side = HANDLE * s;
                b.fill(
                    rect(point[0] - side / 2.0, point[1] - side / 2.0, side, side),
                    Color::WHITE,
                    2.0,
                );
            }
        }
        if let Some(first) = &snapshot.first {
            let name = if snapshot.selection.count > 1 {
                b.l.count(snapshot.selection.count)
            } else {
                b.l.t(component_name_key(first))
            };
            let line = b.line(name, 12.5, 700, 220.0 * s);
            let (w, h) = (
                line.layout.width() + 16.0 * s,
                line.layout.height() + 4.0 * s,
            );
            // Below the box, or above it at the canvas's foot.
            let mut y = r.y + r.height + 6.0 * s;
            if y + h > area.y + area.height {
                y = r.y - h - 6.0 * s;
            }
            let tag = rect(
                (r.x - 8.0 * s).clamp(area.x, (area.x + area.width - w).max(area.x)),
                y,
                w,
                h,
            );
            b.fill(tag, t.primary, 6.0);
            b.centred(line, tag, Color::WHITE);
        }
    }
    if let Some([a, c]) = snapshot.rubber {
        let [x0, y0] = at([a[0].min(c[0]), a[1].min(c[1])]);
        let r = rect(x0, y0, (a[0] - c[0]).abs(), (a[1] - c[1]).abs());
        b.fill(r, faded(t.primary, 0.18), 0.0);
        b.push(
            r,
            Id::None,
            Paint::Dashed {
                quad: corners(r),
                colour: t.primary_light,
            },
        );
    }
    b.finish(layout, Layer::Canvas);
}

fn corners(r: Rect) -> [[f32; 2]; 4] {
    [
        [r.x, r.y],
        [r.x + r.width, r.y],
        [r.x + r.width, r.y + r.height],
        [r.x, r.y + r.height],
    ]
}
