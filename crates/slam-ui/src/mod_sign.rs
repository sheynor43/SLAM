//! A mod's sign: its acronym on a plate, in the colour of its column of the mod select. The
//! same on the footer, the scores, the screen before play and the results, so that a mod is
//! known by its look anywhere.

use slam_render::Color;

use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::song_select::{MAX_SCORE_MODS, ScoreMods};
use crate::theme::Theme;

/// The columns of the mod select, by their place in [`Theme::mod_column_tints`]: reduction,
/// increase, automation, conversion. Any other mod is of fun, but the system mods.
const COLUMNS: [&[&str]; 4] = [
    &["EZ", "NF", "HT", "DC"],
    &[
        "HR", "SD", "PF", "DT", "NC", "HD", "TC", "FL", "BL", "ST", "AC",
    ],
    &["AT", "CN", "RX", "AP", "SO"],
    &["TP", "DA", "CL", "RD", "MR", "AL", "SG"],
];

/// The system mods: the last tint, after fun (ADR-0300).
const SYSTEM: [&str; 2] = ["TD", "SV2"];

/// The column of `acronym`.
pub fn column_of(acronym: &str) -> usize {
    if SYSTEM.contains(&acronym) {
        return COLUMNS.len() + 1;
    }
    COLUMNS
        .iter()
        .position(|column| column.contains(&acronym))
        .unwrap_or(COLUMNS.len())
}

/// Writes a speed as lazer shows it beside a mod: at most two decimals, no trailing zeros,
/// then `x` (`1.1x`, `1.25x`).
pub fn push_rate(text: &mut String, rate: f64) {
    use std::fmt::Write as _;
    let hundredths = (rate * 100.0).round() as i64;
    let (whole, part) = (hundredths / 100, hundredths % 100);
    let _ = match part {
        0 => write!(text, "{whole}x"),
        p if p % 10 == 0 => write!(text, "{whole}.{}x", p / 10),
        p => write!(text, "{whole}.{p:02}x"),
    };
}

/// The plate's height, and the room beside the letters, in heights of the letters' line.
const HEIGHT: f32 = 1.3;
const PAD: f32 = 0.42;
/// The radius and the gap to the next one, in heights of the plate.
const RADIUS: f32 = 0.28;
const GAP: f32 = 0.22;
/// How much of its colour the plate has over the background.
const TINT: f32 = 0.26;

/// The colour of the letters of a mod of `column`.
pub fn ink(theme: &Theme, column: usize) -> Color {
    let tints = &theme.mod_column_tints;
    tints[column.min(tints.len() - 1)]
}

/// The colour of its plate: opaque, the same over a picture as over a panel.
pub fn plate(theme: &Theme, column: usize) -> Color {
    theme.bg[1].mix(ink(theme, column), TINT)
}

/// The corners of a plate `height` high.
pub fn radius(height: f32) -> f32 {
    height * RADIUS
}

/// The size of the plate around `line`.
pub(crate) fn size(line: &Line) -> [f32; 2] {
    let letters = line.layout.height();
    [line.layout.width() + 2.0 * PAD * letters, HEIGHT * letters]
}

/// A row of signs, laid out.
pub(crate) struct ModSigns {
    lines: [Line; MAX_SCORE_MODS],
    columns: [usize; MAX_SCORE_MODS],
    count: usize,
}

impl ModSigns {
    pub(crate) fn new() -> ModSigns {
        ModSigns {
            lines: std::array::from_fn(|_| Line::with_capacity(12, 1)),
            columns: [0; MAX_SCORE_MODS],
            count: 0,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(crate) fn lines(&self) -> &[Line] {
        &self.lines[..self.count]
    }

    /// "HD DT", for tests.
    #[cfg(test)]
    pub(crate) fn words(&self) -> String {
        let words: Vec<&str> = self.lines().iter().map(|line| &*line.text).collect();
        words.join(" ")
    }

    /// Shows `mods` in `face`. Does not allocate.
    pub(crate) fn set(&mut self, ts: &mut Typesetter, face: Face, mods: &ScoreMods) {
        self.count = 0;
        for (acronym, rate) in mods.iter().zip(mods.rates()).take(MAX_SCORE_MODS) {
            let line = &mut self.lines[self.count];
            line.text.clear();
            line.text.push_str(acronym);
            // A mod at a speed of its own says it, as lazer's does: DT 1.1x.
            if let Some(rate) = rate {
                line.text.push(' ');
                push_rate(&mut line.text, rate);
            }
            ts.lay_out_face(line, face);
            self.columns[self.count] = column_of(acronym);
            self.count += 1;
        }
    }

    /// The width of all of them.
    pub(crate) fn width(&self) -> f32 {
        let gap = self.lines().first().map_or(0.0, |line| size(line)[1] * GAP);
        let widths: f32 = self.lines().iter().map(|line| size(line)[0]).sum();
        widths + gap * self.count.saturating_sub(1) as f32
    }

    /// Hands each sign to `push` with its plate and column: the left edge at `x`, the middle
    /// at `centre`, as many as fit before `limit`. Returns where they end.
    pub(crate) fn place(
        &self,
        x: f32,
        centre: f32,
        limit: f32,
        mut push: impl FnMut(&Line, Rect, usize),
    ) -> f32 {
        let (mut at, mut end) = (x, x);
        for (line, column) in self.lines().iter().zip(self.columns) {
            let [width, height] = size(line);
            if at + width > limit {
                break;
            }
            let rect = Rect {
                x: at,
                y: centre - height / 2.0,
                width,
                height,
            };
            push(line, rect, column);
            end = at + width;
            at = end + height * GAP;
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_are_of_the_columns_the_panel_shows_them_in() {
        for (acronym, column) in [("EZ", 0), ("DT", 1), ("AT", 2), ("CL", 3), ("WU", 4)] {
            assert_eq!(column_of(acronym), column, "{acronym}");
        }
    }

    #[test]
    fn signs_that_do_not_fit_are_left_out_whole() {
        let mut ts = Typesetter::new(
            std::sync::Arc::new(slam_text::FontRegistry::with_builtin()),
            600,
        );
        let face = Face {
            size: 14.0,
            weight: 700,
            width: slam_text::NORMAL_WIDTH,
        };
        let mut signs = ModSigns::new();
        signs.set(&mut ts, face, &ScoreMods::from_acronyms(["HD", "DT", "HR"]));
        let count = |limit| {
            let mut n = 0;
            let end = signs.place(10.0, 50.0, limit, |_, rect, column| {
                assert_eq!(column, 1);
                assert!((rect.centre()[1] - 50.0).abs() < 1e-3);
                n += 1;
            });
            (n, end)
        };
        assert_eq!(count(f32::INFINITY).0, 3);
        assert!((count(f32::INFINITY).1 - 10.0 - signs.width()).abs() < 1e-3);
        assert_eq!(count(10.0 + signs.width() - 1.0).0, 2);
        assert_eq!(count(11.0), (0, 10.0));
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;

    #[test]
    fn a_speed_of_its_own_is_written_as_lazer_writes_it() {
        let text = |rate| {
            let mut t = String::new();
            push_rate(&mut t, rate);
            t
        };
        assert_eq!(text(1.1), "1.1x");
        assert_eq!(text(1.25), "1.25x");
        assert_eq!(text(2.0), "2x");
        assert_eq!(text(0.75), "0.75x");
        let mods = ScoreMods::from_rated([("HD", None), ("DT", Some(1.1))]);
        let rates: Vec<_> = mods.rates().collect();
        assert_eq!(rates, [None, Some(1.1)]);
    }
}
