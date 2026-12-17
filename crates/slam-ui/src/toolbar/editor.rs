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
    /// The dragged item and the pointer; for the miniature's own items (`false`) the
    /// item's held left edge and the pointer's y instead.
    pub drag: Option<(Target, [f32; 2], bool)>,
    /// Where the items stand (ADR-0235), the miniature's width over the bar's, and the grid.
    pub positions: ToolbarPositions,
    pub factor: f32,
    pub grid: Option<f32>,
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
            positions: self.positions,
            factor: self.editor_factor,
            grid: self.grid,
        }
    }
}

/// Hit regions shared by the toolbar editor's input and drawing.
#[derive(Clone, Copy, Debug)]
pub struct EditorLayout {
    pub bar: ToolbarLayout,
    pub choices: [Rect; 4],
    bounds: Rect,
    viewport: Rect,
    pins: [Rect; MAX_PINS],
    count: usize,
    pin_name: Rect,
    hint: Rect,
    /// The miniature's bar width over the toolbar's: offsets are scaled by it.
    factor: f32,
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
        let bar_lane = height_room * 0.32;
        let pin_lane = height_room * 0.19;
        let mut margins = theme.toolbar_floating_margins.map(|margin| margin * 0.22);
        let unit = scale.max(f32::EPSILON);
        margins[0] = margins[0].min(bar_lane * 0.18 / unit);
        let bar_height = bar_lane * (theme.toolbar_height / 56.0).clamp(0.55, 1.0);
        let mini_theme = Theme {
            toolbar_height: (bar_height / unit - margins[0]).max(0.0),
            toolbar_floating_margins: margins,
            ..*theme
        };
        let mut bar = ToolbarLayout::place(
            width,
            height,
            &mini_theme,
            count,
            [false; MAX_PINS],
            0.0,
            [0.0; MAX_PINS],
            order,
            true,
        );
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
        let size = pin_lane.min(width / MAX_PINS as f32);
        let pins = std::array::from_fn(|i| Rect {
            x: origin[0] + size * i as f32,
            y: origin[1] + bar_lane,
            width: size,
            height: pin_lane,
        });
        let pin_name = Rect {
            x: origin[0] + scale * 2.0,
            y: origin[1] + bar_lane + pin_lane,
            width: (width - 2.0 * scale).max(0.0),
            height: height_room * 0.14,
        };
        let hint = Rect {
            y: pin_name.y + pin_name.height,
            height: height_room * 0.14,
            ..pin_name
        };
        let tile = (origin[1] + height_room - hint.y - hint.height).min(width / 4.0);
        let choices = std::array::from_fn(|i| Rect {
            x: origin[0] + tile * i as f32,
            y: hint.y + hint.height,
            width: tile,
            height: tile,
        });
        Self {
            bar,
            choices,
            bounds,
            viewport,
            pins,
            count,
            pin_name,
            hint,
            factor: 1.0,
        }
    }

    /// The layout with the items at the toolbar's `positions` (ADR-0235), scaled down by
    /// `factor`, the miniature's bar width over the toolbar's.
    pub fn with_positions(mut self, positions: ToolbarPositions, factor: f32) -> Self {
        self.factor = if factor.is_finite() && factor > 0.0 {
            factor
        } else {
            1.0
        };
        let mut mini = ToolbarPositions::default();
        for (item, pos) in positions.iter() {
            mini.set(
                item,
                Some(ItemPos {
                    offset: pos.offset * self.factor,
                    ..pos
                }),
            );
        }
        self.bar = self.bar.with_positions(mini);
        self
    }

    /// The miniature's bar width over the toolbar's.
    pub fn factor(&self) -> f32 {
        self.factor
    }

    /// The grid step of the toolbar as the miniature has it.
    pub fn grid(&self, grid: Option<f32>) -> Option<f32> {
        grid.map(|step| step * self.factor)
    }

    /// The toolbar's positions after the miniature's `item` is let go with its left edge at
    /// `x` pixels, snapped to the toolbar's grid of `grid` design units when given (the
    /// neighbours part for it). `None` when the item is not on the miniature.
    pub fn drop_positions(
        &self,
        item: Target,
        x: f32,
        grid: Option<f32>,
    ) -> Option<ToolbarPositions> {
        let mini = self.bar.drop_positions(item, x, self.grid(grid))?;
        let mut out = ToolbarPositions::default();
        for (item, pos) in mini.iter() {
            out.set(
                item,
                Some(ItemPos {
                    offset: (pos.offset / self.factor * 100.0).round() / 100.0,
                    ..pos
                }),
            );
        }
        Some(out)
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

    pub fn pin_rect(&self, pin: usize) -> Option<Rect> {
        self.pins[..self.count].get(pin).copied()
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
    hint: Line,
    bar: [ItemMotion; MAX_PINS + 6],
    pins: [ItemMotion; MAX_PINS],
    chosen: Option<(u16, u8)>,
    since: u64,
}

impl EditorView {
    pub fn new(hint: &str) -> Self {
        Self {
            hint: Line::new(hint),
            bar: [ItemMotion::default(); MAX_PINS + 6],
            pins: [ItemMotion::default(); MAX_PINS],
            chosen: None,
            since: 0,
        }
    }

    pub fn lay_out(&mut self, typesetter: &mut Typesetter, theme: &Theme, scale: f32, width: f32) {
        let room = width - (1.2 * theme.widget_pad + 2.0) * scale;
        typesetter.lay_out_wrapped(&mut self.hint, theme.note_face(scale), room.max(0.0));
    }

    pub fn carry_motion(&mut self, old: &Self) {
        self.bar = old.bar;
        self.pins = old.pins;
        self.chosen = old.chosen;
        self.since = old.since;
    }

    pub fn pending(&self, glyphs: &mut GlyphCache) -> usize {
        self.hint
            .layout
            .glyphs()
            .iter()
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
        // A miniature's item held by the pointer follows it; its slot shows where it lands
        // and the grid its steps (ADR-0235).
        let held = frame
            .drag
            .filter(|(_, _, pins)| !pins)
            .filter(|_| pointer.is_some());
        if let Some((item, _, _)) = held {
            if let Some(slot) = bar.item(item) {
                draw(
                    shapes,
                    white,
                    &inset_item(slot, scale, 2.0),
                    faded(theme.primary, 0.45 * opacity),
                    Look::Round,
                    theme,
                    scale,
                );
            }
            if let Some(step) = layout.grid(frame.grid) {
                push_grid(shapes, white, bar, step, theme);
            }
        }
        for slot in order.items() {
            let Slot::Item(item) = *slot else { continue };
            let Some(mut rect) = bar.item(item) else {
                continue;
            };
            let grabbed = held.filter(|(dragged, _, _)| *dragged == item);
            if let Some((_, [left, _], _)) = grabbed {
                rect.x = left;
            }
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
                if grabbed.is_some() { 0 } else { duration },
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
                (theme.toolbar_icon_share * 1.25 + 0.05 * hover).min(1.0),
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
        if let Some((item, [x, y], pins)) = frame.drag
            && pointer.is_some()
            && pins
        {
            {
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
        push_left(
            text,
            &self.hint,
            &layout.hint,
            0.0,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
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
            icons::push_icon(
                text,
                glyphs,
                &plate,
                0.66 + if selected { bounce } else { 0.0 },
                faded(theme.text, opacity),
                icon,
                theme,
            );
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
