//! The pictures of the guide and of the features: the game's screens in outline, without
//! words, so that they need no translation. Sizes are the mockup's pixels.

use slam_text::Icon;

use super::compose::{Align, Ink, Pen, Piece};

/// What a picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scene {
    #[default]
    Menu,
    SongSelect,
    Play,
    Settings,
    Skins,
    Pins,
    Builder,
    Hud,
    Practice,
    Presets,
    Sounds,
}

impl Scene {
    /// How many places it has to point at.
    pub fn places(self) -> usize {
        match self {
            Scene::Menu | Scene::Play | Scene::Settings => 4,
            Scene::SongSelect => 5,
            Scene::Skins => 3,
            _ => 0,
        }
    }
}

/// Draws within `area`, from its corner.
struct Stage<'a> {
    pen: &'a mut Pen,
    area: [f32; 4],
}

impl Stage<'_> {
    fn at(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [self.area[0] + x, self.area[1] + y]
    }

    fn plate(&mut self, [x, y, w, h]: [f32; 4], radius: f32, ink: Ink) {
        let [x, y] = self.at([x, y]);
        self.pen.plate([x, y, w, h], radius, ink, None);
    }

    /// A line of text in outline.
    fn bar(&mut self, at: [f32; 2], width: f32, height: f32, ink: Ink) {
        self.plate([at[0], at[1], width, height], height / 2.0, ink);
    }

    fn circle(&mut self, [x, y]: [f32; 2], size: f32, ink: Ink) {
        let half = size / 2.0;
        self.plate([x - half, y - half, size, size], half, ink);
    }

    /// A hit circle: its rim and body.
    fn note(&mut self, at: [f32; 2], size: f32, ink: Ink) {
        self.circle(at, size, Ink::Text);
        self.circle(at, size * 0.88, ink);
        self.circle(at, size * 0.2, Ink::Text);
    }

    fn icon(&mut self, icon: Icon, at: [f32; 2], side: f32, ink: Ink) {
        let at = self.at(at);
        self.pen.sign(icon, at, side, ink);
    }

    fn word(&mut self, text: &str, at: [f32; 2], size: f32, ink: Ink) {
        let at = self.at(at);
        self.pen.label(text, (size, 600), at, Align::Middle, ink);
    }

    /// A slider with its knob at `to`.
    fn slider(&mut self, [x, y]: [f32; 2], width: f32, to: f32) {
        self.bar([x, y - 3.0], width, 6.0, Ink::Bg(3));
        self.bar([x, y - 3.0], width * to, 6.0, Ink::Primary);
        self.circle([x + width * to, y], 16.0, Ink::Text);
    }

    fn switch(&mut self, [x, y]: [f32; 2], on: bool) {
        self.bar(
            [x, y - 9.0],
            32.0,
            18.0,
            if on { Ink::Primary } else { Ink::Bg(3) },
        );
        self.circle([if on { x + 23.0 } else { x + 9.0 }, y], 13.0, Ink::Text);
    }

    fn beat(&mut self, [x, y]: [f32; 2], size: f32, index: u8, of: u8) {
        let [x, y] = self.at([x, y]);
        let half = size / 2.0;
        let rect = self.pen.rect([x - half, y - half, size, size]);
        self.pen.put(Piece::Beat { rect, index, of });
    }

    fn toolbar(&mut self, width: f32) {
        self.plate([0.0, 0.0, width, 36.0], 0.0, Ink::Dark(0.72));
        self.icon(Icon::Gear, [24.0, 18.0], 17.0, Ink::Text);
        self.icon(Icon::Home, [56.0, 18.0], 17.0, Ink::Text);
        self.icon(Icon::Bell, [width - 24.0, 18.0], 17.0, Ink::Text);
        self.icon(Icon::Note, [width - 56.0, 18.0], 17.0, Ink::Text);
    }
}

/// Lays `scene` out in `area` (the mockup's pixels) and returns the places to point at.
pub(super) fn draw(pen: &mut Pen, scene: Scene, area: [f32; 4]) -> Vec<[f32; 2]> {
    pen.plate(area, 12.0, Ink::Sky, None);
    let mut stage = Stage { pen, area };
    let [_, _, w, h] = area;
    let places = match scene {
        Scene::Menu => menu(&mut stage, w, h),
        Scene::SongSelect => song_select(&mut stage, w, h),
        Scene::Play => play(&mut stage, w, h),
        Scene::Settings => settings(&mut stage, w, h),
        Scene::Skins => skins(&mut stage, w, h),
        Scene::Pins => pins(&mut stage, w),
        Scene::Builder => builder(&mut stage, w, h),
        Scene::Hud => hud(&mut stage, w, h),
        Scene::Practice => practice(&mut stage, w, h),
        Scene::Presets => presets(&mut stage, w, h),
        Scene::Sounds => sounds(&mut stage, w, h),
    };
    places.into_iter().map(|p| stage.at(p)).collect()
}

fn menu(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    s.toolbar(w);
    let middle = [w * 0.34, h * 0.54];
    let [x, y] = s.at(middle);
    let logo = s.pen.rect([x, y, 0.0, 0.0]);
    let size = 170.0 * s.pen.unit;
    for i in 0..4 {
        let top = h * 0.54 - 86.0 + i as f32 * 44.0;
        let ink = if i == 0 {
            Ink::Primary
        } else {
            Ink::Dark(0.62)
        };
        s.plate(
            [w * 0.34 + 60.0, top, 270.0 - i as f32 * 12.0, 38.0],
            9.0,
            ink,
        );
        let line = if i == 0 { Ink::OnPrimary } else { Ink::Text };
        s.bar(
            [w * 0.34 + 120.0, top + 14.0],
            96.0 - i as f32 * 10.0,
            9.0,
            line,
        );
    }
    s.pen.put(Piece::Logo {
        at: [logo.x, logo.y],
        size,
    });
    vec![
        [24.0, 48.0],
        [w * 0.34 + 290.0, h * 0.54 - 67.0],
        [w - 88.0, 40.0],
        [w - 24.0, 48.0],
    ]
}

fn song_select(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    let foot = h - 40.0;
    s.plate([16.0, 16.0, 236.0, foot * 0.52], 9.0, Ink::Bg(1));
    s.bar([28.0, 28.0], 130.0, 11.0, Ink::Text);
    s.bar([28.0, 47.0], 80.0, 8.0, Ink::Faint);
    for (i, part) in [0.42, 0.8, 0.95, 0.6].into_iter().enumerate() {
        let y = 70.0 + i as f32 * 21.0;
        s.bar([28.0, y], 212.0, 5.0, Ink::Bg(3));
        s.bar([28.0, y], 212.0 * part, 5.0, Ink::Primary);
    }
    let scores = foot * 0.52 + 26.0;
    s.plate([16.0, scores, 236.0, foot - scores - 14.0], 9.0, Ink::Bg(1));
    let mut y = scores + 11.0;
    while y + 18.0 < foot - 22.0 {
        s.plate([28.0, y, 212.0, 18.0], 5.0, Ink::Bg(2));
        y += 26.0;
    }
    s.plate([w - 300.0, 14.0, 300.0, 28.0], 8.0, Ink::Bg(2));
    s.icon(Icon::Search, [w - 284.0, 28.0], 14.0, Ink::Dim);
    s.bar([w - 268.0, 25.0], 70.0, 6.0, Ink::Faint);
    let step = ((foot - 60.0) / 5.0).min(56.0);
    for i in 0..5_u8 {
        let off = (f32::from(i) - 2.0).abs();
        let wide = if i == 2 { 298.0 } else { 270.0 - off * 10.0 };
        let y = 54.0 + f32::from(i) * step;
        let ink = if i == 2 { Ink::Primary } else { Ink::Bg(2) };
        s.plate([w - wide, y, wide, step - 8.0], 9.0, ink);
        let line = if i == 2 { Ink::OnPrimary } else { Ink::Text };
        s.bar(
            [w - wide + 14.0, y + 11.0],
            120.0 - f32::from(i) * 9.0,
            9.0,
            line,
        );
        s.bar([w - wide + 14.0, y + 27.0], 64.0, 6.0, Ink::Faint);
    }
    s.plate([0.0, foot, w, 40.0], 0.0, Ink::Dark(0.8));
    for (i, icon) in [Icon::ChevronLeft, Icon::Mods, Icon::Random, Icon::Sliders]
        .into_iter()
        .enumerate()
    {
        let x = 16.0 + i as f32 * 74.0;
        s.plate([x, foot + 7.0, 66.0, 26.0], 7.0, Ink::Bg(3));
        s.icon(icon, [x + 33.0, foot + 20.0], 15.0, Ink::Text);
    }
    vec![
        [134.0, foot * 0.52 - 12.0],
        [134.0, (scores + foot) / 2.0 - 6.0],
        [123.0, foot - 4.0],
        [w - 60.0, 28.0],
        [w - 60.0, 54.0 + 2.5 * step - 4.0],
    ]
}

/// The playfield with a few notes: the backdrop of the play's pictures.
fn field(s: &mut Stage, w: f32, h: f32) {
    let k = (h / 300.0).min(1.0);
    s.bar(
        [w * 0.44, h * 0.44 - 25.0 * k],
        190.0 * k,
        50.0 * k,
        Ink::Wash,
    );
    s.note([w * 0.44 + 25.0 * k, h * 0.44], 50.0 * k, Ink::Accent);
    s.note([w * 0.36, h * 0.62], 50.0 * k, Ink::Primary);
    s.circle([w * 0.44 + 60.0 * k, h * 0.52], 14.0, Ink::Text);
}

fn play(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    field(s, w, h);
    s.bar([16.0, 16.0], 240.0, 8.0, Ink::Bg(3));
    s.bar([16.0, 16.0], 196.0, 8.0, Ink::Good);
    s.word("1 284 560", [w - 90.0, 28.0], 26.0, Ink::Text);
    s.word("98.71%", [w - 54.0, 56.0], 16.0, Ink::Dim);
    s.word("342x", [46.0, h - 66.0], 24.0, Ink::Text);
    for i in 0..4 {
        let ink = if i == 1 { Ink::Primary } else { Ink::Bg(2) };
        s.plate([w - 42.0, h * 0.36 + i as f32 * 34.0, 28.0, 28.0], 6.0, ink);
    }
    let bar = [w / 2.0 - 110.0, h - 64.0];
    s.bar(bar, 220.0, 5.0, Ink::PrimaryLight);
    for (i, x) in [70.0, 96.0, 104.0, 112.0, 128.0].into_iter().enumerate() {
        let tall = 12.0 + i as f32;
        s.plate(
            [bar[0] + x, bar[1] + 2.5 - tall / 2.0, 3.0, tall],
            1.0,
            Ink::Text,
        );
    }
    s.plate([0.0, h - 36.0, w, 36.0], 0.0, Ink::Dark(0.72));
    s.bar([58.0, h - 21.0], w - 116.0, 6.0, Ink::Bg(3));
    s.bar([w * 0.3, h - 21.0], w * 0.22, 6.0, Ink::Accent);
    s.icon(Icon::Repeat, [30.0, h - 18.0], 16.0, Ink::Text);
    s.icon(Icon::Pause, [w / 2.0, 30.0], 22.0, Ink::Text);
    vec![
        [w - 170.0, 60.0],
        [w / 2.0 + 140.0, h - 62.0],
        [w * 0.3 + w * 0.22 + 20.0, h - 18.0],
        [w / 2.0 + 36.0, 30.0],
    ]
}

fn settings(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    s.plate([0.0, 0.0, 54.0, h], 0.0, Ink::Dark(0.8));
    let rail = [
        Icon::Gear,
        Icon::Audio,
        Icon::Keys,
        Icon::Monitor,
        Icon::Skin,
        Icon::Gameplay,
    ];
    for (i, icon) in rail.into_iter().enumerate() {
        let ink = if i == 0 { Ink::Text } else { Ink::Faint };
        s.icon(icon, [27.0, 40.0 + i as f32 * 46.0], 19.0, ink);
    }
    let right = 400.0;
    s.plate([54.0, 0.0, right, h], 0.0, Ink::Bg(0));
    s.bar([76.0, 20.0], 150.0, 14.0, Ink::Text);
    s.plate([72.0, 48.0, right - 36.0, 32.0], 8.0, Ink::Bg(2));
    s.icon(Icon::Search, [90.0, 64.0], 15.0, Ink::Dim);
    s.bar([108.0, 61.0], 110.0, 6.0, Ink::Faint);
    s.plate([72.0, 94.0, right - 36.0, h - 110.0], 10.0, Ink::Bg(1));
    let mut y = 116.0;
    for (i, wide) in [130.0, 96.0, 150.0, 112.0].into_iter().enumerate() {
        if y + 40.0 > h - 20.0 {
            break;
        }
        s.bar([88.0, y], wide, 8.0, Ink::Text);
        if i % 2 == 0 {
            s.slider([88.0, y + 26.0], right - 90.0, 0.35 + 0.2 * i as f32);
            y += 58.0;
        } else {
            s.switch([right - 18.0, y + 4.0], i == 1);
            y += 42.0;
        }
    }
    // What is changed shows behind it at once.
    s.note([w * 0.76, h * 0.42], 74.0, Ink::Primary);
    s.circle([w * 0.76 + 60.0, h * 0.62], 18.0, Ink::Text);
    vec![
        [right - 20.0, 64.0],
        [54.0, 40.0 + 3.0 * 46.0],
        [260.0, 120.0],
        [88.0 + 96.0 + 50.0, 178.0],
    ]
}

fn skins(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    s.plate([16.0, 16.0, 250.0, h - 32.0], 10.0, Ink::Bg(1));
    let mut y = 30.0;
    let mut i = 0;
    while y + 40.0 < h - 28.0 {
        let on = i == 1;
        s.plate(
            [28.0, y, 226.0, 40.0],
            8.0,
            if on { Ink::Primary } else { Ink::Bg(2) },
        );
        s.note(
            [50.0, y + 20.0],
            24.0,
            if on { Ink::Accent } else { Ink::Bg(4) },
        );
        let ink = if on { Ink::OnPrimary } else { Ink::Text };
        s.bar([74.0, y + 16.0], 130.0 - (i % 3) as f32 * 22.0, 8.0, ink);
        y += 48.0;
        i += 1;
    }
    let left = 290.0;
    s.plate(
        [left, 16.0, w - left - 16.0, h * 0.42],
        10.0,
        Ink::Dark(0.5),
    );
    let row = 16.0 + h * 0.21;
    for (i, ink) in [Ink::Primary, Ink::Accent, Ink::Good]
        .into_iter()
        .enumerate()
    {
        s.note([left + 80.0 + i as f32 * 96.0, row], 58.0, ink);
        if i < 2 {
            s.icon(
                Icon::Plus,
                [left + 128.0 + i as f32 * 96.0, row],
                16.0,
                Ink::Dim,
            );
        }
    }
    s.circle([w - 110.0, row], 26.0, Ink::Text);
    let top = 32.0 + h * 0.42;
    let tall = h - top - 16.0;
    s.plate([left, top, w - left - 16.0, tall], 10.0, Ink::Dark(0.5));
    s.word("98.71%", [w - 76.0, top + 26.0], 17.0, Ink::Text);
    s.word("342x", [left + 48.0, h - 40.0], 21.0, Ink::Text);
    s.bar([left + 18.0, top + 18.0], 190.0, 7.0, Ink::Good);
    frame_of(s, [w - 122.0, top + 10.0, 96.0, 32.0]);
    vec![
        [246.0, 98.0],
        [w - 190.0, row],
        [w / 2.0 + 150.0, top + tall / 2.0],
    ]
}

/// A selection's frame: its edges and corners.
fn frame_of(s: &mut Stage, [x, y, w, h]: [f32; 4]) {
    s.plate([x, y, w, 2.0], 0.0, Ink::Primary);
    s.plate([x, y + h - 2.0, w, 2.0], 0.0, Ink::Primary);
    s.plate([x, y, 2.0, h], 0.0, Ink::Primary);
    s.plate([x + w - 2.0, y, 2.0, h], 0.0, Ink::Primary);
    for at in [[x, y], [x + w, y], [x, y + h], [x + w, y + h]] {
        s.circle(at, 9.0, Ink::Text);
    }
}

fn pins(s: &mut Stage, w: f32) -> Vec<[f32; 2]> {
    s.toolbar(w);
    s.plate([w - 260.0, 5.0, 170.0, 26.0], 7.0, Ink::Primary);
    s.icon(Icon::Cursor, [w - 242.0, 18.0], 14.0, Ink::OnPrimary);
    s.bar([w - 224.0, 14.5], 80.0, 7.0, Ink::OnPrimary);
    s.word("1.0", [w - 112.0, 18.0], 13.0, Ink::OnPrimary);
    s.plate([24.0, 54.0, 300.0, 84.0], 10.0, Ink::Bg(1));
    s.bar([40.0, 72.0], 120.0, 8.0, Ink::Text);
    s.icon(Icon::Pin, [302.0, 76.0], 16.0, Ink::PrimaryLight);
    s.slider([40.0, 110.0], 200.0, 0.45);
    s.word("1.0", [286.0, 110.0], 14.0, Ink::Text);
    // The way from the row to the bar, as lights that run along it.
    let count = 14;
    for i in 0..count {
        let t = f32::from(i) / f32::from(count - 1);
        let x = 340.0 + (w - 180.0 - 340.0) * t;
        let y = 96.0 + 24.0 * (t * std::f32::consts::PI).sin() - 52.0 * t * t;
        s.beat([x, y], 6.0, i, count);
    }
    vec![]
}

fn builder(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    let middle = h / 2.0;
    for (i, ink) in [Ink::Primary, Ink::Accent, Ink::Good]
        .into_iter()
        .enumerate()
    {
        let x = 24.0 + i as f32 * 150.0;
        s.plate([x, middle - 52.0, 126.0, 104.0], 10.0, Ink::Bg(1));
        s.bar([x + 14.0, middle + 30.0], 70.0, 8.0, Ink::Faint);
        let at = [x + 63.0, middle - 14.0];
        match i {
            0 => s.note(at, 52.0, ink),
            1 => {
                s.circle(at, 26.0, ink);
                s.circle(at, 12.0, Ink::Text);
            }
            _ => s.word("300", at, 30.0, ink),
        }
        if i < 2 {
            s.icon(Icon::Plus, [x + 138.0, middle], 15.0, Ink::Text);
        }
    }
    s.icon(Icon::ChevronRight, [500.0, middle], 26.0, Ink::PrimaryLight);
    s.plate([536.0, middle - 64.0, w - 560.0, 128.0], 12.0, Ink::Bg(1));
    let x = 536.0 + (w - 560.0) / 2.0;
    s.note([x - 50.0, middle], 72.0, Ink::Primary);
    s.circle([x + 24.0, middle + 22.0], 26.0, Ink::Accent);
    s.circle([x + 24.0, middle + 22.0], 12.0, Ink::Text);
    s.word("300", [x + 80.0, middle - 22.0], 28.0, Ink::Good);
    vec![]
}

fn hud(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    let tools = 190.0;
    field(s, w - tools, h);
    s.bar([20.0, 20.0], 200.0, 8.0, Ink::Good);
    s.word("98.71%", [w - tools - 90.0, 38.0], 26.0, Ink::Text);
    frame_of(s, [w - tools - 154.0, 18.0, 128.0, 40.0]);
    s.word("342x", [56.0, h - 32.0], 26.0, Ink::Text);
    s.plate([w - tools, 0.0, tools, h], 0.0, Ink::Bg(0));
    for (i, ink) in [Ink::Text, Ink::Primary, Ink::Accent, Ink::Good]
        .into_iter()
        .enumerate()
    {
        s.circle([w - tools + 34.0 + i as f32 * 40.0, 34.0], 24.0, ink);
    }
    s.slider([w - tools + 22.0, 78.0], tools - 44.0, 0.6);
    s.slider([w - tools + 22.0, 108.0], tools - 44.0, 0.3);
    if h > 150.0 {
        s.plate(
            [w - tools + 22.0, 130.0, tools - 44.0, 30.0],
            8.0,
            Ink::Bg(2),
        );
        s.icon(Icon::Plus, [w - tools / 2.0, 145.0], 16.0, Ink::Text);
    }
    vec![]
}

fn practice(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    field(s, w, h * 0.7);
    let top = h - 70.0;
    s.plate([0.0, top, w, 70.0], 0.0, Ink::Dark(0.76));
    // The density of the beatmap over the line.
    let bars = 60;
    let step = (w - 48.0) / bars as f32;
    for i in 0..bars {
        let i = i as f32;
        let tall = 6.0 + 11.0 * ((i * 0.55).sin() * (i * 0.21).cos() + 1.0);
        let inside = (22.0..37.0).contains(&i);
        let ink = if inside { Ink::Accent } else { Ink::Faint };
        s.plate(
            [24.0 + i * step, top + 34.0 - tall, step - 3.0, tall],
            1.5,
            ink,
        );
    }
    s.bar([24.0, top + 38.0], w - 48.0, 4.0, Ink::Bg(3));
    s.bar(
        [24.0 + 22.0 * step, top + 38.0],
        15.0 * step,
        4.0,
        Ink::Accent,
    );
    s.icon(Icon::Repeat, [34.0, top + 56.0], 15.0, Ink::Text);
    s.word("0.75×", [82.0, top + 56.0], 14.0, Ink::Text);
    for i in 0..4 {
        s.beat([w - 110.0 + f32::from(i) * 26.0, top + 56.0], 13.0, i, 4);
    }
    vec![]
}

fn presets(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    let tall = (h - 56.0) / 3.0;
    for (i, mods) in [&["HD", "DT"][..], &["HR"], &["EZ", "FL"]]
        .into_iter()
        .enumerate()
    {
        let y = 18.0 + i as f32 * (tall + 10.0);
        let on = i == 0;
        s.plate(
            [24.0, y, 380.0, tall],
            10.0,
            if on { Ink::Primary } else { Ink::Bg(1) },
        );
        let ink = if on { Ink::OnPrimary } else { Ink::Text };
        s.bar(
            [42.0, y + tall / 2.0 - 5.0],
            110.0 + i as f32 * 24.0,
            10.0,
            ink,
        );
        for (j, name) in mods.iter().rev().enumerate() {
            let x = 404.0 - 58.0 - j as f32 * 50.0;
            s.plate([x, y + tall / 2.0 - 13.0, 42.0, 26.0], 7.0, Ink::Bg(3));
            s.word(name, [x + 21.0, y + tall / 2.0], 13.5, Ink::Text);
        }
    }
    s.icon(
        Icon::ChevronRight,
        [440.0, 18.0 + tall / 2.0],
        24.0,
        Ink::PrimaryLight,
    );
    s.plate([476.0, 18.0, w - 500.0, h - 36.0], 12.0, Ink::Bg(1));
    let x = 476.0 + (w - 500.0) / 2.0;
    for (i, name) in ["HD", "DT"].into_iter().enumerate() {
        let left = x - 84.0 + i as f32 * 88.0;
        s.plate([left, h / 2.0 - 50.0, 80.0, 44.0], 9.0, Ink::Primary);
        s.word(name, [left + 40.0, h / 2.0 - 28.0], 19.0, Ink::OnPrimary);
    }
    s.icon(
        Icon::Skin,
        [x - 64.0, h / 2.0 + 28.0],
        20.0,
        Ink::PrimaryLight,
    );
    s.bar([x - 40.0, h / 2.0 + 23.0], 110.0, 9.0, Ink::Text);
    vec![]
}

fn sounds(s: &mut Stage, w: f32, h: f32) -> Vec<[f32; 2]> {
    let tall = (h - 56.0) / 3.0;
    for (i, icon) in [Icon::Cursor, Icon::Bell, Icon::Check]
        .into_iter()
        .enumerate()
    {
        let y = 18.0 + i as f32 * (tall + 10.0);
        let centre = y + tall / 2.0;
        s.plate([24.0, y, 460.0, tall], 10.0, Ink::Bg(1));
        s.icon(icon, [50.0, centre], 18.0, Ink::PrimaryLight);
        s.bar(
            [74.0, centre - 4.0],
            110.0 - i as f32 * 18.0,
            8.0,
            Ink::Text,
        );
        s.slider([230.0, centre], 180.0, 0.8 - i as f32 * 0.25);
        s.icon(Icon::Play, [456.0, centre], 16.0, Ink::Text);
    }
    let bars: u8 = 24;
    let left = 520.0;
    let step = (w - 24.0 - left) / f32::from(bars);
    for i in 0..bars {
        let t = f32::from(i);
        let tall = (h - 60.0) * (0.15 + 0.75 * ((t * 0.7).sin() * (t * 0.27).cos()).abs());
        let [x, y] = s.at([left + t * step, (h - tall) / 2.0]);
        let rect = s.pen.rect([x, y, step - 5.0, tall]);
        s.pen.put(Piece::Beat {
            rect,
            index: i,
            of: bars,
        });
    }
    vec![]
}
