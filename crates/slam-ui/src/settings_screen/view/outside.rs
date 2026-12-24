//! Rows shown away from the panel: pinned to the toolbar, in popups and on other screens.

use super::*;

/// The boxes of the parts of one row (see [`SettingsView::row_boxes`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowBoxes {
    /// The row's inside, without the card's padding at its sides.
    pub inner: Rect,
    /// The name's text, as wide as it is laid out.
    pub label: Rect,
    /// The restart badge, after the name.
    pub badge: Option<Rect>,
    /// The help mark, after the name (and the badge).
    pub help: Option<Rect>,
    pub hints: [Rect; MAX_HINT_LINES],
    /// Where the line of name, badge and help mark ends: the changed dot goes after it.
    pub tail: f32,
    /// The vertical centre of that line: the name's last one when it wraps.
    pub line_cy: f32,
}

/// The pinned row's give (ADR-0233): everything the row drew since `first` (its shapes and
/// its texts: the focus band, the label, the control) moves as one about the row's centre.
pub(super) fn apply_pin_feedback(
    shapes: &mut ShapeBatch,
    text: &mut SpriteBatch,
    feedback: Option<((usize, usize), Affine)>,
) {
    if let Some((first, transform)) = feedback {
        shapes.transform_from(first.0, &transform, [1.0; 4]);
        text.transform_from(first.1, &transform, [1.0; 4]);
    }
}

impl SettingsView {
    /// Draws row `row` alone, as the toolbar's popup shows it (ADR-0168): its name and its
    /// widget in the state `widget`, laid out by `layout` ([`SettingsLayout::single`]) at
    /// slot 0. `panel_width` and `height` are the sizes the texts are laid out for, as
    /// [`SettingsView::push`] takes them. Buttons, keys and notes draw nothing but the
    /// name. Does not allocate once laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn push_row(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        panel_width: f32,
        height: f32,
        row: usize,
        widget: &RowWidget,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let frame = Frame {
            width: panel_width,
            height,
        };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        let (theme, scale) = (layout.theme, layout.scale);
        let pad = theme.widget_pad * scale;
        let Some(view) = self.views.get_mut(row) else {
            return;
        };
        let caption = layout.label(0);
        if caption.width > 0.0 {
            let label = if layout.pin_row {
                let (line, metrics) = &mut self.pin_rows[row];
                let width = (caption.width - pad).max(0.0);
                if *metrics != Some((scale, width)) {
                    *metrics = Some((scale, width));
                    self.type_setter.lay_out_ellipsis(
                        line,
                        theme.semibold_face(pins::CARD_LABEL * scale),
                        width,
                        1,
                    );
                }
                line
            } else {
                &self.popup_labels[row]
            };
            push_left(
                text,
                label,
                &caption,
                pad,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
        }
        if matches!(widget, RowWidget::Nav) {
            let arrow = Rect {
                x: layout.row(0).x + layout.row(0).width - 24.0 * scale,
                width: 24.0 * scale,
                ..layout.row(0)
            };
            icons::push_icon(
                text,
                glyphs,
                &arrow,
                0.72,
                faded(theme.text, opacity),
                icons::Icon::Link,
                &theme,
            );
            return;
        }
        match (view, widget) {
            (RowView::Toggle(_), RowWidget::Toggle(toggle)) => {
                let bounds = ToggleLayout::new(layout.row(0), &theme, scale);
                ToggleView::new(theme).push_at(shapes, toggle, &bounds, opacity, white, now_ns);
            }
            (RowView::Slider(view), RowWidget::Slider(slider)) => {
                let bounds = layout.slider(0, Grow::default());
                view.push_themed(
                    shapes, text, glyphs, slider, &bounds, opacity, white, now_ns, &theme, false,
                );
            }
            (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) => {
                let bounds = layout.dropdown_at(0, dropdown.count());
                view.set_theme(&theme);
                view.push_plain(
                    shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
                );
            }
            (RowView::Segmented(view), RowWidget::Segmented(segmented)) => {
                let bounds = layout.segmented_at(0, segmented.count());
                view.set_theme(&theme);
                view.push(
                    shapes, text, glyphs, segmented, &bounds, opacity, white, now_ns,
                );
            }
            _ => {}
        }
    }

    /// Where the parts of row `row` at `slot` go: the name, the restart badge and the help
    /// mark after it, and the hint lines (under the name of a toggle, under the control of
    /// the other rows). `hinted` is whether the hint shows. No two overlap (ADR-0180), and
    /// none leaves the row's inside.
    pub(crate) fn row_boxes(
        &self,
        layout: &SettingsLayout,
        row: usize,
        slot: usize,
        hinted: bool,
        short: bool,
        grow: Grow,
    ) -> RowBoxes {
        let scale = layout.scale;
        let pad = self.theme.widget_pad * scale;
        let cell = layout.cell();
        let view = self.views.get(row);
        let cells = view.map_or(FIELD_CELLS, |v| view_cells(v, hinted, short)) + grow.total();
        let inner = layout.inner(slot, cells);
        let toggle = matches!(view, Some(RowView::Toggle(_)));
        let area = if toggle {
            let track = (self.theme.widget_toggle_width + self.theme.widget_pad) * scale;
            // The name and the hint under it are one block in the middle of the row, as the
            // track is.
            let (y, height) = if hinted {
                let name = self.labels.get(row).map_or(0.0, |l| l.layout.height());
                let hint = self.hints.get(row).map_or(0.0, |lines| {
                    lines.iter().map(|l| l.layout.height()).sum::<f32>() + HINT_GAP * cell
                });
                (inner.y + (inner.height - name - hint) / 2.0, name)
            } else {
                (inner.y, inner.height)
            };
            Rect {
                y,
                height,
                width: (inner.width - track).max(0.0),
                ..inner
            }
        } else if matches!(
            view,
            Some(RowView::Note | RowView::Preview | RowView::Strip | RowView::Status(_))
        ) {
            inner
        } else {
            layout.label_g(slot, grow)
        };
        let gap = pad / 2.0;
        let text = self
            .labels
            .get(row)
            .map_or(0.0, |line| line.layout.width())
            .min(area.width);
        let label = Rect {
            width: text,
            ..area
        };
        // The badge, the help mark and the dot follow the name's last line, so that a name
        // that wraps keeps them off its text.
        let (last_width, line_cy) = self.labels.get(row).map_or((text, area.y), |line| {
            let lines = line.layout.lines();
            let count = lines.len().max(1) as f32;
            let height = line.layout.height();
            let top = area.y + (area.height - height) / 2.0;
            let last = lines.last().map_or(text, |l| l.width).min(area.width);
            let line_h = height / count;
            // Never below the name's own area, whatever the lines it was given.
            let bottom = area.y + area.height - line_h / 2.0;
            (last, (top + height - line_h / 2.0).min(bottom.max(area.y)))
        });
        let mut x = area.x + last_width + gap;
        let centred = |x: f32, width: f32, height: f32| Rect {
            x,
            y: (line_cy - height / 2.0).min(area.y + area.height - height),
            width,
            height,
        };
        let badge = self.meta.get(row).is_some_and(|m| m.2).then(|| {
            let [width, height] = self.badge_size;
            let rect = centred(x, width, height);
            x += width + gap;
            rect
        });
        let help = self.help.get(row).is_some_and(Option::is_some).then(|| {
            let side = self.theme.tooltip_mark_size * scale;
            let rect = centred(x, side, side);
            x += side + gap;
            rect
        });
        let mut hints = [Rect::default(); MAX_HINT_LINES];
        if let Some(lines) = self.hints.get(row) {
            if toggle {
                let mut y = area.y + area.height + HINT_GAP * cell;
                for (slot, line) in hints.iter_mut().zip(lines) {
                    let height = line.layout.height();
                    *slot = Rect {
                        y,
                        height,
                        width: area.width,
                        ..inner
                    };
                    y += height;
                }
            } else if let Some(line) = lines.first() {
                let widget = layout.widget_g(slot, grow);
                let below = widget.y + widget.height;
                let height = line.layout.height();
                hints[0] = Rect {
                    y: below
                        + if grow.tight {
                            0.25 * cell
                        } else {
                            (3.0 * cell - height) / 2.0
                        },
                    height,
                    ..inner
                };
            }
        }
        RowBoxes {
            inner,
            label,
            badge,
            help,
            hints,
            // `x` is a gap past the last part.
            tail: x - gap,
            line_cy,
        }
    }

    pub(crate) fn pin_heading(&self, row: usize) -> Option<&Line> {
        self.pin_headings.get(row)
    }

    pub(crate) fn pin_chip_lines(
        &mut self,
        row: usize,
        widget: &RowWidget,
        scale: f32,
        width: f32,
    ) -> (Option<&Line>, Option<&Line>) {
        let name = self
            .pin_names
            .iter()
            .find(|(index, _)| *index == row)
            .map(|(_, line)| line);
        let face = self.theme.semibold_face(pins::CHIP * scale);
        let source = match (self.views.get_mut(row), widget) {
            (Some(RowView::Slider(view)), RowWidget::Slider(slider)) => {
                Some(view.value_line(slider.value(), scale))
            }
            (Some(RowView::Dropdown(view)), RowWidget::Dropdown(choice)) => {
                return (name, view.chip_line(choice.selected(), face, width));
            }
            (Some(RowView::Segmented(view)), RowWidget::Segmented(choice)) => {
                view.option_line(choice.selected())
            }
            _ => None,
        };
        let value = source.map(|source| {
            let (line, metrics) = &mut self.pin_values[row];
            if line.text != source.text || *metrics != Some((scale, width)) {
                line.text.clone_from(&source.text);
                self.type_setter.lay_out_ellipsis(line, face, width, 1);
                *metrics = Some((scale, width));
            }
            &*line
        });
        (name, value)
    }

    pub(crate) fn pin_list_showing(&self, row: usize) -> bool {
        matches!(self.views.get(row), Some(RowView::Dropdown(view)) if view.is_pin_list_showing())
    }

    pub(crate) fn clear_pin_list(&mut self, row: usize) {
        if let Some(RowView::Dropdown(view)) = self.views.get_mut(row) {
            view.clear_pin_list();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_pin_slider(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        row: usize,
        slider: &crate::widgets::Slider,
        layout: &SliderLayout,
        white: AtlasRegion,
        now_ns: u64,
        theme: &Theme,
    ) {
        if let Some(RowView::Slider(view)) = self.views.get_mut(row) {
            view.push_themed(
                shapes, text, glyphs, slider, layout, 1.0, white, now_ns, theme, false,
            );
        }
    }

    pub(super) fn pin_press(
        snapshot: &SettingsSnapshot,
        now: u64,
        theme: &Theme,
    ) -> Option<(usize, f32)> {
        let (row, since) = snapshot.pin_feedback?;
        if theme.animations != Animations::Full {
            return None;
        }
        let t = progress(since, now, Theme::ns(theme.control_slide_ms * 1.5));
        if t >= 1.0 {
            return None;
        }
        let wave = if t < 0.34 {
            (t / 0.34).min(1.0)
        } else {
            1.0 - ease_out_back((t - 0.34) / 0.66)
        };
        Some((row, 1.0 - 0.07 * wave))
    }
}
