use super::*;
use crate::anim::{ease_out_back, linear};

/// Extra cells for the live preview, its selectable pins and the icon palette.
pub const EDITOR_EXTRA_CELLS: u8 = 9;

/// The editor's visible state travels with the settings page for its transition out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorFrame {
    pub pins: [u16; MAX_PINS],
    pub icons: [Option<icons::Icon>; MAX_PINS],
    pub count: u8,
    pub order: Option<ToolbarOrder>,
    pub transparency: f32,
    pub pulse: Option<(u16, u64)>,
    pub selected: Option<usize>,
    pub choices: Option<[icons::Icon; 4]>,
    pub variant: u8,
    pub drag: Option<(Target, [f32; 2], bool)>,
}

impl ToolbarFrame {
    pub fn editor(&self) -> EditorFrame {
        EditorFrame {
            pins: self.pins,
            icons: self.pin_icons,
            count: self.pin_count,
            order: self.order,
            transparency: self.transparency,
            pulse: self.pin_pulse,
            selected: self.editor_pin,
            choices: self.editor_choices,
            variant: self.editor_variant,
            drag: self.editor_drag,
        }
    }
}

/// Hit regions shared by the toolbar editor's input and drawing.
#[derive(Clone, Copy, Debug)]
pub struct EditorLayout {
    pub bar: ToolbarLayout,
    pub choices: [Rect; 4],
    pub reset: Rect,
    bounds: Rect,
    viewport: Rect,
    pins: [Rect; MAX_PINS],
    count: usize,
    pin_name: Rect,
}

impl EditorLayout {
    pub fn new(
        bounds: Rect,
        viewport: Rect,
        height: f32,
        theme: &Theme,
        order: &ToolbarOrder,
        count: usize,
    ) -> Self {
        let scale = theme.scale(height);
        let count = count.min(MAX_PINS);
        let pad = theme.widget_pad * scale * 0.6;
        let width = (bounds.width - 2.0 * pad).max(0.0);
        let height_room = (bounds.height - 2.0 * pad).max(0.0);
        let lane = height_room * 0.23;
        let mut margins = theme.toolbar_floating_margins.map(|margin| margin * 0.22);
        let unit = scale.max(f32::EPSILON);
        margins[0] = margins[0].min(lane * 0.18 / unit);
        let bar_height = lane * (theme.toolbar_height / 56.0).clamp(0.55, 1.0);
        let mini_theme = Theme {
            toolbar_height: (bar_height / unit - margins[0]).max(0.0),
            toolbar_floating_margins: margins,
            ..*theme
        };
        let mut bar = ToolbarLayout::place(width, height, &mini_theme, count, None, order, true);
        let origin = [bounds.x + pad, bounds.y + pad];
        bar.bar.x += origin[0];
        bar.bar.y += origin[1];
        for slot in order.items() {
            if let Slot::Item(item) = *slot
                && let Some(rect) = bar.item_mut(item)
            {
                rect.x += origin[0];
                rect.y += origin[1];
            }
        }
        let size = lane.min(width / (MAX_PINS + 1) as f32);
        let pins = std::array::from_fn(|i| Rect {
            x: origin[0] + size * i as f32,
            y: origin[1] + lane,
            width: size,
            height: lane,
        });
        let reset = Rect {
            x: origin[0] + width - size,
            ..pins[0]
        };
        let pin_name = Rect {
            x: origin[0] + scale * 2.0,
            y: origin[1] + 2.0 * lane,
            width: width - 2.0 * scale,
            height: height_room * 0.16,
        };
        let choices = std::array::from_fn(|i| Rect {
            x: origin[0] + width * i as f32 / 4.0,
            y: pin_name.y + pin_name.height,
            width: width / 4.0,
            height: height_room - 2.0 * lane - pin_name.height,
        });
        Self {
            bar,
            choices,
            reset,
            bounds,
            viewport,
            pins,
            count,
            pin_name,
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.bounds.contains(x, y) && self.viewport.contains(x, y)
    }

    pub fn pin_at(&self, x: f32, y: f32) -> Option<usize> {
        self.contains(x, y)
            .then(|| {
                self.pins[..self.count]
                    .iter()
                    .position(|pin| pin.contains(x, y))
            })
            .flatten()
    }

    pub fn pin_drop(&self, x: f32, y: f32) -> Option<(Slot, bool)> {
        let pin = self.pin_at(x, y)?;
        Some((
            Slot::Item(Target::Pin(pin)),
            x >= self.pins[pin].centre()[0],
        ))
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ItemMotion {
    key: Option<u16>,
    last_used: u64,
    x: Towards,
    hover: Towards,
}

pub(crate) struct EditorView {
    labels: Vec<(icons::Icon, Line)>,
    bar: [ItemMotion; MAX_PINS + 6],
    pins: [ItemMotion; MAX_PINS],
    chosen: Option<(u16, u8)>,
    since: u64,
}

impl EditorView {
    pub fn new(labels: &[(icons::Icon, String)]) -> Self {
        Self {
            labels: labels
                .iter()
                .map(|(icon, text)| (*icon, Line::new(text)))
                .collect(),
            bar: [ItemMotion::default(); MAX_PINS + 6],
            pins: [ItemMotion::default(); MAX_PINS],
            chosen: None,
            since: 0,
        }
    }

    pub fn lay_out(&mut self, typesetter: &mut Typesetter, theme: &Theme, scale: f32, width: f32) {
        let room = (width - 1.2 * theme.widget_pad * scale) / 4.0 - 8.0 * scale;
        for (_, line) in &mut self.labels {
            typesetter.lay_out_wrapped(line, theme.note_face(scale), room.max(0.0));
        }
    }

    pub fn carry_motion(&mut self, old: &Self) {
        self.bar = old.bar;
        self.pins = old.pins;
        self.chosen = old.chosen;
        self.since = old.since;
    }

    pub fn pending(&self, glyphs: &mut GlyphCache) -> usize {
        self.labels
            .iter()
            .flat_map(|(_, line)| line.layout.glyphs())
            .filter(|glyph| matches!(glyphs.glyph(GlyphKey::of(glyph)), Glyph::Pending))
            .count()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &EditorFrame,
        name: Option<&Line>,
        layout: &EditorLayout,
        theme: &Theme,
        opacity: f32,
        pointer: Option<[f32; 2]>,
        white: AtlasRegion,
        now: u64,
    ) {
        let count = usize::from(frame.count);
        let order = frame.order.unwrap_or_else(|| ToolbarOrder::new([], count));
        let bar = &layout.bar;
        let scale = bar.scale;
        let duration = if theme.animations == Animations::Full {
            Theme::ns(theme.control_slide_ms * 1.7)
        } else {
            0
        };
        let [x, y] = pointer.unwrap_or([f32::NEG_INFINITY; 2]);
        let fill = match theme.toolbar_style {
            ToolbarStyle::Glass => faded(theme.bg[2], 1.0 - frame.transparency),
            ToolbarStyle::Fade => faded(theme.toolbar_fill, 0.95),
            _ => theme.bg[1],
        };
        shapes.push_shape(&Shape {
            radius: theme.button_radius * scale,
            gradient: (theme.toolbar_style == ToolbarStyle::Fade)
                .then(|| Gradient::Vertical(faded(theme.toolbar_fill, 0.27 * opacity))),
            ..Shape::new(
                white.texture,
                white.uv,
                [bar.bar.x, bar.bar.y],
                [bar.bar.width, bar.bar.height],
                faded(fill, opacity),
            )
        });
        for slot in order.items() {
            let Slot::Item(item) = *slot else { continue };
            let Some(rect) = bar.item(item) else { continue };
            let icon = match item {
                Target::Settings => icons::Icon::Gear,
                Target::Home => icons::Icon::Home,
                Target::Player => icons::Icon::Note,
                Target::Clock => icons::Icon::Offset,
                Target::Notifications => icons::Icon::Bell,
                Target::PinMenu => icons::Icon::Pin,
                Target::Pin(pin) => frame.icons[pin].unwrap_or(icons::Icon::Pin),
            };
            let (at, hover) = motion(
                &mut self.bar,
                item_key(item, frame),
                rect,
                layout.bounds.x,
                rect.contains(x, y),
                pointer.map(|_| now),
                duration,
            );
            let plate = inset_item(at, scale, 2.0);
            draw(
                shapes,
                white,
                &plate,
                faded(theme.bg[3], hover * opacity),
                Look::Round,
                theme,
                scale,
            );
            icons::push_icon(
                text,
                glyphs,
                &at,
                (theme.toolbar_icon_share + 0.05 * hover).min(1.0),
                faded(theme.text, opacity),
                icon,
                theme,
            );
        }
        let pulse = frame.pulse.and_then(|(row, since)| {
            let t = progress(since, now, 1_000_000_000);
            (t < 1.0).then_some((row, 1.0 - ease_out_cubic(t)))
        });
        for (i, rect) in layout.pins[..count].iter().copied().enumerate() {
            let (at, hover) = motion(
                &mut self.pins,
                frame.pins[i],
                rect,
                layout.bounds.x,
                rect.contains(x, y),
                pointer.map(|_| now),
                duration,
            );
            let plate = inset_item(at, scale, 2.3);
            let selected = frame.selected == Some(i);
            let fill = if selected {
                theme.button_hover_fill
            } else {
                theme.bg[2]
            };
            draw(
                shapes,
                white,
                &plate,
                faded(fill, opacity),
                Look::Round,
                theme,
                scale,
            );
            if let Some((row, strength)) = pulse
                && frame.pins[i] == row
            {
                push_pin_pulse(shapes, white, &plate, strength * opacity, theme, scale);
            }
            if selected || hover > 0.0 {
                outline(
                    shapes,
                    white,
                    plate,
                    theme,
                    scale,
                    opacity * if selected { 0.9 } else { hover * 0.55 },
                );
            }
            let icon = frame.icons[i].unwrap_or(icons::Icon::Pin);
            icons::push_icon(
                text,
                glyphs,
                &at,
                0.52 + 0.05 * hover,
                faded(theme.text, opacity),
                icon,
                theme,
            );
        }
        let reset = inset_item(layout.reset, scale, 2.5);
        draw(
            shapes,
            white,
            &reset,
            faded(theme.bg[2], opacity),
            Look::Round,
            theme,
            scale,
        );
        icons::push_icon(
            text,
            glyphs,
            &layout.reset,
            0.49,
            faded(theme.text, opacity),
            icons::Icon::Reset,
            theme,
        );

        if let Some((item, [x, y], pins)) = frame.drag
            && pointer.is_some()
        {
            if pins {
                if let Target::Pin(pin) = item
                    && let Some(&rect) = layout.pins.get(pin)
                {
                    let plate = inset_item(rect, scale, 2.3);
                    outline(shapes, white, plate, theme, scale, opacity);
                }
                if let Some((Slot::Item(Target::Pin(pin)), after)) = layout.pin_drop(x, y)
                    && item != Target::Pin(pin)
                {
                    let rect = layout.pins[pin];
                    let x = if after { rect.x + rect.width } else { rect.x };
                    let mark = Rect {
                        x: x - scale,
                        width: 2.0 * scale,
                        ..rect
                    };
                    draw(
                        shapes,
                        white,
                        &mark,
                        faded(theme.primary, opacity),
                        Look::Round,
                        theme,
                        scale,
                    );
                }
            } else {
                push_drag(shapes, white, bar, item, [x, y], theme);
            }
        }

        let Some((pin, choices)) = frame.selected.zip(frame.choices) else {
            return;
        };
        let selected = (frame.pins[pin], frame.variant);
        if pointer.is_some() && self.chosen != Some(selected) {
            self.since = now;
            self.chosen = Some(selected);
        }
        let t = if duration == 0 {
            1.0
        } else {
            progress(self.since, now, duration)
        };
        let bounce = (t * std::f32::consts::PI).sin() * (1.0 - t) * 0.20;
        if let Some(name) = name {
            push_left(
                text,
                name,
                &layout.pin_name,
                0.0,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
        }
        for (i, (rect, icon)) in layout.choices.into_iter().zip(choices).enumerate() {
            let plate = inset_item(rect, scale, 2.3);
            let selected = usize::from(frame.variant) == i;
            let fill = if selected {
                theme.button_hover_fill
            } else {
                theme.bg[2]
            };
            draw(
                shapes,
                white,
                &plate,
                faded(fill, opacity),
                Look::Round,
                theme,
                scale,
            );
            if selected || rect.contains(x, y) {
                outline(
                    shapes,
                    white,
                    plate,
                    theme,
                    scale,
                    opacity * if selected { 1.0 } else { 0.55 },
                );
            }
            let name = self
                .labels
                .iter()
                .find(|(candidate, _)| *candidate == icon)
                .map(|(_, line)| line);
            let height = name.map_or(plate.height, |line| {
                (plate.height - line.layout.height()).max(0.0)
            });
            let pict = Rect { height, ..plate };
            icons::push_icon(
                text,
                glyphs,
                &pict,
                0.68 + if selected { bounce } else { 0.0 },
                faded(theme.text, opacity),
                icon,
                theme,
            );
            if let Some(name) = name {
                let label = Rect {
                    y: plate.y + height,
                    height: plate.height - height,
                    ..plate
                };
                push_left(
                    text,
                    name,
                    &label,
                    (plate.width - name.layout.width()) / 2.0,
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    theme,
                );
            }
        }
    }
}

fn item_key(item: Target, frame: &EditorFrame) -> u16 {
    match item {
        Target::Pin(pin) => frame.pins[pin],
        Target::Settings => u16::MAX,
        Target::Home => u16::MAX - 1,
        Target::Player => u16::MAX - 2,
        Target::Clock => u16::MAX - 3,
        Target::Notifications => u16::MAX - 4,
        Target::PinMenu => u16::MAX - 5,
    }
}

fn motion(
    slots: &mut [ItemMotion],
    key: u16,
    rect: Rect,
    origin: f32,
    hovered: bool,
    now: Option<u64>,
    duration: u64,
) -> (Rect, f32) {
    let Some(now) = now else { return (rect, 0.0) };
    let x = rect.x - origin;
    let i = slots
        .iter()
        .position(|slot| slot.key == Some(key))
        .unwrap_or_else(|| {
            slots
                .iter()
                .enumerate()
                .min_by_key(|(_, slot)| (slot.key.is_some(), slot.last_used))
                .map_or(0, |(i, _)| i)
        });
    let slot = &mut slots[i];
    if slot.key != Some(key) {
        *slot = ItemMotion {
            key: Some(key),
            last_used: now,
            x: Towards::rest(x, now),
            hover: Towards::default(),
        };
    }
    slot.last_used = now;
    let hover = f32::from(hovered);
    slot.x.aim(x, now, duration, ease_out_back);
    slot.hover.aim(hover, now, duration / 2, linear);
    (
        Rect {
            x: origin + slot.x.at(now, duration, ease_out_back),
            ..rect
        },
        slot.hover.at(now, duration / 2, linear),
    )
}

fn outline(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    plate: Rect,
    theme: &Theme,
    scale: f32,
    opacity: f32,
) {
    shapes.push_shape(&Shape {
        radius: theme.button_radius * scale,
        outline: scale,
        ..Shape::new(
            white.texture,
            white.uv,
            [plate.x, plate.y],
            [plate.width, plate.height],
            faded(theme.primary, opacity),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_button_in_the_editor_is_square_even_with_room_for_a_label() {
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width: 610.0,
            height: 165.0,
        };
        let theme = Theme::default();
        let editor = EditorLayout::new(bounds, bounds, 720.0, &theme, &ToolbarOrder::new([], 3), 3);
        let menu = editor.bar.pin_menu.unwrap();
        assert!((menu.width - menu.height).abs() < 0.01);
        assert_eq!(
            editor.bar.drag_target(menu.centre()[0], menu.centre()[1]),
            Some(Target::PinMenu)
        );
    }

    #[test]
    fn an_item_keeps_its_position_at_drop_then_settles_at_the_new_slot() {
        let mut state = [ItemMotion::default(); 2];
        let first = Rect {
            x: 10.0,
            width: 30.0,
            height: 30.0,
            y: 0.0,
        };
        let last = Rect { x: 70.0, ..first };
        assert_eq!(
            motion(&mut state, 4, first, 0.0, false, Some(1), 100).0,
            first
        );
        assert_eq!(
            motion(&mut state, 4, last, 0.0, false, Some(2), 100).0,
            first
        );
        let between = motion(&mut state, 4, last, 0.0, false, Some(20), 100).0.x;
        assert!(between > first.x && between < last.x);
        assert_eq!(
            motion(&mut state, 4, last, 0.0, false, Some(102), 100).0,
            last
        );
    }
}
