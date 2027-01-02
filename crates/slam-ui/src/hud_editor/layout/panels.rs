//! The top bar, the left panel and what is about the canvas.

use slam_render::Color;
use slam_text::Icon;

use super::{
    Build, COMPONENT, EditorLayout, LEFT_W, Layer, PLAY_H, Paint, TOOLS_H, TOOLS_TOP, TOP_H, rect,
};
use crate::hud_editor::catalogue::{CATALOGUE, Control, Sample, Setting, settings_of};
use crate::hud_editor::{FieldId, Id, Num, Picked, Snapshot, component_name_key};
use crate::hud_layout::LayoutElement;
use crate::menu::Rect;
use crate::theme::faded;

/// A number of an element as its field shows it.
pub(crate) fn number_of(num: Num, e: &LayoutElement) -> f64 {
    let value = match num {
        Num::X => e.position[0],
        Num::Y => e.position[1],
        Num::Size => e.scale[0].abs(),
        Num::Rotation => e.rotation,
        Num::Opacity => e.alpha * 100.0,
        Num::Setting(at) => {
            return match settings_of(e).get(usize::from(at)) {
                Some(Setting {
                    key,
                    control: Control::Number { default, .. },
                    ..
                }) => e
                    .properties
                    .get(*key)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(*default),
                _ => 0.0,
            };
        }
        Num::Colour(at, channel) => {
            let setting = settings_of(e).get(usize::from(at));
            let picked = setting.map(|setting| colour_of(setting, Some(e), None));
            let hsv = picked.map_or([0.0; 3], |p| p.hsv);
            return hsv[usize::from(channel).min(2)].round();
        }
    };
    f64::from(value)
}

/// The colour `setting` of `element` has; `last` is the one the sliders set.
pub(crate) fn colour_of(
    setting: &Setting,
    element: Option<&LayoutElement>,
    last: Option<Picked>,
) -> Picked {
    let stored = element
        .and_then(|e| e.properties.get(setting.key))
        .and_then(serde_json::Value::as_str);
    let default = match setting.control {
        Control::Colour(Some(default)) => default,
        _ => "#FFFFFF",
    };
    Picked::of(stored.unwrap_or(default), last)
}

pub(super) fn top(b: &mut Build<'_>, layout: &mut EditorLayout, snapshot: &Snapshot) {
    let t = b.theme;
    let s = b.s;
    let width = layout.width;
    let height = TOP_H * s;
    let cy = height / 2.0;
    b.fill(rect(0.0, 0.0, width, height), t.bg[0], 0.0);
    let control = |x: f32, w: f32| rect(x, cy - 18.0 * s, w, 36.0 * s);
    let clear = faded(t.bg[2], 0.0);
    let dim = faded(t.text, 0.68);
    let off = faded(t.text, 0.28);

    let back = control(14.0 * s, 44.0 * s);
    b.button(back, Id::Exit, clear, 9.0);
    b.icon(Icon::ChevronLeft, back.centre(), 18.0 * s, t.text);
    let mut x = back.x + back.width + 6.0 * s;
    for (id, key) in [
        (Id::File, "hud-editor-file"),
        (Id::EditMenu, "hud-editor-edit"),
        (Id::ViewMenu, "hud-editor-view"),
    ] {
        let line = b.line(b.l.t(key), 15.0, 600, 160.0 * s);
        let r = control(x, line.layout.width() + 28.0 * s);
        b.button(r, id, clear, 9.0);
        b.centred(line, r, t.text);
        x += r.width + 4.0 * s;
    }
    x += 10.0 * s;
    b.fill(
        rect(x, 12.0 * s, s.max(1.0), height - 24.0 * s),
        t.bg[3],
        0.0,
    );
    x += 12.0 * s;
    for (id, on, redo) in [
        (Id::Undo, snapshot.can_undo, false),
        (Id::Redo, snapshot.can_redo, true),
    ] {
        let r = control(x, 40.0 * s);
        b.button(r, if on { id } else { Id::Ground }, clear, 9.0);
        arrow(b, r.centre(), redo, if on { t.text } else { off });
        x += r.width + 6.0 * s;
    }
    x += 14.0 * s;

    // From the right: Save, the preview's skin.
    let line = b.line(b.l.t("hud-editor-save"), 15.0, 650, 200.0 * s);
    let save = control(
        width - 14.0 * s - line.layout.width() - 32.0 * s,
        line.layout.width() + 32.0 * s,
    );
    b.button(save, Id::Save, t.primary, 9.0);
    b.centred(line, save, Color::WHITE);
    let mut right = save.x - 16.0 * s;
    if let Some(name) = snapshot.skins.get(snapshot.skin) {
        // A long skin name stays on one line, cut with "…" (ADR-0313).
        let line = b.line_cut(name, 14.5, 600, 210.0 * s);
        let w = (line.layout.width() + 46.0 * s).max(150.0 * s);
        let mut r = control(right - w, w);
        r.height = r.height.max(line.layout.height() + 8.0 * s);
        r.y = cy - r.height / 2.0;
        b.button(r, Id::Skin, t.bg[2], 9.0);
        let ly = cy - line.layout.height() / 2.0;
        b.put(line, [r.x + 14.0 * s, ly], t.text);
        let chevron = [r.x + r.width - 18.0 * s, cy];
        b.icon(Icon::Chevron, chevron, 14.0 * s, t.text);
        right = r.x - 12.0 * s;
        let label = b.line(b.l.t("hud-editor-preview-skin"), 14.0, 500, 170.0 * s);
        right -= label.layout.width();
        let ly = cy - label.layout.height() / 2.0;
        b.put(label, [right, ly], dim);
        right -= 16.0 * s;
    }

    // The name, with what is wrong under it.
    let room = (right - x).max(40.0 * s);
    let title = b.line_cut(&snapshot.title, 15.0, 700, room);
    let status = match snapshot.problem {
        Some(p) if snapshot.dialog.is_none() => Some((b.problem(p), t.error)),
        _ => snapshot
            .changed
            .then_some(("hud-editor-unsaved", t.warning)),
    };
    let status = status.map(|(key, colour)| (b.line(b.l.t(key), 12.0, 500, room), colour));
    let block = title.layout.height() + status.as_ref().map_or(0.0, |(l, _)| l.layout.height());
    let mut y = ((height - block) / 2.0).max(0.0);
    y += b.put(title, [x, y], t.text);
    if let Some((line, colour)) = status {
        b.put(line, [x, y], colour);
    }
    b.finish(layout, Layer::Top);
}

/// An undo or a redo arrow.
fn arrow(b: &mut Build<'_>, c: [f32; 2], redo: bool, colour: Color) {
    let s = b.s;
    let m = if redo { -1.0 } else { 1.0 };
    let p = |x: f32, y: f32| [c[0] + m * x * s, c[1] + y * s];
    let w = 2.0 * s;
    for (from, to) in [
        (p(-7.0, -3.0), p(4.0, -3.0)),
        (p(4.0, -3.0), p(7.0, 1.0)),
        (p(7.0, 1.0), p(4.0, 6.0)),
        (p(4.0, 6.0), p(-2.0, 6.0)),
        (p(-7.0, -3.0), p(-3.0, -7.0)),
        (p(-7.0, -3.0), p(-3.0, 1.0)),
    ] {
        b.segment(from, to, w, colour);
    }
}

pub(super) fn middle(
    b: &mut Build<'_>,
    layout: &mut EditorLayout,
    snapshot: &Snapshot,
    [x0, x1]: [f32; 2],
) {
    let t = b.theme;
    let s = b.s;
    let cy = (TOOLS_TOP + TOOLS_H / 2.0) * s;
    let name = match snapshot.aspect.name() {
        Some(name) => name,
        None => b.l.t("hud-editor-aspect-window"),
    };
    let line = b.line(name, 14.0, 600, 150.0 * s);
    let w = line.layout.width() + 46.0 * s;
    let h = (TOOLS_H * s).max(line.layout.height() + 8.0 * s);
    let aspect = rect(x1 - w, cy - h / 2.0, w, h);
    b.button(aspect, Id::Aspect, t.bg[2], 9.0);
    let ly = cy - line.layout.height() / 2.0;
    b.put(line, [aspect.x + 14.0 * s, ly], t.text);
    let chevron = [aspect.x + w - 18.0 * s, cy];
    b.icon(Icon::Chevron, chevron, 14.0 * s, t.text);
    let line = b.line(b.l.t("hud-editor-snap"), 14.0, 600, 220.0 * s);
    let w = line.layout.width() + 74.0 * s;
    let h = (TOOLS_H * s).max(line.layout.height() + 8.0 * s);
    let snap = rect(aspect.x - 12.0 * s - w, cy - h / 2.0, w, h);
    b.button(snap, Id::Snap, t.bg[2], 9.0);
    let ly = cy - line.layout.height() / 2.0;
    b.put(line, [snap.x + 14.0 * s, ly], t.text);
    let at = [snap.x + w - 48.0 * s, cy - 10.0 * s];
    toggle(b, at, snapshot.snapping);
    b.finish(layout, Layer::Bar);

    let canvas = layout.canvas_shown;
    let bar = rect(x0, canvas.y + canvas.height + 14.0 * s, x1 - x0, PLAY_H * s);
    b.fill(bar, t.bg[1], 12.0);
    // The results screen has no play to move through (ADR-0301).
    let timeline = snapshot.kind == super::super::EditorKind::Hud;
    let play = rect(bar.x + 8.0 * s, bar.y + 8.0 * s, 36.0 * s, 36.0 * s);
    if timeline {
        b.button(play, Id::Play, faded(t.bg[2], 0.0), 9.0);
    }
    layout.play = play;
    let mid = bar.y + bar.height / 2.0;
    layout.time_at = [play.x + play.width + 36.0 * s, mid];
    layout.length_at = [bar.x + bar.width - 36.0 * s, mid];
    let from = play.x + play.width + 72.0 * s;
    layout.seek = rect(
        from,
        mid - 10.0 * s,
        (bar.x + bar.width - 72.0 * s - from).max(1.0),
        20.0 * s,
    );
    if timeline {
        b.push(layout.seek, Id::Seek, Paint::Area);
    }
    if t.hotkey_hints {
        hints(b, bar);
    }
    b.finish(layout, Layer::Under);
}

const HINTS: [(&str, &str); 6] = [
    ("hud-editor-key-arrows", "hud-editor-hint-move"),
    ("hud-editor-key-shift", "hud-editor-hint-shift"),
    ("hud-editor-key-clone", "hud-editor-hint-clone"),
    ("hud-editor-key-undo", "hud-editor-hint-undo"),
    ("hud-editor-key-delete", "hud-editor-hint-delete"),
    ("hud-editor-key-panels", "hud-editor-hint-panels"),
];

/// The keys' hints under `bar`, on as many lines as they need.
fn hints(b: &mut Build<'_>, bar: Rect) {
    let t = b.theme;
    let s = b.s;
    let mut rows: Vec<(f32, Vec<_>)> = Vec::new();
    for (key, hint) in HINTS {
        let key = b.line(b.l.t(key), 12.0, 600, 120.0 * s);
        let hint = b.line(b.l.t(hint), 13.5, 500, 300.0 * s);
        let cap = (key.layout.width() + 16.0 * s).max(28.0 * s);
        let w = cap + 8.0 * s + hint.layout.width();
        match rows.last_mut() {
            Some((used, row)) if *used + 18.0 * s + w <= bar.width => {
                *used += 18.0 * s + w;
                row.push((cap, key, hint));
            }
            _ => rows.push((w, vec![(cap, key, hint)])),
        }
    }
    let mut y = bar.y + bar.height + 12.0 * s;
    for (used, row) in rows {
        let mut x = bar.x + (bar.width - used) / 2.0;
        let tall = row.iter().fold(0.0f32, |h, (_, k, v)| {
            h.max(k.layout.height()).max(v.layout.height())
        }) + 4.0 * s;
        for (cap, key, hint) in row {
            let c = rect(x, y, cap, tall);
            b.fill(c, t.bg[2], 5.0);
            b.centred(key, c, t.text);
            x += cap + 8.0 * s;
            let hy = y + (tall - hint.layout.height()) / 2.0;
            let w = hint.layout.width();
            b.put(hint, [x, hy], faded(t.text, 0.68));
            x += w + 18.0 * s;
        }
        y += tall + 4.0 * s;
    }
}

/// A toggle of 40x20 with its top left at `at`; what it is on takes the press.
pub(super) fn toggle(b: &mut Build<'_>, at: [f32; 2], on: bool) {
    let t = b.theme;
    let s = b.s;
    let track = rect(at[0], at[1], 40.0 * s, 20.0 * s);
    let colour = if on { t.primary } else { t.bg[4] };
    b.fill(track, colour, 10.0);
    let x = track.x + if on { 30.0 } else { 10.0 } * s;
    let knob = if on {
        Color::WHITE
    } else {
        faded(t.text, 0.68)
    };
    b.circle([x, track.y + 10.0 * s], 7.0 * s, knob, 0.0);
}

// ---- The left panel. ----

pub(super) fn left(b: &mut Build<'_>, layout: &mut EditorLayout, snapshot: &Snapshot) {
    let t = b.theme;
    let s = b.s;
    let w = LEFT_W * s;
    let top = TOP_H * s;
    b.fill(
        rect(0.0, top, w, layout.height - top),
        faded(t.bg[0], 0.96),
        0.0,
    );
    let x = 10.0 * s;
    let inner = w - 2.0 * x;
    let mut y = top + 12.0 * s;
    let ground = b.out.len();
    b.fill(rect(x, y, inner, 36.0 * s), t.bg[1], 10.0);
    let mut tab_h = 36.0 * s;
    for (i, key) in ["hud-editor-components", "hud-editor-layers"]
        .into_iter()
        .enumerate()
    {
        let layers = i == 1;
        let half = inner / 2.0;
        let r = rect(x + i as f32 * half, y, half, 36.0 * s);
        let on = layers == snapshot.layers_tab;
        let fill = if on { t.bg[3] } else { faded(t.bg[3], 0.0) };
        let ink = if on { t.text } else { faded(t.text, 0.68) };
        tab_h = tab_h.max(b.labelled(r, Id::Tab(layers), b.l.t(key), fill, ink));
    }
    b.out[ground].rect.height = tab_h;
    y += tab_h + 12.0 * s;
    if !snapshot.layers_tab {
        let r = rect(x, y, inner, 40.0 * s);
        let hint = b.l.t("hud-editor-search");
        b.field(
            r,
            FieldId::Search,
            snapshot,
            &snapshot.search,
            hint,
            36.0 * s,
        );
        b.icon(
            Icon::Search,
            [r.x + 20.0 * s, r.y + r.height / 2.0],
            15.0 * s,
            faded(t.text, 0.48),
        );
        y += r.height + 12.0 * s;
    }
    layout.left_view = rect(0.0, y, w, (layout.height - y - 8.0 * s).max(0.0));
    b.scrolls = true;
    let end = if snapshot.layers_tab {
        layers(b, layout, snapshot, [x, y, inner])
    } else {
        components(b, snapshot, [x, y, inner])
    };
    layout.left_content = end - y;
    b.finish(layout, Layer::Left);
}

/// A card of a group or of the layers, filled by `fill`; returns where the next goes.
pub(super) fn card(
    b: &mut Build<'_>,
    [x, y, w]: [f32; 3],
    fill: impl FnOnce(&mut Build<'_>, f32) -> f32,
) -> f32 {
    let colour = b.theme.bg[1];
    let at = b.push(
        rect(x, y, w, 0.0),
        Id::None,
        Paint::Fill {
            colour,
            radius: 12.0,
        },
    );
    let end = fill(b, y + 8.0 * b.s) + 8.0 * b.s;
    b.out[at].rect.height = end - y;
    end + 10.0 * b.s
}

/// A card's heading in capitals, with a count at its right.
pub(super) fn heading(
    b: &mut Build<'_>,
    title: &str,
    count: Option<usize>,
    [x, y, w]: [f32; 3],
) -> f32 {
    let s = b.s;
    let dim = faded(b.theme.text, 0.68);
    let mut room = w - 28.0 * s;
    if let Some(count) = count {
        let line = b.line(&count.to_string(), 12.0, 600, w);
        room -= line.layout.width() + 8.0 * s;
        let lx = x + w - 14.0 * s - line.layout.width();
        let faint = faded(b.theme.text, 0.48);
        b.put(line, [lx, y], faint);
    }
    let title = title.to_uppercase();
    y + b.text(&title, [x + 14.0 * s, y], room, (12.5, 700), dim) + 6.0 * s
}

fn components(b: &mut Build<'_>, snapshot: &Snapshot, [x, mut y, w]: [f32; 3]) -> f32 {
    let t = b.theme;
    let s = b.s;
    let needle = snapshot.search.trim().to_lowercase();
    let mut any = false;
    let mut wave = 0u8;
    for &group in snapshot.kind.groups() {
        let shown: Vec<usize> = (0..CATALOGUE.len())
            .filter(|&i| {
                let c = &CATALOGUE[i];
                c.group == group
                    && snapshot.kind.offers(c)
                    && (needle.is_empty()
                        || b.l.t(c.name_key).to_lowercase().contains(&needle)
                        || b.l.t(c.detail_key).to_lowercase().contains(&needle))
            })
            .collect();
        if shown.is_empty() {
            continue;
        }
        any = true;
        y = card(b, [x, y, w], |b, mut y| {
            y = heading(b, b.l.t(group.key()), Some(shown.len()), [x, y, w]);
            for i in shown {
                wave = wave.saturating_add(1);
                b.wave = wave;
                let c = &CATALOGUE[i];
                let tx = x + 116.0 * s;
                let tw = w - 116.0 * s - 12.0 * s;
                let name = b.line(b.l.t(c.name_key), 14.0, 600, tw);
                let detail = b.line(b.l.t(c.detail_key), 12.0, 500, tw);
                let block = name.layout.height() + detail.layout.height();
                let h = (58.0 * s).max(block + 12.0 * s);
                let r = rect(x + 6.0 * s, y, w - 12.0 * s, h);
                b.button(r, Id::Component(i as u8), t.bg[2], 10.0);
                let well = rect(r.x, r.y, 100.0 * s, h);
                b.fill(well, t.bg[0], 10.0);
                // Only the HUD's components have pictures, all in the mask's first 64.
                let pictured = 1u64
                    .checked_shl(i as u32)
                    .is_some_and(|bit| snapshot.components & bit != 0);
                if pictured {
                    let [pw, ph] = COMPONENT.map(|side| side * s);
                    let at = rect(well.x, well.y + (h - ph) / 2.0, pw, ph);
                    b.push(at, Id::None, Paint::Component(i as u8));
                } else if c.group.results_only() && snapshot.thumbnails {
                    // The results screen's components as it draws them (ADR-0313).
                    b.push(well, Id::None, Paint::Thumbnail(i as u8));
                } else {
                    sample(b, c.sample, well);
                }
                let mut ty = y + (h - block) / 2.0;
                ty += b.put(name, [tx, ty], t.text);
                b.put(detail, [tx, ty], faded(t.text, 0.48));
                y += h + 6.0 * s;
            }
            b.wave = 0;
            y
        });
    }
    if !any {
        let content = b.l.t("hud-editor-nothing-found");
        let faint = faded(t.text, 0.48);
        y += b.text(content, [x + 8.0 * s, y], w - 16.0 * s, (13.0, 500), faint);
    }
    y
}

fn sample(b: &mut Build<'_>, sample: Sample, r: Rect) {
    let t = b.theme;
    let s = b.s;
    let [cx, cy] = r.centre();
    match sample {
        Sample::Text(content) | Sample::Label(content) => {
            let content = if matches!(sample, Sample::Label(_)) {
                b.l.t(content)
            } else {
                content
            };
            let line = b.line(content, 13.0, 700, r.width - 6.0 * s);
            b.centred(line, r, t.text);
        }
        Sample::Bar => b.fill(
            rect(cx - 40.0 * s, cy - 4.0 * s, 80.0 * s, 8.0 * s),
            t.info,
            4.0,
        ),
        Sample::Pie => {
            b.circle([cx, cy], 14.0 * s, t.text, 2.0 * s);
            b.circle([cx, cy], 8.0 * s, faded(t.text, 0.5), 0.0);
        }
        Sample::Aim => {
            b.circle([cx, cy], 14.0 * s, t.text, 2.0 * s);
            let line = b.line("×", 15.0, 700, r.width);
            b.centred(line, r, t.info);
        }
        Sample::Image => {
            let frame = rect(cx - 17.0 * s, cy - 13.0 * s, 34.0 * s, 26.0 * s);
            b.fill(frame, t.bg[4], 5.0);
            b.circle([cx - 8.0 * s, cy - 5.0 * s], 3.0 * s, t.warning, 0.0);
            b.fill(
                rect(cx - 12.0 * s, cy + 3.0 * s, 24.0 * s, 5.0 * s),
                t.info,
                2.5,
            );
        }
        Sample::Meter => {
            let parts = [t.warning, t.success, t.info, t.success, t.warning];
            for (i, colour) in parts.into_iter().enumerate() {
                let w = 16.0 * s;
                let part = rect(cx - 40.0 * s + i as f32 * w, cy - 3.0 * s, w, 6.0 * s);
                b.fill(part, colour, 0.0);
            }
        }
        Sample::Box => b.fill(
            rect(cx - 28.0 * s, cy - 13.0 * s, 56.0 * s, 26.0 * s),
            Color::WHITE,
            7.0,
        ),
    }
}

fn layers(
    b: &mut Build<'_>,
    layout: &mut EditorLayout,
    snapshot: &Snapshot,
    [x, y, w]: [f32; 3],
) -> f32 {
    let t = b.theme;
    let s = b.s;
    let count = snapshot.elements.len();
    let rows = &mut layout.rows;
    let mut y = card(b, [x, y, w], |b, mut y| {
        y = heading(b, b.l.t("hud-editor-layers-top"), Some(count), [x, y, w]);
        for i in (0..count).rev() {
            let info = &snapshot.elements[i];
            b.wave = (count - i).min(255) as u8;
            let name = b.line(
                b.l.t(component_name_key(&info.element)),
                14.0,
                500,
                w - 116.0 * s,
            );
            let h = (36.0 * s).max(name.layout.height() + 12.0 * s);
            let r = rect(x + 6.0 * s, y, w - 12.0 * s, h);
            let fill = if info.selected {
                faded(t.primary, 0.22)
            } else {
                faded(t.bg[2], 0.0)
            };
            b.button(r, Id::Layer(i as u16), fill, 9.0);
            if info.selected {
                let mark = rect(r.x, r.y + 4.0 * s, 3.0 * s, h - 8.0 * s);
                b.fill(mark, t.primary, 1.5);
            }
            let dim = if info.element.visible { 1.0 } else { 0.5 };
            let ty = y + (h - name.layout.height()) / 2.0;
            b.put(name, [r.x + 10.0 * s, ty], faded(t.text, dim));
            let cy = y + h / 2.0;
            if info.empty {
                let c = [r.x + r.width - 74.0 * s, cy];
                b.icon(Icon::Warning, c, 15.0 * s, t.warning);
            }
            let eye = rect(r.x + r.width - 60.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s);
            b.button(eye, Id::Eye(i as u16), faded(t.bg[2], 0.0), 7.0);
            let ink = faded(t.text, if info.element.visible { 0.68 } else { 0.3 });
            let c = eye.centre();
            let icon = if info.element.visible {
                Icon::Eye
            } else {
                Icon::EyeOff
            };
            b.icon(icon, c, 17.0 * s, ink);
            let lock = rect(r.x + r.width - 30.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s);
            let fill = if info.locked {
                t.primary
            } else {
                faded(t.bg[2], 0.0)
            };
            b.button(lock, Id::Lock(i as u16), fill, 7.0);
            let ink = faded(t.text, if info.locked { 1.0 } else { 0.4 });
            b.icon(Icon::Lock, lock.centre(), 15.0 * s, ink);
            if snapshot.drop_at == Some(i) {
                let mark = rect(r.x, r.y - 2.0 * s, r.width, 3.0 * s);
                b.fill(mark, t.primary_light, 1.5);
            }
            rows.push((i, rect(r.x, r.y, r.width, h + 2.0 * s)));
            y += h + 2.0 * s;
        }
        b.wave = 0;
        y
    });
    let content = b.l.t("hud-editor-layers-hint");
    let dim = faded(t.text, 0.68);
    y += b.text(content, [x + 8.0 * s, y], w - 16.0 * s, (13.0, 500), dim);
    y + 8.0 * s
}
