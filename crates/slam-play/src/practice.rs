//! Practice (ADR-0262, ADR-0265): the beatmap played from any place, slower or faster, a part
//! of it over and over. A bar along the bottom shows where the notes are. Until the player
//! goes somewhere with it the attempt is a normal one; from then on nothing fails and nothing
//! is saved. This module holds the state, the bar's geometry and its input, the session does
//! the seeks.

use slam_input::{InputEvent, InputKind, MouseButton};
use slam_osu::Vec2;

/// The speeds, times the play's own rate, and a step of the speed.
pub const SPEED_RANGE: (f64, f64) = (0.25, 2.0);
pub const SPEED_STEP: f64 = 0.05;
/// How far the arrows and the bar's back button go, ms of the beatmap.
pub const STEP_MS: f64 = 5_000.0;
/// A repeated part starts this early, so that its first note can be read.
pub const LOOP_LEAD_MS: f64 = 800.0;
/// The shortest part repeated.
pub const MIN_LOOP_MS: f64 = 500.0;
/// How long the bar shows after a key of the practice, or its start from the fail menu.
pub const STAY_NS: u64 = 3_000_000_000;
/// How far the pointer goes, in the bar's units, for a press to become a drag.
const DRAG: f32 = 4.0;
/// How long after the last object the practice goes back.
const END_MS: f64 = 1_000.0;
/// The end goes back at least this far before the last object: a practice of its last moment
/// would go round an empty second.
const END_BACK_MS: f64 = 5_000.0;

// SDL scancodes (USB HID usage ids).
const LEFT_BRACKET: u16 = 47;
const RIGHT_BRACKET: u16 = 48;
const BACKSLASH: u16 = 49;
const PAGE_UP: u16 = 75;
const PAGE_DOWN: u16 = 78;
const RIGHT: u16 = 79;
const LEFT: u16 = 80;
// The modifiers: Ctrl, Shift, Alt and Super, the left ones then the right.
const MODIFIERS: std::ops::RangeInclusive<u16> = 224..=231;
/// The bits of both Shifts in [`Practice::held`]: they do not keep the keys from the practice.
const SHIFTS: u8 = 0b0010_0010;

/// What the player asked of the practice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PracticeAction {
    /// Go to this time of the beatmap.
    Seek(f64),
    /// Play at this many times the play's rate.
    Speed(f64),
    /// Open the metronome's panel or close it.
    Metronome,
    /// Put the bar away, and end the practice if it began.
    End,
}

/// The bar's parts that take the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticePart {
    Back,
    Loop,
    Speed,
    Metronome,
    Reset,
    End,
    Strip,
}

/// The bar's buttons, left to right.
pub const BUTTONS: [PracticePart; 6] = [
    PracticePart::Back,
    PracticePart::Loop,
    PracticePart::Speed,
    PracticePart::Metronome,
    PracticePart::Reset,
    PracticePart::End,
];

/// Where the bar is on a window of `width` × `height` (in any unit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarLayout {
    /// Units of the window per pixel of the 1080 high mockup (`practice-a.png`).
    pub unit: f32,
    /// `x, y, width, height`.
    pub plate: [f32; 4],
    pub strip: [f32; 4],
    /// The parts of [`BUTTONS`].
    pub buttons: [[f32; 4]; BUTTONS.len()],
    /// The line under the strip with the times.
    pub times_y: f32,
}

impl BarLayout {
    pub fn new(width: f32, height: f32) -> BarLayout {
        // As the interface: by the height, and by the width on narrow windows.
        let unit = (height / 1080.0).min(width / 1440.0);
        let w = (1200.0 * unit).min(width - 40.0 * unit);
        let h = 150.0 * unit;
        let plate = [(width - w) / 2.0, height - 34.0 * unit - h, w, h];
        let pad = 22.0 * unit;
        let row = plate[1] + 16.0 * unit;
        let mut right = plate[0] + w - pad;
        let mut buttons = [[0.0; 4]; BUTTONS.len()];
        for (i, button) in [84.0, 128.0, 160.0, 118.0, 92.0, 116.0]
            .into_iter()
            .enumerate()
            .rev()
        {
            let button_w = button * unit;
            buttons[i] = [right - button_w, row, button_w, 34.0 * unit];
            right -= button_w + 9.0 * unit;
        }
        let strip = [
            plate[0] + pad,
            row + 54.0 * unit,
            w - 2.0 * pad,
            46.0 * unit,
        ];
        BarLayout {
            unit,
            plate,
            strip,
            buttons,
            times_y: strip[1] + strip[3] + 8.0 * unit,
        }
    }

    pub(crate) fn part_at(&self, at: Vec2) -> Option<PracticePart> {
        let inside =
            |[x, y, w, h]: [f32; 4]| at.x >= x && at.x < x + w && at.y >= y && at.y < y + h;
        // The strip takes the pointer a little above and below its bars.
        let [x, y, w, h] = self.strip;
        let room = 10.0 * self.unit;
        if inside([x, y - room, w, h + 2.0 * room]) {
            return Some(PracticePart::Strip);
        }
        (0..BUTTONS.len())
            .find(|i| inside(self.buttons[*i]))
            .map(|i| BUTTONS[i])
    }

    fn holds(&self, at: Vec2) -> bool {
        let [x, y, w, h] = self.plate;
        at.x >= x && at.x < x + w && at.y >= y && at.y < y + h
    }
}

/// The practice as the draw side shows it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PracticeState {
    pub on: bool,
    /// Whether it was used: the attempt is practice.
    pub used: bool,
    /// Times the play's own rate.
    pub speed: f64,
    /// The marked part, and whether it repeats.
    pub part: Option<(f64, f64)>,
    pub looping: bool,
    /// The first and last time of the bar.
    pub range: (f64, f64),
    /// The bar shows: while its key is held, as McOsu's.
    pub open: bool,
    pub hover: Option<PracticePart>,
    /// Where the pointer drags the place of the play to.
    pub scrub: Option<f64>,
    /// Since when `open` is what it is, engine time.
    pub open_since_ns: u64,
    pub metronome: crate::metronome::MetronomeState,
}

/// A press on the strip that is still down.
#[derive(Debug, Clone, Copy)]
enum Drag {
    /// The left button, down at this place of the window: goes somewhere.
    Scrub(f32),
    /// The right button, down at this place: marks a part once it is dragged.
    Mark { from: f32, moved: bool },
}

/// The update side.
#[derive(Debug, Clone, Copy)]
pub struct Practice {
    state: PracticeState,
    /// Where the last seek went: what a retry and the end of the beatmap go back to.
    from: f64,
    drag: Option<Drag>,
    /// The practice key is held.
    key: bool,
    /// The bar shows until then without the key.
    until_ns: u64,
    /// The modifiers held, a bit each from [`MODIFIERS`].
    held: u8,
}

impl Practice {
    /// The bar of a beatmap whose objects last over `range`, away and not used yet.
    pub fn new(range: (f64, f64), now_ns: u64) -> Practice {
        Practice {
            state: PracticeState {
                on: true,
                speed: 1.0,
                range,
                open_since_ns: now_ns,
                ..PracticeState::default()
            },
            from: range.0,
            drag: None,
            key: false,
            until_ns: 0,
            held: 0,
        }
    }

    /// Whether the attempt is practice: the player went somewhere, or changed its speed.
    pub fn is_used(&self) -> bool {
        self.state.used
    }

    /// The attempt is practice from here on, from `from`.
    pub fn begin(&mut self, from: f64) {
        self.state.used = true;
        self.went(from);
    }

    /// The practice key goes down or up: the bar shows while it is held.
    pub fn hold(&mut self, down: bool) {
        self.key = down;
        if !down {
            self.until_ns = 0;
        }
    }

    /// Shows the bar for a moment from `now_ns` on, without the key.
    pub fn flash(&mut self, now_ns: u64) {
        self.until_ns = now_ns.saturating_add(STAY_NS);
    }

    fn is_on_bar(&self, at: Option<Vec2>, size: [f32; 2]) -> bool {
        self.state.open && at.is_some_and(|at| BarLayout::new(size[0], size[1]).holds(at))
    }

    pub fn state(&self) -> PracticeState {
        self.state
    }

    /// Where a retry goes: the marked part while it repeats, else where the player went last.
    pub fn from(&self) -> f64 {
        match self.state.part {
            Some((start, _)) if self.state.looping => start - LOOP_LEAD_MS,
            _ => self.from,
        }
    }

    /// Notes that the play goes to `time`.
    pub fn went(&mut self, time: f64) {
        let (first, last) = self.state.range;
        self.from = time.min((last - END_BACK_MS).max(first));
    }

    /// Follows the modifiers through every event, whoever takes it.
    pub fn follow_modifiers(&mut self, event: &InputEvent) {
        if let InputKind::Key { scancode, down } = event.kind
            && MODIFIERS.contains(&scancode)
        {
            let bit = 1 << (scancode - MODIFIERS.start());
            self.held = if down {
                self.held | bit
            } else {
                self.held & !bit
            };
        }
    }

    /// Drops a part being marked: the release will not come here.
    pub fn let_go(&mut self) {
        self.drag = None;
        self.state.scrub = None;
    }

    /// Whether the play at `time` has to go back: past the marked part, or past the end.
    pub fn is_over(&self, time: f64) -> bool {
        let end = self.state.range.1 + END_MS;
        match self.state.part {
            Some((start, to)) if self.state.looping && self.from() < to => {
                // Gone out of the part by a seek ahead: it repeats once the player is back.
                time >= to && time < to + (to - start).max(END_MS) || time >= end
            }
            _ => time >= end,
        }
    }

    /// The bar is open while its key is held or a drag on it goes on, for a moment after a
    /// key of the practice, in the pause of a practice (`standing`) and while something of it
    /// is open (`busy`); not outside of the play itself (`playing`). `at` is the pointer.
    pub fn follow(
        &mut self,
        at: Option<Vec2>,
        size: [f32; 2],
        playing: bool,
        standing: bool,
        busy: bool,
        now_ns: u64,
    ) {
        let layout = BarLayout::new(size[0], size[1]);
        if now_ns < self.until_ns && self.is_on_bar(at, size) {
            self.flash(now_ns);
        }
        let open = playing
            && (self.key
                || busy
                || self.drag.is_some()
                || now_ns < self.until_ns
                || standing && self.state.used);
        if open != self.state.open {
            self.state.open = open;
            self.state.open_since_ns = now_ns;
        }
        self.state.hover = at.filter(|_| open).and_then(|at| layout.part_at(at));
    }

    fn time_at(&self, layout: &BarLayout, x: f32) -> f64 {
        let [left, _, width, _] = layout.strip;
        let t = ((x - left) / width.max(1.0)).clamp(0.0, 1.0);
        let (first, last) = self.state.range;
        first + (last - first) * f64::from(t)
    }

    fn mark(&mut self, a: f64, b: f64) {
        let (from, to) = (a.min(b), a.max(b));
        self.state.part = (to - from >= MIN_LOOP_MS).then_some((from, to));
        self.state.looping = self.state.part.is_some();
        // A repeated part goes back sooner or later.
        self.state.used |= self.state.looping;
    }

    fn change_speed(&mut self, steps: f64) -> PracticeAction {
        let speed = ((self.state.speed / SPEED_STEP).round() + steps) * SPEED_STEP;
        self.state.speed = speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1);
        PracticeAction::Speed(self.state.speed)
    }

    /// Takes `event` with the play at `time` and the pointer at `at`: whether it is the
    /// practice's (the play must not see it), and what it asks for.
    pub fn on_event(
        &mut self,
        event: &InputEvent,
        at: Option<Vec2>,
        size: [f32; 2],
        time: f64,
    ) -> (bool, Option<PracticeAction>) {
        // Put away and never used, it is not there.
        if !self.state.open && !self.state.used {
            return (false, None);
        }
        let layout = BarLayout::new(size[0], size[1]);
        match event.kind {
            // Alt with the arrows picks a volume, Ctrl and Shift with them a skin.
            InputKind::Key { .. } | InputKind::KeyRepeat { .. } if self.held & !SHIFTS != 0 => {
                (false, None)
            }
            // Held, only the keys that go step by step repeat.
            InputKind::KeyRepeat {
                scancode: LEFT_BRACKET | RIGHT_BRACKET | BACKSLASH,
            } => (true, None),
            InputKind::Key {
                scancode,
                down: true,
            }
            | InputKind::KeyRepeat { scancode } => {
                let action = match scancode {
                    LEFT => Some(PracticeAction::Seek(time - STEP_MS)),
                    RIGHT => Some(PracticeAction::Seek(time + STEP_MS)),
                    PAGE_UP => Some(self.change_speed(1.0)),
                    PAGE_DOWN => Some(self.change_speed(-1.0)),
                    LEFT_BRACKET => {
                        let to = self.state.part.map_or(self.state.range.1, |(_, to)| to);
                        self.mark(time, to.max(time));
                        None
                    }
                    RIGHT_BRACKET => {
                        let from = self.state.part.map_or(self.state.range.0, |(from, _)| from);
                        self.mark(from.min(time), time);
                        None
                    }
                    BACKSLASH => {
                        self.state.looping = !self.state.looping && self.state.part.is_some();
                        None
                    }
                    _ => return (false, None),
                };
                // To show where the key went.
                self.flash(event.time_ns);
                (true, action)
            }
            InputKind::MouseMove { x, .. } => {
                match self.drag {
                    Some(Drag::Mark { from, moved })
                        if moved || (x - from).abs() > DRAG * layout.unit =>
                    {
                        self.drag = Some(Drag::Mark { from, moved: true });
                        let (a, b) = (self.time_at(&layout, from), self.time_at(&layout, x));
                        self.mark(a, b);
                    }
                    Some(Drag::Scrub(from))
                        if self.state.scrub.is_some() || (x - from).abs() > DRAG * layout.unit =>
                    {
                        self.state.scrub = Some(self.time_at(&layout, x));
                    }
                    _ => {}
                }
                (false, None)
            }
            InputKind::MouseButton {
                button,
                down: false,
            } => match (self.drag, button) {
                (Some(Drag::Scrub(_)), MouseButton::Left) => {
                    self.drag = None;
                    // A click went there as it went down.
                    (true, self.state.scrub.take().map(PracticeAction::Seek))
                }
                (Some(Drag::Mark { moved, .. }), MouseButton::Right) => {
                    self.drag = None;
                    let part = self.state.part.filter(|_| moved);
                    (true, part.map(|_| PracticeAction::Seek(self.from())))
                }
                _ => (false, None),
            },
            InputKind::MouseButton {
                button: button @ (MouseButton::Left | MouseButton::Right),
                down: true,
            } if self.state.open => {
                let Some(at) = at.filter(|at| layout.holds(*at)) else {
                    return (false, None);
                };
                // One button at a time: the other does nothing until the first is up.
                if self.drag.is_some() {
                    return (true, None);
                }
                if button == MouseButton::Right {
                    if layout.part_at(at) == Some(PracticePart::Strip) {
                        self.drag = Some(Drag::Mark {
                            from: at.x,
                            moved: false,
                        });
                    }
                    return (true, None);
                }
                let action = match layout.part_at(at) {
                    Some(PracticePart::Strip) => {
                        let to = self.time_at(&layout, at.x);
                        self.drag = Some(Drag::Scrub(at.x));
                        Some(PracticeAction::Seek(to))
                    }
                    Some(PracticePart::Back) => Some(PracticeAction::Seek(time - STEP_MS)),
                    Some(PracticePart::Loop) => {
                        // Without a part marked it is the last few seconds.
                        if self.state.part.is_none() {
                            self.mark(time - STEP_MS, time);
                        } else {
                            self.state.looping = !self.state.looping;
                        }
                        self.state
                            .looping
                            .then(|| PracticeAction::Seek(self.from()))
                    }
                    Some(PracticePart::Speed) => {
                        // Round the slower speeds, where practice is.
                        let next = match self.state.speed {
                            s if s > 0.95 => 0.75,
                            s if s > 0.7 => 0.5,
                            _ => 1.0,
                        };
                        self.state.speed = next;
                        Some(PracticeAction::Speed(next))
                    }
                    Some(PracticePart::Metronome) => Some(PracticeAction::Metronome),
                    Some(PracticePart::End) => Some(PracticeAction::End),
                    // Never used, there is nothing to reset, and the attempt stays one.
                    Some(PracticePart::Reset) if !self.state.used => None,
                    Some(PracticePart::Reset) => {
                        self.state.part = None;
                        self.state.looping = false;
                        self.state.speed = 1.0;
                        Some(PracticeAction::Speed(1.0))
                    }
                    None => None,
                };
                (true, action)
            }
            InputKind::MouseWheel { y, .. }
                if y != 0.0 && self.state.hover == Some(PracticePart::Speed) =>
            {
                (true, Some(self.change_speed(f64::from(y.signum()))))
            }
            _ => (false, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [1920.0, 1080.0];

    fn practice() -> Practice {
        let mut p = Practice::new((1_000.0, 61_000.0), 0);
        p.begin(20_000.0);
        p.hold(true);
        p.follow(None, SIZE, true, false, false, 0);
        p
    }

    fn event(kind: InputKind) -> InputEvent {
        InputEvent { time_ns: 0, kind }
    }

    fn key(scancode: u16) -> InputEvent {
        event(InputKind::Key {
            scancode,
            down: true,
        })
    }

    fn button(down: bool) -> InputEvent {
        event(InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        })
    }

    fn right(down: bool) -> InputEvent {
        event(InputKind::MouseButton {
            button: MouseButton::Right,
            down,
        })
    }

    fn moved(x: f32) -> InputEvent {
        event(InputKind::MouseMove { x, y: 0.0 })
    }

    #[test]
    fn the_bar_stays_in_the_window_and_its_parts_apart() {
        for (w, h) in [
            (1920.0, 1080.0),
            (1280.0, 720.0),
            (1024.0, 768.0),
            (800.0, 900.0),
        ] {
            let l = BarLayout::new(w, h);
            let [x, y, pw, ph] = l.plate;
            assert!(x >= 0.0 && x + pw <= w && y + ph <= h, "{w}x{h}");
            for pair in l.buttons.windows(2) {
                assert!(pair[0][0] + pair[0][2] < pair[1][0]);
            }
            assert!(l.buttons[0][0] > x);
            assert!(l.buttons[0][1] + l.buttons[0][3] < l.strip[1]);
            assert!(l.times_y < y + ph);
        }
    }

    #[test]
    fn a_press_goes_there_a_drag_too_and_the_right_button_marks_a_part() {
        let mut p = practice();
        let l = BarLayout::new(SIZE[0], SIZE[1]);
        let on_strip = |t: f32| Vec2::new(l.strip[0] + l.strip[2] * t, l.strip[1] + 5.0);
        // Put away, the bar takes nothing: the press is the play's.
        p.hold(false);
        p.follow(None, SIZE, true, false, false, 0);
        let (taken, _) = p.on_event(&button(true), Some(on_strip(0.5)), SIZE, 0.0);
        assert!(!taken);
        p.hold(true);
        p.follow(Some(on_strip(0.5)), SIZE, true, false, false, 1);
        assert_eq!(p.state().hover, Some(PracticePart::Strip));
        let (taken, action) = p.on_event(&button(true), Some(on_strip(0.5)), SIZE, 0.0);
        assert!(taken);
        let Some(PracticeAction::Seek(to)) = action else {
            panic!("{action:?}");
        };
        assert!((to - 31_000.0).abs() < 50.0, "{to}");
        // Let go where it was, that is all; dragged, it goes where it is let go.
        assert_eq!(p.on_event(&button(false), None, SIZE, 0.0), (true, None));
        p.on_event(&button(true), Some(on_strip(0.5)), SIZE, 0.0);
        p.on_event(&moved(on_strip(0.75).x), None, SIZE, 0.0);
        assert!((p.state().scrub.unwrap() - 46_000.0).abs() < 50.0);
        let (_, action) = p.on_event(&button(false), None, SIZE, 0.0);
        let Some(PracticeAction::Seek(to)) = action else {
            panic!("{action:?}");
        };
        assert!((to - 46_000.0).abs() < 50.0 && p.state().scrub.is_none());
        assert_eq!(p.state().part, None);
        // The other button during a drag does nothing, and nothing of it stays.
        p.on_event(&button(true), Some(on_strip(0.5)), SIZE, 0.0);
        p.on_event(&moved(on_strip(0.75).x), None, SIZE, 0.0);
        assert_eq!(
            p.on_event(&right(true), Some(on_strip(0.2)), SIZE, 0.0),
            (true, None)
        );
        assert_eq!(p.on_event(&right(false), None, SIZE, 0.0), (false, None));
        p.on_event(&button(false), None, SIZE, 0.0);
        p.on_event(&button(true), Some(on_strip(0.1)), SIZE, 0.0);
        assert_eq!(p.on_event(&button(false), None, SIZE, 0.0), (true, None));
        // The right button clicked without a drag marks nothing.
        p.on_event(&right(true), Some(on_strip(0.5)), SIZE, 0.0);
        p.on_event(&moved(on_strip(0.5).x + 1.0), None, SIZE, 0.0);
        assert_eq!(p.on_event(&right(false), None, SIZE, 0.0), (true, None));
        assert_eq!(p.state().part, None);
        // The right button and a drag.
        p.on_event(&right(true), Some(on_strip(0.5)), SIZE, 0.0);
        p.on_event(&moved(on_strip(0.25).x), None, SIZE, 0.0);
        // The key let go meanwhile, the drag goes on.
        p.hold(false);
        p.follow(None, SIZE, true, false, false, 2);
        assert!(p.state().open);
        let (taken, action) = p.on_event(&right(false), None, SIZE, 0.0);
        assert!(taken);
        let (from, to) = p.state().part.unwrap();
        assert!((from - 16_000.0).abs() < 50.0 && (to - 31_000.0).abs() < 50.0);
        assert_eq!(action, Some(PracticeAction::Seek(from - LOOP_LEAD_MS)));
    }

    #[test]
    fn a_marked_part_repeats_and_the_end_goes_back() {
        let mut p = practice();
        assert!(!p.is_over(61_500.0) && p.is_over(62_000.0));
        assert_eq!(p.from(), 20_000.0);
        p.on_event(&key(LEFT_BRACKET), None, SIZE, 10_000.0);
        p.on_event(&key(RIGHT_BRACKET), None, SIZE, 15_000.0);
        assert_eq!(p.state().part, Some((10_000.0, 15_000.0)));
        assert!(!p.is_over(14_999.0) && p.is_over(15_000.0));
        // A seek far past the part plays on from there.
        assert!(!p.is_over(40_000.0));
        assert_eq!(p.from(), 10_000.0 - LOOP_LEAD_MS);
        p.on_event(&key(BACKSLASH), None, SIZE, 12_000.0);
        assert!(!p.is_over(15_000.0));
        // Held, the key does not turn it on and off over and over.
        let held = event(InputKind::KeyRepeat {
            scancode: BACKSLASH,
        });
        assert_eq!(p.on_event(&held, None, SIZE, 12_000.0), (true, None));
        assert!(!p.state().looping);
        // Too short a part is none.
        p.on_event(&key(RIGHT_BRACKET), None, SIZE, 10_100.0);
        assert_eq!(p.state().part, None);
    }

    #[test]
    fn the_end_goes_back_to_before_the_last_notes() {
        let mut p = practice();
        p.went(60_900.0);
        assert_eq!(p.from(), 56_000.0);
        // A beatmap shorter than that starts over.
        let mut p = Practice::new((1_000.0, 3_000.0), 0);
        p.begin(2_500.0);
        assert_eq!(p.from(), 1_000.0);
        p.went(500.0);
        assert_eq!(p.from(), 500.0);
    }

    #[test]
    fn the_keys_with_a_modifier_are_not_the_practices() {
        let mut p = practice();
        // Alt, Ctrl and Super, left and right.
        for modifier in [224, 226, 227, 228, 230, 231] {
            p.follow_modifiers(&key(modifier));
            assert_eq!(p.on_event(&key(RIGHT), None, SIZE, 0.0), (false, None));
            p.follow_modifiers(&event(InputKind::Key {
                scancode: modifier,
                down: false,
            }));
            assert!(p.on_event(&key(RIGHT), None, SIZE, 0.0).0);
        }
    }

    #[test]
    fn a_part_let_go_is_not_marked_on() {
        let mut p = practice();
        let l = BarLayout::new(SIZE[0], SIZE[1]);
        let at = Vec2::new(l.strip[0] + l.strip[2] * 0.5, l.strip[1] + 5.0);
        p.hold(true);
        p.follow(Some(at), SIZE, true, false, false, 1);
        p.on_event(&right(true), Some(at), SIZE, 0.0);
        p.let_go();
        p.on_event(&moved(l.strip[0]), None, SIZE, 0.0);
        assert_eq!(p.state().part, None);
        assert!(!p.on_event(&right(false), None, SIZE, 0.0).0);
    }

    #[test]
    fn the_speed_keeps_to_its_range_and_steps() {
        let mut p = practice();
        for _ in 0..60 {
            p.on_event(&key(PAGE_DOWN), None, SIZE, 0.0);
        }
        assert_eq!(p.state().speed, SPEED_RANGE.0);
        let (_, action) = p.on_event(&key(PAGE_UP), None, SIZE, 0.0);
        let Some(PracticeAction::Speed(speed)) = action else {
            panic!("{action:?}");
        };
        assert!((speed - 0.3).abs() < 1e-9);
    }

    #[test]
    fn the_bar_shows_while_its_key_is_held() {
        let away = Some(Vec2::new(900.0, 100.0));
        let on = Some(Vec2::new(900.0, 1_000.0));
        let mut p = Practice::new((1_000.0, 61_000.0), 0);
        // At the bottom of the window it does not come by itself, nor in the pause.
        p.follow(on, SIZE, true, false, false, 1);
        p.follow(away, SIZE, true, true, false, 2);
        assert!(!p.state().open);
        p.hold(true);
        p.follow(away, SIZE, true, false, false, 3);
        assert!(p.state().open && p.state().open_since_ns == 3);
        p.follow(away, SIZE, true, false, false, 60 * STAY_NS);
        assert!(p.state().open);
        // Not over a fail or the results.
        p.follow(away, SIZE, false, false, false, 60 * STAY_NS);
        assert!(!p.state().open);
        p.hold(false);
        p.follow(on, SIZE, true, false, false, 61 * STAY_NS);
        assert!(!p.state().open);
        // In the pause of a practice it shows without the key.
        p.begin(5_000.0);
        p.follow(away, SIZE, true, true, false, 62 * STAY_NS);
        assert!(p.state().open);
        // For a moment after a start or a key, longer with the pointer on it.
        p.flash(70 * STAY_NS);
        p.follow(away, SIZE, true, false, false, 71 * STAY_NS - 1);
        assert!(p.state().open);
        p.follow(on, SIZE, true, false, false, 71 * STAY_NS - 1);
        p.follow(away, SIZE, true, false, false, 71 * STAY_NS + 1);
        assert!(p.state().open);
        p.follow(away, SIZE, true, false, false, 72 * STAY_NS);
        assert!(!p.state().open);
    }

    #[test]
    fn only_using_the_bar_makes_the_attempt_practice() {
        let mut p = Practice::new((1_000.0, 61_000.0), 0);
        p.hold(true);
        p.follow(None, SIZE, true, false, false, 0);
        let l = BarLayout::new(SIZE[0], SIZE[1]);
        // The plate beside its parts takes the press and does nothing.
        let plate = Vec2::new(l.plate[0] + 5.0, l.plate[1] + 5.0);
        assert_eq!(
            p.on_event(&button(true), Some(plate), SIZE, 0.0),
            (true, None)
        );
        assert!(!p.is_used());
        let [x, y, w, h] = l.buttons[4];
        let reset = Vec2::new(x + w / 2.0, y + h / 2.0);
        assert_eq!(
            p.on_event(&button(true), Some(reset), SIZE, 0.0),
            (true, None)
        );
        let [x, y, w, h] = l.buttons[5];
        let end = Vec2::new(x + w / 2.0, y + h / 2.0);
        assert_eq!(
            p.on_event(&button(true), Some(end), SIZE, 0.0),
            (true, Some(PracticeAction::End))
        );
        // A part marked by the keys repeats: that is practice.
        p.on_event(&key(LEFT_BRACKET), None, SIZE, 5_000.0);
        assert!(p.is_used());
        // Put away unused, its keys are the player's.
        let mut p = Practice::new((1_000.0, 61_000.0), 0);
        assert_eq!(p.on_event(&key(RIGHT), None, SIZE, 0.0), (false, None));
    }
}
