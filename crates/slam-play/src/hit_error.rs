//! The hit error meter: lazer's `BarHitErrorMeter` with its default settings, without the
//! labels (hare and tortoise icons) and the appearing animations.
//!
//! Update side: [`HitErrorTargets`] picks the judgements the meter shows and their offsets;
//! [`HitErrorRing`] carries them in the snapshot. Draw side: [`HitErrorView`] keeps the alive
//! judgement lines and the average arrow, evaluated at the frame's game time as the popups are
//! (ADR-0043): transforms start at the judgement's time, not at the frame that took it.
//!
//! [`HitErrorMeter`] picks this meter or the legacy one ([`crate::legacy_hit_error`]) by
//! [`HitErrorStyle`] (ADR-0050).
//!
//! The meters draw in their own box with its top-left corner at (0, 0), at a size given in
//! window pixels per lazer HUD pixel; the HUD layout places them (ADR-0109). The bar meter's
//! box is lazer's vertical one: the average arrow on the left, early hits at the top.

use slam_osu::Beatmap;
use slam_osu::hit_events::HitEventTargets;
use slam_osu::hit_windows::HitWindows;
use slam_osu::judgement::{HitResult, Judgement};
use slam_osu::objects::OsuHitObjectKind;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::hal::Extent;
use slam_render::image::Image;
use slam_render::sprite::{Affine, Sprite, SpriteBatch};
use slam_render::{Blend, Color};

use crate::aim_error::{AimErrorRing, AimErrorView, AimLook, MAX_AIM_METER_SPRITES};
use crate::circles::{Easing, value_at};
use crate::colour_hit_error::{ColourErrorView, ColourLook, JudgedRing, MAX_DOTS};
use crate::legacy_hit_error::{LegacyHitErrorView, MAX_LEGACY_METER_SPRITES};
use crate::ring::EventRing;

/// Judgements a snapshot keeps for the meter between two frames.
pub const HIT_ERROR_RING_CAPACITY: usize = 64;

/// A judgement the meter shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitError {
    /// Gameplay time of the judgement.
    pub time: f64,
    /// How late the hit was, in milliseconds (negative when early): lazer's `TimeOffset`.
    pub offset: f64,
    pub result: HitResult,
}

impl Default for HitError {
    fn default() -> Self {
        HitError {
            time: 0.0,
            offset: 0.0,
            result: HitResult::None,
        }
    }
}

/// The judgements the meter shows, newest last.
pub type HitErrorRing = EventRing<HitError, HIT_ERROR_RING_CAPACITY>;

/// Which judgements of a play the meter shows. Built at load.
#[derive(Debug, Clone)]
pub struct HitErrorTargets {
    targets: HitEventTargets,
}

impl HitErrorTargets {
    pub fn new(beatmap: &Beatmap) -> Self {
        HitErrorTargets {
            targets: HitEventTargets::new(beatmap),
        }
    }

    /// Whether `judgement` is a circle's or a slider head's.
    pub fn has_windows(&self, judgement: &Judgement) -> bool {
        self.targets.offset(judgement).is_some()
    }

    /// What the meter shows of `judgement`, if anything.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs (OnNewJudgement)
    pub fn error(&self, judgement: &Judgement) -> Option<HitError> {
        // `IsScorable` holds for every result of an object with hit windows.
        if !judgement.result.is_hit() || judgement.result.is_bonus() {
            return None;
        }
        Some(HitError {
            time: judgement.time,
            offset: self.targets.offset(judgement)?,
            result: judgement.result,
        })
    }
}

// ---- Draw side ----

/// Which meter a play shows (ADR-0050).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HitErrorStyle {
    /// Stable's, lazer's `LegacyBarHitErrorMeter`: [`LegacyHitErrorView`].
    #[default]
    Legacy,
    /// Lazer's `BarHitErrorMeter`: [`HitErrorView`].
    Bar,
    /// Lazer's `AimErrorMeter`: [`AimErrorView`].
    Aim,
    /// Lazer's `ColourHitErrorMeter`: [`ColourErrorView`].
    Colour,
}

/// The meter of a play in its style.
#[derive(Debug, Clone)]
pub enum HitErrorMeter {
    Legacy(Box<LegacyHitErrorView>),
    Bar(Box<HitErrorView>),
    Aim(Box<AimErrorView>),
    Colour(Box<ColourErrorView>),
}

impl HitErrorMeter {
    /// The meter in `style` of a play with the hit `windows` of its beatmap (mods applied).
    pub fn new(style: HitErrorStyle, windows: &HitWindows) -> Self {
        match style {
            HitErrorStyle::Legacy => {
                HitErrorMeter::Legacy(Box::new(LegacyHitErrorView::new(windows)))
            }
            HitErrorStyle::Bar => HitErrorMeter::Bar(Box::new(HitErrorView::new(windows))),
            HitErrorStyle::Aim => {
                HitErrorMeter::Aim(Box::new(AimErrorView::new(AimLook::default())))
            }
            HitErrorStyle::Colour => {
                HitErrorMeter::Colour(Box::new(ColourErrorView::new(ColourLook::default())))
            }
        }
    }

    /// The meter's box in window pixels at `scale` window pixels per lazer HUD pixel.
    pub fn size(&self, scale: f32) -> [f32; 2] {
        match self {
            HitErrorMeter::Legacy(view) => view.size(scale),
            HitErrorMeter::Bar(_) => HitErrorView::size(scale),
            HitErrorMeter::Aim(_) => AimErrorView::size(scale),
            HitErrorMeter::Colour(view) => view.size(scale),
        }
    }

    pub fn style(&self) -> HitErrorStyle {
        match self {
            HitErrorMeter::Legacy(_) => HitErrorStyle::Legacy,
            HitErrorMeter::Bar(_) => HitErrorStyle::Bar,
            HitErrorMeter::Aim(_) => HitErrorStyle::Aim,
            HitErrorMeter::Colour(_) => HitErrorStyle::Colour,
        }
    }

    /// Clears the judgements shown, as lazer on a seek.
    pub fn clear(&mut self) {
        match self {
            HitErrorMeter::Legacy(view) => view.clear(),
            HitErrorMeter::Bar(view) => view.clear(),
            HitErrorMeter::Aim(view) => view.clear(),
            HitErrorMeter::Colour(view) => view.clear(),
        }
    }

    /// Takes the new judgements of `ring`, `aim` or `judged`, whichever it shows, and drops what expired by game `time`.
    pub fn update(
        &mut self,
        ring: &HitErrorRing,
        aim: &AimErrorRing,
        judged: &JudgedRing,
        restarts: u32,
        time: f64,
    ) {
        match self {
            HitErrorMeter::Legacy(view) => view.update(ring, restarts, time),
            HitErrorMeter::Bar(view) => view.update(ring, restarts, time),
            HitErrorMeter::Aim(view) => view.update(aim, restarts, time),
            HitErrorMeter::Colour(view) => view.update(judged, restarts, time),
        }
    }

    /// Writes the meter at game `time` in its box ([`HitErrorMeter::size`]) with the top-left
    /// corner at (0, 0), at `scale` window pixels per lazer HUD pixel. Allocation-free once
    /// `batch` has room for [`MAX_HIT_ERROR_SPRITES`].
    ///
    /// `map` takes the box to the window after: the element's own scale and turn.
    pub fn push(
        &self,
        batch: &mut SpriteBatch,
        scale: f32,
        map: &Affine,
        time: f64,
        textures: &MeterTextures,
    ) {
        match self {
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/LegacyBarHitErrorMeter.cs (OnNewJudgement)
            // A tick is 3 wide after the element's own scale (`3 / Math.Abs(Scale.X)`).
            HitErrorMeter::Legacy(view) => {
                let scale_x = map.a.hypot(map.b).max(1e-3);
                view.push(batch, scale, scale_x, time, textures)
            }
            HitErrorMeter::Bar(view) => {
                // The map to the window only turns and scales.
                // Lazer's edges take the mean of the two axes (`sh_Masking.h`).
                let shrunk = |x: f32, y: f32| x.hypot(y).max(1e-3).recip();
                let pixel = (shrunk(map.a, map.b) + shrunk(map.c, map.d)) / 2.0;
                view.push(batch, scale, pixel, time, textures);
            }
            HitErrorMeter::Aim(view) => view.push(batch, scale, map, time, textures),
            HitErrorMeter::Colour(view) => view.push(batch, scale, time, textures),
        }
    }
}

/// How long the meter takes to fade out when a spinner starts and back in when it ends.
/// Chosen, not ported: stable's timing was not checked (ADR-0059).
pub const SPINNER_HIDE_DURATION: f64 = 200.0;

/// A spinner run the meter hides for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HiddenSpan {
    start: f64,
    end: f64,
    /// The meter's alpha at `start`: below 1 when it had not come back from the previous span.
    alpha_at_start: f64,
}

/// The meter hides during spinners, as in stable, so that it does not cover the spins per
/// minute counter at the bottom centre (lazer keeps it shown, ADR-0059). The judgements keep
/// arriving and fading meanwhile; only the meter's alpha changes. Built at load.
#[derive(Debug, Clone, Default)]
pub struct SpinnerHiding {
    /// The spinners, overlapping ones merged, in order.
    spans: Box<[HiddenSpan]>,
}

impl SpinnerHiding {
    pub fn new(beatmap: &Beatmap) -> Self {
        let mut spans: Vec<HiddenSpan> = Vec::new();
        for object in &beatmap.hit_objects {
            let OsuHitObjectKind::Spinner(spinner) = &object.kind else {
                continue;
            };
            let (start, end) = (object.start_time, spinner.end_time.max(object.start_time));
            match spans.last_mut() {
                Some(last) if start <= last.end => last.end = last.end.max(end),
                last => {
                    let alpha_at_start = last.map_or(1.0, |last| last.alpha_after(start));
                    spans.push(HiddenSpan {
                        start,
                        end,
                        alpha_at_start,
                    });
                }
            }
        }
        SpinnerHiding {
            spans: spans.into_boxed_slice(),
        }
    }

    /// The meter's alpha at game `time`: moves linearly towards 0 during a spinner and towards
    /// 1 outside, taking [`SPINNER_HIDE_DURATION`] for the whole way, from wherever it was.
    pub fn alpha(&self, time: f64) -> f32 {
        let started = self.spans.partition_point(|span| span.start <= time);
        match started.checked_sub(1) {
            Some(last) => self.spans[last].alpha_after(time) as f32,
            None => 1.0,
        }
    }
}

impl HiddenSpan {
    /// The alpha at `time`, at or after `start` and before the next span.
    fn alpha_after(&self, time: f64) -> f64 {
        let hidden = (self.alpha_at_start
            - (time.min(self.end) - self.start) / SPINNER_HIDE_DURATION)
            .max(0.0);
        if time > self.end {
            (hidden + (time - self.end) / SPINNER_HIDE_DURATION).min(1.0)
        } else {
            hidden
        }
    }
}

/// The most sprites [`HitErrorMeter::push`] writes in any style.
pub const MAX_HIT_ERROR_SPRITES: usize = if MAX_METER_SPRITES > MAX_LEGACY_METER_SPRITES {
    MAX_METER_SPRITES
} else {
    MAX_LEGACY_METER_SPRITES
};
const _: () = assert!(MAX_AIM_METER_SPRITES <= MAX_HIT_ERROR_SPRITES);
const _: () = assert!(MAX_DOTS <= MAX_HIT_ERROR_SPRITES);

/// The most judgement lines alive at once; beyond it the oldest goes.
pub const MAX_LINES: usize = 128;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs
const JUDGEMENT_LINE_WIDTH: f32 = 14.0;
const JUDGEMENT_LINE_THICKNESS: f32 = 4.0;
const MAX_CONCURRENT_JUDGEMENTS: usize = 50;
const CENTRE_MARKER_SIZE: f32 = 8.0;
/// The colour left around the front of the centre line.
const CENTRE_LINE_BORDER: f32 = 1.5;
const BAR_HEIGHT: f32 = 200.0;
const BAR_WIDTH: f32 = 2.0;
const CHEVRON_SIZE: f32 = 8.0;
const METER_MARGIN: f32 = 2.0;
const GRADIENT_START: f32 = 0.8;
const ARROW_MOVE_DURATION: f64 = 800.0;
const QUICK_FADE_TIME: f64 = 100.0;
const JUDGEMENT_FADE_IN_DURATION: f64 = 100.0;
const JUDGEMENT_FADE_OUT_DURATION: f64 = 5000.0;
const JUDGEMENT_LINE_ALPHA: f32 = 0.6;

/// Width of the meter across the bar, in lazer's units: the chevron, then the colour axis.
const METER_WIDTH: f32 = CHEVRON_SIZE + JUDGEMENT_LINE_WIDTH;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/OsuGame.cs (ScalingContainerTargetDrawSize)
/// Lazer's HUD pixels per 640x480 screen unit: lazer lays its HUD out in 1024x768.
pub const LAZER_PIXELS_PER_UNIT: f32 = 1024.0 / 640.0;

pub(crate) const fn hex(rgb: u32) -> Color {
    Color::rgb(
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    )
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs (ForHitResult)
/// The colour of `result` on the meter.
pub fn colour_for(result: HitResult) -> Color {
    match result {
        // osuTK's `Color4.Gray`.
        HitResult::IgnoreMiss | HitResult::SmallTickMiss => {
            Color::rgb(0.5019608, 0.5019608, 0.5019608)
        }
        HitResult::Miss | HitResult::LargeTickMiss | HitResult::ComboBreak => hex(0xed1121),
        HitResult::Meh => hex(0xffcc22),
        HitResult::Ok => hex(0x88b300),
        HitResult::Good => hex(0xb3d944),
        HitResult::SmallTickHit
        | HitResult::LargeTickHit
        | HitResult::SliderTailHit
        | HitResult::Great => hex(0x66ccff),
        _ => hex(0x99eeff),
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (Darken)
fn darken(colour: Color, amount: f32) -> Color {
    let scalar = (1.0 + amount).max(1.0);
    Color {
        r: colour.r / scalar,
        g: colour.g / scalar,
        b: colour.b / scalar,
        a: colour.a,
    }
}

/// Where an offset lands along the bar: 0 at the early end, 1 at the late end.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs (getRelativeJudgementPosition)
pub fn relative_position(offset: f64, max_window: f64) -> f32 {
    (((offset / max_window) + 1.0) as f32 / 2.0).clamp(0.0, 1.0)
}

/// A judgement line on the meter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JudgementLine {
    /// Gameplay time it appeared at.
    pub time: f64,
    /// Along the bar, 0..=1.
    pub position: f32,
    pub result: HitResult,
    /// When it was told to fade out quickly (too many alive), if it was.
    pub cut: Option<f64>,
}

impl JudgementLine {
    const EMPTY: JudgementLine = JudgementLine {
        time: 0.0,
        position: 0.5,
        result: HitResult::None,
        cut: None,
    };

    /// When it expires.
    pub fn end(&self) -> f64 {
        match self.cut {
            Some(cut) => cut + QUICK_FADE_TIME,
            None => self.time + JUDGEMENT_FADE_IN_DURATION + JUDGEMENT_FADE_OUT_DURATION,
        }
    }

    /// Alpha and width (relative to the colour axis) at game `time`.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs (JudgementLine.PrepareForUse, OnNewJudgement)
    pub fn pose(&self, time: f64) -> LinePose {
        match self.cut {
            // `ClearTransforms` keeps the values reached, then `FadeOut(quick_fade_time)`.
            Some(cut) if time >= cut => {
                let at_cut = natural_pose(cut - self.time);
                LinePose {
                    alpha: value_at(
                        time,
                        at_cut.alpha,
                        0.0,
                        cut,
                        cut + QUICK_FADE_TIME,
                        Easing::None,
                    )
                    .max(0.0),
                    width: at_cut.width,
                }
            }
            _ => natural_pose(time - self.time),
        }
    }
}

/// A judgement line at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinePose {
    pub alpha: f32,
    /// Relative to the colour axis' width.
    pub width: f32,
}

/// A line `elapsed` ms after it appeared, without cuts.
fn natural_pose(elapsed: f64) -> LinePose {
    let fade_in = JUDGEMENT_FADE_IN_DURATION;
    if elapsed < fade_in {
        let elapsed = elapsed.max(0.0);
        return LinePose {
            alpha: value_at(
                elapsed,
                0.0,
                JUDGEMENT_LINE_ALPHA,
                0.0,
                fade_in,
                Easing::OutQuint,
            ),
            width: value_at(elapsed, 0.0, 1.0, 0.0, fade_in, Easing::OutQuint),
        };
    }
    let end = fade_in + JUDGEMENT_FADE_OUT_DURATION;
    let elapsed = elapsed.min(end);
    LinePose {
        alpha: value_at(
            elapsed,
            JUDGEMENT_LINE_ALPHA,
            0.0,
            fade_in,
            end,
            Easing::None,
        ),
        width: value_at(elapsed, 1.0, 0.0, fade_in, end, Easing::InQuint),
    }
}

/// The average arrow's move along the bar.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ArrowMove {
    from: f32,
    to: f32,
    start: f64,
}

impl ArrowMove {
    const CENTRE: ArrowMove = ArrowMove {
        from: 0.5,
        to: 0.5,
        start: f64::NEG_INFINITY,
    };

    fn at(&self, time: f64) -> f32 {
        if time >= self.start + ARROW_MOVE_DURATION {
            self.to
        } else if time <= self.start {
            self.from
        } else {
            value_at(
                time,
                self.from,
                self.to,
                self.start,
                self.start + ARROW_MOVE_DURATION,
                Easing::OutQuint,
            )
        }
    }
}

/// The images the meter tints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterTextures {
    /// Opaque white.
    pub white: AtlasRegion,
    /// A white disc on transparent.
    pub disc: AtlasRegion,
    /// White, opaque at `u0` and transparent at `u1`.
    pub gradient: AtlasRegion,
    /// A white triangle pointing down, from
    /// [`triangle_image`](crate::legacy_hit_error::triangle_image).
    pub triangle: AtlasRegion,
    /// The aim meter's border, from [`outline_image`](crate::aim_error::outline_image).
    pub outline: AtlasRegion,
}

/// What marks the middle of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CentreMarker {
    None,
    #[default]
    Circle,
    Line,
}

/// The player's choices for the bar meter (lazer's settings of it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarLook {
    pub line_thickness: f32,
    pub colour_bar: bool,
    /// The arrow at the moving average.
    pub average: bool,
    pub centre: CentreMarker,
}

impl Default for BarLook {
    fn default() -> Self {
        BarLook {
            line_thickness: JUDGEMENT_LINE_THICKNESS,
            colour_bar: true,
            average: true,
            centre: CentreMarker::default(),
        }
    }
}

/// The meter of a play on the draw side.
#[derive(Debug, Clone)]
pub struct HitErrorView {
    look: BarLook,
    /// The colour zones from the outside in: Meh, Ok, Great with their windows.
    windows: [(HitResult, f64); 3],
    max_window: f64,
    /// Alive lines, oldest first.
    lines: [JudgementLine; MAX_LINES],
    len: usize,
    /// Judgements of the ring taken.
    seen: u64,
    restarts: u32,
    /// Lines that went early: the ring overflowed between frames or too many were alive.
    dropped: u64,
    floating_average: f64,
    arrow: ArrowMove,
}

impl HitErrorView {
    /// The meter of a play with the hit `windows` of its beatmap (mods applied).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs (load, createColourBars)
    pub fn new(windows: &HitWindows) -> Self {
        // `GetAllAvailableWindows` of the hits, Meh first; max to avoid division by zero.
        let windows = [HitResult::Meh, HitResult::Ok, HitResult::Great]
            .map(|result| (result, windows.window_for(result)));
        HitErrorView {
            look: BarLook::default(),
            windows,
            max_window: windows[0].1.max(1.0),
            lines: [JudgementLine::EMPTY; MAX_LINES],
            len: 0,
            seen: 0,
            restarts: 0,
            dropped: 0,
            floating_average: 0.0,
            arrow: ArrowMove::CENTRE,
        }
    }

    /// The same meter with `look`.
    pub fn with_look(self, look: BarLook) -> Self {
        HitErrorView { look, ..self }
    }

    /// The meter's box in window pixels at `scale` window pixels per lazer HUD pixel:
    /// lazer's vertical meter, the arrow and the colour axis across, the bar along, with the
    /// margin around them.
    pub fn size(scale: f32) -> [f32; 2] {
        [
            (METER_WIDTH + 2.0 * METER_MARGIN) * scale,
            (BAR_HEIGHT + 2.0 * METER_MARGIN) * scale,
        ]
    }

    /// Lazer's `Clear` on a seek: the lines go, the average and the arrow stay.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs (Clear)
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Takes the new judgements of `ring` and drops the lines expired by game `time`. A
    /// restart clears the meter.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs (OnNewJudgement)
    pub fn update(&mut self, ring: &HitErrorRing, restarts: u32, time: f64) {
        if restarts != self.restarts {
            self.restarts = restarts;
            self.len = 0;
            self.floating_average = 0.0;
            self.arrow = ArrowMove::CENTRE;
        }
        self.dropped += ring.skipped(self.seen);
        for error in ring.since(self.seen) {
            // Lazer cuts and expires by the frame's `Clock.CurrentTime`; the judgement's time
            // keeps the meter the same however frames fall (ADR-0043).
            let now = error.time;
            self.expire(now);
            if self.len > MAX_CONCURRENT_JUDGEMENTS {
                // With a bit of lenience against precision errors, as lazer.
                let lenient = now + QUICK_FADE_TIME * 1.1;
                if let Some(old) = self.lines[..self.len]
                    .iter_mut()
                    .find(|l| l.end() > lenient)
                {
                    old.cut = Some(now);
                }
            }
            if self.len == MAX_LINES {
                self.lines.copy_within(1..self.len, 0);
                self.len -= 1;
                self.dropped += 1;
            }
            self.lines[self.len] = JudgementLine {
                time: now,
                position: relative_position(error.offset, self.max_window),
                result: error.result,
                cut: None,
            };
            self.len += 1;
            self.floating_average = self.floating_average * 0.9 + error.offset * 0.1;
            self.arrow = ArrowMove {
                from: self.arrow.at(now),
                to: relative_position(self.floating_average, self.max_window),
                start: now,
            };
        }
        self.seen = ring.written();
        self.expire(time);
    }

    /// Drops the lines expired at `time`.
    fn expire(&mut self, time: f64) {
        let mut kept = 0;
        for i in 0..self.len {
            if time < self.lines[i].end() {
                self.lines[kept] = self.lines[i];
                kept += 1;
            }
        }
        self.len = kept;
    }

    /// The alive lines, oldest first.
    pub fn lines(&self) -> &[JudgementLine] {
        &self.lines[..self.len]
    }

    /// Lines that went before their end.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// The moving average of the offsets, in milliseconds.
    pub fn floating_average(&self) -> f64 {
        self.floating_average
    }

    /// Where the average arrow is along the bar at game `time`, 0..=1.
    pub fn arrow_position(&self, time: f64) -> f32 {
        self.arrow.at(time)
    }

    /// Writes the meter at game `time` in its box ([`HitErrorView::size`]) with the top-left
    /// corner at (0, 0), at `scale` window pixels per lazer HUD pixel. Allocation-free once
    /// `batch` has room for [`MAX_METER_SPRITES`].
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/BarHitErrorMeter.cs (load, createColourBars, recreateCentreMarker)
    pub fn push(
        &self,
        batch: &mut SpriteBatch,
        scale: f32,
        pixel: f32,
        time: f64,
        textures: &MeterTextures,
    ) {
        let first = batch.len();
        self.push_turned(batch, Placement { scale }, pixel, time, textures);
        // Drawn with the bar running left to right (the gradient image fades along u);
        // swapping the axes stands it up as lazer's.
        let transpose = Affine {
            a: 0.0,
            b: 1.0,
            c: 1.0,
            d: 0.0,
            tx: 0.0,
            ty: 0.0,
        };
        batch.transform_from(first, &transpose, [1.0; 4]);
    }

    fn push_turned(
        &self,
        batch: &mut SpriteBatch,
        place: Placement,
        pixel: f32,
        time: f64,
        textures: &MeterTextures,
    ) {
        let mut draw = Draw {
            batch,
            place,
            pixel,
            textures,
        };
        // The colour axis' centre line, in the meter's (vertical) units.
        let axis = CHEVRON_SIZE + JUDGEMENT_LINE_WIDTH / 2.0;
        let middle = BAR_HEIGHT / 2.0;
        let great = colour_for(self.windows[2].0);

        let line = [JUDGEMENT_LINE_WIDTH, CENTRE_MARKER_SIZE / 3.0];
        match self.look.centre {
            CentreMarker::None => {}
            CentreMarker::Circle => {
                draw.disc([axis, middle], [CENTRE_MARKER_SIZE; 2], great, Blend::Alpha);
            }
            CentreMarker::Line => draw.rect([axis, middle], line, great),
        }
        // The early bars grow up from the middle, the late ones down.
        let sides: &[f32] = if self.look.colour_bar {
            &[-1.0, 1.0]
        } else {
            &[]
        };
        for &direction in sides {
            for (i, &(result, window)) in self.windows.iter().enumerate() {
                let colour = colour_for(result);
                let length = (window / self.max_window) as f32 * middle;
                if i == 0 {
                    let solid = length * GRADIENT_START;
                    draw.bar(axis, middle, direction, 0.0, solid, colour);
                    // The gradient box sits at 0.8 of the half bar, whatever its length.
                    draw.gradient(
                        axis,
                        middle,
                        direction,
                        middle * GRADIENT_START,
                        length * (1.0 - GRADIENT_START),
                        colour,
                    );
                } else {
                    draw.bar(axis, middle, direction, 0.0, length, colour);
                }
            }
        }
        for line in self.lines() {
            if time < line.time {
                continue;
            }
            let pose = line.pose(time);
            if pose.alpha <= 0.0 || pose.width <= 0.0 {
                continue;
            }
            let colour = colour_for(line.result);
            draw.capsule(
                [axis, line.position * BAR_HEIGHT],
                [JUDGEMENT_LINE_WIDTH * pose.width, self.look.line_thickness],
                Color {
                    a: colour.a * pose.alpha,
                    ..colour
                },
            );
        }
        let front = darken(great, 0.3);
        match self.look.centre {
            CentreMarker::None => {}
            CentreMarker::Circle => draw.disc(
                [axis, middle],
                [CENTRE_MARKER_SIZE / 2.0; 2],
                front,
                Blend::Alpha,
            ),
            CentreMarker::Line => draw.rect(
                [axis, middle],
                line.map(|side| side - CENTRE_LINE_BORDER),
                front,
            ),
        }
        if self.look.average {
            draw.chevron([CHEVRON_SIZE / 2.0, self.arrow.at(time) * BAR_HEIGHT]);
        }
    }
}

/// The most sprites [`HitErrorView::push`] writes.
pub const MAX_METER_SPRITES: usize = 2 + 2 * 4 + 5 * MAX_LINES + 2;

/// How the meter's own units (lazer's vertical meter: x across, y along the bar from the
/// early end) land in pixels before [`HitErrorView::push`] stands them up: turned so that y
/// runs left to right and x top to bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    scale: f32,
}

impl Placement {
    /// Inside lazer's margin (`MarginPadding(2)` of the meter's container).
    fn point(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            (y + METER_MARGIN) * self.scale,
            (x + METER_MARGIN) * self.scale,
        ]
    }

    fn size(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [y * self.scale, x * self.scale]
    }
}

struct Draw<'a> {
    batch: &'a mut SpriteBatch,
    place: Placement,
    pixel: f32,
    textures: &'a MeterTextures,
}

impl Draw<'_> {
    /// A sprite of `region`'s `uv` centred on `centre` with `size`, both in window pixels.
    fn sprite(
        &mut self,
        region: &AtlasRegion,
        uv: UvRect,
        centre: [f32; 2],
        size: [f32; 2],
        colour: Color,
        blend: Blend,
    ) {
        let mut sprite = Sprite::new(
            region.texture,
            uv,
            [centre[0] - size[0] / 2.0, centre[1] - size[1] / 2.0],
            size,
        );
        sprite.colour = colour;
        sprite.blend = blend;
        self.batch.push(&sprite);
    }

    fn disc(&mut self, centre: [f32; 2], size: [f32; 2], colour: Color, blend: Blend) {
        let disc = self.textures.disc;
        let (centre, size) = (self.place.point(centre), self.place.size(size));
        self.sprite(&disc, disc.uv, centre, size, colour, blend);
    }

    fn rect(&mut self, centre: [f32; 2], size: [f32; 2], colour: Color) {
        let white = self.textures.white;
        let (centre, size) = (self.place.point(centre), self.place.size(size));
        self.sprite(&white, white.uv, centre, size, colour, Blend::Alpha);
    }

    /// A colour bar `BAR_WIDTH` wide on the axis at `x`, from `start` to `start + length` away
    /// from the `middle` in `direction` (-1 early, 1 late).
    fn bar(&mut self, x: f32, middle: f32, direction: f32, start: f32, length: f32, colour: Color) {
        let white = self.textures.white;
        let centre = self
            .place
            .point([x, middle + direction * (start + length / 2.0)]);
        let size = self.place.size([BAR_WIDTH, length]);
        self.sprite(&white, white.uv, centre, size, colour, Blend::Alpha);
    }

    /// As [`Draw::bar`], fading from `colour` to transparent away from the middle.
    fn gradient(
        &mut self,
        x: f32,
        middle: f32,
        direction: f32,
        start: f32,
        length: f32,
        colour: Color,
    ) {
        let gradient = self.textures.gradient;
        let centre = self
            .place
            .point([x, middle + direction * (start + length / 2.0)]);
        let size = self.place.size([BAR_WIDTH, length]);
        // Along the bar is left to right on screen: the early bar fades towards the left.
        let uv = if direction < 0.0 {
            UvRect {
                u0: gradient.uv.u1,
                u1: gradient.uv.u0,
                ..gradient.uv
            }
        } else {
            gradient.uv
        };
        self.sprite(&gradient, uv, centre, size, colour, Blend::Alpha);
    }

    /// A rectangle with fully rounded ends (osu-framework's `Circle`), drawn additively as
    /// the judgement lines are: two half discs and the straight part between them, whose long
    /// edges fade over a window pixel as those of a masked container do
    /// (`MaskingSmoothness`), so that a line looks a pixel thinner than it is.
    fn capsule(&mut self, centre: [f32; 2], size: [f32; 2], colour: Color) {
        let (disc, white, gradient) = (
            self.textures.disc,
            self.textures.white,
            self.textures.gradient,
        );
        let (centre, size) = (self.place.point(centre), self.place.size(size));
        let blend = Blend::Additive;
        // Along the bar the line is thin: x. Its length runs across: y.
        let [thick, long] = size;
        let edge = self.pixel.min(thick / 2.0);
        // Under two pixels the two edges overlap in lazer: brighter than one after another.
        let colour = Color {
            a: colour.a * (2.0 - thick / (2.0 * self.pixel)).max(1.0),
            ..colour
        };
        let cap = (thick - edge).min(long);
        let uv = disc.uv;
        let mid = (uv.v0 + uv.v1) / 2.0;
        let straight = long - cap;
        for (side, half) in [
            (-1.0, UvRect { v1: mid, ..uv }),
            (1.0, UvRect { v0: mid, ..uv }),
        ] {
            let at = [centre[0], centre[1] + side * (straight / 2.0 + cap / 4.0)];
            self.sprite(&disc, half, at, [cap, cap / 2.0], colour, blend);
        }
        if straight <= 0.0 {
            return;
        }
        let core = thick - 2.0 * edge;
        if core > 0.0 {
            self.sprite(&white, white.uv, centre, [core, straight], colour, blend);
        }
        // The gradient is opaque at `u0`.
        let out = gradient.uv;
        let back = UvRect {
            u0: out.u1,
            u1: out.u0,
            ..out
        };
        for (side, uv) in [(-1.0, back), (1.0, out)] {
            let at = [centre[0] + side * (core + edge) / 2.0, centre[1]];
            self.sprite(&gradient, uv, at, [edge, straight], colour, blend);
        }
    }

    /// The average arrow: a chevron `CHEVRON_SIZE` across centred on `centre`, pointing at the
    /// bar (Font Awesome's `ChevronRight` in the vertical meter), as two strokes. The
    /// proportions approximate the glyph; they are not lazer's.
    fn chevron(&mut self, centre: [f32; 2]) {
        let white = self.textures.white;
        let half = CHEVRON_SIZE / 2.0;
        let thickness = CHEVRON_SIZE * 0.2 * self.place.scale;
        let tip = self.place.point([centre[0] + half * 0.4, centre[1]]);
        for side in [-1.0, 1.0] {
            let end = self
                .place
                .point([centre[0] - half * 0.4, centre[1] + side * half * 0.75]);
            let (dx, dy) = (tip[0] - end[0], tip[1] - end[1]);
            let length = (dx * dx + dy * dy).sqrt() + thickness / 2.0;
            let mid = [(tip[0] + end[0]) / 2.0, (tip[1] + end[1]) / 2.0];
            let mut sprite = Sprite::new(white.texture, white.uv, mid, [length, thickness]);
            sprite.origin = [length / 2.0, thickness / 2.0];
            sprite.rotation = dy.atan2(dx);
            self.batch.push(&sprite);
        }
    }
}

/// Side of the disc image: large enough for the centre marker's edge to stay smooth.
const DISC_SIDE: u32 = 64;
/// Length of the gradient image.
const GRADIENT_LENGTH: u32 = 64;

/// A white disc on transparent, anti-aliased over a pixel, for [`MeterTextures::disc`].
pub fn disc_image() -> Image {
    let side = DISC_SIDE as usize;
    let radius = DISC_SIDE as f32 / 2.0;
    let mut pixels = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
            let coverage = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            pixels.extend_from_slice(&[
                u8::MAX,
                u8::MAX,
                u8::MAX,
                (coverage * 255.0).round() as u8,
            ]);
        }
    }
    Image {
        size: Extent::new(DISC_SIDE, DISC_SIDE),
        pixels,
    }
}

/// White fading from opaque on the left to transparent on the right, for
/// [`MeterTextures::gradient`]: its first and last texels are the ends, so that the
/// interpolation between texel centres spans the image.
pub fn gradient_image() -> Image {
    let length = GRADIENT_LENGTH as usize;
    let mut pixels = Vec::with_capacity(length * 4);
    for x in 0..length {
        let alpha = 1.0 - x as f32 / (length - 1) as f32;
        pixels.extend_from_slice(&[u8::MAX, u8::MAX, u8::MAX, (alpha * 255.0).round() as u8]);
    }
    Image {
        size: Extent::new(GRADIENT_LENGTH, 1),
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_scale_by_the_meh_window_and_clamp() {
        assert_eq!(relative_position(0.0, 100.0), 0.5);
        assert_eq!(relative_position(-100.0, 100.0), 0.0);
        assert_eq!(relative_position(50.0, 100.0), 0.75);
        assert_eq!(relative_position(-400.0, 100.0), 0.0);
        assert_eq!(relative_position(400.0, 100.0), 1.0);
    }

    #[test]
    fn darken_divides() {
        let c = darken(Color::rgb(0.65, 1.3, 0.0), 0.3);
        assert!((c.r - 0.5).abs() < 1e-6 && (c.g - 1.0).abs() < 1e-6);
    }
}
