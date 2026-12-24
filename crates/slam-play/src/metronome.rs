//! The metronome of the practice (ADR-0268): clicks on the beats of the beatmap's timing
//! points, and the panel over the practice bar that turns it on and sets it. It sounds only
//! while the attempt is practice, and stays as the player left it for the next one.

use std::f64::consts::TAU;
use std::sync::{Arc, OnceLock};

use slam_audio::{Sample, VoiceGroup, VoiceParams};
use slam_input::{InputEvent, InputKind, MouseButton};
use slam_osu::Vec2;
use slam_osu::control_points::{TimingPoint, active_point};

use crate::gameplay_sounds::VoiceSink;
use crate::practice::{BUTTONS, BarLayout, PracticePart};

/// What a beat may be divided into.
pub const DIVISIONS: [u8; 5] = [1, 2, 3, 4, 6];
/// Time moving on by more than this between two ticks is a seek, not playing: what is
/// between is not clicked. In ms of the beatmap.
const LEAP_MS: f64 = 120.0;
/// A beat this soon after another click is not sounded twice: a timing point just after a
/// beat of the one before. Parts of a beat give way to anything.
const MERGE_MS: f64 = 20.0;
/// How far a notch of the wheel turns the volume.
const WHEEL: f32 = 0.05;

/// How the clicks sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MetronomeSound {
    #[default]
    Click,
    Wood,
    Beep,
}

impl MetronomeSound {
    pub const ALL: [MetronomeSound; 3] = [
        MetronomeSound::Click,
        MetronomeSound::Wood,
        MetronomeSound::Beep,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            MetronomeSound::Click => "click",
            MetronomeSound::Wood => "wood",
            MetronomeSound::Beep => "beep",
        }
    }

    pub fn from_name(name: &str) -> Option<MetronomeSound> {
        Self::ALL.into_iter().find(|sound| sound.name() == name)
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// How the player set it; kept in the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetronomeConfig {
    pub on: bool,
    /// 0 to 1, under the effects volume.
    pub volume: f32,
    /// Clicks a beat, one of [`DIVISIONS`].
    pub division: u8,
    pub sound: MetronomeSound,
    /// The first beat of a bar sounds higher.
    pub accent: bool,
}

impl Default for MetronomeConfig {
    fn default() -> Self {
        MetronomeConfig {
            on: false,
            volume: 0.7,
            division: 1,
            sound: MetronomeSound::Click,
            accent: true,
        }
    }
}

/// How strong a click is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strength {
    Bar,
    Beat,
    Part,
}

/// The beatmap's tempo at `time`; before the first timing point, that one's.
fn bpm_at(points: &[TimingPoint], time: f64) -> f32 {
    let beat_length = active_point(points, time)
        .or(points.first())
        .map_or(TimingPoint::DEFAULT_BEAT_LENGTH, |p| p.beat_length);
    (60_000.0 / beat_length) as f32
}

/// One click of a timing point: which, and where it is in the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Click {
    /// The start of its timing point, and its number from there.
    point: f64,
    number: i64,
    time: f64,
    beat: u8,
    beats: u8,
    strength: Strength,
}

impl Click {
    /// The last click at or before `time`.
    fn at(points: &[TimingPoint], time: f64, division: u8) -> Click {
        let point = active_point(points, time)
            .or(points.first())
            .copied()
            .unwrap_or(TimingPoint::DEFAULT);
        let division = i64::from(division.max(1));
        let step = point.beat_length / division as f64;
        // A hair ahead: a click asked for at its own time is that click, not the one before.
        let number = ((time - point.time) / step + 1e-9).floor() as i64;
        let beats = i64::from(point.time_signature.clamp(1, 16));
        let beat = number.div_euclid(division).rem_euclid(beats);
        Click {
            point: point.time,
            number,
            time: point.time + number as f64 * step,
            beat: beat as u8,
            beats: beats as u8,
            strength: if number.rem_euclid(division) != 0 {
                Strength::Part
            } else if beat == 0 {
                Strength::Bar
            } else {
                Strength::Beat
            },
        }
    }
}

/// The parts of the panel that take the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetronomePart {
    Toggle,
    Volume,
    Division(u8),
    Sound(MetronomeSound),
    Accent,
}

/// Where the panel's parts are, over the metronome's button of the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLayout {
    /// Units of the window per pixel of the 1080 high mockup, as the bar's.
    pub unit: f32,
    /// `x, y, width, height` each.
    pub plate: [f32; 4],
    pub toggle: [f32; 4],
    pub beats: [f32; 4],
    /// The volume's track, and the chip with its value.
    pub track: [f32; 4],
    pub value: [f32; 4],
    pub divisions: [f32; 4],
    pub sounds: [f32; 4],
    pub accent: [f32; 4],
    /// The middles of the captions: volume, division, sound.
    pub captions: [f32; 3],
}

impl PanelLayout {
    pub const WIDTH: f32 = 392.0;
    pub const HEIGHT: f32 = 372.0;
    const PAD: f32 = 20.0;

    pub fn new(width: f32, height: f32) -> PanelLayout {
        let bar = BarLayout::new(width, height);
        let u = bar.unit;
        let button = BUTTONS
            .iter()
            .position(|part| *part == PracticePart::Metronome)
            .map_or(bar.plate, |i| bar.buttons[i]);
        let [w, h] = [Self::WIDTH * u, Self::HEIGHT * u];
        // Its middle over the button's, inside the bar's edges.
        let right = bar.plate[0] + bar.plate[2] - w;
        let x = (button[0] + button[2] / 2.0 - w / 2.0).clamp(bar.plate[0].min(right), right);
        let y = bar.plate[1] - 14.0 * u - h;
        let (left, inner) = (x + Self::PAD * u, w - 2.0 * Self::PAD * u);
        let row = |top: f32, tall: f32| [left, y + top * u, inner, tall * u];
        let toggle = |top: f32| [left + inner - 46.0 * u, y + top * u, 46.0 * u, 26.0 * u];
        let [_, track_y, _, track_h] = row(134.0, 6.0);
        let value_w = 58.0 * u;
        PanelLayout {
            unit: u,
            plate: [x, y, w, h],
            toggle: toggle(25.0),
            beats: row(76.0, 9.0),
            track: [left, track_y, inner - value_w - 14.0 * u, track_h],
            value: [left + inner - value_w, y + 123.0 * u, value_w, 28.0 * u],
            divisions: row(184.0, 38.0),
            sounds: row(258.0, 38.0),
            accent: toggle(322.0),
            captions: [107.0, 169.0, 243.0].map(|at| y + at * u),
        }
    }

    pub fn holds(&self, at: Vec2) -> bool {
        inside(self.plate, at)
    }

    /// Segment `i` of `count` in `row`.
    pub fn segment(row: [f32; 4], i: usize, count: usize) -> [f32; 4] {
        let w = row[2] / count as f32;
        [row[0] + i as f32 * w, row[1], w, row[3]]
    }

    fn part_at(&self, at: Vec2) -> Option<MetronomePart> {
        let u = self.unit;
        let [x, y, w, h] = self.track;
        // The knob and a little more around the track.
        if inside([x - 9.0 * u, y - 13.0 * u, w + 18.0 * u, h + 26.0 * u], at) {
            return Some(MetronomePart::Volume);
        }
        // A toggle's whole row takes the pointer.
        let line =
            |[_, y, _, h]: [f32; 4]| [self.plate[0], y - 6.0 * u, self.plate[2], h + 12.0 * u];
        if inside(line(self.toggle), at) {
            return Some(MetronomePart::Toggle);
        }
        if inside(line(self.accent), at) {
            return Some(MetronomePart::Accent);
        }
        let hit = |row: [f32; 4], count: usize| {
            (0..count).find(|&i| inside(Self::segment(row, i, count), at))
        };
        hit(self.divisions, DIVISIONS.len())
            .map(|i| MetronomePart::Division(DIVISIONS[i]))
            .or_else(|| {
                hit(self.sounds, MetronomeSound::ALL.len())
                    .map(|i| MetronomePart::Sound(MetronomeSound::ALL[i]))
            })
    }

    fn volume_at(&self, x: f32) -> f32 {
        let [left, _, width, _] = self.track;
        // Whole hundredths, as shown.
        (((x - left) / width.max(1.0)).clamp(0.0, 1.0) * 100.0).round() / 100.0
    }
}

fn inside([x, y, w, h]: [f32; 4], at: Vec2) -> bool {
    at.x >= x && at.x < x + w && at.y >= y && at.y < y + h
}

/// What the draw side shows of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MetronomeState {
    pub config: MetronomeConfig,
    /// The panel is open, and since when it is what it is, engine time.
    pub open: bool,
    pub open_since_ns: u64,
    pub hover: Option<MetronomePart>,
    /// The beat of the bar being played, of how many, and when it began; the tempo.
    pub beat: u8,
    pub beats: u8,
    pub beat_ns: u64,
    pub bpm: f32,
}

/// The update side.
#[derive(Debug, Clone)]
pub struct Metronome {
    state: MetronomeState,
    samples: &'static Samples,
    /// The time of the last tick, and its click.
    last: Option<(f64, Click)>,
    /// The last click heard: the time it was for.
    sounded: f64,
    dragging: bool,
    changed: bool,
}

/// The rate the clicks are made at; the mixer plays them at its own.
const SAMPLE_RATE: u32 = slam_audio::DEFAULT_SAMPLE_RATE;

/// A click of `ms`: `tones` of a frequency, a level and how fast it dies away (1/s), and
/// `noise` at its start. Allocates.
fn click(ms: f64, tones: &[(f64, f64, f64)], noise: f64) -> Arc<Sample> {
    let frames = (ms / 1000.0 * f64::from(SAMPLE_RATE)) as usize;
    let mut data = Vec::with_capacity(frames * 2);
    // A fixed sequence: every run makes the same sound.
    let mut seed = 0x2545_f491_u32;
    for i in 0..frames {
        let t = i as f64 / f64::from(SAMPLE_RATE);
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let hiss = (f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0) * noise * (-t * 900.0).exp();
        let ring: f64 = tones
            .iter()
            .map(|(hz, level, fall)| (TAU * hz * t).sin() * level * (-t * fall).exp())
            .sum();
        // In over half a millisecond and out over the last two: no crack at the ends.
        let left = (frames - i) as f64 / f64::from(SAMPLE_RATE);
        let edge = (t / 0.0005).min(1.0) * (left / 0.002).min(1.0);
        let value = ((ring + hiss) * edge).clamp(-1.0, 1.0) as f32;
        data.extend([value, value]);
    }
    // Whole frames at a rate of the mixer's range.
    Arc::new(Sample::from_interleaved(data, SAMPLE_RATE, 2).expect("a valid click"))
}

/// Every sound's clicks: a bar's first, a beat's, a part's.
type Samples = [[Arc<Sample>; 3]; 3];

/// Made once: the same for every play.
fn samples() -> &'static Samples {
    static SAMPLES: OnceLock<Samples> = OnceLock::new();
    SAMPLES.get_or_init(|| MetronomeSound::ALL.map(clicks))
}

/// The clicks of `sound`. Allocates.
fn clicks(sound: MetronomeSound) -> [Arc<Sample>; 3] {
    let make = |pitch: f64, level: f64| match sound {
        MetronomeSound::Click => click(
            35.0,
            &[
                (1900.0 * pitch, 0.55 * level, 170.0),
                (3800.0 * pitch, 0.18 * level, 260.0),
            ],
            0.35 * level,
        ),
        MetronomeSound::Wood => click(
            60.0,
            &[
                (820.0 * pitch, 0.6 * level, 75.0),
                (2130.0 * pitch, 0.22 * level, 150.0),
            ],
            0.12 * level,
        ),
        MetronomeSound::Beep => click(55.0, &[(1000.0 * pitch, 0.5 * level, 28.0)], 0.0),
    };
    [make(1.5, 1.0), make(1.0, 0.85), make(1.0, 0.45)]
}

impl Default for Metronome {
    fn default() -> Self {
        Self::new()
    }
}

impl Metronome {
    /// Off, as [`MetronomeConfig::default`]. The first one makes the sounds: allocates.
    pub fn new() -> Metronome {
        Metronome {
            state: MetronomeState::default(),
            samples: samples(),
            last: None,
            sounded: f64::NEG_INFINITY,
            dragging: false,
            changed: false,
        }
    }

    pub fn config(&self) -> MetronomeConfig {
        self.state.config
    }

    /// Sets it as the settings have it; not over what the player is changing, which the
    /// settings do not have yet.
    pub fn set_config(&mut self, config: MetronomeConfig) {
        if !self.dragging && !self.changed {
            self.state.config = config;
        }
    }

    /// The settings the player changed since the last call.
    pub fn take_changed(&mut self) -> Option<MetronomeConfig> {
        // A drag is one change, once it ends.
        if self.dragging || !std::mem::take(&mut self.changed) {
            return None;
        }
        Some(self.state.config)
    }

    pub fn state(&self) -> MetronomeState {
        self.state
    }

    pub fn is_open(&self) -> bool {
        self.state.open
    }

    fn set_open(&mut self, open: bool, now_ns: u64) {
        if self.state.open != open {
            self.state.open = open;
            self.state.open_since_ns = now_ns;
        }
        if !open {
            self.let_go();
            self.state.hover = None;
        }
    }

    /// Its button of the bar: opens the panel or closes it.
    pub fn press_button(&mut self, now_ns: u64) {
        self.set_open(!self.state.open, now_ns);
    }

    /// The release of a press on it will not come here: a drag ends where it is.
    pub fn let_go(&mut self) {
        self.changed |= std::mem::take(&mut self.dragging);
    }

    /// Closes the panel: the bar goes.
    pub fn close(&mut self, now_ns: u64) {
        self.set_open(false, now_ns);
    }

    /// Follows the pointer `at` over the open panel of a window of `size`.
    pub fn follow(&mut self, at: Option<Vec2>, size: [f32; 2]) {
        self.state.hover = at
            .filter(|_| self.state.open)
            .and_then(|at| PanelLayout::new(size[0], size[1]).part_at(at));
    }

    /// Whether the pointer `at` is over the open panel.
    pub fn holds(&self, at: Option<Vec2>, size: [f32; 2]) -> bool {
        self.state.open && at.is_some_and(|at| PanelLayout::new(size[0], size[1]).holds(at))
    }

    fn set(&mut self, part: MetronomePart) {
        let config = &mut self.state.config;
        let before = *config;
        match part {
            MetronomePart::Toggle => config.on = !config.on,
            MetronomePart::Accent => config.accent = !config.accent,
            MetronomePart::Division(division) => config.division = division,
            MetronomePart::Sound(sound) => config.sound = sound,
            MetronomePart::Volume => {}
        }
        self.changed |= *config != before;
    }

    fn set_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        self.changed |= volume != self.state.config.volume;
        self.state.config.volume = volume;
    }

    /// Takes `event` with the pointer at `at`: whether it is the panel's. A press outside of
    /// the panel closes it and goes on to what is there.
    pub fn on_event(&mut self, event: &InputEvent, at: Option<Vec2>, size: [f32; 2]) -> bool {
        if !self.state.open {
            return false;
        }
        let layout = PanelLayout::new(size[0], size[1]);
        match event.kind {
            InputKind::MouseMove { x, .. } if self.dragging => {
                self.set_volume(layout.volume_at(x));
                // The cursor still follows.
                false
            }
            InputKind::MouseWheel { y, .. } if at.is_some_and(|at| layout.holds(at)) => {
                // A touchpad's parts of a notch turn it by as much less.
                let volume = self.state.config.volume + y.clamp(-1.0, 1.0) * WHEEL;
                self.set_volume((volume * 100.0).round() / 100.0);
                true
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } if self.dragging => {
                self.dragging = false;
                true
            }
            InputKind::MouseButton { button, down: true } => {
                let Some(at) = at else { return false };
                if !layout.holds(at) {
                    let bar = BarLayout::new(size[0], size[1]);
                    // Its own button closes it itself.
                    if bar.part_at(at) != Some(PracticePart::Metronome) {
                        self.close(event.time_ns);
                    }
                    return false;
                }
                if button == MouseButton::Left {
                    match layout.part_at(at) {
                        Some(MetronomePart::Volume) => {
                            self.dragging = true;
                            self.set_volume(layout.volume_at(at.x));
                        }
                        Some(part) => self.set(part),
                        None => {}
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The play stands or goes somewhere else: nothing between is clicked.
    pub fn rest(&mut self) {
        self.last = None;
        self.sounded = f64::NEG_INFINITY;
    }

    /// Shows the tempo and the bar at `time` without a sound. Does not allocate.
    pub fn show(&mut self, points: &[TimingPoint], time: f64) {
        let click = Click::at(points, time, self.state.config.division);
        self.state.bpm = bpm_at(points, time);
        self.state.beats = click.beats;
    }

    /// Clicks what falls due as the play goes on to `time`, heard with its music `lead_ms` of
    /// the beatmap from now. Does not allocate.
    pub fn play(
        &mut self,
        points: &[TimingPoint],
        time: f64,
        lead_ms: f64,
        now_ns: u64,
        sink: &mut impl VoiceSink,
    ) {
        let config = self.state.config;
        self.state.bpm = bpm_at(points, time);
        let ahead = time + lead_ms.max(0.0);
        let click = Click::at(points, ahead, config.division);
        if let Some((last, _)) = self.last
            && (-LEAP_MS..0.0).contains(&(ahead - last))
        {
            // The device's delay came down, or an offset: the time is on its way back to where
            // it was, and what sounded by then does not sound again.
            return;
        }
        let before = self.last.replace((ahead, click));
        let new =
            before.is_none_or(|(_, last)| (click.point, click.number) != (last.point, last.number));
        if new && click.strength != Strength::Part {
            self.state.beat_ns = now_ns;
        }
        (self.state.beat, self.state.beats) = (click.beat, click.beats);
        let Some((last_time, _)) = before else {
            return;
        };
        // Another division, or a hair of a new timing point, makes no click of its own.
        let due = click.time > last_time;
        let near = click.time - self.sounded < MERGE_MS;
        if !config.on || !new || !due || ahead - last_time >= LEAP_MS {
            return;
        }
        if near && click.strength != Strength::Bar {
            return;
        }
        let strength = match click.strength {
            Strength::Bar if config.accent => 0,
            Strength::Bar | Strength::Beat => 1,
            Strength::Part => 2,
        };
        self.sounded = click.time;
        // A click that does not fit in the mixer's queue is only a click.
        let _ = sink.play_voice(
            &self.samples[config.sound.index()][strength],
            VoiceParams {
                gain: config.volume,
                group: VoiceGroup::Effects,
                ..VoiceParams::default()
            },
        );
    }
}

#[cfg(test)]
mod tests;
