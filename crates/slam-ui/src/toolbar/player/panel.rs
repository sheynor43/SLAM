//! The update side of the player's queue and playlists panel (ADR-0232): the tabs, the
//! scroll, the drag that reorders the queue, the hold that deletes a playlist, the inline
//! rename and the source list. Everything here is `Copy` (the toolbar is) and does not
//! allocate; the model's names and counts come in through [`Toolbar::sync_player`].

use std::sync::Arc;

use super::anim::{ease_in_out, fade_ms};
use super::panel_geom::{ListKind, PanelGeom, PanelShape, PanelTab, first_row};
use super::snapshot::PlayerSnapshot;
use super::{PlayerAction, ToolbarEvent, ToolbarLayout};
use crate::menu::Rect;
use crate::toolbar::Toolbar;
use crate::widgets::edit::{EditBuffer, EditKey, Selection};
use crate::widgets::hold::{HoldAction, HoldConfirm, HoldInput, HoldLayout};

/// The longest playlist name the field takes, in bytes.
pub const EDIT_MAX: usize = 96;
/// Two presses on a name this close are a double click.
const DOUBLE_CLICK_NS: u64 = 400_000_000;
/// Rows per second a drag at the list's edge scrolls.
const EDGE_ROWS_PER_SECOND: f32 = 6.0;

/// The playlist name being typed: a fixed buffer, so that the frame stays `Copy`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EditBuf {
    len: u8,
    bytes: [u8; EDIT_MAX],
    /// The caret and the selection (typing replaces it).
    sel: Selection,
}

impl Default for EditBuf {
    fn default() -> Self {
        EditBuf {
            len: 0,
            bytes: [0; EDIT_MAX],
            sel: Selection::default(),
        }
    }
}

impl std::fmt::Debug for EditBuf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("EditBuf").field(&self.as_str()).finish()
    }
}

impl EditBuffer for EditBuf {
    fn text(&self) -> &str {
        self.as_str()
    }

    fn replace(&mut self, from: usize, to: usize, with: &str) -> bool {
        let len = usize::from(self.len);
        let new = len - (to - from) + with.len();
        if new > EDIT_MAX {
            return false;
        }
        self.bytes.copy_within(to..len, from + with.len());
        self.bytes[from..from + with.len()].copy_from_slice(with.as_bytes());
        self.len = new as u8;
        true
    }
}

impl EditBuf {
    /// `text` cut to the buffer, all selected.
    pub fn selected(text: &str) -> EditBuf {
        let mut buf = EditBuf::default();
        let mut end = text.len().min(EDIT_MAX);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        buf.bytes[..end].copy_from_slice(&text.as_bytes()[..end]);
        buf.len = end as u8;
        buf.key(EditKey::SelectAll);
        buf
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn selection(&self) -> &Selection {
        &self.sel
    }

    /// Types `c` over the selection. Whether it fitted.
    pub fn push(&mut self, c: char) -> bool {
        if c.is_control() {
            return false;
        }
        let mut utf8 = [0u8; 4];
        let mut sel = self.sel;
        let did = sel.insert(self, c.encode_utf8(&mut utf8));
        self.sel = sel;
        did
    }

    /// Backspace: the selection, or the character (`word` for Ctrl: the word) before the
    /// caret.
    pub fn erase(&mut self, word: bool) {
        let mut sel = self.sel;
        sel.erase(self, true, word);
        self.sel = sel;
    }

    /// A key that moves the caret, selects or deletes.
    pub fn key(&mut self, key: EditKey) {
        let mut sel = self.sel;
        key.apply(&mut sel, self);
        self.sel = sel;
    }
}

/// A part of the panel the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelHit {
    Tab(PanelTab),
    Shuffle,
    Clear,
    Remove(u16),
    Handle(u16),
    Row(u16),
    Add,
    Save,
    Play(u16),
    Rename(u16),
    Delete(u16),
    AddMap(u16),
    Name(u16),
    New,
    Source,
    /// An option of the open source list: 0 is the library, then the playlists.
    Option(u16),
    /// The playlist card's back arrow, name, pencil and play (ADR-0234).
    Back,
    HeadName,
    HeadRename,
    HeadPlay,
    /// A track row of the card: the cross, the handle, the rest of the row.
    DetailRemove(u16),
    DetailHandle(u16),
    DetailRow(u16),
    /// The card's held delete and its "add the selected map".
    DetailDelete,
    DetailAdd,
    /// The "+" of a queue row, of the playing row, of the card's header on the song select.
    AddQueue(u16),
    AddNow,
    AddHeader,
    /// An entry of the open "add to playlist" menu: the playlists, then "New playlist".
    MenuItem(u16),
}

impl PanelHit {
    /// The queue or playlist row the part belongs to.
    pub fn row(self) -> Option<u16> {
        match self {
            PanelHit::Remove(i)
            | PanelHit::Handle(i)
            | PanelHit::Row(i)
            | PanelHit::Play(i)
            | PanelHit::Rename(i)
            | PanelHit::Delete(i)
            | PanelHit::AddMap(i)
            | PanelHit::Name(i)
            | PanelHit::DetailRemove(i)
            | PanelHit::DetailHandle(i)
            | PanelHit::DetailRow(i)
            | PanelHit::AddQueue(i) => Some(i),
            _ => None,
        }
    }
}

/// A row of the queue being dragged by its handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub from: u16,
    /// The model's generation the drag began in: the queue moving under it cancels it.
    pub generation: u64,
    /// The pointer's `y`, and how far below the row's top it took hold.
    pub y: f32,
    pub grab: f32,
}

/// Which track a press on a "+" means (ADR-0234).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackRef {
    /// A row of "Up next".
    Queue(u16),
    /// The track that plays.
    Playing,
    /// The map selected on the song select.
    Selected,
}

/// The open "add to playlist" menu: whose track it is for, and the button it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AddMenu {
    pub track: TrackRef,
    pub anchor: Rect,
    /// The model the track was picked in: a queue row index means nothing in another.
    pub generation: u64,
}

/// A row taken out of a list, and when: it goes on drawing while it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Removal {
    pub list: ListKind,
    pub row: u16,
    pub since_ns: u64,
}

/// What the panel looks like this frame; `Copy`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanelFrame {
    pub tab: PanelTab,
    /// The list's scroll, in rows, of each tab.
    /// (the queue, the playlists, then the open playlist's card)
    pub scroll: [f32; 3],
    /// The scroll on show: it eases to `scroll` on the update side, and hit tests read it
    /// too, so the row under the pointer is the row drawn there.
    pub shown: [f32; 3],
    pub hover: Option<PanelHit>,
    pub pressed: Option<PanelHit>,
    pub drag: Option<Drag>,
    /// The "Up next" row taken out, and when: it goes on drawing while it leaves.
    pub removed: Option<Removal>,
    /// The departing row's height at design scale and the count before the change.
    pub(super) removed_height: f32,
    pub(super) removed_count: usize,
    /// The playlist whose delete is held.
    pub hold: Option<(u16, HoldConfirm)>,
    /// The playlist being renamed and its text.
    pub rename: Option<(u16, EditBuf)>,
    pub source_open: bool,
    pub source_first: u16,
    pub on_song_select: bool,
    pub queue_len: u16,
    pub playlists_len: u16,
    /// The playlist whose card is open (ADR-0234), and how many tracks the model has of it.
    pub detail: Option<u16>,
    pub detail_len: u16,
    /// The "add to playlist" menu, and the first entry it shows.
    pub menu: Option<AddMenu>,
    pub menu_first: u16,
}

impl PanelFrame {
    pub fn shape(&self) -> PanelShape {
        PanelShape {
            tab: self.tab,
            queue: usize::from(self.queue_len),
            playlists: usize::from(self.playlists_len),
            add_slot: self.on_song_select,
            source_open: self.source_open,
            detail: self
                .detail
                .map(|index| (index, usize::from(self.detail_len))),
            extra: 0.0,
        }
    }

    pub(super) fn removal_in(&self, shape: &PanelShape) -> Option<Removal> {
        let kind = if shape.detail.is_some() {
            ListKind::Detail
        } else if shape.tab == PanelTab::Queue {
            ListKind::Queue
        } else {
            ListKind::Playlists
        };
        self.removed
            .filter(|r| r.list == kind && shape.rows() + 1 == self.removed_count)
    }

    pub(super) fn geom_for(
        &self,
        layout: &ToolbarLayout,
        shape: &PanelShape,
        model: &PlayerSnapshot,
        now_ns: u64,
    ) -> PanelGeom {
        let gap = self.removal_in(shape).and_then(|r| {
            let ms = fade_ms(&layout.theme, layout.theme.player_remove_ms);
            let progress = crate::anim::progress(
                r.since_ns,
                now_ns,
                if ms > 0.0 {
                    crate::theme::Theme::ns(ms)
                } else {
                    0
                },
            );
            let remaining = match layout.theme.animations {
                crate::theme::Animations::Full => {
                    // Let the row start leaving before the others close its space.
                    let part = layout.theme.player_part_ms.min(ms);
                    let delay = ms - part;
                    let since = r.since_ns.saturating_add(if delay > 0.0 {
                        crate::theme::Theme::ns(delay)
                    } else {
                        0
                    });
                    let collapse = crate::anim::progress(
                        since,
                        now_ns,
                        if part > 0.0 {
                            crate::theme::Theme::ns(part)
                        } else {
                            0
                        },
                    );
                    1.0 - ease_in_out(collapse)
                }
                crate::theme::Animations::Reduced => f32::from(progress < 1.0),
                crate::theme::Animations::Off => 0.0,
            };
            let height = self.removed_height * layout.scale * remaining;
            (height > 0.0).then_some((usize::from(r.row), height))
        });
        layout.panel_geom_for_gap(shape, model, gap)
    }

    /// The list on show: the queue's (0), the playlists' (1) or the open card's (2).
    pub fn list_index(&self) -> usize {
        if self.detail.is_some() {
            2
        } else {
            self.tab.index()
        }
    }

    /// The scroll of the list on show.
    pub fn scroll_now(&self) -> f32 {
        self.scroll[self.list_index()]
    }

    /// The scroll on show of the list on show.
    pub fn shown_now(&self) -> f32 {
        self.shown[self.list_index()]
    }
}

/// The panel's state on the update thread.
#[derive(Clone, Debug, Default)]
pub(in crate::toolbar) struct PanelState {
    pub frame: PanelFrame,
    /// The model the rows' heights come from: shared with the draw side, so a row that
    /// wraps is as tall for a hit as it is drawn (ADR-0233).
    pub model: Arc<PlayerSnapshot>,
    pub rename_done: Option<(u16, EditBuf)>,
    pending_rename: Option<u16>,
    clock_ns: u64,
    tick_ns: Option<u64>,
    last_click: Option<(u16, u64)>,
    generation: u64,
}

impl Toolbar {
    /// Whether the queue panel is showing: the queue button is on and the popup is open.
    pub fn panel_open(&self) -> bool {
        self.queue_open && self.player.is_some()
    }

    /// The tab and the first row in view, for the thumbnails the panel needs; `None` when
    /// the panel is closed.
    pub fn panel_window(&self) -> Option<(PanelTab, usize)> {
        let frame = &self.panel.frame;
        self.panel_open()
            .then(|| (frame.tab, first_row(frame.scroll_now())))
    }

    /// The playlist whose card the panel shows (ADR-0234): the application puts its tracks
    /// in the model.
    pub fn opened_playlist(&self) -> Option<u16> {
        self.panel_open()
            .then_some(self.panel.frame.detail)
            .flatten()
    }

    /// The track the open "add to playlist" menu is for (ADR-0234): the application marks
    /// the playlists that have it.
    pub fn menu_track(&self) -> Option<TrackRef> {
        self.panel.frame.menu.map(|menu| menu.track)
    }

    /// The open card's playlist and the first row in view, for the thumbnails it needs.
    pub fn detail_window(&self) -> Option<(u16, usize)> {
        self.opened_playlist()
            .map(|index| (index, first_row(self.panel.frame.scroll[2])))
    }

    /// Follows the model and the screen: the lengths the lists scroll over, the names a
    /// rename starts from, and whether the song select's selection can be added. Call it
    /// when the model changes and with the screen; it does not allocate.
    pub fn sync_player(&mut self, model: &Arc<PlayerSnapshot>, on_song_select: bool) {
        // The card, a hold and a drag belong to the open panel; the menu to the open popup.
        let (panel_open, popup_open) = (self.panel_open(), self.player.is_some());
        let state = &mut self.panel;
        if !panel_open {
            state.frame.rename = None;
            state.pending_rename = None;
            state.frame.detail = None;
            state.frame.hold = None;
            state.frame.drag = None;
            state.frame.source_open = false;
            state.frame.removed = None;
        }
        if !popup_open {
            state.frame.menu = None;
            state.frame.hover = None;
            state.frame.pressed = None;
        } else if !panel_open
            && !matches!(
                state.frame.hover,
                Some(PanelHit::AddHeader | PanelHit::MenuItem(_))
            )
        {
            state.frame.hover = None;
        }
        if !on_song_select && state.frame.hover == Some(PanelHit::AddHeader) {
            state.frame.hover = None;
        }
        if !Arc::ptr_eq(&state.model, model) {
            state.model = Arc::clone(model);
        }
        let frame = &mut state.frame;
        frame.queue_len = model.queue.len().min(usize::from(u16::MAX)) as u16;
        frame.playlists_len = model.playlists.len().min(usize::from(u16::MAX)) as u16;
        frame.on_song_select = on_song_select;
        if frame
            .detail
            .is_some_and(|i| usize::from(i) >= model.playlists.len())
        {
            frame.detail = None;
        }
        frame.detail_len = frame.detail.map_or(0, |i| {
            model.open_tracks(i).len().min(usize::from(u16::MAX)) as u16
        });
        // A queue row is named by its index: the menu closes when the queue moved under it.
        if let Some(AddMenu {
            track: TrackRef::Queue(i),
            generation,
            ..
        }) = frame.menu
            && (i >= frame.queue_len || generation != model.generation)
        {
            frame.menu = None;
        }
        if let Some((index, _)) = frame.rename
            && usize::from(index) >= model.playlists.len()
        {
            frame.rename = None;
        }
        if let Some(index) = state.pending_rename
            && let Some(row) = model.playlists.get(usize::from(index))
        {
            frame.tab = PanelTab::Playlists;
            // The new playlist is renamed in the list: the card (if one is open) closes.
            frame.detail = None;
            frame.rename = Some((index, EditBuf::selected(&row.name)));
            state.pending_rename = None;
        }
        if state.generation != model.generation {
            state.generation = model.generation;
            if frame.hover.is_some_and(|hit| hit.row().is_some()) {
                frame.hover = None;
            }
            // The queue moved under a drag (a track ended and left it): its row index is
            // stale, so the drag is let go without a move.
            if frame.drag.is_some_and(|d| d.generation != model.generation) {
                frame.drag = None;
            }
        }
        let queue_max = frame.queue_len.saturating_sub(1) as f32;
        let lists_max = f32::from(frame.playlists_len);
        let detail_max = frame.detail_len.saturating_sub(1) as f32;
        for (at, max) in [(0, queue_max), (1, lists_max), (2, detail_max)] {
            frame.scroll[at] = frame.scroll[at].clamp(0.0, max);
            frame.shown[at] = frame.shown[at].clamp(0.0, max);
        }
    }

    /// The panel's parts now, when it is open.
    pub(in crate::toolbar) fn panel_geom(&self, layout: &ToolbarLayout) -> Option<PanelGeom> {
        self.panel_open().then(|| self.geom_of(layout))
    }

    /// The panel's parts, open or not, for the rows of the model in hand.
    fn geom_of(&self, layout: &ToolbarLayout) -> PanelGeom {
        self.panel.frame.geom_for(
            layout,
            &self.panel.frame.shape(),
            &self.panel.model,
            self.panel.clock_ns,
        )
    }

    /// Clamps the scroll of the active tab to what its geometry allows.
    fn clamp_scroll(&mut self, layout: &ToolbarLayout) {
        let geom = self.geom_of(layout);
        let max = geom.max_scroll_in(&geom.sizes(&self.panel.model));
        let frame = &mut self.panel.frame;
        let at = frame.list_index();
        frame.scroll[at] = frame.scroll[at].clamp(0.0, max);
    }

    /// The menu's parts and entry count, when it is open.
    fn menu_geom(&self, layout: &ToolbarLayout) -> Option<(super::panel_geom::AddMenuGeom, usize)> {
        let menu = self.panel.frame.menu?;
        let count = usize::from(self.panel.frame.playlists_len) + 1;
        let geom = self.geom_of(layout);
        Some((geom.add_menu(&menu.anchor, count, layout.window), count))
    }

    /// The entry of the open menu under the point.
    fn menu_item_at(&self, x: f32, y: f32, layout: &ToolbarLayout) -> Option<u16> {
        let (menu, count) = self.menu_geom(layout)?;
        let first =
            usize::from(self.panel.frame.menu_first).min(count.saturating_sub(menu.visible));
        menu.item_at(x, y, first, count).map(|i| i as u16)
    }

    /// Opens the "add to playlist" menu for `track` under `anchor`.
    pub(in crate::toolbar) fn open_menu(&mut self, track: TrackRef, anchor: Rect) {
        let generation = self.panel.model.generation;
        self.panel.frame.menu = Some(AddMenu {
            track,
            anchor,
            generation,
        });
        self.panel.frame.menu_first = 0;
        self.panel.frame.source_open = false;
        self.panel.frame.hover = None;
    }

    /// Whether the menu's playlist `k` already has the track.
    fn menu_has(&self, menu: &AddMenu, k: u16) -> bool {
        let model = &self.panel.model;
        let mask = match menu.track {
            TrackRef::Queue(i) => model
                .queue
                .get(usize::from(i))
                .map_or(0, |r| r.in_playlists),
            TrackRef::Playing => model.playing_in,
            TrackRef::Selected => model.selected_in,
        };
        k < 64 && mask & (1 << k) != 0
    }

    /// A press while the "add to playlist" menu is open: the action of the entry, or the
    /// menu closing. `None` when it is not open.
    pub(in crate::toolbar) fn menu_press(
        &mut self,
        x: f32,
        y: f32,
        layout: &ToolbarLayout,
    ) -> Option<ToolbarEvent> {
        let menu = self.panel.frame.menu?;
        let item = self.menu_item_at(x, y, layout);
        self.panel.frame.menu = None;
        self.panel.frame.hover = None;
        if matches!(menu.track, TrackRef::Queue(_))
            && menu.generation != self.panel.model.generation
        {
            return Some(ToolbarEvent::Absorbed);
        }
        let player = |action| Some(ToolbarEvent::Player(action));
        let Some(k) = item else {
            // A press elsewhere only closes it; so does one on the button it came from.
            return Some(ToolbarEvent::Absorbed);
        };
        if k == self.panel.frame.playlists_len {
            self.panel.pending_rename = Some(k);
            return player(PlayerAction::PlaylistCreateWith(menu.track));
        }
        if self.menu_has(&menu, k) {
            return player(PlayerAction::PanelClick);
        }
        player(PlayerAction::PlaylistAddTrack {
            playlist: k,
            track: menu.track,
        })
    }

    fn hit_at(&self, geom: &PanelGeom, x: f32, y: f32) -> Option<PanelHit> {
        let frame = &self.panel.frame;
        if frame.source_open
            && let Some(index) = geom.option_at(
                x,
                y,
                usize::from(frame.source_first).min(
                    (usize::from(frame.playlists_len) + 1).saturating_sub(geom.options_visible),
                ),
                usize::from(frame.playlists_len) + 1,
            )
        {
            return Some(PanelHit::Option(index as u16));
        }
        if !geom.plate.contains(x, y) {
            return None;
        }
        if frame.detail.is_some() {
            return self.detail_hit(geom, x, y);
        }
        for tab in [PanelTab::Queue, PanelTab::Playlists] {
            if geom.tabs[tab.index()].contains(x, y) {
                return Some(PanelHit::Tab(tab));
            }
        }
        let scroll = frame.shown_now();
        let sizes = geom.sizes(&self.panel.model);
        match frame.tab {
            PanelTab::Queue => {
                if geom.shuffle.contains(x, y) {
                    return Some(PanelHit::Shuffle);
                }
                if geom.clear.contains(x, y) {
                    return Some(PanelHit::Clear);
                }
                if geom.add.contains(x, y) {
                    return Some(PanelHit::Add);
                }
                if geom.save.contains(x, y) {
                    return Some(PanelHit::Save);
                }
                if self.panel.model.playing && geom.playing_row(true).add.contains(x, y) {
                    return Some(PanelHit::AddNow);
                }
                let at = geom.row_at_in(&sizes, x, y, scroll)?;
                let parts = geom.queue_row(geom.row_in(&sizes, at, scroll));
                let at = at as u16;
                Some(if parts.close.contains(x, y) {
                    PanelHit::Remove(at)
                } else if parts.add.contains(x, y) {
                    PanelHit::AddQueue(at)
                } else if parts.handle.contains(x, y) {
                    PanelHit::Handle(at)
                } else {
                    PanelHit::Row(at)
                })
            }
            PanelTab::Playlists => {
                if geom.source.contains(x, y) {
                    return Some(PanelHit::Source);
                }
                let at = geom.row_at_in(&sizes, x, y, scroll)?;
                if at == usize::from(frame.playlists_len) {
                    return Some(PanelHit::New);
                }
                let parts =
                    geom.playlist_row(geom.row_in(&sizes, at, scroll), frame.on_song_select);
                let at = at as u16;
                Some(if parts.play.contains(x, y) {
                    PanelHit::Play(at)
                } else if parts.delete.contains(x, y) {
                    PanelHit::Delete(at)
                } else if parts.rename.contains(x, y) {
                    PanelHit::Rename(at)
                } else if frame.on_song_select && parts.add.contains(x, y) {
                    PanelHit::AddMap(at)
                } else if parts.text.contains(x, y) {
                    PanelHit::Name(at)
                } else {
                    PanelHit::Row(at)
                })
            }
        }
    }

    /// The part of a playlist's card under the point.
    fn detail_hit(&self, geom: &PanelGeom, x: f32, y: f32) -> Option<PanelHit> {
        let frame = &self.panel.frame;
        if geom.back.contains(x, y) {
            return Some(PanelHit::Back);
        }
        if geom.head_play.contains(x, y) {
            return Some(PanelHit::HeadPlay);
        }
        if geom.head_rename.contains(x, y) {
            return Some(PanelHit::HeadRename);
        }
        if geom.head_text.contains(x, y) {
            return Some(PanelHit::HeadName);
        }
        if geom.foot_delete.contains(x, y) {
            return Some(PanelHit::DetailDelete);
        }
        if frame.on_song_select && geom.foot_add.contains(x, y) {
            return Some(PanelHit::DetailAdd);
        }
        let sizes = geom.sizes(&self.panel.model);
        let at = geom.row_at_in(&sizes, x, y, frame.shown[2])?;
        let parts = geom.detail_row(geom.row_in(&sizes, at, frame.shown[2]));
        let at = at as u16;
        Some(if parts.close.contains(x, y) {
            PanelHit::DetailRemove(at)
        } else if parts.handle.contains(x, y) {
            PanelHit::DetailHandle(at)
        } else {
            PanelHit::DetailRow(at)
        })
    }

    /// The pointer moved: the panel's hover, a drag in progress, a hold's leaving.
    pub(in crate::toolbar) fn panel_pointer(&mut self, x: f32, y: f32, layout: &ToolbarLayout) {
        let menu_item = self.menu_item_at(x, y, layout).map(PanelHit::MenuItem);
        if self.panel.frame.menu.is_some() {
            self.panel.frame.hover = menu_item;
            return;
        }
        let header = self.header_hit(x, y, layout).then_some(PanelHit::AddHeader);
        let Some(geom) = self.panel_geom(layout) else {
            self.panel.frame.hover = header;
            return;
        };
        let hit = self.hit_at(&geom, x, y).or(header);
        let now = self.panel.clock_ns;
        let sizes = geom.sizes(&self.panel.model);
        let frame = &mut self.panel.frame;
        frame.hover = hit;
        if let Some(drag) = &mut frame.drag {
            drag.y = y;
        }
        if let Some((index, hold)) = &mut frame.hold {
            let rect = if frame.detail.is_some() {
                geom.foot_delete
            } else {
                geom.playlist_row(
                    geom.row_in(&sizes, usize::from(*index), frame.shown[1]),
                    frame.on_song_select,
                )
                .delete
            };
            hold.input(
                HoldInput::PointerMove { x, y },
                &HoldLayout {
                    bounds: rect,
                    scale: layout.scale,
                },
                now,
            );
        }
    }

    /// Whether the point is on the "+" in the player's header, which is there on the song
    /// select (ADR-0234).
    pub(in crate::toolbar) fn header_hit(&self, x: f32, y: f32, layout: &ToolbarLayout) -> bool {
        self.player.is_some()
            && self.panel.frame.on_song_select
            && layout.header_add().contains(x, y)
    }

    fn begin_removal(&mut self, geom: &PanelGeom, row: u16) {
        let sizes = geom.sizes(&self.panel.model);
        let frame = &mut self.panel.frame;
        frame.removed_height = sizes.height(usize::from(row)) / geom.scale;
        frame.removed_count = sizes.rows();
        frame.removed = Some(Removal {
            list: sizes.kind(),
            row,
            since_ns: self.panel.clock_ns,
        });
        frame.hover = None;
    }

    /// A press on the panel: the event when it is on it, `None` outside.
    pub(in crate::toolbar) fn panel_press(
        &mut self,
        x: f32,
        y: f32,
        layout: &ToolbarLayout,
    ) -> Option<ToolbarEvent> {
        let geom = self.panel_geom(layout)?;
        let renaming = self.panel.frame.rename;
        let hit = self.hit_at(&geom, x, y);
        // A press anywhere but on the field being typed in ends the typing, and is all it
        // does.
        if let Some((index, _)) = renaming
            && hit != Some(PanelHit::Name(index))
            && hit != Some(PanelHit::HeadName)
        {
            return self.finish_rename();
        }
        if self.panel.frame.source_open && !matches!(hit, Some(PanelHit::Option(_))) {
            self.panel.frame.source_open = false;
            if hit != Some(PanelHit::Source) {
                return Some(ToolbarEvent::Absorbed);
            }
            return Some(ToolbarEvent::Player(PlayerAction::PanelClick));
        }
        let Some(hit) = hit else {
            return geom.plate.contains(x, y).then_some(ToolbarEvent::Absorbed);
        };
        let now = self.panel.clock_ns;
        let model_playlists = self.panel.frame.playlists_len;
        self.panel.frame.pressed = Some(hit);
        let player = |action| Some(ToolbarEvent::Player(action));
        match hit {
            PanelHit::Tab(tab) => {
                self.panel.frame.tab = tab;
                self.clamp_scroll(layout);
                player(PlayerAction::PanelClick)
            }
            PanelHit::Shuffle => player(PlayerAction::QueueShuffle),
            PanelHit::Clear => player(PlayerAction::QueueClear),
            PanelHit::Remove(index) => {
                self.begin_removal(&geom, index);
                player(PlayerAction::QueueRemove(index))
            }
            PanelHit::Handle(index) => {
                let sizes = geom.sizes(&self.panel.model);
                let row = geom.row_in(&sizes, usize::from(index), self.panel.frame.shown[0]);
                self.panel.frame.drag = Some(Drag {
                    from: index,
                    generation: self.panel.generation,
                    y,
                    grab: y - row.y,
                });
                Some(ToolbarEvent::Absorbed)
            }
            PanelHit::Row(index) => {
                if self.panel.frame.tab == PanelTab::Playlists {
                    self.open_detail(index);
                    return player(PlayerAction::PanelClick);
                }
                Some(ToolbarEvent::Absorbed)
            }
            PanelHit::Add => player(PlayerAction::AddFromLibrary),
            PanelHit::Save => {
                self.panel.pending_rename = Some(model_playlists);
                player(PlayerAction::SaveAsPlaylist)
            }
            PanelHit::Play(index) => player(PlayerAction::PlayPlaylist(index)),
            PanelHit::Rename(index) => {
                self.panel.pending_rename = Some(index);
                player(PlayerAction::PanelClick)
            }
            PanelHit::Delete(index) => {
                let mut hold = HoldConfirm::new(&layout.theme);
                let sizes = geom.sizes(&self.panel.model);
                let rect = geom
                    .playlist_row(
                        geom.row_in(&sizes, usize::from(index), self.panel.frame.shown[1]),
                        self.panel.frame.on_song_select,
                    )
                    .delete;
                hold.input(
                    HoldInput::PointerPress { x, y },
                    &HoldLayout {
                        bounds: rect,
                        scale: layout.scale,
                    },
                    now,
                );
                self.panel.frame.hold = Some((index, hold));
                Some(ToolbarEvent::Absorbed)
            }
            PanelHit::AddMap(index) => player(PlayerAction::PlaylistAddSelected(index)),
            PanelHit::Name(index) => {
                // The card opens at once; a playlist is renamed with its pencil or in the
                // card.
                self.open_detail(index);
                player(PlayerAction::PanelClick)
            }
            PanelHit::New => {
                self.panel.pending_rename = Some(model_playlists);
                player(PlayerAction::PlaylistCreate)
            }
            PanelHit::Source => {
                self.panel.frame.source_open = true;
                self.panel.frame.source_first = 0;
                player(PlayerAction::PanelClick)
            }
            PanelHit::Option(index) => {
                self.panel.frame.source_open = false;
                player(PlayerAction::SetSource(index.checked_sub(1)))
            }
            PanelHit::Back => {
                self.close_detail();
                player(PlayerAction::PanelClick)
            }
            PanelHit::HeadName => {
                let Some(index) = self.panel.frame.detail else {
                    return Some(ToolbarEvent::Absorbed);
                };
                let double = self
                    .panel
                    .last_click
                    .is_some_and(|(i, at)| i == index && now.saturating_sub(at) < DOUBLE_CLICK_NS);
                self.panel.last_click = Some((index, now));
                if double {
                    self.panel.last_click = None;
                    self.start_detail_rename();
                }
                Some(ToolbarEvent::Absorbed)
            }
            PanelHit::HeadRename => {
                self.start_detail_rename();
                player(PlayerAction::PanelClick)
            }
            PanelHit::HeadPlay => self
                .panel
                .frame
                .detail
                .and_then(|index| player(PlayerAction::PlayPlaylist(index))),
            PanelHit::DetailRemove(index) => {
                let playlist = self.panel.frame.detail?;
                self.begin_removal(&geom, index);
                player(PlayerAction::PlaylistRemoveTrack { playlist, index })
            }
            PanelHit::DetailHandle(index) => {
                let sizes = geom.sizes(&self.panel.model);
                let row = geom.row_in(&sizes, usize::from(index), self.panel.frame.shown[2]);
                self.panel.frame.drag = Some(Drag {
                    from: index,
                    generation: self.panel.generation,
                    y,
                    grab: y - row.y,
                });
                Some(ToolbarEvent::Absorbed)
            }
            PanelHit::DetailRow(_) | PanelHit::MenuItem(_) => Some(ToolbarEvent::Absorbed),
            PanelHit::DetailDelete => {
                let index = self.panel.frame.detail?;
                let mut hold = HoldConfirm::new(&layout.theme);
                hold.input(
                    HoldInput::PointerPress { x, y },
                    &HoldLayout {
                        bounds: geom.foot_delete,
                        scale: layout.scale,
                    },
                    now,
                );
                self.panel.frame.hold = Some((index, hold));
                Some(ToolbarEvent::Absorbed)
            }
            PanelHit::DetailAdd => self
                .panel
                .frame
                .detail
                .and_then(|index| player(PlayerAction::PlaylistAddSelected(index))),
            PanelHit::AddQueue(index) => {
                let sizes = geom.sizes(&self.panel.model);
                let row = geom.row_in(&sizes, usize::from(index), self.panel.frame.shown[0]);
                self.open_menu(TrackRef::Queue(index), geom.queue_row(row).add);
                player(PlayerAction::PanelClick)
            }
            PanelHit::AddNow => {
                self.open_menu(TrackRef::Playing, geom.playing_row(true).add);
                player(PlayerAction::PanelClick)
            }
            PanelHit::AddHeader => {
                self.open_menu(TrackRef::Selected, layout.header_add());
                player(PlayerAction::PanelClick)
            }
        }
    }

    /// Opens the card of playlist `index` (ADR-0234).
    fn open_detail(&mut self, index: u16) {
        let frame = &mut self.panel.frame;
        frame.removed = None;
        frame.detail = Some(index);
        frame.detail_len = self.panel.model.open_tracks(index).len() as u16;
        frame.scroll[2] = 0.0;
        frame.shown[2] = 0.0;
        frame.rename = None;
        frame.hold = None;
        frame.drag = None;
        frame.source_open = false;
        frame.menu = None;
        frame.hover = None;
    }

    /// Back to the tabs.
    fn close_detail(&mut self) {
        let frame = &mut self.panel.frame;
        if frame.removed.is_some_and(|r| r.list == ListKind::Detail) {
            frame.removed = None;
        }
        frame.detail = None;
        frame.rename = None;
        frame.hold = None;
        frame.drag = None;
        frame.hover = None;
    }

    /// The name of the open card goes into the field, all selected.
    fn start_detail_rename(&mut self) {
        let Some(index) = self.panel.frame.detail else {
            return;
        };
        if let Some(row) = self.panel.model.playlists.get(usize::from(index)) {
            self.panel.frame.rename = Some((index, EditBuf::selected(&row.name)));
        }
    }

    /// The button released: a drag drops, a hold lets go.
    pub(in crate::toolbar) fn panel_release(
        &mut self,
        layout: &ToolbarLayout,
    ) -> Option<ToolbarEvent> {
        let now = self.panel.clock_ns;
        let frame = &mut self.panel.frame;
        frame.pressed = None;
        if let Some((_, hold)) = &mut frame.hold {
            hold.input(
                HoldInput::PointerRelease,
                &HoldLayout {
                    bounds: Rect::default(),
                    scale: layout.scale,
                },
                now,
            );
        }
        let drag = frame.drag.take()?;
        let geom = frame.geom_for(
            layout,
            &frame.shape(),
            &self.panel.model,
            self.panel.clock_ns,
        );
        let to = geom.drop_slot_in(
            &geom.sizes(&self.panel.model),
            drag.y,
            drag.grab,
            frame.shown_now(),
            usize::from(drag.from),
        ) as u16;
        if to == drag.from {
            return None;
        }
        Some(ToolbarEvent::Player(match frame.detail {
            Some(playlist) => PlayerAction::PlaylistMoveTrack {
                playlist,
                from: drag.from,
                to,
            },
            None => PlayerAction::QueueMove {
                from: drag.from,
                to,
            },
        }))
    }

    /// The row a drag in progress would drop at.
    pub fn drag_slot(&self, layout: &ToolbarLayout) -> Option<(u16, u16)> {
        let frame = &self.panel.frame;
        let drag = frame.drag?;
        let geom = frame.geom_for(
            layout,
            &frame.shape(),
            &self.panel.model,
            self.panel.clock_ns,
        );
        let to = geom.drop_slot_in(
            &geom.sizes(&self.panel.model),
            drag.y,
            drag.grab,
            frame.shown_now(),
            usize::from(drag.from),
        );
        Some((drag.from, to as u16))
    }

    /// The wheel over the panel: whether it took it. `lines` positive scroll towards the end.
    pub(in crate::toolbar) fn panel_scroll(
        &mut self,
        lines: f32,
        x: f32,
        y: f32,
        layout: &ToolbarLayout,
    ) -> bool {
        if let Some((menu, count)) = self.menu_geom(layout)
            && menu.rect.contains(x, y)
        {
            let max = count.saturating_sub(menu.visible);
            let first = i32::from(self.panel.frame.menu_first) + lines.signum() as i32;
            self.panel.frame.menu_first = first.clamp(0, max as i32) as u16;
            return true;
        }
        let Some(geom) = self.panel_geom(layout) else {
            return false;
        };
        if self.panel.frame.source_open && geom.options.contains(x, y) {
            let count = usize::from(self.panel.frame.playlists_len) + 1;
            let max = count.saturating_sub(geom.options_visible);
            let step = lines.signum() as i32;
            let first = i32::from(self.panel.frame.source_first) + step;
            self.panel.frame.source_first = first.clamp(0, max as i32) as u16;
            return true;
        }
        if !geom.plate.contains(x, y) {
            return false;
        }
        if geom.list.contains(x, y) {
            let max = geom.max_scroll_in(&geom.sizes(&self.panel.model));
            let frame = &mut self.panel.frame;
            let at = frame.list_index();
            frame.scroll[at] = (frame.scroll[at] + lines).clamp(0.0, max);
            // The menu hangs on a row that moved.
            frame.menu = None;
            frame.hover = None;
        }
        true
    }

    /// A character typed while a playlist is renamed.
    pub(in crate::toolbar) fn panel_type(&mut self, c: char) -> bool {
        match &mut self.panel.frame.rename {
            Some((_, buf)) => {
                buf.push(c);
                true
            }
            None => false,
        }
    }

    /// Backspace (`word` for Ctrl+Backspace) while a playlist is renamed.
    pub(in crate::toolbar) fn panel_erase(&mut self, word: bool) -> bool {
        match &mut self.panel.frame.rename {
            Some((_, buf)) => {
                buf.erase(word);
                true
            }
            None => false,
        }
    }

    /// A key that moves the caret or selects while a playlist is renamed.
    pub(in crate::toolbar) fn panel_edit(&mut self, key: EditKey) -> bool {
        match &mut self.panel.frame.rename {
            Some((_, buf)) => {
                buf.key(key);
                true
            }
            None => false,
        }
    }

    /// Enter in the rename field: commits it.
    pub(in crate::toolbar) fn panel_commit(&mut self) -> Option<ToolbarEvent> {
        self.panel.frame.rename?;
        Some(self.finish_rename().unwrap_or(ToolbarEvent::Absorbed))
    }

    /// Ends the rename: a name was typed, the application takes it with
    /// [`Toolbar::take_rename`]. An empty text leaves the name as it was.
    fn finish_rename(&mut self) -> Option<ToolbarEvent> {
        let (index, buf) = self.panel.frame.rename.take()?;
        if buf.is_empty() {
            return Some(ToolbarEvent::Absorbed);
        }
        self.panel.rename_done = Some((index, buf));
        Some(ToolbarEvent::Player(PlayerAction::PlaylistRename(index)))
    }

    /// The name typed for the playlist the last `PlaylistRename` action named.
    pub fn take_rename(&mut self) -> Option<(usize, String)> {
        let (index, buf) = self.panel.rename_done.take()?;
        Some((usize::from(index), buf.as_str().to_owned()))
    }

    /// Whether a playlist's name is being typed.
    pub fn is_renaming(&self) -> bool {
        self.panel_open() && self.panel.frame.rename.is_some()
    }

    /// Drops the transient input state when the panel or its popup closes.
    pub(in crate::toolbar) fn clear_panel_interaction(&mut self) {
        self.panel.frame.rename = None;
        self.panel.pending_rename = None;
        self.panel.frame.hover = None;
        self.panel.frame.pressed = None;
        self.panel.frame.menu = None;
        self.panel.frame.source_open = false;
        self.panel.frame.hold = None;
        self.panel.frame.drag = None;
        self.panel.frame.removed = None;
    }

    /// Escape in the panel: drops a rename or closes the source list. Whether it did.
    pub(in crate::toolbar) fn panel_back(&mut self) -> bool {
        let frame = &mut self.panel.frame;
        if frame.rename.take().is_some() {
            return true;
        }
        if frame.menu.take().is_some() {
            frame.hover = None;
            return true;
        }
        if std::mem::take(&mut frame.source_open) {
            return true;
        }
        if frame.detail.is_some() {
            self.close_detail();
            return true;
        }
        false
    }

    /// Sets the clock presses are timed by when [`Toolbar::tick`] is not called.
    pub fn set_clock(&mut self, now_ns: u64) {
        self.panel.clock_ns = now_ns;
    }

    /// Time passes: the panel's clock (what presses are timed by), a hold that fills, a drag
    /// at the list's edge that scrolls, and the leaving row that is gone. Returns the delete
    /// a hold confirmed.
    pub fn tick(&mut self, now_ns: u64, layout: &ToolbarLayout) -> Option<ToolbarEvent> {
        let state = &mut self.panel;
        state.clock_ns = now_ns;
        let dt = state.tick_ns.map_or(0.0, |last| {
            now_ns.saturating_sub(last).min(100_000_000) as f32 / 1e9
        });
        state.tick_ns = Some(now_ns);
        if !(self.queue_open && self.player.is_some()) {
            let state = &mut self.panel;
            state.frame.shown = state.frame.scroll;
            state.frame.drag = None;
            state.frame.hold = None;
            state.frame.source_open = false;
            state.frame.pressed = None;
            return None;
        }
        let ms = fade_ms(&layout.theme, layout.theme.player_remove_ms);
        if let Some(removal) = self.panel.frame.removed
            && (ms <= 0.0 || now_ns.saturating_sub(removal.since_ns) >= crate::theme::Theme::ns(ms))
        {
            self.panel.frame.removed = None;
        }
        let geom = self.geom_of(layout);
        let off = layout.theme.animations != crate::theme::Animations::Full;
        let frame = &mut self.panel.frame;
        for (shown, to) in frame.shown.iter_mut().zip(frame.scroll) {
            if off || (*shown - to).abs() < 0.002 {
                *shown = to;
            } else {
                *shown = to
                    + (*shown - to)
                        * (-dt / (layout.theme.player_part_ms.max(1.0) / 1000.0 / 4.6)).exp();
            }
        }
        if let Some(drag) = self.panel.frame.drag {
            let frame = &mut self.panel.frame;
            let edge = geom.row_h / 2.0;
            let max = geom.max_scroll_in(&geom.sizes(&self.panel.model));
            let at = frame.list_index();
            if drag.y < geom.list.y + edge {
                frame.scroll[at] = (frame.scroll[at] - EDGE_ROWS_PER_SECOND * dt).clamp(0.0, max);
            } else if drag.y > geom.list.y + geom.list.height - edge {
                frame.scroll[at] = (frame.scroll[at] + EDGE_ROWS_PER_SECOND * dt).clamp(0.0, max);
            }
        }
        if let Some((index, mut hold)) = self.panel.frame.hold {
            if hold.update(now_ns) == Some(HoldAction::Confirmed) {
                self.panel.frame.hold = None;
                // The playlist leaves its row in the list; a card of it closes.
                if self.panel.frame.detail.is_some() {
                    self.close_detail();
                }
                let geom = self.geom_of(layout);
                self.begin_removal(&geom, index);
                return Some(ToolbarEvent::Player(PlayerAction::PlaylistDelete(index)));
            }
            self.panel.frame.hold = if !hold.is_held() && hold.progress(now_ns) <= 0.0 {
                None
            } else {
                Some((index, hold))
            };
        }
        None
    }
}
