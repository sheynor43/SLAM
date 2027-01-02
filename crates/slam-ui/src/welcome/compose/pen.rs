//! The pen: shapes, icons and texts put one after another, and the small things made of
//! them.

use super::*;

/// The weight of capitals: captions, badges, numbers.
pub(super) const CAPS: u16 = 700;

/// The steps a text is made smaller by to fit.
pub(super) const FIT_STEPS: [f32; 4] = [1.0, 0.92, 0.85, 0.78];

/// Lays pieces out one after another. Places and sizes are the mockup's pixels from the
/// window's corner.
pub(in crate::welcome) struct Pen {
    pub(super) set: Typesetter,
    pub(super) strong: u16,
    pub(super) body: u16,
    pub(super) origin: [f32; 2],
    /// The window's, in the mockup's pixels: the installer's grows with its window.
    pub(super) size: [f32; 2],
    pub(in crate::welcome) unit: f32,
    pub(super) parts: Vec<Part>,
    pub(super) lines: Vec<Line>,
    pub(super) hits: Vec<(Rect, Hit)>,
    pub(super) controls: Vec<f32>,
    pub(super) camera: Option<(Scene, Camera)>,
    pub(super) words: Option<(u8, usize)>,
    pub(super) block: Option<u8>,
    pub(super) alpha: f32,
    /// Laid out in the installer's frame.
    pub(super) installer: bool,
}

/// Where a text stands on its line.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::welcome) enum Align {
    Left,
    Middle,
}

impl Pen {
    /// Both layouts give the mark a square slot. Flags keep their 4:3 aspect and colours.
    pub(super) fn choice_mark(&mut self, item: &Choice, [left, centre]: [f32; 2]) {
        let (side, radius, icon_size, text_size) = if self.installer {
            (38.0, 10.0, 19.0, 14.0)
        } else {
            (42.0, 11.0, 20.0, 16.0)
        };
        let (plate, ink) = if self.installer && item.selected {
            (Ink::Primary, Ink::OnPrimary)
        } else {
            (Ink::Bg(2), Ink::Text)
        };
        let at = [left + side / 2.0, centre];
        let square = [left, centre - side / 2.0, side, side];
        match &item.mark {
            Mark::None => {}
            Mark::Flag(flag) => {
                let height = side * 0.75;
                let rect = self.rect([left, centre - height / 2.0, side, height]);
                self.put(Piece::Flag { rect, flag: *flag });
            }
            Mark::Icon(icon) => {
                self.plate(square, radius, plate, None);
                self.icon(*icon, at, icon_size, ink);
            }
            Mark::Text(text) => {
                self.plate(square, radius, plate, None);
                self.label(text, (text_size, CAPS), at, Align::Middle, ink);
            }
        }
    }

    pub(in crate::welcome) fn put(&mut self, piece: Piece) {
        self.parts.push(Part {
            piece,
            block: self.block,
            alpha: self.alpha,
        });
    }

    pub(in crate::welcome) fn rect(&self, [x, y, w, h]: [f32; 4]) -> Rect {
        let u = self.unit;
        Rect {
            x: self.origin[0] + x * u,
            y: self.origin[1] + y * u,
            width: w * u,
            height: h * u,
        }
    }

    pub(in crate::welcome) fn plate(
        &mut self,
        area: [f32; 4],
        radius: f32,
        ink: Ink,
        hit: Option<Hit>,
    ) {
        let rect = self.rect(area);
        let radius = radius * self.unit;
        self.put(Piece::Plate {
            rect,
            radius,
            ink,
            hit,
        });
        if let Some(hit) = hit {
            self.hits.push((rect, hit));
        }
    }

    pub(super) fn control(&mut self, value: f32) -> usize {
        self.controls.push(value);
        debug_assert!(self.controls.len() <= MAX_CONTROLS);
        // Beyond the most it has no motion; the last one's is shared.
        self.controls.len().min(MAX_CONTROLS) - 1
    }

    /// Lays `text` out in `room` and returns its line and height, in the mockup's pixels.
    pub(super) fn measure(
        &mut self,
        text: &str,
        size: f32,
        weight: u16,
        room: f32,
    ) -> (usize, f32) {
        let mut line = Line::new(text);
        let face = Face {
            size: size * self.unit,
            weight,
            width: NORMAL_WIDTH,
        };
        self.set.lay_out_wrapped(&mut line, face, room * self.unit);
        let height = line.layout.height() / self.unit;
        self.lines.push(line);
        (self.lines.len() - 1, height)
    }

    /// Writes `text` with its top at `y`, wrapped to `room`; returns the height it takes.
    pub(in crate::welcome) fn paragraph(
        &mut self,
        text: &str,
        (size, weight): (f32, u16),
        [x, y]: [f32; 2],
        room: f32,
        ink: Ink,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let (line, height) = self.measure(text, size, weight, room);
        let rect = self.rect([x, y, 0.0, 0.0]);
        self.put(Piece::Text {
            line,
            at: [rect.x, rect.y],
            ink,
        });
        height
    }

    /// Writes one line of `text` with its capitals centred on `centre`, at `x` by `align`;
    /// returns its width.
    pub(in crate::welcome) fn label(
        &mut self,
        text: &str,
        (size, weight): (f32, u16),
        [x, centre]: [f32; 2],
        align: Align,
        ink: Ink,
    ) -> f32 {
        let (line, _) = self.measure(text, size, weight, 10_000.0);
        let layout = &self.lines[line].layout;
        let width = layout.width();
        let rect = self.rect([x, centre, 0.0, 0.0]);
        let left = match align {
            Align::Left => rect.x,
            Align::Middle => rect.x - width / 2.0,
        };
        let at = [left, optical_top(layout, rect.y)];
        self.put(Piece::Text { line, at, ink });
        width / self.unit
    }

    pub(super) fn width_of(&mut self, text: &str, size: f32, weight: u16) -> f32 {
        let (line, _) = self.measure(text, size, weight, 10_000.0);
        let width = self.lines[line].layout.width() / self.unit;
        self.lines.pop();
        width
    }

    pub(super) fn icon(&mut self, icon: Icon, centre: [f32; 2], side: f32, ink: Ink) {
        let [dx, dy] = icon_centring(icon);
        let (x, y) = (centre[0] + (dx - 0.5) * side, centre[1] + (dy - 0.5) * side);
        let rect = self.rect([x, y, side, side]);
        self.put(Piece::Icon { rect, icon, ink });
    }

    /// A key's cap with its left edge at `x`; returns its width.
    pub(super) fn cap(&mut self, text: &str, [x, centre]: [f32; 2], height: f32) -> f32 {
        let size = height * 0.52;
        let width = (self.width_of(text, size, self.strong) + height * 0.6).max(height);
        self.plate(
            [x, centre - height / 2.0, width, height],
            height * 0.25,
            Ink::Bg(3),
            None,
        );
        let strong = self.strong;
        self.label(
            text,
            (size, strong),
            [x + width / 2.0, centre],
            Align::Middle,
            Ink::Text,
        );
        width
    }

    /// A button with its left or right edge at `x`; returns its width.
    pub(super) fn button(
        &mut self,
        text: &str,
        [x, y]: [f32; 2],
        height: f32,
        right: bool,
        primary: bool,
        hit: Hit,
    ) -> f32 {
        let strong = self.strong;
        let width = self.width_of(text, 15.5, strong) + 44.0;
        let left = if right { x - width } else { x };
        let (fill, ink) = if primary {
            (Ink::Primary, Ink::OnPrimary)
        } else {
            (Ink::Bg(2), Ink::Text)
        };
        self.plate([left, y, width, height], 10.0, fill, Some(hit));
        self.label(
            text,
            (15.5, strong),
            [left + width / 2.0, y + height / 2.0],
            Align::Middle,
            ink,
        );
        width
    }

    /// A badge with its right edge at `x`; returns its width.
    pub(super) fn badge(&mut self, badge: &Badge, [x, centre]: [f32; 2]) -> f32 {
        let (text, wash, ink) = match badge {
            Badge::None => return 0.0,
            Badge::Good(text) => (text, Ink::GoodWash, Ink::Good),
            Badge::Quiet(text) => (text, Ink::QuietWash, Ink::Dim),
            Badge::New(text) => (text, Ink::Wash, Ink::PrimaryLight),
        };
        let text = text.to_uppercase();
        let width = self.width_of(&text, 11.0, CAPS) + 16.0;
        self.plate([x - width, centre - 10.0, width, 20.0], 6.0, wash, None);
        self.label(
            &text,
            (11.0, CAPS),
            [x - width / 2.0, centre],
            Align::Middle,
            ink,
        );
        width
    }

    pub(super) fn rail(&mut self, page: &Page) {
        let (strong, body) = (self.strong, self.body);
        self.plate([0.0, 0.0, WIDTH, HEIGHT], 18.0, Ink::Bg(0), None);
        let rect = self.rect([0.0, 0.0, WIDTH, HEIGHT]);
        self.put(Piece::Rail {
            rect,
            width: RAIL * self.unit,
        });
        let logo = self.rect([59.0, 59.0, 0.0, 0.0]);
        self.put(Piece::Logo {
            at: [logo.x, logo.y],
            size: 58.0 * self.unit,
        });
        self.label("SLAM", (22.0, CAPS), [102.0, 50.0], Align::Left, Ink::Text);
        self.paragraph(&page.subtitle, (13.0, body), [102.0, 65.0], 180.0, Ink::Dim);
        let (top, pitch) = (118.0, 56.0);
        let row = [20.0, top, 260.0, 52.0];
        let first = self.rect(row);
        let going = page.step < page.steps.len();
        if going {
            self.put(Piece::RailPlate {
                first,
                pitch: pitch * self.unit,
            });
        }
        for i in 0..page.steps.len() {
            let y = top + i as f32 * pitch;
            let hit = Some(Hit::Step(i as u8));
            self.plate([20.0, y, 260.0, 52.0], 10.0, Ink::Clear, hit);
            self.plate(
                [34.0, y + 11.0, 30.0, 30.0],
                9.0,
                if i < page.step { Ink::Wash } else { Ink::Bg(2) },
                None,
            );
        }
        let square = self.rect([34.0, top + 11.0, 30.0, 30.0]);
        if going {
            self.put(Piece::RailSquare {
                first: square,
                pitch: pitch * self.unit,
            });
        }
        for (i, name) in page.steps.iter().enumerate() {
            let centre = top + i as f32 * pitch + 26.0;
            if i < page.step {
                self.icon(Icon::Check, [49.0, centre], 16.0, Ink::PrimaryLight);
            } else {
                let ink = if i == page.step {
                    Ink::OnPrimary
                } else {
                    Ink::Dim
                };
                let number = (i + 1).to_string();
                self.label(&number, (14.0, CAPS), [49.0, centre], Align::Middle, ink);
            }
            let (weight, ink) = match i.cmp(&page.step) {
                std::cmp::Ordering::Equal => (strong, Ink::Text),
                std::cmp::Ordering::Less => (body, Ink::Text),
                std::cmp::Ordering::Greater => (body, Ink::Dim),
            };
            self.label(name, (15.5, weight), [78.0, centre], Align::Left, ink);
        }
        let (line, height) = self.measure(&page.again, 13.5, body, 240.0);
        let at = self.rect([30.0, HEIGHT - 30.0 - height, 0.0, 0.0]);
        self.put(Piece::Text {
            line,
            at: [at.x, at.y],
            ink: Ink::Dim,
        });
    }

    pub(super) fn page(&mut self, page: &Page) {
        let strong = self.strong;
        let body = self.body;
        let left = RAIL + PAD_X;
        let right = WIDTH - PAD_X;
        // The way out, at any time.
        self.plate(
            [WIDTH - 64.0, 26.0, 38.0, 38.0],
            10.0,
            Ink::Bg(2),
            Some(Hit::Close),
        );
        self.cap("Esc", [WIDTH - 107.0, 45.0], 24.0);
        let cross = self.rect([WIDTH - 51.0, 39.0, 12.0, 12.0]);
        self.put(Piece::Cross {
            rect: cross,
            ink: Ink::Text,
        });
        let bottom = HEIGHT - 26.0 - 44.0;
        let skip = self.width_of(&page.skip, 15.5, strong);
        let area = [left - 14.0, bottom, skip + 28.0, 44.0];
        self.plate(area, 10.0, Ink::Clear, Some(Hit::Skip));
        self.label(
            &page.skip,
            (15.5, strong),
            [left, bottom + 22.0],
            Align::Left,
            Ink::Dim,
        );
        let next = self.button(&page.next, [right, bottom], 44.0, true, true, Hit::Next);
        if page.step > 0 {
            let x = right - next - 12.0;
            self.button(&page.back, [x, bottom], 44.0, true, false, Hit::Back);
        }

        self.block = Some(0);
        let room = right - left - 120.0;
        let mut y = 30.0;
        y += self.paragraph(&page.title, (34.0, strong), [left, y], room, Ink::Text);
        y += 4.0;
        y += self.paragraph(&page.lead, (15.0, body), [left, y], right - left, Ink::Dim);
        y += 20.0;
        for (i, block) in page.blocks.iter().enumerate() {
            self.block = Some((i + 1).min(MAX_BLOCKS - 1) as u8);
            y += self.block(block, [left, y], right - left, bottom - 18.0);
        }
        self.block = None;
    }

    /// Lays `block` out at `at` in `room`; returns the height it takes with its gap.
    pub(super) fn block(&mut self, block: &Block, [x, y]: [f32; 2], room: f32, bottom: f32) -> f32 {
        match block {
            Block::Settings(cards) if self.installer => self.toggles(cards, [x, y], room),
            Block::Document { .. } if self.installer => {
                self.installer_document(block, [x, y], room, bottom)
            }
            Block::Caption(text, badge) if self.installer => {
                self.installer_caption(text, badge, [x, y])
            }
            Block::Options(items) => self.options_list(items, [x, y], room),
            Block::Path(path) => self.path(path, [x, y], room),
            Block::Status(status) => self.status(status, [x, y], room),
            Block::Message { tone, title, note } => self.message(*tone, title, note, [x, y], room),
            Block::Button(id, text) => self.block_button(*id, text, [x, y], room),
            Block::Note(text) => {
                let body = self.body;
                self.paragraph(text, (14.0, body), [x, y - 4.0], room, Ink::Dim) + 12.0
            }
            Block::Progress(progress) => self.progress(progress, [x, y], room),
            Block::Finale { title, lines } => self.finale(title, lines, [x, y], room, bottom),
            Block::Caption(text, badge) => {
                let width = self.caption(text, [x, y + 9.0]);
                if *badge != Badge::None {
                    let own = self.badge_width(badge);
                    self.badge(badge, [x + width + 12.0 + own, y + 9.0]);
                }
                28.0
            }
            Block::Choices(items) => {
                let gap = 12.0;
                let count = items.len().max(1) as f32;
                let width = (room - gap * (count - 1.0)) / count;
                let height = items
                    .iter()
                    .map(|item| self.choice_height(item, width))
                    .fold(0.0, f32::max);
                for (i, item) in items.iter().enumerate() {
                    let left = x + i as f32 * (width + gap);
                    self.choice(item, [left, y, width, height]);
                }
                height + 24.0
            }
            Block::Swatches(items) => self.swatches(items, [x, y], room),
            Block::Settings(cards) => {
                let gap = 14.0;
                let count = cards.len().max(1) as f32;
                let width = (room - gap * (count - 1.0)) / count;
                // The plates go under what is on them, as tall as the tallest.
                let plates = self.parts.len();
                let height = cards
                    .iter()
                    .enumerate()
                    .map(|(i, (caption, settings))| {
                        let left = x + i as f32 * (width + gap);
                        self.settings(caption, settings, [left, y], width)
                    })
                    .fold(0.0, f32::max);
                for i in 0..cards.len() {
                    let left = x + i as f32 * (width + gap);
                    let rect = self.rect([left, y, width, height]);
                    let part = Part {
                        piece: Piece::Plate {
                            rect,
                            radius: 12.0 * self.unit,
                            ink: Ink::Bg(1),
                            hit: None,
                        },
                        block: self.block,
                        alpha: 1.0,
                    };
                    self.parts.insert(plates, part);
                }
                height + 14.0
            }
            Block::Place(icon, title, note, badge, (id, button)) => {
                let height = 70.0;
                self.plate([x, y, room, height], 12.0, Ink::Bg(1), None);
                self.icon(*icon, [x + 28.0, y + height / 2.0], 20.0, Ink::Text);
                let right = x + room - 18.0;
                let hit = Hit::Control(*id);
                let button = self.button(button, [right, y + 16.0], 38.0, true, false, hit);
                let badge = self.badge(badge, [right - button - 14.0, y + height / 2.0]);
                let texts = room - 52.0 - 18.0 - button - badge - 42.0;
                self.two_lines(title, note, [x + 52.0, y + height / 2.0], texts);
                height + 24.0
            }
            Block::Import(items, title, facts) => self.import(items, title, facts, [x, y], room),
            Block::Guide { .. } => self.guide(block, [x, y], room, bottom),
            Block::Document { .. } => self.document(block, [x, y], room, bottom),
            Block::Features(items, chosen) => self.features(items, *chosen, [x, y], room, bottom),
        }
    }

    pub(super) fn caption(&mut self, text: &str, [x, centre]: [f32; 2]) -> f32 {
        let text = text.to_uppercase();
        let size = 12.0;
        let (line, _) = self.measure(&text, size, CAPS, 10_000.0);
        let tracking = 1.3 * self.unit;
        self.lines[line].layout.track_heading(&text, tracking);
        let layout = &self.lines[line].layout;
        let width = layout.width() / self.unit;
        let rect = self.rect([x, centre, 0.0, 0.0]);
        let at = [rect.x, optical_top(layout, rect.y)];
        self.put(Piece::Text {
            line,
            at,
            ink: Ink::Dim,
        });
        width
    }

    pub(super) fn badge_width(&mut self, badge: &Badge) -> f32 {
        match badge {
            Badge::None => 0.0,
            Badge::Good(text) | Badge::Quiet(text) | Badge::New(text) => {
                self.width_of(&text.to_uppercase(), 11.0, CAPS) + 16.0
            }
        }
    }

    /// The title over the note, the two centred on `centre`; returns their height.
    pub(super) fn two_lines(
        &mut self,
        title: &str,
        note: &str,
        [x, centre]: [f32; 2],
        room: f32,
    ) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let (first, title_height) = self.measure(title, 16.0, strong, room);
        let (second, note_height) = if note.is_empty() {
            (None, 0.0)
        } else {
            let (line, height) = self.measure(note, 13.5, body, room);
            (Some(line), height + 1.0)
        };
        let height = title_height + note_height;
        let rect = self.rect([x, centre - height / 2.0, 0.0, 0.0]);
        self.put(Piece::Text {
            line: first,
            at: [rect.x, rect.y],
            ink: Ink::Text,
        });
        if let Some(line) = second {
            let y = rect.y + (title_height + 1.0) * self.unit;
            self.put(Piece::Text {
                line,
                at: [rect.x, y],
                ink: Ink::Dim,
            });
        }
        height
    }

    /// `text` in `room` on two lines at most, a step smaller each time it needs more.
    pub(super) fn fitted(&mut self, text: &str, size: f32, weight: u16, room: f32) -> (usize, f32) {
        for step in FIT_STEPS {
            let (line, height) = self.measure(text, size * step, weight, room);
            if self.lines[line].layout.lines().len() <= 2 {
                return (line, height);
            }
            self.lines.pop();
        }
        self.measure(text, size * 0.7, weight, room)
    }
}
