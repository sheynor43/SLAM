//! The window of a mod's settings (ADR-0323): it stands beside its tile over the dimmed mod
//! panel, which does not move. Its state over time, and its drawing with the tile and the
//! effect chips lit over the dim.

use slam_render::Color;
use slam_render::sprite::Affine;

use super::super::mod_select::{
    CustomisationLayout, MAX_SETTING_ROWS, ModSelectLayout, ModSelectSnapshot, SettingRow,
    SettingRowKind, SettingsPlace,
};
use super::{Look, ModPanelView, Painter, column_kind, faded, mix};
use crate::anim::{Towards, ease_in_out_cubic, ease_out_cubic};
use crate::menu::Rect;
use crate::theme::{Animations, Theme};

type Tile = (usize, usize);

/// The window opening, closing and gliding from one tile to another.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SettingsPopup {
    tile: Option<Tile>,
    on_left: bool,
    /// The dim and the window, 0 to 1.
    level: Towards,
    /// The window's x, y, width and height, and its arrow's y.
    place: [Towards; 5],
    /// The tile's light and the rows, 0 to 1.
    lit: Towards,
    /// The tile the window came from, its light going out.
    left: Option<Tile>,
    left_lit: Towards,
    /// The switches' knobs, by row, 0 off to 1 on.
    knobs: [Towards; MAX_SETTING_ROWS],
}

/// The window as it shows at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PopupFrame {
    pub tile: Tile,
    pub on_left: bool,
    pub level: f32,
    pub area: Rect,
    pub arrow: f32,
    pub lit: f32,
    pub left: Option<(Tile, f32)>,
}

/// The arrow's corners, as a part of its side.
const ARROW_ROUND: f32 = 0.16;

const EASE: fn(f32) -> f32 = ease_in_out_cubic;

impl SettingsPopup {
    /// How long the fades and the glide take.
    fn times(theme: &Theme) -> (u64, u64) {
        let fade = Theme::ns(theme.mod_settings_ms);
        match theme.animations {
            Animations::Full => (fade, fade),
            Animations::Reduced | Animations::Off => (fade, 1),
        }
    }

    /// Goes on to `target`: the tile whose settings are open and where their window stands,
    /// `None` with none open; `rows` are those settings.
    pub fn update(
        &mut self,
        now_ns: u64,
        target: Option<(Tile, SettingsPlace)>,
        rows: &[SettingRow],
        theme: &Theme,
    ) {
        let (fade, glide) = Self::times(theme);
        // Another mod's switches stand as they are; the same mod's slide.
        let other = target.is_some_and(|(tile, _)| self.tile != Some(tile))
            || self.level.at(now_ns, fade, EASE) <= 0.0;
        for (knob, row) in self.knobs.iter_mut().zip(rows) {
            let to = match row.kind {
                SettingRowKind::Toggle { value } => f32::from(u8::from(value)),
                _ => 0.0,
            };
            if other {
                *knob = Towards::rest(to, now_ns);
            } else {
                knob.aim(to, now_ns, Theme::ns(theme.toggle_ms), ease_out_cubic);
            }
        }
        let Some((tile, place)) = target else {
            self.level.aim(0.0, now_ns, fade, EASE);
            return;
        };
        let to = [
            place.area.x,
            place.area.y,
            place.area.width,
            place.area.height,
            place.arrow,
        ];
        if self.tile.is_none() || self.level.at(now_ns, fade, EASE) <= 0.0 {
            self.place = to.map(|v| Towards::rest(v, now_ns));
            self.lit = Towards::rest(1.0, now_ns);
            self.left = None;
        } else {
            if let Some(from) = self.tile.filter(|&from| from != tile) {
                let lit = self.lit.at(now_ns, fade, EASE);
                // Back to the tile it is coming from: its light goes on from where it is.
                let back = match self.left {
                    Some(left) if left == tile => self.left_lit.at(now_ns, fade, EASE),
                    _ => 0.0,
                };
                self.left = Some(from);
                self.left_lit = Towards::rest(lit, now_ns);
                self.left_lit.aim(0.0, now_ns, fade, EASE);
                self.lit = Towards::rest(back, now_ns);
                self.lit.aim(1.0, now_ns, fade, EASE);
            }
            for (at, to) in self.place.iter_mut().zip(to) {
                at.aim(to, now_ns, glide, EASE);
            }
        }
        self.tile = Some(tile);
        self.on_left = place.on_left;
        self.level.aim(1.0, now_ns, fade, EASE);
    }

    /// Where the knob of the switch in `row` is.
    fn knob(&self, row: usize, now_ns: u64, theme: &Theme) -> f32 {
        self.knobs[row].at(now_ns, Theme::ns(theme.toggle_ms), ease_out_cubic)
    }

    /// The window at `now_ns`; `None` while it does not show.
    pub fn frame(&self, now_ns: u64, theme: &Theme) -> Option<PopupFrame> {
        let (fade, glide) = Self::times(theme);
        let level = self.level.at(now_ns, fade, EASE);
        let tile = self.tile.filter(|_| level > 0.0)?;
        let [x, y, width, height, arrow] = self.place.map(|v| v.at(now_ns, glide, EASE));
        Some(PopupFrame {
            tile,
            on_left: self.on_left,
            level,
            area: Rect {
                x,
                y,
                width,
                height,
            },
            arrow,
            lit: self.lit.at(now_ns, fade, EASE),
            left: self
                .left
                .map(|left| (left, self.left_lit.at(now_ns, fade, EASE)))
                .filter(|&(_, lit)| lit > 0.0),
        })
    }
}

impl ModPanelView {
    /// Whether a mod's settings show.
    pub(in super::super) fn has_settings(&self, now_ns: u64, theme: &Theme) -> bool {
        self.settings.frame(now_ns, theme).is_some()
    }

    /// Draws the dim over the panel, the effect chips and the tile over it, and the window
    /// with the mod's settings. Called after [`ModPanelView::draw`], in a layer of its own, so
    /// that the panel's texts do not show through.
    pub(in super::super) fn draw_settings_layer(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        back: f32,
        now_ns: u64,
    ) {
        let Some(frame) = self.settings.frame(now_ns, theme) else {
            return;
        };
        let m = &theme.mod_mock;
        let s = layout.scale;
        let rise = Self::rise(layout, back);
        let layout = layout.lifted(self.drop).with_page(snapshot.flow.page);
        let layout = &layout;
        let dim = faded(theme.text, 0.62);
        let dimmer = faded(theme.text, 0.42);
        let from = (p.mark)();
        p.layer.set(frame.level);
        (p.rect)(
            &Rect {
                height: layout.panel.height + m.panel_radius * s * 2.0,
                ..layout.panel
            },
            theme.mod_settings_dim,
            Look::Radius(m.panel_radius),
        );
        // What the settings change stays lit: the effect chips and the mod itself.
        self.draw_effect(p, snapshot, layout, theme, dim, now_ns);
        let tiles = [frame.left, Some((frame.tile, frame.lit))];
        for (tile, lit) in tiles.into_iter().flatten() {
            let Some(area) = layout.tile_rect(tile.0, tile.1, &snapshot.flow) else {
                continue;
            };
            // Texts are over every shape of a layer: a tile the window covers stays dim.
            if overlap(&area, &frame.area) {
                continue;
            }
            p.layer.set(frame.level * lit);
            let clip = layout.column_clip(tile.0);
            let tile_from = self.draw_tile(p, snapshot, layout, theme, tile, &area, dim, dimmer);
            (p.clip)(tile_from, clip.y, clip.y + clip.height);
        }
        p.layer.set(frame.level);
        let tint = theme.mod_column_tints[column_kind(frame.tile.0)];
        let edge = mix(tint, theme.bg[3], 0.45);
        let fill = mix(theme.bg[2], theme.bg[1], 0.5);
        let window = (p.mark)();
        let line = s.max(1.0);
        let side = m.popup_arrow * s;
        let centre = [
            if frame.on_left {
                frame.area.x + frame.area.width
            } else {
                frame.area.x
            },
            frame.arrow.clamp(
                frame.area.y + side,
                (frame.area.y + frame.area.height - side).max(frame.area.y + side),
            ),
        ];
        let arrow = |p: &mut Painter<'_>, side: f32, colour: Color| {
            let from = (p.mark)();
            (p.rect)(
                &Rect {
                    x: centre[0] - side / 2.0,
                    y: centre[1] - side / 2.0,
                    width: side,
                    height: side,
                },
                colour,
                // Rounded, so that its slanted edges are smoothed as the window's are.
                Look::Radius(m.popup_arrow * ARROW_ROUND),
            );
            (p.transform)(
                from,
                &Affine::about(centre, 1.0, std::f32::consts::FRAC_PI_4, [0.0, 0.0]),
                1.0,
            );
        };
        arrow(p, side + 2.0 * line, edge);
        (p.rect)(
            &Rect {
                x: frame.area.x - line,
                y: frame.area.y - line,
                width: frame.area.width + 2.0 * line,
                height: frame.area.height + 2.0 * line,
            },
            edge,
            Look::Radius(m.tile_radius + 1.0),
        );
        (p.rect)(&frame.area, fill, Look::Radius(m.tile_radius));
        arrow(p, side, fill);
        p.layer.set(frame.level * frame.lit);
        let rows = (p.mark)();
        self.draw_settings(p, snapshot, layout, theme, frame.area, tint, dim, now_ns);
        (p.clip)(rows, frame.area.y, frame.area.y + frame.area.height);
        // It comes out from its tile.
        if frame.level < 1.0 && theme.animations == Animations::Full {
            let away = (1.0 - frame.level) * theme.mod_tip_rise * s;
            let dx = if frame.on_left { away } else { -away };
            (p.transform)(window, &Affine::about([0.0, 0.0], 1.0, 0.0, [dx, 0.0]), 1.0);
        }
        p.layer.set(1.0);
        if rise > 0.0 {
            (p.transform)(from, &Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, rise]), 1.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        area: Rect,
        tint: Color,
        dim: Color,
        now_ns: u64,
    ) {
        let custom = &snapshot.customise;
        let settings = CustomisationLayout::new(area, &theme.mod_mock, layout.scale);
        let rows = custom.rows();
        for (index, row) in rows.iter().enumerate() {
            if row.is_header() {
                continue;
            }
            let rect = settings.row_rect(rows, index);
            if index == custom.selected || custom.hover == Some(index) {
                let pad = 6.0 * layout.scale * (768.0 / 1080.0);
                (p.rect)(
                    &Rect {
                        x: rect.x - pad,
                        width: rect.width + 2.0 * pad,
                        ..rect
                    },
                    faded(
                        theme.text,
                        if index == custom.selected {
                            0.06
                        } else {
                            0.035
                        },
                    ),
                    Look::Radius(6.0 * (768.0 / 1080.0)),
                );
            }
            let number = matches!(row.kind, SettingRowKind::Number { .. });
            let label = settings.label_rect(&rect, number);
            if let Some(text) = self.setting_text(row.label) {
                (p.text)(text, label.x, label.y + label.height / 2.0, theme.text);
            }
            match row.kind {
                SettingRowKind::Header => {}
                SettingRowKind::Number {
                    value,
                    min,
                    max,
                    unset,
                    ..
                } => {
                    let slider = settings.slider(&rect);
                    let fraction = if max > min {
                        ((value - min) / (max - min)).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    // The number in a plate of its own, as the settings' sliders have it.
                    let value_line = &self.value_slots[index].line;
                    let m = &theme.mod_mock;
                    let [least, height] = m.setting_value.map(|v| v * layout.scale);
                    let width = least.max(value_line.layout.width() + height * 0.6);
                    let middle = slider.value.y + slider.value.height / 2.0;
                    let plate = Rect {
                        x: slider.value.x + slider.value.width - width,
                        y: middle - height / 2.0,
                        width,
                        height,
                    };
                    (p.rect)(&plate, theme.bg[4], Look::Radius(m.setting_value_radius));
                    (p.text)(
                        value_line,
                        plate.x + (plate.width - value_line.layout.width()) / 2.0,
                        middle,
                        if unset { dim } else { theme.text },
                    );
                    (p.rect)(&slider.track, theme.bg[4], Look::Pill);
                    let filled = Rect {
                        width: slider.track.width * fraction,
                        ..slider.track
                    };
                    (p.rect)(
                        &filled,
                        if unset { faded(tint, 0.5) } else { tint },
                        Look::Pill,
                    );
                    let knob = settings.knob();
                    let centre = [
                        filled.x + filled.width,
                        slider.track.y + slider.track.height / 2.0,
                    ];
                    let halo = knob * 1.6;
                    (p.rect)(
                        &Rect {
                            x: centre[0] - halo / 2.0,
                            y: centre[1] - halo / 2.0,
                            width: halo,
                            height: halo,
                        },
                        faded(tint, 0.3),
                        Look::Pill,
                    );
                    (p.rect)(
                        &Rect {
                            x: centre[0] - knob / 2.0,
                            y: centre[1] - knob / 2.0,
                            width: knob,
                            height: knob,
                        },
                        theme.text,
                        Look::Pill,
                    );
                }
                SettingRowKind::Toggle { .. } => {
                    // As the settings' switches move ([`crate::widgets::ToggleView`]).
                    let track = settings.toggle(&rect).track;
                    let at = self.settings.knob(index, now_ns, theme);
                    (p.rect)(&track, mix(tint, theme.bg[4], at), Look::Pill);
                    let pad = track.height * 0.18;
                    let size = track.height - 2.0 * pad;
                    let travel = track.width - 2.0 * pad - size;
                    let width = size * (1.0 + theme.toggle_stretch * 4.0 * at * (1.0 - at));
                    let centre = track.x + pad + size / 2.0 + travel * at;
                    let (first, last) = (track.x + pad, track.x + track.width - pad - width);
                    (p.rect)(
                        &Rect {
                            x: (centre - width / 2.0).clamp(first, last),
                            y: track.y + pad,
                            width,
                            height: size,
                        },
                        mix(theme.text, dim, at),
                        Look::Pill,
                    );
                }
                SettingRowKind::Choice {
                    index: chosen,
                    count,
                    values,
                } => {
                    let control = settings.choice(&rect);
                    (p.rect)(&control, theme.bg[3], Look::Radius(7.0 * (768.0 / 1080.0)));
                    let name = chosen
                        .filter(|&i| i < count.min(values.len()))
                        .and_then(|i| self.setting_text(values[i]));
                    if let Some(name) = name {
                        (p.text)(
                            name,
                            control.x + (control.width - name.layout.width()) / 2.0,
                            control.y + control.height / 2.0,
                            theme.text,
                        );
                    }
                }
            }
        }
    }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn place(x: f32, height: f32) -> SettingsPlace {
        SettingsPlace {
            area: Rect {
                x,
                y: 600.0,
                width: 350.0,
                height,
            },
            on_left: false,
            arrow: 640.0,
        }
    }

    #[test]
    fn it_fades_in_where_it_stands_and_out_again() {
        let theme = Theme::default();
        let d = Theme::ns(theme.mod_settings_ms);
        let mut popup = SettingsPopup::default();
        popup.update(MS, None, &[], &theme);
        assert_eq!(popup.frame(MS, &theme), None);
        let open = Some(((1, 3), place(100.0, 120.0)));
        popup.update(2 * MS, open, &[], &theme);
        let half = popup.frame(2 * MS + d / 2, &theme).unwrap();
        assert!(half.level > 0.4 && half.level < 0.6, "{half:?}");
        assert_eq!((half.area.x, half.lit), (100.0, 1.0));
        // Closed half way: it goes back from there.
        popup.update(2 * MS + d / 2, None, &[], &theme);
        let turned = popup.frame(2 * MS + d / 2, &theme).unwrap();
        assert!((turned.level - half.level).abs() < 1.0e-3);
        assert_eq!(popup.frame(2 * MS + 2 * d, &theme), None);
    }

    #[test]
    fn it_glides_to_another_tile_without_going_out() {
        let theme = Theme::default();
        let d = Theme::ns(theme.mod_settings_ms);
        let mut popup = SettingsPopup::default();
        popup.update(MS, Some(((1, 3), place(100.0, 120.0))), &[], &theme);
        let now = MS + 2 * d;
        let other = Some(((3, 0), place(500.0, 240.0)));
        popup.update(now, other, &[], &theme);
        let half = popup.frame(now + d / 2, &theme).unwrap();
        assert_eq!((half.tile, half.level), ((3, 0), 1.0));
        assert!(half.area.x > 250.0 && half.area.x < 350.0, "{half:?}");
        let (left, lit) = half.left.unwrap();
        assert_eq!(left, (1, 3));
        assert!((lit + half.lit - 1.0).abs() < 1.0e-3);
        // Back to the first half way: nothing jumps.
        popup.update(
            now + d / 2,
            Some(((1, 3), place(100.0, 120.0))),
            &[],
            &theme,
        );
        let back = popup.frame(now + d / 2, &theme).unwrap();
        assert!((back.area.x - half.area.x).abs() < 0.01);
        assert!((back.lit - lit).abs() < 1.0e-3);
        let done = popup.frame(now + 2 * d, &theme).unwrap();
        assert_eq!((done.area.x, done.left), (100.0, None));
    }

    #[test]
    fn without_full_animations_it_does_not_glide() {
        let theme = Theme::default().with_animations(Animations::Reduced, 1.0);
        let mut popup = SettingsPopup::default();
        popup.update(MS, Some(((1, 3), place(100.0, 120.0))), &[], &theme);
        let now = MS + 1000 * MS;
        popup.update(now, Some(((3, 0), place(500.0, 240.0))), &[], &theme);
        assert_eq!(popup.frame(now + MS, &theme).unwrap().area.x, 500.0);
    }

    #[test]
    fn a_switch_slides_and_another_mods_stands() {
        let theme = Theme::default();
        let row = |value| SettingRow {
            kind: SettingRowKind::Toggle { value },
            ..SettingRow::EMPTY
        };
        let here = Some(((1, 3), place(100.0, 120.0)));
        let mut popup = SettingsPopup::default();
        popup.update(MS, here, &[row(false)], &theme);
        let now = 1000 * MS;
        popup.update(now, here, &[row(true)], &theme);
        let half = popup.knob(0, now + 50 * MS, &theme);
        assert!(half > 0.0 && half < 1.0, "{half}");
        // Back half way: from where it is.
        popup.update(now + 50 * MS, here, &[row(false)], &theme);
        assert!((popup.knob(0, now + 50 * MS, &theme) - half).abs() < 1.0e-3);
        // Another mod's is on already.
        let there = Some(((3, 0), place(500.0, 120.0)));
        popup.update(now + 60 * MS, there, &[row(true)], &theme);
        assert_eq!(popup.knob(0, now + 60 * MS, &theme), 1.0);
    }
}
