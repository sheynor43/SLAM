use super::*;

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
        let lane = ((bounds.height - 2.0 * pad) / 3.0).max(0.0);
        let mini_theme = Theme {
            toolbar_height: lane / scale.max(f32::EPSILON),
            toolbar_floating_margins: [0.0; 4],
            ..*theme
        };
        let mut bar = ToolbarLayout::with_order(width, height, &mini_theme, count, None, order);
        bar.bar.x += bounds.x + pad;
        bar.bar.y += bounds.y + pad;
        for slot in order.items() {
            if let Slot::Item(item) = *slot
                && let Some(rect) = bar.item_mut(item)
            {
                rect.x += bounds.x + pad;
                rect.y += bounds.y + pad;
            }
        }
        let size = lane.min((width / (MAX_PINS + 1) as f32).max(0.0));
        let pins = std::array::from_fn(|i| Rect {
            x: bar.bar.x + size * i as f32,
            y: bar.bar.y + lane,
            width: size,
            height: lane,
        });
        let reset = Rect {
            x: bar.bar.x + width - size,
            y: bar.bar.y + lane,
            width: size,
            height: lane,
        };
        let choice_width = (lane * 1.10).min(width * 0.14);
        let pin_name = Rect {
            x: bar.bar.x + pad,
            y: bar.bar.y + 2.0 * lane,
            width: (width - 4.0 * choice_width - pad).max(0.0),
            height: lane,
        };
        let choices = std::array::from_fn(|i| Rect {
            x: pin_name.x + pin_name.width + choice_width * i as f32,
            width: choice_width,
            ..pin_name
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

impl ToolbarView {
    #[allow(clippy::too_many_arguments)]
    pub fn push_editor(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &SettingsView,
        frame: &ToolbarFrame,
        placement: crate::settings_screen::StripPlacement,
        height: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let theme = self.theme;
        let count = usize::from(frame.pin_count);
        let order = frame.order.unwrap_or_else(|| ToolbarOrder::new([], count));
        let editor = EditorLayout::new(
            placement.rect,
            placement.content,
            height,
            &theme,
            &order,
            count,
        );
        let bar = &editor.bar;
        let scale = bar.scale;
        let opacity = placement.opacity;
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
                Target::Pin(pin) => frame.pin_icons[pin].unwrap_or(icons::Icon::Pin),
            };
            icons::push_icon(
                text,
                glyphs,
                &rect,
                0.54,
                faded(theme.text, opacity),
                icon,
                &theme,
            );
        }
        let pulse = frame.pin_pulse.and_then(|(row, since)| {
            let time = progress(since, now_ns, 1_000_000_000);
            (time < 1.0).then_some((row, 1.0 - ease_out_cubic(time)))
        });
        for (i, rect) in editor.pins[..count].iter().copied().enumerate() {
            let plate = inset_item(rect, scale, 2.0);
            let selected = frame.editor_pin == Some(i);
            let colour = if selected {
                theme.button_hover_fill
            } else {
                theme.bg[2]
            };
            draw(
                shapes,
                white,
                &plate,
                faded(colour, opacity),
                Look::Round,
                &theme,
                scale,
            );
            if let Some((row, strength)) = pulse
                && frame.pins[i] == row
            {
                push_pin_pulse(shapes, white, &plate, strength * opacity, &theme, scale);
            }
            if selected {
                shapes.push_shape(&Shape {
                    radius: theme.button_radius * scale,
                    outline: scale,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        [plate.x, plate.y],
                        [plate.width, plate.height],
                        faded(theme.control_accent, opacity),
                    )
                });
            }
            let icon = frame.pin_icons[i].unwrap_or(icons::Icon::Pin);
            icons::push_icon(
                text,
                glyphs,
                &rect,
                0.54,
                faded(theme.text, opacity),
                icon,
                &theme,
            );
        }
        icons::push_icon(
            text,
            glyphs,
            &editor.reset,
            0.51,
            faded(theme.text, opacity),
            icons::Icon::Reset,
            &theme,
        );
        if let Some((item, [x, y], pins)) = frame.editor_drag {
            if pins {
                if let Some((Slot::Item(Target::Pin(pin)), after)) = editor.pin_drop(x, y)
                    && item != Target::Pin(pin)
                {
                    let rect = editor.pins[pin];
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
                        faded(theme.control_accent, opacity),
                        Look::Round,
                        &theme,
                        scale,
                    );
                }
            } else {
                push_drag(shapes, white, bar, item, [x, y], &theme);
            }
        }
        if let Some((pin, choices)) = frame.editor_pin.zip(frame.editor_choices) {
            let row = usize::from(frame.pins[pin]);
            if let Some([width, _]) = rows.label_extent(row)
                && width < editor.pin_name.width
            {
                rows.push_label(
                    text,
                    glyphs,
                    row,
                    &editor.pin_name,
                    0.0,
                    faded(theme.text, opacity),
                    &theme,
                );
            }
            for (i, (rect, icon)) in editor.choices.into_iter().zip(choices).enumerate() {
                let plate = inset_item(rect, scale, 2.0);
                let selected = usize::from(frame.editor_variant) == i;
                let fill = if selected {
                    theme.button_hover_fill
                } else {
                    theme.bg[2]
                };
                let ink = if selected {
                    theme.primary_light
                } else {
                    theme.text
                };
                draw(
                    shapes,
                    white,
                    &plate,
                    faded(fill, opacity),
                    Look::Round,
                    &theme,
                    scale,
                );
                icons::push_icon(text, glyphs, &rect, 0.56, faded(ink, opacity), icon, &theme);
            }
        }
    }
}
