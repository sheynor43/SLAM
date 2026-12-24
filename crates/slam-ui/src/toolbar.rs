//! The toolbar of the menus (ADR-0168): a thin strip across the top with the settings and
//! home buttons on the left, and the clock and the pinned settings on the right. A pinned
//! setting is an icon of its section; a click opens a popup under it with that one row.
//!
//! The update side ([`Toolbar`]) keeps the hover and the popup's widget and puts a
//! [`ToolbarFrame`] into the snapshot; the draw side ([`ToolbarView`]) draws it, taking the
//! rows' texts and widgets from the settings view. Neither allocates after it is made.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Gradient, Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{Clip, FontRegistry, Glyph, GlyphCache, GlyphKey};

use crate::anim::{Towards, ease_out_cubic, ease_out_quad, ease_out_quint, progress};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons;
use crate::settings_screen::panel::panel_width;
use crate::settings_screen::{
    RowValue, RowWidget, SettingsInput, SettingsLayout, SettingsView, route_slider, route_value,
};
use crate::theme::typography::pins;
use crate::theme::{Animations, Theme, faded};
use crate::widgets::{Look, SliderLayout, draw, push_left, push_right, push_shadow};

mod editor;
mod free;
mod motion;
pub use motion::ThrownPin;
use motion::{Fill, StyleMotion};
mod notification_badge;
pub use notification_badge::{NotificationBadge, NotificationBadgeFrame};
mod order;
mod player;
pub(crate) mod surfaces;
pub(crate) use editor::EditorView;
pub use editor::{EDITOR_EXTRA_CELLS, EditorFrame, EditorLayout};
pub use free::{
    Anchor, ITEM_COUNT, ItemEase, ItemPos, MAGNET_STEPS, ToolbarPositions, item_at, item_index,
};
pub use order::{Slot, ToolbarOrder};

pub use player::{
    AddMenu, AddMenuGeom, COLLAGE, ChipParts, Drag, EDIT_MAX, EditBuf, ListKind, NowPlayingFrame,
    NowPlayingText, OpenPlaylist, PLAYLIST_ROW_SLOTS, PanelFrame, PanelGeom, PanelHit, PanelLabels,
    PanelShape, PanelTab, PillParts, PlayerAction, PlayerArt, PlayerFrame, PlayerRects,
    PlayerSnapshot, PlaylistRow, QUEUE_ROW_SLOTS, QueueRow, Removal, RowSizes, THUMB_SLOTS,
    TrackRef, WidthEase, first_row, lines_for, player_text_widths, playlist_slot, queue_slot,
    row_text_widths,
};
use player::{PanelState, PlayerOpen, PlayerView};

/// Most settings that can be pinned.
pub const MAX_PINS: usize = 8;

/// Clock value for an unknown time: nothing is drawn.
pub const NO_CLOCK: u16 = u16::MAX;
pub const DEFAULT_TRANSPARENCY: f64 = 0.35;
pub const DEFAULT_BLUR: f64 = 0.50;
/// How far the Fade gradient reaches below the bar, in bar heights (ADR-0241).
pub const DEFAULT_FADE_LENGTH: f32 = 1.5;
/// The most the Fade gradient may reach below the bar, in bar heights.
pub const MAX_FADE_LENGTH: f32 = 4.0;

/// Scale for the pinned cards and controls relative to the reference UI grid.
pub(crate) const PIN_DESIGN_UNIT: f32 = 0.9;

fn update_pin_widget(current: &mut RowWidget, next: RowWidget, now_ns: u64, theme: &Theme) {
    let slide_ns = Theme::ns(theme.control_slide_ms);
    match (current, next) {
        (RowWidget::Toggle(current), RowWidget::Toggle(next)) => {
            if current.value() != next.value() {
                current.set_at(next.value(), now_ns, Theme::ns(theme.toggle_ms));
            }
        }
        (RowWidget::Slider(current), RowWidget::Slider(next))
            if (
                current.min(),
                current.max(),
                current.step(),
                current.is_free(),
            ) == (next.min(), next.max(), next.step(), next.is_free()) =>
        {
            if current.value() != next.value() {
                current.set_at(next.value(), now_ns, slide_ns);
            }
        }
        (RowWidget::Dropdown(current), RowWidget::Dropdown(next)) => {
            current.reconcile(next.count(), next.selected());
        }
        (RowWidget::Segmented(current), RowWidget::Segmented(next))
            if current.count() == next.count() && current.is_bare() == next.is_bare() =>
        {
            if current.selected() != next.selected() {
                current.set_at(next.selected(), now_ns, slide_ns);
            }
        }
        (current, next) => *current = next,
    }
}

const DEFAULT_PIN_MENU_LABEL_WIDTH: f32 = 44.0;

pub(crate) fn bar_height_ratio(theme: &Theme) -> f32 {
    theme.toolbar_height / 40.0
}

fn pin_theme(theme: &Theme) -> Theme {
    Theme {
        reference_height: theme.reference_height / PIN_DESIGN_UNIT,
        widget_pad: 7.0,
        widget_height: 27.0,
        widget_text_size: pins::CONTROL,
        caption_size: pins::CONTROL,
        value_text_size: pins::VALUE,
        button_text_size: pins::CONTROL,
        button_radius: 8.0,
        widget_toggle_width: 37.0,
        widget_toggle_height: 21.0,
        widget_knob_pad: 3.0,
        widget_track_height: 5.0,
        widget_knob_width: 10.0,
        widget_knob_height: 10.0,
        widget_value_width: 55.0,
        widget_value_gap: 6.0,
        settings_label_ratio: 0.52,
        ..theme.settings()
    }
}

/// Width of the localized toolbar label at the reference size, for both input and drawing.
pub fn pin_menu_label_width(registry: Arc<FontRegistry>, theme: &Theme, label: &str) -> f32 {
    let mut typesetter = Typesetter::new(registry, theme.font_weight);
    let mut label = Line::new(label);
    typesetter.lay_out_face(&mut label, theme.semibold_face(pins::MENU));
    label.layout.width()
}

/// Text widths in reference units. The update side builds them when the labels change,
/// then selects a width without shaping or allocating in the layout tick.
#[derive(Default)]
pub struct ChipTextWidths {
    options: Vec<Vec<f32>>,
    numbers: Vec<f32>,
    names: Vec<f32>,
    toggles: [f32; 2],
}

impl ChipTextWidths {
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: &Theme,
        labels: &crate::settings_screen::SettingsLabels,
        toggles: [&str; 2],
    ) -> Self {
        let mut typesetter = Typesetter::new(registry, theme.font_weight);
        let face = theme.semibold_face(pins::CHIP);
        let mut line = Line::new("");
        let mut width = |text: &str| {
            line.text.clear();
            line.text.push_str(text);
            typesetter.lay_out_face(&mut line, face);
            line.layout.width()
        };
        let toggles = toggles.map(&mut width);
        let numbers = labels
            .rows
            .iter()
            .map(|row| {
                let number = width(&format!("−00.0{}", row.unit));
                number.max(width(&row.zero_text))
            })
            .collect();
        let mut names = vec![0.0; labels.rows.len()];
        for (row, name) in &labels.toolbar_pin_names {
            names[*row] = width(name) + 6.0;
        }
        let options = labels
            .rows
            .iter()
            .map(|row| row.options.iter().map(|value| width(value)).collect())
            .collect();
        Self {
            options,
            numbers,
            names,
            toggles,
        }
    }

    pub fn width(&self, row: usize, widget: RowWidget) -> f32 {
        match widget {
            RowWidget::Toggle(toggle) => self.toggles[usize::from(toggle.value())].max(24.0),
            RowWidget::Slider(_) => {
                self.numbers.get(row).copied().unwrap_or(48.0)
                    + self.names.get(row).copied().unwrap_or(0.0)
            }
            RowWidget::Dropdown(choice) => self.option_width(row, choice.selected()),
            RowWidget::Segmented(choice) => self.option_width(row, choice.selected()),
            _ => 0.0,
        }
    }

    fn option_width(&self, row: usize, selected: usize) -> f32 {
        self.options
            .get(row)
            .and_then(|row| row.get(selected))
            .copied()
            .unwrap_or(76.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolbarStyle {
    /// Fades from the bar into the screen; the default for new profiles.
    #[default]
    Fade,
    Solid,
    Glass,
    Floating,
}

impl ToolbarStyle {
    pub const ALL: [Self; 4] = [Self::Fade, Self::Solid, Self::Glass, Self::Floating];
}

/// How the toolbar's music player shows itself (ADR-0232, ADR-0233).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolbarPlayer {
    /// A pill in the middle of the toolbar, which can be dragged along it.
    #[default]
    Pill,
    /// A plate by the clock; a click opens a card.
    Button,
    /// No player in the bar.
    Off,
}

impl ToolbarPlayer {
    pub const ALL: [Self; 3] = [Self::Pill, Self::Button, Self::Off];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Pill => "pill",
            Self::Off => "off",
        }
    }
}

/// What the music player does at the end of a track (ADR-0232).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    /// The playlist starts again after its last track.
    All,
    /// The current track plays again.
    One,
}

impl Repeat {
    pub const ALL: [Self; 3] = [Self::Off, Self::All, Self::One];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::All => "all",
            Self::One => "one",
        }
    }

    /// The next mode of the player's repeat button: off, all, one, off.
    pub const fn cycled(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolbarVisibility {
    #[default]
    Always,
    AutoHide,
    Off,
}

impl ToolbarVisibility {
    pub const ALL: [Self; 3] = [Self::Always, Self::AutoHide, Self::Off];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::AutoHide => "auto_hide",
            Self::Off => "off",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Always => "settings-option-toolbar-visibility-always",
            Self::AutoHide => "settings-option-toolbar-visibility-auto-hide",
            Self::Off => "settings-option-toolbar-visibility-off",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PinnedStyle {
    Icons,
    Chips,
    #[default]
    Menu,
    Slider,
}

impl PinnedStyle {
    pub const ALL: [Self; 4] = [Self::Menu, Self::Icons, Self::Chips, Self::Slider];
}

/// Something on the toolbar a pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Settings,
    Home,
    /// The music player's button (ADR-0178).
    Player,
    Notifications,
    Clock,
    PinMenu,
    /// The pinned setting at this position.
    Pin(usize),
}

/// Where the toolbar's parts are: a pure function of the window size, theme and the number
/// of pins, shared by hit testing (update) and drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarLayout {
    pub bar: Rect,
    pub settings: Rect,
    pub home: Rect,
    /// The music player's button, left of the pins.
    pub player: Rect,
    pub clock: Rect,
    pub notifications: Rect,
    pub pin_menu: Option<Rect>,
    /// The order the items were placed in, and the gap between them.
    order: ToolbarOrder,
    gap: f32,
    inline: [bool; MAX_PINS],
    pins: [Rect; MAX_PINS],
    pin_count: usize,
    menu_first: usize,
    window: [f32; 2],
    theme: Theme,
    pub scale: f32,
    /// The widths of the playing track's title and artist the player is sized for.
    player_text: [f32; 2],
    /// The width of the popup's subtitle (artist, dot and source), which the bar does not show.
    player_subtitle: f32,
    /// The player's size multiplier and the pill's position (0 to 1) as shown: they ease to
    /// the settings' values (ADR-0233).
    look: [f32; 2],
    /// Where the items stand when they are not where the groups' order puts them
    /// (ADR-0235), and how far each is from its place on its way there, in design units.
    positions: ToolbarPositions,
    shift: [f32; ITEM_COUNT],
}

impl ToolbarLayout {
    pub fn new(width: f32, height: f32, theme: &Theme, pin_count: usize) -> ToolbarLayout {
        Self::with_sliders(width, height, theme, pin_count, [false; MAX_PINS])
    }

    pub fn with_sliders(
        width: f32,
        height: f32,
        theme: &Theme,
        pin_count: usize,
        sliders: [bool; MAX_PINS],
    ) -> Self {
        Self::with_order(
            width,
            height,
            theme,
            pin_count,
            sliders,
            DEFAULT_PIN_MENU_LABEL_WIDTH,
            &ToolbarOrder::new([], pin_count),
        )
    }

    pub fn with_order(
        width: f32,
        height: f32,
        theme: &Theme,
        pin_count: usize,
        sliders: [bool; MAX_PINS],
        menu_label_width: f32,
        order: &ToolbarOrder,
    ) -> Self {
        Self::with_pin_widths(
            width,
            height,
            theme,
            pin_count,
            sliders,
            menu_label_width,
            [-1.0; MAX_PINS],
            order,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_pin_widths(
        width: f32,
        height: f32,
        theme: &Theme,
        pin_count: usize,
        sliders: [bool; MAX_PINS],
        menu_label_width: f32,
        chip_widths: [f32; MAX_PINS],
        order: &ToolbarOrder,
    ) -> Self {
        Self::place(
            width,
            height,
            theme,
            pin_count,
            sliders,
            menu_label_width,
            chip_widths,
            order,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn place(
        width: f32,
        height: f32,
        theme: &Theme,
        pin_count: usize,
        sliders: [bool; MAX_PINS],
        menu_label_width: f32,
        chip_widths: [f32; MAX_PINS],
        order: &ToolbarOrder,
        miniature: bool,
    ) -> Self {
        let scale = theme.scale(height);
        let side = theme.toolbar_height * scale;
        let gap = theme.toolbar_gap * scale;
        let bar_scale = scale * PIN_DESIGN_UNIT * bar_height_ratio(theme);
        let pin_count = pin_count.min(MAX_PINS);
        let [top, right, _, left] = theme.toolbar_margins().map(|margin| margin * scale);
        let pad = theme.widget_pad * scale * bar_height_ratio(theme);
        let clock_width =
            theme.toolbar_clock_size * scale * bar_height_ratio(theme) * 3.2 + 2.0 * pad;
        // Keep room for the four fixed buttons and at least the compact pins menu.
        let units = if pin_count == 0 { 4.0 } else { 5.0 };
        let controls = units * side + clock_width;
        let gaps = (units - 1.0) * gap;
        let margin_room = (width - controls - gaps).max(0.0);
        let margin_scale = (margin_room / (left + right).max(f32::EPSILON)).min(1.0);
        let bar = Rect {
            x: left * margin_scale,
            y: top,
            width: (width - (left + right) * margin_scale).max(0.0),
            height: side,
        };
        let control_scale = (bar.width / (controls + gaps).max(f32::EPSILON)).min(1.0);
        let button_width = side * control_scale;
        let clock_width = clock_width * control_scale;
        let gap = gap * control_scale;
        let button = Rect {
            x: bar.x,
            y: bar.y,
            width: button_width,
            height: side,
        };
        let clock = Rect {
            width: clock_width,
            ..button
        };
        let pin_room = (bar.width - 4.0 * button_width - clock_width - 4.0 * gap).max(0.0);
        let count = pin_count as f32;
        let chips = theme.pinned_style == PinnedStyle::Chips;
        let sliders =
            sliders.map(|slider| slider && !miniature && theme.pinned_style == PinnedStyle::Slider);
        let glyph = button_width.min(side) * theme.toolbar_icon_share;
        let width_factor = theme.toolbar_chip_width;
        let available = (pin_room - count * (button_width + gap)).max(0.0);
        let mut extras = [0.0; MAX_PINS];
        let mut minimum = 0.0;
        for i in 0..pin_count {
            if chips {
                let text = if chip_widths[i] >= 0.0 {
                    chip_widths[i]
                } else {
                    42.0
                };
                let natural = glyph + (text + 22.0) * bar_scale;
                let maximum = 2.0 * (button_width + 76.0 * bar_scale);
                extras[i] = ((natural * width_factor).min(maximum) - button_width).max(0.0);
                minimum += extras[i].min(24.0 * bar_scale);
            } else if sliders[i] {
                extras[i] = 135.0 * bar_scale * width_factor;
                minimum += extras[i].min(92.0 * bar_scale);
            }
        }
        let menu = pin_count != 0
            && (theme.pinned_style == PinnedStyle::Menu
                || pin_room < count * (button_width + gap) + minimum);
        let menu_width = if miniature {
            button_width
        } else {
            ((glyph + (menu_label_width + 22.0) * bar_scale) * width_factor).max(button_width)
        };
        let pin_menu = menu.then_some(Rect {
            width: (pin_room - gap).clamp(0.0, menu_width),
            ..button
        });
        let extra_scale = (available / extras.iter().sum::<f32>().max(f32::EPSILON)).min(1.0);
        let inline = if menu { [false; MAX_PINS] } else { sliders };
        let mut pins = [Rect::default(); MAX_PINS];
        if !menu {
            for (i, pin) in pins.iter_mut().enumerate().take(pin_count) {
                *pin = Rect {
                    width: button_width + extras[i] * extra_scale,
                    ..button
                };
            }
        }
        let mut layout = ToolbarLayout {
            bar,
            settings: button,
            home: button,
            player: button,
            clock,
            notifications: button,
            pin_menu,
            order: *order,
            gap,
            inline,
            pins,
            pin_count,
            menu_first: 0,
            window: [width, height],
            theme: *theme,
            scale,
            player_text: [0.0; 2],
            player_subtitle: 0.0,
            look: [theme.toolbar_player_scale, 0.5],
            positions: ToolbarPositions::default(),
            shift: [0.0; ITEM_COUNT],
        };
        layout.place_items(order, gap);
        layout.place_player();
        layout
    }

    fn place_items(&mut self, order: &ToolbarOrder, gap: f32) {
        // The pill is placed by itself; off the bar the player takes no room.
        let pill = self.is_pill() || self.player_off();
        let mut left = self.bar.x;
        let mut right = self.bar.x + self.bar.width;
        for slot in order.items() {
            match *slot {
                Slot::Split => break,
                // The pill is placed by itself, in the middle.
                Slot::Item(Target::Player) if pill => {}
                Slot::Item(item) => {
                    if let Some(rect) = self.item_mut(item) {
                        rect.x = left;
                        left += rect.width + gap;
                    }
                }
            }
        }
        for slot in order.items().iter().rev() {
            match *slot {
                Slot::Split => break,
                Slot::Item(Target::Player) if pill => {}
                Slot::Item(item) => {
                    if let Some(rect) = self.item_mut(item) {
                        right -= rect.width;
                        rect.x = right;
                        right -= gap;
                    }
                }
            }
        }
    }

    fn item_mut(&mut self, item: Target) -> Option<&mut Rect> {
        match item {
            Target::Settings => Some(&mut self.settings),
            Target::Home => Some(&mut self.home),
            Target::Player => Some(&mut self.player),
            Target::Clock => Some(&mut self.clock),
            Target::Notifications => Some(&mut self.notifications),
            Target::PinMenu => self.pin_menu.as_mut(),
            Target::Pin(pin) if self.pin_menu.is_none() && pin < self.pin_count => {
                self.pins.get_mut(pin)
            }
            Target::Pin(_) => None,
        }
    }

    pub fn item(&self, item: Target) -> Option<Rect> {
        match item {
            Target::Settings => Some(self.settings),
            Target::Home => Some(self.home),
            Target::Player => (!self.player_off()).then_some(self.player),
            Target::Clock => Some(self.clock),
            Target::Notifications => Some(self.notifications),
            Target::PinMenu => self.pin_menu,
            Target::Pin(pin) => self.pins().get(pin).copied(),
        }
    }

    pub fn drag_target(&self, x: f32, y: f32) -> Option<Target> {
        self.target_at(x, y)
            .or_else(|| self.clock.contains(x, y).then_some(Target::Clock))
    }

    pub fn drop_anchor(&self, x: f32, y: f32) -> Option<(Slot, bool)> {
        if !self.bar.contains(x, y) {
            return None;
        }
        let mut targets = [Target::PinMenu; MAX_PINS + 5];
        targets[..5].copy_from_slice(&[
            Target::Settings,
            Target::Home,
            Target::Player,
            Target::Clock,
            Target::Notifications,
        ]);
        for (i, target) in targets[5..5 + self.pins().len()].iter_mut().enumerate() {
            *target = Target::Pin(i);
        }
        let count = 5 + self.pins().len() + usize::from(self.pin_menu.is_some());
        let nearest = targets[..count]
            .iter()
            .filter_map(|&item| self.item(item).map(|rect| (item, rect)))
            .min_by(|a, b| {
                let distance = |r: Rect| (r.x - x).max(x - r.x - r.width).max(0.0);
                distance(a.1).total_cmp(&distance(b.1))
            })?;
        let (item, rect) = nearest;
        let distance = (x - (rect.x + rect.width * 0.5)).abs();
        if distance > (rect.width + self.bar.height) * 0.5 {
            Some((Slot::Split, x >= self.bar.x + self.bar.width * 0.5))
        } else {
            Some((Slot::Item(item), x >= rect.x + rect.width * 0.5))
        }
    }

    /// Input follows the toolbar while it moves above the window.
    pub fn shifted_y(mut self, dy: f32) -> Self {
        self.bar.y += dy;
        for rect in [
            &mut self.settings,
            &mut self.home,
            &mut self.player,
            &mut self.clock,
            &mut self.notifications,
        ] {
            rect.y += dy;
        }
        if let Some(menu) = &mut self.pin_menu {
            menu.y += dy;
        }
        for rect in &mut self.pins[..self.pin_count] {
            rect.y += dy;
        }
        self
    }

    /// The bottom edge of the visible bar, in window pixels.
    pub fn height(&self) -> f32 {
        self.bar.y + self.bar.height
    }

    /// The pins' icon buttons, left to right.
    pub fn pins(&self) -> &[Rect] {
        if self.pin_menu.is_some() {
            &[]
        } else {
            &self.pins[..self.pin_count]
        }
    }

    /// The button or pin under the point.
    pub fn target_at(&self, x: f32, y: f32) -> Option<Target> {
        if self.settings.contains(x, y) {
            return Some(Target::Settings);
        }
        if self.home.contains(x, y) {
            return Some(Target::Home);
        }
        if self.player.contains(x, y) {
            return Some(Target::Player);
        }
        if self.notifications.contains(x, y) {
            return Some(Target::Notifications);
        }
        if self.pin_menu.is_some_and(|rect| rect.contains(x, y)) {
            return Some(Target::PinMenu);
        }
        self.pins()
            .iter()
            .position(|pin| pin.contains(x, y))
            .map(Target::Pin)
    }

    /// The popup of pin `pin`: under its icon, within the window.
    pub fn popup(&self, pin: usize) -> Rect {
        let icon = self
            .pin_menu
            .unwrap_or_else(|| self.pins.get(pin).copied().unwrap_or_default());
        let design = self.design_scale();
        let width = ((if self.pin_menu.is_some() {
            390.0
        } else {
            340.0
        }) * design
            * self.theme.toolbar_popup_width)
            .min((self.window[0] - 24.0 * design).max(0.0));
        let rows = if self.pin_menu.is_some() {
            self.menu_visible()
        } else {
            1
        };
        let height = self.popup_row_height() * rows as f32
            + 2.0 * self.popup_pad_y()
            + self.popup_header_height()
            + self.popup_header_gap();
        let gap = 9.0 * design;
        let edge = (12.0 * design).min(self.window[0] * 0.5);
        Rect {
            x: (icon.x + (icon.width - width) / 2.0)
                .clamp(edge, (self.window[0] - width - edge).max(edge)),
            y: self.height() + gap,
            width,
            height,
        }
    }

    pub fn pin_editor_button(&self, dy: f32) -> Rect {
        let popup = self.popup(0);
        let pad = self.popup_pad();
        let width = (92.0 * self.design_scale()).min((popup.width - 2.0 * pad).max(0.0) / 2.0);
        Rect {
            x: popup.x + popup.width - width - pad,
            y: popup.y + self.popup_pad_y() + dy,
            width,
            height: self.popup_header_height(),
        }
    }

    fn popup_pad(&self) -> f32 {
        10.0 * self.design_scale()
    }

    fn popup_header_height(&self) -> f32 {
        25.0 * self.popup_y_scale()
    }

    fn design_scale(&self) -> f32 {
        self.scale * PIN_DESIGN_UNIT
    }

    fn bar_scale(&self) -> f32 {
        self.design_scale() * bar_height_ratio(&self.theme)
    }

    fn popup_y_scale(&self) -> f32 {
        self.design_scale() * self.theme.toolbar_popup_height
    }

    fn popup_pad_y(&self) -> f32 {
        10.0 * self.popup_y_scale()
    }

    fn popup_header_gap(&self) -> f32 {
        5.0 * self.popup_y_scale()
    }

    pub fn with_menu_first(mut self, first: usize) -> Self {
        self.menu_first = first.min(self.pin_count.saturating_sub(self.menu_visible()));
        self
    }

    fn menu_available_height(&self) -> f32 {
        (self.window[1]
            - self.height()
            - self.popup_header_height()
            - self.popup_header_gap()
            - 2.0 * self.popup_pad_y()
            - 9.0 * self.design_scale())
        .max(0.0)
    }

    fn menu_visible(&self) -> usize {
        let row_height = self.popup_base_row_height();
        let fits = (self.menu_available_height() / row_height.max(f32::EPSILON)) as usize;
        fits.max(1).min(self.pin_count)
    }

    fn menu_pins(&self) -> std::ops::Range<usize> {
        self.menu_first..self.menu_first + self.menu_visible()
    }

    fn popup_base_row_height(&self) -> f32 {
        (if self.pin_menu.is_some() { 36.0 } else { 32.0 }) * self.popup_y_scale()
    }

    fn popup_row_height(&self) -> f32 {
        self.popup_base_row_height()
            .min(self.menu_available_height())
    }

    /// The layout of the one row in the popup of pin `pin`, moved `dy` down.
    pub fn row(&self, pin: usize, dy: f32) -> SettingsLayout {
        let mut row = self.popup_row(pin, dy);
        let theme = pin_theme(&self.theme);
        if self.pin_menu.is_some() {
            let inset = (8.0 * self.design_scale()).min(row.width * 0.1);
            let icon_width = (23.0 * self.design_scale()).min(row.width);
            row.x += icon_width + inset;
            row.width = (row.width - icon_width - 2.0 * inset).max(0.0);
            SettingsLayout::pin_row(row, self.window[1], &theme, true)
        } else {
            SettingsLayout::pin_row(row, self.window[1], &theme, false)
        }
    }

    fn popup_row(&self, pin: usize, dy: f32) -> Rect {
        let popup = self.popup(pin);
        let pad = self.popup_pad();
        let height = self.popup_row_height();
        let slot = if self.pin_menu.is_some() {
            pin as f32 - self.menu_first as f32
        } else {
            0.0
        };
        Rect {
            x: popup.x + pad,
            y: popup.y
                + self.popup_pad_y()
                + self.popup_header_height()
                + self.popup_header_gap()
                + slot * height
                + dy,
            width: (popup.width - 2.0 * pad).max(0.0),
            height,
        }
    }

    fn inline_slider(&self, pin: usize) -> Option<SliderLayout> {
        self.has_inline(pin)
            .then(|| self.inline_slider_at(self.pins[pin]))
    }

    fn has_inline(&self, pin: usize) -> bool {
        self.inline.get(pin).copied().unwrap_or(false)
    }

    fn inline_slider_at(&self, rect: Rect) -> SliderLayout {
        let side = self.settings.width;
        let inset = 7.0 * self.bar_scale();
        SliderLayout::new(
            Rect {
                x: rect.x + side,
                width: rect.width - side - inset,
                ..rect
            },
            &pin_theme(&self.theme),
            self.bar_scale(),
        )
    }
}

/// What the toolbar asks the application to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolbarEvent {
    /// The press or release was the toolbar's, and nothing is asked.
    Absorbed,
    OpenSettings,
    Home,
    OpenNotifications,
    OpenPinMenu,
    EditPins,
    OpenPinSetting {
        row: usize,
    },
    OpenInline {
        pin: usize,
        x: f32,
        y: f32,
    },
    StepPin {
        pin: usize,
        increase: bool,
    },
    /// The pin at this position was clicked: the application shows its row with
    /// [`Toolbar::show_popup`].
    OpenPopup {
        pin: usize,
    },
    /// The popup went; the application commits what it changed.
    ClosePopup,
    /// The player's button was clicked: the application shows its popup with
    /// [`Toolbar::show_player`].
    OpenPlayer,
    /// The player's popup went.
    ClosePlayer,
    /// A press or drag in the player's popup.
    Player(PlayerAction),
    /// The popup's widget changed row `row` to `value`.
    Changed {
        row: usize,
        value: RowValue,
    },
}

/// The popup under a pin, with its row's widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupFrame {
    pub pin: u8,
    /// The settings screen's row index.
    pub row: u16,
    pub widget: RowWidget,
    pub since_ns: u64,
}

/// What the draw side needs; `Copy`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarFrame {
    pub visible: bool,
    pub bar_hover: bool,
    /// The glass fill's transparency and its backdrop blur, each 0 to 1.
    pub transparency: f32,
    pub blur: f32,
    pub shadow_strength: f32,
    /// How far a full-height panel (the notification centre) has come over the bar, 0 to 1:
    /// the bar's shadow and the Fade gradient's tail go with it.
    pub cover: f32,
    pub hover: Option<Target>,
    /// The pinned rows' indices on the settings screen, `pin_count` of them.
    pub pins: [u16; MAX_PINS],
    pub pin_count: u8,
    pub order: Option<ToolbarOrder>,
    pub pin_icons: [Option<icons::Icon>; MAX_PINS],
    pub pin_pulse: Option<(u16, u64)>,
    /// Dragged item, original grab point, and current pointer.
    pub drag: Option<(Target, [f32; 2], [f32; 2])>,
    pub thrown_pin: Option<ThrownPin>,
    pub editor_pin: Option<usize>,
    pub editor_choices: Option<[icons::Icon; 4]>,
    pub editor_variant: u8,
    pub editor_drag: Option<(Target, [f32; 2], bool)>,
    /// The miniature's bar width over the toolbar's.
    pub editor_factor: f32,
    pub pin_widgets: [Option<RowWidget>; MAX_PINS],
    pub pin_menu_since_ns: Option<u64>,
    pub pin_menu_first: usize,
    pub slider_pins: [bool; MAX_PINS],
    pub pin_menu_label_width: f32,
    pub pin_chip_widths: [f32; MAX_PINS],
    pub unread_notifications: u16,
    pub notification_badge: Option<NotificationBadgeFrame>,
    pub notifications_open: bool,
    pub popup: Option<PopupFrame>,
    /// The local time as minutes into the day, or [`NO_CLOCK`].
    pub clock: u16,
    /// How far the bar is in, 0 (above the window) ..= 1 (in place): it slides in with the
    /// main menu after the intro and out and in around the results (ADR-0178).
    pub slide: f32,
    /// `slide` follows a running screen transition (ADR-0126): drawn as it is, not eased
    /// again, and the bar fades with it.
    pub follows: bool,
    /// The music player's popup, when open.
    pub player: Option<PlayerFrame>,
    /// What plays.
    pub now_playing: NowPlayingFrame,
    /// The pill's button under the pointer: previous, play/pause, next, queue.
    pub pill_hover: Option<u8>,
    /// The pill's button held down.
    pub pill_pressed: Option<u8>,
    /// The plate of the chip or the pill is held down, not yet dragged (ADR-0233).
    pub player_pressed: bool,
    /// The queue button is on.
    pub queue_open: bool,
    /// Where the items stand (ADR-0235), and how far each still is from its place.
    pub positions: ToolbarPositions,
    pub item_shift: [f32; ITEM_COUNT],
    /// The grid's step in design units: its ticks show while an item is dragged.
    pub grid: Option<f32>,
}

impl Default for ToolbarFrame {
    fn default() -> ToolbarFrame {
        ToolbarFrame {
            visible: false,
            bar_hover: false,
            transparency: DEFAULT_TRANSPARENCY as f32,
            blur: DEFAULT_BLUR as f32,
            shadow_strength: 1.0,
            cover: 0.0,
            hover: None,
            pins: [0; MAX_PINS],
            pin_count: 0,
            order: None,
            pin_icons: [None; MAX_PINS],
            pin_pulse: None,
            drag: None,
            thrown_pin: None,
            editor_pin: None,
            editor_choices: None,
            editor_variant: 0,
            editor_drag: None,
            editor_factor: 1.0,
            pin_widgets: [None; MAX_PINS],
            pin_menu_since_ns: None,
            pin_menu_first: 0,
            slider_pins: [false; MAX_PINS],
            pin_menu_label_width: DEFAULT_PIN_MENU_LABEL_WIDTH,
            pin_chip_widths: [-1.0; MAX_PINS],
            unread_notifications: 0,
            notification_badge: None,
            notifications_open: false,
            popup: None,
            clock: NO_CLOCK,
            slide: 1.0,
            follows: false,
            player: None,
            now_playing: NowPlayingFrame::default(),
            pill_hover: None,
            pill_pressed: None,
            player_pressed: false,
            queue_open: false,
            positions: ToolbarPositions::default(),
            item_shift: [0.0; ITEM_COUNT],
            grid: None,
        }
    }
}

impl ToolbarFrame {
    /// Hidden share of the bar's height and opacity during the screen transition.
    pub fn slide_pose(&self) -> (f32, f32) {
        let slide = self.slide.clamp(0.0, 1.0);
        if self.follows {
            (1.0 - slide, slide)
        } else {
            (1.0 - ease_out_quint(slide), 1.0)
        }
    }
}

/// How far the bar is in, easing towards shown or hidden over the theme's
/// `toolbar_slide_ms` (ADR-0178). The value is linear progress, 0 hidden ..= 1 in place;
/// the draw side eases it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    from: f32,
    to: f32,
    since_ns: u64,
    now: f32,
}

/// The start of a [`Slide`] after [`Slide::follow`]: the slide's own run starts at the next
/// update.
const FOLLOWED: u64 = u64::MAX;

impl Default for Slide {
    /// Out of sight.
    fn default() -> Slide {
        Slide {
            from: 0.0,
            to: 0.0,
            since_ns: 0,
            now: 0.0,
        }
    }
}

impl Slide {
    /// Takes `value` from a running screen transition, which drives the bar; `shown` is
    /// where the bar is headed, so that it carries on from there once the transition ends.
    pub fn follow(&mut self, value: f32, shown: bool) -> f32 {
        self.from = value;
        self.to = if shown { 1.0 } else { 0.0 };
        // The rest of the way starts at the next update, not at time 0: otherwise the bar
        // jumped to its end as soon as the transition was over.
        self.since_ns = FOLLOWED;
        self.now = value;
        value
    }

    pub fn value(&self) -> f32 {
        self.now
    }

    pub fn hidden_share(&self) -> f32 {
        1.0 - ease_out_quint(self.now.clamp(0.0, 1.0))
    }

    /// Moves towards `shown` at `now_ns`; a change of direction turns from where it is.
    /// Returns how far in the bar is.
    pub fn update(&mut self, shown: bool, now_ns: u64, theme: &Theme) -> f32 {
        let to = if shown { 1.0 } else { 0.0 };
        if to != self.to || self.since_ns == FOLLOWED {
            self.from = self.now;
            self.to = to;
            self.since_ns = now_ns;
        }
        let ms = (f64::from(theme.toolbar_slide_ms.max(0.0)) * 1e6) as u64;
        let t = if theme.animations == Animations::Off {
            1.0
        } else {
            progress(self.since_ns, now_ns, ms)
        };
        self.now = self.from + (self.to - self.from) * t;
        self.now
    }
}

/// The toolbar on the update thread.
#[derive(Clone, Copy, Debug)]
struct PinMenu {
    first: usize,
    widgets: [Option<RowWidget>; MAX_PINS],
    active: Option<usize>,
    since_ns: u64,
}

#[derive(Clone, Debug)]
pub struct Toolbar {
    pins: [u16; MAX_PINS],
    pin_count: usize,
    hover: Option<Target>,
    bar_hover: bool,
    popup: Option<PopupFrame>,
    pin_menu: Option<PinMenu>,
    pin_menu_label_width: f32,
    slider_pins: [bool; MAX_PINS],
    player: Option<PlayerOpen>,
    /// The queue button is on (ADR-0232).
    queue_open: bool,
    /// The queue panel's state (ADR-0232).
    panel: PanelState,
    /// The pill's button under the pointer: previous, play/pause, next, queue.
    pill_hover: Option<u8>,
    /// The pill's button held down.
    pill_pressed: Option<u8>,
    /// A press on the pill's plate: a click opens the popup, a drag moves the pill.
    pill_grab: Option<PillGrab>,
    /// The plate of the chip or the pill is held down.
    plate_down: bool,
}

/// How far the pointer moves with the button down before a press on the pill is no click
/// (the pill moves with Ctrl held only, ADR-0235).
const PILL_DRAG_THRESHOLD: f32 = 5.0;

/// A press on the pill outside its buttons (ADR-0233).
#[derive(Clone, Copy, Debug, PartialEq)]
struct PillGrab {
    start: [f32; 2],
    moved: bool,
}

impl Default for Toolbar {
    fn default() -> Toolbar {
        Toolbar::new()
    }
}

impl Toolbar {
    pub fn new() -> Toolbar {
        Toolbar {
            pins: [0; MAX_PINS],
            pin_count: 0,
            hover: None,
            bar_hover: false,
            popup: None,
            pin_menu: None,
            pin_menu_label_width: DEFAULT_PIN_MENU_LABEL_WIDTH,
            slider_pins: [false; MAX_PINS],
            player: None,
            queue_open: false,
            panel: PanelState::default(),
            pill_hover: None,
            pill_pressed: None,
            pill_grab: None,
            plate_down: false,
        }
    }

    /// The pinned rows' indices on the settings screen.
    pub fn pins(&self) -> &[u16] {
        &self.pins[..self.pin_count]
    }

    /// Sets the pinned rows, the first [`MAX_PINS`] of them. A popup of a pin that is no
    /// longer the same row goes; returns whether one did.
    pub fn set_pins(&mut self, rows: &[u16]) -> bool {
        let count = rows.len().min(MAX_PINS);
        let changed = self.pins() != &rows[..count];
        let menu_stale = self.pin_menu.is_some() && changed;
        self.pins[..count].copy_from_slice(&rows[..count]);
        self.pin_count = count;
        self.hover = None;
        let stale = self
            .popup
            .is_some_and(|p| self.pins().get(usize::from(p.pin)) != Some(&p.row));
        if stale || menu_stale {
            self.close_popup();
        }
        stale || menu_stale
    }

    /// The row whose popup is open.
    pub fn popup_row(&self) -> Option<usize> {
        self.popup.map(|p| usize::from(p.row))
    }

    pub fn popup_open(&self) -> bool {
        self.popup.is_some() || self.pin_menu.is_some()
    }

    /// The part of the bar under the pointer.
    pub fn hover(&self) -> Option<Target> {
        self.hover
    }

    /// Confirmed popovers and a slider in use keep an auto-hidden toolbar open.
    pub fn holds_auto_hide(&self, layout: &ToolbarLayout) -> bool {
        self.pin_menu.is_some()
            || self.player_open()
            || self.pill_grab.is_some_and(|grab| grab.moved)
            || self.popup.is_some_and(|popup| {
                !layout.has_inline(usize::from(popup.pin))
                    || matches!(popup.widget, RowWidget::Slider(slider)
                        if slider.is_dragging() || slider.is_editing())
            })
    }

    pub fn pin_menu_open(&self) -> bool {
        self.pin_menu.is_some()
    }

    pub fn pin_menu_first(&self) -> usize {
        self.pin_menu.map_or(0, |menu| menu.first)
    }

    pub fn slider_pins(&self) -> [bool; MAX_PINS] {
        self.slider_pins
    }

    pub fn menu_label_width(&self) -> f32 {
        self.pin_menu_label_width
    }

    pub fn set_menu_label_width(&mut self, width: f32) {
        self.pin_menu_label_width = width;
    }

    pub fn set_slider_pins(&mut self, sliders: [bool; MAX_PINS]) {
        self.slider_pins = sliders;
    }

    pub fn show_pin_menu(&mut self, widgets: [Option<RowWidget>; MAX_PINS], now_ns: u64) {
        self.pin_menu = Some(PinMenu {
            widgets,
            active: None,
            first: 0,
            since_ns: now_ns,
        });
    }

    /// Opens the popup of pin `pin` with the widget of its row.
    pub fn show_popup(&mut self, pin: usize, widget: RowWidget, now_ns: u64) {
        if let Some(row) = self.pins().get(pin).copied() {
            self.popup = Some(PopupFrame {
                pin: pin as u8,
                row,
                widget,
                since_ns: now_ns,
            });
        }
    }

    /// Updates open controls from the live settings while preserving their input state.
    pub fn update_pin_widgets(
        &mut self,
        widgets: [Option<RowWidget>; MAX_PINS],
        now_ns: u64,
        theme: &Theme,
    ) {
        if let Some(menu) = &mut self.pin_menu {
            for (current, next) in menu.widgets.iter_mut().zip(widgets) {
                if let (Some(current), Some(next)) = (current.as_mut(), next) {
                    update_pin_widget(current, next, now_ns, theme);
                } else {
                    *current = next;
                }
            }
        }
        if let Some(popup) = &mut self.popup
            && let Some(next) = widgets[usize::from(popup.pin)]
        {
            update_pin_widget(&mut popup.widget, next, now_ns, theme);
        }
    }

    /// Closes the popup, if open.
    pub fn close_popup(&mut self) {
        self.popup = None;
        self.pin_menu = None;
    }

    /// The popup's widget, for the application to refresh.
    pub fn popup_widget_mut(&mut self) -> Option<&mut RowWidget> {
        self.popup.as_mut().map(|p| &mut p.widget)
    }

    fn layout(&self, layout: &ToolbarLayout) -> Option<(PopupFrame, SettingsLayout)> {
        self.popup.map(|p| (p, layout.row(usize::from(p.pin), 0.0)))
    }

    /// Whether the point is on the popup, including its open dropdown list.
    fn on_popup(&self, x: f32, y: f32, layout: &ToolbarLayout) -> bool {
        let Some((popup, row)) = self.layout(layout) else {
            return self.pin_menu.is_some_and(|menu| {
                layout.popup(0).contains(x, y)
                    || menu.active.is_some_and(|pin| {
                        matches!(menu.widgets[pin], Some(RowWidget::Dropdown(d)) if d.is_open()
                        && layout.row(pin, 0.0).dropdown_at(0, d.count()).list().contains(x, y))
                    })
            });
        };
        let pin = usize::from(popup.pin);
        if layout.has_inline(pin) {
            return layout.pins[pin].contains(x, y);
        }
        if layout.popup(usize::from(popup.pin)).contains(x, y) {
            return true;
        }
        matches!(popup.widget, RowWidget::Dropdown(d) if d.is_open()
            && row.dropdown_at(0, d.count()).list().contains(x, y))
    }

    /// Follows the pointer at `x`, `y`: the hover, and a slider's drag or a dropdown's
    /// highlight in the popup.
    pub fn pointer(&mut self, x: f32, y: f32, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        self.hover = layout.target_at(x, y);
        self.bar_hover = layout.bar.contains(x, y);
        // A bar that went away (the pointer is parked off-window) or a player that is no
        // longer the pill ends the grab.
        if !layout.is_pill() || x < 0.0 || y < 0.0 {
            self.pill_grab = None;
        }
        if let Some(grab) = &mut self.pill_grab {
            grab.moved |=
                (x - grab.start[0]).abs().max((y - grab.start[1]).abs()) >= PILL_DRAG_THRESHOLD;
        }
        if let Some(event) = self.player_pointer(x, y, layout) {
            return Some(event);
        }
        if let Some(popup) = self.popup
            && layout.has_inline(usize::from(popup.pin))
            && matches!(popup.widget, RowWidget::Slider(slider) if !slider.is_dragging() && !slider.is_editing())
            && self.hover != Some(Target::Pin(usize::from(popup.pin)))
        {
            return Some(ToolbarEvent::ClosePopup);
        }
        self.route(SettingsInput::PointerMove { x, y }, layout)
    }

    fn route(&mut self, input: SettingsInput, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        if let Some(menu) = &mut self.pin_menu {
            if let SettingsInput::PointerPress { x, y } = input {
                let over_dropdown = menu.active.is_some_and(|pin| {
                    matches!(menu.widgets[pin], Some(RowWidget::Dropdown(d)) if d.is_open()
                        && layout.row(pin, 0.0).dropdown_at(0, d.count()).list().contains(x, y))
                });
                if !over_dropdown {
                    let next = layout
                        .menu_pins()
                        .find(|&pin| layout.popup_row(pin, 0.0).contains(x, y));
                    if menu.active != next {
                        if let Some(pin) = menu.active
                            && let Some(widget) = &mut menu.widgets[pin]
                        {
                            route_value(widget, SettingsInput::Back, &layout.row(pin, 0.0), 0);
                        }
                        menu.active = next;
                    }
                }
            }
            let pin = menu.active?;
            let widget = menu.widgets[pin].as_mut()?;
            if matches!(widget, RowWidget::Nav)
                && matches!(
                    input,
                    SettingsInput::PointerPress { .. } | SettingsInput::Activate
                )
            {
                return Some(ToolbarEvent::OpenPinSetting {
                    row: usize::from(self.pins[pin]),
                });
            }
            let value = route_value(widget, input, &layout.row(pin, 0.0), 0)?;
            return Some(ToolbarEvent::Changed {
                row: usize::from(self.pins[pin]),
                value,
            });
        }
        let popup = self.popup.as_mut()?;
        let pin = usize::from(popup.pin);
        if matches!(popup.widget, RowWidget::Nav)
            && matches!(
                input,
                SettingsInput::PointerPress { .. } | SettingsInput::Activate
            )
        {
            return Some(ToolbarEvent::OpenPinSetting {
                row: usize::from(popup.row),
            });
        }
        let value = if let (Some(layout), RowWidget::Slider(slider)) =
            (layout.inline_slider(pin), &mut popup.widget)
        {
            route_slider(slider, input, &layout, 0, 0)?
        } else {
            route_value(&mut popup.widget, input, &layout.row(pin, 0.0), 0)?
        };
        Some(ToolbarEvent::Changed {
            row: usize::from(popup.row),
            value,
        })
    }

    /// Whether the popup's slider is being typed into (ADR-0173).
    pub fn is_editing(&self) -> bool {
        self.is_renaming()
            || matches!(self.active_widget(), Some(RowWidget::Slider(s)) if s.is_editing())
    }

    fn active_widget(&self) -> Option<&RowWidget> {
        self.popup.as_ref().map(|p| &p.widget).or_else(|| {
            let menu = self.pin_menu.as_ref()?;
            menu.widgets[menu.active?].as_ref()
        })
    }

    /// A key for the popup's slider: Enter starts typing its value or commits it, typed
    /// characters, Backspace and Ctrl+Backspace (`Type`, `Erase`, `EraseWord`) edit it while
    /// typing; Left and Right step the slider by its step, as in the settings. `None` when
    /// the toolbar does not take the key; a taken key that changed nothing is
    /// [`ToolbarEvent::Absorbed`].
    pub fn key(&mut self, input: SettingsInput, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        if self.is_renaming() {
            return match input {
                SettingsInput::Type(c) => self.panel_type(c).then_some(ToolbarEvent::Absorbed),
                SettingsInput::Erase => self.panel_erase(false).then_some(ToolbarEvent::Absorbed),
                SettingsInput::EraseWord => {
                    self.panel_erase(true).then_some(ToolbarEvent::Absorbed)
                }
                SettingsInput::Edit(key) => self.panel_edit(key).then_some(ToolbarEvent::Absorbed),
                SettingsInput::Activate => self.panel_commit(),
                _ => Some(ToolbarEvent::Absorbed),
            };
        }
        let slider = matches!(self.active_widget(), Some(RowWidget::Slider(_)));
        let dropdown = matches!(self.active_widget(), Some(RowWidget::Dropdown(d)) if d.is_open());
        let taken = match input {
            SettingsInput::Activate => slider || dropdown,
            SettingsInput::Up | SettingsInput::Down => dropdown || self.is_editing(),
            SettingsInput::Left | SettingsInput::Right => slider && !self.is_editing(),
            SettingsInput::Type(_) | SettingsInput::Erase | SettingsInput::EraseWord => {
                self.is_editing()
            }
            _ => false,
        };
        taken.then(|| self.route(input, layout).unwrap_or(ToolbarEvent::Absorbed))
    }

    /// A press of the primary button at `x`, `y`: `None` when it is not the toolbar's.
    /// With a popup open every press is: inside it goes to the widget, outside closes it. A
    /// press outside ends the typing of a value first; when that changed the value it is
    /// all the press does.
    pub fn press(&mut self, x: f32, y: f32, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        let event = self.press_at(x, y, layout);
        // The plate of the chip or the pill is held down until the button is released.
        self.plate_down = layout.target_at(x, y) == Some(Target::Player)
            && matches!(
                event,
                Some(
                    ToolbarEvent::OpenPlayer
                        | ToolbarEvent::ClosePlayer
                        | ToolbarEvent::Absorbed
                        | ToolbarEvent::ClosePopup
                )
            );
        event
    }

    fn press_at(&mut self, x: f32, y: f32, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        if self.is_editing()
            && !self.on_popup(x, y, layout)
            && let Some(event) = self.route(SettingsInput::Activate, layout)
        {
            return Some(event);
        }
        if let Some(event) = self.pill_press(x, y, layout) {
            return Some(event);
        }
        let target = layout.target_at(x, y);
        // A press on the pill's plate waits for the release: a click opens the popup; a
        // drag does nothing (the pill moves with Ctrl, ADR-0235).
        if self.player.is_none() && layout.is_pill() && target == Some(Target::Player) {
            self.pill_grab = Some(PillGrab {
                start: [x, y],
                moved: false,
            });
            if self.popup_open() {
                self.close_popup();
                return Some(ToolbarEvent::ClosePopup);
            }
            return Some(ToolbarEvent::Absorbed);
        }
        if self.player.is_some() {
            return Some(
                self.player_press(x, y, layout)
                    .unwrap_or_else(|| self.player_outside(target)),
            );
        }
        if self.popup_open() {
            if self.pin_menu.is_some() && layout.pin_editor_button(0.0).contains(x, y) {
                return Some(ToolbarEvent::EditPins);
            }
            if self.on_popup(x, y, layout) {
                return Some(
                    self.route(SettingsInput::PointerPress { x, y }, layout)
                        .unwrap_or(ToolbarEvent::Absorbed),
                );
            }
            let open = self.popup.map(|p| usize::from(p.pin));
            self.close_popup();
            return Some(match target {
                // The pin of the open popup closes it; another one opens its own.
                Some(Target::Pin(pin)) if Some(pin) != open && layout.has_inline(pin) => {
                    ToolbarEvent::OpenInline { pin, x, y }
                }
                Some(Target::Pin(pin)) if Some(pin) != open => ToolbarEvent::OpenPopup { pin },
                Some(Target::Settings) => ToolbarEvent::OpenSettings,
                Some(Target::Home) => ToolbarEvent::Home,
                Some(Target::Player) => ToolbarEvent::OpenPlayer,
                Some(Target::Notifications) => ToolbarEvent::OpenNotifications,
                _ => ToolbarEvent::ClosePopup,
            });
        }
        match target {
            Some(Target::Settings) => Some(ToolbarEvent::OpenSettings),
            Some(Target::Home) => Some(ToolbarEvent::Home),
            Some(Target::Notifications) => Some(ToolbarEvent::OpenNotifications),
            Some(Target::PinMenu) => Some(ToolbarEvent::OpenPinMenu),
            Some(Target::Pin(pin)) if layout.has_inline(pin) => {
                Some(ToolbarEvent::OpenInline { pin, x, y })
            }
            Some(Target::Pin(pin)) => Some(ToolbarEvent::OpenPopup { pin }),
            Some(Target::Player) => Some(ToolbarEvent::OpenPlayer),
            // The bar takes the press: nothing under it is clicked through.
            Some(Target::Clock) => Some(ToolbarEvent::Absorbed),
            None if layout.bar.contains(x, y) => Some(ToolbarEvent::Absorbed),
            None => None,
        }
    }

    /// The primary button released: ends a slider's drag.
    pub fn release(&mut self, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        let grab = self.pill_grab.take();
        self.plate_down = false;
        let event = self.player_release(layout);
        self.route(SettingsInput::PointerRelease, layout);
        match grab {
            Some(grab) if grab.moved => None,
            Some(_) => Some(ToolbarEvent::OpenPlayer),
            None => event,
        }
    }

    /// The wheel over an open dropdown list of the popup: whether it took it.
    pub fn scroll(&mut self, lines: f32, x: f32, y: f32, layout: &ToolbarLayout) -> bool {
        if self.panel_scroll(lines, x, y, layout) {
            return true;
        }
        if !self.on_popup(x, y, layout) {
            return false;
        }
        if let Some(menu) = &mut self.pin_menu {
            let open_dropdown = menu.active.is_some_and(|pin| match &menu.widgets[pin] {
                Some(RowWidget::Dropdown(d)) => d.is_open(),
                // The wheel steps a value being typed instead of the menu's rows.
                Some(RowWidget::Slider(s)) => s.is_editing(),
                _ => false,
            });
            if !open_dropdown && lines != 0.0 {
                let max = self.pin_count.saturating_sub(layout.menu_visible());
                let step = (lines.abs().ceil() as usize).min(MAX_PINS);
                menu.first = if lines > 0.0 {
                    (layout.menu_first + step).min(max)
                } else {
                    layout.menu_first.saturating_sub(step)
                };
                menu.active = None;
                return true;
            }
        }
        self.route(SettingsInput::Scroll { lines }, layout);
        true
    }

    /// Escape: closes an open dropdown list, else the popup. `None` without a popup.
    pub fn back(&mut self, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        if self.player.is_some() && self.panel_back() {
            return Some(ToolbarEvent::Absorbed);
        }
        if self.player.take().is_some() {
            return Some(ToolbarEvent::ClosePlayer);
        }
        if let Some(menu) = &mut self.pin_menu {
            if let Some(pin) = menu.active
                && let Some(widget) = &mut menu.widgets[pin]
            {
                match widget {
                    RowWidget::Slider(s) if s.is_editing() => {
                        s.cancel_edit();
                        return Some(ToolbarEvent::Absorbed);
                    }
                    RowWidget::Dropdown(d) if d.is_open() => {
                        route_value(widget, SettingsInput::Back, &layout.row(pin, 0.0), 0);
                        return Some(ToolbarEvent::Absorbed);
                    }
                    _ => {}
                }
            }
            self.close_popup();
            return Some(ToolbarEvent::ClosePopup);
        }
        let popup = self.popup.as_mut()?;
        if let RowWidget::Slider(slider) = &mut popup.widget
            && slider.is_editing()
        {
            // Escape drops the typed value first.
            slider.cancel_edit();
            return Some(ToolbarEvent::Absorbed);
        }
        if let RowWidget::Dropdown(d) = &popup.widget
            && d.is_open()
        {
            let row = layout.row(usize::from(popup.pin), 0.0);
            route_value(&mut popup.widget, SettingsInput::Back, &row, 0);
            return Some(ToolbarEvent::Absorbed);
        }
        self.popup = None;
        Some(ToolbarEvent::ClosePopup)
    }

    /// The frame to draw, with the local time as minutes into the day.
    pub fn frame(&self, visible: bool, clock: u16) -> ToolbarFrame {
        ToolbarFrame {
            visible,
            bar_hover: self.bar_hover,
            hover: self.hover,
            pins: self.pins,
            pin_count: self.pin_count as u8,
            pin_widgets: self.pin_menu.map_or([None; MAX_PINS], |menu| menu.widgets),
            pin_menu_since_ns: self.pin_menu.map(|menu| menu.since_ns),
            pin_menu_first: self.pin_menu_first(),
            slider_pins: self.slider_pins,
            pin_menu_label_width: self.pin_menu_label_width,
            popup: self.popup,
            clock,
            player: self.player_frame(),
            pill_hover: self.pill_hover,
            pill_pressed: self.pill_pressed,
            player_pressed: self.plate_down && !self.pill_grab.is_some_and(|grab| grab.moved),
            queue_open: self.queue_open,
            ..ToolbarFrame::default()
        }
    }
}

/// The toolbar's own texts, already localised.
#[derive(Clone, Debug, Default)]
pub struct ToolbarLabels {
    pub settings: String,
    pub home: String,
    /// The player's button tooltip.
    pub player: String,
    /// The player's popup when nothing plays.
    pub nothing_playing: String,
    pub pinned: String,
    pub edit_pins: String,
    pub notifications: String,
    /// The player's source label for the menu music.
    pub source_menu: String,
    pub value_on: String,
    pub value_off: String,
    /// The queue and playlists panel's texts (ADR-0232).
    pub panel: PanelLabels,
}

/// The toolbar on the draw thread.
pub struct ToolbarView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    settings: Line,
    home: Line,
    player_tip: Line,
    pinned_tip: Line,
    pinned_heading: Line,
    edit_pins: Line,
    notifications_tip: Line,
    toggle_values: [Line; 2],
    notification_count: Line,
    count_seen: u16,
    player: PlayerView,
    clock: Line,
    clock_seen: u16,
    shadow_hover: Towards,
    /// How much of each pin's plate the Fade style shows: the plate comes with the pointer.
    pin_lit: [Towards; MAX_PINS],
    tip: TipMotion,
    pin_motion: PinMotion,
    style_motion: StyleMotion,
    pin_list_row: Option<u16>,
    width: f32,
    /// All the digits, so their glyphs are asked for up front.
    warm: Line,
}

#[derive(Clone, Copy, Default)]
struct TipMotion {
    target: Option<Target>,
    fade: Towards,
}

impl TipMotion {
    fn update(
        &mut self,
        next: Option<Target>,
        now_ns: u64,
        duration: u64,
    ) -> Option<(Target, f32)> {
        if next.is_some() && self.target != next {
            self.target = next;
            self.fade = Towards::rest(0.0, now_ns);
        }
        let opacity = if next.is_some() { 1.0 } else { 0.0 };
        self.fade.aim(opacity, now_ns, duration, ease_out_cubic);
        let shown = self.fade.at(now_ns, duration, ease_out_cubic);
        if shown <= 0.0 {
            if next.is_none() {
                self.target = None;
            }
            return None;
        }
        Some((self.target?, shown))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PinSurface {
    Menu,
    Card(u16),
}

#[derive(Clone, Copy, Default)]
struct PinMotion {
    frame: Option<(PinSurface, ToolbarLayout, ToolbarFrame)>,
    /// The toolbar's one popup motion (ADR-0233).
    motion: crate::popup_motion::PopupMotion,
}

impl PinMotion {
    /// Steps the popup to `now_ns`; the eased 0 to 1 it is drawn at.
    fn update(
        &mut self,
        next: Option<PinSurface>,
        layout: ToolbarLayout,
        frame: &ToolbarFrame,
        now_ns: u64,
        theme: &Theme,
    ) -> f32 {
        if let Some(surface) = next {
            if self.frame.is_none_or(|(old, _, _)| old != surface) {
                self.motion.restart();
            }
            self.frame = Some((surface, layout, *frame));
        }
        let shown = self.motion.update(next.is_some(), now_ns, theme);
        if next.is_none() && self.motion.level() <= 0.0 {
            self.frame = None;
        }
        shown
    }
}

impl std::fmt::Debug for ToolbarView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarView").finish_non_exhaustive()
    }
}

impl ToolbarView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: &ToolbarLabels) -> ToolbarView {
        let mut clock = Line::new("");
        clock.text.reserve(8);
        let mut view = ToolbarView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 0.0,
            settings: Line::new(&labels.settings),
            home: Line::new(&labels.home),
            player_tip: Line::new(&labels.player),
            pinned_tip: Line::new(&labels.pinned),
            pinned_heading: Line::new(&labels.pinned),
            edit_pins: Line::new(&labels.edit_pins),
            notifications_tip: Line::new(&labels.notifications),
            toggle_values: [Line::new(&labels.value_off), Line::new(&labels.value_on)],
            notification_count: {
                let mut line = Line::new("999+");
                line.text.clear();
                line
            },
            count_seen: u16::MAX,
            player: {
                let mut player = PlayerView::new(&labels.nothing_playing, &labels.panel, theme);
                player.source_menu = labels.source_menu.clone();
                player
            },
            clock,
            clock_seen: NO_CLOCK,
            shadow_hover: Towards::default(),
            pin_lit: [Towards::default(); MAX_PINS],
            tip: TipMotion::default(),
            pin_motion: PinMotion::default(),
            style_motion: StyleMotion::default(),
            pin_list_row: None,
            width: f32::INFINITY,
            warm: Line::new("0123456789:+"),
            theme,
        };
        view.lay_out(1.0, f32::INFINITY);
        view
    }

    pub fn carry_motion(&mut self, old: &Self) {
        self.shadow_hover = old.shadow_hover;
        self.pin_lit = old.pin_lit;
        self.tip = old.tip;
        self.pin_motion = old.pin_motion;
        self.style_motion = old.style_motion;
        self.pin_list_row = old.pin_list_row;
    }

    /// Takes another interface scale (ADR-0230); the texts are laid out again at the next
    /// `push`, which sees the scale changed. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// Lays the texts out for a `width` × `height` window ahead of the first showing there.
    /// Allocates: call it off the hot paths.
    pub fn lay_out_for(&mut self, width: f32, height: f32) {
        let scale = ToolbarLayout::new(width, height, &self.theme, 0).scale;
        if scale != self.scale || width != self.width {
            self.lay_out(scale, width);
        }
    }

    /// How many glyphs of its texts are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        [
            &self.settings,
            &self.home,
            &self.player_tip,
            &self.pinned_tip,
            &self.pinned_heading,
            &self.edit_pins,
            &self.notifications_tip,
            &self.clock,
            &self.warm,
            &self.notification_count,
        ]
        .into_iter()
        .chain(&self.toggle_values)
        .chain(self.player.lines())
        .flat_map(|l| l.layout.glyphs())
        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
        .count()
    }

    fn lay_out(&mut self, scale: f32, width: f32) {
        self.scale = scale;
        self.width = width;
        self.count_seen = u16::MAX;
        let text = self.theme.widget_text_size * scale;
        // Toolbar buttons are Bold (ADR-0174).
        let bold = self.theme.heading_face(text);
        let tip_room = width - 2.0 * self.theme.widget_pad * scale;
        for line in [
            &mut self.settings,
            &mut self.home,
            &mut self.player_tip,
            &mut self.notifications_tip,
        ] {
            self.type_setter.lay_out_wrapped(line, bold, tip_room);
        }
        let design = scale * PIN_DESIGN_UNIT;
        let bar = design * bar_height_ratio(&self.theme);
        self.type_setter.lay_out_face(
            &mut self.pinned_tip,
            self.theme.semibold_face(pins::MENU * bar),
        );
        self.type_setter.lay_out_face(
            &mut self.pinned_heading,
            self.theme.semibold_face(pins::MENU * design),
        );
        self.type_setter.lay_out_face(
            &mut self.edit_pins,
            self.theme.semibold_face(pins::MENU * design),
        );
        let chip = self.theme.semibold_face(pins::CHIP * bar);
        for line in &mut self.toggle_values {
            self.type_setter.lay_out_face(line, chip);
        }
        self.player
            .lay_out(&mut self.type_setter, &self.theme, scale);
        self.lay_out_clock();
        self.type_setter
            .lay_out(&mut self.warm, self.theme.toolbar_clock_size * scale);
    }

    fn lay_out_clock(&mut self) {
        self.type_setter.lay_out(
            &mut self.clock,
            self.theme.toolbar_clock_size * self.scale * bar_height_ratio(&self.theme),
        );
    }

    fn count_line(&mut self, count: u16) -> &Line {
        let line = &mut self.notification_count;
        if self.count_seen != count {
            self.count_seen = count;
            line.text.clear();
            if count > 99 {
                line.text.push_str("99+");
            } else {
                let _ = write!(line.text, "{count}");
            }
            self.type_setter.lay_out_face(
                line,
                self.theme
                    .note_face(self.scale * bar_height_ratio(&self.theme)),
            );
        }
        line
    }

    #[cfg(test)]
    fn push_fill(
        &mut self,
        shapes: &mut ShapeBatch,
        layout: &ToolbarLayout,
        frame: &ToolbarFrame,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        self.draw_fill(
            shapes,
            layout.scale,
            Fill::new(layout, frame),
            frame,
            now_ns,
            white,
        );
    }

    fn draw_fill(
        &mut self,
        shapes: &mut ShapeBatch,
        scale: f32,
        look: Fill,
        frame: &ToolbarFrame,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let bar = look.rect;
        let shape = Shape {
            radius: look.radius,
            ..Shape::new(
                white.texture,
                white.uv,
                [bar.x, bar.y],
                [bar.width, bar.height],
                look.top,
            )
        };
        let hover = self.shadow_progress(frame.bar_hover, now_ns);
        let shadow_theme = Theme {
            shadow: (theme.shadow * frame.shadow_strength * (1.0 - frame.cover)).clamp(0.0, 2.0),
            shadow_radius: theme.shadow_radius * (1.0 + 0.90 * hover),
            shadow_alpha: theme.shadow_alpha * (1.0 + 0.55 * hover),
            ..theme
        };
        push_shadow(
            shapes,
            &shape,
            &shadow_theme,
            scale,
            look.idle_shadow + (look.hover_shadow - look.idle_shadow) * hover,
        );
        shapes.push_shape(&Shape {
            gradient: (look.top != look.bottom).then_some(Gradient::Vertical(look.bottom)),
            ..shape
        });
        let tail = look.tail * (1.0 - frame.cover.clamp(0.0, 1.0));
        if tail >= 0.5 {
            // The Fade style's gradient goes on below the bar until nothing is left.
            shapes.push_shape(&Shape {
                gradient: Some(Gradient::Vertical(Color {
                    a: 0.0,
                    ..look.bottom
                })),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [bar.x, bar.y + bar.height],
                    [bar.width, tail],
                    look.bottom,
                )
            });
        }
        if look.glass > 0.0 {
            let height = scale.min(bar.height);
            shapes.push_shape(&Shape::new(
                white.texture,
                white.uv,
                [bar.x, bar.y + bar.height - height],
                [bar.width, height],
                faded(theme.text, 0.17 * look.glass),
            ));
        }
    }

    /// The glass share used by the background pass, before the bar itself is drawn.
    pub fn glass_mix(&self, now_ns: u64) -> f32 {
        self.style_motion.glass(&self.theme, now_ns)
    }

    fn shadow_progress(&mut self, hovered: bool, now_ns: u64) -> f32 {
        let target = if hovered { 1.0 } else { 0.0 };
        let duration = if self.theme.animations == Animations::Off {
            0
        } else {
            Theme::ns(self.theme.control_slide_ms)
        };
        self.shadow_hover
            .aim(target, now_ns, duration, ease_out_cubic);
        self.shadow_hover.at(now_ns, duration, ease_out_cubic)
    }

    /// Draws the toolbar of `frame` on a `width` × `height` window at `now_ns`; the pinned
    /// rows' names and the popup's row come from `rows`. Returns where the tooltip's shapes
    /// and texts begin when there is one: the caller draws them on a layer of their own,
    /// over the rest. Does not allocate once laid out at the window's scale.
    ///
    /// The bar slides in from above as `frame.slide` goes from 0 to 1 (ADR-0178); `words`
    /// and `art` (the playing beatmap's thumbnails and background, when ready) are for the player's
    /// popup.
    ///
    /// Returns where a layer of its own begins, when something has to cover the text below
    /// it: a list of a pinned setting, or the player's menu and tooltips (ADR-0234).
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        frame: &ToolbarFrame,
        words: &NowPlayingText,
        art: &PlayerArt,
        width: f32,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) -> Option<(u32, u32)> {
        self.player.clear_layer();
        let split = self.push_body(
            shapes, text, glyphs, rows, frame, words, art, width, height, now_ns, white,
        );
        self.player.layer().or(split)
    }

    #[allow(clippy::too_many_arguments)]
    fn push_body(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        frame: &ToolbarFrame,
        words: &NowPlayingText,
        art: &PlayerArt,
        width: f32,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) -> Option<(u32, u32)> {
        if !frame.visible || frame.slide <= 0.0 {
            self.tip = TipMotion::default();
            self.style_motion.clear();
            return None;
        }
        let first = (shapes.len(), text.len());
        let tip = self.push_bar(
            shapes, text, glyphs, rows, frame, words, art, width, height, now_ns, white,
        );
        let (away, fade) = frame.slide_pose();
        if away > 0.0 || fade < 1.0 {
            let dy = -away * ToolbarLayout::new(width, height, &self.theme, 0).height();
            let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, dy]);
            let tint = [1.0, 1.0, 1.0, fade];
            shapes.transform_from(first.0, &map, tint);
            text.transform_from(first.1, &map, tint);
        }
        tip
    }

    /// Draws an unpinned item above the panel, even if it was released past its clip.
    #[allow(clippy::too_many_arguments)]
    pub fn push_thrown_pin(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        pin: ThrownPin,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = &self.theme;
        if !pin.is_visible(theme, now_ns) {
            return;
        }
        let first = (shapes.len(), text.len());
        let scale = theme.scale(height);
        let design = scale * PIN_DESIGN_UNIT * bar_height_ratio(theme);
        let compact = pin_theme(theme);
        let rect = pin.rect;
        let width = rect.width.min(theme.toolbar_height * scale);
        if let Some(widget) = pin.widget
            && theme.pinned_style == PinnedStyle::Chips
        {
            self.push_chip(
                shapes,
                text,
                glyphs,
                rows,
                usize::from(pin.row),
                &rect,
                width,
                &widget,
                pin.icon,
                false,
                false,
                1.0,
                white,
            );
        } else {
            let plate = pin_plate(rect, design);
            push_pin_plate(shapes, white, plate, &compact, design, false, false, 1.0);
            let slider = match pin.widget {
                Some(RowWidget::Slider(slider))
                    if theme.pinned_style == PinnedStyle::Slider
                        && rect.width > width + 60.0 * design =>
                {
                    Some(slider)
                }
                _ => None,
            };
            let icon = if slider.is_some() {
                Rect { width, ..rect }
            } else {
                rect
            };
            icons::push_icon(
                text,
                glyphs,
                &icon,
                theme.toolbar_icon_share,
                theme.text,
                pin.icon,
                theme,
            );
            if let Some(slider) = slider {
                let slider_rect = Rect {
                    x: rect.x + width,
                    width: rect.width - width - 7.0 * design,
                    ..rect
                };
                let layout = SliderLayout::new(slider_rect, &compact, design);
                rows.push_pin_slider(
                    shapes,
                    text,
                    glyphs,
                    usize::from(pin.row),
                    &slider,
                    &layout,
                    white,
                    now_ns,
                    &compact,
                );
            }
        }
        let (map, alpha) = pin.pose(theme, now_ns, scale);
        let tint = [1.0, 1.0, 1.0, alpha];
        shapes.transform_from(first.0, &map, tint);
        text.transform_from(first.1, &map, tint);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_bar(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        frame: &ToolbarFrame,
        words: &NowPlayingText,
        art: &PlayerArt,
        width: f32,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) -> Option<(u32, u32)> {
        let pins = usize::from(frame.pin_count).min(MAX_PINS);
        let order = frame.order.unwrap_or_else(|| ToolbarOrder::new([], pins));
        let layout = ToolbarLayout::with_pin_widths(
            width,
            height,
            &self.theme,
            pins,
            frame.slider_pins,
            frame.pin_menu_label_width,
            frame.pin_chip_widths,
            &order,
        )
        .with_menu_first(frame.pin_menu_first)
        .with_player_look(words.look)
        .with_player_text(words.widths)
        .with_player_subtitle(words.subtitle.max(self.player.sub_width()))
        .with_positions(frame.positions)
        .with_item_shift(frame.item_shift);
        if layout.scale != self.scale || width != self.width {
            self.lay_out(layout.scale, width);
        }
        if frame.clock != self.clock_seen {
            self.clock_seen = frame.clock;
            self.clock.text.clear();
            if frame.clock != NO_CLOCK {
                let _ = write!(
                    self.clock.text,
                    "{:02}:{:02}",
                    frame.clock / 60 % 24,
                    frame.clock % 60
                );
            }
            self.lay_out_clock();
        }
        let theme = self.theme;
        let style = self.style_motion.advance(layout, *frame, &order, now_ns);
        self.draw_fill(shapes, layout.scale, style.fill, frame, now_ns, white);
        if frame.drag.is_some()
            && let Some(step) = frame.grid
        {
            push_grid(shapes, white, &layout, step, &theme);
        }
        let popup_pin = frame.popup.map(|p| usize::from(p.pin));
        let pulse = frame.pin_pulse.and_then(|(row, since)| {
            let time = progress(since, now_ns, 1_000_000_000);
            (time < 1.0).then_some((row, 1.0 - ease_out_cubic(time)))
        });
        if let Some((old_layout, mut old_frame, alpha)) = style.old_pins {
            old_frame.popup = None;
            old_frame.pin_menu_since_ns = None;
            old_frame.hover = None;
            let order = old_frame
                .order
                .unwrap_or_else(|| ToolbarOrder::new([], usize::from(old_frame.pin_count)));
            let first = (shapes.len(), text.len());
            for &slot in order.items() {
                if let Slot::Item(item @ (Target::Pin(_) | Target::PinMenu)) = slot
                    && let Some(rect) = old_layout.item(item)
                {
                    self.push_bar_item(
                        shapes,
                        text,
                        glyphs,
                        rows,
                        &old_frame,
                        &old_layout,
                        item,
                        rect,
                        None,
                        now_ns,
                        white,
                    );
                }
            }
            tint_pins(
                shapes,
                text,
                first,
                -5.0 * layout.scale * (1.0 - alpha),
                alpha,
                &theme,
            );
        }
        for slot in order.items() {
            let Slot::Item(item) = *slot else { continue };
            if frame.drag.is_some_and(|(drag, _, _)| drag == item) {
                continue;
            }
            if let Some(rect) = style.item(item) {
                let first = (shapes.len(), text.len());
                if item == Target::Player {
                    self.player.push_item(
                        &mut self.type_setter,
                        shapes,
                        text,
                        glyphs,
                        &layout,
                        rect,
                        frame,
                        words,
                        art,
                        now_ns,
                        white,
                    );
                    continue;
                }
                self.push_bar_item(
                    shapes, text, glyphs, rows, frame, &layout, item, rect, pulse, now_ns, white,
                );
                if matches!(item, Target::Pin(_) | Target::PinMenu) && style.new_pins < 1.0 {
                    tint_pins(
                        shapes,
                        text,
                        first,
                        5.0 * layout.scale * (1.0 - style.new_pins),
                        style.new_pins,
                        &theme,
                    );
                }
            }
        }
        if let Some((item, start, pointer)) = frame.drag
            && let Some(rect) = layout.item(item)
        {
            push_drag(shapes, white, &layout, item, &theme);
            let held_layer = (shapes.len() as u32, text.len() as u32);
            let held = Rect {
                x: rect.x + pointer[0] - start[0],
                y: rect.y + pointer[1] - start[1],
                ..rect
            };
            let design = layout.bar_scale();
            let compact = pin_theme(&theme);
            let bounds = pin_plate(held, design);
            let plate = Shape {
                radius: 8.0 * design,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [bounds.x, bounds.y],
                    [bounds.width, bounds.height],
                    compact.bg[2],
                )
            };
            push_shadow(shapes, &plate, &theme, design, 1.0);
            shapes.push_shape(&plate);
            self.push_bar_item(
                shapes, text, glyphs, rows, frame, &layout, item, held, pulse, now_ns, white,
            );
            shapes.push_shape(&Shape {
                outline: design,
                colour: theme.primary_light,
                ..plate
            });
            self.tip = TipMotion::default();
            return Some(held_layer);
        }
        // Also drawn without a popup open: it goes on while the popup closes.
        self.player.push(
            &mut self.type_setter,
            shapes,
            text,
            glyphs,
            &layout,
            frame.player.as_ref(),
            &frame.now_playing,
            words,
            art,
            now_ns,
            white,
        );
        let next = if layout.pin_menu.is_some() {
            frame.pin_menu_since_ns.map(|_| PinSurface::Menu)
        } else {
            frame
                .popup
                .filter(|popup| !layout.has_inline(usize::from(popup.pin)))
                .map(|popup| PinSurface::Card(popup.row))
        };
        let previous = self.pin_motion.frame.map(|(surface, _, _)| surface);
        if next.is_some_and(|surface| Some(surface) != previous)
            && let Some(row) = self.pin_list_row.take()
        {
            rows.clear_pin_list(usize::from(row));
        }
        let t = self.pin_motion.update(next, layout, frame, now_ns, &theme);
        if let Some((surface, old_layout, old_frame)) = self.pin_motion.frame
            && t > 0.0
        {
            let split = (shapes.len() as u32, text.len() as u32);
            let above = match surface {
                PinSurface::Menu => self.push_pin_menu(
                    shapes,
                    text,
                    glyphs,
                    rows,
                    &old_layout,
                    &old_frame,
                    t,
                    now_ns,
                    white,
                ),
                PinSurface::Card(_) => {
                    let popup = old_frame.popup.expect("card has a popup");
                    self.pin_list_row = Some(popup.row);
                    self.push_popup(
                        shapes,
                        text,
                        glyphs,
                        rows,
                        &old_layout,
                        &popup,
                        old_frame.pin_icons[usize::from(popup.pin)],
                        t,
                        now_ns,
                        white,
                    );
                    None
                }
            };
            // The one popup motion: size about the button the popup hangs from.
            let anchor = match surface {
                PinSurface::Menu => old_layout.pin_menu,
                PinSurface::Card(_) => old_frame
                    .popup
                    .and_then(|popup| old_layout.pins().get(usize::from(popup.pin)).copied()),
            };
            let top = old_layout.popup(old_frame.popup.map_or(0, |popup| usize::from(popup.pin)));
            let pivot = [
                anchor.map_or(top.x + top.width / 2.0, |r| r.centre()[0]),
                top.y,
            ];
            let pose = crate::popup_motion::Pose::at(&theme, t, old_layout.design_scale());
            pose.size_only()
                .apply(shapes, text, (split.0 as usize, split.1 as usize), pivot);
            self.tip = TipMotion::default();
            return Some(above.unwrap_or(split));
        }
        if self.pin_motion.frame.is_none()
            && let Some(row) = self.pin_list_row.take()
        {
            rows.clear_pin_list(usize::from(row));
        }
        // The tooltip of the hovered button, over everything; a pin whose popup is open
        // (or the player's) shows its row instead.
        let target = frame
            .hover
            .filter(|t| !matches!(t, Target::Pin(i) if popup_pin == Some(*i)))
            .filter(|t| !matches!(t, Target::Pin(i) if layout.has_inline(*i)))
            .filter(|t| !(*t == Target::PinMenu && frame.pin_menu_since_ns.is_some()))
            .filter(|t| !(*t == Target::Player && frame.player.is_some()));
        if target.is_none()
            && (frame.popup.is_some()
                || frame.pin_menu_since_ns.is_some()
                || frame.player.is_some())
        {
            self.tip = TipMotion::default();
        }
        let duration = if theme.animations == Animations::Off {
            0
        } else {
            Theme::ns(theme.tooltip_fade_ms)
        };
        let (tip, opacity) = self.tip.update(target, now_ns, duration)?;
        let (rect, label) = match tip {
            Target::Settings => (layout.settings, &self.settings),
            Target::Home => (layout.home, &self.home),
            Target::Player => (layout.player, &self.player_tip),
            Target::Notifications => (layout.notifications, &self.notifications_tip),
            Target::PinMenu => (layout.pin_menu?, &self.pinned_tip),
            Target::Clock => return None,
            Target::Pin(i) => {
                let rect = *layout.pins().get(i)?;
                let size = rows.label_extent(usize::from(frame.pins[i]))?;
                return Some(self.push_tip(
                    shapes,
                    text,
                    glyphs,
                    &layout,
                    &rect,
                    size,
                    opacity,
                    |text, glyphs, plate, pad| {
                        rows.push_label(
                            text,
                            glyphs,
                            usize::from(frame.pins[i]),
                            plate,
                            pad,
                            theme.text,
                            &theme,
                        );
                    },
                    white,
                ));
            }
        };
        Some(self.push_tip(
            shapes,
            text,
            glyphs,
            &layout,
            &rect,
            [label.layout.width(), label.layout.height()],
            opacity,
            |text, glyphs, plate, pad| {
                push_left(text, label, plate, pad, theme.text, glyphs, &theme)
            },
            white,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn push_bar_item(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        frame: &ToolbarFrame,
        layout: &ToolbarLayout,
        item: Target,
        rect: Rect,
        pulse: Option<(u16, f32)>,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = layout.theme;
        let compact = pin_theme(&theme);
        let design = layout.bar_scale();
        let plate = pin_plate(rect, design);
        let hovered = frame.drag.is_none() && frame.hover == Some(item);
        let icon = match item {
            Target::Clock => {
                if frame.clock != NO_CLOCK {
                    push_right(
                        text,
                        &self.clock,
                        &rect,
                        theme.widget_pad * layout.scale,
                        theme.text,
                        glyphs,
                        &theme,
                    );
                }
                return;
            }
            Target::PinMenu => {
                let active = frame.pin_menu_since_ns.is_some();
                // Like the other icons of the Fade style: no plate, the ink lights up.
                if !plateless_icons(&theme) {
                    push_pin_plate(shapes, white, plate, &compact, design, active, hovered, 1.0);
                }
                let ink = icon_ink(&theme, active || hovered);
                if let Some((_, strength)) = pulse {
                    push_pin_pulse(shapes, white, &plate, strength, &compact, design);
                }
                let glyph = (layout.settings.width.min(layout.settings.height)
                    * theme.toolbar_icon_share)
                    .min(rect.width);
                let gap = 6.0 * design;
                let room = (rect.width - glyph - gap - 12.0 * design).max(0.0);
                let label = self.pinned_tip.layout.width().min(room);
                let width = glyph + if label > 0.0 { gap + label } else { 0.0 };
                let icon = Rect {
                    x: rect.x + (rect.width - width) / 2.0,
                    width: glyph,
                    ..rect
                };
                icons::push_icon(text, glyphs, &icon, 1.0, ink, icons::Icon::Pin, &theme);
                if label > 0.0 {
                    let x = icon.x + glyph + gap;
                    let clip = Clip {
                        left: x,
                        right: x + label,
                        fade_left: 0.0,
                        fade_right: if label < self.pinned_tip.layout.width() {
                            4.0 * design
                        } else {
                            0.0
                        },
                    };
                    crate::text::push_text_clipped(
                        text,
                        &self.pinned_tip.layout,
                        [
                            x,
                            rect.y + (rect.height - self.pinned_tip.layout.height()) / 2.0,
                        ],
                        ink,
                        &clip,
                        glyphs,
                        &theme,
                    );
                }
                return;
            }
            Target::Pin(pin) => {
                let row = usize::from(frame.pins[pin]);
                let active = frame.popup.is_some_and(|p| usize::from(p.pin) == pin);
                let icon = frame.pin_icons[pin]
                    .unwrap_or_else(|| icons::icon(rows.section_of(row).unwrap_or(0)));
                let widget = frame
                    .popup
                    .filter(|p| usize::from(p.pin) == pin)
                    .map(|p| p.widget)
                    .or(frame.pin_widgets[pin]);
                let icon_side = layout.settings.width.min(layout.settings.height);
                let plate_alpha = if theme.toolbar_style == ToolbarStyle::Fade {
                    let duration = if theme.animations == Animations::Off {
                        0
                    } else {
                        Theme::ns(theme.control_slide_ms)
                    };
                    let lit = &mut self.pin_lit[pin];
                    lit.aim(
                        f32::from(active || hovered),
                        now_ns,
                        duration,
                        ease_out_cubic,
                    );
                    lit.at(now_ns, duration, ease_out_cubic)
                } else {
                    1.0
                };
                if layout.has_inline(pin)
                    && let Some(RowWidget::Slider(slider)) = widget
                {
                    let bounds = layout.inline_slider_at(rect);
                    push_pin_plate(
                        shapes,
                        white,
                        plate,
                        &compact,
                        design,
                        active,
                        hovered,
                        plate_alpha,
                    );
                    let icon_rect = Rect {
                        width: icon_side,
                        ..rect
                    };
                    icons::push_icon(
                        text,
                        glyphs,
                        &icon_rect,
                        theme.toolbar_icon_share,
                        theme.text,
                        icon,
                        &theme,
                    );
                    rows.push_pin_slider(
                        shapes, text, glyphs, row, &slider, &bounds, white, now_ns, &compact,
                    );
                } else if let Some(widget) =
                    widget.filter(|_| theme.pinned_style == PinnedStyle::Chips)
                {
                    self.push_chip(
                        shapes,
                        text,
                        glyphs,
                        rows,
                        row,
                        &rect,
                        icon_side,
                        &widget,
                        icon,
                        active,
                        hovered,
                        plate_alpha,
                        white,
                    );
                } else {
                    if !plateless_icons(&theme)
                        && (active || hovered || shows_idle_surface(theme.toolbar_style))
                    {
                        push_pin_plate(
                            shapes, white, plate, &compact, design, active, hovered, 1.0,
                        );
                    }
                    icons::push_icon(
                        text,
                        glyphs,
                        &rect,
                        theme.toolbar_icon_share,
                        icon_ink(&theme, active || hovered),
                        icon,
                        &theme,
                    );
                }
                if let Some((new_row, strength)) = pulse
                    && row == usize::from(new_row)
                {
                    push_pin_pulse(shapes, white, &plate, strength, &compact, design);
                }
                return;
            }
            Target::Settings => icons::GEAR,
            Target::Home => icons::HOME,
            Target::Player => icons::NOTE,
            Target::Notifications => icons::Icon::Bell,
        };
        let active = hovered
            || (item == Target::Player && frame.player.is_some())
            || (item == Target::Notifications && frame.notifications_open);
        if !plateless_icons(&theme) && (active || shows_idle_surface(theme.toolbar_style)) {
            let colour = if active {
                theme.button_hover_fill
            } else {
                faded(theme.bg[3], 0.28)
            };
            surfaces::button(shapes, white, &plate, colour, &compact, design);
        }
        icons::push_icon(
            text,
            glyphs,
            &rect,
            theme.toolbar_icon_share,
            icon_ink(&theme, active),
            icon,
            &theme,
        );
        let badge_frame = frame
            .notification_badge
            .unwrap_or_else(|| NotificationBadgeFrame::steady(frame.unread_notifications));
        if item == Target::Notifications && badge_frame.count > 0 && badge_frame.opacity > 0.0 {
            let line = self.count_line(badge_frame.count);
            let height = line.layout.height();
            let width = (line.layout.width() + theme.toolbar_gap * layout.scale * 2.0).max(height);
            let badge = Rect {
                x: rect.x + rect.width - width - layout.scale,
                y: rect.y + layout.scale,
                width,
                height,
            };
            let first = (shapes.len(), text.len());
            draw(
                shapes,
                white,
                &badge,
                faded(theme.warning, badge_frame.opacity * badge_frame.fill_alpha),
                Look::Pill,
                &theme,
                layout.scale,
            );
            push_left(
                text,
                line,
                &badge,
                (width - line.layout.width()) / 2.0,
                faded(theme.bg[0], badge_frame.opacity),
                glyphs,
                &theme,
            );
            if (badge_frame.scale - 1.0).abs() > 0.0001 {
                // Keep the outside corner in place as the badge pops or bumps.
                let map = Affine::about(
                    [badge.x + badge.width, badge.y],
                    badge_frame.scale,
                    0.0,
                    [0.0; 2],
                );
                shapes.transform_from(first.0, &map, [1.0; 4]);
                text.transform_from(first.1, &map, [1.0; 4]);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_chip(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        row: usize,
        rect: &Rect,
        icon_side: f32,
        widget: &RowWidget,
        icon: icons::Icon,
        active: bool,
        hovered: bool,
        plate_alpha: f32,
        white: AtlasRegion,
    ) {
        let compact = pin_theme(&self.theme);
        let theme = &compact;
        let scale = self.scale * PIN_DESIGN_UNIT * bar_height_ratio(theme);
        let plate = pin_plate(*rect, scale);
        push_pin_plate(
            shapes,
            white,
            plate,
            theme,
            scale,
            active,
            hovered,
            plate_alpha,
        );
        let glyph = icon_side * self.theme.toolbar_icon_share;
        let gap = 6.0 * scale;
        let room = (plate.width - glyph - gap - 12.0 * scale).max(0.0);
        let (name, value) = rows.pin_chip_lines(row, widget, scale, room);
        let value = match widget {
            RowWidget::Toggle(toggle) => Some(&self.toggle_values[usize::from(toggle.value())]),
            _ => value,
        };
        let value_width = value.map_or(0.0, |line| line.layout.width().min(room));
        let name =
            name.filter(|line| value.is_some() && line.layout.width() + gap + value_width <= room);
        let name_width = name.map_or(0.0, |line| line.layout.width() + gap);
        let width = name_width + value_width;
        let spacer = if width > 0.0 { gap } else { 0.0 };
        let icon_rect = Rect {
            x: rect.x + (rect.width - glyph - spacer - width) / 2.0,
            width: glyph,
            ..*rect
        };
        icons::push_icon(text, glyphs, &icon_rect, 1.0, theme.text, icon, theme);
        if let Some(line) = name {
            let label = Rect {
                x: icon_rect.x + icon_rect.width + spacer,
                width: name_width,
                ..plate
            };
            push_left(text, line, &label, 0.0, theme.disabled_text, glyphs, theme);
        }
        if let Some(line) = value {
            let left = icon_rect.x + icon_rect.width + spacer + name_width;
            let clip = Clip {
                left,
                right: left + value_width,
                fade_left: 0.0,
                fade_right: if line.layout.width() > value_width {
                    4.0 * scale
                } else {
                    0.0
                },
            };
            crate::text::push_text_clipped(
                text,
                &line.layout,
                [left, plate.y + (plate.height - line.layout.height()) / 2.0],
                theme.text,
                &clip,
                glyphs,
                theme,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_pin_menu(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        layout: &ToolbarLayout,
        frame: &ToolbarFrame,
        t: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) -> Option<(u32, u32)> {
        let theme = pin_theme(&self.theme);
        let scale = layout.design_scale();
        let dy = pin_popup_offset(&theme, scale, t);
        let mut plate = layout.popup(0);
        plate.y += dy;
        push_popup_plate(shapes, white, &plate, t, &theme, scale);
        let head = Rect {
            x: plate.x + layout.popup_pad(),
            y: plate.y + layout.popup_pad_y(),
            height: layout.popup_header_height(),
            ..plate
        };
        let edit = layout.pin_editor_button(dy);
        if head.x + self.pinned_heading.layout.width() + layout.popup_pad() <= edit.x {
            push_left(
                text,
                &self.pinned_heading,
                &head,
                0.0,
                faded(theme.text, t),
                glyphs,
                &theme,
            );
        }
        if self.edit_pins.layout.width() + 2.0 * scale <= edit.width {
            surfaces::button(shapes, white, &edit, faded(theme.bg[3], t), &theme, scale);
            push_left(
                text,
                &self.edit_pins,
                &edit,
                (edit.width - self.edit_pins.layout.width()) / 2.0,
                faded(theme.text, t),
                glyphs,
                &theme,
            );
        } else {
            icons::push_icon(
                text,
                glyphs,
                &edit,
                0.68,
                faded(theme.text, t),
                icons::Icon::Gear,
                &theme,
            );
        }
        let widgets = &frame.pin_widgets[..usize::from(frame.pin_count).min(MAX_PINS)];
        let open = layout
            .menu_pins()
            .find(|&pin| matches!(widgets[pin], Some(RowWidget::Dropdown(d)) if d.is_open()));
        let previous = self
            .pin_list_row
            .and_then(|row| layout.menu_pins().find(|&pin| frame.pins[pin] == row));
        if (previous.is_none() || open.is_some_and(|pin| Some(pin) != previous))
            && let Some(row) = self.pin_list_row.take()
        {
            rows.clear_pin_list(usize::from(row));
        }
        let overlay = open.or_else(|| {
            previous.filter(|&pin| rows.pin_list_showing(usize::from(frame.pins[pin])))
        });
        self.pin_list_row = overlay.map(|pin| frame.pins[pin]);
        let mut push = |shapes: &mut ShapeBatch, text: &mut SpriteBatch, pin: usize| {
            if let Some(widget) = &widgets[pin] {
                let row = usize::from(frame.pins[pin]);
                let bounds = layout.popup_row(pin, dy);
                let plate = Rect {
                    height: (bounds.height - 4.0 * scale).max(0.0),
                    ..bounds
                };
                let wash = Color {
                    a: 0.016 * t,
                    ..Color::WHITE
                };
                surfaces::button(shapes, white, &plate, wash, &theme, scale);
                let icon = Rect {
                    x: bounds.x + 7.0 * scale,
                    width: 22.0 * scale,
                    ..plate
                };
                icons::push_icon(
                    text,
                    glyphs,
                    &icon,
                    0.75,
                    faded(theme.text, t),
                    frame.pin_icons[pin]
                        .unwrap_or_else(|| icons::icon(rows.section_of(row).unwrap_or(0))),
                    &theme,
                );
                rows.push_row(
                    shapes,
                    text,
                    glyphs,
                    &layout.row(pin, dy),
                    panel_width(layout.window[0], layout.window[1], &self.theme),
                    layout.window[1],
                    usize::from(frame.pins[pin]),
                    widget,
                    t,
                    white,
                    now_ns,
                );
            }
        };
        for pin in layout.menu_pins() {
            if overlay != Some(pin) {
                push(shapes, text, pin);
            }
        }
        let pin = overlay?;
        // The list needs a draw layer of its own to cover the text of the other rows.
        let split = (shapes.len() as u32, text.len() as u32);
        push(shapes, text, pin);
        Some(split)
    }

    /// The tooltip plate under `icon`; `label` draws the text on it.
    /// Returns the split before it.
    #[allow(clippy::too_many_arguments)]
    fn push_tip(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &ToolbarLayout,
        icon: &Rect,
        size: [f32; 2],
        opacity: f32,
        label: impl FnOnce(&mut SpriteBatch, &mut GlyphCache, &Rect, f32),
        white: AtlasRegion,
    ) -> (u32, u32) {
        let split = (shapes.len() as u32, text.len() as u32);
        let theme = &self.theme;
        let pad = theme.widget_pad * layout.scale;
        let width = (size[0] + 2.0 * pad).min(layout.window[0]);
        let plate = Rect {
            x: (icon.x + icon.width / 2.0 - width / 2.0)
                .clamp(0.0, (layout.window[0] - width).max(0.0)),
            y: layout.height() + theme.toolbar_gap * layout.scale * 2.0,
            width,
            height: (theme.widget_height * layout.scale * 0.8).max(size[1] + pad / 2.0),
        };
        surfaces::button(
            shapes,
            white,
            &plate,
            theme.widget_popup_fill,
            theme,
            layout.scale,
        );
        label(text, glyphs, &plate, pad);
        let lift = -theme.toolbar_gap * layout.scale * (1.0 - opacity);
        let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, lift]);
        let tint = [1.0, 1.0, 1.0, opacity];
        shapes.transform_from(split.0 as usize, &map, tint);
        text.transform_from(split.1 as usize, &map, tint);
        split
    }

    #[allow(clippy::too_many_arguments)]
    fn push_popup(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rows: &mut SettingsView,
        layout: &ToolbarLayout,
        popup: &PopupFrame,
        custom_icon: Option<icons::Icon>,
        t: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = pin_theme(&self.theme);
        let scale = layout.design_scale();
        let dy = pin_popup_offset(&theme, scale, t);
        let pin = usize::from(popup.pin);
        let rect = {
            let r = layout.popup(pin);
            Rect { y: r.y + dy, ..r }
        };
        push_popup_plate(shapes, white, &rect, t, &theme, scale);
        let pad = layout.popup_pad();
        let size = layout.popup_header_height();
        let head_icon = Rect {
            x: rect.x + pad,
            y: rect.y + layout.popup_pad_y(),
            width: size,
            height: size,
        };
        let row = usize::from(popup.row);
        let icon = custom_icon.unwrap_or_else(|| icons::icon(rows.section_of(row).unwrap_or(0)));
        let ink = faded(theme.text, t);
        icons::push_icon(text, glyphs, &head_icon, 0.68, ink, icon, &theme);
        let x = head_icon.x + head_icon.width + 3.0 * scale;
        let headline = Rect {
            x,
            width: (rect.x + rect.width - pad - x).max(0.0),
            ..head_icon
        };
        if let Some(line) = rows.pin_heading(row) {
            let clip = Clip {
                left: headline.x,
                right: headline.x + headline.width,
                fade_left: 0.0,
                fade_right: if line.layout.width() > headline.width {
                    4.0 * scale
                } else {
                    0.0
                },
            };
            crate::text::push_text_clipped(
                text,
                &line.layout,
                [
                    headline.x,
                    headline.y + (headline.height - line.layout.height()) / 2.0,
                ],
                ink,
                &clip,
                glyphs,
                &theme,
            );
        }
        let row = layout.row(pin, dy);
        rows.push_row(
            shapes,
            text,
            glyphs,
            &row,
            panel_width(layout.window[0], layout.window[1], &self.theme),
            layout.window[1],
            usize::from(popup.row),
            &popup.widget,
            t,
            white,
            now_ns,
        );
    }
}

fn tint_pins(
    shapes: &mut ShapeBatch,
    text: &mut SpriteBatch,
    first: (usize, usize),
    dy: f32,
    alpha: f32,
    theme: &Theme,
) {
    let y = if theme.animations == Animations::Full {
        dy
    } else {
        0.0
    };
    let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, y]);
    let tint = [1.0, 1.0, 1.0, alpha];
    shapes.transform_from(first.0, &map, tint);
    text.transform_from(first.1, &map, tint);
}

/// How far the popup is still from its place (the one popup motion, ADR-0233).
fn pin_popup_offset(theme: &Theme, scale: f32, openness: f32) -> f32 {
    crate::popup_motion::Pose::at(theme, openness, scale).dy
}

fn push_popup_plate(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    opacity: f32,
    theme: &Theme,
    scale: f32,
) {
    let fill = faded(theme.widget_popup_fill, opacity);
    let radius = 12.0 * scale;
    let plate = Shape {
        radius,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            fill,
        )
    };
    push_shadow(shapes, &plate, theme, scale, opacity);
    surfaces::fill(shapes, &plate, surfaces::Surface::Popup, theme);
    surfaces::rim(shapes, &plate, theme, scale);
}

fn pin_plate(rect: Rect, scale: f32) -> Rect {
    let height = (34.0 * scale).min(rect.height);
    Rect {
        y: rect.y + (rect.height - height) / 2.0,
        height,
        ..rect
    }
}

#[allow(clippy::too_many_arguments)]
fn push_pin_plate(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: Rect,
    theme: &Theme,
    scale: f32,
    active: bool,
    hovered: bool,
    alpha: f32,
) {
    let fill = if active || hovered {
        theme.button_hover_fill
    } else {
        theme.bg[2]
    };
    let fill = faded(fill, alpha);
    let plate = Shape {
        radius: 8.0 * scale,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            fill,
        )
    };
    if theme.toolbar_style == ToolbarStyle::Fade {
        // The Fade style's plates are flat: no gradient texture, only the hover wash.
        shapes.push_shape(&plate);
    } else {
        surfaces::fill(shapes, &plate, surfaces::Surface::Button, theme);
        if !active {
            surfaces::rim(shapes, &plate, theme, scale);
        }
    }
    if active {
        shapes.push_shape(&Shape {
            outline: scale,
            colour: faded(theme.primary_light, alpha),
            ..plate
        });
    }
}

/// The most ticks the grid shows along the bar.
const GRID_TICKS: usize = 240;

/// The grid's ticks along the bar while an item is dragged with the snap on (ADR-0235): thin
/// and faint, the middle of the bar a little stronger.
fn push_grid(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    layout: &ToolbarLayout,
    step: f32,
    theme: &Theme,
) {
    let (first, pitch, count) = layout.grid_ticks(step, GRID_TICKS);
    let design = layout.bar_scale();
    let width = design.max(1.0);
    let height = layout.bar.height * 0.3;
    let y = layout.bar.y + layout.bar.height - height - 2.0 * design;
    let mut tick = |x: f32, alpha: f32| {
        shapes.push_shape(&Shape::new(
            white.texture,
            white.uv,
            [x - width / 2.0, y],
            [width, height],
            faded(theme.text, alpha),
        ));
    };
    for k in 0..count {
        tick(first + pitch * k as f32, 0.16);
    }
    tick(layout.bar.x + layout.bar.width / 2.0, 0.42);
}

/// The Fade style draws the bar's icon buttons without a plate, at rest and under the
/// pointer: the icon alone, which brightens (ADR-0233). The player's chip is no icon button.
fn plateless_icons(theme: &Theme) -> bool {
    theme.toolbar_style == ToolbarStyle::Fade
}

/// The colour of an icon button's glyph: in the Fade style dim until the pointer is on it.
fn icon_ink(theme: &Theme, lit: bool) -> Color {
    if plateless_icons(theme) && !lit {
        faded(theme.text, 0.72)
    } else {
        theme.text
    }
}

fn shows_idle_surface(style: ToolbarStyle) -> bool {
    matches!(style, ToolbarStyle::Fade | ToolbarStyle::Glass)
}

fn inset_item(rect: Rect, scale: f32, gap: f32) -> Rect {
    let x = (gap * scale).min(rect.width * 0.25);
    let y = (gap * scale).min(rect.height * 0.25);
    Rect {
        x: rect.x + x,
        y: rect.y + y,
        width: rect.width - 2.0 * x,
        height: rect.height - 2.0 * y,
    }
}

fn push_pin_pulse(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    strength: f32,
    theme: &Theme,
    scale: f32,
) {
    draw(
        shapes,
        white,
        rect,
        faded(theme.highlight, 0.35 * strength),
        Look::Round,
        theme,
        scale,
    );
    shapes.push_shape(&Shape {
        radius: theme.button_radius * scale,
        outline: scale,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            faded(theme.highlight, strength),
        )
    });
}

fn push_drag(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    layout: &ToolbarLayout,
    item: Target,
    theme: &Theme,
) {
    if let Some(rect) = layout.item(item) {
        let plate = inset_item(rect, layout.scale, theme.toolbar_gap);
        draw(
            shapes,
            white,
            &plate,
            faded(theme.primary, 0.45),
            Look::Round,
            theme,
            layout.scale,
        );
    }
}

#[cfg(test)]
mod free_tests;
#[cfg(test)]
mod refine_tests;
#[cfg(test)]
mod tests;
