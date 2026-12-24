//! Key rows: the faces of the keys, the page of binds and the question about a taken key.

use super::*;

/// The texts of key bindings and of the question about a taken key. The application
/// formats them all when the screen opens, so that nothing is formatted later.
#[derive(Clone, Debug, Default)]
pub struct KeyLabels {
    /// An empty slot.
    pub empty: String,
    /// Shown by a key row that waits for a key.
    pub prompt: String,
    /// The name of each keyboard key, indexed by scancode. A scancode past the end shows
    /// as an empty slot.
    pub keys: Vec<String>,
    /// The name of each mouse button, in the order of [`MouseKey::ALL`].
    pub mouse: [String; 5],
    /// The prefixes of the modifiers of a hotkey: "Ctrl+", "Shift+", "Alt+".
    pub mods: [String; 3],
    /// "This input is already bound:".
    pub conflict_title: String,
    /// Captions of the current and prospective binding, respectively.
    pub conflict_current: String,
    pub conflict_new: String,
    /// The answer that keeps the old binding.
    pub conflict_keep: String,
    /// The answer that takes the new one.
    pub conflict_apply: String,
    /// The column headers of the key bindings page.
    pub primary: String,
    pub alternative: String,
    /// The button of a conflicting row that takes the key there ("Unbind there").
    pub unbind: String,
    /// The line under a listening row: the key names `esc` and `del` with what they do.
    pub esc: String,
    pub cancel: String,
    pub del: String,
    pub clear: String,
    /// The page's title ("Key bindings"), the path over it ("Settings › Input") and the
    /// search box's placeholder.
    pub page_title: String,
    pub page_path: String,
    pub page_placeholder: String,
    /// The same three texts of the tablet page.
    pub tablet_title: String,
    pub tablet_path: String,
    pub tablet_placeholder: String,
    /// The same three texts of the Design page.
    pub design_title: String,
    pub design_subtitle: String,
    pub design_placeholder: String,
    /// The same three texts of the sounds page.
    pub sounds_title: String,
    pub sounds_subtitle: String,
    pub sounds_search_placeholder: String,
}

/// How much smaller a key combination that does not fit its field is drawn.
pub(super) const KEY_SHRINK: f32 = crate::theme::typography::MIN_FIT;

/// How far the darker edge under a key plate shows, in reference px.
pub(super) const KEY_EDGE: f32 = 2.0;

/// The lines of [`KeyLabels`], laid out.
pub(super) struct KeyLines {
    pub(super) empty: Line,
    pub(super) prompt: Line,
    pub(super) keys: Vec<Line>,
    pub(super) mouse: Vec<Line>,
    pub(super) mods: Vec<Line>,
    pub(super) title: Line,
    pub(super) current: Line,
    pub(super) new: Line,
    pub(super) keep: Line,
    pub(super) apply: Line,
    pub(super) primary: Line,
    pub(super) alternative: Line,
    pub(super) unbind: Line,
    pub(super) esc: Line,
    pub(super) cancel: Line,
    pub(super) del: Line,
    pub(super) clear: Line,
    /// Each page's title, subtitle and search placeholder, in page-index order.
    pub(super) pages: [[Line; 3]; crate::settings_screen::PAGE_COUNT],
    /// The back button's mark.
    pub(super) back: Line,
}

impl KeyLines {
    pub(super) fn new(labels: &KeyLabels) -> KeyLines {
        let dialog_line = |source: &str| {
            let mut line = Line::with_capacity(source.len(), source.len().max(1));
            line.text.push_str(source);
            line
        };
        KeyLines {
            empty: Line::new(&labels.empty),
            prompt: Line::new(&labels.prompt),
            keys: labels.keys.iter().map(|k| Line::new(k)).collect(),
            mouse: labels.mouse.iter().map(|k| Line::new(k)).collect(),
            mods: labels.mods.iter().map(|k| Line::new(k)).collect(),
            title: dialog_line(&labels.conflict_title),
            current: dialog_line(&labels.conflict_current),
            new: dialog_line(&labels.conflict_new),
            keep: dialog_line(&labels.conflict_keep),
            apply: dialog_line(&labels.conflict_apply),
            primary: Line::new(&labels.primary.to_uppercase()),
            alternative: Line::new(&labels.alternative.to_uppercase()),
            unbind: Line::new(&labels.unbind),
            esc: Line::new(&labels.esc),
            cancel: Line::new(&labels.cancel),
            del: Line::new(&labels.del),
            clear: Line::new(&labels.clear),
            pages: [
                [
                    &labels.page_title,
                    &labels.page_path,
                    &labels.page_placeholder,
                ]
                .map(|text| Line::new(text)),
                [
                    &labels.tablet_title,
                    &labels.tablet_path,
                    &labels.tablet_placeholder,
                ]
                .map(|text| Line::new(text)),
                [
                    &labels.design_title,
                    &labels.design_subtitle,
                    &labels.design_placeholder,
                ]
                .map(|text| Line::new(text)),
                [
                    &labels.sounds_title,
                    &labels.sounds_subtitle,
                    &labels.sounds_search_placeholder,
                ]
                .map(|text| Line::new(text)),
            ],
            back: Line::new("\u{2039}"),
        }
    }

    pub(super) fn extras(&self) -> [&Line; 8] {
        [
            &self.primary,
            &self.alternative,
            &self.unbind,
            &self.esc,
            &self.cancel,
            &self.del,
            &self.clear,
            &self.back,
        ]
    }

    /// The width of `value`'s text: its modifiers and its key.
    pub(super) fn width(&self, value: KeyValue) -> f32 {
        self.prefixes(value)
            .map(|line| line.layout.width())
            .sum::<f32>()
            + self.line(value).layout.width()
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &Line> {
        [
            &self.empty,
            &self.prompt,
            &self.title,
            &self.current,
            &self.new,
            &self.keep,
            &self.apply,
        ]
        .into_iter()
        .chain(&self.keys)
        .chain(&self.mouse)
        .chain(&self.mods)
        .chain(self.extras())
        .chain(self.pages.iter().flatten())
    }

    pub(super) fn all_mut(&mut self) -> impl Iterator<Item = &mut Line> {
        [
            &mut self.empty,
            &mut self.prompt,
            &mut self.title,
            &mut self.current,
            &mut self.new,
            &mut self.keep,
            &mut self.apply,
        ]
        .into_iter()
        .chain(&mut self.keys)
        .chain(&mut self.mouse)
        .chain(&mut self.mods)
    }

    /// The label of `value`'s key; [`KeyLines::prefixes`] has its modifiers.
    pub(super) fn line(&self, value: KeyValue) -> &Line {
        match value {
            KeyValue::Empty => &self.empty,
            KeyValue::Key(code) | KeyValue::Chord { key: code, .. } => {
                self.keys.get(usize::from(code)).unwrap_or(&self.empty)
            }
            KeyValue::Mouse(button) => self
                .mouse
                .get(MouseKey::index(button))
                .unwrap_or(&self.empty),
        }
    }

    /// The modifier prefixes of `value`, in order.
    fn prefixes(&self, value: KeyValue) -> impl Iterator<Item = &Line> {
        let mods = match value {
            KeyValue::Chord { mods, .. } => mods,
            _ => 0,
        };
        [KeyValue::CTRL, KeyValue::SHIFT, KeyValue::ALT]
            .into_iter()
            .zip(&self.mods)
            .filter(move |(bit, _)| mods & bit != 0)
            .map(|(_, line)| line)
    }

    /// Draws `value`, its modifiers first, left in `rect`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push(
        &self,
        text: &mut SpriteBatch,
        value: KeyValue,
        rect: &Rect,
        pad: f32,
        colour: Color,
        glyphs: &mut GlyphCache,
        theme: &Theme,
    ) {
        let mut x = pad;
        for prefix in self.prefixes(value) {
            push_left(text, prefix, rect, x, colour, glyphs, theme);
            x += prefix.layout.width();
        }
        push_left(text, self.line(value), rect, x, colour, glyphs, theme);
    }
}

/// Where a binding row's name goes, `room` wide: flush with its group's title, as every
/// row's name.
pub(in crate::settings_screen) fn bind_name(
    layout: &SettingsLayout,
    slot: usize,
    room: f32,
) -> Rect {
    let inner = layout.inner(slot, TOGGLE_CELLS);
    Rect {
        width: room,
        height: layout.row_cells(slot, TOGGLE_CELLS).height,
        ..inner
    }
}

impl SettingsView {
    fn dialog_key_face(&self) -> Face {
        self.theme
            .regular_face(crate::theme::typography::LG * self.layout.dialog_scale())
    }

    pub(super) fn warm_dialog_key(&mut self) {
        let longest = self
            .keys
            .keys
            .iter()
            .chain(&self.keys.mouse)
            .chain([&self.keys.empty])
            .max_by_key(|key| key.text.len());
        for prefix in &self.keys.mods {
            self.dialog_key.text.push_str(&prefix.text);
        }
        if let Some(key) = longest {
            self.dialog_key.text.push_str(&key.text);
        }
        let face = self.dialog_key_face();
        self.type_setter
            .lay_out_wrapped(&mut self.dialog_key, face, 1.0);
        self.dialog_key.text.clear();
    }

    pub(super) fn prepare_dialog_key(&mut self, value: KeyValue) {
        let face = self.dialog_key_face();
        let width = self.layout.dialog_row(1).width - 18.0 * self.layout.dialog_scale();
        let key = (value, face.size.to_bits(), width.to_bits());
        if self.dialog_key_seen == Some(key) {
            return;
        }
        self.dialog_key_seen = Some(key);
        self.dialog_key.text.clear();
        for prefix in self.keys.prefixes(value) {
            self.dialog_key.text.push_str(&prefix.text);
        }
        self.dialog_key.text.push_str(&self.keys.line(value).text);
        self.type_setter
            .lay_out_wrapped(&mut self.dialog_key, face, width);
    }

    /// Lays every page row's conflict line out once with the longest text it holds, so that
    /// later texts do not grow its buffers on the draw thread; then empties them.
    pub(super) fn warm_conflicts(&mut self) {
        for unit in ["W", "W "] {
            let long: Box<str> = unit.repeat(DYNAMIC_LABEL_CAPACITY / unit.len()).into();
            let texts: Arc<[Box<str>]> = vec![long; self.conflict_lines.len()].into();
            self.conflicts_seen = texts;
            self.refresh_conflicts();
        }
        self.conflicts_seen = Arc::from([]);
        self.refresh_conflicts();
    }

    /// The width a page row's conflict text is cut to.
    pub(super) fn conflict_room(&self) -> f32 {
        (self.layout.inner(0, TOGGLE_HINT_CELLS).width
            - (UNBIND_CELLS as f32 + 2.0) * self.layout.cell())
        .max(0.0)
    }

    /// Takes the page rows' conflict texts from `conflicts_seen` into their lines. Does not
    /// allocate once [`Self::warm_conflicts`] has grown the buffers.
    pub(super) fn refresh_conflicts(&mut self) {
        let note = self.theme.note_face(self.layout.scale);
        let room = self.conflict_room();
        for (i, line) in self.conflict_lines.iter_mut().enumerate() {
            if !matches!(self.views.get(i), Some(RowView::Bind)) {
                continue;
            }
            let source = self.conflicts_seen.get(i).map_or("", |t| &**t);
            if line.text == source {
                continue;
            }
            line.text.clear();
            let mut cut = source.len().min(DYNAMIC_LABEL_CAPACITY);
            while !source.is_char_boundary(cut) {
                cut -= 1;
            }
            line.text.push_str(&source[..cut]);
            self.type_setter.lay_out_ellipsis(line, note, room, 1);
        }
    }

    /// A row of the key bindings page: the name at the left, the binding's plate at the
    /// right (the primary's beside it in a line of two), and under the line the keys that
    /// end the listening, or the conflict with its button.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_bind(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        i: usize,
        mark: Option<Rect>,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let RowWidget::Key(key) = &snapshot.widgets[i] else {
            return;
        };
        let theme = &self.theme;
        let (scale, cell) = (layout.scale, layout.cell());
        let slot = usize::from(snapshot.slots[i]);
        let column = snapshot.columns[i];
        let pad = theme.widget_pad * scale;
        let pointer = snapshot.pointer;
        if column != 1 {
            if let Some(fill) = mark {
                push_row_state(
                    shapes,
                    white,
                    theme,
                    &fill,
                    f32::from(u8::from(snapshot.keyboard_focus)),
                    1.0,
                    cell,
                    opacity,
                    scale,
                );
            }
            let name = bind_name(layout, slot, self.label_room[i]);
            push_marks(
                shapes,
                white,
                &self.labels[i],
                &name,
                &self.marks[i].label,
                faded(theme.highlight, opacity * MARK_OPACITY),
                scale,
            );
            push_left(
                text,
                &self.labels[i],
                &name,
                0.0,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
        }
        // The field, as a slider's value chip: left-aligned regular text, no edge.
        let plate = layout.plate(slot, if column == 2 { 2 } else { 1 });
        let listening = key.is_listening();
        let conflict = snapshot.key_conflicts.get(i).is_some_and(|t| !t.is_empty());
        let empty = key.value() == KeyValue::Empty;
        let hover = plate.contains(pointer[0], pointer[1]);
        let fill = if listening || hover {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        draw(
            shapes,
            white,
            &plate,
            faded(fill, opacity),
            Look::Radius(SETTINGS_CONTROL_RADIUS),
            theme,
            scale,
        );
        if listening {
            self.push_outline(shapes, white, &plate, faded(theme.accent, opacity), scale);
        } else if conflict {
            self.push_outline(shapes, white, &plate, faded(theme.error, opacity), scale);
        }
        let inset = 1.5 * cell;
        let room = (plate.width - 2.0 * inset).max(0.0);
        if listening {
            let line = &self.keys.prompt;
            push_left(
                text,
                line,
                &plate,
                inset,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
            // The caret blinks after the text.
            let blink =
                theme.animations == Animations::Off || (now_ns / CARET_BLINK_NS).is_multiple_of(2);
            if blink {
                let caret = Rect {
                    x: plate.x + inset + line.layout.width() + 0.25 * cell,
                    y: plate.y + (plate.height - 2.5 * cell) / 2.0,
                    width: (scale * 1.5).max(1.0),
                    height: 2.5 * cell,
                };
                draw(
                    shapes,
                    white,
                    &caret,
                    faded(theme.text, opacity),
                    Look::Plain,
                    theme,
                    scale,
                );
            }
        } else if empty {
            push_left(
                text,
                &self.keys.empty,
                &plate,
                inset,
                faded(theme.disabled_text, opacity),
                glyphs,
                theme,
            );
        } else {
            // A combination too long for its field is drawn smaller.
            let keys = if self.keys.width(key.value()) > room {
                &self.keys_small
            } else {
                &self.keys
            };
            keys.push(
                text,
                key.value(),
                &plate,
                inset,
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
        }
        // The line under the row, drawn with the line's first row.
        if column == 1 || !self.hint_shown(snapshot, i) {
            return;
        }
        let sibling = (column == 2).then_some(i + 1).filter(|j| {
            snapshot.columns.get(*j) == Some(&1) && snapshot.slots.get(*j) == snapshot.slots.get(i)
        });
        let rows = [Some(i), sibling];
        let listening_here = rows
            .iter()
            .flatten()
            .any(|r| matches!(&snapshot.widgets[*r], RowWidget::Key(k) if k.is_listening()));
        let line = layout.key_hint_line(slot);
        let indent = Rect {
            x: line.x + pad,
            width: (line.width - pad).max(0.0),
            ..line
        };
        let note_colour = faded(theme.disabled_text, opacity);
        if listening_here {
            // "Esc cancel · Del clear": each key on a small plate.
            let mut x = indent.x;
            for (key_line, what) in [
                (&self.keys.esc, &self.keys.cancel),
                (&self.keys.del, &self.keys.clear),
            ] {
                let width = key_line.layout.width() + pad;
                let height = key_line.layout.height() + pad / 2.0;
                let mini = Rect {
                    x,
                    y: line.y + (line.height - height) / 2.0,
                    width,
                    height,
                };
                draw(
                    shapes,
                    white,
                    &mini,
                    faded(theme.button_fill, opacity),
                    Look::Round,
                    theme,
                    scale,
                );
                push_left(
                    text,
                    key_line,
                    &mini,
                    pad / 2.0,
                    faded(theme.text, opacity),
                    glyphs,
                    theme,
                );
                x += width + pad / 2.0;
                let named = Rect { x, ..indent };
                push_left(text, what, &named, 0.0, note_colour, glyphs, theme);
                x += what.layout.width() + pad * 1.5;
            }
        } else if let Some(row) = rows.iter().flatten().copied().find(|r| {
            snapshot
                .key_conflicts
                .get(*r)
                .is_some_and(|t| !t.is_empty())
        }) {
            push_left(
                text,
                &self.conflict_lines[row],
                &indent,
                0.0,
                faded(theme.error, opacity),
                glyphs,
                theme,
            );
            let button = layout.unbind_button(slot);
            let hover = button.contains(pointer[0], pointer[1]);
            let look = Look::Radius(SETTINGS_PLATE_RADIUS);
            draw(
                shapes,
                white,
                &button,
                faded(
                    if hover {
                        theme.button_hover_fill
                    } else {
                        theme.button_fill
                    },
                    opacity,
                ),
                look,
                theme,
                scale,
            );
            self.push_centred(
                text,
                glyphs,
                &self.keys.unbind,
                &button,
                faded(theme.text, opacity),
            );
        }
    }

    /// The question about a taken key, in place of the rows.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_conflict(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        conflict: &Conflict,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let theme = &self.theme;
        let scale = layout.dialog_scale();
        let pad = DIALOG_GAP * scale;
        let colour = faded(theme.text, opacity);
        let muted = faded(theme.text, opacity * 0.70);
        // The panel remains visible under the darkened modal surface.
        draw(
            shapes,
            white,
            &Rect {
                x: 0.0,
                y: 0.0,
                width: layout.width(),
                height: layout.window_height,
            },
            faded(Color::BLACK, 0.55 * opacity),
            Look::Plain,
            theme,
            scale,
        );
        // The cards are as high as their text. What they differ by from the layout's
        // height moves the parts above them, so the buttons stay where input expects them.
        let cards = [
            (2, conflict.other, &self.keys.current),
            (3, Some(conflict.row), &self.keys.new),
        ]
        .map(|(index, target, caption)| {
            let name = target.and_then(|row| self.dialog_targets.get(row));
            let nominal = layout.dialog_row(index).height;
            let height = name.map_or(-DIALOG_GAP * scale, |name| {
                caption.layout.height()
                    + name.layout.height()
                    + (2.0 * DIALOG_CARD_PAD + DIALOG_CARD_GAP) * scale
            });
            (name, caption, height, height - nominal)
        });
        let cards_grown = cards[1].3;
        let grown = cards[0].3 + cards_grown;
        let lifted = |rect: Rect, by: f32| Rect {
            y: rect.y - by,
            ..rect
        };
        let frame = lifted(layout.dialog(), grown);
        draw(
            shapes,
            white,
            &Rect {
                height: frame.height + grown,
                ..frame
            },
            faded(theme.bg[0], opacity),
            Look::Panel,
            theme,
            scale,
        );
        let heading = lifted(layout.dialog_row(0), grown);
        let icon = Rect {
            x: heading.x,
            y: heading.y + (heading.height - 36.0 * scale) / 2.0,
            width: 36.0 * scale,
            height: 36.0 * scale,
        };
        draw(
            shapes,
            white,
            &icon,
            faded(theme.warning, 0.18 * opacity),
            Look::Round,
            theme,
            scale,
        );
        icons::push_icon(
            text,
            glyphs,
            &icon,
            0.55,
            faded(theme.warning, opacity),
            icons::Icon::Warning,
            theme,
        );
        push_left(
            text,
            &self.keys.title,
            &heading,
            icon.width + pad,
            colour,
            glyphs,
            theme,
        );
        let key = lifted(layout.dialog_row(1), grown);
        draw(
            shapes,
            white,
            &key,
            faded(theme.bg[2], opacity),
            Look::Panel,
            theme,
            scale,
        );
        push_left(
            text,
            &self.dialog_key,
            &key,
            (key.width - self.dialog_key.layout.width()) / 2.0,
            colour,
            glyphs,
            theme,
        );
        // The existing binding (if the conflicting action is exposed in the menu),
        // followed by the binding receiving this key. Names wrap at the card width.
        let inset = theme.settings_card_pad * scale;
        for (i, (name, caption, height, _)) in cards.into_iter().enumerate() {
            let Some(name) = name else {
                continue;
            };
            let up = if i == 0 { grown } else { cards_grown };
            let rect = Rect {
                height,
                ..lifted(layout.dialog_row(2 + i), up)
            };
            draw(
                shapes,
                white,
                &rect,
                faded(theme.bg[1], opacity),
                Look::Panel,
                theme,
                scale,
            );
            let title = Rect {
                y: rect.y + DIALOG_CARD_PAD * scale,
                height: caption.layout.height(),
                ..rect
            };
            push_left(text, caption, &title, inset, muted, glyphs, theme);
            let below = Rect {
                y: title.y + title.height + DIALOG_CARD_GAP * scale,
                height: name.layout.height(),
                ..rect
            };
            push_left(text, name, &below, inset, colour, glyphs, theme);
        }
        let [keep, apply] = layout.conflict_buttons();
        for (rect, line, chosen, primary) in [
            (keep, &self.keys.keep, !conflict.apply, false),
            (apply, &self.keys.apply, conflict.apply, true),
        ] {
            let fill = if primary { theme.accent } else { theme.bg[2] };
            draw(
                shapes,
                white,
                &rect,
                faded(fill, opacity),
                Look::Round,
                theme,
                scale,
            );
            if chosen {
                shapes.push_shape(&Shape {
                    radius: theme.button_radius * scale,
                    outline: 1.4 * scale,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        [rect.x, rect.y],
                        [rect.width, rect.height],
                        faded(theme.primary_light, opacity),
                    )
                });
            }
            push_left(
                text,
                line,
                &rect,
                (rect.width - line.layout.width()) / 2.0,
                colour,
                glyphs,
                theme,
            );
        }
    }
}
