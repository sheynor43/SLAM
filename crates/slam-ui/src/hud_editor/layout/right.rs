//! The right panel: what is selected, its place, look, settings and sprites.

use slam_render::Color;
use slam_text::Icon;

use super::panels::{card, heading, toggle};
use super::{Build, EditorLayout, Layer, Paint, RIGHT_W, TOP_H, colour_of, number_of, rect};
use crate::hud_editor::catalogue::{
    Control, OptionLabel, SWATCHES, Setting, component_of, settings_of,
};
use crate::hud_editor::input::number_text;
use crate::hud_editor::menus::{ANCHOR_KEYS, chosen_option};
use crate::hud_editor::{
    Align, FieldId, Id, Num, OWN_COLOUR, Picked, Snapshot, Source, component_name_key,
};
use crate::theme::faded;

pub(super) fn right(b: &mut Build<'_>, layout: &mut EditorLayout, snapshot: &Snapshot) {
    let t = b.theme;
    let s = b.s;
    let w = RIGHT_W * s;
    let x0 = layout.width - w;
    let top = TOP_H * s;
    b.fill(
        rect(x0, top, w, layout.height - top),
        faded(t.bg[0], 0.96),
        0.0,
    );
    let x = x0 + 10.0 * s;
    let inner = w - 20.0 * s;
    let dim = faded(t.text, 0.68);
    let sel = snapshot.selection;
    let Some(first) = &snapshot.first else {
        b.text(
            b.l.t("hud-editor-nothing-selected"),
            [x + 8.0 * s, top + 16.0 * s],
            inner - 16.0 * s,
            (14.0, 500),
            dim,
        );
        layout.right_view = rect(x0, top, w, 0.0);
        b.finish(layout, Layer::Right);
        return;
    };
    let mut y = top + 14.0 * s;
    let (title, under) = if sel.count > 1 {
        let names: Vec<&str> = snapshot
            .elements
            .iter()
            .filter(|e| e.selected)
            .map(|e| b.l.t(component_name_key(&e.element)))
            .collect();
        (b.l.count(sel.count).to_owned(), names.join(", "))
    } else {
        let under = component_of(first).map_or_else(
            || first.component.as_str().to_owned(),
            |c| format!("{} · {}", b.l.t(c.detail_key), c.id_name()),
        );
        (b.l.t(component_name_key(first)).to_owned(), under)
    };
    let text_x = x + 8.0 * s;
    let text_w = inner - 16.0 * s;
    y += b.text(&title, [text_x, y], text_w, (22.0, 700), t.text);
    y += b.text(&under, [text_x, y], text_w, (12.5, 500), dim);
    y += 10.0 * s;

    let footer = 52.0 * s;
    layout.right_view = rect(x0, y, w, (layout.height - y - footer - 8.0 * s).max(0.0));
    b.scrolls = true;
    let start = y;
    // A long list of names goes with the rest into the scrolled part.
    if sel.count > 1 {
        b.wave = 1;
        y = card(b, [x, y, inner], |b, mut y| {
            y = heading(b, b.l.t("hud-editor-align"), None, [x, y, inner]);
            let gap = 6.0 * s;
            let bw = (inner - 24.0 * s - 5.0 * gap) / 6.0;
            for (i, to) in [
                Align::Left,
                Align::Centre,
                Align::Right,
                Align::Top,
                Align::Middle,
                Align::Bottom,
            ]
            .into_iter()
            .enumerate()
            {
                let r = rect(x + 12.0 * s + i as f32 * (bw + gap), y, bw, 36.0 * s);
                b.button(r, Id::Align(to), t.bg[2], 9.0);
                align_icon(b, to, r.centre());
            }
            y + 36.0 * s
        });
    }
    b.wave = 2;
    y = place(b, snapshot, [x, y, inner]);
    b.wave = 3;
    y = card(b, [x, y, inner], |b, mut y| {
        y = heading(b, b.l.t("hud-editor-look"), None, [x, y, inner]);
        for (num, key, value, suffix) in [
            (Num::Size, "hud-editor-size", sel.size, "×"),
            (Num::Rotation, "hud-editor-rotation", sel.rotation, "°"),
            (
                Num::Opacity,
                "hud-editor-opacity",
                sel.opacity.map(|a| a * 100.0),
                "%",
            ),
        ] {
            let label = b.l.t(key);
            let value = value.map(f64::from);
            y = slider(
                b,
                layout,
                snapshot,
                (num, label, value, suffix, None),
                [x, y, inner],
            );
        }
        y
    });
    let settings = settings_of(first);
    if sel.alike && !settings.is_empty() {
        b.wave = 4;
        y = card(b, [x, y, inner], |b, mut y| {
            y = heading(b, b.l.t("hud-editor-settings"), None, [x, y, inner]);
            for (at, setting) in settings.iter().enumerate() {
                y = control(b, layout, snapshot, (at as u8, setting), [x, y, inner]);
            }
            y
        });
    }
    if let Some(own) = sel.sprites
        && snapshot.source == Source::Own
    {
        b.wave = 5;
        y = card(b, [x, y, inner], |b, mut y| {
            y = heading(b, b.l.t("hud-editor-sprites"), None, [x, y, inner]);
            let half = (inner - 24.0 * s) / 2.0;
            let mut h = 34.0 * s;
            for (i, key) in ["hud-editor-sprites-skin", "hud-editor-sprites-layout"]
                .into_iter()
                .enumerate()
            {
                let layout_own = i == 1;
                let r = rect(x + 12.0 * s + i as f32 * half, y, half, 34.0 * s);
                let fill = if layout_own == own {
                    t.primary
                } else {
                    t.bg[2]
                };
                h = h.max(b.labelled(r, Id::Sprites(layout_own), b.l.t(key), fill, t.text));
            }
            y += h + 8.0 * s;
            let r = rect(x + 12.0 * s, y, inner - 24.0 * s, 36.0 * s);
            y + b.labelled(r, Id::Folder, b.l.t("hud-editor-folder"), t.bg[2], t.text)
        });
    }
    layout.right_content = y - start;
    b.scrolls = false;
    b.wave = 0;

    let half = (inner - 8.0 * s) / 2.0;
    let fy = layout.height - footer;
    let copy = rect(x, fy, half, 42.0 * s);
    b.labelled(copy, Id::Clone, b.l.t("hud-editor-clone"), t.bg[2], t.text);
    let delete = rect(x + half + 8.0 * s, fy, half, 42.0 * s);
    let red = faded(t.error, 0.16);
    b.labelled(delete, Id::Delete, b.l.t("hud-editor-delete"), red, t.error);
    b.finish(layout, Layer::Right);
}

fn align_icon(b: &mut Build<'_>, to: Align, [cx, cy]: [f32; 2]) {
    let t = b.theme;
    let s = b.s;
    let across = matches!(to, Align::Left | Align::Centre | Align::Right);
    // The line the bars lean on, and the two bars.
    let at = match to {
        Align::Left | Align::Top => -1.0,
        Align::Centre | Align::Middle => 0.0,
        Align::Right | Align::Bottom => 1.0,
    };
    for (along, off, length, thick) in [
        (at * 8.0, 0.0, 1.5, 18.0),
        (at * 2.0, -4.0, 12.0, 4.0),
        (at * 4.0, 4.0, 8.0, 4.0),
    ] {
        let (along, off, length, thick) = (along * s, off * s, length * s, thick * s);
        let r = if across {
            rect(
                cx + along - length / 2.0,
                cy + off - thick / 2.0,
                length,
                thick,
            )
        } else {
            rect(
                cx + off - thick / 2.0,
                cy + along - length / 2.0,
                thick,
                length,
            )
        };
        b.fill(r, t.text, 1.0);
    }
}

fn place(b: &mut Build<'_>, snapshot: &Snapshot, [x, y, w]: [f32; 3]) -> f32 {
    let t = b.theme;
    let s = b.s;
    let sel = snapshot.selection;
    card(b, [x, y, w], |b, mut y| {
        y = heading(b, b.l.t("hud-editor-place"), None, [x, y, w]);
        let half = (w - 24.0 * s - 8.0 * s) / 2.0;
        // The axes' letters are not words.
        for (i, (num, name, value)) in [(Num::X, "X", sel.x), (Num::Y, "Y", sel.y)]
            .into_iter()
            .enumerate()
        {
            let r = rect(
                x + 12.0 * s + i as f32 * (half + 8.0 * s),
                y,
                half,
                36.0 * s,
            );
            let shown = value.map_or_else(|| "—".to_owned(), |v| number_text(f64::from(v)));
            b.field(r, FieldId::Number(num), snapshot, &shown, "", 32.0 * s);
            let line = b.line(name, 13.0, 600, 20.0 * s);
            let ly = r.y + (r.height - line.layout.height()) / 2.0;
            b.put(line, [r.x + 12.0 * s, ly], faded(t.text, 0.48));
        }
        y += 36.0 * s + 10.0 * s;
        let room = w - 84.0 * s;
        let top = y;
        let hit = b.out.len();
        b.button(
            rect(x + 6.0 * s, top - 4.0 * s, w - 12.0 * s, 0.0),
            Id::Closest,
            faded(t.bg[2], 0.0),
            9.0,
        );
        let title = b.l.t("hud-editor-closest-edge");
        y += b.text(title, [x + 14.0 * s, y], room, (14.0, 500), t.text);
        let hint = b.l.t("hud-editor-closest-edge-hint");
        let faint = faded(t.text, 0.48);
        y += b.text(hint, [x + 14.0 * s, y], room, (12.0, 500), faint);
        b.out[hit].rect.height = y - top + 8.0 * s;
        let at = [x + w - 54.0 * s, (top + y) / 2.0 - 10.0 * s];
        toggle(b, at, sel.closest);
        y += 12.0 * s;
        let half = (w - 24.0 * s - 12.0 * s) / 2.0;
        let mut labels = 0.0f32;
        for (i, key) in ["hud-editor-anchor", "hud-editor-origin"]
            .into_iter()
            .enumerate()
        {
            let gx = x + 12.0 * s + i as f32 * (half + 12.0 * s);
            let dim = faded(t.text, 0.68);
            let content = b.l.t(key);
            labels = labels.max(b.text(content, [gx, y], half, (12.5, 500), dim));
        }
        y += labels + 6.0 * s;
        let (cw, ch, gap) = ((half - 16.0 * s) / 3.0, 24.0 * s, 4.0 * s);
        let anchor = (!sel.closest).then_some(sel.anchor).flatten();
        for (i, chosen) in [anchor, sel.origin].into_iter().enumerate() {
            let gx = x + 12.0 * s + i as f32 * (half + 12.0 * s);
            let ground = rect(gx, y, half, 3.0 * ch + 2.0 * gap + 8.0 * s);
            b.fill(ground, t.bg[0], 9.0);
            for (k, (anchor, _)) in ANCHOR_KEYS.into_iter().enumerate() {
                let r = rect(
                    gx + 4.0 * s + (k % 3) as f32 * (cw + gap),
                    y + 4.0 * s + (k / 3) as f32 * (ch + gap),
                    cw,
                    ch,
                );
                let on = chosen == Some(anchor);
                let id = if i == 0 {
                    Id::Anchor(anchor)
                } else {
                    Id::Origin(anchor)
                };
                b.button(r, id, if on { t.primary } else { t.bg[2] }, 6.0);
                let dot = if on { Color::WHITE } else { faded(t.text, 0.4) };
                b.circle(r.centre(), 2.0 * s, dot, 0.0);
            }
        }
        y + 3.0 * ch + 2.0 * gap + 8.0 * s
    })
}

/// A slider: its number, label, value, what follows the value, and the colours of its track.
type Slider<'a> = (Num, &'a str, Option<f64>, &'a str, Option<Box<[Color]>>);

/// A number with its label, its chip to type into and its slider.
fn slider(
    b: &mut Build<'_>,
    layout: &mut EditorLayout,
    snapshot: &Snapshot,
    (num, label, value, suffix, through): Slider<'_>,
    [x, mut y, w]: [f32; 3],
) -> f32 {
    let t = b.theme;
    let s = b.s;
    let chip = rect(x + w - 88.0 * s, y, 76.0 * s, 26.0 * s);
    let shown = value.map_or_else(|| "—".to_owned(), |v| format!("{}{suffix}", number_text(v)));
    b.field(chip, FieldId::Number(num), snapshot, &shown, "", 10.0 * s);
    let at = [x + 14.0 * s, y + 3.0 * s];
    let label_h = b.text(label, at, w - 110.0 * s, (14.0, 500), t.text);
    y += (26.0 * s).max(label_h + 6.0 * s) + 6.0 * s;
    let track = rect(x + 22.0 * s, y, w - 44.0 * s, 18.0 * s);
    let [min, max, _] = num.range(snapshot.first.as_deref());
    let at = value.map_or(0.5, |v| ((v - min) / (max - min)).clamp(0.0, 1.0)) as f32;
    let grab = rect(
        track.x - 8.0 * s,
        track.y,
        track.width + 16.0 * s,
        track.height,
    );
    b.push(grab, Id::Slider(num), Paint::Area);
    let line = rect(track.x, track.y + 6.0 * s, track.width, 6.0 * s);
    if let Some(colours) = through {
        b.push(line, Id::None, Paint::Spectrum(colours));
    } else {
        b.fill(line, t.bg[4], 3.0);
        let filled = rect(line.x, line.y, line.width * at, line.height);
        b.fill(filled, t.primary, 3.0);
    }
    let knob = [line.x + line.width * at, line.y + 3.0 * s];
    b.circle(knob, 8.0 * s, Color::WHITE, 0.0);
    layout.tracks.push((num, track));
    y + track.height + 8.0 * s
}

/// One setting of the first selected element's component.
fn control(
    b: &mut Build<'_>,
    layout: &mut EditorLayout,
    snapshot: &Snapshot,
    (at, setting): (u8, &Setting),
    [x, mut y, w]: [f32; 3],
) -> f32 {
    let t = b.theme;
    let s = b.s;
    let Some(element) = snapshot.first.as_deref() else {
        return y;
    };
    let label = b.l.t(setting.label);
    let left = x + 12.0 * s;
    let inner = w - 24.0 * s;
    let stored = element
        .properties
        .get(setting.key)
        .and_then(serde_json::Value::as_str);
    match setting.control {
        Control::Number { .. } => {
            let num = Num::Setting(at);
            let value = number_of(num, element);
            return slider(
                b,
                layout,
                snapshot,
                (num, label, Some(value), "", None),
                [x, y, w],
            );
        }
        Control::Flag(default) => {
            let on = element
                .properties
                .get(setting.key)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(default);
            let hit = b.out.len();
            b.button(
                rect(x + 6.0 * s, y, w - 12.0 * s, 0.0),
                Id::Flag(at),
                faded(t.bg[2], 0.0),
                9.0,
            );
            let h = b.text(
                label,
                [left, y + 4.0 * s],
                inner - 52.0 * s,
                (14.0, 500),
                t.text,
            );
            let h = (h + 8.0 * s).max(28.0 * s);
            b.out[hit].rect.height = h;
            toggle(b, [x + w - 54.0 * s, y + h / 2.0 - 10.0 * s], on);
            return y + h + 6.0 * s;
        }
        _ => {}
    }
    y += b.text(label, [left, y], inner, (13.0, 500), faded(t.text, 0.68)) + 4.0 * s;
    match setting.control {
        Control::Choice { options, .. } => {
            let chosen = chosen_option(element, setting.key, setting.control);
            let name = |b: &Build<'_>, label: OptionLabel| match label {
                OptionLabel::Key(key) => b.l.t(key).to_owned(),
                OptionLabel::Name(name) => name.to_owned(),
            };
            if options.len() <= 3 {
                let part = inner / options.len() as f32;
                let lines: Vec<_> = options
                    .iter()
                    .map(|(label, _)| {
                        let content = name(b, *label);
                        b.line(&content, 13.0, 600, part - 8.0 * s)
                    })
                    .collect();
                let h = lines
                    .iter()
                    .fold(34.0 * s, |h: f32, l| h.max(l.layout.height() + 10.0 * s));
                for (i, line) in lines.into_iter().enumerate() {
                    let r = rect(left + i as f32 * part, y, part - 2.0 * s, h);
                    let fill = if chosen == Some(i) {
                        t.primary
                    } else {
                        t.bg[2]
                    };
                    b.button(r, Id::Segment(at, i as u8), fill, 9.0);
                    b.centred(line, r, t.text);
                }
                y += h;
            } else {
                let content = chosen.map_or_else(|| "—".to_owned(), |i| name(b, options[i].0));
                let line = b.line(&content, 14.0, 500, inner - 44.0 * s);
                let h = (36.0 * s).max(line.layout.height() + 10.0 * s);
                b.button(rect(left, y, inner, h), Id::Choice(at), t.bg[2], 9.0);
                let ly = y + (h - line.layout.height()) / 2.0;
                b.put(line, [left + 12.0 * s, ly], t.text);
                let chevron = [left + inner - 18.0 * s, y + h / 2.0];
                b.icon(Icon::Chevron, chevron, 14.0 * s, t.text);
                y += h;
            }
        }
        Control::Image => {
            let none = b.l.t("hud-editor-image-none");
            let name = stored.filter(|name| !name.is_empty()).unwrap_or(none);
            let line = b.line(name, 14.0, 500, inner - 44.0 * s);
            let h = (36.0 * s).max(line.layout.height() + 10.0 * s);
            b.button(rect(left, y, inner, h), Id::Choice(at), t.bg[2], 9.0);
            let ly = y + (h - line.layout.height()) / 2.0;
            b.put(line, [left + 12.0 * s, ly], t.text);
            let chevron = [left + inner - 18.0 * s, y + h / 2.0];
            b.icon(Icon::Chevron, chevron, 14.0 * s, t.text);
            y += h + 6.0 * s;
            let faint = faded(t.text, 0.48);
            y += b.text(
                b.l.t("hud-editor-image-hint"),
                [left, y],
                inner,
                (12.0, 500),
                faint,
            );
        }
        Control::Text(default) => {
            let r = rect(left, y, inner, 36.0 * s);
            let shown = stored
                .or(default)
                .unwrap_or_else(|| b.l.t("hud-default-text"));
            b.field(r, FieldId::Setting(at), snapshot, shown, "", 12.0 * s);
            y += r.height;
        }
        Control::Colour(default) => {
            let picked = colour_of(setting, Some(element), snapshot.picked);
            let own = default.is_none() && stored.is_none();
            // Without a default the first swatch gives the element its own colours back.
            let first = usize::from(default.is_none());
            let count = SWATCHES.len() + first;
            let gap = 6.0 * s;
            let side = (inner - (count - 1) as f32 * gap) / count as f32;
            for i in 0..count {
                let r = rect(left + i as f32 * (side + gap), y, side, 28.0 * s);
                let hex = i.checked_sub(first).map(|i| SWATCHES[i]);
                let chosen = match hex {
                    Some(hex) => !own && picked.hex().eq_ignore_ascii_case(hex),
                    None => own,
                };
                if chosen {
                    let by = 2.0 * s;
                    let ring = rect(r.x - by, r.y - by, r.width + 2.0 * by, r.height + 2.0 * by);
                    b.fill(ring, t.primary, 9.0);
                }
                if let Some(hex) = hex {
                    let colour = hex_colour(hex);
                    let id = Id::Swatch(at, (i - first) as u8);
                    b.push(
                        r,
                        id,
                        Paint::Fill {
                            colour,
                            radius: 7.0,
                        },
                    );
                } else {
                    b.button(r, Id::Swatch(at, OWN_COLOUR), t.bg[2], 7.0);
                    b.icon(Icon::Reset, r.centre(), 12.0 * s, faded(t.text, 0.68));
                }
            }
            y += 28.0 * s + 8.0 * s;
            let shown = match own {
                true => b.l.t("hud-editor-colour-own").to_owned(),
                false => stored.map_or_else(|| picked.hex(), str::to_owned),
            };
            let chip = rect(left, y, 36.0 * s, 36.0 * s);
            b.fill(chip, picked.colour(), 9.0);
            let r = rect(left + 44.0 * s, y, inner - 44.0 * s, 36.0 * s);
            b.field(r, FieldId::Setting(at), snapshot, &shown, "", 12.0 * s);
            y += r.height + 8.0 * s;
            let [h, sat, v] = picked.hsv;
            let at_hsv = |hsv| Picked::from_hsv(hsv).colour();
            let bars: [Box<[Color]>; 3] = [
                (0..=12)
                    .map(|i| at_hsv([f64::from(i) * 30.0, 100.0, 100.0]))
                    .collect(),
                Box::new([at_hsv([h, 0.0, v]), at_hsv([h, 100.0, v])]),
                Box::new([Color::BLACK, at_hsv([h, sat, 100.0])]),
            ];
            let names = [
                "hud-editor-hue",
                "hud-editor-saturation",
                "hud-editor-brightness",
            ];
            for (channel, (through, name)) in bars.into_iter().zip(names).enumerate() {
                let num = Num::Colour(at, channel as u8);
                let value = Some(picked.hsv[channel].round());
                let suffix = if channel == 0 { "°" } else { "%" };
                let label = b.l.t(name);
                y = slider(
                    b,
                    layout,
                    snapshot,
                    (num, label, value, suffix, Some(through)),
                    [x, y, w],
                );
            }
        }
        Control::Number { .. } | Control::Flag(_) => {}
    }
    y + 10.0 * s
}

fn hex_colour(hex: &str) -> Color {
    let channel = |i: usize| {
        hex.get(1 + 2 * i..3 + 2 * i)
            .and_then(|d| u8::from_str_radix(d, 16).ok())
            .map_or(1.0, |v| f32::from(v) / 255.0)
    };
    Color::rgb(channel(0), channel(1), channel(2))
}
