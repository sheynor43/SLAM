//! The main menu (ADR-0186, ADR-0210): the beating logo alone, then, on a click, the buttons
//! in the slam style (a glass bar across the screen) or stable style (a column out of the logo).
//! Update-side state and layout, input-agnostic (the application maps its events to
//! [`MenuInput`]). The draw side is [`view::MenuView`].

use crate::anim::{ease_out_elastic, ease_out_expo, ease_out_quint};
use crate::theme::{Animations, Theme};
use crate::widgets::{HoldConfirm, HoldInput, HoldLayout};

pub mod links;
pub mod logo;
pub mod view;

pub use links::{LinksSnapshot, MenuLink};
pub use logo::{LogoAudio, LogoMotion, LogoSnapshot};
pub use view::{LogoArt, MenuLabels, MenuView};

/// What the menu understands; the application turns keys and mouse events into these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuInput {
    Up,
    Down,
    Activate,
    Back,
    /// Escape starts a timed exit on press and closes the open bar on early release.
    Escape {
        down: bool,
    },
    /// Pointer moved to `x`, `y` in window pixels.
    PointerMove {
        x: f32,
        y: f32,
    },
    /// Primary button pressed at `x`, `y`.
    PointerPress {
        x: f32,
        y: f32,
    },
    /// A button's key, as lazer's (P play, O or S settings, Q exit): play opens the
    /// buttons first, the others act only while the buttons are out.
    Hotkey(MenuItem),
    /// The wheel turned over the links' tile: positive towards the next link.
    Wheel {
        notches: f32,
    },
}

/// What the menu asks the application to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Play,
    Settings,
    Exit,
    Skins,
    /// Open a link of the tile at the bottom left.
    Link(MenuLink),
}

/// A sound the menu asks for: the buttons opened or closed, or the logo was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCue {
    Open,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Play,
    Settings,
    Exit,
    Skins,
}

impl MenuItem {
    /// Button indices in snapshots and labels. The stable column uses the first three.
    pub const ALL: [MenuItem; 4] = [
        MenuItem::Play,
        MenuItem::Settings,
        MenuItem::Exit,
        MenuItem::Skins,
    ];

    /// Whether the item can be selected and activated.
    pub const fn enabled(self) -> bool {
        true
    }

    fn action(self) -> MenuAction {
        match self {
            MenuItem::Play => MenuAction::Play,
            MenuItem::Settings => MenuAction::Settings,
            MenuItem::Exit => MenuAction::Exit,
            MenuItem::Skins => MenuAction::Skins,
        }
    }
}

/// How the buttons come out of the logo (`general.menu_style`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuStyle {
    /// The slam A3 bar across the screen (replaces the former lazer style).
    #[default]
    Slam,
    /// A column sliding out of the logo to the right (stable).
    Stable,
}

/// An axis-aligned rectangle: top-left corner and size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    /// The box on whole pixels, for a picture drawn pixel to pixel: between them it blurs.
    pub(crate) fn whole_pixels(self) -> Rect {
        Rect {
            x: self.x.round(),
            y: self.y.round(),
            width: self.width.round(),
            height: self.height.round(),
        }
    }

    pub fn centre(&self) -> [f32; 2] {
        [self.x + self.width / 2.0, self.y + self.height / 2.0]
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Menu/ButtonSystem.cs, ButtonArea.cs,
// MainMenuButton.cs (sizes in reference pixels of a 768-high window).
pub(crate) const BUTTON_WIDTH: f32 = 140.0;
const BAR_HEIGHT: f32 = 100.0;
const PLAY_WIDTH: f32 = 210.0;
const BAR_GAP: f32 = 3.0;
const MAX_BAR_WIDTH: f32 = 1220.0;
const HOVER_WIDTH: f32 = 1.2;
/// The logo sizes from the A3 idle and open mockups (ADR-0210), in reference pixels.
const LOGO_SIZE: f32 = 310.0;
/// Stable's logo alone is larger: two thirds of the window's height (the user's stable
/// recording, ADR-0186).
const STABLE_LOGO_SIZE: f32 = 515.0;
const LOGO_TOP_SCALE: f32 = 0.58;

// Ported from McOsu db2add20: src/App/Osu/OsuMainMenu.cpp (setMenuElementsVisible): the
// logo slides aside in 0.35 s; the column closes after 6 s untouched. How far it slides
// and the column's sizes follow the user's stable recording (ADR-0186).
const STABLE_IDLE_MS: f64 = 6000.0;
/// The column's buttons: height and gap as parts of the logo, how far they reach past it,
/// and how much further the hovered one slides.
const STABLE_SHIFT: f32 = 0.38;
const STABLE_BUTTON: f32 = 0.165;
const STABLE_GAP: f32 = 0.035;
const STABLE_REACH: f32 = 0.68;
const STABLE_HOVER: f32 = 0.06;

/// The menu's animation lengths in ms, the theme's tokens (ADR-0210): the menu keeps the
/// last ones it was given, see [`MainMenu::set_motion`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct MenuMotion {
    links: links::LinkTimes,
    hover: f64,
    expand: f64,
    expand_delay: f64,
    bar_fade: f64,
    logo_open: f64,
    logo_close: f64,
    stable_open: f64,
    stable_close: f64,
    stable_hover: f64,
    press: f64,
    exit_fade_ns: u64,
    animations: Animations,
}

impl MenuMotion {
    fn from_theme(theme: &Theme) -> MenuMotion {
        MenuMotion {
            hover: f64::from(if theme.animations == Animations::Full {
                theme.menu_hover_ms
            } else {
                theme.row_fade_ms
            }),
            expand: f64::from(theme.menu_expand_ms),
            expand_delay: f64::from(theme.menu_expand_delay_ms),
            bar_fade: f64::from(if theme.animations == Animations::Full {
                theme.menu_bar_fade_ms
            } else {
                theme.row_fade_ms
            }),
            logo_open: f64::from(theme.menu_logo_open_ms),
            logo_close: f64::from(theme.menu_logo_close_ms),
            stable_open: f64::from(theme.menu_stable_open_ms),
            stable_close: f64::from(theme.menu_stable_close_ms),
            stable_hover: f64::from(theme.menu_stable_hover_ms),
            press: f64::from(theme.row_fade_ms),
            // Fade the exit modal over the same interval as a large interface panel.
            exit_fade_ns: if theme.animations == Animations::Off {
                0
            } else {
                Theme::ns(theme.exit_fade_ms)
            },
            links: links::LinkTimes::new(theme),
            animations: theme.animations,
        }
    }
}

/// The menu's fixed geometry for a window: a pure function of its size and the theme,
/// shared by input and drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuLayout {
    pub width: f32,
    pub height: f32,
    /// Pixels per reference unit.
    pub scale: f32,
    /// The toolbar's occupied height, in window pixels.
    pub toolbar: f32,
    /// The tile of links.
    pub links: Rect,
}

impl MenuLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> MenuLayout {
        MenuLayout {
            width,
            height,
            scale: theme.scale(height),
            toolbar: theme.toolbar_extent() * theme.scale(height),
            links: links::place(width, height, theme.scale(height)),
        }
    }

    /// Where the key hints go: centred at the bottom, and with the tile of links shown
    /// kept as far from both edges as the tile reaches.
    pub fn hint_room(&self, links: bool) -> Rect {
        let side = if links {
            self.links.x * 1.5 + self.links.width
        } else {
            0.0
        };
        let tall = crate::key_hints::PLATE_HEIGHT * self.scale;
        Rect {
            x: side,
            y: self.height - 2.0 * tall,
            width: (self.width - 2.0 * side).max(0.0),
            height: tall,
        }
    }

    /// The A3 bar fits within the window even at a narrow aspect ratio or high menu scale.
    pub(crate) fn bar_scale(&self) -> f32 {
        self.scale.min(self.width / MAX_BAR_WIDTH)
    }

    /// The logo alone in the slam style (as the intro leaves it): its centre and size.
    pub fn logo_alone(&self) -> ([f32; 2], f32) {
        self.logo_alone_in(MenuStyle::Slam)
    }

    /// The logo alone in `style`.
    pub fn logo_alone_in(&self, style: MenuStyle) -> ([f32; 2], f32) {
        let size = match style {
            MenuStyle::Slam => (LOGO_SIZE * self.scale).min(self.width * 0.7),
            MenuStyle::Stable => STABLE_LOGO_SIZE * self.scale,
        };
        ([self.width / 2.0, self.height / 2.0], size)
    }
}

/// One button as drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuButton {
    pub rect: Rect,
    /// 0 hidden, 1 fully out.
    pub alpha: f32,
    pub hovered: bool,
    /// How lit by the pointer, 0 to 1 (lazer's hover layer).
    pub lit: f32,
}

/// The held exit action, copied to the draw thread with its clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExitHoldSnapshot {
    pub(super) hold: HoldConfirm,
    pub(super) now_ns: u64,
    /// Appearance of the modal, independent of the confirmation clock.
    pub(super) opacity: f32,
}

/// What the draw side needs of the menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuSnapshot {
    pub style: MenuStyle,
    /// Index into [`MenuItem::ALL`] of the selected or hovered item.
    pub selected: usize,
    pub logo: LogoSnapshot,
    pub logo_centre: [f32; 2],
    /// Diameter before the logo's own scale.
    pub logo_size: f32,
    /// In [`MenuItem::ALL`] order.
    pub buttons: [MenuButton; MenuItem::ALL.len()],
    /// The lazer bar's opacity.
    pub bar_alpha: f32,
    /// Press animation progress, when Play has been clicked.
    pub play_press: Option<f32>,
    pub exit_hold: Option<ExitHoldSnapshot>,
    /// The tile of links; `None` when it is off.
    pub links: Option<LinksSnapshot>,
}

impl Default for MenuSnapshot {
    fn default() -> Self {
        MenuSnapshot {
            style: MenuStyle::Slam,
            selected: 0,
            logo: LogoSnapshot::default(),
            logo_centre: [0.0; 2],
            logo_size: 0.0,
            buttons: [MenuButton::default(); MenuItem::ALL.len()],
            bar_alpha: 0.0,
            play_press: None,
            exit_hold: None,
            links: None,
        }
    }
}

/// A value going between two ends over time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Swing {
    from: f32,
    to: f32,
    at_ns: u64,
    ms: f64,
}

impl Swing {
    const fn rest(value: f32) -> Swing {
        Swing {
            from: value,
            to: value,
            at_ns: 0,
            ms: 0.0,
        }
    }

    /// Linear progress 0..1.
    fn t(&self, now_ns: u64) -> f32 {
        if self.ms <= 0.0 {
            return 1.0;
        }
        (now_ns.saturating_sub(self.at_ns) as f64 / 1e6 / self.ms).clamp(0.0, 1.0) as f32
    }

    fn value(&self, now_ns: u64, ease: fn(f32) -> f32) -> f32 {
        self.from + (self.to - self.from) * ease(self.t(now_ns))
    }

    fn go(&mut self, to: f32, ms: f64, now_ns: u64, ease: fn(f32) -> f32) {
        *self = Swing {
            from: self.value(now_ns, ease),
            to,
            at_ns: now_ns,
            ms,
        };
    }
}

fn ease_in_out_quad(t: f32) -> f32 {
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

fn linear(t: f32) -> f32 {
    t
}

/// The menu's state on the update thread.
#[derive(Clone, Debug, PartialEq)]
pub struct MainMenu {
    style: MenuStyle,
    open: bool,
    selected: usize,
    /// The item under the pointer, if any.
    hovered: Option<usize>,
    logo: LogoMotion,
    /// The logo between alone (0) and with the buttons (1).
    logo_move: Swing,
    /// The buttons' width share (lazer) or reach (stable), 0 to 1.
    expand: Swing,
    bar: Swing,
    /// Per item: lazer's hover widening or stable's hover slide, 0 to 1.
    hover: [Swing; MenuItem::ALL.len()],
    /// Last time the player touched the menu (stable closes after a while).
    touched_ns: u64,
    cue: Option<MenuCue>,
    motion: MenuMotion,
    play_press: Option<u64>,
    exit_hold: Option<(HoldConfirm, u64)>,
    hold_ns: u64,
    links: links::Carousel,
}

impl Default for MainMenu {
    fn default() -> Self {
        MainMenu {
            style: MenuStyle::Slam,
            open: false,
            selected: 0,
            hovered: None,
            logo: LogoMotion::new(),
            logo_move: Swing::rest(0.0),
            expand: Swing::rest(0.0),
            bar: Swing::rest(0.0),
            hover: [Swing::rest(0.0); MenuItem::ALL.len()],
            touched_ns: 0,
            cue: None,
            motion: MenuMotion::from_theme(&Theme::default()),
            play_press: None,
            exit_hold: None,
            hold_ns: Theme::ns(Theme::default().hold_confirm_ms),
            links: links::Carousel::default(),
        }
    }
}

impl MainMenu {
    pub fn new() -> MainMenu {
        MainMenu::default()
    }

    pub fn selected(&self) -> MenuItem {
        MenuItem::ALL[self.selected]
    }

    /// Whether the buttons are out.
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn style(&self) -> MenuStyle {
        self.style
    }

    /// Follows `general.menu_style`.
    pub fn set_style(&mut self, style: MenuStyle) {
        if self.style != style {
            self.cancel_exit_hold();
        }
        self.style = style;
        if self.selected >= self.item_count() {
            self.selected = 0;
        }
        if self.hovered.is_some_and(|index| index >= self.item_count()) {
            self.hovered = None;
        }
    }

    fn item_count(&self) -> usize {
        match self.style {
            MenuStyle::Slam => MenuItem::ALL.len(),
            MenuStyle::Stable => 3,
        }
    }

    fn press_progress(&self, now_ns: u64) -> Option<f32> {
        let at = self.play_press?;
        if self.motion.press <= 0.0 {
            return None;
        }
        let t = (now_ns.saturating_sub(at) as f64 / 1e6 / self.motion.press) as f32;
        (t < 1.0).then_some(t)
    }

    /// Sets the exit hold duration. Animation settings never shorten it.
    pub fn set_hold_ns(&mut self, hold_ns: u64) {
        if self.hold_ns != hold_ns {
            self.hold_ns = hold_ns;
            self.cancel_exit_hold();
        }
    }

    /// How far the exit hold is at `now_ns`, 0 to 1; 0 without one.
    pub fn exit_progress(&self, now_ns: u64) -> f32 {
        self.exit_hold.map_or(0.0, |(_, started)| {
            let held = now_ns.saturating_sub(started) as f64;
            (held / self.hold_ns.max(1) as f64).min(1.0) as f32
        })
    }

    /// Drops an exit hold when the window loses focus or another surface takes input.
    pub fn cancel_exit_hold(&mut self) {
        self.exit_hold = None;
    }

    /// Cancels pending actions when focus or an overlay takes the menu's input.
    pub fn cancel_pending_actions(&mut self) {
        self.cancel_exit_hold();
        self.play_press = None;
    }

    /// Takes a completed exit hold exactly once.
    pub fn take_action(&mut self, now_ns: u64) -> Option<MenuAction> {
        if self
            .exit_hold
            .is_some_and(|(_, started)| now_ns.saturating_sub(started) >= self.hold_ns)
        {
            self.cancel_exit_hold();
            return Some(MenuAction::Exit);
        }
        None
    }

    /// Takes the animation lengths of `theme` (ADR-0210), for the movements that start
    /// from now on, the logo's too.
    /// Shows or hides the tile of links (`general.menu_links`).
    pub fn set_links(&mut self, shown: bool) {
        self.links.hidden = !shown;
    }

    /// Whether the pointer is on the tile of links: the wheel is its then.
    pub fn links_hovered(&self) -> bool {
        self.links.hovered()
    }

    pub fn set_motion(&mut self, theme: &Theme) {
        self.motion = MenuMotion::from_theme(theme);
        self.logo.set_motion(theme);
    }

    /// The sound asked for since the last call.
    pub fn take_cue(&mut self) -> Option<MenuCue> {
        self.cue.take()
    }

    /// Advances the logo to `now_ns` on `audio`, and closes the stable column after it
    /// has been left alone a while.
    pub fn tick(&mut self, now_ns: u64, audio: &LogoAudio<'_>, effects: bool) {
        self.logo.tick(now_ns, audio, effects);
        self.links.tick(now_ns, self.motion.links.period_ms);
        if self.press_progress(now_ns).is_none() {
            self.play_press = None;
        }
        if self.open
            && self.style == MenuStyle::Stable
            && self.hovered.is_none()
            && !self.logo.hovered()
            && now_ns.saturating_sub(self.touched_ns) as f64 / 1e6 > STABLE_IDLE_MS
        {
            self.close(now_ns);
        }
    }

    fn open(&mut self, now_ns: u64) {
        if self.open {
            return;
        }
        self.open = true;
        self.cue = Some(MenuCue::Open);
        self.touched_ns = now_ns;
        match self.style {
            MenuStyle::Slam => {
                self.logo_move
                    .go(1.0, self.motion.logo_open, now_ns, ease_out_quint);
                self.expand = Swing {
                    from: 0.0,
                    to: 1.0,
                    at_ns: now_ns + (self.motion.expand_delay * 1e6) as u64,
                    ms: self.motion.expand,
                };
                self.bar.go(1.0, self.motion.bar_fade, now_ns, linear);
            }
            MenuStyle::Stable => {
                self.logo_move
                    .go(1.0, self.motion.stable_open, now_ns, ease_in_out_quad);
                self.expand
                    .go(1.0, self.motion.stable_open, now_ns, ease_in_out_quad);
            }
        }
    }

    fn close(&mut self, now_ns: u64) {
        if !self.open {
            return;
        }
        self.open = false;
        self.cue = Some(MenuCue::Close);
        self.set_hovered(None, now_ns);
        match self.style {
            MenuStyle::Slam => {
                self.logo_move
                    .go(0.0, self.motion.logo_close, now_ns, ease_out_expo);
                self.expand
                    .go(0.0, self.motion.expand, now_ns, ease_out_expo);
                self.bar.go(0.0, self.motion.bar_fade, now_ns, linear);
            }
            MenuStyle::Stable => {
                let ms = self.motion.stable_close
                    * f64::from(self.logo_move.value(now_ns, ease_in_out_quad));
                self.logo_move.go(0.0, ms, now_ns, ease_in_out_quad);
                self.expand.go(0.0, ms, now_ns, ease_in_out_quad);
            }
        }
    }

    /// The logo's centre and size at `now_ns`.
    /// Where the logo is at `now_ns`, centre and size, without its beat.
    pub fn logo_at(&self, layout: &MenuLayout, now_ns: u64) -> ([f32; 2], f32) {
        let ([cx, cy], size) = layout.logo_alone_in(self.style);
        match self.style {
            MenuStyle::Slam => {
                let ease = if self.open {
                    ease_out_quint
                } else {
                    ease_out_expo
                };
                let t = if self.motion.animations == Animations::Full {
                    self.logo_move.value(now_ns, ease)
                } else {
                    if self.open { 1.0 } else { 0.0 }
                };
                // Opening moves the logo left to leave room for Play, Skins and Exit.
                let top_x = cx - 125.0 * layout.bar_scale();
                let top_y = cy;
                let top_size = LOGO_SIZE * LOGO_TOP_SCALE * layout.bar_scale();
                (
                    [cx + (top_x - cx) * t, cy + (top_y - cy) * t],
                    size + (top_size - size) * t,
                )
            }
            MenuStyle::Stable => {
                let t = self.logo_move.value(now_ns, ease_in_out_quad);
                ([cx - size * STABLE_SHIFT * t, cy], size)
            }
        }
    }

    /// The buttons and the bar at `now_ns`.
    fn buttons_at(
        &self,
        layout: &MenuLayout,
        now_ns: u64,
    ) -> ([MenuButton; MenuItem::ALL.len()], f32) {
        let ([cx, cy], size) = self.logo_at(layout, now_ns);
        let mut buttons = [MenuButton::default(); MenuItem::ALL.len()];
        match self.style {
            MenuStyle::Slam => {
                let s = layout.bar_scale();
                let bar_alpha = self.bar.value(now_ns, linear);
                let expand = if self.motion.animations == Animations::Full {
                    self.expand.value(now_ns, ease_out_expo).clamp(0.0, 1.0)
                } else if self.open || bar_alpha > 0.0 {
                    1.0
                } else {
                    0.0
                };
                let height = BAR_HEIGHT * s;
                let y = cy - height / 2.0;
                let width = |i: usize| {
                    let hover = if self.motion.animations == Animations::Full {
                        self.hover[i].value(now_ns, ease_out_elastic)
                    } else {
                        0.0
                    };
                    let base = if i == 0 { PLAY_WIDTH } else { BUTTON_WIDTH };
                    let widen = if i == 0 { HOVER_WIDTH - 1.0 } else { 0.08 };
                    base * s * (1.0 + widen * hover).max(0.0) * expand
                };
                // Settings ends at the logo's left, the others follow from its right.
                let inset = size * 0.45;
                let settings = 1;
                let w = width(settings);
                buttons[settings].rect = Rect {
                    x: cx - inset - w,
                    y,
                    width: w,
                    height,
                };
                let mut x = cx + inset;
                for i in [0, 3, 2] {
                    let w = width(i);
                    buttons[i].rect = Rect {
                        x,
                        y,
                        width: w,
                        height,
                    };
                    x += w + BAR_GAP * s * expand;
                }
                for button in &mut buttons {
                    // Reveal the labels only once there is room for them.
                    button.alpha = ((expand - 0.7) / 0.3).clamp(0.0, 1.0);
                }
                (buttons, bar_alpha)
            }
            MenuStyle::Stable => {
                let reach = self.expand.value(now_ns, ease_in_out_quad).clamp(0.0, 1.0);
                let height = size * STABLE_BUTTON;
                let gap = size * STABLE_GAP;
                let total = 3.0 * height + 2.0 * gap;
                for (i, button) in buttons.iter_mut().take(3).enumerate() {
                    let slide = self.hover[i].value(now_ns, ease_out_quint);
                    let right =
                        cx + size / 2.0 + size * (STABLE_REACH * reach + STABLE_HOVER * slide);
                    button.rect = Rect {
                        x: cx,
                        y: cy - total / 2.0 + i as f32 * (height + gap),
                        width: (right - cx).max(0.0),
                        height,
                    };
                    button.alpha = reach;
                }
                (buttons, 0.0)
            }
        }
    }

    /// The item whose button is under `x`, `y` at `now_ns`, while the buttons are out.
    fn item_at(&self, layout: &MenuLayout, now_ns: u64, x: f32, y: f32) -> Option<usize> {
        if !self.open {
            return None;
        }
        let (centre, size) = self.logo_at(layout, now_ns);
        if logo_contains(centre, size, x, y) {
            return None;
        }
        let (buttons, _) = self.buttons_at(layout, now_ns);
        buttons.iter().enumerate().find_map(|(i, b)| {
            let rect = if self.style == MenuStyle::Slam {
                bar_plate(b.rect, i, centre[0])
            } else {
                b.rect
            };
            (b.alpha > 0.5 && rect.contains(x, y) && MenuItem::ALL[i].enabled()).then_some(i)
        })
    }

    fn set_hovered(&mut self, hovered: Option<usize>, now_ns: u64) {
        if hovered == self.hovered {
            return;
        }
        let (ms, ease): (f64, fn(f32) -> f32) = match self.style {
            MenuStyle::Slam if self.motion.animations == Animations::Full => {
                (self.motion.hover, ease_out_elastic)
            }
            MenuStyle::Slam => (self.motion.hover, ease_out_quint),
            MenuStyle::Stable => (self.motion.stable_hover, ease_out_quint),
        };
        if let Some(old) = self.hovered {
            self.hover[old].go(0.0, ms, now_ns, ease);
        }
        if let Some(new) = hovered {
            self.hover[new].go(1.0, ms, now_ns, ease);
            self.selected = new;
        }
        self.hovered = hovered;
    }

    pub fn snapshot(&self, layout: &MenuLayout, now_ns: u64) -> MenuSnapshot {
        let (logo_centre, logo_size) = self.logo_at(layout, now_ns);
        let (mut buttons, bar_alpha) = self.buttons_at(layout, now_ns);
        for (i, button) in buttons.iter_mut().enumerate() {
            button.hovered = self.open && i == self.selected;
            button.lit = self.hover[i].value(now_ns, ease_out_quint).clamp(0.0, 1.0);
        }
        MenuSnapshot {
            style: self.style,
            selected: self.selected,
            logo: self.logo.snapshot(now_ns),
            logo_centre,
            logo_size,
            buttons,
            bar_alpha,
            play_press: self.press_progress(now_ns),
            links: self
                .links
                .snapshot(layout.links, now_ns, &self.motion.links),
            exit_hold: self.exit_hold.map(|(hold, started)| ExitHoldSnapshot {
                hold,
                now_ns,
                opacity: ease_in_out_quad(crate::anim::progress(
                    started,
                    now_ns,
                    self.motion.exit_fade_ns,
                )),
            }),
        }
    }

    /// Moves the selection one item, wrapping, opening the buttons first if needed.
    fn step(&mut self, forward: bool, now_ns: u64) {
        self.open(now_ns);
        let order: &[usize] = match self.style {
            MenuStyle::Slam => &[0, 1, 3, 2],
            MenuStyle::Stable => &[0, 1, 2],
        };
        let at = order.iter().position(|&i| i == self.selected).unwrap_or(0);
        let next = order[(at + if forward { 1 } else { order.len() - 1 }) % order.len()];
        self.set_hovered(Some(next), now_ns);
        self.selected = next;
    }

    fn escape(&mut self, down: bool, now_ns: u64) -> Option<MenuAction> {
        if self.style == MenuStyle::Stable {
            if down {
                if self.open {
                    self.close(now_ns);
                } else {
                    return Some(MenuAction::Exit);
                }
            }
            return None;
        }
        if down {
            if self.exit_hold.is_some() {
                return None;
            }
            if self.hold_ns == 0 {
                return Some(MenuAction::Exit);
            }
            let theme = Theme {
                hold_confirm_ms: self.hold_ns as f32 / 1e6,
                ..Theme::default()
            };
            let mut hold = HoldConfirm::new(&theme);
            let layout = HoldLayout {
                bounds: Rect::default(),
                scale: 1.0,
            };
            hold.input(HoldInput::KeyDown, &layout, now_ns);
            self.exit_hold = Some((hold, now_ns));
        } else if let Some((_, started)) = self.exit_hold.take() {
            if now_ns.saturating_sub(started) >= self.hold_ns {
                return Some(MenuAction::Exit);
            }
            if self.open {
                self.close(now_ns);
            }
        }
        None
    }

    /// Applies `input` at `now_ns`; `layout` places the logo and buttons for pointer
    /// input. Does not allocate.
    pub fn input(
        &mut self,
        input: MenuInput,
        layout: &MenuLayout,
        now_ns: u64,
    ) -> Option<MenuAction> {
        self.touched_ns = now_ns;
        if let MenuInput::Escape { down } = input {
            return self.escape(down, now_ns);
        }
        if self.exit_hold.is_some() {
            return None;
        }
        match input {
            MenuInput::Escape { .. } => unreachable!("handled above"),
            MenuInput::Up => self.step(false, now_ns),
            MenuInput::Down => self.step(true, now_ns),
            MenuInput::Activate => {
                if self.open {
                    return Some(self.selected().action());
                }
                // Enter on the logo alone plays at once: the keyboard's quick way in.
                self.logo.click(now_ns);
                return Some(MenuAction::Play);
            }
            MenuInput::Back => {
                if !self.open {
                    return Some(MenuAction::Exit);
                }
                self.close(now_ns);
            }
            MenuInput::Hotkey(item) => {
                let item = if self.style == MenuStyle::Stable && item == MenuItem::Skins {
                    MenuItem::Settings
                } else {
                    item
                };
                if self.open {
                    let i = MenuItem::ALL.iter().position(|i| *i == item).unwrap_or(0);
                    if i < self.item_count() {
                        self.selected = i;
                        return Some(item.action());
                    }
                }
                if item == MenuItem::Play {
                    self.logo.click(now_ns);
                    self.open(now_ns);
                }
            }
            MenuInput::Wheel { notches } => {
                if self.links.hovered() {
                    self.links.wheel(notches, now_ns);
                }
            }
            MenuInput::PointerMove { x, y } => {
                // Where it stands or is lifted to: at its edge it must not come and go.
                let lifted = self.links.lifted(layout.links, now_ns, &self.motion.links);
                self.links.hover(
                    layout.links.contains(x, y) || lifted.contains(x, y),
                    now_ns,
                    self.motion.links.hover_ms,
                );
                let (centre, size) = self.logo_at(layout, now_ns);
                self.logo
                    .set_hovered(logo_contains(centre, size, x, y), now_ns);
                self.set_hovered(self.item_at(layout, now_ns, x, y), now_ns);
            }
            MenuInput::PointerPress { x, y } => {
                let tile = self.links.lifted(layout.links, now_ns, &self.motion.links);
                if !self.links.hidden && tile.contains(x, y) {
                    let dot = (0..MenuLink::ALL.len())
                        .find(|&i| links::dot_cell(&tile, i).contains(x, y));
                    let Some(dot) = dot else {
                        return Some(MenuAction::Link(self.links.link()));
                    };
                    let now = MenuLink::ALL
                        .iter()
                        .position(|l| *l == self.links.link())
                        .unwrap_or(0);
                    let way = if dot < now { -1.0 } else { 1.0 };
                    self.links.show(dot, way, now_ns);
                    return None;
                }
                let (centre, size) = self.logo_at(layout, now_ns);
                if logo_contains(centre, size, x, y) {
                    self.logo.click(now_ns);
                    if self.open {
                        return Some(MenuAction::Play);
                    }
                    self.open(now_ns);
                    return None;
                }
                if let Some(index) = self.item_at(layout, now_ns, x, y) {
                    self.selected = index;
                    if self.style == MenuStyle::Slam
                        && index == 0
                        && self.motion.animations != Animations::Off
                    {
                        self.play_press = Some(now_ns);
                        self.logo.click(now_ns);
                    }
                    return Some(MenuItem::ALL[index].action());
                }
            }
        }
        None
    }
}

/// The adjoining button plates extend underneath the circular logo.
pub(super) fn bar_plate(mut rect: Rect, item: usize, logo_x: f32) -> Rect {
    match item {
        1 => rect.width = (logo_x - rect.x).max(rect.width),
        0 => {
            rect.width += (rect.x - logo_x).max(0.0);
            rect.x = rect.x.min(logo_x);
        }
        _ => {}
    }
    rect
}

/// Whether the logo of `size` at `centre` contains the point (a circle).
fn logo_contains(centre: [f32; 2], size: f32, x: f32, y: f32) -> bool {
    let (dx, dy) = (x - centre[0], y - centre[1]);
    dx * dx + dy * dy <= size * size / 4.0
}

#[cfg(test)]
mod tests;
