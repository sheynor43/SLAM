//! The miss browser's preview (ADR-0249): the play around a miss, played again with the
//! skin by the gameplay renderer from the saved replay, or the saved cursor alone when the
//! replay is not there. This is the update side's clock of it; the application draws the
//! picture into a texture the window shows.

use crate::menu::Rect;

/// How far before and after the miss the preview reaches, ms of gameplay.
pub const WINDOW_MS: f64 = 2000.0;

/// Where the preview starts when a miss opens: a second before it.
pub const START_MS: f64 = -1000.0;

/// The speeds it plays at; [`DEFAULT_SPEED`] indexes them.
pub const SPEEDS: [f64; 3] = [0.25, 0.5, 1.0];
pub const DEFAULT_SPEED: usize = 1;

/// How far Left and Right move it, ms of gameplay.
pub const NUDGE_MS: f64 = 50.0;

/// The playfield's size in osu!pixels.
const PLAYFIELD: [f32; 2] = [512.0, 384.0];

/// The room left around the playfield in the frame, osu!pixels: a circle at the edge shows
/// whole.
const MARGIN: f32 = 48.0;

/// Where the picture comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreviewSource {
    /// The application is getting it ready.
    Loading,
    /// Ready: its `id` names the picture the application holds, `span` the part of the
    /// window the play covers (ms from the miss).
    Ready { id: u64, span: [f64; 2] },
    /// No replay: the saved cursor of `span` (ms from the miss) plays over the frame.
    Cursor { span: [f64; 2] },
}

impl PreviewSource {
    /// The part of the window that plays, ms from the miss.
    pub fn span(self) -> Option<[f64; 2]> {
        match self {
            PreviewSource::Loading => None,
            PreviewSource::Ready { span, .. } | PreviewSource::Cursor { span } => Some(span),
        }
    }

    /// The picture's id while the application's picture shows.
    pub fn ready(self) -> Option<u64> {
        match self {
            PreviewSource::Ready { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// The preview's clock: where it is, whether it plays and how fast. Plain data, copied with
/// the browser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    /// Where it was at `anchor_ns`, ms from the miss.
    pub anchor_ms: f64,
    pub anchor_ns: u64,
    pub playing: bool,
    /// Index into [`SPEEDS`].
    pub speed: usize,
    /// The scrub bar is held: it follows the pointer and does not play meanwhile.
    pub scrubbing: bool,
}

impl Playback {
    pub fn new(now_ns: u64) -> Playback {
        Playback {
            anchor_ms: START_MS,
            anchor_ns: now_ns,
            playing: true,
            speed: DEFAULT_SPEED,
            scrubbing: false,
        }
    }

    /// Where it is at `now_ns`, ms from the miss: it loops over `span`.
    pub fn at(&self, now_ns: u64, span: [f64; 2]) -> f64 {
        let length = span[1] - span[0];
        if length <= 0.0 {
            return span[0];
        }
        let from = self.anchor_ms.clamp(span[0], span[1]);
        if !self.playing || self.scrubbing {
            return from;
        }
        let elapsed = now_ns.saturating_sub(self.anchor_ns) as f64 / 1e6 * SPEEDS[self.speed];
        span[0] + (from - span[0] + elapsed).rem_euclid(length)
    }

    /// Settles the clock at `now_ns`, so a change from here on starts where it is.
    fn settle(&mut self, now_ns: u64, span: [f64; 2]) {
        self.anchor_ms = self.at(now_ns, span);
        self.anchor_ns = now_ns;
    }

    pub fn toggle(&mut self, now_ns: u64, span: [f64; 2]) {
        self.settle(now_ns, span);
        self.playing = !self.playing;
    }

    pub fn set_speed(&mut self, speed: usize, now_ns: u64, span: [f64; 2]) {
        self.settle(now_ns, span);
        self.speed = speed.min(SPEEDS.len() - 1);
    }

    /// Moves to `ms` from the miss, within `span`.
    pub fn seek(&mut self, ms: f64, now_ns: u64, span: [f64; 2]) {
        self.anchor_ms = ms.clamp(span[0], span[1]);
        self.anchor_ns = now_ns;
    }

    /// Moves by `delta_ms` and stops, for a look frame by frame.
    pub fn nudge(&mut self, delta_ms: f64, now_ns: u64, span: [f64; 2]) {
        self.settle(now_ns, span);
        self.playing = false;
        self.seek(self.anchor_ms + delta_ms, now_ns, span);
    }
}

/// The time on the scrub bar `bar` under `x`, ms from the miss, over `span`.
pub fn scrub_at(bar: Rect, x: f32, span: [f64; 2]) -> f64 {
    if bar.width <= 0.0 {
        return span[0];
    }
    let t = ((x - bar.x) / bar.width).clamp(0.0, 1.0) as f64;
    span[0] + t * (span[1] - span[0])
}

/// Where `ms` (from the miss) is on the scrub bar, 0..=1 of the whole window.
pub fn bar_fraction(ms: f64) -> f32 {
    ((ms + WINDOW_MS) / (2.0 * WINDOW_MS)).clamp(0.0, 1.0) as f32
}

/// How the playfield fits a picture of `width` × `height` pixels: the pixel of osu!pixel
/// (0, 0) and the pixels per osu!pixel, the playfield centred with [`MARGIN`] around it.
pub fn fit(width: f32, height: f32) -> ([f32; 2], f32) {
    let scale = (width / (PLAYFIELD[0] + 2.0 * MARGIN))
        .min(height / (PLAYFIELD[1] + 2.0 * MARGIN))
        .max(0.0);
    let origin = [
        (width - PLAYFIELD[0] * scale) / 2.0,
        (height - PLAYFIELD[1] * scale) / 2.0,
    ];
    (origin, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;
    const SPAN: [f64; 2] = [-2000.0, 2000.0];

    #[test]
    fn it_plays_at_its_speed_and_loops() {
        let p = Playback::new(0);
        // Half speed: a second of real time is half a second of play.
        assert_eq!(p.at(1_000 * MS, SPAN), START_MS + 500.0);
        // 4 s of play from -1 s goes round the 4 s window once, back to -1 s.
        assert_eq!(p.at(8_000 * MS, SPAN), -1000.0);
        assert_eq!(p.at(7_000 * MS, SPAN), -1500.0);
    }

    #[test]
    fn pause_speed_and_nudge_start_where_it_is() {
        let mut p = Playback::new(0);
        p.toggle(1_000 * MS, SPAN);
        assert!(!p.playing);
        assert_eq!(p.at(5_000 * MS, SPAN), -500.0);
        p.toggle(5_000 * MS, SPAN);
        p.set_speed(2, 6_000 * MS, SPAN);
        assert_eq!(p.at(6_000 * MS, SPAN), 0.0);
        assert_eq!(p.at(6_100 * MS, SPAN), 100.0);
        p.nudge(-NUDGE_MS, 6_100 * MS, SPAN);
        assert!(!p.playing);
        assert_eq!(p.at(9_000 * MS, SPAN), 50.0);
    }

    #[test]
    fn a_short_span_keeps_it_inside() {
        let p = Playback::new(0);
        // The saved cursor covers ±400 ms: the start of -1 s is held to its beginning.
        assert_eq!(p.at(0, [-400.0, 400.0]), -400.0);
        assert!(p.at(2_000 * MS, [-400.0, 400.0]).abs() <= 400.0);
    }

    #[test]
    fn the_scrub_bar_maps_the_window() {
        let bar = Rect {
            x: 100.0,
            y: 0.0,
            width: 400.0,
            height: 10.0,
        };
        assert_eq!(scrub_at(bar, 300.0, SPAN), 0.0);
        assert_eq!(scrub_at(bar, 0.0, SPAN), -2000.0);
        assert_eq!(bar_fraction(1000.0), 0.75);
    }

    #[test]
    fn the_playfield_fits_with_room_around_it() {
        let (origin, scale) = fit(608.0, 480.0);
        assert_eq!(scale, 1.0);
        assert_eq!(origin, [48.0, 48.0]);
        let (origin, scale) = fit(1216.0, 480.0);
        assert_eq!(scale, 1.0);
        assert_eq!(origin[0], (1216.0 - 512.0) / 2.0);
    }
}
