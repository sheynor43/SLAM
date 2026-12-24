//! The blocks with much to show: the guide, the documents, the features.

use super::*;

/// The width of the guide's picture; what it shows is told beside it.
pub(super) const GUIDE_PICTURE: f32 = 592.0;

/// How much wider than its place the part of the picture that shows is, and the least of the
/// picture that does: closer, it would be blurred.
pub(super) const GUIDE_AROUND: f32 = 1.7;

pub(super) const GUIDE_CLOSEST: f32 = 0.35;

/// Where the camera goes to show `place`, which is left with some room around it.
pub(super) fn camera_to(place: [f32; 4]) -> Camera {
    let [x, y, w, h] = place;
    let size = (w.max(h) * GUIDE_AROUND).clamp(GUIDE_CLOSEST, 1.0);
    let from = |start: f32, long: f32| (start + (long - size) / 2.0).clamp(0.0, 1.0 - size);
    [from(x, w), from(y, h), size, x, y, w, h]
}

impl Pen {
    /// `scene`'s picture, whole, in `area`.
    pub(super) fn picture(&mut self, scene: Scene, area: [f32; 4]) {
        // Until it is loaded.
        self.plate(area, 12.0, Ink::Sky, None);
        let rect = self.rect(area);
        self.put(Piece::Picture {
            rect,
            radius: 12.0 * self.unit,
            scene,
        });
    }

    pub(super) fn tabs(&mut self, tabs: &[String], tab: usize, [x, y]: [f32; 2]) {
        let strong = self.strong;
        let widest = tabs
            .iter()
            .map(|text| self.width_of(text, 14.0, strong))
            .fold(0.0, f32::max);
        let width = widest + 30.0;
        let count = tabs.len();
        let row = [x, y, width * count as f32, 38.0];
        self.plate(row, 9.0, Ink::Bg(2), None);
        let control = self.control(tab as f32);
        let rect = self.rect(row);
        self.put(Piece::TabPlate {
            row: rect,
            count,
            control,
        });
        for (i, text) in tabs.iter().enumerate() {
            let area = [x + i as f32 * width, y, width, 38.0];
            self.plate(area, 9.0, Ink::Clear, Some(Hit::Tab(i as u8)));
            let ink = if i == tab { Ink::Text } else { Ink::Dim };
            let at = [x + (i as f32 + 0.5) * width, y + 19.0];
            self.label(text, (14.0, strong), at, Align::Middle, ink);
        }
    }

    /// A document: its sections in a column, the text of the one shown beside them.
    pub(super) fn document(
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
        self.tabs(tabs, *tab, [x, y]);
        self.button(open, [x + room, y], 38.0, true, false, Hit::Control(*id));
        let top = y + 52.0;
        let (column, gap, row) = (244.0, 14.0, 44.0);
        let left = x + column + gap;
        let wide = room - column - gap;
        self.plate([left, top, wide, bottom - top], 12.0, Ink::Bg(1), None);
        let first = self.rect([x, top, column, row - 4.0]);
        let control = self.control(*section as f32);
        self.put(Piece::Picked {
            first,
            pitch: row * self.unit,
            radius: 9.0 * self.unit,
            control,
        });
        self.block = self.block.map(|block| block + 1);
        for (i, name) in sections.iter().enumerate() {
            let at = top + i as f32 * row;
            let area = [x, at, column, row - 4.0];
            self.plate(area, 9.0, Ink::Clear, Some(Hit::Place(i as u8)));
            let ink = if i == *section { Ink::Text } else { Ink::Dim };
            let (line, tall) = self.fitted(name, 14.5, strong, column - 28.0);
            let rect = self.rect([x + 14.0, at + (row - 4.0 - tall) / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [rect.x, rect.y],
                ink,
            });
        }
        self.block = self.block.map(|block| block + 1);
        // The other document comes after all of this one.
        self.words = self.block.map(|block| (block, tab * 1000 + section));
        let (inner, words) = (left + 22.0, wide - 44.0);
        let mut line = top + 18.0;
        if let Some(name) = sections.get(*section) {
            line += self.paragraph(name, (20.0, strong), [inner, line], words, Ink::Text) + 10.0;
        }
        for (item, text) in text {
            let indent = if *item { 18.0 } else { 0.0 };
            let at = [inner + indent, line];
            let tall = self.paragraph(text, (14.5, body), at, words - indent, Ink::Text);
            if *item {
                // Beside the item's first line.
                self.plate(
                    [inner + 3.0, line + 7.5, 5.0, 5.0],
                    2.5,
                    Ink::PrimaryLight,
                    None,
                );
            }
            line += tall + if *item { 7.0 } else { 11.0 };
        }
        bottom - y
    }

    /// The guide: the picture, beside it what the place on it is and the key that does it,
    /// and under both what to do, one card after another.
    pub(super) fn guide(&mut self, block: &Block, [x, y]: [f32; 2], room: f32, bottom: f32) -> f32 {
        let Block::Guide {
            tabs,
            tab,
            scene,
            place,
            title,
            note,
            how,
            key,
        } = block
        else {
            return 0.0;
        };
        let (strong, body) = (self.strong, self.body);
        self.tabs(tabs, *tab, [x, y]);
        let (gap, top) = (14.0, y + 52.0);
        let (width, height) = (GUIDE_PICTURE, GUIDE_PICTURE / ASPECT);
        let area = [x, top, width, height];
        self.plate(area, 12.0, Ink::Sky, None);
        let rect = self.rect(area);
        self.put(Piece::Screen {
            rect,
            radius: 12.0 * self.unit,
            scene: *scene,
        });
        let places = scene.places();
        if let Some(place) = places.get(*place) {
            self.camera = Some((*scene, camera_to(*place)));
        }

        let left = x + width + gap;
        let wide = x + room - left;
        self.plate([left, top, wide, height], 12.0, Ink::Bg(1), None);
        let (inner, room_in) = (left + 18.0, wide - 36.0);
        // How far through this screen the player is; each mark leads to its place.
        let count = places.len().max(1) as f32;
        let mark = (room_in - 6.0 * (count - 1.0)) / count;
        for i in 0..places.len() {
            let control = self.control(f32::from(u8::from(i <= *place)));
            let at = inner + i as f32 * (mark + 6.0);
            let rect = self.rect([at, top + 18.0, mark, 4.0]);
            let hit = Hit::Place(i as u8);
            self.put(Piece::Mark { rect, control, hit });
            let area = self.rect([at - 3.0, top + 6.0, mark + 6.0, 28.0]);
            self.hits.push((area, hit));
        }

        // The words change with the place, the picture does not.
        self.block = self.block.map(|block| block + 1);
        let mut line = top + 40.0;
        line += self.paragraph(title, (22.0, strong), [inner, line], room_in, Ink::Text) + 6.0;
        self.paragraph(note, (15.5, body), [inner, line], room_in, Ink::Dim);
        if let Some((key, word, done)) = key {
            let cap = (self.width_of(key, 15.0, strong) + 24.0).max(48.0);
            let edge = if *done { Ink::Good } else { Ink::Primary };
            let area = [inner, top + height - 18.0 - 40.0, cap, 40.0];
            self.plate(area, 9.0, edge, None);
            let face = [area[0] + 2.0, area[1] + 2.0, cap - 4.0, 36.0];
            self.plate(face, 7.5, Ink::Bg(3), None);
            let centre = area[1] + 20.0;
            let at = [inner + cap / 2.0, centre];
            self.label(key, (15.0, strong), at, Align::Middle, Ink::Text);
            let ink = if *done { Ink::Good } else { Ink::Dim };
            let at = [inner + cap + 12.0, centre];
            self.label(word, (13.5, body), at, Align::Left, ink);
        }

        let under = top + height + gap;
        let arrow = 30.0;
        let count = how.len().max(1) as f32;
        let card = (room - arrow * (count - 1.0)) / count;
        let texts: Vec<(usize, f32)> = how
            .iter()
            .map(|text| self.measure(text, 15.5, body, card - 36.0))
            .collect();
        let tall = texts.iter().map(|(_, tall)| *tall).fold(0.0, f32::max);
        let tall = (tall + 40.0).max(96.0).min(bottom - under);
        for (i, (line, own)) in texts.into_iter().enumerate() {
            let left = x + i as f32 * (card + arrow);
            self.plate([left, under, card, tall], 12.0, Ink::Bg(1), None);
            let at = self.rect([left + 18.0, under + (tall - own) / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [at.x, at.y],
                ink: Ink::Text,
            });
            if i > 0 {
                let at = [left - arrow / 2.0, under + tall / 2.0];
                self.icon(Icon::ChevronRight, at, 18.0, Ink::PrimaryLight);
            }
        }
        bottom - y
    }

    /// The features: their names in a column, beside it the picture of the one chosen, whole,
    /// and what it is under the picture.
    pub(super) fn features(
        &mut self,
        items: &[Feature],
        chosen: usize,
        [x, y]: [f32; 2],
        room: f32,
        bottom: f32,
    ) -> f32 {
        let (strong, body) = (self.strong, self.body);
        let (column, gap, row) = (276.0, 14.0, 58.0);
        let first = self.rect([x, y, column, row - 6.0]);
        let control = self.control(chosen as f32);
        self.put(Piece::Picked {
            first,
            pitch: row * self.unit,
            radius: 11.0 * self.unit,
            control,
        });
        for (i, feature) in items.iter().enumerate() {
            let at = y + i as f32 * row;
            let area = [x, at, column, row - 6.0];
            self.plate(area, 11.0, Ink::Clear, Some(Hit::Feature(i as u8)));
            let middle = at + (row - 6.0) / 2.0;
            self.plate([x + 9.0, middle - 17.0, 34.0, 34.0], 9.0, Ink::Bg(2), None);
            self.icon(feature.icon, [x + 26.0, middle], 18.0, Ink::PrimaryLight);
            let ink = if i == chosen { Ink::Text } else { Ink::Dim };
            let (line, tall) = self.fitted(&feature.title, 15.0, strong, column - 68.0);
            let rect = self.rect([x + 55.0, middle - tall / 2.0, 0.0, 0.0]);
            self.put(Piece::Text {
                line,
                at: [rect.x, rect.y],
                ink,
            });
        }
        self.block = self.block.map(|block| block + 1);
        self.words = self.block.map(|block| (block, chosen));
        let Some(feature) = items.get(chosen) else {
            return bottom - y;
        };
        let left = x + column + gap;
        let wide = room - column - gap;
        let tall = wide / ASPECT;
        self.picture(feature.scene, [left, y, wide, tall]);
        let mut line = y + tall + 18.0;
        let at = [left + 2.0, line];
        line += self.paragraph(&feature.title, (20.0, strong), at, wide, Ink::Text) + 5.0;
        let at = [left + 2.0, line];
        line += self.paragraph(&feature.note, (15.5, body), at, wide, Ink::Dim) + 9.0;
        let at = [left + 2.0, line];
        self.paragraph(&feature.place, (14.5, strong), at, wide, Ink::PrimaryLight);
        bottom - y
    }
}
