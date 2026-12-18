//! The two volume presentations from ADR-0210. Geometry follows the approved mockup's
//! 1080p design coordinates, and the same selection interpolation is used for hit testing.
use super::*;
use crate::widgets::{Look, draw};

const PILL_ORDER: [Meter; METERS] = [
    Meter::Master,
    Meter::Hitsounds,
    Meter::Effects,
    Meter::Music,
];
const SMALL_RING: f32 = 96.0;
const LARGE_RING: f32 = 150.0;
const RING_GAP: f32 = 18.0;
const RING_LEFT: f32 = 40.0;
const LABEL_HEIGHT: f32 = 24.0;
const PILL_HEIGHT: f32 = 56.0;
const PILL_PAD: f32 = 16.0;
const PILL_GAP: f32 = 12.0;
const CHIP_HEIGHT: f32 = 36.0;
const MASTER_WIDTH: f32 = 384.0;
const CHIP_WIDTH: [f32; METERS] = [78.0, 76.0, MASTER_WIDTH, 112.0];
const CHIP_EXPANSION: f32 = 152.0;
const TRACK_HEIGHT: f32 = 6.0;

pub(super) fn selection_duration(theme: &Theme) -> u64 {
    if theme.animations == Animations::Full {
        (theme.volume_select_ms * 1e6) as u64
    } else {
        0
    }
}

pub(super) fn selection(
    selected: Meter,
    from: [f32; METERS],
    since: u64,
    now: u64,
    duration: u64,
) -> [f32; METERS] {
    let t = ease_out_cubic(progress(since, now, duration));
    std::array::from_fn(|i| from[i] + (f32::from(i == selected.index()) - from[i]) * t)
}

pub(super) fn layout(
    style: OverlayStyle,
    width: f32,
    height: f32,
    theme: &Theme,
    selected: [f32; METERS],
) -> VolumeLayout {
    let px = theme.scale(height) * (768.0 / 1080.0);
    let (meters, bounds, backdrop, scale, edge, style) = match style {
        OverlayStyle::Rings => {
            let px = px
                .min(height / (3.0 * SMALL_RING + LARGE_RING + 4.0 * LABEL_HEIGHT + 3.0 * RING_GAP))
                .min(width / (RING_LEFT + LARGE_RING));
            let diameters = selected.map(|e| SMALL_RING + (LARGE_RING - SMALL_RING) * e);
            let total = (diameters.iter().sum::<f32>() + 4.0 * LABEL_HEIGHT + 3.0 * RING_GAP) * px;
            let centre = (RING_LEFT + LARGE_RING / 2.0) * px;
            let mut y = (height - total) / 2.0;
            let meters = std::array::from_fn(|i| {
                let size = diameters[i] * px;
                let gauge = Rect {
                    x: centre - size / 2.0,
                    y,
                    width: size,
                    height: size,
                };
                let label = Rect {
                    x: centre - LARGE_RING * px / 2.0,
                    y: y + size,
                    width: LARGE_RING * px,
                    height: LABEL_HEIGHT * px,
                };
                let card = Rect {
                    x: label.x,
                    y,
                    width: label.width,
                    height: size + label.height,
                };
                y += card.height + RING_GAP * px;
                MeterParts {
                    card,
                    gauge,
                    value: gauge,
                    label,
                    value_size: (23.0 + 13.0 * selected[i]) * px,
                }
            });
            let bounds = Rect {
                x: RING_LEFT * px,
                y: (height - total) / 2.0,
                width: LARGE_RING * px,
                height: total,
            };
            let backdrop = Rect {
                x: 0.0,
                y: 0.0,
                width: (520.0 * px).min(width),
                height,
            };
            (
                meters,
                bounds,
                backdrop,
                px * 1080.0 / 768.0,
                Edge::Left,
                MeterStyle::Rings,
            )
        }
        OverlayStyle::Pill => {
            let widths = std::array::from_fn::<_, METERS, _>(|i| {
                CHIP_WIDTH[i]
                    + if i == Meter::Master.index() {
                        0.0
                    } else {
                        CHIP_EXPANSION * selected[i]
                    }
            });
            let total = widths.iter().sum::<f32>() + 2.0 * PILL_PAD + 3.0 * PILL_GAP;
            let px = px.min(width / (total + 2.0 * PILL_PAD)).min(height / 140.0);
            let y = (70.0 * px)
                .max(theme.toolbar_extent() * theme.scale(height) + 10.0 * px)
                .min((height - PILL_HEIGHT * px).max(0.0));
            let bounds = Rect {
                x: (width - total * px) / 2.0,
                y,
                width: total * px,
                height: PILL_HEIGHT * px,
            };
            let mut x = bounds.x + PILL_PAD * px;
            let mut meters = [MeterParts {
                card: NO_RECT,
                gauge: NO_RECT,
                value: NO_RECT,
                label: NO_RECT,
                value_size: 0.0,
            }; METERS];
            for meter in PILL_ORDER {
                let i = meter.index();
                let w = widths[i] * px;
                let master = meter == Meter::Master;
                let card = Rect {
                    x,
                    y: y + (PILL_HEIGHT - CHIP_HEIGHT) * px / 2.0,
                    width: w,
                    height: CHIP_HEIGHT * px,
                };
                let inset = if master { 0.0 } else { 10.0 * px };
                let label_w = if master {
                    68.0
                } else {
                    [29.0, 28.0, 0.0, 57.0][i]
                } * px;
                let label = Rect {
                    x: x + inset + if master { 24.0 * px } else { 0.0 },
                    width: label_w,
                    ..card
                };
                let value_w = if master || selected[i] > 0.01 {
                    42.0
                } else {
                    30.0
                } * px;
                let value = Rect {
                    x: x + w - inset - value_w,
                    width: value_w,
                    ..card
                };
                let gap = 6.0 * px;
                let gx = label.x + label.width + gap;
                let gauge = Rect {
                    x: gx,
                    y: card.y + (card.height - TRACK_HEIGHT * px) / 2.0,
                    width: (value.x - gx - gap).max(0.0),
                    height: TRACK_HEIGHT * px,
                };
                meters[i] = MeterParts {
                    card,
                    gauge,
                    value,
                    label,
                    value_size: 12.5 * px,
                };
                x += w + PILL_GAP * px;
            }
            (
                meters,
                bounds,
                NO_RECT,
                px * 1080.0 / 768.0,
                Edge::Top,
                MeterStyle::Pill,
            )
        }
    };
    VolumeLayout {
        edge,
        style,
        scale,
        meters,
        bounds,
        backdrop,
    }
}

impl VolumeView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_redesigned(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &VolumeFrame,
        width: f32,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
        fade: f32,
    ) {
        let theme = self.theme;
        let selected = selection(
            frame.selected,
            frame.selection_from,
            frame.selection_since_ns,
            now_ns,
            selection_duration(&theme),
        );
        let style = if frame.style == MeterStyle::Rings {
            OverlayStyle::Rings
        } else {
            OverlayStyle::Pill
        };
        let layout = layout(style, width, height, &theme, selected);
        if self.scale != layout.scale {
            self.lay_out(layout.scale);
        }
        let scale = layout.scale;
        let px = scale * 768.0 / 1080.0;
        let shift = if theme.animations == Animations::Full {
            layout.shift(1.0 - fade)
        } else {
            [0.0; 2]
        };
        let move_rect = |r: Rect| Rect {
            x: r.x + shift[0],
            y: r.y + shift[1],
            ..r
        };
        if style == OverlayStyle::Rings {
            self.push_backdrop(shapes, white, &layout, shift, fade);
        } else {
            let pill = move_rect(layout.bounds);
            let shape = Shape {
                radius: pill.height / 2.0,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [pill.x, pill.y],
                    [pill.width, pill.height],
                    faded(theme.bg[0], fade * 0.92),
                )
            };
            if theme.effects {
                push_shadow(shapes, &shape, &theme, scale, fade);
            }
            shapes.push_shape(&shape);
        }
        for meter in Meter::ALL {
            let i = meter.index();
            let parts = layout.meters[i];
            let card = move_rect(parts.card);
            let gauge = move_rect(parts.gauge);
            let value = move_rect(parts.value);
            let label = move_rect(parts.label);
            let muted = frame.muted && meter == Meter::Master;
            let tint = if muted {
                theme.volume_muted_tint
            } else {
                theme.volume_tints[i]
            };
            let e = selected[i];
            let level =
                self.level[i].at(now_ns, (theme.volume_value_ms * 1e6) as u64, ease_out_quint);
            let percent = (level * 100.0).round_ties_even().clamp(0.0, 100.0) as u8;
            let ink = faded(theme.text, fade);
            if style == OverlayStyle::Rings {
                draw(
                    shapes,
                    white,
                    &gauge,
                    faded(theme.bg[0], fade * 0.88),
                    Look::Pill,
                    &theme,
                    scale,
                );
                push_gauge(
                    shapes,
                    white,
                    &theme,
                    MeterStyle::Rings,
                    &gauge,
                    level,
                    tint,
                    if theme.effects && !muted {
                        0.8 * e
                    } else {
                        0.0
                    },
                    level >= MAX_SHOWN && !muted,
                    fade,
                );
                if muted {
                    let side = parts.value_size * 1.15;
                    let [cx, cy] = gauge.centre();
                    crate::text::push_icon(
                        text,
                        glyphs,
                        slam_text::Icon::AudioMuted,
                        [cx - side / 2.0, cy - side / 2.0],
                        side,
                        ink,
                        &theme,
                    );
                } else {
                    self.update_value(meter, Shown::WithPercent(percent), parts.value_size);
                    push_centred(text, &self.values[i], value.centre(), ink, glyphs, &theme);
                }
                push_centred(
                    text,
                    &self.labels[i],
                    label.centre(),
                    faded(
                        if e > 0.5 {
                            theme.text
                        } else {
                            faded(theme.text, 0.70)
                        },
                        fade,
                    ),
                    glyphs,
                    &theme,
                );
            } else {
                let master = meter == Meter::Master;
                if !master {
                    draw(
                        shapes,
                        white,
                        &card,
                        faded(if e > 0.01 { theme.bg[3] } else { theme.bg[2] }, fade),
                        Look::Pill,
                        &theme,
                        scale,
                    );
                    if e > 0.01 {
                        shapes.push_shape(&Shape {
                            outline: theme.outline_width * scale,
                            radius: card.height / 2.0,
                            ..Shape::new(
                                white.texture,
                                white.uv,
                                [card.x, card.y],
                                [card.width, card.height],
                                faded(theme.accent, fade * e),
                            )
                        });
                    }
                } else {
                    let side = 18.0 * px;
                    crate::text::push_icon(
                        text,
                        glyphs,
                        if muted {
                            slam_text::Icon::AudioMuted
                        } else {
                            slam_text::Icon::Audio
                        },
                        [card.x, card.y + (card.height - side) / 2.0],
                        side,
                        ink,
                        &theme,
                    );
                }
                if gauge.width >= 8.0 * px && (master || e > 0.01) {
                    draw(
                        shapes,
                        white,
                        &gauge,
                        faded(theme.bg[4], fade),
                        Look::Pill,
                        &theme,
                        scale,
                    );
                    let fill = Rect {
                        width: gauge.width * level,
                        ..gauge
                    };
                    draw(
                        shapes,
                        white,
                        &fill,
                        faded(
                            if muted {
                                theme.disabled_text
                            } else {
                                theme.accent
                            },
                            fade,
                        ),
                        Look::Pill,
                        &theme,
                        scale,
                    );
                    let diameter = 14.0 * px;
                    let knob = Rect {
                        x: gauge.x + gauge.width * level - diameter / 2.0,
                        y: gauge.y + (gauge.height - diameter) / 2.0,
                        width: diameter,
                        height: diameter,
                    };
                    draw(
                        shapes,
                        white,
                        &knob,
                        faded(theme.text, fade),
                        Look::Pill,
                        &theme,
                        scale,
                    );
                }
                self.update_value(
                    meter,
                    if master || e > 0.01 {
                        Shown::WithPercent(percent)
                    } else {
                        Shown::Percent(percent)
                    },
                    parts.value_size,
                );
                push_left(
                    text,
                    &self.pill_labels[i],
                    &label,
                    0.0,
                    faded(theme.text, fade * 0.75),
                    glyphs,
                    &theme,
                );
                push_right(text, &self.values[i], &value, 0.0, ink, glyphs, &theme);
            }
        }
        if style == OverlayStyle::Rings && theme.effects && !frame.muted {
            self.push_sparks(shapes, white, frame, &layout, shift, fade, now_ns);
        }
    }
}
