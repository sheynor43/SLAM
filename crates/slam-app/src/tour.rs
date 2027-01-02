//! `SLAM_TOUR=<folder>`: the real game walks itself through its screens and saves a PNG of
//! each, for the README's pictures. It plays as usual — the player's own library, skin,
//! settings and music — while a script presses keys at fixed times since the first tick;
//! the draw thread reads the frame back when asked and a thread of its own writes it. A
//! developer tool, off unless the variable is set: it allocates and writes files, which
//! the game otherwise never does on its hot paths. OpenGL only (Direct3D 11 cannot read
//! its frames back yet).

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;

use slam_input::{InputEvent, InputKind, MouseButton, TextChunk};

/// What the script does at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Presses and releases these keys (scancodes), in order: held ones first.
    Keys(&'static [u16]),
    /// Selects this mod alone (an acronym), for a play the tour can watch.
    Mod(&'static str),
    /// Types this text.
    Text(&'static str),
    /// Moves the pointer here, window points.
    Move(f32, f32),
    /// A mouse button goes down, or up.
    Button(MouseButton, bool),
    /// Turns the wheel by this many notches.
    Wheel(f32),
    /// Opens the HUD layouts screen, as its button in the settings does.
    Layouts,
    /// Opens the skin builder, as its button does.
    Builder,
    /// Opens the welcome window, as its button does.
    Welcome,
    /// Saves the frame as `<name>.png`.
    Capture(&'static str),
    /// Starts counting the frames drawn.
    CountFrames,
    /// Logs the frame rate since [`Step::CountFrames`].
    ReportFrames,
    /// Closes the game.
    Exit,
}

const CTRL: u16 = 224;
const KEY_A: u16 = 4;
const KEY_H: u16 = 11;
const KEY_S: u16 = 22;
const KEY_Z: u16 = 29;
const KEY_O: u16 = 18;
const KEY_P: u16 = 19;
const KEY_F1: u16 = 58;
const KEY_ENTER: u16 = 40;
const KEY_ESCAPE: u16 = 41;
const KEY_SPACE: u16 = 44;

/// The walk, in ms since the intro began: its rifts and impact, the settings, the main menu
/// alone and open, the song select and its mods, then a play watched by Autoplay.
pub const SCRIPT: &[(u64, Step)] = &[
    (2_200, Step::Capture("intro-rifts")),
    (2_640, Step::Capture("intro")),
    // Either side of the menu taking its logo back: it must not move.
    (2_950, Step::Capture("intro-landed")),
    (3_020, Step::Capture("intro-menu")),
    (4_500, Step::Keys(&[CTRL, KEY_O])),
    (6_000, Step::Capture("settings")),
    (6_200, Step::Keys(&[KEY_ESCAPE])),
    (9_000, Step::Capture("menu")),
    (9_200, Step::Keys(&[KEY_P])),
    (10_600, Step::Capture("menu-open")),
    (10_800, Step::Keys(&[KEY_P])),
    (15_000, Step::Capture("song-select")),
    (15_200, Step::Keys(&[KEY_F1])),
    (16_500, Step::Capture("mods")),
    (16_700, Step::Keys(&[KEY_F1])),
    (17_200, Step::Mod("AT")),
    (17_500, Step::Keys(&[KEY_ENTER])),
    (23_000, Step::Keys(&[KEY_SPACE])),
    (33_000, Step::Capture("gameplay")),
    (35_000, Step::Exit),
];

/// The HUD layouts screen (`SLAM_TOUR_SCRIPT=layouts`): over the settings, its way in and out
/// frame by frame, and its picture playing.
pub const LAYOUTS: &[(u64, Step)] = &[
    (5_000, Step::Keys(&[CTRL, KEY_O])),
    (7_000, Step::Capture("a-settings")),
    (7_100, Step::Layouts),
    (7_200, Step::Capture("b-in-100")),
    (7_300, Step::Capture("b-in-200")),
    (7_420, Step::Capture("b-in-320")),
    (9_900, Step::Capture("c-00")),
    (13_000, Step::Capture("c-01")),
    (13_300, Step::Capture("c-02")),
    (13_600, Step::Capture("c-03")),
    (13_900, Step::Capture("c-04")),
    (14_200, Step::Capture("c-05")),
    (14_500, Step::Capture("c-06")),
    (14_800, Step::Capture("c-07")),
    (15_100, Step::Capture("c-08")),
    (16_000, Step::Keys(&[KEY_ENTER])),
    (16_050, Step::Capture("d-press")),
    (17_000, Step::Keys(&[KEY_ESCAPE])),
    (17_120, Step::Capture("e-out-120")),
    (17_240, Step::Capture("e-out-240")),
    (18_500, Step::Capture("f-back")),
    (19_000, Step::Exit),
];

/// The skin builder (`SLAM_TOUR_SCRIPT=builder`), in a window 1920 points wide and with a
/// data folder of its own: a preset made, a source chosen, the modes, the searches.
pub const BUILDER: &[(u64, Step)] = &[
    (5_000, Step::Builder),
    (5_140, Step::Capture("a-in-140")),
    (5_300, Step::Capture("a-in-300")),
    (6_500, Step::Capture("b-empty")),
    (6_600, Step::Keys(&[KEY_ENTER])),
    (13_000, Step::Capture("c-new")),
    (13_100, Step::Move(900.0, 288.0)),
    (13_150, Step::Button(MouseButton::Left, true)),
    (13_190, Step::Capture("d-press")),
    (13_200, Step::Button(MouseButton::Left, false)),
    (13_280, Step::Capture("d-glide")),
    (19_000, Step::Capture("e-chosen")),
    (19_100, Step::Move(1_770.0, 521.0)),
    (19_150, Step::Button(MouseButton::Left, true)),
    (19_200, Step::Button(MouseButton::Left, false)),
    (20_500, Step::Capture("f-whole")),
    (20_600, Step::Move(1_570.0, 521.0)),
    (20_650, Step::Button(MouseButton::Left, true)),
    (20_700, Step::Button(MouseButton::Left, false)),
    (21_300, Step::Capture("g-element")),
    (21_400, Step::Move(440.0, 158.0)),
    (21_450, Step::Button(MouseButton::Left, true)),
    (21_500, Step::Button(MouseButton::Left, false)),
    (21_600, Step::Text("c")),
    (22_600, Step::Capture("h-search")),
    (22_700, Step::Keys(&[KEY_ESCAPE])),
    (22_800, Step::Move(400.0, 75.0)),
    (22_850, Step::Button(MouseButton::Left, true)),
    (22_900, Step::Button(MouseButton::Left, false)),
    (22_980, Step::Capture("i-opening")),
    (23_300, Step::Capture("i-presets")),
    (23_400, Step::Keys(&[KEY_ESCAPE])),
    (23_600, Step::Keys(&[KEY_ESCAPE])),
    (23_740, Step::Capture("j-out")),
    (25_000, Step::Exit),
];

/// The HUD layout editor (`SLAM_TOUR_SCRIPT=editor`), in a window 1920 points wide: the way
/// in, an element dragged, the menus, the layers, the ways to save and the way out.
pub const EDITOR: &[(u64, Step)] = &[
    (5_000, Step::Layouts),
    (11_000, Step::Text("e")),
    (11_140, Step::Capture("a-in-080")),
    (11_260, Step::Capture("a-in-200")),
    (11_380, Step::Capture("a-in-320")),
    (12_600, Step::Capture("b-open")),
    (13_000, Step::Move(1_408.0, 129.0)),
    (13_050, Step::Button(MouseButton::Left, true)),
    (13_100, Step::Button(MouseButton::Left, false)),
    (13_700, Step::Capture("c-selected")),
    (13_800, Step::Button(MouseButton::Left, true)),
    (13_900, Step::Move(1_300.0, 260.0)),
    (14_000, Step::Move(1_100.0, 420.0)),
    (14_300, Step::Capture("d-dragged")),
    (14_400, Step::Button(MouseButton::Left, false)),
    (14_600, Step::Button(MouseButton::Right, true)),
    (14_650, Step::Button(MouseButton::Right, false)),
    (15_000, Step::Move(1_160.0, 440.0)),
    (15_500, Step::Capture("e-menu")),
    (15_600, Step::Keys(&[KEY_ESCAPE])),
    (15_650, Step::Move(110.0, 600.0)),
    (15_660, Step::Wheel(-26.0)),
    (16_200, Step::Capture("e-list")),
    (16_300, Step::Move(170.0, 66.0)),
    (16_320, Step::Button(MouseButton::Left, true)),
    (16_340, Step::Button(MouseButton::Left, false)),
    (16_360, Step::Keys(&[CTRL, KEY_A])),
    (16_600, Step::Capture("f-layers")),
    (16_700, Step::Keys(&[CTRL, KEY_S])),
    (17_300, Step::Capture("g-save")),
    (17_400, Step::Keys(&[KEY_ESCAPE])),
    (17_500, Step::Move(944.0, 130.0)),
    (17_550, Step::Button(MouseButton::Left, true)),
    (17_600, Step::Button(MouseButton::Left, false)),
    (17_750, Step::Capture("g-text")),
    (17_800, Step::Keys(&[KEY_H])),
    (18_600, Step::Capture("h-hidden")),
    (18_700, Step::Keys(&[KEY_H])),
    (19_300, Step::Keys(&[CTRL, KEY_Z])),
    (19_600, Step::Capture("i-undone")),
    (19_800, Step::Keys(&[KEY_ESCAPE])),
    (20_000, Step::Keys(&[KEY_ESCAPE])),
    (20_140, Step::Capture("j-out-080")),
    (20_280, Step::Capture("j-out-220")),
    (21_500, Step::Capture("k-layouts")),
    (22_000, Step::Exit),
];

/// The frame rate of a play (`SLAM_TOUR_SCRIPT=frames`): Autoplay plays the only map of a
/// library (`--songs`) for ten seconds and the log gets their mean rate. The settings are the
/// player's: `intro = false`, an unlimited `draw` and the frame counter off measure the play.
pub const FRAMES: &[(u64, Step)] = &[
    (1_500, Step::Keys(&[KEY_P])),
    (2_300, Step::Keys(&[KEY_P])),
    (4_000, Step::Mod("AT")),
    (4_300, Step::Keys(&[KEY_ENTER])),
    (9_000, Step::CountFrames),
    (19_000, Step::ReportFrames),
    (19_100, Step::Capture("frames")),
    (19_500, Step::Exit),
];

const PRESS: Step = Step::Button(MouseButton::Left, true);
const LIFT: Step = Step::Button(MouseButton::Left, false);
const KEY_RIGHT: u16 = 79;
const KEY_DOWN: u16 = 81;

/// The welcome window and how a language, a colour scheme and a scale come in, frame by
/// frame (`SLAM_TOUR_SCRIPT=looks`): on a 1920×1080 screen at the menu scale 0.8, with
/// `intro = false` and settings of its own.
pub const LOOKS: &[(u64, Step)] = &[
    (1_500, Step::Welcome),
    (1_600, Step::Capture("a-in-100")),
    (2_500, Step::Capture("b-english")),
    (2_600, Step::Move(1330.0, 341.0)),
    (2_650, PRESS),
    (2_700, LIFT),
    (2_760, Step::Capture("c-060")),
    (2_840, Step::Capture("c-140")),
    (2_920, Step::Capture("c-220")),
    (3_000, Step::Capture("c-300")),
    (3_600, Step::Capture("c-russian")),
    (3_650, Step::Keys(&[KEY_RIGHT])),
    (3_700, Step::Capture("d-documents-050")),
    (3_990, Step::Capture("d-documents")),
    (4_000, Step::Keys(&[KEY_RIGHT])),
    (4_010, Step::Keys(&[KEY_RIGHT])),
    (4_390, Step::Capture("d-screen")),
    (4_400, Step::Keys(&[KEY_RIGHT])),
    (4_410, Step::Keys(&[KEY_RIGHT])),
    (4_590, Step::Capture("d-game")),
    (4_600, Step::Keys(&[KEY_RIGHT])),
    (4_700, Step::Capture("d-turn-100")),
    (5_400, Step::Move(985.0, 407.0)),
    (5_450, PRESS),
    (5_500, LIFT),
    (5_560, Step::Capture("e-060")),
    (5_640, Step::Capture("e-140")),
    (5_720, Step::Capture("e-220")),
    (5_800, Step::Capture("e-300")),
    (6_400, Step::Capture("e-nord")),
    (6_500, Step::Keys(&[KEY_RIGHT])),
    (7_600, Step::Capture("g-guide-menu")),
    (7_700, Step::Keys(&[KEY_RIGHT])),
    (7_900, Step::Capture("g-walk-200")),
    (8_600, Step::Capture("g-walk")),
    // The tabs of the song select, the play, the settings and the skins.
    (8_900, Step::Move(868.0, 296.0)),
    (8_950, PRESS),
    (9_000, LIFT),
    (9_700, Step::Capture("g-guide-songs")),
    (9_800, Step::Move(995.0, 296.0)),
    (9_850, PRESS),
    (9_900, LIFT),
    (10_600, Step::Capture("g-guide-game")),
    (10_700, Step::Move(1122.0, 296.0)),
    (10_750, PRESS),
    (10_800, LIFT),
    (11_500, Step::Capture("g-guide-options")),
    (11_600, Step::Move(1248.0, 296.0)),
    (11_650, PRESS),
    (11_700, LIFT),
    (12_400, Step::Capture("g-guide-skins")),
    // The steps' own places in the rail: the arrows walk through the guide.
    (12_500, Step::Move(490.0, 752.0)),
    (12_550, PRESS),
    (12_600, LIFT),
    (13_500, Step::Capture("h-features")),
    (13_600, Step::Move(800.0, 356.0)),
    (13_650, PRESS),
    (13_700, LIFT),
    (14_400, Step::Capture("h-builder")),
    (15_600, Step::Move(490.0, 304.0)),
    (15_650, PRESS),
    (15_700, LIFT),
    (16_500, Step::Move(850.0, 482.0)),
    (16_550, PRESS),
    (16_600, Step::Move(950.0, 482.0)),
    (16_660, Step::Capture("f-060")),
    (16_760, Step::Capture("f-160")),
    (16_900, Step::Capture("f-300")),
    (17_400, LIFT),
    (17_500, Step::Capture("f-scaled")),
    (17_800, Step::Exit),
];

/// Between the menu and the song select there and back in haste (`SLAM_TOUR_SCRIPT=turns`),
/// to see that what comes and goes does so from where it is.
pub const TURNS: &[(u64, Step)] = &[
    (1_500, Step::Keys(&[KEY_P])),
    (1_900, Step::Keys(&[KEY_P])),
    (4_000, Step::Keys(&[KEY_ESCAPE])),
    (4_200, Step::Capture("a-out-200")),
    (4_300, Step::Keys(&[KEY_P])),
    (4_360, Step::Capture("b-in-060")),
    (4_440, Step::Capture("b-in-140")),
    (4_520, Step::Capture("b-in-220")),
    (4_800, Step::Capture("b-in-500")),
    (4_900, Step::Keys(&[KEY_ESCAPE])),
    (5_400, Step::Keys(&[KEY_P])),
    (5_460, Step::Capture("c-in-060")),
    (5_540, Step::Capture("c-in-140")),
    (5_620, Step::Capture("c-in-220")),
    (6_400, Step::Capture("c-in")),
    (6_600, Step::Exit),
];

/// The pictures of the welcome window's guide (`SLAM_TOUR_SCRIPT=guide`), as
/// `scripts/guide-pictures.py` runs it.
pub const GUIDE: &[(u64, Step)] = &[
    (1_500, Step::Keys(&[KEY_P])),
    (3_200, Step::Capture("menu")),
    (3_400, Step::Keys(&[CTRL, KEY_O])),
    (5_000, Step::Capture("options")),
    (5_200, Step::Keys(&[KEY_ESCAPE])),
    (6_000, Step::Keys(&[KEY_P])),
    (9_500, Step::Capture("songs")),
    (9_700, Step::Keys(&[CTRL, KEY_O])),
    // The skin's section, by its icon.
    (10_600, Step::Move(34.0, 373.0)),
    (10_700, PRESS),
    (10_750, LIFT),
    (10_900, Step::Move(1500.0, 900.0)),
    (12_300, Step::Capture("skins")),
    // The page of the interface's sounds.
    (12_500, Step::Move(34.0, 166.0)),
    (12_600, PRESS),
    (12_650, LIFT),
    (13_800, Step::Move(267.0, 782.0)),
    (13_900, PRESS),
    (13_950, LIFT),
    (15_300, Step::Capture("sounds")),
    (15_400, Step::Keys(&[KEY_ESCAPE])),
    // The music's volume pinned: its notice and its place on the bar.
    (16_300, Step::Move(133.0, 287.0)),
    (16_400, Step::Button(MouseButton::Right, true)),
    (16_450, Step::Button(MouseButton::Right, false)),
    (16_700, Step::Keys(&[KEY_ESCAPE])),
    (17_600, Step::Move(1500.0, 900.0)),
    (18_000, Step::Capture("pins")),
    // A preset saved.
    (18_200, Step::Mod("DT")),
    (18_400, Step::Keys(&[KEY_F1])),
    (19_600, Step::Move(152.0, 752.0)),
    (19_700, PRESS),
    (19_750, LIFT),
    (20_200, Step::Text("DT")),
    (20_700, Step::Keys(&[KEY_ENTER])),
    (21_200, Step::Move(1500.0, 900.0)),
    (21_800, Step::Capture("presets")),
    (22_000, Step::Keys(&[KEY_ESCAPE])),
    (23_000, Step::Builder),
    (24_500, Step::Move(1245.0, 77.0)),
    (24_600, PRESS),
    (24_650, LIFT),
    (28_000, Step::Capture("builder")),
    (28_200, Step::Keys(&[KEY_ESCAPE])),
    (28_600, Step::Keys(&[KEY_ESCAPE])),
    (30_000, Step::Layouts),
    (34_000, Step::Capture("hud")),
    (34_300, Step::Exit),
];

/// The README's pictures the guide has no use for (`SLAM_TOUR_SCRIPT=readme`), as
/// `scripts/readme-pictures.py` runs it: the welcome window, the menu, the mods, a whole play
/// watched by Autoplay with its break, and its results.
pub const README: &[(u64, Step)] = &[
    (1_400, Step::Move(1_700.0, 900.0)),
    (1_500, Step::Welcome),
    (2_800, Step::Capture("welcome")),
    (2_900, Step::Keys(&[KEY_RIGHT])),
    (4_000, Step::Capture("documents")),
    (4_100, Step::Keys(&[KEY_RIGHT])),
    (4_200, Step::Keys(&[KEY_RIGHT])),
    (4_300, Step::Keys(&[KEY_RIGHT])),
    (4_400, Step::Keys(&[KEY_RIGHT])),
    (4_500, Step::Keys(&[KEY_RIGHT])),
    (5_700, Step::Capture("look")),
    (5_800, Step::Keys(&[KEY_RIGHT])),
    (7_200, Step::Capture("guide")),
    (7_300, Step::Keys(&[KEY_ESCAPE])),
    (9_000, Step::Capture("menu")),
    (9_100, Step::Keys(&[KEY_P])),
    (10_500, Step::Keys(&[KEY_P])),
    // The hardest of the set.
    (13_000, Step::Keys(&[KEY_DOWN])),
    (13_400, Step::Keys(&[KEY_DOWN])),
    (14_000, Step::Keys(&[KEY_F1])),
    (15_300, Step::Capture("mods")),
    (15_400, Step::Keys(&[KEY_F1])),
    (16_000, Step::Mod("AT")),
    (16_300, Step::Keys(&[KEY_ENTER])),
    (27_000, Step::Capture("gameplay-1")),
    (30_000, Step::Capture("gameplay-2")),
    (33_000, Step::Capture("gameplay-3")),
    (42_000, Step::Capture("break-1")),
    (45_000, Step::Capture("break-2")),
    (72_000, Step::Capture("results")),
    (72_300, Step::Exit),
];

/// The update thread's side: where in the script it is.
#[derive(Debug)]
pub struct Tour {
    script: &'static [(u64, Step)],
    start_ns: Option<u64>,
    next: usize,
    /// Counts the captures asked for; the draw thread saves each new one.
    seq: u32,
    events: Vec<InputEvent>,
    /// When [`Step::CountFrames`] came, and the frames drawn by then.
    counted: Option<(u64, u64)>,
}

/// What the tour asks of this tick.
#[derive(Debug, Default)]
pub struct TourTick<'a> {
    /// Key events to add to the tick's own.
    pub events: &'a [InputEvent],
    /// A mod to select alone.
    pub select_mod: Option<&'static str>,
    /// Open the HUD layouts screen.
    pub layouts: bool,
    /// Open the skin builder.
    pub builder: bool,
    /// Open the welcome window.
    pub welcome: bool,
    /// Close the game.
    pub exit: bool,
}

impl Tour {
    /// The tour, when `SLAM_TOUR` names a folder (made if missing), and the draw thread's
    /// camera writing into it.
    pub fn from_env() -> Option<(Tour, Camera)> {
        let dir = PathBuf::from(std::env::var_os("SLAM_TOUR")?);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::error!("tour: {}: {e}", dir.display());
            return None;
        }
        tracing::info!("tour: saving screens to {}", dir.display());
        Some((
            Tour {
                script: match std::env::var("SLAM_TOUR_SCRIPT").as_deref() {
                    Ok("layouts") => LAYOUTS,
                    Ok("editor") => EDITOR,
                    Ok("builder") => BUILDER,
                    Ok("frames") => FRAMES,
                    Ok("looks") => LOOKS,
                    Ok("guide") => GUIDE,
                    Ok("turns") => TURNS,
                    Ok("readme") => README,
                    _ => SCRIPT,
                },
                start_ns: None,
                next: 0,
                seq: 0,
                events: Vec::new(),
                counted: None,
            },
            Camera::new(dir),
        ))
    }

    /// The capture asked for last: its count and name, for the snapshot.
    pub fn capture(&self) -> (u32, &'static str) {
        let name = self.script[..self.next]
            .iter()
            .rev()
            .find_map(|(_, step)| match step {
                Step::Capture(name) => Some(*name),
                _ => None,
            })
            .unwrap_or("");
        (self.seq, name)
    }

    /// The steps due at `now_ns`, `frames` drawn since the game started.
    pub fn tick(&mut self, now_ns: u64, frames: u64) -> TourTick<'_> {
        let start = *self.start_ns.get_or_insert(now_ns);
        let elapsed_ms = now_ns.saturating_sub(start) / 1_000_000;
        self.events.clear();
        let mut select_mod = None;
        let mut layouts = false;
        let mut builder = false;
        let mut welcome = false;
        let mut exit = false;
        while let Some(&(at, step)) = self.script.get(self.next) {
            if at > elapsed_ms {
                break;
            }
            self.next += 1;
            match step {
                Step::Keys(keys) => {
                    let key = |scancode, down| InputEvent {
                        time_ns: now_ns,
                        kind: InputKind::Key { scancode, down },
                    };
                    self.events.extend(keys.iter().map(|&k| key(k, true)));
                    self.events
                        .extend(keys.iter().rev().map(|&k| key(k, false)));
                }
                Step::Layouts => layouts = true,
                Step::Builder => builder = true,
                Step::Welcome => welcome = true,
                Step::Text(text) => {
                    let chunks = TextChunk::split(text).map(InputKind::Text);
                    let event = |kind| InputEvent {
                        time_ns: now_ns,
                        kind,
                    };
                    self.events.extend(chunks.map(event));
                }
                Step::Move(x, y) => self.events.push(InputEvent {
                    time_ns: now_ns,
                    kind: InputKind::MouseMove { x, y },
                }),
                Step::Button(button, down) => self.events.push(InputEvent {
                    time_ns: now_ns,
                    kind: InputKind::MouseButton { button, down },
                }),
                Step::Wheel(y) => self.events.push(InputEvent {
                    time_ns: now_ns,
                    kind: InputKind::MouseWheel { x: 0.0, y },
                }),
                Step::Mod(acronym) => select_mod = Some(acronym),
                Step::Capture(name) => {
                    self.seq += 1;
                    tracing::info!("tour: {name}");
                }
                Step::CountFrames => self.counted = Some((now_ns, frames)),
                Step::ReportFrames => {
                    if let Some((since, before)) = self.counted.take() {
                        let seconds = now_ns.saturating_sub(since).max(1) as f64 / 1e9;
                        let rate = frames.saturating_sub(before) as f64 / seconds;
                        tracing::info!("tour: {rate:.0} frames per second");
                    }
                }
                Step::Exit => exit = true,
            }
        }
        TourTick {
            events: &self.events,
            select_mod,
            layouts,
            builder,
            welcome,
            exit,
        }
    }
}

/// A frame to save.
struct Shot {
    name: &'static str,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// The draw thread's side: notices new captures and hands their frames to the writer.
#[derive(Debug)]
pub struct Camera {
    seen: u32,
    sender: Option<mpsc::Sender<Shot>>,
    writer: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Shot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shot").field("name", &self.name).finish()
    }
}

impl Camera {
    fn new(dir: PathBuf) -> Camera {
        let (sender, receiver) = mpsc::channel::<Shot>();
        let writer = std::thread::Builder::new()
            .name("slam-tour".into())
            .spawn(move || {
                for shot in receiver {
                    let frame = crate::screenshot::Frame {
                        width: shot.width,
                        height: shot.height,
                        pixels: shot.pixels,
                    };
                    let path = dir.join(format!("{}.png", shot.name));
                    match frame.write_png(&path) {
                        Ok(()) => tracing::info!("tour: wrote {}", path.display()),
                        Err(e) => tracing::error!("tour: {e}"),
                    }
                }
            })
            .ok();
        Camera {
            seen: 0,
            sender: Some(sender),
            writer,
        }
    }

    /// The name to save the frame as, when `capture` (from the snapshot) is new.
    pub fn due(&mut self, capture: (u32, &'static str)) -> Option<&'static str> {
        (capture.0 != self.seen).then(|| {
            self.seen = capture.0;
            capture.1
        })
    }

    /// Hands a `width` × `height` RGBA frame to the writer.
    pub fn save(&self, name: &'static str, width: u32, height: u32, pixels: Vec<u8>) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(Shot {
                name,
                width,
                height,
                pixels,
            });
        }
    }
}

impl Drop for Camera {
    /// Waits for the writer to save what it was given.
    fn drop(&mut self) {
        self.sender.take();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn tour() -> Tour {
        Tour {
            script: SCRIPT,
            start_ns: None,
            next: 0,
            seq: 0,
            events: Vec::new(),
            counted: None,
        }
    }

    #[test]
    fn the_script_runs_in_time_order_and_ends() {
        for script in [SCRIPT, LAYOUTS, EDITOR, BUILDER, FRAMES, GUIDE] {
            assert!(script.windows(2).all(|w| w[0].0 < w[1].0));
            assert_eq!(script.last().map(|s| s.1), Some(Step::Exit));
        }
    }

    #[test]
    fn steps_come_when_due_with_their_keys_pressed_and_released() {
        let mut tour = tour();
        let start = 1_000 * MS;
        assert!(tour.tick(start, 0).events.is_empty());
        assert_eq!(tour.capture(), (0, ""));
        let tick = tour.tick(start + 2_300 * MS, 0);
        assert!(tick.events.is_empty());
        assert_eq!(tour.capture(), (1, "intro-rifts"));
        let keys: Vec<_> = tour
            .tick(start + 4_600 * MS, 0)
            .events
            .iter()
            .map(|e| e.kind)
            .collect();
        let key = |scancode, down| InputKind::Key { scancode, down };
        assert_eq!(
            keys,
            [
                key(CTRL, true),
                key(KEY_O, true),
                key(KEY_O, false),
                key(CTRL, false)
            ]
        );
        assert!(tour.tick(start + 40_000 * MS, 0).exit);
    }

    #[test]
    fn the_camera_saves_each_capture_once() {
        let mut camera = Camera {
            seen: 0,
            sender: None,
            writer: None,
        };
        assert_eq!(camera.due((0, "")), None);
        assert_eq!(camera.due((1, "menu")), Some("menu"));
        assert_eq!(camera.due((1, "menu")), None);
    }
}
