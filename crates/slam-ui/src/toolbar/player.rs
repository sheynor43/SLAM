//! The toolbar's music player (ADR-0178, ADR-0232). Two views by `general.toolbar_player`:
//! a chip by the clock, whose click opens a card (the playing beatmap's cover dimmed behind
//! its title and artist, a progress bar to click or drag, and the shuffle, previous, play/
//! pause, next, repeat and queue buttons), and a pill in the middle of the bar with a
//! turning disc and the transport buttons, whose click on the text opens a popup under it.
//!
//! The update side ([`Toolbar`]'s player state) turns presses into [`PlayerAction`]s that
//! the application carries out; the draw side ([`PlayerView`]) draws the chip or pill and
//! the popup from a [`NowPlayingFrame`] and the texts and model of a [`NowPlayingText`].
//! Neither allocates once warm; the texts are laid out again (allocating) when the playing
//! track or the model changes.

mod anim;
mod chip;
mod layout;
mod panel;
mod panel_geom;
mod panel_view;
mod snapshot;
mod view;

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::{Shape, ShapeBatch};

pub use self::anim::WidthEase;
pub use self::layout::{ChipParts, PillParts, player_text_widths, row_text_widths};
pub(super) use self::panel::PanelState;
pub use self::panel::{AddMenu, Drag, EDIT_MAX, EditBuf, PanelFrame, PanelHit, Removal, TrackRef};
pub use self::panel_geom::{
    AddMenuGeom, ListKind, PanelGeom, PanelShape, PanelTab, RowSizes, first_row, lines_for,
};
pub use self::panel_view::PanelLabels;
pub use self::snapshot::{
    COLLAGE, OpenPlaylist, PLAYLIST_ROW_SLOTS, PlayerArt, PlayerSnapshot, PlaylistRow,
    QUEUE_ROW_SLOTS, QueueRow, THUMB_SLOTS, playlist_slot, queue_slot,
};
pub(super) use self::view::PlayerView;
use super::{Target, Toolbar, ToolbarEvent, ToolbarLayout};
use crate::menu::Rect;

/// The popup's buttons by number, as [`PlayerFrame::hover`] and `pressed` count them.
pub(super) mod button {
    pub const SHUFFLE: u8 = 0;
    pub const PREVIOUS: u8 = 1;
    pub const PLAY: u8 = 2;
    pub const NEXT: u8 = 3;
    pub const REPEAT: u8 = 4;
    pub const QUEUE: u8 = 5;
    pub const COUNT: usize = 6;
}

/// What a press in the player's popup, or on the pill's buttons, asks the application to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerAction {
    /// Back one track, or to the start of this one.
    Previous,
    PlayPause,
    Next,
    /// Seek to this share of the track, 0 ..= 1: a press on the bar or a drag along it.
    Seek(f32),
    /// The shuffle switch (ADR-0232).
    ToggleShuffle,
    /// The repeat button: off, all, one (ADR-0232).
    CycleRepeat,
    /// The queue button: [`Toolbar::queue_open`] changed.
    ToggleQueue,
    /// A press on the panel that changes nothing in the model (a tab, the source list):
    /// for the click sound.
    PanelClick,
    /// "Add from library": on the song select the selected difficulty joins the queue,
    /// elsewhere the song select opens.
    AddFromLibrary,
    /// "Save as playlist": the application names it and the panel starts its rename.
    SaveAsPlaylist,
    /// Plays the playlist (index in the list) now.
    PlayPlaylist(u16),
    /// "New playlist": an empty one, named by the application, then renamed in the panel.
    PlaylistCreate,
    /// The rename ended: [`Toolbar::take_rename`] has the name.
    PlaylistRename(u16),
    /// The delete was held to the end.
    PlaylistDelete(u16),
    /// The "+" of a playlist: the song select's selected difficulty joins it.
    PlaylistAddSelected(u16),
    /// The menu music's source: a playlist (index), or the library.
    SetSource(Option<u16>),
    /// Takes the row of the queue's "Up next" out.
    QueueRemove(u16),
    /// Drags a row of "Up next" to another place.
    QueueMove {
        from: u16,
        to: u16,
    },
    QueueShuffle,
    QueueClear,
    /// The track joins the playlist (the "add to playlist" menu, ADR-0234).
    PlaylistAddTrack {
        playlist: u16,
        track: TrackRef,
    },
    /// "New playlist" of the menu: one with the track in it; the panel starts its rename.
    PlaylistCreateWith(TrackRef),
    /// Takes track `index` out of the playlist.
    PlaylistRemoveTrack {
        playlist: u16,
        index: u16,
    },
    /// Drags a track of the playlist to another place.
    PlaylistMoveTrack {
        playlist: u16,
        from: u16,
        to: u16,
    },
}

/// What plays, as the draw side shows it; `Copy`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NowPlayingFrame {
    /// Whether there is a track to control.
    pub available: bool,
    /// Whether it is paused.
    pub paused: bool,
    /// Where the track is, milliseconds; 0 when unknown.
    pub position_ms: f32,
    /// How long the track is, milliseconds; 0 when unknown.
    pub length_ms: f32,
    /// How much the popup's glow flares on the music's beat, 0 to 1; `None` when the
    /// beat of what plays is not known (the glow then breathes with the clock).
    pub beat: Option<f32>,
    /// The star rating of what plays: the outline and the glow take its colour, easing
    /// to it when it changes (ADR-0191); the accent when unknown.
    pub stars: Option<f32>,
}

impl NowPlayingFrame {
    /// How far into the track, 0 ..= 1.
    pub fn progress(&self) -> f32 {
        if self.length_ms > 0.0 {
            (self.position_ms / self.length_ms).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// The texts of the playing track and the player's model; cloning it shares both.
#[derive(Clone, Debug)]
pub struct NowPlayingText {
    /// Changes with the track: the draw side lays the texts out again when it does.
    pub key: u64,
    pub title: Arc<str>,
    pub artist: Arc<str>,
    /// Widths of the title and the artist at the design size ([`player_text_widths`]),
    /// for the chip's and the pill's layout; no title and the width of the "nothing is
    /// playing" line when nothing plays.
    pub widths: [f32; 2],
    /// Width of the popup's subtitle (artist, dot and source) at the design size.
    pub subtitle: f32,
    /// The player's size multiplier and the pill's position as shown, easing to the
    /// settings' (ADR-0233); a zero multiplier is the theme's.
    pub look: [f32; 2],
    /// The queue, the playlists, shuffle, repeat and the source (ADR-0232).
    pub model: Arc<PlayerSnapshot>,
}

impl Default for NowPlayingText {
    /// Nothing playing. Every default shares one empty model, so replacing a default
    /// (the snapshot's, on the first tick) frees nothing.
    fn default() -> Self {
        static EMPTY: std::sync::LazyLock<Arc<PlayerSnapshot>> =
            std::sync::LazyLock::new(|| Arc::new(PlayerSnapshot::default()));
        Self {
            key: 0,
            title: Arc::default(),
            artist: Arc::default(),
            widths: [0.0; 2],
            subtitle: 0.0,
            look: [0.0, 0.5],
            model: Arc::clone(&EMPTY),
        }
    }
}

/// The open popup as the draw side sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerFrame {
    pub since_ns: u64,
    /// The button under the pointer, numbered as in [`button`].
    pub hover: Option<u8>,
    /// The button held down, same numbering.
    pub pressed: Option<u8>,
    /// The pointer is over the progress bar.
    pub bar_hover: bool,
    /// The bar is being dragged.
    pub seeking: bool,
    /// The queue button is on.
    pub queue_open: bool,
    /// The panel's state.
    pub panel: PanelFrame,
}

/// The open popup on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PlayerOpen {
    since_ns: u64,
    hover: Option<u8>,
    pressed: Option<u8>,
    bar_hover: bool,
    seeking: bool,
}

/// Where the popup's parts are. The card has a header and six buttons; the pill's popup a
/// disc and no buttons (the pill has them); rectangles a view has not are empty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerRects {
    pub popup: Rect,
    /// The card's cover header.
    pub header: Rect,
    /// The pill popup's disc.
    pub disc: Rect,
    /// Where the title goes: room for two lines, the last on the artist's.
    pub title: Rect,
    /// The artist and the source.
    pub artist: Rect,
    /// The progress bar's track.
    pub bar: Rect,
    /// The times under the bar's ends.
    pub elapsed: Rect,
    pub total: Rect,
    /// Shuffle, previous, play/pause, next, repeat, queue.
    pub buttons: [Rect; button::COUNT],
}

impl PlayerRects {
    /// The bar's area for the pointer: taller than the track, which is thin.
    fn bar_hit(&self, slack: f32) -> Rect {
        Rect {
            x: self.bar.x,
            y: self.bar.y - slack,
            width: self.bar.width,
            height: self.bar.height + 2.0 * slack,
        }
    }

    /// The button under the point.
    fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        self.buttons.iter().position(|b| b.contains(x, y))
    }
}

/// The action of the popup's button `index`.
fn button_action(index: u8) -> Option<PlayerAction> {
    Some(match index {
        button::SHUFFLE => PlayerAction::ToggleShuffle,
        button::PREVIOUS => PlayerAction::Previous,
        button::PLAY => PlayerAction::PlayPause,
        button::NEXT => PlayerAction::Next,
        button::REPEAT => PlayerAction::CycleRepeat,
        button::QUEUE => PlayerAction::ToggleQueue,
        _ => return None,
    })
}

impl Toolbar {
    /// Whether the player's popup is open.
    pub fn player_open(&self) -> bool {
        self.player.is_some()
    }

    /// Whether the queue button is on. The queue panel is the next part of ADR-0232: it
    /// follows this.
    pub fn queue_open(&self) -> bool {
        self.queue_open
    }

    /// How far the held delete of a playlist is at `now_ns`, 0 to 1.
    pub fn hold_progress(&self, now_ns: u64) -> f32 {
        match &self.panel.frame.hold {
            Some((_, hold)) if hold.is_held() => hold.progress(now_ns),
            _ => 0.0,
        }
    }

    /// Whether a row of the queue is being dragged.
    pub fn dragging(&self) -> bool {
        self.panel.frame.drag.is_some()
    }

    /// Opens the player's popup; the pin popup closes.
    pub fn show_player(&mut self, now_ns: u64) {
        self.popup = None;
        self.clear_panel_interaction();
        self.player = Some(PlayerOpen {
            since_ns: now_ns,
            hover: None,
            pressed: None,
            bar_hover: false,
            seeking: false,
        });
    }

    /// Closes the player's popup, if open.
    pub fn close_player(&mut self) {
        self.player = None;
        self.clear_panel_interaction();
    }

    /// The popup as the draw side shows it.
    pub(super) fn player_frame(&self) -> Option<PlayerFrame> {
        self.player.map(|p| PlayerFrame {
            since_ns: p.since_ns,
            hover: p.hover,
            pressed: p.pressed,
            bar_hover: p.bar_hover,
            seeking: p.seeking,
            queue_open: self.queue_open,
            panel: self.panel.frame,
        })
    }

    /// The pointer moved: the buttons' hover (the popup's, and the pill's in the bar), and
    /// a drag along the bar.
    pub(super) fn player_pointer(
        &mut self,
        x: f32,
        y: f32,
        layout: &ToolbarLayout,
    ) -> Option<ToolbarEvent> {
        self.pill_hover = layout
            .is_pill()
            .then(|| {
                layout
                    .pill_parts()
                    .buttons
                    .iter()
                    .position(|b| b.contains(x, y))
            })
            .flatten()
            .map(|i| i as u8);
        self.panel_pointer(x, y, layout);
        let player = self.player.as_mut()?;
        let rects = layout.player_rects(0.0);
        player.hover = rects.button_at(x, y).map(|i| i as u8);
        player.bar_hover = rects.bar_hit(layout.scale * 6.0).contains(x, y);
        player
            .seeking
            .then(|| ToolbarEvent::Player(PlayerAction::Seek(layout.seek_fraction(x))))
    }

    /// A press on one of the pill's buttons (previous, play/pause, next, queue): the
    /// action, whatever popup is open. `None` elsewhere.
    pub(super) fn pill_press(
        &mut self,
        x: f32,
        y: f32,
        layout: &ToolbarLayout,
    ) -> Option<ToolbarEvent> {
        if !layout.is_pill() {
            return None;
        }
        let hit = layout
            .pill_parts()
            .buttons
            .iter()
            .position(|b| b.contains(x, y))?;
        self.pill_pressed = Some(hit as u8);
        Some(ToolbarEvent::Player(match hit {
            0 => PlayerAction::Previous,
            1 => PlayerAction::PlayPause,
            2 => PlayerAction::Next,
            _ => {
                self.queue_open = !self.queue_open;
                if !self.queue_open {
                    self.clear_panel_interaction();
                }
                PlayerAction::ToggleQueue
            }
        }))
    }

    /// A press while the popup is open: inside it is the popup's, outside closes it.
    pub(super) fn player_press(
        &mut self,
        x: f32,
        y: f32,
        layout: &ToolbarLayout,
    ) -> Option<ToolbarEvent> {
        let rects = layout.player_rects(0.0);
        if let Some(event) = self.menu_press(x, y, layout) {
            return Some(event);
        }
        if self.panel.frame.rename.is_none() && self.header_hit(x, y, layout) {
            self.panel.frame.pressed = Some(PanelHit::AddHeader);
            self.open_menu(TrackRef::Selected, layout.header_add());
            return Some(ToolbarEvent::Player(PlayerAction::PanelClick));
        }
        if let Some(event) = self.panel_press(x, y, layout) {
            return Some(event);
        }
        if !rects.popup.contains(x, y) {
            return None;
        }
        let player = self.player.as_mut()?;
        let slack = layout.scale * 6.0;
        if rects.bar_hit(slack).contains(x, y) {
            player.seeking = true;
            return Some(ToolbarEvent::Player(PlayerAction::Seek(
                layout.seek_fraction(x),
            )));
        }
        let hit = rects.button_at(x, y);
        player.pressed = hit.map(|i| i as u8);
        let action = hit.and_then(|i| button_action(i as u8));
        if action == Some(PlayerAction::ToggleQueue) {
            self.queue_open = !self.queue_open;
            if !self.queue_open {
                self.clear_panel_interaction();
            }
        }
        Some(action.map_or(ToolbarEvent::Absorbed, ToolbarEvent::Player))
    }

    /// The primary button released: ends a drag along the bar.
    pub(super) fn player_release(&mut self, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        self.pill_pressed = None;
        if let Some(player) = &mut self.player {
            player.seeking = false;
            player.pressed = None;
        }
        self.panel_release(layout)
    }

    /// What a press does when the player's popup is open and the press is outside it.
    pub(super) fn player_outside(&mut self, target: Option<Target>) -> ToolbarEvent {
        self.player = None;
        self.clear_panel_interaction();
        match target {
            // The button of the open popup closes it.
            Some(Target::Player | Target::Clock) | None => ToolbarEvent::ClosePlayer,
            Some(Target::Pin(pin)) => ToolbarEvent::OpenPopup { pin },
            Some(Target::Settings) => ToolbarEvent::OpenSettings,
            Some(Target::Home) => ToolbarEvent::Home,
            Some(Target::Notifications) => ToolbarEvent::OpenNotifications,
            Some(Target::PinMenu) => ToolbarEvent::OpenPinMenu,
        }
    }
}

/// The part of `region` that covers `plate` (centre crop), cut by the plate's rounded edge,
/// at `opacity`.
pub(crate) fn push_cover(
    shapes: &mut ShapeBatch,
    region: AtlasRegion,
    plate: &Shape,
    opacity: f32,
) {
    let (iw, ih) = (region.size.width as f32, region.size.height as f32);
    let [w, h] = plate.size;
    if iw <= 0.0 || ih <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    // Share of the image's width and height the box shows.
    let want = w / h;
    let have = iw / ih;
    let (share_w, share_h) = if have > want {
        (want / have, 1.0)
    } else {
        (1.0, have / want)
    };
    let uv = region.uv;
    let (du, dv) = (uv.u1 - uv.u0, uv.v1 - uv.v0);
    let u0 = uv.u0 + du * (1.0 - share_w) / 2.0;
    let v0 = uv.v0 + dv * (1.0 - share_h) / 2.0;
    let crop = UvRect {
        u0,
        v0,
        u1: u0 + du * share_w,
        v1: v0 + dv * share_h,
    };
    shapes.push_shape(&Shape {
        texture: region.texture,
        uv: crop,
        colour: Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: opacity,
        },
        ..*plate
    });
}

#[cfg(test)]
mod panel_tests;
#[cfg(test)]
mod tests;
