//! The menus and the dialogs, over everything.

use slam_render::Color;
use slam_text::Icon;

use super::{Build, EditorLayout, Layer, Paint, rect};
use crate::hud_editor::menus::{Command, Dialog, Entry, MenuKind, Text, Way, entries, sub_entries};
use crate::hud_editor::{FieldId, Id, Snapshot, Source};
use crate::menu::Rect;
use crate::menu::view::Line;
use crate::theme::faded;

/// The item of the screen that opens `kind`.
fn opener(layout: &EditorLayout, kind: MenuKind) -> Option<Rect> {
    let id = match kind {
        MenuKind::File => Id::File,
        MenuKind::Edit => Id::EditMenu,
        MenuKind::View => Id::ViewMenu,
        MenuKind::Aspect => Id::Aspect,
        MenuKind::Skin => Id::Skin,
        MenuKind::Setting(at) => Id::Choice(at),
        MenuKind::Context(_) => return None,
    };
    layout
        .layers
        .iter()
        .flatten()
        .find(|i| i.id == id)
        .map(|i| i.rect)
}

/// An entry's texts and height.
struct Row {
    entry: Entry,
    label: Line,
    keys: Line,
    height: f32,
}

/// The rows of a panel and its width.
fn measure(b: &mut Build<'_>, list: Vec<Entry>) -> (Vec<Row>, f32) {
    let s = b.s;
    let mut width = 220.0 * s;
    let rows: Vec<Row> = list
        .into_iter()
        .map(|entry| {
            let content = match &entry.text {
                Text::Key(key) => b.l.t(key).to_owned(),
                Text::Name(name) => name.to_string(),
            };
            let label = b.line(&content, 14.0, 500, 300.0 * s);
            let keys = b.line(entry.shortcut, 12.5, 500, 100.0 * s);
            let mark = if entry.mark.is_some() { 26.0 } else { 0.0 };
            width = width.max(label.layout.width() + keys.layout.width() + (mark + 60.0) * s);
            let height = (34.0 * s).max(label.layout.height() + 8.0 * s);
            Row {
                entry,
                label,
                keys,
                height,
            }
        })
        .collect();
    (rows, width)
}

fn height_of(rows: &[Row], s: f32) -> f32 {
    rows.iter()
        .map(|r| r.height + if r.entry.separated { 9.0 * s } else { 0.0 })
        .sum::<f32>()
        + 12.0 * s
}

/// A panel of entries in `area`; returns the box of the row with its submenu open.
fn panel(
    b: &mut Build<'_>,
    area: Rect,
    rows: Vec<Row>,
    sub: bool,
    open: Option<usize>,
) -> Option<Rect> {
    let t = b.theme;
    let s = b.s;
    let edge = s.max(1.0);
    b.scrolls = false;
    b.push(
        rect(
            area.x - edge,
            area.y - edge,
            area.width + 2.0 * edge,
            area.height + 2.0 * edge,
        ),
        Id::None,
        Paint::Panel {
            colour: t.bg[4],
            radius: 12.0,
        },
    );
    b.push(
        area,
        Id::Ground,
        Paint::Fill {
            colour: t.bg[2],
            radius: 11.0,
        },
    );
    b.scrolls = !sub;
    let mut opened = None;
    let mut y = area.y + 6.0 * s;
    for (i, row) in rows.into_iter().enumerate() {
        if row.entry.separated {
            let line = rect(area.x + 12.0 * s, y + 4.0 * s, area.width - 24.0 * s, edge);
            b.fill(line, t.bg[4], 0.0);
            y += 9.0 * s;
        }
        let r = rect(area.x + 6.0 * s, y, area.width - 12.0 * s, row.height);
        let at = i as u16;
        let id = if !row.entry.enabled {
            Id::Ground
        } else if sub {
            Id::SubEntry(at)
        } else {
            Id::Entry(at)
        };
        let held = open == Some(i);
        let fill = if held { t.bg[3] } else { faded(t.bg[3], 0.0) };
        b.button(r, id, fill, 8.0);
        if held {
            opened = Some(r);
        }
        let dim = if row.entry.enabled { 1.0 } else { 0.35 };
        let ink = if row.entry.danger { t.error } else { t.text };
        let cy = y + row.height / 2.0;
        let mut x = r.x + 10.0 * s;
        if let Some(on) = row.entry.mark {
            let c = [x + 7.0 * s, cy];
            let ring = if on { t.primary } else { faded(t.text, 0.4) };
            b.circle(c, 7.0 * s, ring, 1.5 * s);
            if on {
                b.circle(c, 3.5 * s, t.primary, 0.0);
            }
            x += 24.0 * s;
        }
        let ly = cy - row.label.layout.height() / 2.0;
        b.put(row.label, [x, ly], faded(ink, dim));
        if matches!(row.entry.command, Command::Sub(_)) {
            let c = [r.x + r.width - 14.0 * s, cy];
            b.icon(Icon::ChevronRight, c, 13.0 * s, faded(t.text, 0.68));
        } else if !row.entry.shortcut.is_empty() {
            let kx = r.x + r.width - 10.0 * s - row.keys.layout.width();
            let ky = cy - row.keys.layout.height() / 2.0;
            b.put(row.keys, [kx, ky], faded(t.text, 0.48 * dim));
        }
        y += row.height;
    }
    b.scrolls = false;
    opened
}

pub(super) fn menu(b: &mut Build<'_>, layout: &mut EditorLayout, snapshot: &Snapshot) {
    let s = b.s;
    let Some(menu) = snapshot.menu else {
        return;
    };
    let (w, h) = (layout.width, layout.height);
    let list = entries(snapshot, menu.kind);
    if list.is_empty() {
        return;
    }
    let open = menu
        .sub
        .and_then(|sub| list.iter().position(|e| e.command == Command::Sub(sub)));
    let (rows, width) = measure(b, list);
    let content = height_of(&rows, s);
    let margin = 8.0 * s;
    let tall = content.min(h - 2.0 * margin);
    let [x, y] = match menu.kind {
        MenuKind::Context(at) => at,
        kind => opener(layout, kind).map_or([margin; 2], |r| [r.x, r.y + r.height + 6.0 * s]),
    };
    let area = rect(
        x.min(w - width - margin).max(margin),
        y.min(h - tall - margin).max(margin),
        width,
        tall,
    );
    layout.menu_view = area;
    layout.menu_content = content;
    let opened = panel(b, area, rows, false, open);
    if let Some(sub) = menu.sub
        && let Some(row) = opened
    {
        let (rows, width) = measure(b, sub_entries(snapshot, sub));
        let tall = height_of(&rows, s);
        let right = area.x + area.width + 6.0 * s;
        let x = if right + width <= w - margin {
            right
        } else {
            (area.x - width - 6.0 * s).max(margin)
        };
        let sub_area = rect(
            x,
            (row.y - 6.0 * s).min(h - tall - margin).max(margin),
            width,
            tall,
        );
        panel(b, sub_area, rows, true, None);
    }
    b.finish(layout, Layer::Menu);
}

/// A card of the save dialog; returns where the next goes.
fn way_card(
    b: &mut Build<'_>,
    snapshot: &Snapshot,
    way: Way,
    chosen: bool,
    [x, y, w]: [f32; 3],
) -> f32 {
    let t = b.theme;
    let s = b.s;
    let (title, hint, field) = match way {
        Way::Skin => ("hud-editor-save-skin", "hud-editor-save-skin-warning", None),
        Way::Layout => (
            "hud-editor-save-layout",
            "hud-editor-save-layout-hint",
            Some(FieldId::NewLayout),
        ),
        Way::NewSkin => (
            "hud-editor-save-new-skin",
            "hud-editor-save-new-skin-hint",
            Some(FieldId::NewSkin),
        ),
    };
    let at = Way::ALL.iter().position(|o| *o == way).unwrap_or(0) as u8;
    let ground = b.out.len();
    let fill = if chosen { t.bg[3] } else { t.bg[2] };
    b.button(rect(x, y, w, 0.0), Id::Way(at), fill, 12.0);
    let dot = [x + 22.0 * s, y + 22.0 * s];
    let ring = if chosen {
        t.primary
    } else {
        faded(t.text, 0.4)
    };
    b.circle(dot, 8.0 * s, ring, 2.0 * s);
    if chosen {
        b.circle(dot, 4.0 * s, t.primary, 0.0);
    }
    let tx = x + 42.0 * s;
    let tw = w - 56.0 * s;
    let mut ty = y + 12.0 * s;
    ty += b.text(b.l.t(title), [tx, ty], tw, (15.0, 650), t.text);
    let warning = way == Way::Skin;
    let ink = if warning {
        t.warning
    } else {
        faded(t.text, 0.68)
    };
    ty += b.text(b.l.t(hint), [tx, ty + 2.0 * s], tw, (12.5, 500), ink) + 2.0 * s;
    if let Some(id) = field
        && chosen
    {
        ty += 8.0 * s;
        let r = rect(tx, ty, tw, 36.0 * s);
        b.field(r, id, snapshot, "", "", 12.0 * s);
        ty += r.height;
    }
    ty += 12.0 * s;
    b.out[ground].rect.height = ty - y;
    ty + 8.0 * s
}

pub(super) fn dialog(b: &mut Build<'_>, layout: &mut EditorLayout, snapshot: &Snapshot) {
    let t = b.theme;
    let s = b.s;
    let Some(dialog) = snapshot.dialog else {
        return;
    };
    let (w, h) = (layout.width, layout.height);
    let width = (560.0 * s).min(w - 24.0 * s);
    let x = (w - width) / 2.0;
    let scrim = Color {
        a: 0.6,
        ..Color::BLACK
    };
    b.fill(rect(0.0, 0.0, w, h), scrim, 0.0);
    let ground = b.out.len();
    b.push(
        rect(x, 0.0, width, 0.0),
        Id::Ground,
        Paint::Panel {
            colour: t.bg[1],
            radius: 18.0,
        },
    );
    let inner_x = x + 20.0 * s;
    let inner = width - 40.0 * s;
    let mut y = 18.0 * s;
    let (title, body) = match dialog {
        Dialog::Save { .. } => ("hud-editor-save-title", None),
        Dialog::Leave => ("hud-editor-leave-title", Some("hud-editor-leave-text")),
        Dialog::Revert => ("hud-editor-revert-title", Some("hud-editor-revert-text")),
    };
    y += b.text(b.l.t(title), [inner_x, y], inner, (20.0, 700), t.text) + 10.0 * s;
    if let Some(body) = body {
        let dim = faded(t.text, 0.68);
        y += b.text(b.l.t(body), [inner_x, y], inner, (14.0, 500), dim) + 12.0 * s;
    }
    if let Dialog::Save { way, skin } = dialog {
        let into_skin = matches!(snapshot.source, Source::Skin { .. }) && skin;
        for card in Way::ALL {
            if card == Way::Layout || into_skin {
                y = way_card(b, snapshot, card, card == way, [inner_x, y, inner]);
            }
        }
        if let Some(problem) = snapshot.problem {
            let content = b.l.t(b.problem(problem));
            y += b.text(content, [inner_x, y], inner, (13.0, 600), t.error) + 8.0 * s;
        }
    }
    let answers: &[&str] = match dialog {
        Dialog::Save { .. } => &["hud-editor-save", "hud-editor-cancel"],
        Dialog::Leave => &[
            "hud-editor-save",
            "hud-editor-leave-discard",
            "hud-editor-leave-stay",
        ],
        Dialog::Revert => &["hud-editor-revert-confirm", "hud-editor-cancel"],
    };
    let gap = 10.0 * s;
    let bw = (inner - gap * (answers.len() - 1) as f32) / answers.len() as f32;
    let mut bh = 42.0 * s;
    for (i, key) in answers.iter().enumerate() {
        let r = rect(inner_x + i as f32 * (bw + gap), y + 4.0 * s, bw, 42.0 * s);
        let fill = if i == 0 { t.primary } else { t.bg[3] };
        bh = bh.max(b.labelled(r, Id::Answer(i as u8), b.l.t(key), fill, t.text));
    }
    let tall = y + 4.0 * s + bh + 18.0 * s;
    // Everything was placed from the top of the window: down to the middle.
    let down = ((h - tall) / 2.0).max(0.0);
    for item in &mut b.out[ground..] {
        item.rect.y += down;
        if let Some(clip) = &mut item.clip {
            clip.y += down;
        }
    }
    b.out[ground].rect = rect(x, down, width, tall);
    b.finish(layout, Layer::Dialog);
}
