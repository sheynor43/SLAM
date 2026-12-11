//! Screenshots of the settings panel (ADR-0210) in several states, a viewing aid for
//! comparing it with the design mockups. The panel is driven through a real [`ShellState`]
//! with key and pointer events, and drawn as the shell draws it (backdrop, panel, the skin
//! preview over its strip) on a plain background, on the same headless OpenGL as the plays'.
//! There are no references: the frames are looked at, not compared.

use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_input::{InputEvent, InputKind, TextChunk};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::upload::TextureLoaderConfig;
use slam_render::{Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::settings_screen::panel::{panel_pose, panel_width, push_backdrop};
use slam_ui::settings_screen::{RowKind, SettingsView, widget_of};
use slam_ui::theme::{ColourScheme, Theme};
use slam_ui::toolbar::{NowPlayingText, Toolbar, ToolbarFrame, ToolbarLabels, ToolbarView};

use super::intro::{Gl, Gpu, draw_layers, settle, with_headless_gl};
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
const KEY_DELETE: u16 = 76;
/// The default right hit key, X.
const KEY_X: u16 = 27;

/// How many frames of a shot the draw clock moves for, and by how much each.
const MOVING_FRAMES: u32 = 40;
const FRAME_NS: u64 = 50_000_000;

/// Where the pointer rests for the `hover-toggle` frame, in window points.
const HOVER_AT: (f32, f32) = (440.0, 790.0);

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
    /// The toolbar and its frame, drawn instead of the panel.
    toolbar: Option<(ToolbarView, ToolbarFrame)>,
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

    /// Presses Down on the open key page until `row` has the focus.
    fn focus_page_row(&mut self, row: Row, snapshot: &mut ShellSnapshot) -> Result<(), String> {
        for _ in 0..60 {
            if self.screen()?.focus() == row as usize {
                return Ok(());
            }
            self.press(&[KEY_DOWN], snapshot);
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
    if let Ok(frames) = &mut frames {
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
    // The toolbar's quick settings: a slider and a toggle, in the toolbar's own scale.
    if let Ok(frames) = &mut frames {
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
    gpu.destroy(device);
    frames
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
    };
    let mut view = ToolbarView::new(registry, scene.theme, &labels);
    view.lay_out_for(size.width as f32, size.height as f32);
    let mut bar = Toolbar::new();
    bar.set_pins(&[row as u16]);
    bar.show_popup(0, widget_of(kind), 0);
    scene.toolbar = Some((view, bar.frame(true, 12 * 60 + 51)));
    shoot_frame(device, gpu, &mut scene, size)
}

/// The views and the shell for `theme`.
fn build(device: &mut Gl, theme: Theme, size: Extent) -> Result<(Scene, Driver), String> {
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Arc::new(Localizer::builtin().map_err(|e| e.to_string())?);
    let mut settings = Settings::default();
    // Toggle FPS on Right hit's key: the page shows the conflict.
    settings.hotkeys.toggle_fps = Some(Combo {
        mods: Mods::default(),
        input: Input::Key(KEY_X),
    });
    // A few settings off their defaults: their rows show the changed dot.
    settings.audio.master_volume = 0.7;
    settings.audio.menu_music = false;
    let rows = Rows::new(&settings);
    let (link, uploads, shown, _loader) =
        crate::skin_preview::spawn(&TextureLoaderConfig::new(device.limits()))
            .map_err(|e| format!("the skin preview loader: {e}"))?;
    let mut shell = ShellState::new(theme, size.width as f32, size.height as f32, 1.0)
        .with_settings(settings.clone())
        .with_preview_link(link)
        .with_fonts(Arc::clone(&registry));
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
        toolbar: None,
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
    // Whether a shot lets the animations end first: not while a hold is filling.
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
    // Delete held on the focused changed row: the reset button's ring fills.
    driver.tick(&[key(KEY_DELETE, true)], &mut snapshot);
    for _ in 0..30 {
        driver.tick(&[], &mut snapshot);
    }
    settles.set(false);
    // The draw clock reads what the update clock does for the hold.
    scene.clock = driver.now;
    scene.frozen = true;
    shoot("reset-hold", driver, &mut snapshot, scene, device, gpu)?;
    scene.frozen = false;
    settles.set(true);
    driver.tick(&[key(KEY_DELETE, false)], &mut snapshot);
    // Down to the buffer size, which has the latency line under it.
    driver.press(&[KEY_DOWN; 12], &mut snapshot);
    shoot("audio-buffer", driver, &mut snapshot, scene, device, gpu)?;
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

    driver.tab_to(10, &mut snapshot)?;
    shoot("feedback", driver, &mut snapshot, scene, device, gpu)?;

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

fn draw_panel(
    device: &mut Gl,
    gpu: &mut Gpu,
    scene: &mut Scene,
    size: Extent,
) -> Result<(), String> {
    let (width, height) = (size.width as f32, size.height as f32);
    scene.shapes.clear();
    scene.text.clear();
    let mut split = None;
    if let Some((view, frame)) = &mut scene.toolbar {
        split = view.push(
            &mut scene.shapes,
            &mut scene.text,
            &mut scene.glyphs,
            &mut scene.settings,
            frame,
            &NowPlayingText::default(),
            None,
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
        split = scene.settings.push(
            &mut scene.shapes,
            &mut scene.text,
            &mut scene.glyphs,
            panel_width(width, height, &scene.theme),
            height,
            &panel.settings,
            panel_pose(panel.openness),
            gpu.white,
            scene.clock,
        );
        if let Some(strip) = scene.settings.strip() {
            scene
                .preview
                .push(&mut scene.shapes, &strip, &scene.snapshot.skin_preview);
        }
    }
    draw_layers(device, gpu, &scene.shapes, &scene.text, size, split)
}
