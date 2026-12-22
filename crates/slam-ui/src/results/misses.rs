//! The miss browser of the results screen B (#461, ADR-0248, `results-misses.png`): the
//! detailed misses of a play, why each one was a miss, the frame of the playfield around
//! it and the window's update-side state.

use crate::menu::Rect;
use crate::theme::Theme;

use super::preview::{self, Playback, PreviewSource};
use crate::anim::{Towards, ease_out_quad, ease_out_quint};

/// What was missed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissKind {
    Circle,
    SliderHead,
    /// A slider's tick or repeat.
    SliderTick,
    /// A slider's end.
    SliderEnd,
    Spinner,
}

/// A recorded cursor sample around a miss (ADR-0247).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorPoint {
    /// Gameplay ms.
    pub time: f64,
    /// osu! playfield pixels.
    pub position: [f32; 2],
    /// A button is held.
    pub held: bool,
    /// A button went down on this sample.
    pub pressed: bool,
}

/// A hit object drawn in a miss's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameObject {
    /// Gameplay ms of its start.
    pub time: f64,
    /// osu! playfield pixels, stacked.
    pub position: [f32; 2],
    pub radius: f32,
    /// Its number in its combo, from 1.
    pub number: u32,
    pub spinner: bool,
}

/// One detailed miss of a play.
#[derive(Clone, Debug, PartialEq)]
pub struct MissEntry {
    pub kind: MissKind,
    /// The object's index in the beatmap.
    pub object: u32,
    /// When it should have been hit (gameplay ms).
    pub target_ms: f64,
    /// When it was judged a miss.
    pub judgement_ms: f64,
    pub position: [f32; 2],
    pub radius: f32,
    /// The judgement against the target, for circles and slider heads.
    pub offset: Option<f64>,
    /// The cursor around the target; empty when it was not recorded.
    pub trajectory: Vec<CursorPoint>,
    /// The objects of the frame ([`frame_objects`]): the missed one and its neighbours.
    /// Empty when the beatmap could not be read: then the frame draws the miss alone.
    pub neighbours: Vec<FrameObject>,
}

/// Why an object was missed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissReason {
    /// No button went down near the circle.
    NoPress,
    TooEarly,
    TooLate,
    /// Pressed in time with the cursor off the circle.
    OffCircle,
    /// Pressed in time on the circle, but an earlier object still waited for its hit.
    Locked,
    SliderBreak,
    SliderEnd,
    Spinner,
}

impl MissReason {
    pub const COUNT: usize = 8;
    pub const ALL: [MissReason; MissReason::COUNT] = [
        MissReason::NoPress,
        MissReason::TooEarly,
        MissReason::TooLate,
        MissReason::OffCircle,
        MissReason::Locked,
        MissReason::SliderBreak,
        MissReason::SliderEnd,
        MissReason::Spinner,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// What the browser says of a miss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissFacts {
    pub reason: MissReason,
    /// The press against the target, ms.
    pub press_offset: Option<f64>,
    /// The press's place, playfield pixels.
    pub press_at: Option<[f32; 2]>,
    /// The cursor's distance from the object's centre at the press (else at the target),
    /// in radii.
    pub distance: Option<f32>,
}

/// How long after the target a late press still counts as aimed at it.
const LATE_REACH: f64 = 400.0;

/// The cursor at `time`: interpolated between the samples about it.
pub fn cursor_at(trajectory: &[CursorPoint], time: f64) -> Option<[f32; 2]> {
    let after = trajectory.partition_point(|p| p.time <= time);
    match (
        after.checked_sub(1).map(|i| trajectory[i]),
        trajectory.get(after),
    ) {
        (Some(a), Some(b)) if b.time > a.time => {
            let t = ((time - a.time) / (b.time - a.time)) as f32;
            Some([
                a.position[0] + (b.position[0] - a.position[0]) * t,
                a.position[1] + (b.position[1] - a.position[1]) * t,
            ])
        }
        (Some(a), _) => Some(a.position),
        (None, Some(b)) => Some(b.position),
        (None, None) => None,
    }
}

fn distance(a: [f32; 2], b: [f32; 2], radius: f32) -> Option<f32> {
    (radius > 0.0).then(|| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() / radius)
}

/// Why `miss` was a miss, `meh` being the 50's half-window (ms).
pub fn facts(miss: &MissEntry, meh: f64) -> MissFacts {
    let at_target = || {
        cursor_at(&miss.trajectory, miss.target_ms)
            .and_then(|c| distance(c, miss.position, miss.radius))
    };
    let simple = |reason| MissFacts {
        reason,
        press_offset: None,
        press_at: None,
        distance: at_target(),
    };
    match miss.kind {
        MissKind::SliderTick => return simple(MissReason::SliderBreak),
        MissKind::SliderEnd => return simple(MissReason::SliderEnd),
        MissKind::Spinner => return simple(MissReason::Spinner),
        MissKind::Circle | MissKind::SliderHead => {}
    }
    let press = |p: &CursorPoint| MissFacts {
        reason: MissReason::NoPress,
        press_offset: Some(p.time - miss.target_ms),
        press_at: Some(p.position),
        distance: distance(p.position, miss.position, miss.radius),
    };
    // Judged at a press before the 50's window: too early.
    if let Some(offset) = miss.offset
        && offset < -meh
    {
        let at = miss
            .trajectory
            .iter()
            .rev()
            .find(|p| p.pressed && p.time <= miss.judgement_ms + 0.5);
        return MissFacts {
            reason: MissReason::TooEarly,
            press_offset: Some(offset),
            press_at: at.map(|p| p.position),
            distance: at.and_then(|p| distance(p.position, miss.position, miss.radius)),
        };
    }
    // A timeout: a press in the window that did not hit, else the first one after it.
    let window = miss.target_ms - meh..=miss.target_ms + meh;
    if let Some(p) = miss
        .trajectory
        .iter()
        .find(|p| p.pressed && window.contains(&p.time))
    {
        let mut facts = press(p);
        facts.reason = if facts.distance.is_some_and(|d| d <= 1.0) {
            MissReason::Locked
        } else {
            MissReason::OffCircle
        };
        return facts;
    }
    if let Some(p) = miss.trajectory.iter().find(|p| {
        p.pressed && p.time > miss.target_ms + meh && p.time <= miss.target_ms + LATE_REACH
    }) {
        let mut facts = press(p);
        facts.reason = MissReason::TooLate;
        return facts;
    }
    simple(MissReason::NoPress)
}

/// How long before the press (or the target) the frame's cursor line starts.
pub const TRAIL_MS: f64 = 300.0;

/// The objects a miss's frame draws (ADR-0248): the missed one, the one before it and the
/// one after it while they are on screen around the target, no further than `preempt`
/// (ms) from it. `objects` are the beatmap's in time order; `missed` indexes them.
pub fn frame_objects(objects: &[FrameObject], missed: usize, preempt: f64) -> Vec<FrameObject> {
    let Some(target) = objects.get(missed) else {
        return Vec::new();
    };
    let mut frame = Vec::with_capacity(3);
    if let Some(before) = missed.checked_sub(1).and_then(|i| objects.get(i))
        && target.time - before.time <= preempt
    {
        frame.push(*before);
    }
    frame.push(*target);
    if let Some(after) = objects.get(missed + 1)
        && after.time - target.time <= preempt
    {
        frame.push(*after);
    }
    frame
}

/// Which misses the browser lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MissFilter {
    #[default]
    All,
    Circles,
    Sliders,
    Spinners,
}

impl MissFilter {
    pub const COUNT: usize = 4;
    pub const ALL: [MissFilter; MissFilter::COUNT] = [
        MissFilter::All,
        MissFilter::Circles,
        MissFilter::Sliders,
        MissFilter::Spinners,
    ];

    pub fn keeps(self, kind: MissKind) -> bool {
        match self {
            MissFilter::All => true,
            MissFilter::Circles => matches!(kind, MissKind::Circle | MissKind::SliderHead),
            MissFilter::Sliders => matches!(kind, MissKind::SliderTick | MissKind::SliderEnd),
            MissFilter::Spinners => kind == MissKind::Spinner,
        }
    }

    /// The next filter of the button.
    pub fn next(self) -> MissFilter {
        MissFilter::ALL[(self as usize + 1) % MissFilter::COUNT]
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// What the browser understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrowserInput {
    Previous,
    Next,
    Close,
    NextFilter,
    /// Scrolls the list by `delta` rows.
    Scroll(f32),
    PointerPress {
        x: f32,
        y: f32,
    },
    PointerMove {
        x: f32,
        y: f32,
    },
    PointerRelease,
    /// Space: plays or pauses the preview (ADR-0249).
    Toggle,
    /// Left (`forward: false`) or Right: moves the preview a little and stops it.
    Nudge {
        forward: bool,
    },
}

/// The browser's controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserControl {
    Filter = 0,
    Previous = 1,
    Next = 2,
    Close = 3,
    WatchFrom = 4,
    /// The preview's play and pause (ADR-0249).
    PlayPause = 5,
    /// The preview's speed slider.
    Speed = 6,
    /// The zoom's chip in the frame's corner: a press shows the whole playfield again.
    Zoom = 7,
}

impl BrowserControl {
    pub const COUNT: usize = 8;
    pub const ALL: [BrowserControl; BrowserControl::COUNT] = [
        BrowserControl::Filter,
        BrowserControl::Previous,
        BrowserControl::Next,
        BrowserControl::Close,
        BrowserControl::WatchFrom,
        BrowserControl::PlayPause,
        BrowserControl::Speed,
        BrowserControl::Zoom,
    ];
}

/// What the pointer drags in the browser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// The speed slider.
    Speed,
    /// The zoomed picture, from where the press was with the middle it had.
    Pan { from: [f32; 2], centre: [f32; 2] },
}

/// Rows the list shows at once at most.
pub const LIST_ROWS: usize = 12;

/// Where the window's parts go (`results-misses.png`, 1920×1080 at [`super::board::mockup_scale`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserLayout {
    pub scale: f32,
    pub window: Rect,
    pub header: Rect,
    pub list: Rect,
    pub row_height: f32,
    pub controls: [Rect; BrowserControl::COUNT],
    pub field: Rect,
    /// The preview's bar under the frame: its scrub line (ADR-0249).
    pub scrub: Rect,
    pub facts: [Rect; 4],
    pub why: Rect,
    pub timing: Rect,
    pub timeline: Rect,
}

impl BrowserLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> BrowserLayout {
        let s = super::board::mockup_scale(width, height, theme);
        let w = (1460.0 * s).min(width - 40.0 * s);
        // Under the top bar when it stays over the screen (ADR-0249).
        let band = super::board::toolbar_band(height, theme);
        let h = (860.0 * s).min(height - band - 40.0 * s);
        let window = Rect {
            x: (width - w) / 2.0,
            y: band + (height - band - h) / 2.0,
            width: w,
            height: h,
        };
        let header = Rect {
            height: 64.0 * s,
            ..window
        };
        let list_w = (400.0 * s).min(w * 0.3);
        let list = Rect {
            x: window.x,
            y: window.y + header.height,
            width: list_w,
            height: h - header.height,
        };
        let row_height = 64.0 * s;
        let icon = 36.0 * s;
        let mid = header.y + (header.height - icon) / 2.0;
        let right = window.x + w - 22.0 * s;
        let square = |from_right: f32| Rect {
            x: right - from_right,
            y: mid,
            width: icon,
            height: icon,
        };
        let close = square(icon);
        let next = square(2.0 * icon + 8.0 * s);
        let previous = square(3.0 * icon + 16.0 * s);
        let filter = Rect {
            x: previous.x - 8.0 * s - 150.0 * s,
            y: mid,
            width: 150.0 * s,
            height: icon,
        };
        let pane_x = list.x + list_w + 24.0 * s;
        let pane_w = window.x + w - 24.0 * s - pane_x;
        let mut y = list.y + 20.0 * s;
        let field_h = (424.0 * s).min(h * 0.5);
        let field = Rect {
            x: pane_x,
            y,
            width: pane_w,
            height: field_h,
        };
        y += field_h + 10.0 * s;
        // The preview's bar: play, the speed slider with its number, the scrub line and
        // its time.
        let bar_h = 36.0 * s;
        let play = Rect {
            x: pane_x,
            y,
            width: bar_h,
            height: bar_h,
        };
        let speed = Rect {
            x: play.x + bar_h + 14.0 * s,
            y,
            width: 150.0 * s,
            height: bar_h,
        };
        let scrub_x = speed.x + speed.width + 86.0 * s;
        let scrub = Rect {
            x: scrub_x,
            y,
            width: (pane_x + pane_w - 96.0 * s - scrub_x).max(0.0),
            height: bar_h,
        };
        y += bar_h + 12.0 * s;
        let fact_gap = 10.0 * s;
        let fact_w = (pane_w - 3.0 * fact_gap) / 4.0;
        let facts = std::array::from_fn(|i| Rect {
            x: pane_x + i as f32 * (fact_w + fact_gap),
            y,
            width: fact_w,
            height: 58.0 * s,
        });
        y += 58.0 * s + 12.0 * s;
        let why = Rect {
            x: pane_x,
            y,
            width: pane_w,
            height: 40.0 * s,
        };
        y += 40.0 * s + 14.0 * s;
        let timing = Rect {
            x: pane_x + pane_w * 0.08,
            y,
            width: pane_w * 0.84,
            height: 54.0 * s,
        };
        let bottom = window.y + h - 18.0 * s - 42.0 * s;
        let watch = Rect {
            x: pane_x + pane_w - 232.0 * s,
            y: bottom,
            width: 232.0 * s,
            height: 42.0 * s,
        };
        let timeline = Rect {
            x: pane_x,
            y: bottom + 4.0 * s,
            width: watch.x - 10.0 * s - pane_x,
            height: 34.0 * s,
        };
        let mut controls = [Rect::default(); BrowserControl::COUNT];
        controls[BrowserControl::Filter as usize] = filter;
        controls[BrowserControl::Previous as usize] = previous;
        controls[BrowserControl::Next as usize] = next;
        controls[BrowserControl::Close as usize] = close;
        controls[BrowserControl::WatchFrom as usize] = watch;
        controls[BrowserControl::PlayPause as usize] = play;
        controls[BrowserControl::Speed as usize] = speed;
        controls[BrowserControl::Zoom as usize] = Rect {
            x: field.x + field.width - 14.0 * s - 72.0 * s,
            y: field.y + 12.0 * s,
            width: 72.0 * s,
            height: 26.0 * s,
        };
        BrowserLayout {
            scale: s,
            window,
            header,
            list,
            row_height,
            controls,
            field,
            scrub,
            facts,
            why,
            timing,
            timeline,
        }
    }

    pub fn control(&self, control: BrowserControl) -> Rect {
        self.controls[control as usize]
    }

    /// The list row under the pointer, counted from the top of the scrolled list.
    pub fn row_at(&self, x: f32, y: f32, scroll: f32) -> Option<usize> {
        if !self.list.contains(x, y) {
            return None;
        }
        let pad = 10.0 * self.scale;
        let at = (y - self.list.y - pad) / self.row_height + scroll;
        (at >= 0.0).then_some(at as usize)
    }
}

/// What the browser asks of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserAction {
    Closed,
    /// "Watch from here" while replays cannot be watched yet (ADR-0248): the screen says why.
    WatchUnavailable,
}

/// The browser's state on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissBrowser {
    /// The miss shown, an index into the play's detailed misses.
    pub selected: usize,
    pub filter: MissFilter,
    /// The list's first row, in rows.
    pub scroll: f32,
    pub since_ns: u64,
    pub closing_since: Option<u64>,
    pub hovered: Option<BrowserControl>,
    /// Where the shown miss's preview comes from (ADR-0249): the application sets it.
    pub source: PreviewSource,
    pub playback: Playback,
    /// When the shown miss was chosen: its frame fades in from then and the list's
    /// highlight slides from `previous` (ADR-0249).
    pub selected_ns: u64,
    pub previous: usize,
    /// The controls' highlights.
    hover: [Towards; BrowserControl::COUNT],
    /// The list row under the pointer (counted in the listed misses) and since when.
    pub row_hovered: Option<usize>,
    pub row_hover_since: u64,
    /// The list's scroll eases from `scroll_from` to [`MissBrowser::scroll`].
    scroll_from: f32,
    scroll_since: u64,
    /// When the filter last changed: the list fades in.
    pub filter_since: u64,
    /// How close the preview's picture is (ADR-0249).
    pub zoom: preview::Zoom,
    /// Where the pointer is, for the wheel over the picture.
    pub pointer: [f32; 2],
    /// What the pointer drags, while its button is down.
    pub drag: Option<Drag>,
    /// A picture has shown in this browser: the last one stays up while the next miss's
    /// is made (ADR-0249).
    pub still: bool,
}

impl MissBrowser {
    pub fn open(selected: usize, now_ns: u64) -> MissBrowser {
        MissBrowser {
            selected,
            filter: MissFilter::All,
            scroll: 0.0,
            since_ns: now_ns,
            closing_since: None,
            hovered: None,
            source: PreviewSource::Loading,
            playback: Playback::new(now_ns),
            selected_ns: now_ns,
            previous: selected,
            hover: [Towards::default(); BrowserControl::COUNT],
            row_hovered: None,
            row_hover_since: now_ns,
            scroll_from: 0.0,
            scroll_since: now_ns,
            filter_since: 0,
            zoom: preview::Zoom::default(),
            pointer: [-1.0; 2],
            drag: None,
            still: false,
        }
    }

    /// How lit each control is at `now_ns`, over `hover_ns`.
    pub fn hover_amounts(&self, now_ns: u64, hover_ns: u64) -> [f32; BrowserControl::COUNT] {
        self.hover.map(|h| h.at(now_ns, hover_ns, ease_out_quad))
    }

    /// The list's scroll at `now_ns`, in rows, easing over `scroll_ns`.
    pub fn scroll_at(&self, now_ns: u64, scroll_ns: u64) -> f32 {
        let t = ease_out_quint(crate::anim::progress(self.scroll_since, now_ns, scroll_ns));
        self.scroll_from + (self.scroll - self.scroll_from) * t
    }

    fn scroll_to(&mut self, rows: f32, now_ns: u64, motion: &super::ResultsMotion) {
        if rows == self.scroll {
            return;
        }
        self.scroll_from = self.scroll_at(now_ns, motion.scroll_ns);
        self.scroll_since = now_ns;
        self.scroll = rows;
    }

    /// Shows miss `index`: its preview starts over and waits for its picture.
    fn select(&mut self, index: usize, now_ns: u64) {
        if index == self.selected {
            return;
        }
        self.previous = self.selected;
        self.selected = index;
        self.selected_ns = now_ns;
        self.source = PreviewSource::Loading;
        let speed = self.playback.speed;
        self.playback = Playback::new(now_ns);
        self.playback.speed = speed;
    }

    /// Sets where the shown miss's preview comes from; a new span starts it again.
    pub fn set_source(&mut self, source: PreviewSource, now_ns: u64) {
        if self.source == source {
            return;
        }
        let respan = self.source.span() != source.span();
        self.still |= source.ready().is_some();
        self.source = source;
        if respan {
            let speed = self.playback.speed;
            self.playback = Playback::new(now_ns);
            self.playback.speed = speed;
        }
    }

    /// Where the preview is at `now_ns`, ms from the miss, once it has a span.
    pub fn preview_at(&self, now_ns: u64) -> Option<f64> {
        self.source
            .span()
            .map(|span| self.playback.at(now_ns, span))
    }

    /// The listed misses: indices into `misses`.
    pub fn listed<'a>(&self, misses: &'a [MissEntry]) -> impl Iterator<Item = usize> + 'a {
        let filter = self.filter;
        misses
            .iter()
            .enumerate()
            .filter(move |(_, m)| filter.keeps(m.kind))
            .map(|(i, _)| i)
    }

    /// How far open the window is, 0..=1.
    pub fn shown(&self, now_ns: u64, theme: &Theme) -> f32 {
        let length = Theme::ns(theme.results_window_ms);
        let open =
            crate::anim::ease_out_cubic(crate::anim::progress(self.since_ns, now_ns, length));
        match self.closing_since {
            Some(since) => open * (1.0 - crate::anim::progress(since, now_ns, length)),
            None => open,
        }
    }

    /// Whether the window has closed.
    pub fn gone(&self, now_ns: u64, theme: &Theme) -> bool {
        self.closing_since
            .is_some_and(|since| now_ns >= since.saturating_add(Theme::ns(theme.results_window_ms)))
    }

    fn step(
        &mut self,
        misses: &[MissEntry],
        forward: bool,
        now_ns: u64,
        motion: &super::ResultsMotion,
    ) {
        let count = self.listed(misses).count();
        if count == 0 {
            return;
        }
        let at = self.listed(misses).position(|i| i == self.selected);
        let next = match (at, forward) {
            (None, _) => 0,
            (Some(at), true) => (at + 1).min(count - 1),
            (Some(at), false) => at.saturating_sub(1),
        };
        if let Some(index) = self.listed(misses).nth(next) {
            self.select(index, now_ns);
        }
        self.keep_in_view(next, now_ns, motion);
    }

    fn keep_in_view(&mut self, row: usize, now_ns: u64, motion: &super::ResultsMotion) {
        let row = row as f32;
        let rows = (LIST_ROWS - 1) as f32;
        if row < self.scroll {
            self.scroll_to(row, now_ns, motion);
        } else if row > self.scroll + rows {
            self.scroll_to(row - rows, now_ns, motion);
        }
    }

    /// Takes `input` over the play's detailed `misses`; `playable` is the play's span, on
    /// which the timeline spreads them.
    pub fn input(
        &mut self,
        input: BrowserInput,
        misses: &[MissEntry],
        playable: [f64; 2],
        layout: &BrowserLayout,
        motion: &super::ResultsMotion,
        now_ns: u64,
    ) -> Option<BrowserAction> {
        let before = self.selected;
        let action = self.take(input, misses, playable, layout, motion, now_ns);
        // A zoomed picture follows the miss shown.
        if self.selected != before
            && self.zoom.zoom > preview::ZOOM_RANGE[0]
            && let Some(miss) = misses.get(self.selected)
        {
            self.zoom.centre_on(miss.position);
        }
        action
    }

    fn take(
        &mut self,
        input: BrowserInput,
        misses: &[MissEntry],
        playable: [f64; 2],
        layout: &BrowserLayout,
        motion: &super::ResultsMotion,
        now_ns: u64,
    ) -> Option<BrowserAction> {
        if self.closing_since.is_some() {
            return None;
        }
        let field = layout.field;
        let zoomable = self.source.ready().is_some();
        match input {
            BrowserInput::Previous => self.step(misses, false, now_ns, motion),
            BrowserInput::Next => self.step(misses, true, now_ns, motion),
            BrowserInput::Toggle => {
                if let Some(span) = self.source.span() {
                    self.playback.toggle(now_ns, span);
                }
            }
            BrowserInput::Nudge { forward } => {
                if let Some(span) = self.source.span() {
                    let delta = if forward {
                        preview::NUDGE_MS
                    } else {
                        -preview::NUDGE_MS
                    };
                    self.playback.nudge(delta, now_ns, span);
                }
            }
            BrowserInput::PointerRelease => {
                if self.playback.scrubbing {
                    self.playback.scrubbing = false;
                    self.playback.anchor_ns = now_ns;
                }
                self.drag = None;
            }
            BrowserInput::Close => {
                self.closing_since = Some(now_ns);
                return Some(BrowserAction::Closed);
            }
            BrowserInput::NextFilter => {
                self.filter = self.filter.next();
                self.filter_since = now_ns;
                self.scroll = 0.0;
                self.scroll_from = 0.0;
                if let Some(first) = self.listed(misses).next()
                    && !self
                        .filter
                        .keeps(misses[self.selected.min(misses.len() - 1)].kind)
                {
                    self.select(first, now_ns);
                }
            }
            // The wheel over the picture zooms about the pointer.
            BrowserInput::Scroll(delta)
                if zoomable && field.contains(self.pointer[0], self.pointer[1]) =>
            {
                let at = [self.pointer[0] - field.x, self.pointer[1] - field.y];
                self.zoom.wheel(-delta, at, field.width, field.height);
            }
            BrowserInput::Scroll(delta) => {
                let count = self.listed(misses).count();
                let most = count.saturating_sub(LIST_ROWS) as f32;
                let to = (self.scroll + delta).clamp(0.0, most);
                self.scroll_to(to, now_ns, motion);
            }
            BrowserInput::PointerMove { x, y } => {
                self.pointer = [x, y];
                match self.drag {
                    Some(Drag::Speed) => {
                        if let Some(span) = self.source.span() {
                            let speed = preview::speed_at(layout.control(BrowserControl::Speed), x);
                            self.playback.set_speed(speed, now_ns, span);
                        }
                    }
                    Some(Drag::Pan { from, centre }) => {
                        self.zoom.pan(
                            centre,
                            [x - from[0], y - from[1]],
                            field.width,
                            field.height,
                        );
                    }
                    None => {}
                }
                self.hovered = BrowserControl::ALL
                    .into_iter()
                    .find(|c| layout.control(*c).contains(x, y));
                for control in BrowserControl::ALL {
                    let to = if self.hovered == Some(control) {
                        1.0
                    } else {
                        0.0
                    };
                    self.hover[control as usize].aim(to, now_ns, motion.hover_ns, ease_out_quad);
                }
                let count = self.listed(misses).count();
                let row = layout
                    .row_at(x, y, self.scroll.floor())
                    .filter(|row| *row < count);
                if row != self.row_hovered {
                    self.row_hovered = row;
                    self.row_hover_since = now_ns;
                }
                if self.playback.scrubbing
                    && let Some(span) = self.source.span()
                {
                    let at = preview::scrub_at(
                        layout.scrub,
                        x,
                        [-preview::WINDOW_MS, preview::WINDOW_MS],
                    );
                    self.playback.seek(at, now_ns, span);
                }
            }
            BrowserInput::PointerPress { x, y } => {
                self.pointer = [x, y];
                if !layout.window.contains(x, y) {
                    self.closing_since = Some(now_ns);
                    return Some(BrowserAction::Closed);
                }
                if let Some(control) = BrowserControl::ALL
                    .into_iter()
                    .find(|c| layout.control(*c).contains(x, y))
                {
                    let input = match control {
                        BrowserControl::Filter => BrowserInput::NextFilter,
                        BrowserControl::Previous => BrowserInput::Previous,
                        BrowserControl::Next => BrowserInput::Next,
                        BrowserControl::Close => BrowserInput::Close,
                        BrowserControl::WatchFrom => return Some(BrowserAction::WatchUnavailable),
                        BrowserControl::PlayPause => BrowserInput::Toggle,
                        BrowserControl::Speed => {
                            if let Some(span) = self.source.span() {
                                let speed =
                                    preview::speed_at(layout.control(BrowserControl::Speed), x);
                                self.playback.set_speed(speed, now_ns, span);
                                self.drag = Some(Drag::Speed);
                            }
                            return None;
                        }
                        BrowserControl::Zoom => {
                            self.zoom = preview::Zoom::default();
                            return None;
                        }
                    };
                    return self.take(input, misses, playable, layout, motion, now_ns);
                }
                // A press on the zoomed picture drags it.
                if zoomable && self.zoom.zoom > preview::ZOOM_RANGE[0] && field.contains(x, y) {
                    self.drag = Some(Drag::Pan {
                        from: [x, y],
                        centre: self.zoom.centre,
                    });
                    return None;
                }
                if layout.scrub.contains(x, y)
                    && let Some(span) = self.source.span()
                {
                    self.playback.scrubbing = true;
                    let at = preview::scrub_at(
                        layout.scrub,
                        x,
                        [-preview::WINDOW_MS, preview::WINDOW_MS],
                    );
                    self.playback.seek(at, now_ns, span);
                    return None;
                }
                if let Some(row) = layout.row_at(x, y, self.scroll.floor())
                    && let Some(index) = self.listed(misses).nth(row)
                {
                    self.select(index, now_ns);
                }
                if let Some(index) = timeline_at(layout, misses, playable, x, y) {
                    self.select(index, now_ns);
                }
            }
        }
        None
    }
}

/// Where a miss sits on the timeline under the frame, 0..=1 of the span of the misses'
/// play (`playable`).
pub fn timeline_fraction(target_ms: f64, playable: [f64; 2]) -> f32 {
    let span = playable[1] - playable[0];
    if span <= 0.0 {
        return 0.0;
    }
    ((target_ms - playable[0]) / span).clamp(0.0, 1.0) as f32
}

/// The miss whose mark on the timeline is nearest a press at `x`, within a few pixels.
fn timeline_at(
    layout: &BrowserLayout,
    misses: &[MissEntry],
    span: [f64; 2],
    x: f32,
    y: f32,
) -> Option<usize> {
    if !layout.timeline.contains(x, y) {
        return None;
    }
    let reach = 8.0 * layout.scale;
    misses
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let mx =
                layout.timeline.x + timeline_fraction(m.target_ms, span) * layout.timeline.width;
            (i, (mx - x).abs())
        })
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}
