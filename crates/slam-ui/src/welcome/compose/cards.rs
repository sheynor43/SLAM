//! The blocks of choices and values: cards, colour schemes, settings, the import.

use super::*;

/// The colour schemes in a row.
pub(super) const SWATCHES: usize = 7;

/// How far a slider's track takes the pointer above and below, in the mockup's pixels.
pub(super) const TRACK_REACH: f32 = 14.0;

impl Pen {
    /// The schemes, [`SWATCHES`] in a row; returns the height they take with their gap.
    pub(super) fn swatches(&mut self, items: &[Swatch], [x, y]: [f32; 2], room: f32) -> f32 {
        let gap = 10.0;
        let (width, height) = (
            (room - gap * (SWATCHES as f32 - 1.0)) / SWATCHES as f32,
            70.0,
        );
        let strong = self.strong;
        for (i, item) in items.iter().enumerate() {
            let left = x + (i % SWATCHES) as f32 * (width + gap);
            let top = y + (i / SWATCHES) as f32 * (height + gap);
            let area = [left, top, width, height];
            self.plate(area, 10.0, Ink::Bg(1), Some(Hit::Control(item.id)));
            let [back, colours @ ..] = item.colours;
            let paint = |pen: &mut Pen, area: [f32; 4], radius: f32, colour| {
                let rect = pen.rect(area);
                let radius = radius * pen.unit;
                pen.put(Piece::Paint {
                    rect,
                    radius,
                    colour,
                });
            };
            paint(self, [left + 8.0, top + 8.0, width - 16.0, 30.0], 7.0, back);
            for (j, colour) in colours.into_iter().enumerate() {
                let centre = left + width / 2.0 + (j as f32 - 1.0) * 24.0;
                paint(self, [centre - 8.0, top + 15.0, 16.0, 16.0], 8.0, colour);
            }
            let control = self.control(f32::from(u8::from(item.selected)));
            let rect = self.rect(area);
            self.put(Piece::Chosen {
                rect,
                radius: 10.0 * self.unit,
                control,
            });
            let ink = if item.selected { Ink::Text } else { Ink::Dim };
            let at = [left + width / 2.0, top + 53.0];
            self.label(&item.name, (13.0, strong), at, Align::Middle, ink);
        }
        let rows = items.len().div_ceil(SWATCHES) as f32;
        rows * (height + gap) - gap + 24.0
    }

    /// The room a choice of `width` has for its texts, left of its badge.
    fn choice_room(&mut self, item: &Choice, width: f32) -> (f32, f32) {
        let mark = if item.mark == Mark::None { 0.0 } else { 58.0 };
        let left =
            18.0 + if item.enabled || mark == 0.0 {
                38.0
            } else {
                0.0
            } + mark;
        let badge = self.badge_width(&item.badge);
        let badge = if badge > 0.0 { badge + 14.0 } else { 0.0 };
        (left, (width - left - badge - 18.0).max(40.0))
    }

    pub(super) fn choice_height(&mut self, item: &Choice, width: f32) -> f32 {
        let (_, room) = self.choice_room(item, width);
        let before = self.lines.len();
        let (strong, body) = (self.strong, self.body);
        let (_, title) = self.measure(&item.title, 16.0, strong, room);
        let note = if item.note.is_empty() {
            0.0
        } else {
            self.measure(&item.note, 13.5, body, room).1 + 1.0
        };
        self.lines.truncate(before);
        (title + note + 28.0).max(74.0)
    }

    pub(super) fn choice(&mut self, item: &Choice, [x, y, w, h]: [f32; 4]) {
        let was = self.alpha;
        if !item.enabled {
            self.alpha = 0.45;
        }
        let hit = item.enabled.then_some(Hit::Control(item.id));
        self.plate([x, y, w, h], 12.0, Ink::Bg(1), hit);
        let control = self.control(f32::from(u8::from(item.selected)));
        let rect = self.rect([x, y, w, h]);
        self.put(Piece::Chosen {
            rect,
            radius: 12.0 * self.unit,
            control,
        });
        let centre = y + h / 2.0;
        let mut left = x + 18.0;
        if item.enabled || item.mark == Mark::None {
            let rect = self.rect([left, centre - 11.0, 22.0, 22.0]);
            self.put(Piece::Radio { rect, control });
            left += 38.0;
        }
        if item.mark != Mark::None {
            self.plate([left, centre - 21.0, 42.0, 42.0], 11.0, Ink::Bg(2), None);
            let at = [left + 21.0, centre];
            match &item.mark {
                Mark::Icon(icon) => self.icon(*icon, at, 20.0, Ink::Text),
                Mark::Text(text) => {
                    self.label(text, (16.0, CAPS), at, Align::Middle, Ink::Text);
                }
                Mark::None => {}
            }
        }
        self.badge(&item.badge, [x + w - 18.0, centre]);
        let (left, room) = self.choice_room(item, w);
        self.two_lines(&item.title, &item.note, [x + left, centre], room);
        self.alpha = was;
    }

    /// A card's caption and settings; returns the card's height.
    pub(super) fn settings(
        &mut self,
        caption: &str,
        settings: &[Setting],
        [x, top]: [f32; 2],
        width: f32,
    ) -> f32 {
        let body = self.body;
        let strong = self.strong;
        let (left, right) = (x + 18.0, x + width - 18.0);
        let mut y = top + 14.0;
        if !caption.is_empty() {
            self.caption(caption, [left, y + 9.0]);
            y += 26.0;
        }
        for setting in settings {
            match &setting.value {
                Value::Slider(at, text) => {
                    let label = self.width_of(&setting.label, 15.5, body);
                    self.label(
                        &setting.label,
                        (15.5, body),
                        [left, y + 11.0],
                        Align::Left,
                        Ink::Text,
                    );
                    let room = right - left - label - 14.0;
                    let noted = if setting.note.is_empty() {
                        0.0
                    } else if self.width_of(&setting.note, 13.5, body) <= room {
                        let at = [left + label + 14.0, y + 11.0];
                        self.label(&setting.note, (13.5, body), at, Align::Left, Ink::Dim);
                        0.0
                    } else {
                        let at = [left, y + 22.0];
                        self.paragraph(&setting.note, (13.5, body), at, right - left, Ink::Dim)
                    };
                    let centre = y + 38.0 + noted;
                    let control = self.control(*at);
                    let rect = self.rect([left, centre - 3.0, right - left - 72.0, 6.0]);
                    let hit = Hit::Slider(setting.id);
                    self.put(Piece::Track { rect, control, hit });
                    let reach = TRACK_REACH * self.unit;
                    let wide = Rect {
                        x: rect.x - reach,
                        y: rect.y - reach,
                        width: rect.width + 2.0 * reach,
                        height: rect.height + 2.0 * reach,
                    };
                    self.hits.push((wide, hit));
                    self.plate(
                        [right - 58.0, centre - 14.0, 58.0, 28.0],
                        7.0,
                        Ink::Bg(2),
                        None,
                    );
                    let at = [right - 29.0, centre];
                    self.label(text, (14.0, strong), at, Align::Middle, Ink::Text);
                    y += 60.0 + noted;
                }
                Value::Toggle(on) => {
                    let room = right - left - 64.0;
                    let before = self.lines.len();
                    let (_, a) = self.measure(&setting.label, 15.5, body, room);
                    let b = if setting.note.is_empty() {
                        0.0
                    } else {
                        self.measure(&setting.note, 13.5, body, room).1
                    };
                    self.lines.truncate(before);
                    let height = (a + b + 14.0).max(40.0);
                    let row = [x, y, width, height];
                    self.plate(row, 0.0, Ink::Clear, Some(Hit::Control(setting.id)));
                    let first = y + (height - a - b) / 2.0;
                    self.paragraph(&setting.label, (15.5, body), [left, first], room, Ink::Text);
                    self.paragraph(
                        &setting.note,
                        (13.5, body),
                        [left, first + a],
                        room,
                        Ink::Dim,
                    );
                    let control = self.control(f32::from(u8::from(*on)));
                    let rect = self.rect([right - 46.0, y + height / 2.0 - 13.0, 46.0, 26.0]);
                    self.put(Piece::Toggle { rect, control });
                    y += height + 4.0;
                }
                Value::Stepper(text) => {
                    self.label(
                        &setting.label,
                        (15.5, body),
                        [left, y + 11.0],
                        Align::Left,
                        Ink::Text,
                    );
                    let row = y + 26.0;
                    self.plate([left, row, right - left, 40.0], 9.0, Ink::Bg(2), None);
                    for (way, icon, at) in [
                        (-1, Icon::ChevronLeft, left),
                        (1, Icon::ChevronRight, right - 40.0),
                    ] {
                        let hit = Some(Hit::Arrow(setting.id, way));
                        self.plate([at, row, 40.0, 40.0], 9.0, Ink::Bg(2), hit);
                        self.icon(icon, [at + 20.0, row + 20.0], 18.0, Ink::Dim);
                    }
                    let room = right - left - 88.0;
                    let (line, height) = self.fitted(text, 15.0, body, room);
                    let wide = self.lines[line].layout.width() / self.unit;
                    let at = self.rect([
                        (left + right - wide) / 2.0,
                        row + 20.0 - height / 2.0,
                        0.0,
                        0.0,
                    ]);
                    self.put(Piece::Option {
                        id: setting.id,
                        line,
                        at: [at.x, at.y],
                    });
                    y += 78.0;
                    if !setting.note.is_empty() {
                        let at = [left, y - 8.0];
                        y +=
                            self.paragraph(&setting.note, (13.5, body), at, right - left, Ink::Dim);
                    }
                }
                Value::Keys(keys, waiting) => {
                    let mut end = right;
                    for (id, key) in keys.iter().rev() {
                        let cap = (self.width_of(key, 13.5, strong) + 20.0).max(38.0);
                        let ink = if *waiting == Some(*id) {
                            Ink::Primary
                        } else {
                            Ink::Bg(2)
                        };
                        let area = [end - cap, y + 4.0, cap, 32.0];
                        self.plate(area, 7.0, ink, Some(Hit::Control(*id)));
                        let on = if *waiting == Some(*id) {
                            Ink::OnPrimary
                        } else {
                            Ink::Text
                        };
                        let at = [end - cap / 2.0, y + 20.0];
                        self.label(key, (13.5, strong), at, Align::Middle, on);
                        end -= cap + 8.0;
                    }
                    self.two_lines_small(setting, [left, y + 20.0], end - left - 8.0);
                    y += 44.0;
                }
            }
        }
        y + 10.0 - top
    }

    /// A setting's label over its note, centred on `centre`.
    fn two_lines_small(&mut self, setting: &Setting, [x, centre]: [f32; 2], room: f32) {
        let body = self.body;
        let (first, a) = self.measure(&setting.label, 15.5, body, room);
        let (second, b) = if setting.note.is_empty() {
            (None, 0.0)
        } else {
            let (line, height) = self.measure(&setting.note, 13.5, body, room);
            (Some(line), height)
        };
        let rect = self.rect([x, centre - (a + b) / 2.0, 0.0, 0.0]);
        self.put(Piece::Text {
            line: first,
            at: [rect.x, rect.y],
            ink: Ink::Text,
        });
        if let Some(line) = second {
            self.put(Piece::Text {
                line,
                at: [rect.x, rect.y + a * self.unit],
                ink: Ink::Dim,
            });
        }
    }

    pub(super) fn import(
        &mut self,
        items: &[Choice],
        title: &str,
        facts: &[Fact],
        [x, y]: [f32; 2],
        room: f32,
    ) -> f32 {
        let body = self.body;
        let card = 372.0;
        let width = room - card - 18.0;
        let mut left_height = 0.0;
        for item in items {
            let height = self.choice_height(item, width);
            self.choice(item, [x, y + left_height, width, height]);
            left_height += height + 10.0;
        }
        left_height -= 10.0;
        let row = 28.0;
        let right_height = 44.0 + facts.len() as f32 * row + 8.0;
        let height = f32::max(left_height, right_height);
        let at = x + width + 18.0;
        self.plate([at, y, card, height], 12.0, Ink::Bg(1), None);
        self.caption(title, [at + 18.0, y + 24.0]);
        for (i, fact) in facts.iter().enumerate() {
            let centre = y + 54.0 + i as f32 * row;
            let ink = if fact.changes { Ink::Text } else { Ink::Dim };
            if fact.changes {
                self.icon(Icon::Check, [at + 26.0, centre], 15.0, Ink::Good);
            } else {
                self.label(
                    "–",
                    (14.5, body),
                    [at + 26.0, centre],
                    Align::Middle,
                    Ink::Faint,
                );
            }
            let name = self.label(
                &fact.name,
                (14.5, body),
                [at + 44.0, centre],
                Align::Left,
                ink,
            );
            let space = card - 44.0 - name - 32.0;
            let (line, height) = self.fitted(&fact.value, 13.5, body, space);
            let wide = self.lines[line].layout.width();
            let rect = self.rect([at + card - 18.0, centre - height / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [rect.x - wide, rect.y],
                ink: Ink::Dim,
            });
        }
        height + 14.0
    }
}
