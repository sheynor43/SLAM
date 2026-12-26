//! The "HUD layouts" screen of the mockup `hudlayouts-v2` (ADR-0195): cards of the layouts
//! on the left, the selected one's preview on the right.
//!
//! The model ([`HudScreen`]) knows nothing of the disk or of fonts: the application feeds it
//! the rows and the geometry ([`ScreenLayout`], measured with [`HudMeasure`]) and does what
//! the returned [`ScreenEvent`]s ask. The draw side is [`HudScreenView`]. Neither the input
//! nor [`HudScreen::frame`] allocate (apart from the name a rename hands over).

use std::sync::Arc;

use slam_render::textures::TextureId;

use crate::anim::{Towards, ease_out_cubic, ease_out_quad, ease_out_quint, progress};
use crate::settings_screen::SettingsInput;
use crate::skin_builder::NameBuf;
use crate::theme::Theme;

mod layout;
mod view;

pub use layout::{HudMeasure, HudScreenLabels, ScreenLayout, thumb_size};
pub use view::HudScreenView;

/// The texture the application draws the big preview into.
pub const PREVIEW_TEXTURE: TextureId = TextureId(u32::MAX - 8);
/// How many rows may have a thumbnail.
pub const THUMB_TEXTURES: u32 = 64;
const THUMB_BASE: u32 = u32::MAX - 127;
/// Two presses on the selected card this close make it active.
const DOUBLE_CLICK_NS: u64 = 400_000_000;
/// Rows of the skins' list shown at once at most.
pub(crate) const DROP_ROWS: usize = 8;

/// The texture of the thumbnail of row `slot`, below [`THUMB_TEXTURES`].
pub fn thumb_texture(slot: usize) -> TextureId {
    debug_assert!(slot < THUMB_TEXTURES as usize);
    TextureId(THUMB_BASE + (slot as u32).min(THUMB_TEXTURES - 1))
}

/// The slot of a [`thumb_texture`]; `None` for any other id.
pub fn thumb_slot(id: TextureId) -> Option<usize> {
    let slot = id.0.checked_sub(THUMB_BASE)?;
    (slot < THUMB_TEXTURES).then_some(slot as usize)
}

/// What a layout depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    FollowsSkin,
    Independent,
    SkinSprites,
}

impl Badge {
    pub(crate) const ALL: [Badge; 3] = [Badge::FollowsSkin, Badge::Independent, Badge::SkinSprites];
}

/// One layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutRow {
    /// The name as shown (a built-in's is localised by the application).
    pub name: String,
    pub note: String,
    pub badge: Badge,
    /// Built-in rows: the first of them is the stable one, the others the skin's.
    pub builtin: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    New,
    Import,
    Export,
    Duplicate,
    Edit,
    Activate,
    Rename,
    Delete,
}

impl Button {
    /// The header's, left to right.
    pub(crate) const HEADER: [Button; 5] = [
        Button::New,
        Button::Import,
        Button::Export,
        Button::Duplicate,
        Button::Edit,
    ];
}

/// Why the last action was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    NameTaken,
    NameEmpty,
    Failed,
}

/// What the big preview has to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Picture {
    /// No beatmap to show.
    None,
    #[default]
    Loading,
    Ready,
}

/// What the screen asks the application to do. Indices are into the rows last given,
/// `PreviewSkin` into the skins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenEvent {
    New,
    Import,
    Export(usize),
    Duplicate(usize),
    Edit(usize),
    Activate(usize),
    /// The rename field was confirmed. It stays open until the application calls
    /// [`HudScreen::set_rows`] (done) or [`HudScreen::set_message`] (refused).
    Rename(usize, String),
    /// The delete button was held long enough.
    Delete(usize),
    PreviewSkin(usize),
    /// The selection changed.
    Selected(usize),
    Back,
}

/// What the pointer is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Hit {
    #[default]
    None,
    Button(Button),
    Card(usize),
    /// The skins' dropdown button.
    Skin,
    /// A row of the open skins' list.
    SkinRow(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Hover<H = Hit> {
    pub hit: H,
    pub was: H,
    pub since: u64,
}

impl<H: Copy + PartialEq> Hover<H> {
    pub(crate) fn to(&mut self, hit: H, now_ns: u64) {
        if self.hit != hit {
            self.was = self.hit;
            self.hit = hit;
            self.since = now_ns;
        }
    }

    /// How lit `hit` is, 0..=1.
    pub(crate) fn amount(&self, hit: H, now_ns: u64, theme: &Theme) -> f32 {
        let t = ease_out_quad(progress(
            self.since,
            now_ns,
            Theme::ns(theme.results_hover_ms),
        ));
        if self.hit == hit {
            t
        } else if self.was == hit {
            1.0 - t
        } else {
            0.0
        }
    }
}

/// What was pressed last, by the pointer or a key, and when it went down and up: a click
/// shows whole however short it was.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Press<H = Hit> {
    pub hit: H,
    down_ns: u64,
    up_ns: Option<u64>,
}

impl<H: Copy + PartialEq + Default> Press<H> {
    pub(crate) fn down(hit: H, now_ns: u64) -> Press<H> {
        Press {
            hit,
            down_ns: now_ns,
            up_ns: None,
        }
    }

    /// Down and up at once: a key.
    fn tap(hit: H, now_ns: u64) -> Press<H> {
        Press {
            up_ns: Some(now_ns),
            ..Press::down(hit, now_ns)
        }
    }

    pub(crate) fn release(&mut self, now_ns: u64) {
        self.up_ns.get_or_insert(now_ns);
    }

    /// How far `hit` is pressed in, 0..=1.
    pub(crate) fn amount(&self, hit: H, now_ns: u64, theme: &Theme) -> f32 {
        if hit != self.hit || hit == H::default() {
            return 0.0;
        }
        let length = Theme::ns(theme.footer_press_ms);
        let down = ease_out_quad(progress(self.down_ns, now_ns, length));
        let Some(up) = self.up_ns else { return down };
        let from = up.max(self.down_ns.saturating_add(length));
        if now_ns < from {
            return down;
        }
        1.0 - ease_out_cubic(progress(from, now_ns, Theme::ns(theme.footer_release_ms)))
    }
}

/// A scroll in pixels that eases to its target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scroll {
    target: f32,
    motion: Towards,
}

impl Scroll {
    pub(crate) fn target(&self) -> f32 {
        self.target
    }

    pub(crate) fn to(&mut self, target: f32, now_ns: u64, theme: &Theme) {
        if target != self.target {
            self.target = target;
            self.motion.aim(
                target,
                now_ns,
                Theme::ns(theme.results_scroll_ms),
                ease_out_quint,
            );
        }
    }

    pub(crate) fn at(&self, now_ns: u64, theme: &Theme, max: f32) -> f32 {
        self.motion
            .at(now_ns, Theme::ns(theme.results_scroll_ms), ease_out_quint)
            .clamp(0.0, max.max(0.0))
    }
}

/// The skins' list.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SkinList {
    pub open: bool,
    shown: Towards,
    pub highlight: usize,
    pub scroll: Scroll,
}

impl SkinList {
    /// How far open the list is, 0..=1.
    pub(crate) fn shown(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.shown
            .at(now_ns, Theme::ns(theme.results_window_ms), ease_out_cubic)
    }

    fn set_open(&mut self, open: bool, now_ns: u64, theme: &Theme) {
        self.open = open;
        self.shown.aim(
            if open { 1.0 } else { 0.0 },
            now_ns,
            Theme::ns(theme.results_window_ms),
            ease_out_cubic,
        );
    }
}

impl HudFrame {
    pub fn selected(&self) -> usize {
        self.selected
    }
}

/// The screen on the update thread.
#[derive(Clone, Debug, PartialEq)]
pub struct HudScreen {
    frame: HudFrame,
    pointer: [f32; 2],
    last_press: Option<(usize, u64)>,
}

/// The screen as the draw side sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct HudFrame {
    pub(crate) rows: Arc<[LayoutRow]>,
    pub(crate) active: Option<usize>,
    pub(crate) selected: usize,
    pub(crate) selected_since: u64,
    /// The row selected before.
    pub(crate) previous: usize,
    pub(crate) hover: Hover,
    pub(crate) pressed: Press,
    pub(crate) rename: Option<NameBuf>,
    pub(crate) rename_since: u64,
    pub(crate) message: Option<Message>,
    pub(crate) hold_since: Option<u64>,
    pub(crate) hold_ns: u64,
    pub(crate) skins: Arc<[Box<str>]>,
    pub(crate) skin: usize,
    pub(crate) drop: SkinList,
    pub(crate) scroll: Scroll,
    pub(crate) picture: Picture,
    pub(crate) picture_since: u64,
    pub(crate) thumbs: u64,
    /// The screen lists the results layouts (ADR-0301): their title, caption and notes.
    pub(crate) results: bool,
}

impl HudFrame {
    /// How far the delete hold is at `now_ns`, 0 to 1.
    pub(crate) fn hold_progress(&self, now_ns: u64) -> f32 {
        match self.hold_since {
            Some(since) if self.hold_ns > 0 => {
                (now_ns.saturating_sub(since) as f64 / self.hold_ns as f64).min(1.0) as f32
            }
            Some(_) => 1.0,
            None => 0.0,
        }
    }
}

impl HudScreen {
    /// How far the held delete is at `now_ns`, 0 to 1.
    pub fn delete_progress(&self, now_ns: u64) -> f32 {
        self.frame.hold_progress(now_ns)
    }

    pub fn new(now_ns: u64) -> HudScreen {
        HudScreen {
            frame: HudFrame {
                rows: Arc::from(Vec::new()),
                active: None,
                selected: 0,
                selected_since: 0,
                previous: 0,
                hover: Hover::default(),
                pressed: Press::default(),
                rename: None,
                rename_since: now_ns,
                message: None,
                hold_since: None,
                hold_ns: 1_000_000_000,
                skins: Arc::from(Vec::new()),
                skin: 0,
                drop: SkinList::default(),
                scroll: Scroll::default(),
                picture: Picture::Loading,
                picture_since: now_ns,
                thumbs: 0,
                results: false,
            },
            pointer: [-1.0; 2],
            last_press: None,
        }
    }

    // ---- State the application feeds in. ----

    /// The rows, the active one and the one to select. Closes the rename field and lets go
    /// of a delete hold. Build the [`ScreenLayout`] again afterwards and call
    /// [`Self::reveal_selected`].
    pub fn set_rows(&mut self, rows: Arc<[LayoutRow]>, active: Option<usize>, selected: usize) {
        let f = &mut self.frame;
        f.selected = selected.min(rows.len().saturating_sub(1));
        f.rows = rows;
        f.active = active;
        f.rename = None;
        f.hold_since = None;
        f.hover = Hover::default();
        self.last_press = None;
    }

    /// Only the active row changed.
    pub fn set_active(&mut self, active: Option<usize>) {
        self.frame.active = active;
    }

    pub fn set_message(&mut self, message: Option<Message>) {
        self.frame.message = message;
    }

    /// How long the delete button must be held.
    pub fn set_hold_ns(&mut self, ns: u64) {
        self.frame.hold_ns = ns;
    }

    /// The skins the preview can show and the one it does.
    pub fn set_skins(&mut self, skins: Arc<[Box<str>]>, selected: usize) {
        let f = &mut self.frame;
        f.skin = selected.min(skins.len().saturating_sub(1));
        f.drop.highlight = f.skin;
        f.drop.open &= !skins.is_empty();
        f.skins = skins;
    }

    /// Makes the screen the results layouts' (ADR-0301): their title, caption and notes.
    pub fn set_results(&mut self, results: bool) {
        self.frame.results = results;
    }

    /// Whether the screen lists the results layouts.
    pub fn results(&self) -> bool {
        self.frame.results
    }

    pub fn set_picture(&mut self, picture: Picture, now_ns: u64) {
        if self.frame.picture != picture {
            self.frame.picture = picture;
            self.frame.picture_since = now_ns;
        }
    }

    /// Which rows' thumbnails are drawn, a bit per row.
    pub fn set_thumbs(&mut self, ready: u64) {
        self.frame.thumbs = ready;
    }

    /// Scrolls the list so that the selected card shows. Call it after the layout was built
    /// again for new rows or another window.
    pub fn reveal_selected(&mut self, layout: &ScreenLayout, now_ns: u64) {
        let f = &mut self.frame;
        let max = layout.max_scroll();
        let mut target = f.scroll.target.clamp(0.0, max);
        if let Some(card) = layout.card_content(f.selected) {
            let view = layout.list.height;
            // The section's header above its first card stays in sight with it.
            let top = if layout.order().first() == Some(&f.selected) {
                0.0
            } else {
                (card.y - layout.section_room).max(0.0)
            };
            let bottom = card.y + card.height;
            if top < target {
                target = top;
            } else if bottom > target + view {
                target = bottom - view;
            }
        }
        f.scroll.to(target.clamp(0.0, max), now_ns, &layout.theme);
    }

    // ---- Reading. ----

    pub fn rows(&self) -> &[LayoutRow] {
        &self.frame.rows
    }

    pub fn selected(&self) -> usize {
        self.frame.selected
    }

    pub fn active(&self) -> Option<usize> {
        self.frame.active
    }

    pub fn is_renaming(&self) -> bool {
        self.frame.rename.is_some()
    }

    pub fn message(&self) -> Option<Message> {
        self.frame.message
    }

    pub fn dropdown_open(&self) -> bool {
        self.frame.drop.open
    }

    /// Whether `button` acts now.
    pub fn enabled(&self, button: Button) -> bool {
        let f = &self.frame;
        match button {
            Button::New | Button::Import => true,
            _ => match f.rows.get(f.selected) {
                None => false,
                Some(row) => match button {
                    Button::Activate => f.active != Some(f.selected),
                    Button::Rename | Button::Delete => !row.builtin,
                    _ => true,
                },
            },
        }
    }

    pub fn frame(&self) -> HudFrame {
        self.frame.clone()
    }

    // ---- Time. ----

    /// The completed delete hold. Call it every tick.
    pub fn poll(&mut self, now_ns: u64) -> Option<ScreenEvent> {
        let since = self.frame.hold_since?;
        if now_ns.saturating_sub(since) >= self.frame.hold_ns {
            self.frame.hold_since = None;
            if self.enabled(Button::Delete) {
                self.frame.message = None;
                return Some(ScreenEvent::Delete(self.frame.selected));
            }
        }
        None
    }

    // ---- Input. ----

    /// One input at `now_ns`. `Clear` (the Delete key) is ignored: deleting is by the
    /// pointer only, as its release would not reach the screen.
    pub fn input(
        &mut self,
        input: SettingsInput,
        layout: &ScreenLayout,
        now_ns: u64,
    ) -> Option<ScreenEvent> {
        match input {
            SettingsInput::PointerMove { x, y } => {
                self.pointer = [x, y];
                self.point(layout, now_ns);
                return None;
            }
            SettingsInput::PointerRelease => {
                self.frame.hold_since = None;
                self.frame.pressed.release(now_ns);
                return None;
            }
            _ => {}
        }
        if self.frame.rename.is_some() {
            return self.rename_input(input);
        }
        if self.frame.drop.open {
            return self.drop_input(input, layout, now_ns);
        }
        let event = match input {
            SettingsInput::PointerPress { x, y } => {
                self.pointer = [x, y];
                self.point(layout, now_ns);
                self.press(layout, now_ns)
            }
            SettingsInput::Scroll { lines } | SettingsInput::FineScroll { lines } => {
                if layout.list.contains(self.pointer[0], self.pointer[1]) {
                    let max = layout.max_scroll();
                    let target =
                        (self.frame.scroll.target + lines * layout.line_step).clamp(0.0, max);
                    self.frame.scroll.to(target, now_ns, &layout.theme);
                }
                None
            }
            SettingsInput::Back => Some(ScreenEvent::Back),
            SettingsInput::Up => self.step(false, layout, now_ns),
            SettingsInput::Down => self.step(true, layout, now_ns),
            SettingsInput::Activate => self.tap(Button::Activate, now_ns),
            SettingsInput::Type('e' | 'E' | 'у' | 'У') => self.tap(Button::Edit, now_ns),
            _ => None,
        };
        if matches!(event, Some(ref e) if !matches!(e, ScreenEvent::Selected(_))) {
            self.frame.message = None;
        }
        event
    }

    fn rename_input(&mut self, input: SettingsInput) -> Option<ScreenEvent> {
        let f = &mut self.frame;
        let name = f.rename.as_mut()?;
        match input {
            SettingsInput::Type(c) => {
                name.push(c);
                f.message = None;
            }
            SettingsInput::Erase => {
                name.pop();
                f.message = None;
            }
            SettingsInput::EraseWord => {
                name.pop_word();
                f.message = None;
            }
            SettingsInput::Activate => {
                let typed = name.as_str().trim().to_owned();
                let selected = f.selected;
                if typed.is_empty() {
                    f.message = Some(Message::NameEmpty);
                } else if f.rows.get(selected).is_some_and(|r| r.name == typed) {
                    // Unchanged: nothing to do.
                    f.rename = None;
                } else {
                    let lower = typed.to_lowercase();
                    let taken = f
                        .rows
                        .iter()
                        .enumerate()
                        .any(|(i, r)| i != selected && r.name.to_lowercase() == lower);
                    if taken {
                        f.message = Some(Message::NameTaken);
                    } else {
                        return Some(ScreenEvent::Rename(selected, typed));
                    }
                }
            }
            SettingsInput::Back => {
                f.rename = None;
                f.message = None;
            }
            _ => {}
        }
        None
    }

    fn drop_input(
        &mut self,
        input: SettingsInput,
        layout: &ScreenLayout,
        now_ns: u64,
    ) -> Option<ScreenEvent> {
        let count = self.frame.skins.len();
        let list = layout.drop_list(count);
        match input {
            SettingsInput::PointerPress { x, y } => {
                self.pointer = [x, y];
                self.point(layout, now_ns);
                match self.frame.hover.hit {
                    Hit::SkinRow(i) => {
                        self.frame.pressed = Press::down(Hit::Skin, now_ns);
                        return Some(self.pick(i, layout, now_ns));
                    }
                    _ => {
                        if !list.area.contains(x, y) {
                            self.close_drop(layout, now_ns);
                        }
                    }
                }
            }
            SettingsInput::Scroll { lines } | SettingsInput::FineScroll { lines } => {
                let max = list.max_scroll(count);
                let drop = &mut self.frame.drop;
                let target = (drop.scroll.target + lines * list.row_height).clamp(0.0, max);
                drop.scroll.to(target, now_ns, &layout.theme);
                self.point(layout, now_ns);
            }
            SettingsInput::Back => self.close_drop(layout, now_ns),
            SettingsInput::Up | SettingsInput::Down if count > 0 => {
                let drop = &mut self.frame.drop;
                drop.highlight = if input == SettingsInput::Down {
                    (drop.highlight + 1).min(count - 1)
                } else {
                    drop.highlight.saturating_sub(1)
                };
                let target = list.reveal(drop.highlight, drop.scroll.target);
                drop.scroll.to(target, now_ns, &layout.theme);
            }
            SettingsInput::Activate if count > 0 => {
                return Some(self.pick(self.frame.drop.highlight, layout, now_ns));
            }
            _ => {}
        }
        None
    }

    fn close_drop(&mut self, layout: &ScreenLayout, now_ns: u64) {
        self.frame.drop.set_open(false, now_ns, &layout.theme);
        self.point(layout, now_ns);
    }

    fn pick(&mut self, skin: usize, layout: &ScreenLayout, now_ns: u64) -> ScreenEvent {
        self.frame.skin = skin;
        self.close_drop(layout, now_ns);
        ScreenEvent::PreviewSkin(skin)
    }

    fn point(&mut self, layout: &ScreenLayout, now_ns: u64) {
        let hit = self.hit(layout, now_ns);
        self.frame.hover.to(hit, now_ns);
        if self.frame.hold_since.is_some() && hit != Hit::Button(Button::Delete) {
            self.frame.hold_since = None;
        }
    }

    fn hit(&self, layout: &ScreenLayout, now_ns: u64) -> Hit {
        let [x, y] = self.pointer;
        let f = &self.frame;
        if f.drop.open {
            let list = layout.drop_list(f.skins.len());
            let scroll = f
                .drop
                .scroll
                .at(now_ns, &layout.theme, list.max_scroll(f.skins.len()));
            return match list.row_at(x, y, scroll) {
                Some(i) if i < f.skins.len() => Hit::SkinRow(i),
                _ => Hit::None,
            };
        }
        for (button, rect) in Button::HEADER.into_iter().zip(layout.buttons) {
            if rect.contains(x, y) && self.enabled(button) {
                return Hit::Button(button);
            }
        }
        if !f.skins.is_empty() && layout.skin.contains(x, y) {
            return Hit::Skin;
        }
        if layout.activate.contains(x, y) && self.enabled(Button::Activate) {
            return Hit::Button(Button::Activate);
        }
        if layout.list.contains(x, y) {
            let scroll = f.scroll.at(now_ns, &layout.theme, layout.max_scroll());
            for i in 0..f.rows.len() {
                let Some(card) = layout.card_rect(i, scroll) else {
                    continue;
                };
                if !card.contains(x, y) {
                    continue;
                }
                if i == f.selected {
                    for button in [Button::Rename, Button::Delete] {
                        if self.enabled(button) && layout.card_icon(&card, button).contains(x, y) {
                            return Hit::Button(button);
                        }
                    }
                }
                return Hit::Card(i);
            }
        }
        Hit::None
    }

    fn press(&mut self, layout: &ScreenLayout, now_ns: u64) -> Option<ScreenEvent> {
        let hit = self.frame.hover.hit;
        self.frame.pressed = Press::down(hit, now_ns);
        let previous = self.last_press.take();
        match hit {
            Hit::Card(i) => {
                if i != self.frame.selected {
                    self.last_press = Some((i, now_ns));
                    return Some(self.select(i, layout, now_ns));
                }
                let double = previous
                    .is_some_and(|(p, at)| p == i && now_ns.saturating_sub(at) < DOUBLE_CLICK_NS);
                if double {
                    return self.press_button(Button::Activate, now_ns);
                }
                self.last_press = Some((i, now_ns));
                None
            }
            Hit::Button(Button::Delete) => {
                if self.frame.hold_since.is_none() {
                    self.frame.hold_since = Some(now_ns);
                }
                None
            }
            Hit::Button(button) => self.press_button(button, now_ns),
            Hit::Skin => {
                let count = self.frame.skins.len();
                let list = layout.drop_list(count);
                let drop = &mut self.frame.drop;
                drop.highlight = self.frame.skin;
                drop.scroll = Scroll::default();
                let target = list.reveal(drop.highlight, 0.0);
                drop.scroll.to(target, 0, &layout.theme);
                drop.set_open(true, now_ns, &layout.theme);
                self.point(layout, now_ns);
                None
            }
            Hit::SkinRow(_) | Hit::None => None,
        }
    }

    /// [`Self::press_button`] by its key: the button shows it too.
    fn tap(&mut self, button: Button, now_ns: u64) -> Option<ScreenEvent> {
        if self.enabled(button) {
            self.frame.pressed = Press::tap(Hit::Button(button), now_ns);
        }
        self.press_button(button, now_ns)
    }

    fn press_button(&mut self, button: Button, now_ns: u64) -> Option<ScreenEvent> {
        if !self.enabled(button) {
            return None;
        }
        let selected = self.frame.selected;
        match button {
            Button::New => Some(ScreenEvent::New),
            Button::Import => Some(ScreenEvent::Import),
            Button::Export => Some(ScreenEvent::Export(selected)),
            Button::Duplicate => Some(ScreenEvent::Duplicate(selected)),
            Button::Edit => Some(ScreenEvent::Edit(selected)),
            Button::Activate => Some(ScreenEvent::Activate(selected)),
            Button::Rename => {
                let name = self.frame.rows.get(selected)?.name.as_str();
                self.frame.rename = Some(NameBuf::from_text(name));
                self.frame.rename_since = now_ns;
                self.frame.message = None;
                None
            }
            // Held, not pressed.
            Button::Delete => None,
        }
    }

    fn select(&mut self, row: usize, layout: &ScreenLayout, now_ns: u64) -> ScreenEvent {
        self.frame.previous = self.frame.selected;
        self.frame.selected = row;
        self.frame.selected_since = now_ns;
        self.frame.hold_since = None;
        self.frame.message = None;
        self.reveal_selected(layout, now_ns);
        ScreenEvent::Selected(row)
    }

    /// The next card in the order shown: built-ins first.
    fn step(&mut self, forward: bool, layout: &ScreenLayout, now_ns: u64) -> Option<ScreenEvent> {
        let order = layout.order();
        let count = order.len();
        if count < 2 {
            return None;
        }
        let at = order.iter().position(|i| *i == self.frame.selected)?;
        let next = order[if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        }];
        self.last_press = None;
        Some(self.select(next, layout, now_ns))
    }
}

#[cfg(test)]
mod tests;
