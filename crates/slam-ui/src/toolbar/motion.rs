use super::*;

fn mix_rect(from: Rect, to: Rect, t: f32) -> Rect {
    let mix = |a, b| a + (b - a) * t;
    Rect {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        width: mix(from.width, to.width),
        height: mix(from.height, to.height),
    }
}

fn mix_colour(from: Color, to: Color, t: f32) -> Color {
    let mix = |a, b| a + (b - a) * t;
    Color {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
}

#[derive(Clone, Copy)]
pub(super) struct Fill {
    pub rect: Rect,
    pub radius: f32,
    pub top: Color,
    pub bottom: Color,
    pub idle_shadow: f32,
    /// The shadow's strength with the pointer on the bar: the Fade style has none.
    pub hover_shadow: f32,
    /// The height of the Fade gradient's tail under the bar, in pixels.
    pub tail: f32,
    pub glass: f32,
}

impl Fill {
    pub(super) fn new(layout: &ToolbarLayout, frame: &ToolbarFrame) -> Self {
        let theme = &layout.theme;
        let (top, bottom, idle_shadow) = match theme.toolbar_style {
            ToolbarStyle::Solid => (theme.toolbar_fill, theme.toolbar_fill, 0.5),
            ToolbarStyle::Floating => {
                let colour = faded(theme.toolbar_fill, 0.94);
                (colour, colour, 0.5)
            }
            ToolbarStyle::Glass => {
                let colour = faded(theme.bg[2], 1.0 - frame.transparency);
                (colour, colour, 0.0)
            }
            ToolbarStyle::Fade => (
                faded(theme.toolbar_fill, 0.95),
                faded(theme.toolbar_fill, 0.27),
                0.0,
            ),
        };
        Self {
            rect: layout.bar,
            radius: if theme.toolbar_style == ToolbarStyle::Floating {
                theme.button_radius * layout.scale
            } else {
                0.0
            },
            top,
            bottom,
            idle_shadow,
            hover_shadow: f32::from(theme.toolbar_style != ToolbarStyle::Fade),
            tail: if theme.toolbar_style == ToolbarStyle::Fade {
                theme.toolbar_fade_length.clamp(0.0, MAX_FADE_LENGTH) * layout.bar.height
            } else {
                0.0
            },
            glass: f32::from(theme.toolbar_style == ToolbarStyle::Glass),
        }
    }

    fn interpolate(self, to: Self, t: f32, fully_animated: bool) -> Self {
        let mix = |a, b| a + (b - a) * t;
        Self {
            rect: if fully_animated {
                mix_rect(self.rect, to.rect, t)
            } else {
                to.rect
            },
            radius: if fully_animated {
                mix(self.radius, to.radius)
            } else {
                to.radius
            },
            top: mix_colour(self.top, to.top, t),
            bottom: mix_colour(self.bottom, to.bottom, t),
            idle_shadow: mix(self.idle_shadow, to.idle_shadow),
            hover_shadow: mix(self.hover_shadow, to.hover_shadow),
            tail: mix(self.tail, to.tail),
            glass: mix(self.glass, to.glass),
        }
    }
}

#[derive(Clone, Copy)]
struct Bar {
    layout: ToolbarLayout,
    frame: ToolbarFrame,
    fill: Fill,
    rects: [Option<Rect>; ITEM_COUNT],
}

impl Bar {
    fn new(layout: ToolbarLayout, frame: ToolbarFrame, order: &ToolbarOrder) -> Self {
        let mut rects = [None; ITEM_COUNT];
        for &slot in order.items() {
            if let Slot::Item(item) = slot {
                rects[item_index(item)] = layout.item(item);
            }
        }
        Self {
            fill: Fill::new(&layout, &frame),
            layout,
            frame,
            rects,
        }
    }

    fn key(&self) -> (ToolbarStyle, PinnedStyle) {
        (
            self.layout.theme.toolbar_style,
            self.layout.theme.pinned_style,
        )
    }

    fn pins_differ(&self, next: &Self) -> bool {
        self.key() != next.key()
            || self.layout.pin_menu.is_some() != next.layout.pin_menu.is_some()
            || self.frame.pins[..usize::from(self.frame.pin_count).min(MAX_PINS)]
                != next.frame.pins[..usize::from(next.frame.pin_count).min(MAX_PINS)]
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct StyleMotion {
    shown: Option<Bar>,
    from: Option<(Bar, u64)>,
}

pub(super) struct StyleFrame {
    pub fill: Fill,
    pub new_pins: f32,
    pub old_pins: Option<(ToolbarLayout, ToolbarFrame, f32)>,
    rects: [Option<Rect>; ITEM_COUNT],
}

impl StyleFrame {
    pub fn item(&self, item: Target) -> Option<Rect> {
        self.rects[item_index(item)]
    }
}

impl StyleMotion {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn glass(&self, theme: &Theme, now: u64) -> f32 {
        let to = f32::from(theme.toolbar_style == ToolbarStyle::Glass);
        if theme.animations == Animations::Off {
            return to;
        }
        if let Some(shown) = self.shown
            && shown.key() != (theme.toolbar_style, theme.pinned_style)
        {
            return shown.fill.glass;
        }
        self.from.map_or(to, |(from, since)| {
            let t = style_progress(theme, since, now);
            from.fill.glass + (to - from.fill.glass) * t
        })
    }

    pub fn advance(
        &mut self,
        layout: ToolbarLayout,
        frame: ToolbarFrame,
        order: &ToolbarOrder,
        now: u64,
    ) -> StyleFrame {
        let mut next = Bar::new(layout, frame, order);
        let theme = &layout.theme;
        if theme.animations == Animations::Off {
            self.from = None;
        } else if let Some(shown) = self.shown
            && shown.key() != next.key()
        {
            self.from = Some((shown, now));
        }
        let mut old_pins = None;
        let mut new_pins = 1.0;
        if let Some((from, since)) = self.from {
            let t = style_progress(theme, since, now);
            if t < 1.0 {
                let moving = theme.animations == Animations::Full;
                let replace_pins = from.pins_differ(&next);
                next.fill = from.fill.interpolate(next.fill, t, moving);
                if moving {
                    for (i, rect) in next.rects.iter_mut().enumerate() {
                        if let (Some(a), Some(b)) = (from.rects[i], *rect)
                            && (i < 6 || from.frame.pins[i - 6] == next.frame.pins[i - 6])
                        {
                            *rect = Some(mix_rect(a, b, t));
                        }
                    }
                }
                if replace_pins {
                    // Shared space between the old and new controls never holds
                    // two readable labels at once.
                    let outgoing = (1.0 - t / 0.55).max(0.0);
                    if outgoing > 0.0 {
                        old_pins = Some((from.layout, from.frame, outgoing));
                    }
                    new_pins = ((t - 0.38) / 0.62).clamp(0.0, 1.0);
                }
            } else {
                self.from = None;
            }
        }
        self.shown = Some(next);
        StyleFrame {
            fill: next.fill,
            rects: next.rects,
            new_pins,
            old_pins,
        }
    }
}

fn style_progress(theme: &Theme, since: u64, now: u64) -> f32 {
    ease_out_cubic(progress(
        since,
        now,
        Theme::ns(theme.control_slide_ms * 1.5),
    ))
}

/// What is still visible after a pin has been removed. Coordinates are in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrownPin {
    pub rect: Rect,
    pub direction: [f32; 2],
    pub since_ns: u64,
    pub row: u16,
    pub icon: icons::Icon,
    pub widget: Option<RowWidget>,
}

impl ThrownPin {
    pub fn duration(theme: &Theme) -> u64 {
        if theme.animations == Animations::Off {
            0
        } else {
            Theme::ns(theme.control_slide_ms * 1.5)
        }
    }

    pub fn is_visible(self, theme: &Theme, now: u64) -> bool {
        now.saturating_sub(self.since_ns) < Self::duration(theme)
    }

    pub(super) fn pose(self, theme: &Theme, now: u64, scale: f32) -> (Affine, f32) {
        let t = progress(self.since_ns, now, Self::duration(theme));
        let opacity = 1.0 - ease_out_quad(t);
        if theme.animations != Animations::Full {
            return (Affine::IDENTITY, opacity);
        }
        let [dx, dy] = self.direction;
        let distance = 62.0 * scale * ease_out_cubic(t);
        let turn = if dx < 0.0 { -0.22 } else { 0.22 };
        (
            Affine::about(
                self.rect.centre(),
                1.0 - 0.34 * t,
                turn * t,
                [dx * distance, dy * distance],
            ),
            opacity,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_morph_the_bar_move_its_buttons_and_crossfade_pins() {
        let start = Theme {
            toolbar_style: ToolbarStyle::Floating,
            pinned_style: PinnedStyle::Icons,
            ..Theme::default()
        };
        let end = Theme {
            toolbar_style: ToolbarStyle::Glass,
            pinned_style: PinnedStyle::Menu,
            ..start
        };
        let layout = |theme| ToolbarLayout::new(1280.0, 720.0, theme, 1);
        let frame = ToolbarFrame {
            pin_count: 1,
            ..ToolbarFrame::default()
        };
        let order = ToolbarOrder::new([], 1);
        let mut motion = StyleMotion::default();
        let initial = motion.advance(layout(&start), frame, &order, 0);
        let first = motion.advance(layout(&end), frame, &order, 1);
        assert_eq!(first.fill.rect, initial.fill.rect);
        assert_eq!(first.item(Target::Settings), initial.item(Target::Settings));
        assert_eq!(first.new_pins, 0.0);
        assert!(first.old_pins.is_some());
        let duration = Theme::ns(end.control_slide_ms * 1.5);
        let middle = motion.advance(layout(&end), frame, &order, 1 + duration / 2);
        assert!(
            middle.fill.rect.x > layout(&end).bar.x && middle.fill.rect.x < initial.fill.rect.x
        );
        assert!(middle.fill.glass > 0.0 && middle.fill.glass < 1.0);
        assert_eq!(middle.fill.glass, motion.glass(&end, 1 + duration / 2));
        assert!(middle.new_pins > 0.0 && middle.new_pins < 1.0);
        let settled = motion.advance(layout(&end), frame, &order, 1 + duration);
        assert_eq!(settled.fill.rect, layout(&end).bar);
        assert_eq!(settled.item(Target::Settings), Some(layout(&end).settings));
        assert_eq!(settled.new_pins, 1.0);
        assert!(settled.old_pins.is_none());
    }

    #[test]
    fn a_throw_moves_and_fades_or_only_fades_in_reduced_mode() {
        let pin = ThrownPin {
            rect: Rect {
                x: 50.0,
                y: 120.0,
                width: 100.0,
                height: 32.0,
            },
            direction: [0.0, 1.0],
            since_ns: 7,
            row: 1,
            icon: icons::Icon::Pin,
            widget: None,
        };
        let theme = Theme::default();
        let now = pin.since_ns + ThrownPin::duration(&theme) / 2;
        let (map, alpha) = pin.pose(&theme, now, 1.0);
        let [x, y] = map.apply(pin.rect.centre());
        assert!((x - pin.rect.centre()[0]).abs() < 0.01);
        assert!(y > pin.rect.centre()[1]);
        assert!(alpha > 0.0 && alpha < 1.0);
        let reduced = theme.with_animations(Animations::Reduced, 1.0);
        assert_eq!(pin.pose(&reduced, now, 1.0), (Affine::IDENTITY, alpha));
        let off = theme.with_animations(Animations::Off, 1.0);
        assert!(!pin.is_visible(&off, pin.since_ns));
        assert!(!pin.is_visible(&theme, pin.since_ns + ThrownPin::duration(&theme)));
    }
}
