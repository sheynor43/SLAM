//! The installer's frame (ADR-0284): its rail, its title and buttons, and the parts only it
//! has. Places and sizes are the mockup's pixels in its 920×580 window.

use super::*;
use crate::welcome::{PathField, Progress, Status};

pub(super) const WIDTH: f32 = 920.0;
pub(super) const HEIGHT: f32 = 580.0;

const RAIL: f32 = 216.0;
const PAD_X: f32 = 30.0;
/// The footer's buttons: their height, their top above the window's bottom and the room
/// between them.
const BUTTON: f32 = 42.0;
const FOOT: f32 = 22.0 + BUTTON;
const GAP: f32 = 10.0;
/// The steps of the rail.
const STEP_TOP: f32 = 89.0;
const STEP_HEIGHT: f32 = 42.0;
const STEP_PITCH: f32 = 45.0;
/// The steps a document's words are made smaller by when its card is too small.
const WORDS_STEPS: [f32; 4] = [1.0, 0.93, 0.86, 0.79];

impl Pen {
    /// The plate of the whole window and the rail at its side, out to the window's edge.
    pub(super) fn installer_rail(&mut self, page: &Page, window: Rect) {
        let (strong, body) = (self.strong, self.body);
        let edge = self.origin[0] + RAIL * self.unit;
        for (width, ink) in [(window.width, Ink::Bg(0)), (edge, Ink::Rail)] {
            self.put(Piece::Plate {
                rect: Rect { width, ..window },
                radius: 0.0,
                ink,
                hit: None,
            });
        }
        let logo = self.rect([44.0, 44.0, 0.0, 0.0]);
        self.put(Piece::Logo {
            at: [logo.x, logo.y],
            size: 44.0 * self.unit,
        });
        self.label("SLAM", (19.0, CAPS), [78.0, 35.0], Align::Left, Ink::Text);
        self.paragraph(&page.subtitle, (12.5, body), [78.0, 47.0], 126.0, Ink::Dim);

        let count = page.steps.len();
        let going = page.step < count;
        if going {
            let first = self.rect([14.0, STEP_TOP, 188.0, STEP_HEIGHT]);
            self.put(Piece::RailPlate {
                first,
                pitch: STEP_PITCH * self.unit,
            });
        }
        for i in 0..count {
            let y = STEP_TOP + i as f32 * STEP_PITCH;
            let ink = if i < page.step { Ink::Wash } else { Ink::Bg(2) };
            self.plate([24.0, y + 8.0, 26.0, 26.0], 8.0, ink, None);
        }
        if going {
            let first = self.rect([24.0, STEP_TOP + 8.0, 26.0, 26.0]);
            self.put(Piece::RailSquare {
                first,
                pitch: STEP_PITCH * self.unit,
            });
        }
        for (i, name) in page.steps.iter().enumerate() {
            let centre = STEP_TOP + i as f32 * STEP_PITCH + STEP_HEIGHT / 2.0;
            if i < page.step {
                self.icon(Icon::Check, [37.0, centre], 15.0, Ink::PrimaryLight);
            } else {
                let ink = if i == page.step {
                    Ink::OnPrimary
                } else {
                    Ink::Dim
                };
                let number = (i + 1).to_string();
                self.label(&number, (13.0, CAPS), [37.0, centre], Align::Middle, ink);
            }
            let (weight, ink) = match i.cmp(&page.step) {
                std::cmp::Ordering::Equal => (strong, Ink::Text),
                std::cmp::Ordering::Less => (body, Ink::Text),
                std::cmp::Ordering::Greater => (body, Ink::Dim),
            };
            let (line, tall) = self.fitted(name, 14.5, weight, RAIL - 62.0 - 18.0);
            self.text_at(line, [62.0, centre - tall / 2.0], ink);
        }
        if !page.again.is_empty() {
            let (line, tall) = self.measure(&page.again, 12.5, body, RAIL - 40.0);
            self.text_at(line, [22.0, self.size[1] - 22.0 - tall], Ink::Dim);
        }
    }

    /// Puts the line laid out with its top left corner at `at`.
    fn text_at(&mut self, line: usize, [x, y]: [f32; 2], ink: Ink) {
        let rect = self.rect([x, y, 0.0, 0.0]);
        self.put(Piece::Text {
            line,
            at: [rect.x, rect.y],
            ink,
        });
    }

    pub(super) fn installer_page(&mut self, page: &Page) {
        let (strong, body) = (self.strong, self.body);
        let (left, right) = (RAIL + PAD_X, self.size[0] - PAD_X);
        if page.closable {
            let area = [self.size[0] - 52.0, 18.0, 34.0, 34.0];
            self.plate(area, 9.0, Ink::Bg(2), Some(Hit::Close));
            let cross = self.rect([self.size[0] - 39.5, 30.5, 9.0, 9.0]);
            self.put(Piece::Cross {
                rect: cross,
                ink: Ink::Text,
            });
        }
        self.footer(page, left, right);

        self.block = Some(0);
        let room = right - left;
        let mut y = 26.0;
        y += self.paragraph(
            &page.title,
            (26.0, strong),
            [left, y],
            room - 40.0,
            Ink::Text,
        );
        y += 6.0;
        y += self.paragraph(&page.lead, (14.0, body), [left, y], room, Ink::Dim);
        y += 18.0;
        for (i, block) in page.blocks.iter().enumerate() {
            self.block = Some((i + 1).min(MAX_BLOCKS - 1) as u8);
            y += self.block(block, [left, y], room, self.size[1] - FOOT - 14.0);
        }
        self.block = None;
    }

    /// The buttons at the bottom: an empty text has none.
    fn footer(&mut self, page: &Page, left: f32, right: f32) {
        let foot = self.size[1] - FOOT;
        let strong = self.strong;
        let mut end = right;
        if !page.next.is_empty() {
            let width = self.width_of(&page.next, 15.0, strong) + 40.0;
            let area = [end - width, foot, width, BUTTON];
            let was = self.alpha;
            let (fill, ink, hit) = match page.action {
                Action::Primary => (Ink::Primary, Ink::OnPrimary, Some(Hit::Next)),
                Action::Disabled => (Ink::Primary, Ink::OnPrimary, None),
                Action::Hold => (Ink::ErrorWash, Ink::ErrorText, Some(Hit::Next)),
            };
            if page.action == Action::Disabled {
                self.alpha = 0.4;
            }
            self.plate(area, 10.0, fill, hit);
            if page.action == Action::Hold {
                let rect = self.rect(area);
                self.put(Piece::Hold {
                    rect,
                    radius: 10.0 * self.unit,
                });
            }
            let at = [end - width / 2.0, foot + BUTTON / 2.0];
            self.label(&page.next, (15.0, strong), at, Align::Middle, ink);
            self.alpha = was;
            end -= width + GAP;
        }
        if !page.back.is_empty() {
            let width = self.width_of(&page.back, 15.0, strong) + 40.0;
            let area = [end - width, foot, width, BUTTON];
            self.plate(area, 10.0, Ink::Bg(2), Some(Hit::Back));
            let at = [end - width / 2.0, foot + BUTTON / 2.0];
            self.label(&page.back, (15.0, strong), at, Align::Middle, Ink::Text);
            end -= width + GAP;
        }
        if !page.skip.is_empty() {
            let (line, tall) = self.fitted(&page.skip, 15.0, strong, end - left - GAP);
            let wide = self.lines[line].layout.width() / self.unit;
            let area = [left - 8.0, foot, wide + 16.0, BUTTON];
            self.plate(area, 10.0, Ink::Clear, Some(Hit::Skip));
            self.text_at(line, [left, foot + (BUTTON - tall) / 2.0], Ink::Dim);
        }
    }

    pub(super) fn installer_caption(&mut self, text: &str, badge: &Badge, [x, y]: [f32; 2]) -> f32 {
        let width = self.caption(text, [x, y + 8.0]);
        if *badge != Badge::None {
            let own = self.badge_width(badge);
            self.badge(badge, [x + width + 12.0 + own, y + 8.0]);
        }
        26.0
    }

    pub(super) fn options_list(&mut self, items: &[Choice], [x, y]: [f32; 2], room: f32) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let mut top = y;
        for item in items {
            let was = self.alpha;
            if !item.enabled {
                self.alpha = 0.45;
            }
            let badge = self.badge_width(&item.badge);
            let after = if badge > 0.0 { badge + 14.0 } else { 0.0 };
            let words = room - 68.0 - 18.0 - after;
            let (title, a) = self.measure(&item.title, 15.5, strong, words);
            let note = (!item.note.is_empty()).then(|| self.measure(&item.note, 13.5, body, words));
            let b = note.map_or(0.0, |(_, tall)| tall + 1.0);
            let height = (a + b + 24.0).max(66.0);
            let area = [x, top, room, height];
            let hit = item.enabled.then_some(Hit::Control(item.id));
            self.plate(area, 12.0, Ink::Bg(1), hit);
            let control = self.control(f32::from(u8::from(item.selected)));
            let rect = self.rect(area);
            self.put(Piece::Chosen {
                rect,
                radius: 12.0 * self.unit,
                control,
            });
            let centre = top + height / 2.0;
            let (plate, ink) = if item.selected {
                (Ink::Primary, Ink::OnPrimary)
            } else {
                (Ink::Bg(2), Ink::Text)
            };
            if item.mark != Mark::None {
                self.plate([x + 16.0, centre - 19.0, 38.0, 38.0], 10.0, plate, None);
                let at = [x + 35.0, centre];
                match &item.mark {
                    Mark::Icon(icon) => self.icon(*icon, at, 19.0, ink),
                    Mark::Text(text) => {
                        self.label(text, (14.0, CAPS), at, Align::Middle, ink);
                    }
                    Mark::None => {}
                }
            }
            self.badge(&item.badge, [x + room - 17.0, centre]);
            let first = centre - (a + b) / 2.0;
            self.text_at(title, [x + 68.0, first], Ink::Text);
            if let Some((line, _)) = note {
                self.text_at(line, [x + 68.0, first + a + 1.0], Ink::Dim);
            }
            self.alpha = was;
            top += height + 10.0;
        }
        top - y + 6.0
    }

    pub(super) fn path(&mut self, path: &PathField, [x, y]: [f32; 2], room: f32) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let button = path
            .button
            .as_ref()
            .map(|(id, text)| (*id, text, self.width_of(text, 15.0, strong) + 40.0));
        let wide = room - button.map_or(0.0, |(_, _, width)| width + GAP);
        let shown = path.state == PathState::Shown;
        let (line, tall) = self.fitted(&path.text, 15.0, body, wide - 44.0 - 14.0);
        let height = (tall + 20.0).max(44.0);
        let area = [x, y, wide, height];
        let plate = if shown { Ink::Bg(1) } else { Ink::Bg(2) };
        self.plate(area, 10.0, plate, None);
        if path.state == PathState::Error {
            let rect = self.rect(area);
            self.put(Piece::Outline {
                rect,
                radius: 10.0 * self.unit,
                width: 2.0 * self.unit,
                ink: Ink::ErrorText,
            });
        }
        let ink = if shown { Ink::Dim } else { Ink::Text };
        self.icon(Icon::Library, [x + 23.0, y + height / 2.0], 18.0, ink);
        self.text_at(line, [x + 44.0, y + (height - tall) / 2.0], ink);
        if let Some((id, text, width)) = button {
            let left = x + room - width;
            let hit = Some(Hit::Control(id));
            self.plate([left, y, width, height], 10.0, Ink::Bg(2), hit);
            let at = [left + width / 2.0, y + height / 2.0];
            self.label(text, (15.0, strong), at, Align::Middle, Ink::Text);
        }
        height + if shown { 18.0 } else { 11.0 }
    }

    pub(super) fn status(&mut self, status: &Status, [x, y]: [f32; 2], room: f32) -> f32 {
        let body = self.body;
        let badge = self.badge_width(&status.badge);
        let after = if badge > 0.0 { badge + 10.0 } else { 0.0 };
        let (line, tall) = self.measure(&status.text, 14.0, body, room - after);
        let height = tall.max(20.0);
        self.badge(&status.badge, [x + badge, y + 10.0]);
        self.text_at(
            line,
            [x + after, y + (20.0 - tall).max(0.0) / 2.0],
            Ink::Dim,
        );
        height + 14.0
    }

    pub(super) fn message(
        &mut self,
        tone: Tone,
        title: &str,
        note: &str,
        [x, y]: [f32; 2],
        room: f32,
    ) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let warning = tone == Tone::Warning;
        let (left, pad) = if warning { (60.0, 20.0) } else { (16.0, 14.0) };
        let words = room - left - 16.0;
        let (first, a) = self.measure(title, 15.5, strong, words);
        let (second, b) = self.measure(note, 13.5, body, words);
        let height = a + b + 2.0 + 2.0 * pad;
        let area = [x, y, room, height];
        if warning {
            self.plate(area, 12.0, Ink::Bg(1), None);
            let at = [x + 32.0, y + height / 2.0];
            self.icon(Icon::Warning, at, 24.0, Ink::Warning);
        } else {
            self.plate(area, 12.0, Ink::ErrorFaint, None);
        }
        let ink = if warning { Ink::Text } else { Ink::ErrorText };
        self.text_at(first, [x + left, y + pad], ink);
        self.text_at(second, [x + left, y + pad + a + 2.0], Ink::Dim);
        height + 12.0
    }

    pub(super) fn block_button(&mut self, id: Id, text: &str, [x, y]: [f32; 2], room: f32) -> f32 {
        let strong = self.strong;
        let (line, tall) = self.fitted(text, 15.0, strong, room - 40.0);
        let width = self.lines[line].layout.width() / self.unit + 40.0;
        let height = (tall + 20.0).max(BUTTON);
        let area = [x, y, width, height];
        self.plate(area, 10.0, Ink::Bg(2), Some(Hit::Control(id)));
        self.text_at(line, [x + 20.0, y + (height - tall) / 2.0], Ink::Text);
        height + 12.0
    }

    pub(super) fn progress(&mut self, work: &Progress, [x, y]: [f32; 2], room: f32) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let (left, inner) = (x + 20.0, room - 40.0);
        let plate = self.parts.len();
        let percent = self.width_of(&work.percent, 15.5, strong);
        let (title, tall) = self.measure(&work.title, 15.5, strong, inner - percent - 14.0);
        self.text_at(title, [left, y + 20.0], Ink::Text);
        let (number, _) = self.measure(&work.percent, 15.5, strong, 10_000.0);
        self.text_at(number, [left + inner - percent, y + 20.0], Ink::Text);
        let mut line = y + 20.0 + tall.max(21.0) + 11.0;
        self.plate([left, line, inner, 8.0], 4.0, Ink::Bg(3), None);
        let control = self.control(work.done.clamp(0.0, 1.0));
        let rect = self.rect([left, line, inner, 8.0]);
        self.put(Piece::Fill { rect, control });
        line += 8.0 + 18.0;
        for (stage, name) in &work.stages {
            let (text, own) = self.measure(name, 14.0, body, inner - 26.0);
            let ink = match stage {
                Stage::Waiting => Ink::Faint,
                Stage::Done | Stage::Running => Ink::Text,
            };
            if *stage == Stage::Done {
                self.icon(Icon::Check, [left + 8.0, line + 9.0], 15.0, Ink::Good);
            }
            self.text_at(text, [left + 26.0, line], ink);
            line += own.max(18.0) + 9.0;
        }
        let height = line - 9.0 + 20.0 - y;
        self.card_under(plate, [x, y, room, height]);
        height + 14.0
    }

    /// A card's plate under the pieces from `at` on.
    fn card_under(&mut self, at: usize, area: [f32; 4]) {
        let rect = self.rect(area);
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
        self.parts.insert(at, part);
    }

    pub(super) fn finale(
        &mut self,
        title: &str,
        lines: &[String],
        [x, y]: [f32; 2],
        room: f32,
        bottom: f32,
    ) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let logo = 132.0;
        let (first, a) = self.measure(title, 15.5, strong, room);
        let rows: Vec<(usize, f32)> = lines
            .iter()
            .map(|text| self.measure(text, 13.5, body, room))
            .collect();
        let tall = rows.iter().map(|(_, tall)| *tall).sum::<f32>();
        let all = logo + 16.0 + a + 16.0 + tall;
        let top = (y - 18.0 + (bottom - y + 18.0 - all) / 2.0).max(y);
        let middle = x + room / 2.0;
        let rect = self.rect([middle, top + logo / 2.0, 0.0, 0.0]);
        self.put(Piece::Glow {
            centre: [rect.x, rect.y],
            size: (logo - 8.0) * self.unit,
            blur: 34.0 * self.unit,
        });
        self.put(Piece::Logo {
            at: [rect.x, rect.y],
            size: logo * self.unit,
        });
        let mut line = top + logo + 16.0;
        let wide = self.lines[first].layout.width() / self.unit;
        self.text_at(first, [middle - wide / 2.0, line], Ink::Text);
        line += a + 16.0;
        for (row, own) in rows {
            let wide = self.lines[row].layout.width() / self.unit;
            self.text_at(row, [middle - wide / 2.0, line], Ink::Dim);
            line += own;
        }
        bottom - y
    }

    /// Cards of switches under one another, a thin line between their rows.
    pub(super) fn toggles(
        &mut self,
        cards: &[(String, Vec<Setting>)],
        [x, y]: [f32; 2],
        room: f32,
    ) -> f32 {
        let body = self.body;
        let (left, right) = (x + 16.0, x + room - 16.0);
        let mut top = y;
        for (caption, settings) in cards {
            if !caption.is_empty() {
                top += self.installer_caption(caption, &Badge::None, [x, top]);
            }
            let plate = self.parts.len();
            let mut row = top + 6.0;
            for (i, setting) in settings.iter().enumerate() {
                let Value::Toggle(on) = setting.value else {
                    debug_assert!(false, "the installer's cards have switches only");
                    continue;
                };
                let words = right - left - 60.0;
                let (label, a) = self.measure(&setting.label, 15.5, body, words);
                let note = (!setting.note.is_empty())
                    .then(|| self.measure(&setting.note, 13.5, body, words));
                let b = note.map_or(0.0, |(_, tall)| tall);
                let height = (a + b).max(26.0) + 20.0;
                if i > 0 {
                    self.plate([left, row, right - left, 1.0], 0.0, Ink::Line, None);
                }
                let area = [x, row, room, height];
                self.plate(area, 0.0, Ink::Clear, Some(Hit::Control(setting.id)));
                let first = row + (height - a - b) / 2.0;
                self.text_at(label, [left, first], Ink::Text);
                if let Some((line, _)) = note {
                    self.text_at(line, [left, first + a], Ink::Dim);
                }
                let control = self.control(f32::from(u8::from(on)));
                let rect = self.rect([right - 46.0, row + height / 2.0 - 13.0, 46.0, 26.0]);
                self.put(Piece::Toggle { rect, control });
                row += height;
            }
            let height = row + 6.0 - top;
            self.card_under(plate, [x, top, room, height]);
            top += height + 14.0;
        }
        top - y
    }

    /// A document in the smaller frame: its words are made smaller if its card is not
    /// enough for them.
    pub(super) fn installer_document(
        &mut self,
        block: &Block,
        [x, y]: [f32; 2],
        room: f32,
        bottom: f32,
    ) -> f32 {
        let Block::Document {
            tabs,
            tab,
            sections,
            section,
            text,
            open: (id, open),
        } = block
        else {
            return 0.0;
        };
        let (strong, body) = (self.strong, self.body);
        let y = y - 4.0;
        self.tabs(tabs, *tab, [x, y]);
        if !open.is_empty() {
            self.button(open, [x + room, y], 38.0, true, false, Hit::Control(*id));
        }
        let top = y + 50.0;
        let (column, gap) = (200.0, 12.0);
        let left = x + column + gap;
        let wide = room - column - gap;
        self.plate([left, top, wide, bottom - top], 12.0, Ink::Bg(1), None);
        // The rows are as tall as the longest name needs.
        let row = sections.iter().fold(35.0_f32, |row, name| {
            let before = self.lines.len();
            let (_, tall) = self.fitted(name, 13.5, strong, column - 20.0);
            self.lines.truncate(before);
            row.max(tall + 16.0)
        });
        let first = self.rect([x, top, column, row - 2.0]);
        let control = self.control(*section as f32);
        self.put(Piece::Picked {
            first,
            pitch: row * self.unit,
            radius: 8.0 * self.unit,
            control,
        });
        self.block = self.block.map(|block| block + 1);
        for (i, name) in sections.iter().enumerate() {
            let at = top + i as f32 * row;
            let area = [x, at, column, row - 2.0];
            self.plate(area, 8.0, Ink::Clear, Some(Hit::Place(i as u8)));
            let (weight, ink) = if i == *section {
                (strong, Ink::Text)
            } else {
                (body, Ink::Dim)
            };
            let (line, tall) = self.fitted(name, 13.5, weight, column - 20.0);
            self.text_at(line, [x + 10.0, at + (row - 2.0 - tall) / 2.0], ink);
        }
        self.block = self.block.map(|block| block + 1);
        self.words = self.block.map(|block| (block, tab * 1000 + section));
        let heading = sections.get(*section).map_or("", String::as_str);
        let (inner, words) = (left + 16.0, wide - 32.0);
        let marks = (self.parts.len(), self.lines.len());
        for step in WORDS_STEPS {
            self.parts.truncate(marks.0);
            self.lines.truncate(marks.1);
            let mut line = top + 14.0;
            line += self.paragraph(heading, (17.0, strong), [inner, line], words, Ink::Text) + 8.0;
            for (item, text) in text {
                let indent = if *item { 16.0 } else { 0.0 };
                let at = [inner + indent, line];
                let size = (14.0 * step, body);
                let tall = self.paragraph(text, size, at, words - indent, Ink::Text);
                if *item {
                    let dot = [inner + 3.0, line + 7.5 * step, 5.0, 5.0];
                    self.plate(dot, 2.5, Ink::PrimaryLight, None);
                }
                line += tall + if *item { 5.0 } else { 12.0 } * step;
            }
            if line <= bottom - 6.0 {
                break;
            }
        }
        bottom - y
    }
}
