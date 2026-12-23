//! The pause and fail menus: lazer's `GameplayMenuOverlay` with its `PauseOverlay` and
//! `FailOverlay` (ADR-0052), drawn in one of three styles (ADR-0122): SLAM's rounded shapes,
//! lazer's, or stable's from the skin.
//!
//! The update side ([`GameplayMenu`]) belongs to the play session: which menu shows, which
//! button is selected, and what the keys and the mouse do to them. It goes to the draw side
//! as a fixed-size [`MenuSnapshot`]; [`MenuView`] draws it over the play.
//!
//! The buttons are plain rectangles: no shear, glow, flash on click or text scale of lazer's
//! `DialogButton`, only its width on selection. The fail menu's footer holds the button that
//! saves the failed attempt's replay (ADR-0084), labelled rather than an icon. The menus'
//! sounds (ADR-0157): the session plays the `pause-loop` ([`crate::pause_loop`]); the button
//! sounds go to the host as [`MenuCues`].
//!
//! The active HUD layout's `pause` section moves, scales, fades and hides the parts each
//! style lays out ([`MenuPlacement`], ADR-0199).

use std::sync::Arc;

use slam_input::{InputEvent, InputKind, MouseButton};
use slam_osu::Vec2;
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Sprite, SpriteBatch};
use slam_text::{
    FamilyId, FontRegistry, GlyphCache, GlyphKey, HEADING_FAMILY, Layout, LayoutContext, TextStats,
    TextStyle, UI_FAMILY, push_layout,
};
use slam_ui::hud_layout::{ComponentKind, LayoutElement, SlotPlacement};
use slam_ui::theme::{ColourScheme, Theme};
use slam_ui::widgets::{Look, draw};

use crate::hotkeys::MenuKey;
use crate::hud::{NumberText, Template, format_accuracy, number_text};
use crate::practice::BarLayout;
use crate::session::PauseTextures;

const NS_PER_MS: f64 = 1_000_000.0;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (TRANSITION_DURATION, button_height, background_alpha)
/// How long the menu fades in and out, in nanoseconds.
pub const TRANSITION_NS: u64 = 200_000_000;
const BUTTON_HEIGHT: f32 = 80.0;
pub const BACKGROUND_ALPHA: f32 = 0.75;
/// Space between the buttons.
const BUTTON_SPACING: f32 = 2.0;
/// Space between the buttons and the window's sides.
const BUTTON_PADDING: f32 = 50.0;
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailOverlay.cs (load)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/UserInterface/TwoLayerButton.cs (SIZE_EXTENDED)
/// Height of the fail menu's footer, which holds the button to save the replay.
const FAIL_FOOTER_HEIGHT: f32 = 50.0;
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailOverlay.cs (load)
const FOOTER_COLOUR: Color = hex(0x33, 0x33, 0x33);
/// The save button's size: lazer's `Width = 300` and the height `SaveFailedScoreButton` gives it.
const SAVE_BUTTON_SIZE: [f32; 2] = [300.0, 30.0];
const SAVE_TEXT_SIZE: f32 = slam_ui::theme::typography::BASE;
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/UserInterface/OsuAnimatedButton.cs (hoverColour, DimColour)
/// The white over a hovered button.
const SAVE_HOVER_ALPHA: f32 = 0.1;
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs (Gray4, Gray9)
const GRAY4: Color = hex(0x44, 0x44, 0x44);
const GRAY9: Color = hex(0x99, 0x99, 0x99);
const TITLE_SIZE: f32 = slam_ui::theme::typography::XXXL;
const TITLE_WEIGHT: u16 = slam_ui::theme::typography::STRONG;
const INFO_SIZE: f32 = slam_ui::theme::typography::BASE;
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuFont.cs (GetFont)
/// Lazer's default weight, medium.
const INFO_WEIGHT: u16 = slam_ui::theme::typography::BODY;
const BOLD: u16 = slam_ui::theme::typography::STRONG;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/UserInterface/DialogButton.cs (idle_width, hover_width, hover_duration, spriteText)
/// The coloured part of a button, as a part of the button's width.
const IDLE_WIDTH: f32 = 0.8;
const HOVER_WIDTH: f32 = 0.9;
/// How long a button widens when selected, in nanoseconds; it narrows in half the time.
const HOVER_NS: u64 = 400_000_000;
const BUTTON_TEXT_SIZE: f32 = slam_ui::theme::typography::BASE;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Containers/ScalingContainer.cs (ScalingContainerTargetDrawSize)
/// The size the interface is laid out at; it scales to fit the window.
const TARGET_SIZE: [f32; 2] = [1024.0, 768.0];

/// Most buttons a menu has.
pub const MAX_BUTTONS: usize = 4;

/// Room for the shapes of any menu: the SLAM one has the most, cards with outlines and glows.
pub const MAX_MENU_SHAPES: usize = 160;

mod slam;
use slam::SlamView;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs (Yellow, YellowDark, Green)
const YELLOW: Color = hex(0xff, 0xcc, 0x22);
const YELLOW_DARK: Color = hex(0xee, 0xaa, 0x00);
const GREEN: Color = hex(0x88, 0xb3, 0x00);
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (AddButton for OnQuit)
const QUIT_RED: Color = hex(170, 27, 39);

const fn hex(r: u8, g: u8, b: u8) -> Color {
    Color::rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

/// Which menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    /// Paused: continue, retry or quit.
    Pause,
    /// Failed: retry or quit.
    Fail,
}

/// A button of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuButton {
    Continue,
    Retry,
    Quit,
    /// Save a failed replay. A row in the SLAM style, a footer elsewhere.
    SaveReplay,
    /// Goes on from the fail in practice (ADR-0262).
    Practice,
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/SaveFailedScoreButton.cs (load)
/// What the fail menu's save button does (ADR-0084).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReplaySave {
    /// It saves the replay.
    #[default]
    Available,
    /// The replay went to be saved; the button is disabled.
    Saved,
    /// There is no replay to save (the recording overflowed); the button is disabled.
    Unavailable,
}

impl MenuKind {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (load)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (FailOverlay, PauseOverlay)
    /// The buttons from top to bottom. The fail menu has no continue.
    pub fn buttons(self) -> &'static [MenuButton] {
        match self {
            MenuKind::Pause => &[MenuButton::Continue, MenuButton::Retry, MenuButton::Quit],
            MenuKind::Fail => &[MenuButton::Retry, MenuButton::Quit],
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PauseOverlay.cs (BackAction)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (BackAction)
    /// The button Back presses: the first when paused (continue), the last otherwise (quit).
    pub fn back_button(self) -> MenuButton {
        let buttons = self.buttons();
        match self {
            MenuKind::Pause => buttons[0],
            MenuKind::Fail => buttons[buttons.len() - 1],
        }
    }
}

impl ReplaySave {
    /// Its place in [`MenuLabels`]' order: saves, saved, unavailable.
    fn index(self) -> usize {
        match self {
            ReplaySave::Available => 0,
            ReplaySave::Saved => 1,
            ReplaySave::Unavailable => 2,
        }
    }
}

impl MenuButton {
    pub fn colour(self) -> Color {
        match self {
            MenuButton::Continue => GREEN,
            MenuButton::Retry => YELLOW_DARK,
            MenuButton::Quit => QUIT_RED,
            MenuButton::SaveReplay | MenuButton::Practice => GRAY4,
        }
    }
}

/// An easing of osu-framework's `DefaultEasingFunction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Easing {
    In,
    OutQuint,
}

impl Easing {
    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (In, OutQuint)
    fn apply(self, time: f64) -> f64 {
        match self {
            Easing::In => time * time,
            Easing::OutQuint => {
                let time = time - 1.0;
                time * time * time * time * time + 1.0
            }
        }
    }
}

/// A value moving from one number to another, as a framework transform started from the
/// value at the time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    start_ns: u64,
    duration_ns: u64,
    easing: Easing,
}

impl Tween {
    /// A value standing at `value`.
    const fn at(value: f32) -> Tween {
        Tween {
            from: value,
            to: value,
            start_ns: 0,
            duration_ns: 0,
            easing: Easing::In,
        }
    }

    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/Transform.cs (Apply)
    /// The value at engine time `now_ns`.
    pub fn value_at(&self, now_ns: u64) -> f32 {
        let elapsed = now_ns.saturating_sub(self.start_ns);
        if elapsed >= self.duration_ns {
            return self.to;
        }
        let t = self
            .easing
            .apply(elapsed as f64 / NS_PER_MS / (self.duration_ns as f64 / NS_PER_MS));
        self.from + (self.to - self.from) * t as f32
    }

    /// Moves to `to` from the value at `now_ns`.
    fn retarget(&mut self, to: f32, now_ns: u64, duration_ns: u64, easing: Easing) {
        *self = Tween {
            from: self.value_at(now_ns),
            to,
            start_ns: now_ns,
            duration_ns,
            easing,
        };
    }
}

/// What the menu shows below its buttons, as of when it showed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuInfo {
    /// Times the play was restarted.
    pub retries: u32,
    /// How far into the playable part of the beatmap, 0..=100.
    pub progress: u8,
    /// Accuracy, 0..=1.
    pub accuracy: f64,
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (getSongProgress)
/// The song progress the menu shows at gameplay time `time`: through the playable part of
/// the beatmap (`first..last`), 0..=100, truncated.
pub fn song_progress(time: f64, first: f64, last: f64) -> u8 {
    let length = last - first;
    if length == 0.0 {
        return 0;
    }
    ((time - first) / length * 100.0).clamp(0.0, 100.0) as u8
}

/// Additional attempt statistics displayed by the SLAM pause and fail menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlamMenuInfo {
    pub elapsed_seconds: u32,
    pub duration_seconds: u32,
    pub combo: u32,
    pub max_combo: u32,
    pub misses: u32,
}

/// Where the menus' parts go relative to the slots their style lays out: the active HUD
/// layout's `pause` section (ADR-0199). Fixed size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MenuPlacement {
    /// The dim and stable's background image: only alpha and visibility.
    pub background: SlotPlacement,
    pub title: SlotPlacement,
    /// The column of buttons as a whole.
    pub buttons: SlotPlacement,
    /// The retries, progress and accuracy lines as a block.
    pub info: SlotPlacement,
    /// The fail menu's save button; the footer follows only its alpha and visibility.
    pub save: SlotPlacement,
}

impl MenuPlacement {
    /// The placement the first element of each kind in `section` gives; a part without one
    /// stays where its style puts it.
    pub fn from_section(section: &[LayoutElement]) -> MenuPlacement {
        let find = |kind| SlotPlacement::find(section, &kind);
        MenuPlacement {
            background: find(ComponentKind::PauseBackground),
            title: find(ComponentKind::PauseTitle),
            buttons: find(ComponentKind::PauseButtons),
            info: find(ComponentKind::PauseInfo),
            save: find(ComponentKind::PauseSaveReplay),
        }
    }
}

/// The smallest text scale texts are laid out at: a part scaled to nothing is not drawn.
const MIN_TEXT_SCALE: f32 = 0.01;

/// The scale `part`'s texts are laid out at.
fn text_scale(part: &SlotPlacement) -> f32 {
    part.text_scale().max(MIN_TEXT_SCALE)
}

/// `alpha` times the part's own, 0 when it is hidden.
fn part_alpha(part: &SlotPlacement, alpha: f32) -> f32 {
    if part.visible {
        alpha * part.alpha
    } else {
        0.0
    }
}

/// The least room between the menu's buttons and the practice bar, in the bar's units.
const BAR_GAP: f32 = 24.0;

/// Where the menu's parts are on a window: lazer's grid of the title, the buttons, the
/// information and the footer, in the interface scaled to fit 1024×768.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuLayout {
    /// Window units per interface unit.
    pub scale: f32,
    /// Vertical centre of the title.
    pub title_y: f32,
    /// Vertical centre of the information.
    pub info_y: f32,
    /// Left edge and width of the buttons.
    button_x: f32,
    button_width: f32,
    /// Top of the first button, a button's height and the distance between two tops.
    buttons_top: f32,
    button_height: f32,
    button_step: f32,
    /// Top of the footer: the window's bottom when there is none.
    pub footer_top: f32,
    /// How many buttons the menu has.
    buttons: usize,
    /// Save replay occupies the third row of the SLAM fail menu.
    slam_fail: bool,
    slam_save: ([f32; 2], [f32; 2]),
    slam_progress: ([f32; 2], [f32; 2]),
    /// The window's size.
    window: [f32; 2],
    /// The layout's placement of the parts (ADR-0199), applied by [`MenuLayout::of`].
    pub placement: MenuPlacement,
}

impl MenuLayout {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (load)
    /// The layout of menu `kind` on a window of `width` × `height` units (as
    /// `DrawSizePreservingFillContainer` with the `Minimum` strategy scales). The rows around
    /// the buttons share the height left by them and the footer; the title and the
    /// information are centred in theirs.
    pub fn new(width: f32, height: f32, kind: MenuKind, ui_scale: f32) -> MenuLayout {
        let scale = Self::scale(width, height, ui_scale);
        let count = kind.buttons().len() as f32;
        let block = (count * BUTTON_HEIGHT + (count - 1.0).max(0.0) * BUTTON_SPACING) * scale;
        let footer = match kind {
            MenuKind::Pause => 0.0,
            MenuKind::Fail => FAIL_FOOTER_HEIGHT * scale,
        };
        let row = ((height - block - footer) / 2.0).max(0.0);
        let padding = BUTTON_PADDING * scale;
        MenuLayout {
            scale,
            title_y: row / 2.0,
            info_y: row + block + row / 2.0,
            button_x: padding,
            button_width: (width - 2.0 * padding).max(0.0),
            buttons_top: row,
            button_height: BUTTON_HEIGHT * scale,
            button_step: (BUTTON_HEIGHT + BUTTON_SPACING) * scale,
            footer_top: height - footer,
            buttons: kind.buttons().len(),
            slam_fail: false,
            slam_save: ([0.0; 2], [0.0; 2]),
            slam_progress: ([0.0; 2], [0.0; 2]),
            window: [width, height],
            placement: MenuPlacement::default(),
        }
    }

    /// Window units per interface unit on a window of `width` × `height` units, times the
    /// interface scale `ui_scale` (ADR-0118).
    pub fn scale(width: f32, height: f32, ui_scale: f32) -> f32 {
        (width / TARGET_SIZE[0]).min(height / TARGET_SIZE[1]) * ui_scale
    }

    /// Top left and size of button `index`: its whole hit area.
    pub fn button(&self, index: usize) -> ([f32; 2], [f32; 2]) {
        if self.slam_fail && index == 2 {
            self.save_button(self.window[0])
        } else {
            self.row(index)
        }
    }

    fn row(&self, index: usize) -> ([f32; 2], [f32; 2]) {
        (
            [
                self.button_x,
                self.buttons_top + index as f32 * self.button_step,
            ],
            [self.button_width, self.button_height],
        )
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailOverlay.cs (load)
    /// Top left and size of the fail menu's save button, centred in the footer.
    /// The layout's placement moves and scales it from there (ADR-0199).
    pub fn save_button(&self, width: f32) -> ([f32; 2], [f32; 2]) {
        if self.slam_fail {
            let (at, size) = self.slam_save;
            return self
                .placement
                .save
                .place(at, size, self.window[0], self.window[1]);
        }
        let [w, h] = SAVE_BUTTON_SIZE.map(|v| v * self.scale);
        let footer = FAIL_FOOTER_HEIGHT * self.scale;
        self.placement.save.place(
            [(width - w) / 2.0, self.footer_top + (footer - h) / 2.0],
            [w, h],
            self.window[0],
            self.window[1],
        )
    }

    /// Top left of a text of `size` laid out at `part`'s text scale, which its style centres
    /// on `centre` (ADR-0199); `None` when the part is hidden or scaled to nothing.
    pub fn place_text(
        &self,
        part: &SlotPlacement,
        centre: [f32; 2],
        size: [f32; 2],
    ) -> Option<[f32; 2]> {
        if !part.visible || part.text_scale() <= 0.0 {
            return None;
        }
        let s = text_scale(part);
        let slot = [size[0] / s, size[1] / s];
        let uniform = SlotPlacement {
            scale: [s, s],
            ..*part
        };
        let top_left = [centre[0] - slot[0] / 2.0, centre[1] - slot[1] / 2.0];
        Some(
            uniform
                .place(top_left, slot, self.window[0], self.window[1])
                .0,
        )
    }

    /// This layout with the buttons' column placed by `placement` (ADR-0199): the column
    /// moves and scales as a whole, each button's height and step with its vertical scale.
    fn placed(self, placement: MenuPlacement) -> MenuLayout {
        let part = placement.buttons;
        let count = self.buttons as f32;
        let block = self.button_step * (count - 1.0).max(0.0) + self.button_height;
        let ([x, y], [w, _]) = part.place(
            [self.button_x, self.buttons_top],
            [self.button_width, block],
            self.window[0],
            self.window[1],
        );
        MenuLayout {
            button_x: x,
            button_width: w,
            buttons_top: y,
            button_height: self.button_height * part.scale[1],
            button_step: self.button_step * part.scale[1],
            placement,
            ..self
        }
    }

    /// The layout of `menu` on a window of `width` × `height` units in its style: SLAM's
    /// buttons are narrower and centred, the rest as lazer's.
    /// The layout's `pause` section then places the parts (ADR-0199).
    pub fn of(width: f32, height: f32, menu: &MenuSnapshot) -> MenuLayout {
        let mut layout = Self::styled(width, height, menu);
        if menu.practising {
            layout = layout.above_practice_bar();
        }
        layout.placed(menu.placement)
    }

    /// This layout moved up, if it has to be, for its buttons to end above the practice
    /// bar.
    fn above_practice_bar(self) -> MenuLayout {
        let bar = BarLayout::new(self.window[0], self.window[1]);
        let count = self.buttons.max(1) as f32;
        let bottom = self.buttons_top + self.button_step * (count - 1.0) + self.button_height;
        let over = (bottom + BAR_GAP * bar.unit - bar.plate[1]).max(0.0);
        let up = over.min(self.buttons_top);
        // Already at the top, the buttons come closer together.
        let closer = (over - up) / (count - 1.0).max(1.0);
        let ([save_x, save_y], save_size) = self.slam_save;
        MenuLayout {
            buttons_top: self.buttons_top - up,
            button_step: self.button_step - closer,
            title_y: self.title_y - up,
            info_y: self.info_y - up,
            slam_save: ([save_x, save_y - up], save_size),
            ..self
        }
    }

    /// [`MenuLayout::of`] before the layout's placement.
    fn styled(width: f32, height: f32, menu: &MenuSnapshot) -> MenuLayout {
        let layout = MenuLayout::new(width, height, menu.kind, menu.ui_scale);
        match menu.style {
            MenuStyle::Slam => {
                let scale = layout.scale.min(width / 480.0).min(height / 600.0);
                let w = SLAM_BUTTON_WIDTH * scale;
                let count = menu.buttons().len();
                let h = 52.0 * scale;
                let step = 60.0 * scale;
                let block = h + step * (count - 1) as f32;
                // The title, subtitle and chips sit above this stack, with the
                // progress bar and timestamps below. Keep the whole group centred.
                let top = (height - block) / 2.0 + 34.0 * scale;
                MenuLayout {
                    scale,
                    button_x: (width - w) / 2.0,
                    button_width: w,
                    buttons_top: top,
                    button_height: h,
                    button_step: step,
                    buttons: count,
                    title_y: top - 108.0 * scale,
                    info_y: top - 24.0 * scale,
                    footer_top: height,
                    slam_fail: menu.kind == MenuKind::Fail,
                    slam_save: ([(width - w) / 2.0, top + 2.0 * step], [w, h]),
                    slam_progress: (
                        [(width - w) / 2.0, top + block + 18.0 * scale],
                        [w, 4.0 * scale],
                    ),
                    ..layout
                }
            }
            // Stable's buttons, each in a box as large as the largest, stacked about the
            // middle of the screen's thirds (McOsu `OsuPauseMenu::updateLayout`); the fail
            // menu skips the first.
            // Ported from McOsu db2add2: src/App/Osu/OsuPauseMenu.cpp (updateLayout)
            MenuStyle::Stable => {
                let unit = stable_unit(width, height, menu.ui_scale);
                let max = menu.stable_sizes.iter().fold([0.0f32; 2], |m, s| {
                    [m[0].max(s[0] * unit), m[1].max(s[1] * unit)]
                });
                let third = height / STABLE_SLOTS as f32;
                let pinch = (third / 2.0 - max[1] / 2.0).max(0.0);
                // Slot 0 is moved down by the pinch and slot 2 up: the step shrinks by it.
                let top = |slot: f32| third * (slot + 0.5) - max[1] / 2.0 + pinch * (1.0 - slot);
                let first = match menu.kind {
                    MenuKind::Pause => 0.0,
                    MenuKind::Fail => 1.0,
                };
                MenuLayout {
                    button_x: (width - max[0]) / 2.0,
                    button_width: max[0],
                    buttons_top: top(first),
                    button_height: max[1],
                    button_step: third - pinch,
                    ..layout
                }
            }
            MenuStyle::Lazer => layout,
        }
    }

    /// The button of `buttons` under `at`, if any; none while the layout hides them.
    pub fn button_at(&self, at: Vec2, buttons: usize) -> Option<usize> {
        (0..buttons).find(|&index| {
            if if self.slam_fail && index == 2 {
                !self.placement.save.visible
            } else {
                !self.placement.buttons.visible
            } {
                return false;
            }
            let ([x, y], [w, h]) = self.button(index);
            contains(([x, y], [w, h]), at)
        })
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Primitives/RectangleF.cs (Contains)
fn contains(([left, top], [width, height]): ([f32; 2], [f32; 2]), at: Vec2) -> bool {
    left <= at.x && at.x < left + width && top <= at.y && at.y < top + height
}

impl MenuLayout {
    /// Whether `at` is over the save button of the fail menu on a window `width` units wide.
    /// Never while the layout hides it.
    pub fn over_save_button(&self, at: Vec2, width: f32) -> bool {
        self.placement.save.visible && contains(self.save_button(width), at)
    }
}

/// How the menus look (ADR-0122).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MenuStyle {
    /// SLAM's: narrower rounded buttons in the colour scheme's colours.
    Slam,
    /// Lazer's `GameplayMenuOverlay` (ADR-0052).
    #[default]
    Lazer,
    /// Stable's, from the skin's images.
    Stable,
}

/// Width of SLAM's buttons, in interface units.
const SLAM_BUTTON_WIDTH: f32 = 420.0;

// Ported from McOsu db2add2: src/App/Osu/OsuPauseMenu.cpp (updateLayout)
/// Stable's dim behind the menu and the button slots it lays out. Stable darkens the play
/// almost to black; McOsu's lighter grey dim (0.078 at 0.58) leaves it showing grey through.
const STABLE_DIM_ALPHA: f32 = 0.85;
const STABLE_DIM_GREY: f32 = 0.0;
const STABLE_SLOTS: usize = 3;
/// A stable button's pixels per image pixel: `getUIScale(256) / 411`, where `getUIScale` is
/// the height of the 4:3 area in units of 480.
const STABLE_UI_RATIO: f32 = 256.0;
const STABLE_BUTTON_DIVISOR: f32 = 411.0;
/// How much a selected stable button grows.
const STABLE_HOVER_SCALE: f32 = 1.1;

/// Top left and size of stable's pause background of display size `image` on a window of
/// `width` × `height`: stable's size (the window's height over 768), centred.
pub fn stable_background([width, height]: [f32; 2], image: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let fit = height / 768.0;
    let size = [image[0] * fit, image[1] * fit];
    ([(width - size[0]) / 2.0, (height - size[1]) / 2.0], size)
}

/// A stable button's window pixels per display unit: `getUIScale(256) / 411` on the 4:3
/// area inside a `width` × `height` window, times the pause menu's scale.
// Ported from McOsu db2add2: src/App/Osu/Osu.cpp (getUIScale)
fn stable_unit(width: f32, height: f32, ui_scale: f32) -> f32 {
    let area = height.min(width * 3.0 / 4.0);
    STABLE_UI_RATIO * area / 480.0 / STABLE_BUTTON_DIVISOR * ui_scale
}

/// What the draw side needs of the menu. Fixed size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuSnapshot {
    /// The menu showing, or the last one while it fades out.
    pub kind: MenuKind,
    pub visible: bool,
    /// The whole menu's alpha.
    pub alpha: Tween,
    /// The coloured part of each button as a part of its width.
    pub widths: [Tween; MAX_BUTTONS],
    pub info: MenuInfo,
    pub slam_info: SlamMenuInfo,
    pub hotkey_hints: bool,
    /// Allow the entry slide in the full animation mode.
    pub full_motion: bool,
    /// A confirmed action fills as the menu dissolves; session timing is unchanged.
    pub pressed: Option<MenuButton>,
    pub press_fill: Tween,
    /// The fail menu's save button.
    pub replay_save: ReplaySave,
    /// The fail menu offers practice (`gameplay.practice`).
    pub practice_allowed: bool,
    /// How long the practice bar takes to open or close.
    pub practice_ns: u64,
    /// Practice is under way: its bar has the window's bottom, so the menu leaves out its
    /// progress line and key hints and keeps above the bar.
    pub practising: bool,
    /// The mouse is over the save button.
    pub save_hovered: bool,
    /// Multiplies the scale the menu fits the window with: the pause menu scale setting
    /// (ADR-0122).
    pub ui_scale: f32,
    /// How the menu looks (ADR-0122).
    pub style: MenuStyle,
    /// The colour scheme of SLAM's style (ADR-0117).
    pub scheme: ColourScheme,
    /// Whether SLAM's style glows and shines (ADR-0123).
    pub effects: bool,
    /// Blur radius from the interface theme, in reference pixels.
    pub background_blur: f32,
    /// The display sizes of the skin's stable buttons (continue, retry, back) the stable
    /// style lays out (ADR-0122).
    pub stable_sizes: [[f32; 2]; 3],
    /// Where the layout puts the parts (ADR-0199).
    pub placement: MenuPlacement,
}

impl MenuSnapshot {
    fn buttons(&self) -> &'static [MenuButton] {
        if self.style == MenuStyle::Slam && self.kind == MenuKind::Fail {
            if self.practice_allowed {
                &[
                    MenuButton::Retry,
                    MenuButton::Practice,
                    MenuButton::SaveReplay,
                    MenuButton::Quit,
                ]
            } else {
                &[MenuButton::Retry, MenuButton::SaveReplay, MenuButton::Quit]
            }
        } else {
            self.kind.buttons()
        }
    }

    fn enabled(&self, button: MenuButton) -> bool {
        match button {
            MenuButton::Practice => self.practice_allowed,
            MenuButton::SaveReplay => self.replay_save == ReplaySave::Available,
            _ => true,
        }
    }
}

impl Default for MenuSnapshot {
    fn default() -> Self {
        MenuSnapshot {
            kind: MenuKind::Pause,
            visible: false,
            alpha: Tween::at(0.0),
            widths: [Tween::at(IDLE_WIDTH); MAX_BUTTONS],
            info: MenuInfo {
                retries: 0,
                progress: 0,
                accuracy: 1.0,
            },
            slam_info: SlamMenuInfo::default(),
            hotkey_hints: true,
            full_motion: true,
            pressed: None,
            press_fill: Tween::at(0.0),
            replay_save: ReplaySave::Available,
            practice_allowed: false,
            practice_ns: 220_000_000,
            practising: false,
            save_hovered: false,
            ui_scale: 1.0,
            style: MenuStyle::default(),
            scheme: ColourScheme::default(),
            effects: true,
            background_blur: Theme::default().background_blur,
            stable_sizes: [[0.0; 2]; 3],
            placement: MenuPlacement::default(),
        }
    }
}

/// The interface sounds the menu asks for (ADR-0157): the host plays them as its other menu
/// sounds, under its menu sound setting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuCues {
    /// Another button was selected (by the mouse or the keys).
    pub hover: bool,
    /// Continue or retry was pressed (`menuhit`).
    pub confirm: bool,
    /// Quit or the fail menu's save button was pressed: the button's click. Leaving the
    /// play sounds its own `menuback` as the screen goes, as lazer's `screen-back`.
    pub click: bool,
}

impl MenuCues {
    /// Notes the press of `button`.
    pub fn press(&mut self, button: MenuButton) {
        match button {
            MenuButton::Continue | MenuButton::Retry | MenuButton::Practice => self.confirm = true,
            MenuButton::Quit | MenuButton::SaveReplay => self.click = true,
        }
    }
}

/// The update side of the menu. Never allocates.
#[derive(Debug, Clone, Default)]
pub struct GameplayMenu {
    state: MenuSnapshot,
    /// The selected button (lazer's `SelectionCycleFillFlowContainer`).
    selected: Option<usize>,
    /// The button under the mouse.
    hovered: Option<usize>,
    /// The button the left mouse button went down on.
    pressed: Option<usize>,
    /// The mouse in window units, once it moved.
    pointer: Option<Vec2>,
    /// The left mouse button went down on the save button.
    save_pressed: bool,
    /// The sounds asked for since [`GameplayMenu::take_cues`].
    cues: MenuCues,
    transition_ns: Option<u64>,
    hover_ns: Option<u64>,
    press_pending: Option<MenuButton>,
}

impl GameplayMenu {
    /// What the draw side needs.
    pub fn snapshot(&self) -> MenuSnapshot {
        self.state
    }

    /// Sets the in-game interface scale the menu is laid out at (ADR-0118).
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.state.ui_scale = ui_scale;
    }

    /// Sets how the menu looks, the colour scheme of SLAM's style and the sizes of the
    /// skin's buttons stable's style lays out (ADR-0122).
    pub fn set_style(&mut self, style: MenuStyle, scheme: ColourScheme, stable: [[f32; 2]; 3]) {
        if self.state.style != style {
            self.forget_buttons();
        }
        self.state.style = style;
        self.state.scheme = scheme;
        self.state.stable_sizes = stable;
    }

    /// Drops the selection, the hover and a press under way: the buttons are others.
    fn forget_buttons(&mut self) {
        self.selected = None;
        self.hovered = None;
        self.pressed = None;
        self.save_pressed = false;
        self.state.save_hovered = false;
        self.state.widths = [Tween::at(IDLE_WIDTH); MAX_BUTTONS];
    }

    /// Places the parts as the active HUD layout's `pause` section says (ADR-0199).
    pub fn set_placement(&mut self, placement: MenuPlacement) {
        self.state.placement = placement;
    }

    /// Turns SLAM's style's glow and sheen on or off (ADR-0123).
    pub fn set_effects(&mut self, effects: bool) {
        self.state.effects = effects;
    }

    /// Captures the extended attempt data before showing an overlay.
    pub fn set_slam_info(&mut self, info: SlamMenuInfo) {
        self.state.slam_info = info;
    }

    /// Uses the interface motion and hint settings for SLAM menus.
    pub fn set_motion(&mut self, theme: &Theme) {
        self.transition_ns = Some(theme.transition_ns(300_000_000));
        self.hover_ns = Some(theme.transition_ns(120_000_000));
        self.state.hotkey_hints = theme.hotkey_hints;
        self.state.background_blur = theme.background_blur;
        self.state.full_motion = theme.animations == slam_ui::theme::Animations::Full;
        self.state.practice_ns = match theme.animations {
            slam_ui::theme::Animations::Off => 0,
            _ => Theme::ns(theme.practice_bar_ms),
        };
    }

    fn transition_duration(&self) -> u64 {
        if self.state.style == MenuStyle::Slam {
            self.transition_ns.unwrap_or(300_000_000)
        } else {
            TRANSITION_NS
        }
    }

    fn hover_duration(&self) -> u64 {
        if self.state.style == MenuStyle::Slam {
            self.hover_ns.unwrap_or(120_000_000)
        } else {
            HOVER_NS
        }
    }

    pub fn is_visible(&self) -> bool {
        self.state.visible
    }

    /// The menu showing, if one does.
    pub fn kind(&self) -> Option<MenuKind> {
        self.state.visible.then_some(self.state.kind)
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (PopIn, load)
    /// Shows `kind` at `now_ns` with `info` on a window of `size` units. Nothing is selected
    /// (a visibility change deselects); the button under the mouse is hovered but selects
    /// only once the mouse moves.
    pub fn show(&mut self, kind: MenuKind, info: MenuInfo, now_ns: u64, size: [f32; 2]) {
        self.state.kind = kind;
        self.state.visible = true;
        self.state.info = info;
        self.press_pending = None;
        self.state.pressed = None;
        self.state.press_fill = Tween::at(0.0);
        let duration = self.transition_duration();
        let easing = if self.state.style == MenuStyle::Slam {
            Easing::OutQuint
        } else {
            Easing::In
        };
        self.state.alpha.retarget(1.0, now_ns, duration, easing);
        self.deselect(now_ns);
        if self.state.style == MenuStyle::Slam {
            self.set_selected(Some(0), now_ns);
            self.cues.hover = false;
        }
        self.pressed = None;
        self.save_pressed = false;
        self.state.replay_save = ReplaySave::Available;
        let layout = MenuLayout::of(size[0], size[1], &self.state);
        self.hovered = self
            .pointer
            .and_then(|at| layout.button_at(at, self.state.buttons().len()));
        self.state.save_hovered = kind == MenuKind::Fail
            && self.state.style != MenuStyle::Slam
            && self
                .pointer
                .is_some_and(|at| layout.over_save_button(at, size[0]));
    }

    /// Sets what the save button does: the session knows whether there is a replay.
    pub fn set_replay_save(&mut self, save: ReplaySave) {
        self.state.replay_save = save;
        if let Some(index) = self
            .selected
            .filter(|&index| !self.state.enabled(self.state.buttons()[index]))
        {
            self.selected = None;
            self.state.widths[index] = Tween::at(IDLE_WIDTH);
        }
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (PopOut)
    /// Fades the menu out from `now_ns`.
    pub fn hide(&mut self, now_ns: u64) {
        if !self.state.visible {
            return;
        }
        self.state.visible = false;
        let duration = self.transition_duration();
        if self.state.style == MenuStyle::Slam && self.state.full_motion {
            self.state.pressed = self.press_pending.take();
            if self.state.pressed.is_some() {
                let fill_duration = self.hover_duration();
                self.state.press_fill = Tween::at(0.0);
                self.state
                    .press_fill
                    .retarget(1.0, now_ns, fill_duration, Easing::OutQuint);
            }
        }
        self.state.alpha.retarget(0.0, now_ns, duration, Easing::In);
        self.deselect(now_ns);
        self.pressed = None;
        self.save_pressed = false;
        self.state.save_hovered = false;
    }

    /// Hides the menu at once: the play starts over, as lazer's new player has no menu.
    ///
    /// The sounds not yet taken stay: the retry that restarts the play still sounds.
    pub fn reset(&mut self) {
        let (pointer, cues) = (self.pointer, self.cues);
        let (transition_ns, hover_ns) = (self.transition_ns, self.hover_ns);
        let state = MenuSnapshot {
            style: self.state.style,
            ui_scale: self.state.ui_scale,
            scheme: self.state.scheme,
            effects: self.state.effects,
            background_blur: self.state.background_blur,
            stable_sizes: self.state.stable_sizes,
            placement: self.state.placement,
            hotkey_hints: self.state.hotkey_hints,
            full_motion: self.state.full_motion,
            practice_allowed: self.state.practice_allowed,
            practice_ns: self.state.practice_ns,
            ..Default::default()
        };
        *self = GameplayMenu {
            pointer,
            cues,
            transition_ns,
            hover_ns,
            state,
            ..GameplayMenu::default()
        };
    }

    /// Whether practice is under way.
    pub fn set_practising(&mut self, practising: bool) {
        self.state.practising = practising;
    }

    /// Whether the fail menu offers practice.
    pub fn set_practice_allowed(&mut self, allowed: bool) {
        if self.state.practice_allowed != allowed {
            // The fail menu has another list of buttons: none of them is picked.
            self.forget_buttons();
        }
        self.state.practice_allowed = allowed;
    }

    /// Notes the press of `button`: the session acts on it, the host sounds it.
    pub fn note_press(&mut self, button: MenuButton) {
        self.cues.press(button);
        if self.state.visible && button != MenuButton::SaveReplay {
            self.press_pending = Some(button);
        }
    }

    /// The sounds asked for since the last call; clears them.
    pub fn take_cues(&mut self) -> MenuCues {
        std::mem::take(&mut self.cues)
    }

    /// Follows the mouse with `event`, whether the menu shows or not: a menu that shows
    /// hovers the button under it. Call it for every event before
    /// [`on_event`](Self::on_event).
    pub fn follow_pointer(&mut self, event: &InputEvent) {
        if let InputKind::MouseMove { x, y } = event.kind {
            self.pointer = Some(Vec2::new(x, y));
        }
    }

    /// Takes one input event on a window of `size` units, with the menu key it is (if any),
    /// after [`follow_pointer`](Self::follow_pointer). Returns the button it clicks, and
    /// whether the menu took the event (it then reaches nothing else).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (OnPressed, Button)
    pub fn on_event(
        &mut self,
        event: &InputEvent,
        key: Option<MenuKey>,
        size: [f32; 2],
    ) -> (Option<MenuButton>, bool) {
        let time = event.time_ns;
        if !self.state.visible {
            return (None, false);
        }
        let buttons = self.state.buttons();
        if let Some(key) = key {
            let clicked = match key {
                MenuKey::SelectPrevious => {
                    self.select_previous(time);
                    None
                }
                MenuKey::SelectNext => {
                    self.select_next(time);
                    None
                }
                MenuKey::Select => self
                    .selected
                    .map(|index| buttons[index])
                    .filter(|&button| self.state.enabled(button)),
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/SaveFailedScoreButton.cs (OnPressed)
                // Only the fail menu has the button.
                MenuKey::SaveReplay if self.state.kind == MenuKind::Fail => {
                    self.save_enabled().then_some(MenuButton::SaveReplay)
                }
                MenuKey::SaveReplay => return (None, false),
            };
            return (clicked, true);
        }
        let layout = MenuLayout::of(size[0], size[1], &self.state);
        let fail = self.state.kind == MenuKind::Fail && self.state.style != MenuStyle::Slam;
        match event.kind {
            InputKind::MouseMove { .. } => {
                let hovered = self
                    .pointer
                    .and_then(|at| layout.button_at(at, buttons.len()));
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/UserInterface/DialogButton.cs (OnHoverLost)
                if hovered != self.hovered
                    && let Some(left) = self.hovered
                    && self.selected == Some(left)
                {
                    self.set_selected(None, time);
                }
                self.hovered = hovered;
                // The button's `OnMouseMove`: moving over it selects it.
                if let Some(index) = hovered.filter(|&index| self.state.enabled(buttons[index])) {
                    self.set_selected(Some(index), time);
                }
                self.state.save_hovered = fail
                    && self
                        .pointer
                        .is_some_and(|at| layout.over_save_button(at, size[0]));
                (None, false)
            }
            // Ported from osu-framework 2026.921.1: osu.Framework/Input/MouseButtonEventManager.cs (HandleButtonUp)
            // A click is the left button going up over the button it went down on.
            InputKind::MouseButton {
                button: MouseButton::Left,
                down,
            } => {
                if down {
                    self.pressed = self.hovered;
                    self.save_pressed = self.state.save_hovered;
                    return (None, self.hovered.is_some() || self.save_pressed);
                }
                let clicked = self
                    .pressed
                    .take()
                    .filter(|&index| self.hovered == Some(index))
                    .map(|index| buttons[index]);
                // A disabled button takes the click without acting.
                let saved = std::mem::take(&mut self.save_pressed) && self.state.save_hovered;
                if saved {
                    let save = self.save_enabled().then_some(MenuButton::SaveReplay);
                    return (save, true);
                }
                (
                    clicked.filter(|&button| self.state.enabled(button)),
                    clicked.is_some(),
                )
            }
            _ => (None, false),
        }
    }

    fn save_enabled(&self) -> bool {
        self.state.replay_save == ReplaySave::Available
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Containers/SelectionCycleFillFlowContainer.cs (SelectNext, SelectPrevious)
    fn select_next(&mut self, now_ns: u64) {
        let buttons = self.state.buttons();
        let start = self.selected.map_or(0, |index| (index + 1) % buttons.len());
        let next = (0..buttons.len())
            .map(|offset| (start + offset) % buttons.len())
            .find(|&index| self.state.enabled(buttons[index]));
        self.set_selected(next, now_ns);
    }

    fn select_previous(&mut self, now_ns: u64) {
        let buttons = self.state.buttons();
        let start = self.selected.unwrap_or(0) + buttons.len() - 1;
        let previous = (0..buttons.len())
            .map(|offset| (start - offset) % buttons.len())
            .find(|&index| self.state.enabled(buttons[index]));
        self.set_selected(previous, now_ns);
    }

    fn deselect(&mut self, now_ns: u64) {
        self.set_selected(None, now_ns);
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/UserInterface/DialogButton.cs (selectionChanged)
    /// Selects `index` (deselecting the one before), widening and narrowing the buttons.
    fn set_selected(&mut self, index: Option<usize>, now_ns: u64) {
        if self.selected == index {
            return;
        }
        let duration = self.hover_duration();
        if let Some(old) = self.selected {
            self.state.widths[old].retarget(IDLE_WIDTH, now_ns, duration / 2, Easing::OutQuint);
        }
        if let Some(new) = index {
            self.state.widths[new].retarget(HOVER_WIDTH, now_ns, duration, Easing::OutQuint);
            // Stable's `onSelectionChange` and `onMouseInside` play `menuclick`; lazer's
            // buttons their hover sample.
            self.cues.hover = true;
        }
        self.selected = index;
    }
}

/// The menus' localised texts.
#[derive(Debug, Clone)]
pub struct MenuLabels {
    pub paused: String,
    pub failed: String,
    pub continue_button: String,
    pub retry_button: String,
    pub quit_button: String,
    /// The save button: saves, saved, unavailable.
    pub save_replay: String,
    pub replay_saved: String,
    pub replay_unavailable: String,
    /// The retry count, with [`crate::hud::OFFSET_PLACEHOLDER`] for the number.
    pub retry_count: String,
    /// The song progress, with the placeholder for the percentage.
    pub song_progress: String,
    /// The accuracy, with the placeholder for the percentage.
    pub accuracy: String,
    pub practice_button: String,
    pub practice_hint: String,
    pub combo: String,
    pub max_combo: String,
    pub misses: String,
    pub fail_progress: String,
    /// The line of key hints of the SLAM look: each key and what it does.
    pub pause_keys: Vec<(String, String)>,
    pub fail_keys: Vec<(String, String)>,
}

/// Every character a number below the buttons has, as long as the longest.
const WARM_NUMBER: &str = "0123456789.%0123456789";

/// A line of the information: a localised text around a bold number.
#[derive(Debug, Clone)]
struct InfoLine {
    template: Template,
    prefix: Layout,
    number: Layout,
    suffix: Layout,
    /// [`WARM_NUMBER`] laid out, for its glyphs.
    warm: Layout,
}

impl InfoLine {
    fn new(label: &str) -> InfoLine {
        InfoLine {
            template: Template::new(label),
            prefix: Layout::new(),
            number: Layout::new(),
            suffix: Layout::new(),
            warm: Layout::new(),
        }
    }

    fn width(&self) -> f32 {
        self.prefix.width() + self.number.width() + self.suffix.width()
    }

    fn height(&self) -> f32 {
        self.prefix
            .height()
            .max(self.number.height())
            .max(self.suffix.height())
    }
}

/// The draw side of the menus.
pub struct MenuView {
    registry: Arc<FontRegistry>,
    ui: FamilyId,
    heading: FamilyId,
    context: LayoutContext,
    /// Window size and interface scale the texts are laid out for.
    frame: [f32; 3],
    /// The placement the texts are laid out for (their sizes follow its scales).
    placement: MenuPlacement,
    /// The information the number layouts show, the accuracy as bits (NaN equals itself);
    /// `None` lays them out on the next update.
    info_shown: Option<(u32, u8, u64)>,
    titles: [(String, Layout); 2],
    /// Continue, retry, quit.
    buttons: [(String, Layout); 3],
    /// The save button in each [`ReplaySave`].
    save: [(String, Layout); 3],
    /// Retry count, song progress, accuracy.
    info: [InfoLine; 3],
    slam: SlamView,
}

impl std::fmt::Debug for MenuView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuView")
            .field("frame", &self.frame)
            .field("info_shown", &self.info_shown)
            .finish_non_exhaustive()
    }
}

impl MenuView {
    /// The menus with fonts from `registry` and the localised `labels`. Lays out every text
    /// once, so that later layouts do not allocate: call it off the hot paths.
    pub fn new(registry: Arc<FontRegistry>, labels: &MenuLabels) -> MenuView {
        // An unknown family lays out nothing; the built-in registry has both.
        let ui = registry.family(UI_FAMILY).unwrap_or(FamilyId(u32::MAX));
        let heading = registry.family(HEADING_FAMILY).unwrap_or(ui);
        let text = |s: &String| (s.clone(), Layout::new());
        let mut view = MenuView {
            slam: SlamView::new(registry.clone(), labels),
            registry,
            ui,
            heading,
            context: LayoutContext::new(),
            frame: [0.0; 3],
            placement: MenuPlacement::default(),
            info_shown: None,
            titles: [text(&labels.paused), text(&labels.failed)],
            buttons: [
                text(&labels.continue_button),
                text(&labels.retry_button),
                text(&labels.quit_button),
            ],
            save: [
                text(&labels.save_replay),
                text(&labels.replay_saved),
                text(&labels.replay_unavailable),
            ],
            info: [
                InfoLine::new(&labels.retry_count),
                InfoLine::new(&labels.song_progress),
                InfoLine::new(&labels.accuracy),
            ],
        };
        view.lay_out_texts(1.0, &MenuPlacement::default());
        let bold = TextStyle::new(view.ui, BOLD, INFO_SIZE);
        for line in &mut view.info {
            view.context
                .layout_into(&view.registry, WARM_NUMBER, &bold, &mut line.warm);
            view.context
                .layout_into(&view.registry, WARM_NUMBER, &bold, &mut line.number);
        }
        view
    }

    /// A draw-side reservation for every possible menu text and icon, including metadata.
    pub fn max_glyphs(&self) -> usize {
        self.slam.max_glyphs()
            + self
                .titles
                .iter()
                .chain(&self.buttons)
                .chain(&self.save)
                .map(|(text, _)| text.len())
                .sum::<usize>()
            + self
                .info
                .iter()
                .map(|line| line.template.len() + WARM_NUMBER.len())
                .sum::<usize>()
    }

    /// How far SLAM's menu has gone after the player left the play, 0 to 1: each of its parts
    /// leaves its own way. The other styles are faded by the scene.
    pub fn set_exit(&mut self, exit: f32) {
        self.slam.set_exit(exit);
    }

    /// Sets the localized beatmap title, difficulty and mod summary off the hot path.
    pub fn set_song_details(&mut self, text: &str) {
        self.slam.set_song_details(text);
    }

    /// Lays out the texts that do not change at interface scale `scale`, each part's at its
    /// placement's text scale.
    fn lay_out_texts(&mut self, scale: f32, placement: &MenuPlacement) {
        let size = |part: &SlotPlacement, size: f32| size * scale * text_scale(part);
        let title = TextStyle::new(
            self.heading,
            TITLE_WEIGHT,
            size(&placement.title, TITLE_SIZE),
        );
        for (text, layout) in &mut self.titles {
            self.context
                .layout_into(&self.registry, text, &title, layout);
        }
        let button = TextStyle::new(self.ui, BOLD, size(&placement.buttons, BUTTON_TEXT_SIZE));
        for (text, layout) in &mut self.buttons {
            self.context
                .layout_into(&self.registry, text, &button, layout);
        }
        let save = TextStyle::new(self.ui, BOLD, size(&placement.save, SAVE_TEXT_SIZE));
        for (text, layout) in &mut self.save {
            self.context
                .layout_into(&self.registry, text, &save, layout);
        }
        let info = TextStyle::new(self.ui, INFO_WEIGHT, size(&placement.info, INFO_SIZE));
        for line in &mut self.info {
            self.context.layout_into(
                &self.registry,
                &line.template.prefix,
                &info,
                &mut line.prefix,
            );
            self.context.layout_into(
                &self.registry,
                &line.template.suffix,
                &info,
                &mut line.suffix,
            );
        }
    }

    /// Asks `glyphs` for every glyph the menus show. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.slam.request_glyphs(glyphs)
            + self
                .titles
                .iter()
                .chain(&self.buttons)
                .chain(&self.save)
                .map(|(_, layout)| layout)
                .chain(
                    self.info
                        .iter()
                        .flat_map(|line| [&line.prefix, &line.suffix, &line.warm]),
                )
                .flat_map(Layout::glyphs)
                .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), slam_text::Glyph::Pending))
                .count()
    }

    /// Lays out what changed for `menu` on a window of `width` × `height` pixels.
    /// Allocation-free.
    pub fn update(&mut self, width: f32, height: f32, menu: &MenuSnapshot) {
        if menu.style == MenuStyle::Slam {
            self.slam.update(width, height, menu);
        }
        let scale = MenuLayout::scale(width, height, menu.ui_scale);
        if self.frame != [width, height, menu.ui_scale] || self.placement != menu.placement {
            self.frame = [width, height, menu.ui_scale];
            self.placement = menu.placement;
            self.info_shown = None;
            self.lay_out_texts(scale, &menu.placement);
        }
        let info = menu.info;
        let key = (info.retries, info.progress, info.accuracy.to_bits());
        if self.info_shown == Some(key) {
            return;
        }
        self.info_shown = Some(key);
        let numbers: [NumberText; 3] = [
            number_text(format_args!("{}", menu.info.retries)),
            number_text(format_args!("{}%", menu.info.progress)),
            format_accuracy(menu.info.accuracy),
        ];
        let bold = TextStyle::new(
            self.ui,
            BOLD,
            INFO_SIZE * scale * text_scale(&menu.placement.info),
        );
        for (line, number) in self.info.iter_mut().zip(&numbers) {
            self.context
                .layout_into(&self.registry, number.as_str(), &bold, &mut line.number);
        }
    }

    /// Writes the menu's shapes at engine time `now_ns`, tinting `white`, in the menu's
    /// style (ADR-0122); stable's style draws `pause`'s images. Allocation-free once `batch`
    /// has room.
    pub fn push_shapes(
        &self,
        batch: &mut ShapeBatch,
        menu: &MenuSnapshot,
        now_ns: u64,
        white: AtlasRegion,
        pause: &PauseTextures,
    ) {
        let alpha = menu.alpha.value_at(now_ns);
        if alpha <= 0.0 {
            return;
        }
        let [width, height, _] = self.frame;
        let layout = MenuLayout::of(width, height, menu);
        match menu.style {
            MenuStyle::Lazer => self.push_lazer(batch, menu, now_ns, white, alpha, &layout),
            MenuStyle::Slam => self
                .slam
                .push_shapes(batch, menu, now_ns, white, alpha, &layout),
            MenuStyle::Stable => {
                push_stable(batch, menu, now_ns, white, alpha, pause, &layout);
            }
        }
        if menu.kind == MenuKind::Fail && menu.style == MenuStyle::Stable {
            push_save_button(batch, menu, white, alpha, &layout, width, height, true);
        }
    }

    /// Lazer's menu (ADR-0052): the dark background, the buttons and the fail footer.
    fn push_lazer(
        &self,
        batch: &mut ShapeBatch,
        menu: &MenuSnapshot,
        now_ns: u64,
        white: AtlasRegion,
        alpha: f32,
        layout: &MenuLayout,
    ) {
        let [width, height, _] = self.frame;
        let mut rect = |position: [f32; 2], size: [f32; 2], colour: Color| {
            let mut sprite = Sprite::new(white.texture, white.uv, position, size);
            sprite.colour = colour;
            batch.push(&sprite);
        };
        let dim = part_alpha(&layout.placement.background, alpha);
        if dim > 0.0 {
            rect(
                [0.0, 0.0],
                [width, height],
                Color {
                    a: BACKGROUND_ALPHA * dim,
                    ..Color::BLACK
                },
            );
        }
        let buttons = menu.kind.buttons();
        let button_alpha = part_alpha(&layout.placement.buttons, alpha);
        for (index, button) in buttons.iter().enumerate().filter(|_| button_alpha > 0.0) {
            let ([x, y], [w, h]) = layout.button(index);
            let part = menu.widths[index].value_at(now_ns);
            let coloured = w * part;
            rect(
                [x + (w - coloured) / 2.0, y],
                [coloured, h],
                Color {
                    a: button_alpha,
                    ..button.colour()
                },
            );
        }
        if menu.kind == MenuKind::Fail {
            push_save_button(batch, menu, white, alpha, layout, width, height, false);
        }
    }

    /// Writes the menu's text at engine time `now_ns` into a batch drawn with the MSDF
    /// shader. Allocation-free once `batch` has room.
    pub fn push_text(
        &self,
        batch: &mut SpriteBatch,
        menu: &MenuSnapshot,
        now_ns: u64,
        glyphs: &mut GlyphCache,
    ) -> TextStats {
        let mut stats = TextStats::default();
        let alpha = menu.alpha.value_at(now_ns);
        if alpha <= 0.0 {
            return stats;
        }
        let [width, height, _] = self.frame;
        if menu.style == MenuStyle::Slam {
            return self.slam.push_text(
                batch,
                menu,
                now_ns,
                glyphs,
                alpha,
                &MenuLayout::of(width, height, menu),
            );
        }
        let mut text = |layout: &Layout, position: [f32; 2], colour: Color| {
            let s = push_layout(batch, layout, position, colour, glyphs);
            stats.drawn += s.drawn;
            stats.pending += s.pending;
        };
        let buttons = menu.kind.buttons();
        let layout = MenuLayout::of(width, height, menu);
        // Stable's images carry their own words; only the save button is ours.
        let stable = menu.style == MenuStyle::Stable;
        let title = match menu.kind {
            MenuKind::Pause => &self.titles[0].1,
            MenuKind::Fail => &self.titles[1].1,
        };
        let title_colour = match menu.style {
            MenuStyle::Slam => Theme::new(menu.scheme, 1.0).accent,
            MenuStyle::Lazer | MenuStyle::Stable => YELLOW,
        };
        let placement = &layout.placement;
        let title_at = layout.place_text(
            &placement.title,
            [width / 2.0, layout.title_y],
            [title.width(), title.height()],
        );
        if let Some(at) = title_at.filter(|_| !stable) {
            text(
                title,
                at,
                Color {
                    a: part_alpha(&placement.title, alpha),
                    ..title_colour
                },
            );
        }
        let button_text = Color {
            a: part_alpha(&placement.buttons, alpha),
            ..Color::WHITE
        };
        let show_buttons = !stable && button_text.a > 0.0;
        for (index, button) in buttons.iter().enumerate().filter(|_| show_buttons) {
            let label = &self.buttons[*button as usize].1;
            let ([x, y], [w, h]) = layout.button(index);
            text(
                label,
                [
                    x + (w - label.width()) / 2.0,
                    y + (h - label.height()) / 2.0,
                ],
                button_text,
            );
        }
        let save_alpha = part_alpha(&placement.save, alpha);
        if menu.kind == MenuKind::Fail && save_alpha > 0.0 {
            let label = &self.save[menu.replay_save.index()].1;
            let ([x, y], [w, h]) = layout.save_button(width);
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/UserInterface/OsuAnimatedButton.cs (DimColour)
            let colour = match menu.replay_save {
                ReplaySave::Unavailable => GRAY9,
                ReplaySave::Available | ReplaySave::Saved => Color::WHITE,
            };
            text(
                label,
                [
                    x + (w - label.width()) / 2.0,
                    y + (h - label.height()) / 2.0,
                ],
                Color {
                    a: save_alpha,
                    ..colour
                },
            );
        }
        // In practice the bar is there, with the progress on it.
        if stable || menu.practising {
            return stats;
        }
        let total: f32 = self.info.iter().map(InfoLine::height).sum();
        let widest = self.info.iter().map(InfoLine::width).fold(0.0, f32::max);
        let Some([left, mut y]) = layout.place_text(
            &placement.info,
            [width / 2.0, layout.info_y],
            [widest, total],
        ) else {
            return stats;
        };
        let info = Color {
            a: part_alpha(&placement.info, alpha),
            ..Color::WHITE
        };
        for line in &self.info {
            let mut x = left + (widest - line.width()) / 2.0;
            for part in [&line.prefix, &line.number, &line.suffix] {
                text(part, [x, y], info);
                x += part.width();
            }
            y += line.height();
        }
        stats
    }
}

/// How far button `index` is selected, 0 to 1, from its widening (ADR-0052).
fn selection(menu: &MenuSnapshot, index: usize, now_ns: u64) -> f32 {
    let part = menu.widths[index].value_at(now_ns);
    ((part - IDLE_WIDTH) / (HOVER_WIDTH - IDLE_WIDTH)).clamp(0.0, 1.0)
}

/// `a` towards `b` by `t`.
fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Stable's menu from the skin's images (ADR-0122): the dim, the background image at
/// stable's size and the buttons stacked about the middle, a selected one grown.
// Ported from McOsu db2add2: src/App/Osu/OsuPauseMenu.cpp (draw, updateLayout)
// Ported from McOsu db2add2: src/App/Osu/OsuUIPauseMenuButton.cpp (draw, onMouseInside)
fn push_stable(
    batch: &mut ShapeBatch,
    menu: &MenuSnapshot,
    now_ns: u64,
    white: AtlasRegion,
    alpha: f32,
    pause: &PauseTextures,
    layout: &MenuLayout,
) {
    let [width, height] = layout.window;
    let background = part_alpha(&layout.placement.background, alpha);
    let mut sprite = Sprite::new(white.texture, white.uv, [0.0, 0.0], [width, height]);
    sprite.colour = Color {
        a: STABLE_DIM_ALPHA * background,
        ..Color::rgb(STABLE_DIM_GREY, STABLE_DIM_GREY, STABLE_DIM_GREY)
    };
    if background > 0.0 {
        batch.push(&sprite);
    }
    let background_image = match menu.kind {
        MenuKind::Pause => pause.images[0],
        MenuKind::Fail => pause.images[1],
    };
    if let Some(image) = background_image.filter(|_| background > 0.0) {
        // As stable sizes skin images, by the window's height over 768 and centred: a
        // 1366×768 overlay fills a 16:9 window, a smaller one stays in the middle. McOsu
        // stretches it to fill the window, which blows small overlays up past the edges.
        let (position, size) = stable_background([width, height], [image.size.x, image.size.y]);
        let mut sprite = Sprite::new(image.texture, image.uv, position, size);
        sprite.colour = Color {
            a: background,
            ..Color::WHITE
        };
        batch.push(&sprite);
    }
    let unit = stable_unit(width, height, menu.ui_scale);
    let part = layout.placement.buttons;
    let button_alpha = part_alpha(&part, 1.0 - (1.0 - alpha).powi(3));
    if button_alpha <= 0.0 {
        return;
    }
    let first = match menu.kind {
        MenuKind::Pause => 0,
        MenuKind::Fail => 1,
    };
    for (index, image) in pause.images[2 + first..].iter().enumerate() {
        // Not uploaded yet, or broken: its box still takes clicks.
        let Some(image) = image else { continue };
        let ([x, y], [w, h]) = layout.button(index);
        let centre = [x + w / 2.0, y + h / 2.0];
        // A button grows as it is selected, from lazer's tween (McOsu: 0.09 s linear).
        let grown = 1.0 + (STABLE_HOVER_SCALE - 1.0) * selection(menu, index, now_ns);
        let size = [
            image.size.x * unit * grown * part.scale[0],
            image.size.y * unit * grown * part.scale[1],
        ];
        let mut sprite = Sprite::new(
            image.texture,
            image.uv,
            [centre[0] - size[0] / 2.0, centre[1] - size[1] / 2.0],
            size,
        );
        sprite.colour = Color {
            a: button_alpha,
            ..Color::WHITE
        };
        batch.push(&sprite);
    }
}

/// The fail menu's footer and its button that saves the replay; `rounded` in SLAM's and
/// stable's styles.
#[allow(clippy::too_many_arguments)]
fn push_save_button(
    batch: &mut ShapeBatch,
    menu: &MenuSnapshot,
    white: AtlasRegion,
    alpha: f32,
    layout: &MenuLayout,
    width: f32,
    height: f32,
    rounded: bool,
) {
    let alpha = part_alpha(&layout.placement.save, alpha);
    if alpha <= 0.0 {
        return;
    }
    let theme = Theme::new(menu.scheme, 1.0);
    let look = if rounded { Look::Round } else { Look::Plain };
    let footer = slam_ui::menu::Rect {
        x: 0.0,
        y: layout.footer_top,
        width,
        height: height - layout.footer_top,
    };
    draw(
        batch,
        white,
        &footer,
        Color {
            a: alpha,
            ..FOOTER_COLOUR
        },
        Look::Plain,
        &theme,
        layout.scale,
    );
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/UserInterface/DownloadButton.cs (updateState)
    let ([x, y], [w, h]) = layout.save_button(width);
    let rect = slam_ui::menu::Rect {
        x,
        y,
        width: w,
        height: h,
    };
    let colour = match menu.replay_save {
        ReplaySave::Saved => GREEN,
        ReplaySave::Available | ReplaySave::Unavailable => GRAY4,
    };
    draw(
        batch,
        white,
        &rect,
        Color { a: alpha, ..colour },
        look,
        &theme,
        layout.scale,
    );
    if menu.save_hovered && menu.replay_save == ReplaySave::Available {
        let hover = Color {
            a: SAVE_HOVER_ALPHA * alpha,
            ..Color::WHITE
        };
        draw(batch, white, &rect, hover, look, &theme, layout.scale);
    }
}

#[cfg(test)]
impl MenuInfo {
    fn default_for_tests() -> MenuInfo {
        MenuInfo {
            retries: 0,
            progress: 0,
            accuracy: 1.0,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use slam_ui::hud_layout::Anchor;

    /// The menus' texts in English.
    pub(crate) fn labels() -> MenuLabels {
        let placeholder = crate::hud::OFFSET_PLACEHOLDER;
        MenuLabels {
            paused: "paused".into(),
            failed: "failed".into(),
            continue_button: "Continue".into(),
            retry_button: "Retry".into(),
            quit_button: "Quit".into(),
            save_replay: "Save replay".into(),
            replay_saved: "Replay saved".into(),
            replay_unavailable: "Replay unavailable".into(),
            retry_count: format!("Retry count: {placeholder}"),
            song_progress: format!("Song progress: {placeholder}"),
            accuracy: format!("Accuracy: {placeholder}"),
            practice_button: "Practise from here".into(),
            practice_hint: "Nothing is saved".into(),
            combo: format!("Combo {placeholder}"),
            max_combo: format!("Max combo {placeholder}"),
            misses: format!("Misses {placeholder}"),
            fail_progress: format!("{placeholder} of the map"),
            pause_keys: vec![("Esc".into(), "continue".into())],
            fail_keys: vec![("Esc".into(), "quit".into())],
        }
    }

    const SIZE: [f32; 2] = [1024.0, 768.0];

    fn info() -> MenuInfo {
        MenuInfo {
            retries: 2,
            progress: 40,
            accuracy: 0.95,
        }
    }

    fn key(menu: &mut GameplayMenu, key: MenuKey, time_ns: u64) -> (Option<MenuButton>, bool) {
        let event = InputEvent {
            time_ns,
            kind: InputKind::Key {
                scancode: 0,
                down: true,
            },
        };
        menu.on_event(&event, Some(key), SIZE)
    }

    fn mouse(menu: &mut GameplayMenu, kind: InputKind, time_ns: u64) -> (Option<MenuButton>, bool) {
        let event = InputEvent { time_ns, kind };
        menu.follow_pointer(&event);
        menu.on_event(&event, None, SIZE)
    }

    fn move_to(menu: &mut GameplayMenu, at: [f32; 2], time_ns: u64) {
        mouse(menu, InputKind::MouseMove { x: at[0], y: at[1] }, time_ns);
    }

    fn centre(kind: MenuKind, index: usize) -> [f32; 2] {
        let ([x, y], [w, h]) = MenuLayout::new(SIZE[0], SIZE[1], kind, 1.0).button(index);
        [x + w / 2.0, y + h / 2.0]
    }

    fn button(down: bool) -> InputKind {
        InputKind::MouseButton {
            button: MouseButton::Left,
            down,
        }
    }

    #[test]
    fn menus_have_lazers_buttons() {
        use MenuButton::*;
        assert_eq!(MenuKind::Pause.buttons(), &[Continue, Retry, Quit]);
        assert_eq!(MenuKind::Fail.buttons(), &[Retry, Quit]);
        assert_eq!(MenuKind::Pause.back_button(), Continue);
        assert_eq!(MenuKind::Fail.back_button(), Quit);
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Tests/Visual/Gameplay/TestSceneGameplayMenuOverlay.cs (TestKeyboardSelection, TestKeyboardSelectionWithoutSelection)
    #[test]
    fn keys_cycle_from_the_ends() {
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        assert_eq!(menu.selected(), None);
        key(&mut menu, MenuKey::SelectNext, 1);
        assert_eq!(menu.selected(), Some(0));
        key(&mut menu, MenuKey::SelectNext, 2);
        key(&mut menu, MenuKey::SelectNext, 3);
        assert_eq!(menu.selected(), Some(2));
        key(&mut menu, MenuKey::SelectNext, 4);
        assert_eq!(menu.selected(), Some(0), "wraps around");
        key(&mut menu, MenuKey::SelectPrevious, 5);
        assert_eq!(menu.selected(), Some(2));

        menu.hide(6);
        menu.show(MenuKind::Fail, info(), 7, SIZE);
        assert_eq!(menu.selected(), None, "showing deselects");
        key(&mut menu, MenuKey::SelectPrevious, 8);
        assert_eq!(menu.selected(), Some(1), "up starts from the last");
    }

    #[test]
    fn a_new_selection_asks_for_the_hover_sound_and_presses_their_own() {
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        assert_eq!(
            menu.take_cues(),
            MenuCues::default(),
            "showing selects nothing"
        );
        key(&mut menu, MenuKey::SelectNext, 1);
        assert!(menu.take_cues().hover);
        assert_eq!(menu.take_cues(), MenuCues::default(), "taking clears");
        // Deselecting is silent.
        menu.hide(2);
        assert_eq!(menu.take_cues(), MenuCues::default());

        menu.note_press(MenuButton::Retry);
        // The restart's reset keeps what was not taken.
        menu.reset();
        let cues = menu.take_cues();
        assert!(cues.confirm && !cues.hover && !cues.click);
        for (button, cue) in [
            (
                MenuButton::Continue,
                MenuCues {
                    confirm: true,
                    ..MenuCues::default()
                },
            ),
            (
                MenuButton::Quit,
                MenuCues {
                    click: true,
                    ..MenuCues::default()
                },
            ),
            (
                MenuButton::SaveReplay,
                MenuCues {
                    click: true,
                    ..MenuCues::default()
                },
            ),
        ] {
            menu.note_press(button);
            assert_eq!(menu.take_cues(), cue, "{button:?}");
        }
    }

    #[test]
    fn select_clicks_the_selected_button_only() {
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        assert_eq!(key(&mut menu, MenuKey::Select, 1), (None, true));
        key(&mut menu, MenuKey::SelectPrevious, 2);
        assert_eq!(
            key(&mut menu, MenuKey::Select, 3),
            (Some(MenuButton::Quit), true)
        );
    }

    #[test]
    fn hidden_menu_takes_nothing() {
        let mut menu = GameplayMenu::default();
        assert_eq!(key(&mut menu, MenuKey::Select, 0), (None, false));
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        menu.hide(1);
        assert_eq!(key(&mut menu, MenuKey::SelectNext, 2), (None, false));
        assert_eq!(menu.selected(), None);
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Tests/Visual/Gameplay/TestSceneGameplayMenuOverlay.cs (TestMouseSelectionAfterKeyboardSelection)
    #[test]
    fn moving_the_mouse_selects_and_leaving_deselects() {
        let mut menu = GameplayMenu::default();
        move_to(&mut menu, centre(MenuKind::Pause, 1), 0);
        menu.show(MenuKind::Pause, info(), 1, SIZE);
        assert_eq!(menu.selected(), None, "hovering alone does not select");
        let [x, y] = centre(MenuKind::Pause, 1);
        move_to(&mut menu, [x + 1.0, y], 2);
        assert_eq!(menu.selected(), Some(1));
        key(&mut menu, MenuKey::SelectNext, 3);
        assert_eq!(
            menu.selected(),
            Some(2),
            "keys go on from the mouse's button"
        );
        move_to(&mut menu, centre(MenuKind::Pause, 0), 4);
        assert_eq!(menu.selected(), Some(0));
        move_to(&mut menu, [5.0, 5.0], 5);
        assert_eq!(
            menu.selected(),
            None,
            "leaving the selected button deselects it"
        );
    }

    #[test]
    fn a_click_is_a_press_and_release_on_one_button() {
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Fail, info(), 0, SIZE);
        move_to(&mut menu, centre(MenuKind::Fail, 0), 1);
        assert_eq!(mouse(&mut menu, button(true), 2), (None, true));
        assert_eq!(
            mouse(&mut menu, button(false), 3),
            (Some(MenuButton::Retry), true)
        );
        // Pressed on one button, released on another: no click.
        mouse(&mut menu, button(true), 4);
        move_to(&mut menu, centre(MenuKind::Fail, 1), 5);
        assert_eq!(mouse(&mut menu, button(false), 6), (None, false));
        // Outside the buttons the press is not taken.
        move_to(&mut menu, [5.0, 5.0], 7);
        assert_eq!(mouse(&mut menu, button(true), 8), (None, false));
    }

    #[test]
    fn selection_widens_the_button() {
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        key(&mut menu, MenuKey::SelectNext, 0);
        let widths = menu.snapshot().widths;
        assert_eq!(widths[0].value_at(0), IDLE_WIDTH);
        assert_eq!(widths[0].value_at(HOVER_NS), HOVER_WIDTH);
        let half = widths[0].value_at(HOVER_NS / 2);
        assert!(half > IDLE_WIDTH && half < HOVER_WIDTH);
        assert_eq!(widths[1].value_at(HOVER_NS), IDLE_WIDTH);
    }

    #[test]
    fn menu_fades_from_where_it_is() {
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 1_000, SIZE);
        let alpha = menu.snapshot().alpha;
        assert_eq!(alpha.value_at(1_000), 0.0);
        assert_eq!(alpha.value_at(1_000 + TRANSITION_NS), 1.0);
        // Easing.In: a quarter of the way at half the time.
        let half = alpha.value_at(1_000 + TRANSITION_NS / 2);
        assert!((half - 0.25).abs() < 1e-6, "{half}");
        menu.hide(1_000 + TRANSITION_NS / 2);
        let alpha = menu.snapshot().alpha;
        assert!((alpha.value_at(1_000 + TRANSITION_NS / 2) - 0.25).abs() < 1e-6);
        assert_eq!(alpha.value_at(1_000 + 2 * TRANSITION_NS), 0.0);
        menu.reset();
        assert_eq!(menu.snapshot().alpha.value_at(0), 0.0);
        assert!(!menu.is_visible());
    }

    #[test]
    fn layout_centres_the_buttons() {
        let layout = MenuLayout::new(2048.0, 1536.0, MenuKind::Pause, 1.0);
        assert_eq!(layout.scale, 2.0);
        let block = (3.0 * 80.0 + 2.0 * 2.0) * 2.0;
        let ([x, top], [w, h]) = layout.button(0);
        assert_eq!([x, w, h], [100.0, 2048.0 - 200.0, 160.0]);
        assert_eq!(top, (1536.0 - block) / 2.0);
        let (bottom, _) = layout.button(2);
        assert_eq!(bottom[1] + 160.0, top + block);
        assert_eq!(layout.title_y, top / 2.0);
        assert_eq!(layout.info_y, top + block + top / 2.0);
        // Wide windows scale by the height.
        assert_eq!(
            MenuLayout::new(4000.0, 768.0, MenuKind::Fail, 1.0).scale,
            1.0
        );
        // The in-game interface scale multiplies it (ADR-0118).
        assert_eq!(
            MenuLayout::new(4000.0, 768.0, MenuKind::Fail, 1.25).scale,
            1.25
        );
        // The fail menu's footer takes its place below the information.
        let fail = MenuLayout::new(2048.0, 1536.0, MenuKind::Fail, 1.0);
        let fail_block = (2.0 * 80.0 + 2.0) * 2.0;
        let (fail_top, _) = fail.button(0);
        assert_eq!(fail_top[1], (1536.0 - fail_block - 100.0) / 2.0);
        assert_eq!(fail.info_y, fail_top[1] + fail_block + fail_top[1] / 2.0);
        assert_eq!(layout.button_at(Vec2::new(99.0, top + 1.0), 3), None);
        assert_eq!(layout.button_at(Vec2::new(100.0, top), 3), Some(0));
        assert_eq!(
            layout.button_at(Vec2::new(100.0, top + 160.0), 3),
            None,
            "the gap"
        );
    }

    #[test]
    fn the_save_button_is_centred_in_the_footer() {
        let fail = MenuLayout::new(2048.0, 1536.0, MenuKind::Fail, 1.0);
        assert_eq!(fail.footer_top, 1536.0 - 100.0);
        let ([x, y], [w, h]) = fail.save_button(2048.0);
        assert_eq!(
            [x, y, w, h],
            [(2048.0 - 600.0) / 2.0, 1436.0 + 20.0, 600.0, 60.0]
        );
        assert!(fail.over_save_button(Vec2::new(x, y), 2048.0));
        assert!(!fail.over_save_button(Vec2::new(x - 1.0, y), 2048.0));
        assert_eq!(
            MenuLayout::new(1024.0, 768.0, MenuKind::Pause, 1.0).footer_top,
            768.0
        );
    }

    #[test]
    fn f1_saves_only_in_the_fail_menu_while_it_can() {
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        assert_eq!(key(&mut menu, MenuKey::SaveReplay, 1), (None, false));
        menu.show(MenuKind::Fail, info(), 2, SIZE);
        assert_eq!(
            key(&mut menu, MenuKey::SaveReplay, 3),
            (Some(MenuButton::SaveReplay), true)
        );
        for save in [ReplaySave::Saved, ReplaySave::Unavailable] {
            menu.set_replay_save(save);
            assert_eq!(key(&mut menu, MenuKey::SaveReplay, 4), (None, true));
        }
        // Showing again starts available; the session says otherwise.
        menu.show(MenuKind::Fail, info(), 5, SIZE);
        assert_eq!(menu.snapshot().replay_save, ReplaySave::Available);
        // Not one of the buttons the arrows cycle through.
        key(&mut menu, MenuKey::SelectPrevious, 6);
        assert_eq!(menu.selected(), Some(1));
    }

    #[test]
    fn slam_fail_rows_keep_the_saved_action_and_skip_unavailable_actions() {
        let mut menu = GameplayMenu::default();
        menu.set_style(MenuStyle::Slam, ColourScheme::Slam, [[0.0; 2]; 3]);
        menu.set_practice_allowed(true);
        menu.show(MenuKind::Fail, info(), 0, SIZE);
        assert_eq!(
            menu.snapshot().buttons(),
            &[
                MenuButton::Retry,
                MenuButton::Practice,
                MenuButton::SaveReplay,
                MenuButton::Quit
            ]
        );
        assert_eq!(menu.selected(), Some(0));
        key(&mut menu, MenuKey::SelectNext, 1);
        assert_eq!(menu.selected(), Some(1));
        key(&mut menu, MenuKey::SelectNext, 1);
        assert_eq!(menu.selected(), Some(2));
        assert_eq!(
            key(&mut menu, MenuKey::Select, 2),
            (Some(MenuButton::SaveReplay), true)
        );
        menu.set_replay_save(ReplaySave::Saved);
        assert_eq!(key(&mut menu, MenuKey::SaveReplay, 3), (None, true));
        key(&mut menu, MenuKey::SelectNext, 4);
        key(&mut menu, MenuKey::SelectNext, 5);
        key(&mut menu, MenuKey::SelectNext, 5);
        assert_eq!(menu.selected(), Some(3));
        assert_eq!(
            key(&mut menu, MenuKey::Select, 6),
            (Some(MenuButton::Quit), true)
        );
        // The saved replay's button takes no more presses.
        let layout = MenuLayout::of(SIZE[0], SIZE[1], &menu.snapshot());
        let (at, size) = layout.button(2);
        move_to(&mut menu, [at[0] + size[0] / 2.0, at[1] + size[1] / 2.0], 7);
        assert_eq!(mouse(&mut menu, button(true), 8), (None, true));
        assert_eq!(mouse(&mut menu, button(false), 9), (None, true));
        // Without practice (`gameplay.practice` off) its button is not there, and the last
        // button, picked before, is not pressed past the end of the shorter list.
        assert_eq!(menu.selected(), Some(3));
        menu.set_practice_allowed(false);
        assert!(!menu.snapshot().buttons().contains(&MenuButton::Practice));
        assert_eq!(menu.selected(), None);
        assert_eq!(key(&mut menu, MenuKey::Select, 10).0, None);
    }

    #[test]
    fn slam_overlays_fit_the_reference_windows_and_scale_limits() {
        for [width, height] in [
            [1920.0, 1080.0],
            [960.0, 540.0],
            [640.0, 480.0],
            [480.0, 640.0],
        ] {
            for ui_scale in [0.75, 1.0, 1.5] {
                for kind in [MenuKind::Pause, MenuKind::Fail] {
                    let menu = MenuSnapshot {
                        kind,
                        style: MenuStyle::Slam,
                        ui_scale,
                        ..Default::default()
                    };
                    let layout = MenuLayout::of(width, height, &menu);
                    for index in 0..menu.buttons().len() {
                        let (at, size) = layout.button(index);
                        assert!(at[0] >= 0.0 && at[1] >= 0.0);
                        assert!(at[0] + size[0] <= width && at[1] + size[1] <= height);
                        assert_eq!(
                            layout.button_at(
                                Vec2::new(at[0] + size[0] / 2.0, at[1] + size[1] / 2.0),
                                menu.buttons().len()
                            ),
                            Some(index)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn slam_press_fills_as_the_menu_hides_and_never_takes_more_input() {
        let mut menu = GameplayMenu::default();
        menu.set_style(MenuStyle::Slam, ColourScheme::Slam, [[0.0; 2]; 3]);
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        menu.note_press(MenuButton::Continue);
        menu.hide(300_000_000);
        let snapshot = menu.snapshot();
        assert_eq!(snapshot.pressed, Some(MenuButton::Continue));
        assert_eq!(snapshot.press_fill.value_at(300_000_000), 0.0);
        assert!(snapshot.press_fill.value_at(360_000_000) > 0.0);
        assert_eq!(snapshot.press_fill.value_at(420_000_000), 1.0);
        assert!(snapshot.alpha.value_at(420_000_000) > 0.0);
        assert!(!menu.is_visible());
        assert_eq!(key(&mut menu, MenuKey::Select, 400_000_000), (None, false));
        menu.show(MenuKind::Pause, info(), 600_000_000, SIZE);
        assert_eq!(menu.snapshot().pressed, None);
    }

    #[test]
    fn slam_motion_and_appearance_survive_a_restart() {
        let mut menu = GameplayMenu::default();
        menu.set_style(MenuStyle::Slam, ColourScheme::Blue, [[0.0; 2]; 3]);
        menu.set_motion(
            &Theme::default()
                .with_animations(slam_ui::theme::Animations::Off, 1.0)
                .with_hotkey_hints(false),
        );
        menu.reset();
        menu.show(MenuKind::Pause, info(), 1, SIZE);
        let snapshot = menu.snapshot();
        assert_eq!(snapshot.style, MenuStyle::Slam);
        assert_eq!(snapshot.scheme, ColourScheme::Blue);
        assert!(!snapshot.hotkey_hints && !snapshot.full_motion);
        assert_eq!(snapshot.alpha.value_at(1), 1.0);
        assert_eq!(selection(&snapshot, 0, 1), 1.0);
    }

    #[test]
    fn stables_background_takes_stables_size_in_the_middle() {
        // A 1366x768 overlay fills a 16:9 window.
        assert_eq!(
            stable_background([1920.0, 1080.0], [1366.0, 768.0]),
            ([-0.46875, 0.0], [1920.9375, 1080.0])
        );
        // A smaller one stays in the middle at its size over 768.
        let (at, size) = stable_background([1920.0, 1080.0], [950.0, 673.0]);
        assert!((size[0] - 950.0 * 1.40625).abs() < 1e-3);
        assert!((at[0] - (1920.0 - size[0]) / 2.0).abs() < 1e-3 && at[1] > 0.0);
    }

    #[test]
    fn styles_lay_the_buttons_out_their_way() {
        let mut menu = GameplayMenu::default();
        let sizes = [[300.0, 100.0], [280.0, 90.0], [260.0, 80.0]];
        menu.set_style(MenuStyle::Slam, ColourScheme::Pink, sizes);
        menu.show(
            MenuKind::Pause,
            MenuInfo::default_for_tests(),
            0,
            [1024.0, 768.0],
        );
        let slam = MenuLayout::of(1024.0, 768.0, &menu.snapshot());
        let ([x, y], [w, _]) = slam.button(0);
        assert_eq!(w, SLAM_BUTTON_WIDTH);
        assert_eq!(x, (1024.0 - SLAM_BUTTON_WIDTH) / 2.0);
        // The button is its rectangle: inside its left edge it hits, outside not.
        let near_top = y + 1.0;
        assert_eq!(slam.button_at(Vec2::new(x + 0.5, near_top), 3), Some(0));
        assert_eq!(slam.button_at(Vec2::new(x - 0.5, near_top), 3), None);

        // Stable at 1024x768: unit 256/411; boxes as large as the largest image, the
        // first a third high less the box, the next a step down.
        menu.set_style(MenuStyle::Stable, ColourScheme::Pink, sizes);
        let unit = 256.0 * 768.0 / 480.0 / 411.0;
        let (bw, bh) = (300.0 * unit, 100.0 * unit);
        let pause = MenuLayout::of(1024.0, 768.0, &menu.snapshot());
        let ([x0, y0], size) = pause.button(0);
        assert!((x0 - (1024.0 - bw) / 2.0).abs() < 1e-3 && (size[0] - bw).abs() < 1e-3);
        assert!((y0 - (256.0 - bh)).abs() < 1e-3, "{y0}");
        let ([_, y2], _) = pause.button(2);
        assert!((y2 - 512.0).abs() < 1e-3, "{y2}");
        // Off to the side of the images nothing is hit.
        assert_eq!(pause.button_at(Vec2::new(5.0, y0 + 1.0), 3), None);
        // The fail menu's buttons are the second and third slots.
        menu.show(
            MenuKind::Fail,
            MenuInfo::default_for_tests(),
            0,
            [1024.0, 768.0],
        );
        let fail = MenuLayout::of(1024.0, 768.0, &menu.snapshot());
        let ([_, f0], _) = fail.button(0);
        assert!((f0 - (384.0 - bh / 2.0)).abs() < 1e-3, "{f0}");
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (getSongProgress)
    #[test]
    fn song_progress_is_clamped_and_truncated() {
        assert_eq!(song_progress(500.0, 1000.0, 2000.0), 0);
        assert_eq!(song_progress(1000.0, 1000.0, 2000.0), 0);
        assert_eq!(song_progress(1999.0, 1000.0, 2000.0), 99);
        assert_eq!(song_progress(2500.0, 1000.0, 2000.0), 100);
        assert_eq!(song_progress(1500.0, 1000.0, 1000.0), 0, "no length");
    }

    #[test]
    fn view_lays_out_the_information() {
        let mut view = MenuView::new(Arc::new(FontRegistry::with_builtin()), &labels());
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        view.update(1280.0, 720.0, &menu.snapshot());
        assert_eq!(view.info[0].number.glyphs().len(), 1);
        assert_eq!(view.info[1].number.glyphs().len(), 3);
        assert_eq!(view.info[2].number.glyphs().len(), 6);
        assert!(view.info[0].prefix.width() > 0.0);
        assert_eq!(view.info[0].suffix.glyphs().len(), 0);
    }

    fn snapshot(kind: MenuKind, style: MenuStyle, placement: MenuPlacement) -> MenuSnapshot {
        MenuSnapshot {
            kind,
            style,
            stable_sizes: [[300.0, 90.0]; 3],
            placement,
            ..MenuSnapshot::default()
        }
    }

    #[test]
    fn the_builtin_pause_sections_keep_every_style() {
        for builtin in slam_ui::hud_layout::Builtin::ALL {
            let placement = MenuPlacement::from_section(&builtin.layout().pause);
            assert_eq!(placement, MenuPlacement::default());
            for style in [MenuStyle::Slam, MenuStyle::Lazer, MenuStyle::Stable] {
                for kind in [MenuKind::Pause, MenuKind::Fail] {
                    let menu = snapshot(kind, style, placement);
                    let styled = MenuLayout::styled(1280.0, 720.0, &menu);
                    let placed = MenuLayout::of(1280.0, 720.0, &menu);
                    assert_eq!(placed, styled, "{style:?} {kind:?}");
                }
            }
        }
    }

    #[test]
    fn the_layout_moves_and_scales_the_buttons_and_their_clicks() {
        // 1280x960: two pixels per screen unit.
        let placement = MenuPlacement {
            buttons: SlotPlacement {
                position: [40.0, 0.0],
                scale: [1.0, 2.0],
                ..SlotPlacement::default()
            },
            ..MenuPlacement::default()
        };
        for style in [MenuStyle::Slam, MenuStyle::Lazer, MenuStyle::Stable] {
            let menu = snapshot(MenuKind::Pause, style, MenuPlacement::default());
            let styled = MenuLayout::of(1280.0, 960.0, &menu);
            let placed = MenuLayout::of(1280.0, 960.0, &MenuSnapshot { placement, ..menu });
            let ([x0, top0], [w0, h0]) = styled.button(0);
            let ([x2, _], [_, h2]) = styled.button(2);
            let block = styled.button(2).0[1] + h2 - top0;
            let ([x, top], [w, h]) = placed.button(0);
            assert_eq!([x, w, h], [x0 + 80.0, w0, 2.0 * h0], "{style:?}");
            // The column grows about its middle.
            assert!((top - (top0 - block / 2.0)).abs() < 1e-3, "{style:?}");
            assert_eq!(placed.button(2).0[0], x2 + 80.0);
            let centre = Vec2::new(x + w / 2.0, top + h / 2.0);
            assert_eq!(placed.button_at(centre, 3), Some(0), "{style:?}");
            let left = Vec2::new(x0 + 1.0, top0 + h0 / 2.0);
            assert_eq!(placed.button_at(left, 3), None, "{style:?}");
        }
    }

    #[test]
    fn hidden_buttons_and_save_button_take_no_clicks() {
        let hidden = SlotPlacement {
            visible: false,
            ..SlotPlacement::default()
        };
        let placement = MenuPlacement {
            buttons: hidden,
            save: hidden,
            ..MenuPlacement::default()
        };
        let menu = snapshot(MenuKind::Fail, MenuStyle::Lazer, placement);
        let layout = MenuLayout::of(SIZE[0], SIZE[1], &menu);
        let ([x, y], [w, h]) = layout.button(0);
        assert_eq!(
            layout.button_at(Vec2::new(x + w / 2.0, y + h / 2.0), 2),
            None
        );
        let ([x, y], _) = layout.save_button(SIZE[0]);
        assert!(!layout.over_save_button(Vec2::new(x + 1.0, y + 1.0), SIZE[0]));
        let mut gameplay = GameplayMenu::default();
        gameplay.set_placement(placement);
        gameplay.show(MenuKind::Fail, info(), 0, SIZE);
        assert_eq!(
            key(&mut gameplay, MenuKey::SelectNext, 1),
            (None, true),
            "the keys still select"
        );
        assert_eq!(gameplay.selected(), Some(0));
    }

    #[test]
    fn the_layout_moves_the_save_button() {
        let placement = MenuPlacement {
            save: SlotPlacement {
                anchor: Anchor::TopCentre,
                origin: Anchor::BottomCentre,
                scale: [2.0, 2.0],
                ..SlotPlacement::default()
            },
            ..MenuPlacement::default()
        };
        let menu = snapshot(MenuKind::Fail, MenuStyle::Lazer, MenuPlacement::default());
        let styled = MenuLayout::of(SIZE[0], SIZE[1], &menu);
        let placed = MenuLayout::of(SIZE[0], SIZE[1], &MenuSnapshot { placement, ..menu });
        let ([x0, y0], [w0, h0]) = styled.save_button(SIZE[0]);
        let ([x, y], [w, h]) = placed.save_button(SIZE[0]);
        assert_eq!([w, h], [2.0 * w0, 2.0 * h0]);
        assert_eq!([x, y + h], [x0 - w0 / 2.0, y0], "it now stands on the slot");
        assert!(placed.over_save_button(Vec2::new(x + 1.0, y + 1.0), SIZE[0]));
    }

    #[test]
    fn texts_take_their_part_s_scale_and_place() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = MenuView::new(registry, &labels());
        let mut menu = GameplayMenu::default();
        menu.show(MenuKind::Pause, info(), 0, SIZE);
        view.update(SIZE[0], SIZE[1], &menu.snapshot());
        let title = view.titles[0].1.height();
        let info_height = view.info[0].height();
        let placement = MenuPlacement {
            title: SlotPlacement {
                scale: [1.0, 2.0],
                ..SlotPlacement::default()
            },
            ..MenuPlacement::default()
        };
        menu.set_placement(placement);
        view.update(SIZE[0], SIZE[1], &menu.snapshot());
        assert!((view.titles[0].1.height() / title - 2.0).abs() < 0.05);
        assert_eq!(view.info[0].height(), info_height);
        let layout = MenuLayout::of(SIZE[0], SIZE[1], &menu.snapshot());
        let size = [100.0, 40.0];
        // A neutral part stays centred; a hidden one is not placed.
        assert_eq!(
            layout.place_text(&SlotPlacement::default(), [500.0, 300.0], size),
            Some([450.0, 280.0])
        );
        let hidden = SlotPlacement {
            visible: false,
            ..SlotPlacement::default()
        };
        assert_eq!(layout.place_text(&hidden, [500.0, 300.0], size), None);
        // Text laid out twice as large is centred where its slot was.
        let double = SlotPlacement {
            scale: [2.0, 2.0],
            ..SlotPlacement::default()
        };
        assert_eq!(
            layout.place_text(&double, [500.0, 300.0], [200.0, 80.0]),
            Some([400.0, 260.0])
        );
    }
}

#[cfg(test)]
mod practice_tests {
    use super::*;

    #[test]
    fn the_pause_buttons_keep_above_the_practice_bar() {
        for [width, height] in [
            [1920.0, 1080.0],
            [1280.0, 720.0],
            [1024.0, 768.0],
            [800.0, 600.0],
            [2560.0, 1080.0],
        ] {
            for style in [MenuStyle::Slam, MenuStyle::Lazer, MenuStyle::Stable] {
                for ui_scale in [1.0, 1.5] {
                    let menu = MenuSnapshot {
                        kind: MenuKind::Pause,
                        style,
                        ui_scale,
                        practising: true,
                        stable_sizes: [[300.0, 130.0]; 3],
                        ..Default::default()
                    };
                    let layout = MenuLayout::of(width, height, &menu);
                    let bar = BarLayout::new(width, height);
                    for index in 0..menu.buttons().len() {
                        let ([_, y], [_, h]) = layout.button(index);
                        assert!(
                            y >= 0.0 && y + h <= bar.plate[1] + 0.5,
                            "{style:?} {width}x{height} {ui_scale}: {} > {}",
                            y + h,
                            bar.plate[1]
                        );
                    }
                }
            }
        }
    }
}
