//! Screenshots of the settings panel (ADR-0210) in several states, a viewing aid for
//! comparing it with the design mockups. The panel is driven through a real [`ShellState`]
//! with key and pointer events, and drawn as the shell draws it (backdrop, panel, the skin
//! preview over its strip) on a plain background, on the same headless OpenGL as the plays'.
//! There are no references: the frames are looked at, not compared.

use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_input::{InputEvent, InputKind, MouseButton, TextChunk};
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_render::upload::TextureLoaderConfig;
use slam_render::{Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::settings_screen::panel::{panel_pose, panel_width, push_backdrop};
use slam_ui::settings_screen::{RowKind, SettingsView, widget_of};
use slam_ui::theme::{ColourScheme, Theme};
use slam_ui::toolbar::{
    MAX_PINS, NowPlayingText, PinnedStyle, Toolbar, ToolbarFrame, ToolbarLabels, ToolbarLayout,
    ToolbarStyle, ToolbarView,
};

use super::intro::{Gl, Gpu, draw_clipped_layers, draw_layers, settle, with_headless_gl};
use super::{Frame, LOAD_TIMEOUT, REFERENCE_RENDERER};
use crate::settings::{Combo, Mods, Settings};
use crate::shell::{Row, Rows, ShellSnapshot, ShellState};
use crate::skin_preview::PreviewView;
use slam_play::input::Input;

/// Engine time between the shell's ticks while the panel settles.
const STEP_NS: u64 = 16_000_000;
/// Long enough for the panel's slide and the list's scroll to end.
const SETTLE_NS: u64 = 1_500_000_000;

const KEY_ENTER: u16 = 40;
const KEY_ESCAPE: u16 = 41;
const KEY_TAB: u16 = 43;
const KEY_DOWN: u16 = 81;
const KEY_LEFT: u16 = 80;
const KEY_UP: u16 = 82;
const KEY_RIGHT: u16 = 79;
/// The default right hit key, X.
const KEY_X: u16 = 27;
const KEY_A: u16 = 4;
const KEY_LEFT_CTRL: u16 = 224;
const KEY_LEFT_SHIFT: u16 = 225;

/// How many frames of a shot the draw clock moves for, and by how much each.
const MOVING_FRAMES: u32 = 40;
const FRAME_NS: u64 = 50_000_000;

/// Where the pointer rests for the `hover-toggle` frame, in window points.
const HOVER_AT: (f32, f32) = (440.0, 790.0);

/// Whether the frame `name` is asked for: `SLAM_SHOTS` holds comma-separated prefixes of the
/// names, all frames without it. The states are walked through in full either way; only the
/// drawing, which is nearly all of the time, is left out.
pub(super) fn wanted(name: &str) -> bool {
    static ONLY: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ONLY.get_or_init(|| std::env::var("SLAM_SHOTS").ok().filter(|v| !v.is_empty()))
        .as_ref()
        .is_none_or(|only| only.split(',').any(|prefix| name.starts_with(prefix)))
}

/// Whether a whole walk of its own (`shadows`, `motion`...) is asked for: by `+name` when
/// `SLAM_SHOTS` is set.
fn wanted_walk(name: &str) -> bool {
    std::env::var("SLAM_SHOTS")
        .ok()
        .filter(|v| !v.is_empty())
        .is_none_or(|only| only.split(',').any(|w| w.strip_prefix('+') == Some(name)))
}

/// Draws the settings panel over a plain background at each of its states, on a `size`
/// window, in English. Opens SDL video: one call at a time in a process, on its main thread.
/// `any_renderer` as in [`super::Shots`].
pub fn render_settings(
    size: (u32, u32),
    any_renderer: bool,
) -> Result<Vec<(String, Frame)>, String> {
    let extent = Extent::new(size.0, size.1);
    with_headless_gl(size, move |device| draw_on(device, extent, any_renderer))
}

/// The shadows at UI scale `ui`: the head's (the list scrolled), a help popup and an open
/// dropdown list, to be looked at close up.
fn shadows(
    device: &mut Gl,
    gpu: &mut Gpu,
    size: Extent,
    ui: f32,
) -> Result<Vec<(String, Frame)>, String> {
    let theme = Theme::new(ColourScheme::default(), ui);
    let tag = format!("{ui:.2}");
    let mut frames = Vec::new();
    let (mut scene, mut driver) = build(device, theme, size)?;
    let mut snapshot = std::mem::take(&mut scene.snapshot);
    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    driver.tab_to(1, &mut snapshot)?;
    driver.settle(&mut snapshot);
    // The head's shadow: the list scrolled by a few rows.
    driver.tick(&[wheel(-3.0)], &mut snapshot);
    driver.settle(&mut snapshot);
    scene.clock = scene.clock.max(driver.now);
    scene.snapshot = std::mem::take(&mut snapshot);
    frames.push((
        format!("header-shadow-{tag}"),
        shoot_frame(device, gpu, &mut scene, size)?,
    ));
    snapshot = std::mem::take(&mut scene.snapshot);
    // A help popup: the pointer on the help mark of the hitsound delay row.
    driver.tick(&[wheel(3.0)], &mut snapshot);
    driver.settle(&mut snapshot);
    let at = {
        let screen = driver.screen()?;
        let row = Row::HitsoundDelay as usize;
        let layout = slam_ui::settings_screen::panel::panel_layout(
            size.width as f32,
            size.height as f32,
            &scene.theme,
        )
        .scrolled(screen.shown_scroll());
        scene
            .settings
            .help_mark(&layout, row, screen.slot(row), screen.grow(row))
            .map(|r| r.centre())
            .ok_or("the row has no help mark")?
    };
    driver.tick(&[mouse(at[0], at[1])], &mut snapshot);
    driver.settle(&mut snapshot);
    scene.clock = scene.clock.max(driver.now);
    scene.snapshot = std::mem::take(&mut snapshot);
    frames.push((
        format!("help-popup-{tag}"),
        shoot_frame(device, gpu, &mut scene, size)?,
    ));
    snapshot = std::mem::take(&mut scene.snapshot);
    // The probe: bodies with shadows on the bare background, for the CSS comparison.
    scene.probe = true;
    scene.snapshot = std::mem::take(&mut snapshot);
    frames.push((
        format!("shadow-probe-{tag}"),
        shoot_frame(device, gpu, &mut scene, size)?,
    ));
    scene.probe = false;
    snapshot = std::mem::take(&mut scene.snapshot);
    driver.tick(&[mouse(0.0, 0.0)], &mut snapshot);
    // An open dropdown list.
    driver.focus_row(Row::Backend, &mut snapshot)?;
    driver.press(&[KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    scene.clock = scene.clock.max(driver.now);
    scene.snapshot = std::mem::take(&mut snapshot);
    frames.push((
        format!("dropdown-open-{tag}"),
        shoot_frame(device, gpu, &mut scene, size)?,
    ));
    Ok(frames)
}

/// The frame rate section at menu scale `ui`: closed on multiples of a 144 Hz display, a
/// list open, and "Custom" with its number field: typed into, applied and refused.
fn frame_rates(
    device: &mut Gl,
    gpu: &mut Gpu,
    size: Extent,
    language: &str,
    ui: f32,
) -> Result<Vec<(String, Frame)>, String> {
    const STATES: [&str; 5] = ["closed", "open", "typing", "custom", "error"];
    let name = |state: &str| format!("frame-rates-{state}-{language}-{ui:.1}");
    if !STATES.iter().any(|state| wanted(&name(state))) {
        return Ok(Vec::new());
    }
    let theme = Theme::new(ColourScheme::default(), ui);
    let (mut scene, mut driver) = build_in(device, theme, size, language)?;
    let mut snapshot = std::mem::take(&mut scene.snapshot);
    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    // The gameplay rate on 8 times and the menu's on 2 times the refresh rate: the third
    // item of one list and the first of the other, counted from the default 1000.
    driver.focus_row(Row::DrawRate, &mut snapshot)?;
    driver.press(&[KEY_LEFT], &mut snapshot);
    driver.focus_row(Row::MenuDrawRate, &mut snapshot)?;
    driver.press(&[KEY_LEFT; 3], &mut snapshot);
    driver.focus_row(Row::DrawRate, &mut snapshot)?;
    let mut frames = Vec::new();
    let mut shoot = |state: &str,
                     driver: &mut Driver,
                     snapshot: &mut ShellSnapshot,
                     scene: &mut Scene|
     -> Result<(), String> {
        driver.settle(snapshot);
        scene.clock = scene.clock.max(driver.now);
        scene.snapshot = std::mem::take(snapshot);
        let frame = shoot_frame(device, gpu, scene, size);
        *snapshot = std::mem::take(&mut scene.snapshot);
        frames.push((name(state), frame?));
        Ok(())
    };
    shoot("closed", &mut driver, &mut snapshot, &mut scene)?;
    driver.press(&[KEY_ENTER, KEY_UP], &mut snapshot);
    shoot("open", &mut driver, &mut snapshot, &mut scene)?;
    // Down to the last item, "Custom": the caret is in the field, its number selected.
    driver.press(&[KEY_DOWN; 8], &mut snapshot);
    driver.press(&[KEY_ENTER], &mut snapshot);
    shoot("typing", &mut driver, &mut snapshot, &mut scene)?;
    driver.tick(&[typed("750")?], &mut snapshot);
    driver.press(&[KEY_ENTER], &mut snapshot);
    shoot("custom", &mut driver, &mut snapshot, &mut scene)?;
    driver.press(&[KEY_ENTER], &mut snapshot);
    driver.tick(&[typed("9000")?], &mut snapshot);
    driver.press(&[KEY_ENTER], &mut snapshot);
    shoot("error", &mut driver, &mut snapshot, &mut scene)?;
    Ok(frames)
}

/// Types `text` in pieces the input accepts.
fn type_long(driver: &mut Driver, snapshot: &mut ShellSnapshot, text: &str) -> Result<(), String> {
    let mut piece = String::new();
    for c in text.chars() {
        if piece.len() + c.len_utf8() > 12 {
            driver.tick(&[typed(&piece)?], snapshot);
            piece.clear();
        }
        piece.push(c);
    }
    if !piece.is_empty() {
        driver.tick(&[typed(&piece)?], snapshot);
    }
    Ok(())
}

/// Holds `held` while pressing `scancodes`.
fn press_with(driver: &mut Driver, snapshot: &mut ShellSnapshot, held: u16, scancodes: &[u16]) {
    driver.tick(&[key(held, true)], snapshot);
    driver.press(scancodes, snapshot);
    driver.tick(&[key(held, false)], snapshot);
}

/// The panel's text fields: the search with long text (the counter keeps clear of it), with a
/// selection, the words of a search lit in a wrapped label, two dropdown boxes of one line side
/// by side, and the results fading in.
fn editing(
    device: &mut Gl,
    gpu: &mut Gpu,
    theme: Theme,
    size: Extent,
    language: &str,
) -> Result<Vec<(String, Frame)>, String> {
    let mut frames = Vec::new();
    let word = match language {
        "ru" => "приложение",
        _ => "another",
    };
    let fresh = |device: &mut Gl| -> Result<(Scene, Driver, ShellSnapshot), String> {
        let (mut scene, mut driver) = build_in(device, theme, size, language)?;
        let mut snapshot = std::mem::take(&mut scene.snapshot);
        driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
        driver.settle(&mut snapshot);
        Ok((scene, driver, snapshot))
    };
    let mut shoot = |name: String,
                     scene: &mut Scene,
                     driver: &mut Driver,
                     snapshot: &mut ShellSnapshot,
                     device: &mut Gl,
                     gpu: &mut Gpu|
     -> Result<(), String> {
        driver.settle(snapshot);
        scene.clock = scene.clock.max(driver.now);
        scene.snapshot = std::mem::take(snapshot);
        let frame = shoot_frame(device, gpu, scene, size).map_err(|e| format!("{name}: {e}"));
        *snapshot = std::mem::take(&mut scene.snapshot);
        frames.push((name, frame?));
        Ok(())
    };
    // Long text in the search: it stops before the counter, and the end is in view.
    let (mut scene, mut driver, mut snapshot) = fresh(device)?;
    type_long(&mut driver, &mut snapshot, &"hit ".repeat(14))?;
    shoot(
        format!("search-long-{language}"),
        &mut scene,
        &mut driver,
        &mut snapshot,
        device,
        gpu,
    )?;
    // A selection made with the keys: Shift and the arrows by characters, then by words.
    let (mut scene, mut driver, mut snapshot) = fresh(device)?;
    type_long(&mut driver, &mut snapshot, "hit sound delay")?;
    press_with(&mut driver, &mut snapshot, KEY_LEFT_SHIFT, &[KEY_LEFT; 3]);
    shoot(
        format!("search-selection-{language}"),
        &mut scene,
        &mut driver,
        &mut snapshot,
        device,
        gpu,
    )?;
    // Ctrl+A: everything selected.
    press_with(&mut driver, &mut snapshot, KEY_LEFT_CTRL, &[KEY_A]);
    shoot(
        format!("search-select-all-{language}"),
        &mut scene,
        &mut driver,
        &mut snapshot,
        device,
        gpu,
    )?;
    // The words of a search lit in a label that wraps to two lines.
    let (mut scene, mut driver, mut snapshot) = fresh(device)?;
    type_long(&mut driver, &mut snapshot, word)?;
    shoot(
        format!("search-highlight-{language}"),
        &mut scene,
        &mut driver,
        &mut snapshot,
        device,
        gpu,
    )?;
    // Paired bindings leave a narrow column for the highlighted name.
    let (mut scene, mut driver, mut snapshot) = fresh(device)?;
    let hit = if language == "ru" { "удар" } else { "hit" };
    type_long(&mut driver, &mut snapshot, hit)?;
    shoot(
        format!("search-bindings-{language}"),
        &mut scene,
        &mut driver,
        &mut snapshot,
        device,
        gpu,
    )?;
    // Two dropdowns of one line, one under the other: the same height.
    let (mut scene, mut driver, mut snapshot) = fresh(device)?;
    driver.focus_row(Row::FpsScreens, &mut snapshot)?;
    shoot(
        format!("dropdowns-one-line-{language}"),
        &mut scene,
        &mut driver,
        &mut snapshot,
        device,
        gpu,
    )?;
    // The results fading in a moment after the first letter.
    let (mut scene, mut driver, mut snapshot) = fresh(device)?;
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(
        &[typed(if language == "ru" { "гром" } else { "volu" })?],
        &mut snapshot,
    );
    for ms in [40, 90] {
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            format!("results-fade-{language}-{ms}"),
            from,
            ms,
        )?);
    }
    Ok(frames)
}

/// The views and what they draw.
struct Scene {
    glyphs: GlyphCache,
    settings: SettingsView,
    preview: PreviewView,
    shapes: ShapeBatch,
    text: SpriteBatch,
    snapshot: ShellSnapshot,
    theme: Theme,
    /// The draw clock in nanoseconds, and how many frames of the shot it has moved for.
    clock: u64,
    moved: u32,
    /// The draw clock does not move: a hold is drawn as it is at that instant.
    frozen: bool,
    /// Draws the shadow probe: bodies with drop shadows on the bare background, to be
    /// measured against CSS `box-shadow`.
    probe: bool,
    /// The toolbar and its frame, drawn instead of the panel.
    toolbar: Option<(ToolbarView, ToolbarFrame)>,
    /// What the toolbar's player shows: texts, pictures and a backdrop behind the bar.
    player: Option<PlayerShot>,
    /// The notification over the panel, as the shell draws it.
    toast: slam_ui::toast::ToastView,
}

/// The toolbar player's texts and pictures for a shot, and the beatmap background behind.
struct PlayerShot {
    words: NowPlayingText,
    art: slam_ui::toolbar::PlayerArt,
    backdrop: AtlasRegion,
}

/// The shell and its clock.
struct Driver {
    shell: ShellState,
    now: u64,
}

impl Driver {
    fn tick(&mut self, events: &[InputEvent], snapshot: &mut ShellSnapshot) {
        self.now += STEP_NS;
        self.shell.tick(self.now, events, snapshot);
    }

    /// Lets the animations end.
    fn settle(&mut self, snapshot: &mut ShellSnapshot) {
        for _ in 0..SETTLE_NS / STEP_NS {
            self.tick(&[], snapshot);
        }
    }

    fn press(&mut self, scancodes: &[u16], snapshot: &mut ShellSnapshot) {
        for &scancode in scancodes {
            self.tick(&[key(scancode, true)], snapshot);
            self.tick(&[key(scancode, false)], snapshot);
        }
    }

    fn screen(&self) -> Result<&slam_ui::settings_screen::SettingsScreen, String> {
        self.shell
            .settings_screen()
            .ok_or_else(|| "the settings panel is not open".to_owned())
    }

    /// Presses Tab until the focus is in `section`.
    fn tab_to(&mut self, section: usize, snapshot: &mut ShellSnapshot) -> Result<(), String> {
        for _ in 0..24 {
            if self.screen()?.section() == section {
                return Ok(());
            }
            self.press(&[KEY_TAB], snapshot);
        }
        Err(format!("section {section} was not reached"))
    }

    /// Goes to the section of `row` and presses Down until it has the focus.
    fn focus_row(&mut self, row: Row, snapshot: &mut ShellSnapshot) -> Result<(), String> {
        let settings = Settings::default();
        let section = Rows::new(&settings).specs(&settings)[row as usize].section;
        self.tab_to(section, snapshot)?;
        self.focus_page_row(row, snapshot)
    }

    /// Presses Down on the open key page until `row` has the focus.
    fn focus_page_row(&mut self, row: Row, snapshot: &mut ShellSnapshot) -> Result<(), String> {
        for _ in 0..60 {
            let focus = self.screen()?.focus();
            if focus == row as usize {
                return Ok(());
            }
            // The rows are in the order of the enum: Up when the focus is past it.
            self.press(
                &[if focus > row as usize {
                    KEY_UP
                } else {
                    KEY_DOWN
                }],
                snapshot,
            );
        }
        Err(format!("{row:?} was not reached"))
    }
}

fn key(scancode: u16, down: bool) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::Key { scancode, down },
    }
}

fn typed(text: &str) -> Result<InputEvent, String> {
    Ok(InputEvent {
        time_ns: 0,
        kind: InputKind::Text(TextChunk::new(text).ok_or("the text is too long")?),
    })
}

fn draw_on(
    device: &mut Gl,
    size: Extent,
    any_renderer: bool,
) -> Result<Vec<(String, Frame)>, String> {
    let driver = device.driver_info();
    if !any_renderer && !driver.contains(REFERENCE_RENDERER) {
        return Err(format!(
            "the references are drawn on {REFERENCE_RENDERER}, not {driver}"
        ));
    }
    let theme = Theme::default();
    let (mut scene, mut driver) = build(device, theme, size)?;
    let mut gpu = Gpu::new(device)?;
    let mut frames = states(device, &mut gpu, &mut scene, &mut driver, size);
    // The same panel at the user's menu scale of 0.8: it is smaller by as much.
    if wanted("audio-0.8")
        && let Ok(frames) = &mut frames
    {
        let small = Theme::new(ColourScheme::default(), 0.8);
        match build(device, small, size).and_then(|(mut scene, mut driver)| {
            audio(device, &mut gpu, &mut scene, &mut driver, size)
        }) {
            Ok(frame) => frames.push(("audio-0.8".to_owned(), frame)),
            Err(e) => {
                gpu.destroy(device);
                return Err(format!("audio-0.8: {e}"));
            }
        }
    }
    // The frame rate lists (ADR-0321) in two languages at two menu scales.
    if let Ok(frames) = &mut frames {
        for (language, ui) in [("en", 1.0), ("en", 0.8), ("ru", 1.0), ("ru", 0.8)] {
            match frame_rates(device, &mut gpu, size, language, ui) {
                Ok(more) => frames.extend(more),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("frame-rates {language} {ui}: {e}"));
                }
            }
        }
    }
    // Long names and values in the Russian panel.
    if let Ok(frames) = &mut frames {
        let sections = [0, 1, 3, 4, 5, 6, 7, 9].into_iter().map(Some);
        for tab in sections.chain([None]) {
            let name = tab.map_or_else(|| "ru-slider-off".to_owned(), |tab| format!("ru-{tab}"));
            if !wanted(&name) {
                continue;
            }
            match russian_frame(device, &mut gpu, theme, size, tab) {
                Ok(frame) => frames.push((name, frame)),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("{name}: {e}"));
                }
            }
        }
    }
    // The panel in the stable interface's style (ADR-0320), in the Pink scheme, which reads
    // as stable's: the General section as it opens from the main menu, in Russian and
    // English, and other sections picked in the strip; then the General section in other
    // schemes, whose colours it takes.
    if let Ok(frames) = &mut frames {
        use crate::shell::rows::stable;
        let at = |row: Row| stable::section_index(row);
        let pink = ColourScheme::Pink;
        for (name, language, scheme, tab) in [
            ("stable-ru", "ru", pink, None),
            ("stable-en", "en", pink, None),
            ("stable-ru-audio", "ru", pink, at(Row::MasterVolume)),
            ("stable-ru-graphics", "ru", pink, at(Row::DrawRate)),
            ("stable-ru-input", "ru", pink, at(Row::Sensitivity)),
            ("stable-ru-slam", "ru", ColourScheme::Slam, None),
            ("stable-ru-blue", "ru", ColourScheme::Blue, None),
            ("stable-ru-gruvbox", "ru", ColourScheme::Gruvbox, None),
        ] {
            if !wanted(name) {
                continue;
            }
            let stable = Theme {
                ui_stable: true,
                ..Theme::new(scheme, theme.ui_scale)
            };
            match build_in(device, stable, size, language).and_then(|(mut scene, mut driver)| {
                let mut snapshot = std::mem::take(&mut scene.snapshot);
                driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
                driver.settle(&mut snapshot);
                if let Some(tab) = tab {
                    driver.tab_to(tab, &mut snapshot)?;
                    driver.settle(&mut snapshot);
                }
                scene.snapshot = snapshot;
                shoot_frame(device, &mut gpu, &mut scene, size)
            }) {
                Ok(frame) => frames.push((name.to_owned(), frame)),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("{name}: {e}"));
                }
            }
        }
    }
    // The tablet page in Russian: its top and the empty state.
    if let Ok(frames) = &mut frames {
        for (name, empty) in [("ru-tablet-top", false), ("ru-tablet-empty", true)] {
            if !wanted(name) {
                continue;
            }
            match build_in(device, theme, size, "ru").and_then(|(mut scene, mut driver)| {
                let mut snapshot = std::mem::take(&mut scene.snapshot);
                driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
                driver.settle(&mut snapshot);
                driver.tab_to(3, &mut snapshot)?;
                driver
                    .shell
                    .demo_tablet(crate::shell::TabletDemo::Connected, None);
                driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
                driver
                    .shell
                    .demo_tablet(crate::shell::TabletDemo::Connected, None);
                if empty {
                    driver
                        .shell
                        .demo_tablet(crate::shell::TabletDemo::NotRunning, None);
                }
                driver.settle(&mut snapshot);
                scene.snapshot = snapshot;
                shoot_frame(device, &mut gpu, &mut scene, size)
            }) {
                Ok(frame) => frames.push((name.to_owned(), frame)),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("{name}: {e}"));
                }
            }
        }
    }
    // The skin row's action buttons in Russian, whose labels are the longest.
    if wanted("ru-skin-actions")
        && let Ok(frames) = &mut frames
    {
        match build_in(device, theme, size, "ru").and_then(|(mut scene, mut driver)| {
            let mut snapshot = std::mem::take(&mut scene.snapshot);
            driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
            driver.settle(&mut snapshot);
            driver.tab_to(5, &mut snapshot)?;
            driver.focus_row(Row::Skin, &mut snapshot)?;
            driver.settle(&mut snapshot);
            scene.snapshot = snapshot;
            shoot_frame(device, &mut gpu, &mut scene, size)
        }) {
            Ok(frame) => frames.push(("ru-skin-actions".to_owned(), frame)),
            Err(e) => {
                gpu.destroy(device);
                return Err(format!("ru-skin-actions: {e}"));
            }
        }
    }
    // The panel's text fields: long text, a selection, the highlight of a search's words.
    for language in ["en", "ru"] {
        if wanted_walk("editing")
            && let Ok(frames) = &mut frames
        {
            match editing(device, &mut gpu, theme, size, language) {
                Ok(more) => frames.extend(more),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("editing {language}: {e}"));
                }
            }
        }
    }
    // The shadows, close up: at 1.0 and at a UI scale that is not a whole number.
    if wanted_walk("shadows")
        && let Ok(frames) = &mut frames
    {
        for ui in [1.0, 1.25] {
            match shadows(device, &mut gpu, size, ui) {
                Ok(more) => frames.extend(more),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("shadows {ui}: {e}"));
                }
            }
        }
    }
    // The controls' and the panel's motion, at fixed times after the input that starts it.
    if wanted_walk("motion")
        && let Ok(frames) = &mut frames
    {
        match motion(device, &mut gpu, size) {
            Ok(more) => frames.extend(more),
            Err(e) => {
                gpu.destroy(device);
                return Err(format!("motion: {e}"));
            }
        }
    }
    // The toolbar's quick settings: a slider and a toggle, in the toolbar's own scale.
    if wanted_walk("toolbar")
        && let Ok(frames) = &mut frames
    {
        for (name, row, kind) in [
            (
                "toolbar-slider",
                Row::MasterVolume,
                RowKind::Slider {
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    value: 70.0,
                },
            ),
            (
                "toolbar-toggle",
                Row::MenuMusic,
                RowKind::Toggle { value: true },
            ),
        ] {
            match build(device, theme, size)
                .and_then(|(scene, _)| toolbar_popup(device, &mut gpu, scene, size, row, kind))
            {
                Ok(frame) => frames.push((name.to_owned(), frame)),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("{name}: {e}"));
                }
            }
        }
    }
    if wanted_walk("toolbar")
        && let Ok(frames) = &mut frames
    {
        for language in ["en", "ru"] {
            let shot =
                build_in(device, theme, size, language).and_then(|(mut scene, mut driver)| {
                    let mut snapshot = std::mem::take(&mut scene.snapshot);
                    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
                    driver.settle(&mut snapshot);
                    driver.focus_row(Row::Design, &mut snapshot)?;
                    driver.press(&[KEY_ENTER], &mut snapshot);
                    driver.settle(&mut snapshot);
                    if driver.screen()?.page_section()
                        != Some(slam_ui::settings_screen::DESIGN_SECTION)
                    {
                        return Err("the Design button did not open its page".to_owned());
                    }
                    scene.snapshot = snapshot;
                    scene.clock = driver.now;
                    shoot_frame(device, &mut gpu, &mut scene, size)
                });
            match shot {
                Ok(frame) => frames.push((format!("{language}-design"), frame)),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("{language}-design: {e}"));
                }
            }
        }
        let more = toolbar_variants(device, &mut gpu, theme, size);
        match more {
            Ok(more) => frames.extend(more),
            Err(e) => {
                gpu.destroy(device);
                return Err(format!("toolbar styles: {e}"));
            }
        }
    }
    gpu.destroy(device);
    frames
}

fn mouse(x: f32, y: f32) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseMove { x, y },
    }
}

fn wheel(y: f32) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseWheel { x: 0.0, y },
    }
}

fn button(down: bool) -> InputEvent {
    InputEvent {
        time_ns: 0,
        kind: InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        },
    }
}

/// The draw clock goes on to `to`, drawing a frame at least every 200 ms: the panel, which
/// the shell draws every frame, is never "not drawn" for long (that would be a new opening).
fn advance(
    device: &mut Gl,
    gpu: &mut Gpu,
    scene: &mut Scene,
    size: Extent,
    to: u64,
) -> Result<(), String> {
    const GAP: u64 = 200_000_000;
    while to.saturating_sub(scene.clock) > GAP {
        scene.clock += GAP;
        draw_panel(device, gpu, scene, size)?;
    }
    scene.clock = to;
    draw_panel(device, gpu, scene, size)
}

/// Shoots the scene as it is `after_ms` after `from`, on a clock that does not move.
#[allow(clippy::too_many_arguments)]
fn shoot_at(
    device: &mut Gl,
    gpu: &mut Gpu,
    scene: &mut Scene,
    driver: &mut Driver,
    snapshot: &mut ShellSnapshot,
    size: Extent,
    name: String,
    from: u64,
    after_ms: u64,
) -> Result<(String, Frame), String> {
    scene.snapshot = std::mem::take(snapshot);
    // The first frame after the input is drawn at the input's time, as the shell draws every
    // frame: what animates from the first frame it sees starts there.
    if scene.clock <= from {
        scene.clock = from;
        draw_panel(device, gpu, scene, size)?;
    }
    advance(device, gpu, scene, size, from + after_ms * 1_000_000)?;
    scene.frozen = true;
    let frame = shoot_frame(device, gpu, scene, size).map_err(|e| format!("{name}: {e}"));
    *snapshot = std::mem::take(&mut scene.snapshot);
    let _ = driver;
    Ok((name, frame?))
}

/// The panel opening, and each control's and the page's motion, at fixed times.
fn motion(device: &mut Gl, gpu: &mut Gpu, size: Extent) -> Result<Vec<(String, Frame)>, String> {
    let theme = Theme::default();
    let mut frames = Vec::new();
    // The groups rise one after another as the panel opens.
    {
        let (mut scene, mut driver) = build(device, theme, size)?;
        let mut snapshot = std::mem::take(&mut scene.snapshot);
        driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
        driver.settle(&mut snapshot);
        scene.clock = driver.now;
        let from = driver.now;
        for ms in [0, 100, 200, 350, 600] {
            let name = format!("wave-{ms}");
            frames.push(shoot_at(
                device,
                gpu,
                &mut scene,
                &mut driver,
                &mut snapshot,
                size,
                name,
                from,
                ms,
            )?);
        }
    }
    // The Audio section: a toggle, a slider and a restart row, then the Input section's page.
    let (mut scene, mut driver) = build(device, theme, size)?;
    let mut snapshot = std::mem::take(&mut scene.snapshot);
    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    scene.clock = driver.now;
    // Let the wave end, then go to the section on the draw clock's pace too.
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + 1_200_000_000)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    // The update clock catches up with the draw clock.
    driver.now = scene.clock;
    driver.tab_to(1, &mut snapshot)?;
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    // The toggle.
    driver.focus_page_row(Row::MenuMusic, &mut snapshot)?;
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[key(KEY_ENTER, true)], &mut snapshot);
    driver.tick(&[key(KEY_ENTER, false)], &mut snapshot);
    for ms in [60, 100, 160] {
        let name = format!("toggle-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            from,
            ms,
        )?);
    }
    // The slider: grab, drag, let go.
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let row = Row::MasterVolume as usize;
    let track = {
        let screen = driver.screen()?;
        let layout = slam_ui::settings_screen::panel::panel_layout(
            size.width as f32,
            size.height as f32,
            &scene.theme,
        )
        .scrolled(screen.shown_scroll());
        layout.slider(screen.slot(row), screen.grow(row)).track
    };
    let [x, y] = track.centre();
    driver.tick(&[mouse(x, y)], &mut snapshot);
    driver.settle(&mut snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[button(true)], &mut snapshot);
    driver.tick(&[mouse(x + track.width * 0.1, y)], &mut snapshot);
    if !matches!(
        driver.screen()?.widget(row),
        Some(slam_ui::settings_screen::RowWidget::Slider(slider)) if slider.is_dragging()
    ) {
        return Err("the master volume slider was not grabbed".into());
    }
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "slider-grab".to_owned(),
        from,
        200,
    )?);
    let released = scene.clock + STEP_NS;
    driver.now = driver.now.max(scene.clock);
    driver.tick(&[button(false)], &mut snapshot);
    for ms in [80, 130, 400] {
        let name = format!("slider-release-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            released,
            ms,
        )?);
    }
    // The slider is changed and has the focus: the reset button, idle, pointed at, held.
    driver.settle(&mut snapshot);
    driver.tick(&[mouse(0.0, 0.0)], &mut snapshot);
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[], &mut snapshot);
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "reset-idle".to_owned(),
        from,
        300,
    )?);
    let (reset, on_row) = {
        let screen = driver.screen()?;
        // The master volume is the changed row; the pointer on it gives it the focus.
        let row = Row::MasterVolume as usize;
        let layout = slam_ui::settings_screen::panel::panel_layout(
            size.width as f32,
            size.height as f32,
            &scene.theme,
        )
        .scrolled(screen.shown_scroll());
        let band = layout.row_cells(screen.slot(row), screen.cells(row));
        (
            layout
                .reset_pill(screen.slot(row), screen.cells(row))
                .centre(),
            [band.x + 60.0, band.y + band.height / 2.0],
        )
    };
    // The pointer comes on the row: the pill slides out of the card's edge.
    driver.now = driver.now.max(scene.clock);
    let from = driver.now + STEP_NS;
    driver.tick(&[mouse(on_row[0], on_row[1])], &mut snapshot);
    for ms in [60, 300] {
        let name = format!("reset-slide-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            from,
            ms,
        )?);
    }
    driver.now = driver.now.max(scene.clock);
    let from = driver.now + STEP_NS;
    driver.tick(&[mouse(reset[0], reset[1])], &mut snapshot);
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "reset-hover".to_owned(),
        from,
        250,
    )?);
    let from = scene.clock + STEP_NS;
    driver.now = driver.now.max(scene.clock);
    driver.tick(&[button(true)], &mut snapshot);
    for ms in [250, 550, 1500] {
        let name = format!("reset-hold-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            from,
            ms,
        )?);
    }
    driver.now = driver.now.max(scene.clock);
    driver.tick(&[button(false), mouse(0.0, 0.0)], &mut snapshot);
    driver.settle(&mut snapshot);
    // A restart row changes: its badge flashes.
    driver.focus_row(Row::Intro, &mut snapshot)?;
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[key(KEY_ENTER, true)], &mut snapshot);
    driver.tick(&[key(KEY_ENTER, false)], &mut snapshot);
    for ms in [60, 150] {
        let name = format!("restart-flash-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            from,
            ms,
        )?);
    }
    // Another section: the marker slides and the list scrolls.
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tab_to(3, &mut snapshot)?;
    let first = frames.len();
    let _ = first;
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "section-100".to_owned(),
        from,
        100,
    )?);
    // The key bindings page slides in.
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[key(KEY_ENTER, true)], &mut snapshot);
    driver.tick(&[key(KEY_ENTER, false)], &mut snapshot);
    for ms in [60, 125, 200] {
        let name = format!("page-open-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            from,
            ms,
        )?);
    }
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[key(KEY_ESCAPE, true)], &mut snapshot);
    driver.tick(&[key(KEY_ESCAPE, false)], &mut snapshot);
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "page-close-100".to_owned(),
        from,
        100,
    )?);
    // The skin list: open (the check on the selected skin, the field's height), scrolled
    // by a row mid-animation, and right after it closes (no ring left behind).
    driver.settle(&mut snapshot);
    driver.focus_row(Row::Skin, &mut snapshot)?;
    driver.press(&[KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[], &mut snapshot);
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "skin-open-check".to_owned(),
        from,
        400,
    )?);
    driver.now = driver.now.max(scene.clock);
    let from = driver.now + STEP_NS;
    for _ in 0..8 {
        driver.tick(&[key(KEY_DOWN, true)], &mut snapshot);
        driver.tick(&[key(KEY_DOWN, false)], &mut snapshot);
    }
    let from = from.max(driver.now - 16 * STEP_NS);
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "skin-scroll-60".to_owned(),
        from,
        60,
    )?);
    driver.now = driver.now.max(scene.clock);
    let from = driver.now + STEP_NS;
    driver.tick(&[key(KEY_ESCAPE, true)], &mut snapshot);
    driver.tick(&[key(KEY_ESCAPE, false)], &mut snapshot);
    for ms in [60, 300] {
        let name = format!("skin-close-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            from,
            ms,
        )?);
    }
    // A search starts: the result counts on the strip's icons pop in; it ends, they fade.
    driver.settle(&mut snapshot);
    scene.snapshot = std::mem::take(&mut snapshot);
    advance(device, gpu, &mut scene, size, driver.now + STEP_NS)?;
    snapshot = std::mem::take(&mut scene.snapshot);
    let from = driver.now + STEP_NS;
    driver.tick(&[typed("hit")?], &mut snapshot);
    for ms in [50, 110, 600] {
        let name = format!("badge-pop-{ms}");
        frames.push(shoot_at(
            device,
            gpu,
            &mut scene,
            &mut driver,
            &mut snapshot,
            size,
            name,
            from,
            ms,
        )?);
    }
    driver.now = driver.now.max(scene.clock);
    let from = driver.now + STEP_NS;
    driver.tick(&[key(KEY_ESCAPE, true)], &mut snapshot);
    driver.tick(&[key(KEY_ESCAPE, false)], &mut snapshot);
    frames.push(shoot_at(
        device,
        gpu,
        &mut scene,
        &mut driver,
        &mut snapshot,
        size,
        "badge-fade-90".to_owned(),
        from,
        90,
    )?);
    Ok(frames)
}

/// The toolbar with the popup of the pinned `row` open, drawn over a plain background.
fn toolbar_popup(
    device: &mut Gl,
    gpu: &mut Gpu,
    mut scene: Scene,
    size: Extent,
    row: Row,
    kind: RowKind,
) -> Result<Frame, String> {
    let registry = Arc::new(FontRegistry::with_builtin());
    let labels = ToolbarLabels {
        settings: "Settings".to_owned(),
        home: "Home".to_owned(),
        player: "Player".to_owned(),
        nothing_playing: "Nothing is playing".to_owned(),
        ..ToolbarLabels::default()
    };
    let mut view = ToolbarView::new(registry, scene.theme, &labels);
    view.lay_out_for(size.width as f32, size.height as f32);
    let mut bar = Toolbar::new();
    bar.set_pins(&[row as u16]);
    bar.show_popup(0, widget_of(kind), 0);
    scene.toolbar = Some((view, bar.frame(true, 12 * 60 + 51)));
    shoot_frame(device, gpu, &mut scene, size)
}

fn toolbar_variants(
    device: &mut Gl,
    gpu: &mut Gpu,
    theme: Theme,
    size: Extent,
) -> Result<Vec<(String, Frame)>, String> {
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    let text = |key| localizer.format(key, None).into_owned();
    let labels = ToolbarLabels {
        settings: text("toolbar-settings"),
        home: text("toolbar-home"),
        player: text("toolbar-player"),
        nothing_playing: text("player-nothing-playing"),
        pinned: text("toolbar-pinned"),
        edit_pins: text("toolbar-edit-pins"),
        notifications: text("toolbar-notifications"),
        source_menu: text("player-source-menu-music"),
        value_on: text("toolbar-value-on"),
        value_off: text("toolbar-value-off"),
        panel: slam_ui::toolbar::PanelLabels::from_localizer(&localizer),
    };
    let settings = Settings::default();
    let rows = Rows::new(&settings);
    let pins = [Row::MasterVolume, Row::MenuMusic, Row::GlobalOffset];
    let widgets =
        std::array::from_fn::<_, MAX_PINS, _>(|pin| rows.pin_widget(*pins.get(pin)?, &settings));
    let mut shots = Vec::new();
    for (name, toolbar_style, pinned_style) in [
        ("solid-icons", ToolbarStyle::Solid, PinnedStyle::Icons),
        ("glass-chips", ToolbarStyle::Glass, PinnedStyle::Chips),
        ("floating-menu", ToolbarStyle::Floating, PinnedStyle::Menu),
        ("fade-slider", ToolbarStyle::Fade, PinnedStyle::Slider),
    ] {
        let theme = Theme {
            toolbar_style,
            pinned_style,
            ..theme
        };
        let (mut scene, _) = build(device, theme, size)?;
        let mut view = ToolbarView::new(Arc::clone(&registry), theme, &labels);
        let (width, height) = (size.width as f32, size.height as f32);
        view.lay_out_for(width, height);
        let mut bar = Toolbar::new();
        bar.set_pins(&pins.map(|row| row as u16));
        if pinned_style == PinnedStyle::Menu {
            bar.show_pin_menu(widgets, 0);
        }
        let mut frame = bar.frame(true, 13 * 60 + 58);
        frame.pin_widgets = widgets;
        frame.unread_notifications = 3;
        if pinned_style == PinnedStyle::Slider {
            frame.slider_pins = widgets.map(|widget| {
                matches!(widget, Some(slam_ui::settings_screen::RowWidget::Slider(_)))
            });
            let layout =
                ToolbarLayout::with_sliders(width, height, &theme, pins.len(), frame.slider_pins);
            assert!(layout.pins()[0].width > layout.pins()[0].height);
        }
        scene.toolbar = Some((view, frame));
        shots.push((
            format!("toolbar-{name}"),
            shoot_frame(device, gpu, &mut scene, size)?,
        ));
    }
    Ok(shots)
}

#[test]
#[ignore = "needs headless OpenGL"]
fn sounds_page_frames() {
    use crate::menu_sounds::MenuSound;
    use crate::settings::SoundSource;
    let size = Extent::new(1920, 1080);
    let shots = with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let mut shots = Vec::new();
            for language in ["ru", "en"] {
                for step in ["button", "open", "file"] {
                    let (mut scene, mut driver) =
                        build_in(device, Theme::default(), size, language)?;
                    let mut snapshot = std::mem::take(&mut scene.snapshot);
                    driver.shell.disable_tablet_daemon();
                    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
                    driver.focus_row(Row::Sounds, &mut snapshot)?;
                    if step != "button" {
                        driver.press(&[KEY_ENTER], &mut snapshot);
                    }
                    match step {
                        "open" => driver.shell.demo_sounds(MenuSound::Click, |audio| {
                            audio.edit_sound("hover", |s| s.on = false);
                            audio.edit_sound("click", |s| {
                                s.volume = 1.2;
                                s.pitch = -2.0;
                            });
                        }),
                        "file" => driver.shell.demo_sounds(MenuSound::SelectCard, |audio| {
                            audio.edit_sound("select-card", |s| {
                                s.source = Some(SoundSource::File);
                                s.file = Some("my-click.wav".to_owned());
                                s.volume = 0.8;
                            });
                            for name in ["play", "random"] {
                                audio.edit_sound(name, |s| s.source = Some(SoundSource::Skin));
                            }
                        }),
                        _ => {}
                    }
                    driver.settle(&mut snapshot);
                    if step == "file" {
                        driver.tick(&[mouse(HOVER_AT.0, HOVER_AT.1)], &mut snapshot);
                        driver.tick(&[wheel(-32.0)], &mut snapshot);
                        driver.settle(&mut snapshot);
                    }
                    scene.snapshot = snapshot;
                    scene.clock = driver.now;
                    let shot = shoot_frame(device, &mut gpu, &mut scene, size)?;
                    shots.push((format!("{language}-sounds-{step}"), shot));
                }
            }
            Ok(shots)
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
    let out =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, shot) in shots {
        shot.write_png(&out.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "needs headless OpenGL"]
fn toolbar_refinement_frames() {
    let size = Extent::new(1280, 720);
    let shots = with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let mut shots = Vec::new();
            for (name, row) in [
                ("design-button", Row::Design),
                ("tablet-button-disconnected", Row::ConfigureTablet),
                ("design-toolbar-size", Row::ToolbarShadowStrength),
                ("ru-skin-actions", Row::SkinActions),
            ] {
                let (mut scene, mut driver) = build_in(device, Theme::default(), size, "ru")?;
                let mut snapshot = std::mem::take(&mut scene.snapshot);
                driver.shell.disable_tablet_daemon();
                driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
                if row == Row::ConfigureTablet {
                    driver
                        .shell
                        .demo_tablet(crate::shell::TabletDemo::NoTablet, None);
                }
                if row == Row::ToolbarShadowStrength {
                    driver.focus_row(Row::Design, &mut snapshot)?;
                    driver.press(&[KEY_ENTER], &mut snapshot);
                    driver.focus_page_row(row, &mut snapshot)?;
                } else {
                    driver.focus_row(row, &mut snapshot)?;
                }
                driver.settle(&mut snapshot);
                scene.snapshot = snapshot;
                scene.clock = driver.now;
                shots.push((name, shoot_frame(device, &mut gpu, &mut scene, size)?));
            }
            let theme = Theme {
                toolbar_style: ToolbarStyle::Floating,
                toolbar_height: 68.0,
                toolbar_icon_share: 0.7,
                toolbar_floating_margins: [26.0, 64.0, 28.0, 20.0],
                background: Color::rgb(0.28, 0.22, 0.33),
                ..Theme::default()
            };
            let (mut scene, _) = build_in(device, theme, size, "ru")?;
            let registry = Arc::new(FontRegistry::with_builtin());
            let frame = ToolbarFrame {
                visible: true,
                bar_hover: true,
                clock: 13 * 60 + 58,
                ..ToolbarFrame::default()
            };
            scene.toolbar = Some((
                ToolbarView::new(registry, theme, &ToolbarLabels::default()),
                frame,
            ));
            shots.push((
                "toolbar-floating-adjusted",
                shoot_frame(device, &mut gpu, &mut scene, size)?,
            ));
            Ok(shots)
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
    let out =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, shot) in shots {
        shot.write_png(&out.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "needs headless OpenGL"]
fn toolbar_pin_customization_frames() {
    let size = Extent::new(1280, 720);
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&output).unwrap();
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let registry = Arc::new(FontRegistry::with_builtin());
            let localizer = Localizer::builtin().map_err(|error| error.to_string())?;
            localizer
                .set_language("ru")
                .map_err(|error| error.to_string())?;
            let label = |key| localizer.format(key, None).into_owned();
            let labels = ToolbarLabels {
                pinned: label("toolbar-pinned"),
                edit_pins: label("toolbar-edit-pins"),
                value_on: label("toolbar-value-on"),
                value_off: label("toolbar-value-off"),
                ..ToolbarLabels::default()
            };
            let pins = [Row::GlobalOffset, Row::MenuMusicVolume, Row::MenuMusic];
            let theme = Theme {
                background: Color::rgb(0.24, 0.125, 0.20),
                ..Theme::default()
            };
            let mut settings = Settings::default();
            settings.general.pinned_settings = pins.map(|row| row.name().to_owned()).into();
            let rows = Rows::new(&settings);
            let mut bar = Toolbar::new();
            bar.set_pins(&pins.map(|row| row as u16));
            bar.show_pin_menu(
                std::array::from_fn(|i| rows.pin_widget(*pins.get(i)?, &settings)),
                0,
            );
            let (width, height) = (size.width as f32, size.height as f32);
            for (name, style, hover, pulse) in [
                ("toolbar-default-pins", ToolbarStyle::Solid, false, false),
                ("toolbar-glass-verified", ToolbarStyle::Glass, false, false),
                (
                    "toolbar-fade-idle-verified",
                    ToolbarStyle::Fade,
                    false,
                    false,
                ),
                (
                    "toolbar-fade-hover-verified",
                    ToolbarStyle::Fade,
                    true,
                    false,
                ),
                ("toolbar-pin-pulse", ToolbarStyle::Solid, false, true),
            ] {
                let theme = Theme {
                    toolbar_style: style,
                    ..theme
                };
                let (mut scene, _) = build_in(device, theme, size, "ru")?;
                let mut frame = bar.frame(true, 13 * 60 + 58);
                frame.bar_hover = hover;
                frame.pin_icons = std::array::from_fn(|pin| Some(pins.get(pin)?.pin_icons()[0]));
                if pulse {
                    frame.pin_pulse = Some((pins[0] as u16, 950_000_000));
                    scene.clock = 1_000_000_000;
                    scene.frozen = true;
                }
                scene.toolbar = Some((
                    ToolbarView::new(Arc::clone(&registry), theme, &labels),
                    frame,
                ));
                shoot_frame(device, &mut gpu, &mut scene, size)?
                    .write_png(&output.join(format!("{name}.png")))
                    .map_err(|err| err.to_string())?;
            }
            let icons_theme = Theme { pinned_style: PinnedStyle::Icons, ..theme };
            let (mut card_scene, _) = build_in(device, icons_theme, size, "ru")?;
            bar.close_popup();
            bar.show_popup(0, rows.pin_widget(pins[0], &settings).unwrap(), 0);
            let mut card = bar.frame(true, 13 * 60 + 58);
            card.pin_icons[0] = Some(pins[0].pin_icons()[0]);
            card_scene.toolbar = Some((ToolbarView::new(Arc::clone(&registry), icons_theme, &labels), card));
            shoot_frame(device, &mut gpu, &mut card_scene, size)?
                .write_png(&output.join("toolbar-anchored-card.png"))
                .map_err(|err| err.to_string())?;
            let (mut scene, _) = build_in(device, theme, size, "ru")?;
            let mut driver = Driver {
                shell: ShellState::new(theme, width, height, 1.0)
                    .with_settings(settings)
                    .with_fonts(Arc::clone(&registry)),
                now: 0,
            };
            driver.shell.disable_tablet_daemon();
            driver.shell.set_localizer(Arc::new(localizer));
            let layout = ToolbarLayout::new(width, height, &theme, pins.len());
            let [x, y] = layout.pin_menu.unwrap().centre();
            let mut snapshot = ShellSnapshot::default();
            driver.tick(&[mouse(x, y), button(true), button(false)], &mut snapshot);
            let [x, y] = layout.pin_editor_button(0.0).centre();
            driver.tick(&[mouse(x, y), button(true), button(false)], &mut snapshot);
            driver.settle(&mut snapshot);
            assert_eq!(
                driver.screen()?.page_section(),
                Some(slam_ui::settings_screen::DESIGN_SECTION)
            );
            scene.toolbar = Some((ToolbarView::new(registry, theme, &labels), snapshot.toolbar));
            scene.snapshot = snapshot;
            scene.clock = driver.now;
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("design-toolbar-editor.png"))
                .map_err(|err| err.to_string())?;
            // An item held in the miniature: it follows the pointer, the grid shows and the
            // neighbours part (ADR-0235).
            let mut snapshot = std::mem::take(&mut scene.snapshot);
            let editor = driver.shell.editor_layout(driver.now).expect("the editor");
            let [x, y] = editor.bar.settings.centre();
            let reach = 0.5 * editor.bar.bar.width;
            driver.tick(
                &[mouse(x, y), button(true), mouse(x + reach, y + 5.0)],
                &mut snapshot,
            );
            scene.snapshot = snapshot.clone();
            scene.clock = driver.now + 60_000_000;
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("design-toolbar-editor-dragging.png"))
                .map_err(|err| err.to_string())?;
            driver.tick(&[key(KEY_ESCAPE, true)], &mut snapshot);
            scene.snapshot = std::mem::take(&mut snapshot);
            scene.clock = driver.now;
            let mut snapshot = std::mem::take(&mut scene.snapshot);
            let one_third = Theme::ns(scene.theme.settings_page_ms) / 3;
            scene.frozen = true;
            scene.clock += FRAME_NS;
            driver.press(&[KEY_ESCAPE], &mut snapshot);
            scene.snapshot = snapshot.clone();
            shoot_frame(device, &mut gpu, &mut scene, size)?;
            scene.clock += one_third;
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("design-toolbar-leaving.png"))
                .map_err(|err| err.to_string())?;

            driver.focus_row(Row::Design, &mut snapshot)?;
            driver.settle(&mut snapshot);
            scene.snapshot = snapshot.clone();
            scene.clock += SETTLE_NS;
            shoot_frame(device, &mut gpu, &mut scene, size)?;
            driver.press(&[KEY_ENTER], &mut snapshot);
            driver.settle(&mut snapshot);
            scene.snapshot = snapshot.clone();
            scene.clock += FRAME_NS;
            shoot_frame(device, &mut gpu, &mut scene, size)?;
            scene.clock += one_third;
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("design-toolbar-entering.png"))
                .map_err(|err| err.to_string())?;

            driver.press(&[KEY_ESCAPE], &mut snapshot);
            driver.focus_row(Row::ResetAll, &mut snapshot)?;
            driver.settle(&mut snapshot);
            driver.now = driver.now.max(scene.clock + SETTLE_NS);
            let row = Row::ResetAll as usize;
            let panel = &snapshot.panel.as_ref().unwrap().settings;
            let bounds = slam_ui::settings_screen::panel::panel_layout(width, height, &theme)
                .scrolled(panel.scroll)
                .button_g(usize::from(panel.slots[row]), panel.grow[row]);
            let [x, y] = bounds.centre();
            driver.tick(&[mouse(x, y), button(true)], &mut snapshot);
            let held_at = driver.now;
            driver.tick(&[], &mut snapshot);
            assert!(matches!(snapshot.panel.as_ref().unwrap().settings.widgets[row], slam_ui::settings_screen::RowWidget::Hold(button) if button.is_pressed()));
            scene.snapshot = snapshot;
            scene.clock = held_at + 100_000_000;
            scene.settings.disable_wave();
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("ru-reset-held.png"))
                .map_err(|err| err.to_string())?;
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

#[test]
#[ignore = "needs headless OpenGL"]
fn toolbar_and_skin_preview_motion_frames() {
    let size = Extent::new(1920, 1080);
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&output).unwrap();
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let registry = Arc::new(FontRegistry::with_builtin());
            let localizer = Localizer::builtin().map_err(|error| error.to_string())?;
            localizer
                .set_language("ru")
                .map_err(|error| error.to_string())?;
            let label = |key| localizer.format(key, None).into_owned();
            let labels = ToolbarLabels {
                pinned: label("toolbar-pinned"),
                edit_pins: label("toolbar-edit-pins"),
                value_on: label("toolbar-value-on"),
                value_off: label("toolbar-value-off"),
                ..ToolbarLabels::default()
            };
            let base = Theme {
                background: Color::rgb(0.24, 0.125, 0.20),
                ..Theme::default()
            };
            let mut settings = Settings::default();
            settings.timing.global_offset_ms = -5.0;
            settings.audio.menu_music_volume = 0.3;
            let rows = Rows::new(&settings);
            let (width, height) = (size.width as f32, size.height as f32);
            for (file, style, look, selected) in [
                (
                    "toolbar-compact-icons",
                    PinnedStyle::Icons,
                    ToolbarStyle::Solid,
                    Row::GlobalOffset,
                ),
                (
                    "toolbar-compact-chips",
                    PinnedStyle::Chips,
                    ToolbarStyle::Glass,
                    Row::Skin,
                ),
                (
                    "toolbar-compact-menu",
                    PinnedStyle::Menu,
                    ToolbarStyle::Floating,
                    Row::MenuMusicVolume,
                ),
                (
                    "toolbar-compact-inline",
                    PinnedStyle::Slider,
                    ToolbarStyle::Fade,
                    Row::MenuMusicVolume,
                ),
            ] {
                let theme = Theme {
                    pinned_style: style,
                    toolbar_style: look,
                    ..base
                };
                let (mut scene, _) = build_in(device, theme, size, "ru")?;
                let pins = [
                    Row::GlobalOffset,
                    Row::MenuMusicVolume,
                    Row::Skin,
                    Row::MenuMusic,
                ];
                let i = pins.iter().position(|row| *row == selected).unwrap();
                let widgets = std::array::from_fn::<_, MAX_PINS, _>(|pin| {
                    rows.pin_widget(*pins.get(pin)?, &settings)
                });
                let mut bar = Toolbar::new();
                bar.set_pins(&pins.map(|row| row as u16));
                bar.set_menu_label_width(slam_ui::toolbar::pin_menu_label_width(
                    Arc::clone(&registry),
                    &theme,
                    &labels.pinned,
                ));
                if style == PinnedStyle::Menu {
                    bar.show_pin_menu(widgets, 0);
                } else {
                    bar.show_popup(i, widgets[i].unwrap(), 0);
                }
                let mut frame = bar.frame(true, 13 * 60 + 58);
                frame.pin_widgets = widgets;
                frame.pin_icons = std::array::from_fn(|pin| Some(pins.get(pin)?.pin_icons()[0]));
                if style == PinnedStyle::Slider {
                    frame.slider_pins = widgets.map(|widget| {
                        matches!(widget, Some(slam_ui::settings_screen::RowWidget::Slider(_)))
                    });
                }
                scene.toolbar = Some((
                    ToolbarView::new(Arc::clone(&registry), theme, &labels),
                    frame,
                ));
                shoot_frame(device, &mut gpu, &mut scene, size)?
                    .write_png(&output.join(format!("{file}.png")))
                    .map_err(|error| error.to_string())?;
                if style == PinnedStyle::Menu {
                    let toolbar = scene.toolbar.as_mut().unwrap();
                    let layout = ToolbarLayout::with_order(
                        width,
                        height,
                        &theme,
                        pins.len(),
                        frame.slider_pins,
                        frame.pin_menu_label_width,
                        &slam_ui::toolbar::ToolbarOrder::new([], pins.len()),
                    );
                    let start = layout.pin_menu.unwrap().centre();
                    toolbar.1.pin_menu_since_ns = None;
                    toolbar.1.drag = Some((
                        slam_ui::toolbar::Target::PinMenu,
                        start,
                        [width * 0.48, start[1] + 74.0],
                    ));
                    shoot_frame(device, &mut gpu, &mut scene, size)?
                        .write_png(&output.join("toolbar-dragged-menu.png"))
                        .map_err(|error| error.to_string())?;
                }
            }

            let (mut scene, mut driver) = build_in(device, base, size, "ru")?;
            let mut settings = std::mem::take(&mut scene.snapshot);
            driver.press(&[KEY_DOWN, KEY_ENTER], &mut settings);
            driver.focus_row(Row::Skin, &mut settings)?;
            driver.settle(&mut settings);
            scene.snapshot = settings;
            scene.settings.disable_wave();
            let folder = crate::default_skin::dir().map_err(|error| error.to_string())?;
            let skin = slam_skin::Skin::load_default(&folder).map_err(|error| error.to_string())?;
            let chain = slam_skin::SkinChain::new(None, skin);
            let (mut requests, uploads) =
                slam_render::upload::texture_loader(&TextureLoaderConfig {
                    max_textures: crate::skin_preview::MAX_PREVIEW_TEXTURES,
                    request_capacity: 4 * crate::skin_preview::IMAGES,
                    ..TextureLoaderConfig::new(device.limits())
                })
                .map_err(|error| error.to_string())?;
            let first = crate::skin_preview::load_chain(&mut requests, &chain);
            let mut second = crate::skin_preview::load_chain(&mut requests, &chain);
            second.combo = [[0.35, 0.55, 1.0, 1.0], [1.0, 0.5, 0.25, 1.0]];
            assert!(first.circle.is_some() && second.circle.is_some());
            scene.preview = PreviewView::new(Some(uploads), None);
            let start = Instant::now();
            while !scene.preview.uploads_ready(&first) || !scene.preview.uploads_ready(&second) {
                if start.elapsed() >= LOAD_TIMEOUT {
                    return Err("skin preview uploads timed out".to_owned());
                }
                scene.preview.process(device, &mut gpu.textures);
                std::thread::sleep(Duration::from_millis(2));
            }
            scene.snapshot.skin_preview = first;
            scene.clock = driver.now;
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("skin-preview-first.png"))
                .map_err(|error| error.to_string())?;
            scene.snapshot.skin_preview = second;
            scene.frozen = true;
            scene.clock += FRAME_NS;
            shoot_frame(device, &mut gpu, &mut scene, size)?;
            let half = Theme::ns(base.control_slide_ms * 1.65) / 2;
            scene.clock += half;
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("skin-preview-crossfade.png"))
                .map_err(|error| error.to_string())?;
            scene.clock += half + FRAME_NS;
            shoot_frame(device, &mut gpu, &mut scene, size)?
                .write_png(&output.join("skin-preview-second.png"))
                .map_err(|error| error.to_string())?;
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

#[test]
#[ignore = "needs headless OpenGL"]
fn toolbar_live_pin_frames_in_both_languages() {
    let size = Extent::new(1280, 720);
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&output).unwrap();
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let registry = Arc::new(FontRegistry::with_builtin());
            for language in ["en", "ru"] {
                let (width, height) = (size.width as f32, size.height as f32);
                let mut settings = Settings::default();
                settings.general.pinned_settings = [Row::CursorSize, Row::Skin]
                    .map(|row| row.name().to_owned())
                    .into();
                settings.general.toolbar_shadow_strength = 0.8;
                let theme = crate::shell::interface_theme(&settings, settings.general.menu_scale);
                let (mut scene, built) = build_in(device, theme, size, language)?;
                let skins = built.shell.rows().skins().to_vec();
                let localizer = Arc::new(Localizer::builtin().map_err(|error| error.to_string())?);
                localizer
                    .set_language(language)
                    .map_err(|error| error.to_string())?;
                let label = |key| localizer.format(key, None).into_owned();
                let labels = ToolbarLabels {
                    pinned: label("toolbar-pinned"),
                    edit_pins: label("toolbar-edit-pins"),
                    ..ToolbarLabels::default()
                };
                let mut driver = Driver {
                    shell: ShellState::new(theme, width, height, 1.0)
                        .with_settings(settings)
                        .with_skins(skins)
                        .with_fonts(Arc::clone(&registry)),
                    now: 0,
                };
                driver.shell.disable_tablet_daemon();
                driver.shell.set_localizer(localizer);
                let mut snapshot = ShellSnapshot::default();
                let label_width = slam_ui::toolbar::pin_menu_label_width(
                    Arc::clone(&registry),
                    &theme,
                    &labels.pinned,
                );
                let layout = ToolbarLayout::with_order(
                    width,
                    height,
                    &theme,
                    2,
                    [false; MAX_PINS],
                    label_width,
                    &slam_ui::toolbar::ToolbarOrder::new([], 2),
                );
                let [x, y] = layout.pin_menu.unwrap().centre();
                driver.tick(&[mouse(x, y), button(true), button(false)], &mut snapshot);
                let [x, y] = layout.row(1, 0.0).widget(0).centre();
                driver.tick(&[mouse(x, y), button(true), button(false)], &mut snapshot);
                assert!(matches!(snapshot.toolbar.pin_widgets[1],
                    Some(slam_ui::settings_screen::RowWidget::Dropdown(value)) if value.is_open()));
                driver.settle(&mut snapshot);
                scene.clock = driver.now;
                scene.frozen = false;
                scene.toolbar = Some((
                    ToolbarView::new(Arc::clone(&registry), theme, &labels),
                    snapshot.toolbar,
                ));
                let save = |device: &mut Gl, gpu: &mut Gpu, scene: &mut Scene, name| {
                    shoot_frame(device, gpu, scene, size)?
                        .write_png(&output.join(format!("{name}-{language}.png")))
                        .map_err(|err| err.to_string())
                };
                save(device, &mut gpu, &mut scene, "pinned-skin-list")?;
                scene.frozen = true;
                driver.now = driver.now.max(scene.clock + STEP_NS);
                driver.tick(
                    &[
                        key(KEY_LEFT_CTRL, true),
                        key(KEY_LEFT_SHIFT, true),
                        key(KEY_RIGHT, true),
                        key(KEY_RIGHT, false),
                        key(KEY_LEFT_SHIFT, false),
                        key(KEY_LEFT_CTRL, false),
                    ],
                    &mut snapshot,
                );
                scene.toolbar.as_mut().unwrap().1 = snapshot.toolbar;
                advance(device, &mut gpu, &mut scene, size, driver.now)?;
                scene.clock += 30_000_000;
                save(device, &mut gpu, &mut scene, "pinned-skin-change")?;
                driver.now = driver.now.max(scene.clock + STEP_NS);
                driver.press(&[KEY_ESCAPE], &mut snapshot);
                scene.toolbar.as_mut().unwrap().1 = snapshot.toolbar;
                advance(device, &mut gpu, &mut scene, size, driver.now)?;
                scene.clock += Theme::ns(theme.toolbar_popup_open_ms) / 3;
                save(device, &mut gpu, &mut scene, "pinned-skin-list-closing")?;

                let [x, y] = layout.pin_editor_button(0.0).centre();
                driver.tick(&[mouse(x, y), button(true), button(false)], &mut snapshot);
                driver.settle(&mut snapshot);
                scene.toolbar.as_mut().unwrap().1 = snapshot.toolbar;
                scene.clock = driver.now;
                scene.snapshot = snapshot.clone();
                scene.frozen = false;
                save(device, &mut gpu, &mut scene, "toolbar-icon-chooser")?;

                driver.focus_page_row(Row::ToolbarShadowStrength, &mut snapshot)?;
                driver.settle(&mut snapshot);
                scene.clock = driver.now;
                scene.snapshot = snapshot.clone();
                scene.frozen = false;
                save(device, &mut gpu, &mut scene, "design-row-reset")?;

                driver.press(&[KEY_ESCAPE], &mut snapshot);
                driver.focus_row(Row::Skin, &mut snapshot)?;
                driver.press(&[KEY_ENTER], &mut snapshot);
                driver.settle(&mut snapshot);
                scene.clock = driver.now;
                scene.snapshot = snapshot;
                save(device, &mut gpu, &mut scene, "settings-skin-list")?;
            }
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

#[test]
#[ignore = "needs headless OpenGL"]
fn the_toolbar_size_controls_and_adaptive_chips_render_in_both_languages() {
    let size = Extent::new(1280, 720);
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&output).unwrap();
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let registry = Arc::new(FontRegistry::with_builtin());
            for language in ["en", "ru"] {
                let localizer = Arc::new(Localizer::builtin().map_err(|error| error.to_string())?);
                localizer
                    .set_language(language)
                    .map_err(|error| error.to_string())?;
                let label = |key| localizer.format(key, None).into_owned();
                let labels = ToolbarLabels {
                    pinned: label("toolbar-pinned"),
                    edit_pins: label("toolbar-edit-pins"),
                    value_on: label("toolbar-value-on"),
                    value_off: label("toolbar-value-off"),
                    ..ToolbarLabels::default()
                };
                for (name, height) in [("default-chips", 40.0), ("low-chips", 28.0)] {
                    let mut settings = Settings::default();
                    settings.general.pinned_style = PinnedStyle::Chips;
                    settings.general.toolbar_height = height;
                    settings.general.pinned_settings =
                        [Row::Skin, Row::MenuMusic, Row::MasterVolume]
                            .map(|row| row.name().to_owned())
                            .into();
                    let theme =
                        crate::shell::interface_theme(&settings, settings.general.menu_scale);
                    let (mut scene, built) = build_in(device, theme, size, language)?;
                    let skins = built.shell.rows().skins().to_vec();
                    settings.skin.name = skins.first().cloned();
                    let [width, height] = [size.width as f32, size.height as f32];
                    let mut driver = Driver {
                        shell: ShellState::new(theme, width, height, 1.0)
                            .with_settings(settings)
                            .with_skins(skins)
                            .with_fonts(Arc::clone(&registry)),
                        now: 0,
                    };
                    driver.shell.disable_tablet_daemon();
                    driver.shell.set_localizer(Arc::clone(&localizer));
                    let mut snapshot = ShellSnapshot::default();
                    driver.settle(&mut snapshot);
                    assert!(
                        snapshot.toolbar.pin_chip_widths[0] > snapshot.toolbar.pin_chip_widths[1]
                    );
                    scene.clock = driver.now;
                    scene.toolbar = Some((
                        ToolbarView::new(Arc::clone(&registry), theme, &labels),
                        snapshot.toolbar,
                    ));
                    shoot_frame(device, &mut gpu, &mut scene, size)?
                        .write_png(&output.join(format!("{name}-{language}.png")))
                        .map_err(|error| error.to_string())?;
                    if name == "default-chips" {
                        let head = ToolbarLayout::new(width, height, &theme, 3);
                        let [x, y] = head.settings.centre();
                        driver.tick(&[mouse(x, y), button(true), button(false)], &mut snapshot);
                        driver.focus_row(Row::Design, &mut snapshot)?;
                        driver.press(&[KEY_ENTER], &mut snapshot);
                        driver.focus_page_row(Row::ToolbarPopupHeight, &mut snapshot)?;
                        driver.settle(&mut snapshot);
                        scene.clock = driver.now;
                        scene.snapshot = snapshot;
                        shoot_frame(device, &mut gpu, &mut scene, size)?
                            .write_png(&output.join(format!("pin-size-controls-{language}.png")))
                            .map_err(|error| error.to_string())?;
                    }
                }
            }
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

#[test]
#[ignore = "needs headless OpenGL"]
fn toolbar_style_and_throw_motion_frames() {
    let size = Extent::new(1280, 720);
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&output).unwrap();
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let fonts = Arc::new(FontRegistry::with_builtin());
            let localizer = Localizer::builtin().map_err(|error| error.to_string())?;
            localizer
                .set_language("ru")
                .map_err(|error| error.to_string())?;
            let label = |key| localizer.format(key, None).into_owned();
            let labels = ToolbarLabels {
                pinned: label("toolbar-pinned"),
                value_on: label("toolbar-value-on"),
                value_off: label("toolbar-value-off"),
                ..ToolbarLabels::default()
            };
            let old = Theme {
                toolbar_style: ToolbarStyle::Floating,
                pinned_style: PinnedStyle::Menu,
                background: Color::rgb(0.25, 0.18, 0.31),
                ..Theme::default()
            };
            let new = Theme {
                toolbar_style: ToolbarStyle::Glass,
                pinned_style: PinnedStyle::Chips,
                ..old
            };
            let pins = [Row::MenuMusicVolume, Row::MenuMusic];
            let mut settings = Settings::default();
            settings.general.pinned_style = new.pinned_style;
            settings.general.toolbar_style = new.toolbar_style;
            settings.general.pinned_settings = pins.map(|row| row.name().to_owned()).into();
            let (mut scene, _) = build_in(device, old, size, "ru")?;
            let mut driver = Driver {
                shell: ShellState::new(new, size.width as f32, size.height as f32, 1.0)
                    .with_settings(settings)
                    .with_fonts(Arc::clone(&fonts)),
                now: 0,
            };
            driver.shell.disable_tablet_daemon();
            driver.shell.set_localizer(Arc::new(localizer));
            let mut snapshot = ShellSnapshot::default();
            driver.settle(&mut snapshot);
            scene.clock = driver.now;
            scene.frozen = true;
            scene.toolbar = Some((
                ToolbarView::new(Arc::clone(&fonts), old, &labels),
                snapshot.toolbar,
            ));
            let save = |device: &mut Gl, gpu: &mut Gpu, scene: &mut Scene, name| {
                shoot_frame(device, gpu, scene, size)?
                    .write_png(&output.join(format!("{name}.png")))
                    .map_err(|error| error.to_string())
            };
            save(device, &mut gpu, &mut scene, "pin-style-before")?;
            let mut next = ToolbarView::new(fonts, new, &labels);
            next.carry_motion(&scene.toolbar.as_ref().unwrap().0);
            scene.toolbar.as_mut().unwrap().0 = next;
            scene.theme = new;
            let change = scene.clock + STEP_NS;
            advance(device, &mut gpu, &mut scene, size, change)?;
            scene.clock += 55_000_000;
            save(device, &mut gpu, &mut scene, "pin-style-changing")?;
            scene.clock += SETTLE_NS;
            save(device, &mut gpu, &mut scene, "pin-style-after")?;

            let frame = snapshot.toolbar;
            let layout = ToolbarLayout::with_pin_widths(
                size.width as f32,
                size.height as f32,
                &new,
                usize::from(frame.pin_count),
                frame.slider_pins,
                frame.pin_menu_label_width,
                frame.pin_chip_widths,
                &frame.order.unwrap(),
            );
            let [x, y] = layout.pins()[0].centre();
            driver.now = scene.clock;
            driver.tick(
                &[
                    key(KEY_LEFT_CTRL, true),
                    mouse(x, y),
                    button(true),
                    mouse(x - 100.0, y + 100.0),
                    button(false),
                    key(KEY_LEFT_CTRL, false),
                ],
                &mut snapshot,
            );
            assert_eq!(snapshot.toolbar.pin_count, 1);
            assert!(snapshot.toolbar.thrown_pin.is_some());
            scene.toolbar.as_mut().unwrap().1 = snapshot.toolbar;
            scene.clock = driver.now + 65_000_000;
            save(device, &mut gpu, &mut scene, "pin-throw-moving")?;
            scene.clock += SETTLE_NS;
            save(device, &mut gpu, &mut scene, "pin-throw-settled")?;
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

#[test]
#[ignore = "needs headless OpenGL"]
fn toolbar_free_layout_grid_and_fade_pin_button_frames() {
    use crate::settings::model::ToolbarSlot;

    let size = Extent::new(1280, 720);
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&output).unwrap();
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let fonts = Arc::new(FontRegistry::with_builtin());
            let localizer = Localizer::builtin().map_err(|error| error.to_string())?;
            localizer
                .set_language("en")
                .map_err(|error| error.to_string())?;
            let label = |key| localizer.format(key, None).into_owned();
            let labels = ToolbarLabels {
                pinned: label("toolbar-pinned"),
                value_on: label("toolbar-value-on"),
                value_off: label("toolbar-value-off"),
                ..ToolbarLabels::default()
            };
            let localizer = Arc::new(localizer);
            let pins = [Row::MenuMusicVolume, Row::MenuMusic];
            for (name, style, pinned_style, rearranged) in [
                (
                    "toolbar-free-rearranged",
                    ToolbarStyle::Solid,
                    PinnedStyle::Icons,
                    true,
                ),
                (
                    "toolbar-fade-pin-button",
                    ToolbarStyle::Fade,
                    PinnedStyle::Menu,
                    false,
                ),
            ] {
                let theme = Theme {
                    toolbar_style: style,
                    pinned_style,
                    background: Color::rgb(0.25, 0.18, 0.31),
                    ..Theme::default()
                };
                let mut settings = Settings::default();
                settings.general.pinned_style = pinned_style;
                settings.general.toolbar_style = style;
                settings.general.pinned_settings = pins.map(|row| row.name().to_owned()).into();
                if rearranged {
                    let slot = |anchor: &str, offset: f64| ToolbarSlot {
                        anchor: anchor.into(),
                        offset,
                    };
                    let layout = &mut settings.general.toolbar_layout;
                    layout.insert("home".into(), slot("right", -230.0));
                    layout.insert("clock".into(), slot("left", 96.0));
                    layout.insert("notifications".into(), slot("centre", -64.0));
                    layout.insert(format!("pin:{}", pins[0].name()), slot("centre", 120.0));
                }
                let (mut scene, _) = build_in(device, theme, size, "en")?;
                let mut driver = Driver {
                    shell: ShellState::new(theme, size.width as f32, size.height as f32, 1.0)
                        .with_settings(settings)
                        .with_fonts(Arc::clone(&fonts)),
                    now: 0,
                };
                driver.shell.disable_tablet_daemon();
                driver.shell.set_localizer(Arc::clone(&localizer));
                let mut snapshot = ShellSnapshot::default();
                driver.settle(&mut snapshot);
                scene.clock = driver.now;
                scene.frozen = true;
                scene.toolbar = Some((
                    ToolbarView::new(Arc::clone(&fonts), theme, &labels),
                    snapshot.toolbar,
                ));
                let save = |device: &mut Gl, gpu: &mut Gpu, scene: &mut Scene, name: &str| {
                    shoot_frame(device, gpu, scene, size)?
                        .write_png(&output.join(format!("{name}.png")))
                        .map_err(|error| error.to_string())
                };
                save(device, &mut gpu, &mut scene, name)?;
                if rearranged {
                    // Dragging an item with the snap on shows the grid's ticks.
                    let layout = ToolbarLayout::new(
                        size.width as f32,
                        size.height as f32,
                        &theme,
                        pins.len(),
                    );
                    let [x, y] = layout.settings.centre();
                    driver.now = scene.clock;
                    driver.tick(
                        &[
                            key(KEY_LEFT_CTRL, true),
                            mouse(x, y),
                            button(true),
                            mouse(x + 140.0, y + 6.0),
                        ],
                        &mut snapshot,
                    );
                    assert!(snapshot.toolbar.drag.is_some() && snapshot.toolbar.grid.is_some());
                    scene.toolbar.as_mut().unwrap().1 = snapshot.toolbar;
                    save(device, &mut gpu, &mut scene, "toolbar-grid-dragging")?;
                }
            }
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

#[test]
#[ignore = "needs headless OpenGL"]
fn the_styled_toolbar_lists_and_visibility_controls_render() {
    use slam_ui::toolbar::ToolbarVisibility;

    let size = Extent::new(1280, 720);
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-shots");
    std::fs::create_dir_all(&output).unwrap();
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            let fonts = Arc::new(FontRegistry::with_builtin());
            let save = |device: &mut Gl, gpu: &mut Gpu, scene: &mut Scene, name: &str| {
                shoot_frame(device, gpu, scene, size)?
                    .write_png(&output.join(format!("{name}.png")))
                    .map_err(|error| error.to_string())
            };
            for (name, style) in [("glass", ToolbarStyle::Glass), ("fade", ToolbarStyle::Fade)] {
                let mut config = Settings::default();
                config.general.toolbar_style = style;
                let theme = Theme {
                    background: Color::rgb(0.26, 0.34, 0.48),
                    ..crate::shell::interface_theme(&config, config.general.menu_scale)
                };
                let (mut scene, built) = build_in(device, theme, size, "ru")?;
                let names = built.shell.rows().skins();
                let mut rows = Rows::new(&config);
                rows.swap_skins(&mut names.to_vec());
                let localizer = Localizer::builtin().map_err(|error| error.to_string())?;
                localizer.set_language("ru").map_err(|error| error.to_string())?;
                let label = |key| localizer.format(key, None).into_owned();
                let labels = ToolbarLabels {
                    pinned: label("toolbar-pinned"),
                    edit_pins: label("toolbar-edit-pins"),
                    ..ToolbarLabels::default()
                };
                let pins = [Row::CursorSize, Row::Skin];
                let mut toolbar = Toolbar::new();
                toolbar.set_pins(&pins.map(|row| row as u16));
                toolbar.set_menu_label_width(slam_ui::toolbar::pin_menu_label_width(
                    Arc::clone(&fonts), &theme, &labels.pinned,
                ));
                toolbar.show_pin_menu(std::array::from_fn(|i| {
                    rows.pin_widget(*pins.get(i)?, &config)
                }), 0);
                let layout = ToolbarLayout::with_order(
                    size.width as f32, size.height as f32, &theme, pins.len(), [false; MAX_PINS],
                    toolbar.menu_label_width(), &slam_ui::toolbar::ToolbarOrder::new([], pins.len()),
                );
                let [x, y] = layout.row(1, 0.0).widget(0).centre();
                toolbar.press(x, y, &layout);
                let frame = toolbar.frame(true, 13 * 60 + 58);
                assert!(matches!(frame.pin_widgets[1],
                    Some(slam_ui::settings_screen::RowWidget::Dropdown(choice)) if choice.is_open()));
                scene.toolbar = Some((ToolbarView::new(Arc::clone(&fonts), theme, &labels), frame));
                save(device, &mut gpu, &mut scene, &format!("toolbar-list-{name}"))?;
            }

            for language in ["en", "ru"] {
                let mut config = Settings::default();
                config.general.toolbar_visibility = ToolbarVisibility::AutoHide;
                let theme = crate::shell::interface_theme(&config, config.general.menu_scale);
                let (mut scene, _) = build_in(device, theme, size, language)?;
                let localizer = Arc::new(Localizer::builtin().map_err(|error| error.to_string())?);
                localizer.set_language(language).map_err(|error| error.to_string())?;
                let labels = ToolbarLabels::default();
                let mut driver = Driver {
                    shell: ShellState::new(theme, size.width as f32, size.height as f32, 1.0)
                        .with_settings(config)
                        .with_fonts(Arc::clone(&fonts)),
                    now: 0,
                };
                driver.shell.disable_tablet_daemon();
                driver.shell.set_localizer(localizer);
                let mut snapshot = ShellSnapshot::default();
                driver.tick(&[mouse(640.0, 1.0)], &mut snapshot);
                driver.settle(&mut snapshot);
                assert_eq!(snapshot.toolbar.slide, 1.0);
                if language == "ru" {
                    driver.tick(&[mouse(640.0, 240.0)], &mut snapshot);
                    for _ in 0..49 {
                        driver.tick(&[], &mut snapshot);
                    }
                    assert!(snapshot.toolbar.slide > 0.0 && snapshot.toolbar.slide < 1.0);
                    scene.clock = driver.now;
                    scene.toolbar = Some((
                        ToolbarView::new(Arc::clone(&fonts), theme, &labels),
                        snapshot.toolbar,
                    ));
                    save(device, &mut gpu, &mut scene, "toolbar-auto-hiding")?;
                }
                driver.tick(
                    &[key(KEY_LEFT_CTRL, true), key(18, true), key(18, false), key(KEY_LEFT_CTRL, false)],
                    &mut snapshot,
                );
                driver.focus_row(Row::Design, &mut snapshot)?;
                driver.press(&[KEY_ENTER], &mut snapshot);
                driver.focus_page_row(Row::ToolbarVisibility, &mut snapshot)?;
                driver.settle(&mut snapshot);
                scene.toolbar = None;
                scene.snapshot = snapshot;
                scene.clock = driver.now;
                save(device, &mut gpu, &mut scene, &format!("toolbar-visibility-{language}"))?;
            }
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

/// The views and the shell for `theme`.
fn build(device: &mut Gl, theme: Theme, size: Extent) -> Result<(Scene, Driver), String> {
    build_in(device, theme, size, "en")
}

/// [`build`] in `language`.
fn build_in(
    device: &mut Gl,
    theme: Theme,
    size: Extent,
    language: &str,
) -> Result<(Scene, Driver), String> {
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Arc::new(Localizer::builtin().map_err(|e| e.to_string())?);
    localizer
        .set_language(language)
        .map_err(|e| e.to_string())?;
    let mut settings = Settings::default();
    // Toggle FPS on Right hit's key: the page shows the conflict.
    settings.hotkeys.toggle_fps = Some(Combo {
        mods: Mods::default(),
        input: Input::Key(KEY_X),
    });
    // A few settings off their defaults: their rows show the changed dot.
    settings.audio.master_volume = 0.7;
    settings.audio.menu_music = false;
    settings.window.minimise_on_focus_loss = !settings.window.minimise_on_focus_loss;
    settings.window.video_driver = slam_input::VideoDriver::Wayland;
    // The settings say the scheme and the interface the panel is drawn in.
    settings.general.colour_scheme = theme.scheme;
    if theme.ui_stable {
        settings.general.ui_style = crate::settings::UiStyle::Stable;
    }
    let mut rows = Rows::new(&settings);
    // 48 skins, three of them with "monk" in their names: the skin list's search.
    let mut skins: Vec<String> = (1..=45).map(|i| format!("Skin number {i:02}")).collect();
    skins.extend([
        "# - nm MonkoBubble ver 1.2 (sheynor)".to_owned(),
        "# - nm Monkopel by sheynor [sheynor]".to_owned(),
        "# - nm monkvax 2026 (Monko2kRektygonsheynor)".to_owned(),
    ]);
    skins.sort_by_cached_key(|name| name.to_lowercase());
    rows.swap_skins(&mut skins.clone());
    let (link, uploads, shown, _loader) =
        crate::skin_preview::spawn(&TextureLoaderConfig::new(device.limits()))
            .map_err(|e| format!("the skin preview loader: {e}"))?;
    let mut shell = ShellState::new(theme, size.width as f32, size.height as f32, 1.0)
        .with_settings(settings.clone())
        .with_skins(skins)
        .with_preview_link(link)
        .with_fonts(Arc::clone(&registry));
    shell.disable_tablet_daemon();
    shell.set_screenshot_refresh_rate(144.0);
    shell.set_localizer(Arc::clone(&localizer));
    // The output's rate, for the latency line under the buffer size.
    shell.set_audio_rate(48_000);
    let scene = Scene {
        glyphs: glyph_atlas(
            Arc::clone(&registry),
            &GlyphAtlasConfig::new(device.limits()),
        )
        .map_err(|e| e.to_string())?,
        settings: SettingsView::new(
            Arc::clone(&registry),
            theme,
            &rows.specs(&settings),
            &rows.labels(&localizer),
        ),
        preview: PreviewView::new(Some(uploads), Some(shown)),
        shapes: ShapeBatch::with_capacity(256),
        text: SpriteBatch::with_capacity(256),
        snapshot: ShellSnapshot::default(),
        theme,
        clock: 0,
        moved: 0,
        frozen: false,
        probe: false,
        toolbar: None,
        player: None,
        toast: slam_ui::toast::ToastView::new(
            Arc::clone(&registry),
            theme,
            &slam_ui::toast::ToastLabels {
                entries: crate::import::toast_keys()
                    .iter()
                    .map(|(title, hint)| slam_ui::toast::ToastEntry {
                        title: localizer.format(title, None).into_owned(),
                        hint: hint
                            .map(|hint| localizer.format(hint, None).into_owned())
                            .unwrap_or_default(),
                    })
                    .collect(),
                action: localizer.format("toast-show-in-folder", None).into_owned(),
            },
        ),
    };
    Ok((scene, Driver { shell, now: 0 }))
}

/// The panel opened on the Audio section.
fn audio(
    device: &mut Gl,
    gpu: &mut Gpu,
    scene: &mut Scene,
    driver: &mut Driver,
    size: Extent,
) -> Result<Frame, String> {
    let mut snapshot = std::mem::take(&mut scene.snapshot);
    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    driver.tab_to(1, &mut snapshot)?;
    driver.settle(&mut snapshot);
    scene.snapshot = snapshot;
    shoot_frame(device, gpu, scene, size)
}

/// Walks the panel through its states, shooting each.
fn states(
    device: &mut Gl,
    gpu: &mut Gpu,
    scene: &mut Scene,
    driver: &mut Driver,
    size: Extent,
) -> Result<Vec<(String, Frame)>, String> {
    let mut frames = Vec::new();
    let mut snapshot = std::mem::take(&mut scene.snapshot);
    // Opens the panel from the menu: Down to the settings button, Enter.
    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    if !driver.shell.settings_open() {
        return Err("the settings panel did not open".to_owned());
    }
    // Whether a shot lets the animations end first.
    let settles = std::cell::Cell::new(true);
    let mut shoot = |name: &str,
                     driver: &mut Driver,
                     snapshot: &mut ShellSnapshot,
                     scene: &mut Scene,
                     device: &mut Gl,
                     gpu: &mut Gpu|
     -> Result<(), String> {
        if settles.get() {
            driver.settle(snapshot);
        }
        // What the update side eased from its own clock has ended on the draw clock too.
        scene.clock = scene.clock.max(driver.now);
        if !wanted(name) {
            return Ok(());
        }
        scene.snapshot = std::mem::take(snapshot);
        let frame = shoot_frame(device, gpu, scene, size).map_err(|e| format!("{name}: {e}"));
        *snapshot = std::mem::take(&mut scene.snapshot);
        frames.push((name.to_owned(), frame?));
        Ok(())
    };

    // General: the first section, the focus on its first button.
    shoot("general", driver, &mut snapshot, scene, device, gpu)?;
    driver.tab_to(1, &mut snapshot)?;
    shoot("audio", driver, &mut snapshot, scene, device, gpu)?;
    // Down to the buffer size, which has the latency line under it.
    driver.press(&[KEY_DOWN; 12], &mut snapshot);
    shoot("audio-buffer", driver, &mut snapshot, scene, device, gpu)?;
    // Changed rows in the window group: a toggle whose long name wraps, and a segmented row
    // with a restart badge, a help mark and the changed dot, each with the reset button.
    driver.focus_row(Row::MinimiseOnFocusLoss, &mut snapshot)?;
    shoot("reset-toggle", driver, &mut snapshot, scene, device, gpu)?;
    driver.focus_row(Row::VideoDriver, &mut snapshot)?;
    shoot("reset-driver", driver, &mut snapshot, scene, device, gpu)?;
    driver.tab_to(3, &mut snapshot)?;
    shoot("input", driver, &mut snapshot, scene, device, gpu)?;

    // The key bindings page; Toggle FPS bound to Right hit's key.
    driver.press(&[KEY_ENTER], &mut snapshot);
    if !driver.screen()?.page_open() {
        return Err("the key bindings page did not open".to_owned());
    }
    shoot("keybinds", driver, &mut snapshot, scene, device, gpu)?;
    // A row listening, nothing pressed yet: the hint line shows.
    // The page's first row has the focus.
    driver.press(&[KEY_ENTER], &mut snapshot);
    if !driver.screen()?.is_listening() {
        return Err("the row did not start listening".to_owned());
    }
    shoot("keybinds-listen", driver, &mut snapshot, scene, device, gpu)?;
    driver.press(&[KEY_ESCAPE], &mut snapshot);
    if driver.screen()?.is_listening() {
        return Err("the listening did not end".to_owned());
    }
    // Toggle FPS and Right hit share a key: the conflict shows on the row.
    driver.focus_page_row(Row::ToggleFpsKey, &mut snapshot)?;
    shoot(
        "keybinds-conflict",
        driver,
        &mut snapshot,
        scene,
        device,
        gpu,
    )?;
    for _ in 0..4 {
        if !driver.screen()?.page_open() {
            break;
        }
        driver.press(&[KEY_ESCAPE], &mut snapshot);
    }
    if driver.screen()?.page_open() {
        return Err("the key bindings page did not close".to_owned());
    }

    // The tablet page (ADR-0213), with a fake daemon: the button in the input section, then
    // the page in its states.
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Connected, None);
    driver.press(&[KEY_DOWN], &mut snapshot);
    shoot("tablet-input", driver, &mut snapshot, scene, device, gpu)?;
    driver.press(&[KEY_ENTER], &mut snapshot);
    if driver.screen()?.page_section() != Some(slam_ui::settings_screen::TABLET_SECTION) {
        return Err("the tablet page did not open".to_owned());
    }
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Connected, None);
    shoot("tablet-top", driver, &mut snapshot, scene, device, gpu)?;
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Presets, None);
    driver.tick(&[mouse(HOVER_AT.0, HOVER_AT.1)], &mut snapshot);
    driver.tick(&[wheel(-9.0)], &mut snapshot);
    shoot("tablet-screen", driver, &mut snapshot, scene, device, gpu)?;
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Connected, Some(4));
    driver.tick(&[wheel(-9.0)], &mut snapshot);
    shoot("tablet-filters", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[wheel(-40.0)], &mut snapshot);
    shoot("tablet-presets", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[wheel(60.0)], &mut snapshot);
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Dirty, None);
    shoot("tablet-unsaved", driver, &mut snapshot, scene, device, gpu)?;
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Displays, None);
    driver.tick(&[wheel(-9.0)], &mut snapshot);
    shoot(
        "tablet-whole-off",
        driver,
        &mut snapshot,
        scene,
        device,
        gpu,
    )?;
    driver.tick(&[wheel(60.0)], &mut snapshot);
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Artist, None);
    shoot("tablet-artist", driver, &mut snapshot, scene, device, gpu)?;
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::Relative, None);
    shoot("tablet-relative", driver, &mut snapshot, scene, device, gpu)?;
    driver
        .shell
        .demo_tablet(crate::shell::TabletDemo::NotRunning, None);
    shoot("tablet-empty", driver, &mut snapshot, scene, device, gpu)?;
    driver.press(&[KEY_ESCAPE], &mut snapshot);
    if driver.screen()?.page_open() {
        return Err("the tablet page did not close".to_owned());
    }

    // Skin: wait for the preview's images.
    driver.tab_to(5, &mut snapshot)?;
    let deadline = Instant::now() + LOAD_TIMEOUT;
    loop {
        driver.tick(&[], &mut snapshot);
        scene.preview.process(device, &mut gpu.textures);
        if scene
            .preview
            .resolve(&snapshot.skin_preview)
            .circle
            .is_some()
        {
            break;
        }
        if Instant::now() > deadline {
            return Err("the skin preview's images did not load".to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    shoot("skin", driver, &mut snapshot, scene, device, gpu)?;
    // The sprite strip half scrolled under the head: its sprites are cut with the plate.
    driver.tick(&[mouse(HOVER_AT.0, HOVER_AT.1)], &mut snapshot);
    driver.tick(&[wheel(-2.6)], &mut snapshot);
    shoot("skin-cut", driver, &mut snapshot, scene, device, gpu)?;

    // The skin row's actions and searchable list (ADR-0210): the built-in skin selected,
    // the list open on a search, a skin chosen, its rename (taken name), a delete held.
    driver.focus_row(Row::Skin, &mut snapshot)?;
    shoot(
        "skin-actions-builtin",
        driver,
        &mut snapshot,
        scene,
        device,
        gpu,
    )?;
    driver.press(&[KEY_ENTER], &mut snapshot);
    // The whole list of 48 skins: capped at lazer's 200 units, scrolling inside.
    shoot("skin-list-open", driver, &mut snapshot, scene, device, gpu)?;
    // The wheel over the list scrolls the list; the scrollbar's thumb drags it.
    driver.tick(&[mouse(300.0, 560.0)], &mut snapshot);
    driver.tick(&[wheel(-3.0)], &mut snapshot);
    driver.tick(&[], &mut snapshot);
    shoot("skin-list-wheel", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[mouse(597.0, 520.0), button(true)], &mut snapshot);
    driver.tick(&[mouse(597.0, 640.0)], &mut snapshot);
    shoot("skin-list-drag", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[button(false)], &mut snapshot);
    driver.press(&[KEY_DOWN; 20], &mut snapshot);
    shoot(
        "skin-list-scrolled",
        driver,
        &mut snapshot,
        scene,
        device,
        gpu,
    )?;
    driver.tick(&[typed("monk")?], &mut snapshot);
    shoot("skin-picker", driver, &mut snapshot, scene, device, gpu)?;
    driver.press(&[KEY_DOWN, KEY_DOWN, KEY_ENTER], &mut snapshot);
    shoot("skin-actions", driver, &mut snapshot, scene, device, gpu)?;
    // Down to the buttons, Left to Rename, Enter: the name is selected for typing over.
    driver.press(&[KEY_DOWN, KEY_LEFT, KEY_ENTER], &mut snapshot);
    if !driver.screen()?.is_renaming() {
        return Err("the rename did not start".to_owned());
    }
    shoot("skin-rename", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[typed("Skin number 07")?], &mut snapshot);
    driver.press(&[KEY_ENTER], &mut snapshot);
    shoot(
        "skin-rename-error",
        driver,
        &mut snapshot,
        scene,
        device,
        gpu,
    )?;
    driver.press(&[KEY_ESCAPE], &mut snapshot);
    if driver.screen()?.is_renaming() {
        return Err("the rename did not end".to_owned());
    }
    // Down to the buttons (Rename was the last one on), Right twice to Delete: the keys' ring
    // on the danger button (the hold's bar is not shot: the frozen clock of the reset hold's
    // shot hides the list).
    driver.press(&[KEY_DOWN, KEY_RIGHT, KEY_RIGHT], &mut snapshot);
    shoot(
        "skin-delete-focus",
        driver,
        &mut snapshot,
        scene,
        device,
        gpu,
    )?;

    // The export's toast with its button, the pointer on the button.
    let file = std::path::PathBuf::from("/tmp/exports/monkvax 2026.osk");
    driver.shell.skin_exported(file, driver.now);
    driver.tick(&[], &mut snapshot);
    let layout = driver.shell.toast_layout();
    let button = layout.action.ok_or("the toast has no button")?;
    let [bx, by] = button.centre();
    driver.tick(&[mouse(bx, by)], &mut snapshot);
    // The toast's clock is the engine's: the draw clock starts where it is.
    scene.clock = driver.now;
    shoot("toast-export", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[mouse(0.0, 0.0)], &mut snapshot);

    // Hover over a row, the keyboard focus on another.
    driver.tab_to(6, &mut snapshot)?;
    // The pointer finds its row once the list has stopped scrolling.
    driver.settle(&mut snapshot);
    driver.tick(
        &[InputEvent {
            time_ns: 0,
            kind: InputKind::MouseMove {
                x: HOVER_AT.0,
                y: HOVER_AT.1,
            },
        }],
        &mut snapshot,
    );
    shoot("hover-toggle", driver, &mut snapshot, scene, device, gpu)?;

    driver.tab_to(9, &mut snapshot)?;
    shoot("feedback", driver, &mut snapshot, scene, device, gpu)?;

    // The frame rates: the lists, then "Custom" with its number field, typed into, and a
    // number out of range.
    driver.focus_row(Row::UpdateRate, &mut snapshot)?;
    shoot("rates", driver, &mut snapshot, scene, device, gpu)?;
    // The pointer on the help mark of the update rate: its popup.
    let at = {
        let screen = driver.screen()?;
        let row = Row::UpdateRate as usize;
        let layout = slam_ui::settings_screen::panel::panel_layout(
            size.width as f32,
            size.height as f32,
            &scene.theme,
        )
        .scrolled(screen.shown_scroll());
        scene
            .settings
            .help_mark(&layout, row, screen.slot(row), screen.grow(row))
            .map(|r| r.centre())
            .ok_or("the update rate has no help mark")?
    };
    driver.tick(&[mouse(at[0], at[1])], &mut snapshot);
    shoot("help-popup", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[mouse(0.0, 0.0)], &mut snapshot);
    // "Custom" is the last item: the list stops there, and the caret goes into the field.
    driver.press(&[KEY_ENTER], &mut snapshot);
    driver.press(&[KEY_DOWN; 8], &mut snapshot);
    driver.press(&[KEY_ENTER], &mut snapshot);
    shoot("rates-typing", driver, &mut snapshot, scene, device, gpu)?;
    driver.tick(&[typed("9000")?], &mut snapshot);
    driver.press(&[KEY_ENTER], &mut snapshot);
    shoot("rates-error", driver, &mut snapshot, scene, device, gpu)?;
    driver.press(&[KEY_ESCAPE], &mut snapshot);
    shoot("rates-custom", driver, &mut snapshot, scene, device, gpu)?;

    // A list near the end of its section: it opens downward and the panel scrolls to show it
    // whole, over the rows behind it.
    driver.focus_row(Row::MenuDrawRate, &mut snapshot)?;
    driver.press(&[KEY_ENTER], &mut snapshot);
    shoot("dropdown-open", driver, &mut snapshot, scene, device, gpu)?;
    driver.press(&[KEY_ESCAPE], &mut snapshot);

    // Scrolled so that cards and rows are cut mid-way at the list's top and bottom edges.
    driver.tab_to(1, &mut snapshot)?;
    driver.tick(&[mouse(HOVER_AT.0, HOVER_AT.1)], &mut snapshot);
    for (name, notches) in [("scroll-cut-a", -1.35), ("scroll-cut-b", -0.8)] {
        driver.tick(&[wheel(notches)], &mut snapshot);
        shoot(name, driver, &mut snapshot, scene, device, gpu)?;
    }

    // Search: "hit".
    driver.tick(&[typed("hit")?], &mut snapshot);
    if !driver.screen()?.searching() {
        return Err("the search did not start".to_owned());
    }
    shoot("search-hit", driver, &mut snapshot, scene, device, gpu)?;
    Ok(frames)
}

/// Draws the panel as it is in `scene.snapshot` until the frame is still.
fn shoot_frame(
    device: &mut Gl,
    gpu: &mut Gpu,
    scene: &mut Scene,
    size: Extent,
) -> Result<Frame, String> {
    let background = scene.theme.background;
    scene.moved = 0;
    settle(
        device,
        gpu,
        scene,
        |scene| &mut scene.glyphs,
        background,
        size,
        |device, gpu, scene| {
            // The clock runs for a while so that the fades (tabs, hover) end, then stops: the
            // frames, and the caret's blink with them, become still.
            if scene.moved < MOVING_FRAMES && !scene.frozen {
                scene.moved += 1;
                scene.clock += FRAME_NS;
            }
            scene.preview.process(device, &mut gpu.textures);
            draw_panel(device, gpu, scene, size)
        },
    )
}

/// The probe's bodies: (x, y, width, height, radius, drop, blur, alpha) in reference pixels,
/// as the CSS `box-shadow`s of the mockups: a popup (0 6px 18px .5) and a button (0 3px 10px
/// .35), on the bare background right of the panel.
const PROBE: [[f32; 8]; 2] = [
    [800.0, 300.0, 300.0, 80.0, 10.0, 6.0, 18.0, 0.5],
    [1300.0, 300.0, 300.0, 54.0, 10.0, 3.0, 10.0, 0.35],
];
/// The body's colour of both.
const PROBE_BODY: Color = Color {
    r: 0.169,
    g: 0.133,
    b: 0.212,
    a: 1.0,
};

fn push_shadow_probe(shapes: &mut ShapeBatch, white: AtlasRegion, scale: f32) {
    // A mid grey ground, so that the shadow's alpha is read with a fine step.
    shapes.push_shape(&Shape::new(
        white.texture,
        white.uv,
        [700.0 * scale, 150.0 * scale],
        [900.0 * scale, 600.0 * scale],
        Color::rgb(0.5, 0.5, 0.5),
    ));
    // The new shadows at y, the old ones (a quadratic glow of the dropped outline) 300 lower.
    for (old, [x, y, w, h, radius, drop, blur, alpha]) in PROBE
        .iter()
        .map(|p| (false, *p))
        .chain(PROBE.iter().map(|p| (true, *p)))
    {
        let y = if old { y + 300.0 } else { y };
        let body = Shape {
            radius: radius * scale,
            ..Shape::new(
                white.texture,
                white.uv,
                [x * scale, y * scale],
                [w * scale, h * scale],
                PROBE_BODY,
            )
        };
        shapes.push_shape(&Shape {
            position: [body.position[0], body.position[1] + drop * scale],
            glow: blur * scale,
            shadow: !old,
            phase: if old { 0.0 } else { drop * scale },
            colour: Color {
                a: alpha,
                ..Color::rgb(0.0, 0.0, 0.0)
            },
            ..body
        });
        shapes.push_shape(&body);
    }
}

fn draw_panel(
    device: &mut Gl,
    gpu: &mut Gpu,
    scene: &mut Scene,
    size: Extent,
) -> Result<(), String> {
    let (width, height) = (size.width as f32, size.height as f32);
    scene.shapes.clear();
    scene.text.clear();
    if scene.probe {
        push_shadow_probe(&mut scene.shapes, gpu.white, scene.theme.scale(height));
    }
    let mut split = None;
    let default_player = (
        NowPlayingText::default(),
        slam_ui::toolbar::PlayerArt::default(),
    );
    let (words, art) = scene
        .player
        .as_ref()
        .map_or((&default_player.0, &default_player.1), |p| {
            (&p.words, &p.art)
        });
    if let Some(player) = &scene.player {
        // The beatmap's background, darkened as the menus show it.
        let backdrop = Shape::new(
            player.backdrop.texture,
            player.backdrop.uv,
            [0.0, 0.0],
            [width, height],
            Color::rgb(1.0, 1.0, 1.0),
        );
        scene.shapes.push_shape(&backdrop);
        scene.shapes.push_shape(&Shape::new(
            gpu.white.texture,
            gpu.white.uv,
            [0.0, 0.0],
            [width, height],
            Color {
                a: 0.6,
                ..Color::rgb(0.0, 0.0, 0.0)
            },
        ));
    }
    if let Some((view, frame)) = &mut scene.toolbar {
        split = view.push(
            &mut scene.shapes,
            &mut scene.text,
            &mut scene.glyphs,
            &mut scene.settings,
            frame,
            words,
            art,
            width,
            height,
            scene.clock,
            gpu.white,
        );
    }
    if let Some(panel) = &scene.snapshot.panel {
        push_backdrop(
            &mut scene.shapes,
            &scene.theme,
            gpu.white,
            width,
            height,
            panel.openness,
        );
        scene.preview.advance(
            scene.clock,
            scene.snapshot.skin_preview_seq,
            scene.snapshot.skin_preview,
            &scene.theme,
        );
        let layers = scene.settings.push_with_strip(
            &mut scene.shapes,
            &mut scene.text,
            &mut scene.glyphs,
            panel_width(width, height, &scene.theme),
            height,
            &panel.settings,
            panel_pose(panel.openness),
            gpu.white,
            scene.clock,
            &mut |shapes, strip| scene.preview.push(shapes, strip),
        );
        let end = (scene.shapes.len() as u32, scene.text.len() as u32);
        let layers = crate::panel_layers::panel_layers(&layers, end);
        // The toast is the last layer of its own, unclipped, over the panel.
        let (width, height) = (size.width as f32, size.height as f32);
        scene.toast.push(
            &mut scene.shapes,
            &mut scene.text,
            &mut scene.glyphs,
            &scene.snapshot.toast,
            &scene.snapshot.toast_text,
            width,
            height,
            scene.clock,
            gpu.white,
        );
        let mut all = layers.to_vec();
        all.push(crate::panel_layers::PanelLayer {
            shapes_end: scene.shapes.len() as u32,
            text_end: scene.text.len() as u32,
            clip: None,
        });
        return draw_clipped_layers(device, gpu, &scene.shapes, &scene.text, size, &all);
    }
    if let Some((view, frame)) = &scene.toolbar
        && let Some(pin) = frame.thrown_pin
    {
        view.push_thrown_pin(
            &mut scene.shapes,
            &mut scene.text,
            &mut scene.glyphs,
            &mut scene.settings,
            pin,
            height,
            scene.clock,
            gpu.white,
        );
    }
    draw_layers(device, gpu, &scene.shapes, &scene.text, size, split)
}

/// A Russian section, or the spatial hitsound slider at zero.
fn russian_frame(
    device: &mut Gl,
    gpu: &mut Gpu,
    theme: Theme,
    size: Extent,
    tab: Option<usize>,
) -> Result<Frame, String> {
    let (mut scene, mut driver) = build_in(device, theme, size, "ru")?;
    let mut snapshot = std::mem::take(&mut scene.snapshot);
    driver.press(&[KEY_DOWN, KEY_ENTER], &mut snapshot);
    driver.settle(&mut snapshot);
    if let Some(tab) = tab {
        driver.tab_to(tab, &mut snapshot)?;
    } else {
        driver.focus_row(Row::PositionalHitsoundsLevel, &mut snapshot)?;
        driver.press(&[KEY_LEFT; 20], &mut snapshot);
        if !matches!(
            driver.screen()?.widget(Row::PositionalHitsoundsLevel as usize),
            Some(slam_ui::settings_screen::RowWidget::Slider(s)) if s.value() == 0.0
        ) {
            return Err("the spatial hitsound slider did not reach zero".into());
        }
    }
    driver.settle(&mut snapshot);
    scene.snapshot = snapshot;
    shoot_frame(device, gpu, &mut scene, size)
}

#[test]
#[ignore = "requires Mesa with llvmpipe"]
fn russian_text_frames() {
    let out =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/settings-text");
    std::fs::create_dir_all(&out).unwrap();
    let size = Extent::new(1920, 1080);
    with_headless_gl((size.width, size.height), move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = (|| {
            for (name, tab) in [("ru-input", Some(3)), ("ru-slider-off", None)] {
                russian_frame(device, &mut gpu, Theme::default(), size, tab)?
                    .write_png(&out.join(format!("{name}.png")))
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        })();
        gpu.destroy(device);
        result
    })
    .unwrap();
}

/// Matching text-only samples for an external browser and the actual MSDF pipeline.
/// The marker at the end of each HTML row pins both renderers to the same baseline.
#[test]
#[ignore = "requires Mesa with llvmpipe"]
fn type_scale_samples() {
    use slam_text::{LayoutContext, TextStyle, UI_FAMILY, push_layout};
    use std::fmt::Write as _;

    const SAMPLES: &[(f32, u16, &str)] = &[
        (15.5, 500, "Master volume · Громкость звука"),
        (15.5, 600, "Save · Revert · Сохранить · Отменить"),
        (22.0, 600, "Audio · Звук"),
        (30.0, 600, "Settings · Настройки"),
    ];
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/type-check");
    std::fs::create_dir_all(&out).unwrap();
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><style>
    @font-face {font-family:Onest;src:url('Onest.ttf');font-weight:100 900}
    body{margin:0;background:#000;color:white;font-family:Onest}
    div{height:64px;line-height:1;padding-left:16px}
    i{display:inline-block;height:44px}</style>"#,
    );
    for &(size, weight, text) in SAMPLES {
        writeln!(
            html,
            r#"<div style="font-size:{size}px;font-weight:{weight}"><i></i>{text}</div>"#
        )
        .unwrap();
    }
    std::fs::write(out.join("samples.html"), html).unwrap();
    std::fs::write(
        out.join("Onest.ttf"),
        include_bytes!("../../../../assets/fonts/onest/Onest-VariableFont.ttf"),
    )
    .unwrap();
    let size = Extent::new(480, 256);
    let frame = with_headless_gl((size.width, size.height), move |device| {
        let fonts = Arc::new(FontRegistry::with_builtin());
        let family = fonts.family(UI_FAMILY).unwrap();
        let mut ctx = LayoutContext::new();
        let lines = SAMPLES
            .iter()
            .map(|&(size, weight, text)| {
                ctx.layout(&fonts, text, &TextStyle::new(family, weight, size))
            })
            .collect::<Vec<_>>();
        let mut cache = glyph_atlas(fonts, &GlyphAtlasConfig::new(device.limits()))
            .map_err(|e| e.to_string())?;
        let mut gpu = Gpu::new(device)?;
        let mut batch = SpriteBatch::new();
        let shapes = ShapeBatch::new();
        let result = settle(
            device,
            &mut gpu,
            &mut cache,
            |cache| cache,
            Color::BLACK,
            size,
            |device, gpu, cache| {
                batch.clear();
                for (i, line) in lines.iter().enumerate() {
                    let y = 44.0 + 64.0 * i as f32 - line.lines()[0].baseline;
                    push_layout(&mut batch, line, [16.0, y], Color::WHITE, cache);
                }
                draw_layers(device, gpu, &shapes, &batch, size, None)
            },
        );
        gpu.destroy(device);
        result
    })
    .unwrap();
    frame.write_png(&out.join("slam.png")).unwrap();
}

/// The toolbar's player in both views and both languages, at `size` (the mockups'
/// 1920x1080): the chip, the card it opens, the pill and its popup, over a beatmap
/// background. Written by `just player-shots` to look at next to
/// `docs/design/mockups/player-*.png`.
pub fn render_player(size: (u32, u32)) -> Result<Vec<(String, Frame)>, String> {
    let extent = Extent::new(size.0, size.1);
    with_headless_gl(size, move |device| {
        let mut gpu = Gpu::new(device)?;
        let result = player_frames(device, &mut gpu, extent);
        gpu.destroy(device);
        result
    })
}

fn player_frames(
    device: &mut Gl,
    gpu: &mut Gpu,
    size: Extent,
) -> Result<Vec<(String, Frame)>, String> {
    use slam_render::TextureFormat;
    use slam_render::atlas::Atlas;
    use slam_render::image::{ImageLimits, decode_image};
    use slam_ui::toolbar::{
        NowPlayingFrame, PlayerArt, THUMB_SLOTS, ToolbarPlayer, player_text_widths,
    };
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/design/mockups/bgs/b5.jpg"),
    )
    .map_err(|e| e.to_string())?;
    let image = decode_image(&bytes, ImageLimits::default()).map_err(|e| e.to_string())?;
    let side = image.size.width.max(image.size.height).next_power_of_two();
    let mut atlas = Atlas::new(Extent::new(side, side), TextureFormat::Rgba8);
    let backdrop = atlas
        .add(device, &mut gpu.textures, image.size, &image.pixels)
        .map_err(|e| e.to_string())?;
    let registry = Arc::new(FontRegistry::with_builtin());
    // Limit a local capture to named player variants when checking a small change.
    let filter = std::env::var("SLAM_PLAYER_SHOT_FILTER").ok();
    let mut frames = Vec::new();
    for language in ["en", "ru"] {
        let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
        localizer
            .set_language(language)
            .map_err(|e| e.to_string())?;
        let text = |key| localizer.format(key, None).into_owned();
        let labels = ToolbarLabels {
            settings: text("toolbar-settings"),
            home: text("toolbar-home"),
            player: text("toolbar-player"),
            nothing_playing: text("player-nothing-playing"),
            pinned: text("toolbar-pinned"),
            edit_pins: text("toolbar-edit-pins"),
            notifications: text("toolbar-notifications"),
            source_menu: text("player-source-menu-music"),
            value_on: text("toolbar-value-on"),
            value_off: text("toolbar-value-off"),
            panel: slam_ui::toolbar::PanelLabels::from_localizer(&localizer),
        };
        let (title, artist, playlist) = if language == "ru" {
            (
                "Очень длинное название композиции, которое не помещается в карточку",
                "Исполнитель с длинным именем",
                Some("Любимые треки для разминки"),
            )
        } else {
            ("Cat Loving", "Akina", None)
        };
        for (view_name, player, popup, source, panel) in [
            (
                "button",
                ToolbarPlayer::Button,
                false,
                None,
                PanelShot::None,
            ),
            (
                "button-card",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::None,
            ),
            (
                "button-card-playlist",
                ToolbarPlayer::Button,
                true,
                playlist,
                PanelShot::None,
            ),
            ("pill", ToolbarPlayer::Pill, false, None, PanelShot::None),
            (
                "pill-popup",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::None,
            ),
            (
                "button-queue",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Queue,
            ),
            (
                "button-queue-drag",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Drag,
            ),
            (
                "button-playlists",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Playlists,
            ),
            (
                "button-playlists-rename",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Rename,
            ),
            (
                "pill-queue",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::Queue,
            ),
            (
                "pill-playlists",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::Playlists,
            ),
            (
                "pill-playlists-source",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::Source,
            ),
            (
                "button-playlists-source",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Source,
            ),
            // ADR-0233: the pill moved along the bar, big, in the Fade style, with rows that
            // wrap.
            (
                "pill-moved",
                ToolbarPlayer::Pill,
                false,
                None,
                PanelShot::None,
            ),
            (
                "pill-scale",
                ToolbarPlayer::Pill,
                false,
                None,
                PanelShot::None,
            ),
            (
                "button-scale",
                ToolbarPlayer::Button,
                false,
                None,
                PanelShot::None,
            ),
            (
                "fade-pill",
                ToolbarPlayer::Pill,
                false,
                None,
                PanelShot::None,
            ),
            (
                "fade-button",
                ToolbarPlayer::Button,
                false,
                None,
                PanelShot::None,
            ),
            (
                "fade-pill-hover",
                ToolbarPlayer::Pill,
                false,
                None,
                PanelShot::None,
            ),
            (
                "fade-pill-card",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::None,
            ),
            (
                "fade-pill-queue",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::Queue,
            ),
            (
                "pill-queue-wrapped",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::Queue,
            ),
            // ADR-0234.
            (
                "button-detail",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Detail,
            ),
            (
                "pill-detail-select",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::DetailSelect,
            ),
            (
                "button-add-menu",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Menu,
            ),
            (
                "button-playlists-hover",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::HoverRow,
            ),
            (
                "button-queue-removing",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::Removing,
            ),
            (
                "pill-detail-removing",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::DetailRemoving,
            ),
            (
                "pill-header-tip",
                ToolbarPlayer::Pill,
                true,
                None,
                PanelShot::HeaderTip,
            ),
            (
                "button-header-tip",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::HeaderTip,
            ),
            // The card of a playlist half way in, Fade style (ADR-0241).
            (
                "fade-detail-mid",
                ToolbarPlayer::Button,
                true,
                None,
                PanelShot::DetailMid,
            ),
        ] {
            if source.is_some() && language == "en" {
                continue;
            }
            if filter
                .as_ref()
                .is_some_and(|filter| !filter.split(',').any(|name| name.trim() == view_name))
            {
                continue;
            }
            let scale = if view_name.ends_with("scale") {
                1.4
            } else {
                1.0
            };
            let theme = Theme {
                toolbar_player: player,
                toolbar_player_scale: scale,
                toolbar_style: if view_name.starts_with("fade") {
                    slam_ui::toolbar::ToolbarStyle::Fade
                } else {
                    Theme::default().toolbar_style
                },
                pinned_style: PinnedStyle::Icons,
                background: Color::rgb(0.06, 0.05, 0.07),
                ..Theme::default()
            };
            let look = [0.0, if view_name == "pill-moved" { 0.12 } else { 0.5 }];
            let (mut scene, _) = build_in(device, theme, size, language)?;
            let mut view = ToolbarView::new(Arc::clone(&registry), theme, &labels);
            let (width, height) = (size.width as f32, size.height as f32);
            view.lay_out_for(width, height);
            let title = if panel == PanelShot::HeaderTip && language == "en" {
                "Last Piece ni Shukufuku to Eikou o"
            } else {
                title
            };
            let words = NowPlayingText {
                key: 1,
                title: title.into(),
                artist: artist.into(),
                widths: player_text_widths(Arc::clone(&registry), &theme, title, artist),
                subtitle: 0.0,
                look,
                model: Arc::new(shot_model(&registry, &theme, language, source)),
            };
            let pins = [Row::MasterVolume, Row::GlobalOffset];
            let layout = ToolbarLayout::new(width, height, &theme, pins.len())
                .with_player_look(words.look)
                .with_player_text(words.widths);
            let mut bar = Toolbar::new();
            bar.set_pins(&pins.map(|row| row as u16));
            if popup {
                bar.show_player(0);
            }
            if panel == PanelShot::HeaderTip {
                bar.sync_player(&words.model, true);
                let [x, y] = layout.header_add().centre();
                bar.pointer(x, y, &layout);
            } else if panel != PanelShot::None {
                drive_panel(&mut bar, &layout, &words.model, panel);
            }
            let mut frame = bar.frame(true, 13 * 60 + 58);
            frame.unread_notifications = 3;
            frame.now_playing = NowPlayingFrame {
                available: true,
                paused: false,
                position_ms: 43_000.0,
                length_ms: 113_000.0,
                beat: Some(0.7),
                stars: Some(5.2),
            };
            frame.hover = matches!(view_name, "pill" | "fade-pill-hover")
                .then_some(slam_ui::toolbar::Target::Player);
            let _ = layout;
            scene.toolbar = Some((view, frame));
            scene.player = Some(PlayerShot {
                words,
                art: PlayerArt {
                    background: Some(backdrop),
                    thumbs: {
                        let mut thumbs = [None; THUMB_SLOTS];
                        thumbs[0] = Some(backdrop);
                        // Most rows have a picture, a few are still loading.
                        for (i, slot) in thumbs.iter_mut().enumerate().skip(1) {
                            *slot = (i % 5 != 4).then_some(backdrop);
                        }
                        thumbs
                    },
                },
                backdrop,
            });
            if panel == PanelShot::DetailMid {
                shoot_frame(device, gpu, &mut scene, size)?;
                scene.frozen = true;
                let half = Theme::ns(theme.toolbar_popup_open_ms) / 2;
                scene.clock += half / 2;
                if let Some((_, frame)) = &mut scene.toolbar
                    && let Some(popup) = &mut frame.player
                {
                    popup.panel.detail = Some(1);
                    popup.panel.detail_len = 7;
                }
                // Two steps below the motion's maximum frame delta reach its midpoint.
                shoot_frame(device, gpu, &mut scene, size)?;
                scene.clock += half - half / 2;
            }
            if matches!(panel, PanelShot::Removing | PanelShot::DetailRemoving) {
                // Settle the list, then drive a real removal 70 ms before the captured frame.
                shoot_frame(device, gpu, &mut scene, size)?;
                scene.frozen = true;
                scene.clock += FRAME_NS;
                let since_ns = scene.clock.saturating_sub(70_000_000);
                if let Some(player) = &mut scene.player {
                    let state = bar.frame(true, 0).player.expect("popup open").panel;
                    let geom = layout.panel_geom_for(&state.shape(), &player.words.model);
                    let row = geom.row_in(&geom.sizes(&player.words.model), 2, 0.0);
                    let detail = panel == PanelShot::DetailRemoving;
                    let close = if detail {
                        geom.detail_row(row).close
                    } else {
                        geom.queue_row(row).close
                    };
                    bar.set_clock(since_ns);
                    let [x, y] = close.centre();
                    bar.press(x, y, &layout);
                    bar.release(&layout);
                    let mut fewer = (*player.words.model).clone();
                    if detail {
                        fewer.open.as_mut().expect("open playlist").tracks.remove(2);
                    } else {
                        fewer.queue.remove(2);
                    }
                    fewer.generation += 1;
                    player.words.model = Arc::new(fewer);
                    bar.sync_player(&player.words.model, false);
                }
                if let Some((_, frame)) = &mut scene.toolbar {
                    frame.player = bar.frame(true, 0).player;
                }
            }
            frames.push((
                format!("player-{view_name}-{language}"),
                shoot_frame(device, gpu, &mut scene, size)?,
            ));
        }
    }
    Ok(frames)
}

/// What the panel is doing in a player frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelShot {
    None,
    Queue,
    Drag,
    Playlists,
    Rename,
    /// The playlists tab with the source list open.
    Source,
    /// ADR-0234: a playlist's card; on the song select with `DetailSelect`.
    Detail,
    DetailSelect,
    /// The "add to playlist" menu open from a queue row.
    Menu,
    /// The pointer on a playlist row's pencil: the row's icons and a tooltip.
    HoverRow,
    /// A queue row on its way out, part of the way.
    Removing,
    DetailRemoving,
    HeaderTip,
    /// The midpoint of a playlist card's slide over the tabs.
    DetailMid,
}

/// The player's model of the frames: the queue and playlists of the design mockups.
fn shot_model(
    registry: &Arc<FontRegistry>,
    theme: &Theme,
    language: &str,
    source: Option<&str>,
) -> slam_ui::toolbar::PlayerSnapshot {
    use slam_ui::toolbar::{PlayerSnapshot, PlaylistRow, QueueRow, Repeat, row_text_widths};
    let ru = language == "ru";
    let widths =
        |title: &str, artist: &str| row_text_widths(Arc::clone(registry), theme, title, artist);
    let row = |title: &str, artist: &str, set: u32| QueueRow {
        title: title.into(),
        artist: artist.into(),
        widths: widths(title, artist),
        length_ms: 0,
        set,
        in_playlists: 0,
    };
    let queue = vec![
        row(
            if ru {
                "Тёмный полёт мечтателя в ночном небе над городом"
            } else {
                "Dark Flight Dreamer of the Midnight Sky Above the Quiet Sleeping City"
            },
            "ALiCE'S EMOTiON",
            1,
        ),
        row("ATTITUDE (TV Size)", "aespa", 2),
        row("El Mismo Sol (Cut Ver.)", "Alvaro Soler", 3),
        row("Bunny Girl", "AKASAKI", 4),
        row("A Dark Omen", "AngelMaker", 5),
        row("Hold on to your hat", "Somebody", 6),
        row("Last one", "Someone", 7),
    ];
    let names: [(&str, &str, u32); 3] = if ru {
        [
            ("Разминка", "12 песен", 4),
            ("Стримы", "8 песен", 4),
            (
                "Опенинги аниме и очень длинное название плейлиста",
                "21 песня",
                3,
            ),
        ]
    } else {
        [
            ("Warm-up", "12 songs", 4),
            ("Streams", "8 songs", 4),
            ("Anime OPs", "21 songs", 3),
        ]
    };
    let playlists = names
        .iter()
        .map(|(name, detail, known)| PlaylistRow {
            name: (*name).into(),
            name_width: widths(name, "")[0],
            count: 12,
            minutes: 0,
            detail: (*detail).into(),
            sets: [1, 2, 3, 4],
            sets_known: *known as u8,
        })
        .collect();
    // The playlist "Streams" (1) has these tracks, the long title among them; the menu's
    // check marks are on the playlists that have the second queue row.
    let tracks = [3_usize, 0, 1, 4, 2, 5, 6]
        .iter()
        .map(|&i| queue[i].clone())
        .collect();
    let mut queue = queue;
    queue[1].in_playlists = 0b011;
    PlayerSnapshot {
        generation: 1,
        shuffle: true,
        repeat: Repeat::All,
        source: source.map(Arc::from),
        queue,
        playlists,
        open: Some(slam_ui::toolbar::OpenPlaylist { index: 1, tracks }),
        playing_in: 0b001,
        selected_in: 0b100,
        playing: true,
    }
}

/// Presses the queue button, the tab and so on through the toolbar's own input, as a user
/// would, so that the frame shows the real state.
fn drive_panel(
    bar: &mut Toolbar,
    layout: &ToolbarLayout,
    model: &Arc<slam_ui::toolbar::PlayerSnapshot>,
    shot: PanelShot,
) {
    use slam_ui::toolbar::PanelTab;
    let centre = |r: slam_ui::menu::Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
    let queue_button = if layout.is_pill() {
        layout.pill_parts().buttons[3]
    } else {
        layout.player_rects(0.0).buttons[5]
    };
    let (x, y) = centre(queue_button);
    bar.press(x, y, layout);
    bar.release(layout);
    let select = shot == PanelShot::DetailSelect;
    bar.sync_player(model, select);
    let panel = |bar: &Toolbar| bar.frame(true, 0).player.expect("popup open").panel;
    if matches!(
        shot,
        PanelShot::Playlists
            | PanelShot::Rename
            | PanelShot::Source
            | PanelShot::Detail
            | PanelShot::DetailSelect
            | PanelShot::DetailRemoving
            | PanelShot::DetailMid
            | PanelShot::HoverRow
    ) {
        let geom = layout.panel_geom_for(&panel(bar).shape(), model);
        let (x, y) = centre(geom.tabs[PanelTab::Playlists.index()]);
        bar.press(x, y, layout);
        bar.release(layout);
    }
    let state = panel(bar);
    let geom = layout.panel_geom_for(&state.shape(), model);
    let sizes = geom.sizes(model);
    match shot {
        PanelShot::Drag => {
            let row = geom.row_in(&sizes, 1, 0.0);
            let (hx, hy) = centre(geom.queue_row(row).handle);
            bar.press(hx, hy, layout);
            let target = geom.row_in(&sizes, 3, 0.0);
            bar.pointer(hx, target.y + target.height * 0.6, layout);
        }
        PanelShot::Rename => {
            bar.sync_player(model, false);
            let row = geom.row_in(&sizes, 0, 0.0);
            let (rx, ry) = centre(geom.playlist_row(row, false).rename);
            bar.press(rx, ry, layout);
            bar.release(layout);
            bar.sync_player(model, false);
        }
        PanelShot::Source => {
            let (sx, sy) = centre(geom.source);
            bar.press(sx, sy, layout);
            bar.release(layout);
        }
        PanelShot::Detail | PanelShot::DetailSelect | PanelShot::DetailRemoving => {
            let row = geom.row_in(&sizes, 1, 0.0);
            let (cx, cy) = centre(geom.playlist_row(row, false).collage);
            bar.press(cx, cy, layout);
            bar.release(layout);
            bar.sync_player(model, select);
        }
        PanelShot::Menu => {
            let row = geom.row_in(&sizes, 1, 0.0);
            let (px, py) = centre(geom.queue_row(row).add);
            bar.press(px, py, layout);
            bar.release(layout);
        }
        PanelShot::HoverRow => {
            let row = geom.row_in(&sizes, 1, 0.0);
            let (rx, ry) = centre(geom.playlist_row(row, false).rename);
            bar.pointer(rx, ry, layout);
        }
        _ => {}
    }
}
