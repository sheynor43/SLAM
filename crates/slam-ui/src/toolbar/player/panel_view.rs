//! The draw side of the player's queue and playlists panel (ADR-0232): tabs, the rows with
//! their handle, thumbnail and texts, the drag that lifts a row while the others part, the
//! removal that slides a row away, the playlists with their collages, and the source list.
//! Does not allocate once the texts are laid out; texts are laid out again (allocating) when
//! the model, the scale or the typed name changes.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{Clip, GlyphCache};

use super::anim::{approach, ease_in_out, fade_ms, motion_ms, popup_pose, popup_shown, popup_step};
use super::panel::{AddMenu, EditBuf, PanelFrame, PanelHit, Removal, TrackRef};
use super::panel_geom::{
    ListKind, PanelGeom, PanelShape, PanelTab, QueueRowParts, RowSizes, design, first_row,
};
use super::snapshot::{
    COLLAGE, PlayerArt, PlayerSnapshot, PlaylistRow, QueueRow, playlist_slot, queue_slot,
};
use super::{NowPlayingFrame, NowPlayingText, PlayerFrame, ToolbarLayout, push_cover};
use crate::anim::ease_out_cubic;
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::{self, Icon};
use crate::theme::{Animations, Theme, faded, typography};
use crate::typing::TypeFeedback;
use crate::widgets::edit_line::EditLineView;
use crate::widgets::hold::{HoldShape, HoldView};
use crate::widgets::{Selection, follow, push_left, push_right, push_shadow, rounded};

/// A name not drawn for this long was put away: the next one drawn starts anew.
const EDIT_GONE_NS: u64 = 100_000_000;

/// The panel's own texts, localised.
#[derive(Clone, Debug, Default)]
pub struct PanelLabels {
    pub tab_queue: String,
    pub tab_playlists: String,
    pub now_playing: String,
    pub up_next: String,
    pub shuffle: String,
    pub clear: String,
    pub add_library: String,
    pub save_playlist: String,
    pub new_playlist: String,
    pub new_playlist_hint: String,
    pub menu_music_plays: String,
    pub source_library: String,
    pub queue_empty: String,
    /// The playlist card (ADR-0234).
    pub back: String,
    pub play: String,
    pub rename_tip: String,
    pub delete_tip: String,
    pub add_to_playlist: String,
    pub delete_playlist: String,
    pub add_selected_map: String,
    pub detail_empty: String,
}

impl PanelLabels {
    /// The labels in the language of `localizer`.
    pub fn from_localizer(localizer: &crate::i18n::Localizer) -> PanelLabels {
        let text = |key: &str| localizer.format(key, None).into_owned();
        PanelLabels {
            tab_queue: text("player-queue-tab-queue"),
            tab_playlists: text("player-queue-tab-playlists"),
            now_playing: text("player-queue-now-playing"),
            up_next: text("player-queue-up-next"),
            shuffle: text("player-queue-shuffle"),
            clear: text("player-queue-clear"),
            add_library: text("player-queue-add-library"),
            save_playlist: text("player-queue-save-playlist"),
            new_playlist: text("player-playlists-new"),
            new_playlist_hint: text("player-playlists-new-hint"),
            menu_music_plays: text("player-playlists-source"),
            source_library: text("player-playlists-source-library"),
            queue_empty: text("player-queue-empty"),
            back: text("player-detail-back"),
            play: text("player-detail-play"),
            rename_tip: text("player-playlist-rename"),
            delete_tip: text("player-playlist-delete"),
            add_to_playlist: text("player-playlist-add"),
            delete_playlist: text("player-playlist-delete-hold"),
            add_selected_map: text("player-playlist-add-selected"),
            detail_empty: text("player-detail-empty"),
        }
    }
}

/// Rows whose drag offsets are smoothed; later ones jump.
const SHIFT_ROWS: usize = 64;

/// Room a row's texts start with: a title or artist this long, in this many lines, is laid
/// out without allocating.
const ROW_TEXT_BYTES: usize = 128;
const ROW_TEXT_LINES: usize = 3;

/// The texts of a queue row.
struct RowText {
    stamp: u64,
    scale: f32,
    /// The width the texts wrap to; 0 for one line.
    width: f32,
    title: Line,
    artist: Line,
    length: Line,
}

impl RowText {
    fn new() -> RowText {
        RowText {
            stamp: u64::MAX,
            scale: 0.0,
            width: -1.0,
            title: Line::new(""),
            artist: Line::new(""),
            length: Line::new(""),
        }
    }

    /// A row with room for ordinary texts, made when the model grows (not when a row first
    /// scrolls into view), so that showing it does not allocate.
    fn reserved() -> RowText {
        RowText {
            title: Line::with_capacity(ROW_TEXT_BYTES, ROW_TEXT_LINES),
            artist: Line::with_capacity(ROW_TEXT_BYTES, ROW_TEXT_LINES),
            length: Line::with_capacity(8, 1),
            ..RowText::new()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn follow(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        width: f32,
        stamp: u64,
        title: &str,
        artist: &str,
        length_ms: u32,
    ) {
        if self.stamp == stamp && self.scale == scale && self.width == width {
            return;
        }
        self.stamp = stamp;
        self.scale = scale;
        self.width = width;
        for (line, text) in [(&mut self.title, title), (&mut self.artist, artist)] {
            line.text.clear();
            line.text.push_str(text);
        }
        // The title a step up from the artist; long ones wrap (ADR-0233).
        let heading = theme.semibold_face(typography::LG * scale);
        let sub = theme.regular_face(typography::MD * scale);
        if width > 0.0 {
            type_setter.lay_out_wrapped(&mut self.title, heading, width);
            type_setter.lay_out_wrapped(&mut self.artist, sub, width);
        } else {
            type_setter.lay_out_face(&mut self.title, heading);
            type_setter.lay_out_face(&mut self.artist, sub);
        }
        self.length.text.clear();
        if length_ms > 0 {
            let secs = length_ms / 1000;
            let _ = write!(self.length.text, "{}:{:02}", secs / 60, secs % 60);
        }
        type_setter.lay_out_face(&mut self.length, theme.regular_face(typography::SM * scale));
    }
}

/// The texts of a playlist row and of its option in the source list.
struct ListText {
    stamp: u64,
    scale: f32,
    width: f32,
    name: Line,
    detail: Line,
    option: Line,
    /// The name in one line, for the playlist card's header (ADR-0234).
    head: Line,
}

impl ListText {
    fn new() -> ListText {
        ListText {
            stamp: u64::MAX,
            scale: 0.0,
            width: -1.0,
            name: Line::new(""),
            detail: Line::new(""),
            option: Line::new(""),
            head: Line::new(""),
        }
    }

    /// A row with room for ordinary texts, made when the model grows.
    fn reserved() -> ListText {
        ListText {
            name: Line::with_capacity(ROW_TEXT_BYTES, ROW_TEXT_LINES),
            detail: Line::with_capacity(ROW_TEXT_BYTES, 1),
            option: Line::with_capacity(ROW_TEXT_BYTES, 1),
            head: Line::with_capacity(ROW_TEXT_BYTES, 1),
            ..ListText::new()
        }
    }
}

/// How lit the part under the pointer is, and the one it left.
#[derive(Clone, Copy, Debug, Default)]
struct HoverFade {
    key: u32,
    level: f32,
    old_key: u32,
    old_level: f32,
}

impl HoverFade {
    fn step(&mut self, key: u32, dt_ns: u64, ms: f32) {
        let step = if ms <= 0.0 {
            1.0
        } else {
            (dt_ns as f64 / (f64::from(ms) * 1e6)) as f32
        };
        if key != self.key {
            self.old_key = self.key;
            self.old_level = self.level;
            self.key = key;
            self.level = 0.0;
        }
        if self.key != 0 {
            self.level = (self.level + step).min(1.0);
        }
        self.old_level = (self.old_level - step).max(0.0);
    }

    fn of(&self, key: u32) -> f32 {
        if key == 0 {
            0.0
        } else if key == self.key {
            ease_out_cubic(self.level)
        } else if key == self.old_key {
            ease_out_cubic(self.old_level)
        } else {
            0.0
        }
    }
}

/// A number for each part the pointer can be over, 0 for none.
fn hit_key(hit: Option<PanelHit>) -> u32 {
    let Some(hit) = hit else {
        return 0;
    };
    let (kind, index) = match hit {
        PanelHit::Tab(PanelTab::Queue) => (1, 0),
        PanelHit::Tab(PanelTab::Playlists) => (1, 1),
        PanelHit::Shuffle => (2, 0),
        PanelHit::Clear => (3, 0),
        PanelHit::Remove(i) => (4, i),
        PanelHit::Handle(i) | PanelHit::Row(i) | PanelHit::Name(i) => (5, i),
        PanelHit::Add => (6, 0),
        PanelHit::Save => (7, 0),
        PanelHit::Play(i) => (8, i),
        PanelHit::Rename(i) => (9, i),
        PanelHit::Delete(i) => (10, i),
        PanelHit::AddMap(i) => (11, i),
        PanelHit::New => (12, 0),
        PanelHit::Source => (13, 0),
        PanelHit::Option(i) => (14, i),
        PanelHit::Back => (15, 0),
        PanelHit::HeadName => (16, 0),
        PanelHit::HeadRename => (17, 0),
        PanelHit::HeadPlay => (18, 0),
        PanelHit::DetailRemove(i) => (19, i),
        PanelHit::DetailHandle(i) | PanelHit::DetailRow(i) => (20, i),
        PanelHit::DetailDelete => (21, 0),
        PanelHit::DetailAdd => (22, 0),
        PanelHit::AddQueue(i) => (23, i),
        PanelHit::AddNow => (24, 0),
        PanelHit::AddHeader => (25, 0),
        PanelHit::MenuItem(i) => (26, i),
    };
    (kind << 16) | u32::from(index) | 0x8000_0000
}

/// What a frame of the panel draws with.
struct Ctx<'a> {
    theme: Theme,
    scale: f32,
    geom: PanelGeom,
    frame: &'a PlayerFrame,
    now_ns: u64,
    white: AtlasRegion,
    dt_ns: u64,
}

/// The panel on the draw thread.
pub(in crate::toolbar) struct PanelView {
    tabs: [Line; 2],
    now_head: Line,
    up_head: Line,
    shuffle: Line,
    clear: Line,
    add: Line,
    save: Line,
    /// For the footer's two buttons: the label's one-line width and the width it is
    /// wrapped to (0 for none).
    fit: [[f32; 2]; 4],
    new_title: Line,
    new_hint: Line,
    source_label: Line,
    source_library: Line,
    source_value: Line,
    queue_empty: Line,
    /// The name being typed: its text, how far it is scrolled, the caret's blink, and what
    /// was drawn last and when.
    edit: EditLineView,
    edit_scroll: f32,
    edit_feedback: TypeFeedback,
    edit_seen: (u64, Selection),
    /// The playlist card's texts (ADR-0234).
    delete_label: Line,
    add_selected: Line,
    detail_empty: Line,
    /// The tooltips: rename, delete, add to playlist, back, play.
    tips: [Line; 5],
    now: RowText,
    queue: Vec<RowText>,
    detail_rows: Vec<RowText>,
    lists: Vec<ListText>,
    ghost: RowText,
    list_ghost: ListText,
    /// The card's own level (0 tabs, 1 card, linear in time) and where it heads, and the
    /// playlist it shows.
    detail_level: f32,
    detail_opening: bool,
    detail_index: u16,
    /// The open playlist's last model, kept while its card slides out.
    detail_model: Arc<PlayerSnapshot>,
    /// A row that came into each list (queue, playlists, card): its index and when.
    grow: [Option<(u16, u64)>; 3],
    /// The add menu's level, and the menu while it fades out.
    menu_level: f32,
    menu_last: Option<AddMenu>,
    overlay_ns: Option<u64>,
    /// What the pointer rests on, since when, and where that part was drawn this frame.
    tip: (u32, u64),
    tip_shown: Option<(usize, Rect)>,
    tip_alpha: f32,
    tip_rect: std::cell::Cell<Option<(u32, Rect)>>,
    scale: f32,
    /// What the texts of the rows follow, and the model before it (for a row that leaves).
    model: Arc<PlayerSnapshot>,
    previous: Arc<PlayerSnapshot>,
    leaving: Option<Removal>,
    last_art: PlayerArt,
    last_thumb_first: usize,
    ghost_thumb: Option<AtlasRegion>,
    /// 0 closed, 1 open, linear in time; `opening` is where it heads.
    open: f32,
    opened_ns: Option<u64>,
    detail_opened_ns: Option<u64>,
    last_ns: Option<u64>,
    /// The source list's own level: 0 shut, 1 open, linear in time, and where it heads. The
    /// panel's plate grows and shrinks with it on the toolbar's one popup curve.
    source: f32,
    tab: PanelTab,
    tab_mix: f32,
    shift: [f32; SHIFT_ROWS],
    hover: HoverFade,
    /// The pressed button's shrink, per part (ADR-0233).
    pressed: HoverFade,
    row_hover: HoverFade,
    holds: HoldView,
}

impl std::fmt::Debug for PanelView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PanelView").finish_non_exhaustive()
    }
}

impl PanelView {
    pub(in crate::toolbar) fn new(labels: &PanelLabels, theme: Theme) -> PanelView {
        PanelView {
            tabs: [
                Line::new(&labels.tab_queue),
                Line::new(&labels.tab_playlists),
            ],
            now_head: Line::new(&labels.now_playing.to_uppercase()),
            up_head: Line::new(&labels.up_next.to_uppercase()),
            shuffle: Line::new(&labels.shuffle),
            clear: Line::new(&labels.clear),
            add: Line::new(&labels.add_library),
            save: Line::new(&labels.save_playlist),
            fit: [[0.0; 2]; 4],
            new_title: Line::new(&labels.new_playlist),
            new_hint: Line::new(&labels.new_playlist_hint),
            source_label: Line::new(&labels.menu_music_plays.to_uppercase()),
            source_library: Line::new(&labels.source_library),
            source_value: Line::new(&labels.source_library),
            queue_empty: Line::new(&labels.queue_empty),
            edit: EditLineView::new(),
            edit_scroll: 0.0,
            edit_feedback: TypeFeedback::new(),
            edit_seen: (0, Selection::default()),
            delete_label: Line::new(&labels.delete_playlist),
            add_selected: Line::new(&labels.add_selected_map),
            detail_empty: Line::new(&labels.detail_empty),
            tips: [
                Line::new(&labels.rename_tip),
                Line::new(&labels.delete_tip),
                Line::new(&labels.add_to_playlist),
                Line::new(&labels.back),
                Line::new(&labels.play),
            ],
            now: RowText::new(),
            queue: Vec::new(),
            detail_rows: Vec::new(),
            lists: Vec::new(),
            ghost: RowText::reserved(),
            list_ghost: ListText::reserved(),
            detail_level: 0.0,
            detail_opening: false,
            detail_index: 0,
            detail_model: Arc::default(),
            grow: [None; 3],
            menu_level: 0.0,
            menu_last: None,
            overlay_ns: None,
            tip: (0, 0),
            tip_shown: None,
            tip_alpha: 0.0,
            tip_rect: std::cell::Cell::new(None),
            scale: 0.0,
            model: Arc::default(),
            previous: Arc::default(),
            leaving: None,
            last_art: PlayerArt::default(),
            last_thumb_first: 0,
            ghost_thumb: None,
            open: 0.0,
            opened_ns: None,
            detail_opened_ns: None,
            last_ns: None,
            source: 0.0,
            tab: PanelTab::Queue,
            tab_mix: 0.0,
            shift: [0.0; SHIFT_ROWS],
            hover: HoverFade::default(),
            pressed: HoverFade::default(),
            row_hover: HoverFade::default(),
            holds: HoldView::new(theme, HoldShape::Ring),
        }
    }

    /// Every text the panel can show now, for the glyphs to be asked for up front.
    pub(in crate::toolbar) fn lines(&self) -> impl Iterator<Item = &Line> {
        self.tabs
            .iter()
            .chain([
                &self.now_head,
                &self.up_head,
                &self.shuffle,
                &self.clear,
                &self.add,
                &self.save,
                &self.new_title,
                &self.new_hint,
                &self.source_label,
                &self.source_library,
                &self.source_value,
                &self.queue_empty,
                &self.edit.line,
                &self.delete_label,
                &self.add_selected,
                &self.detail_empty,
                &self.now.title,
                &self.now.artist,
                &self.now.length,
            ])
            .chain(self.tips.iter())
            .chain(
                self.queue
                    .iter()
                    .chain(self.detail_rows.iter())
                    .flat_map(|r| [&r.title, &r.artist, &r.length]),
            )
            .chain([
                &self.ghost.title,
                &self.ghost.artist,
                &self.list_ghost.name,
                &self.list_ghost.detail,
            ])
            .chain(
                self.lists
                    .iter()
                    .flat_map(|r| [&r.name, &r.detail, &r.option, &r.head]),
            )
    }

    fn lay_out(&mut self, type_setter: &mut Typesetter, theme: &Theme, scale: f32) {
        self.scale = scale;
        let semibold = theme.semibold_face(typography::MD * scale);
        for line in &mut self.tabs {
            type_setter.lay_out_face(line, semibold);
        }
        let caps = theme.heading_face(typography::SM * scale);
        for line in [
            &mut self.now_head,
            &mut self.up_head,
            &mut self.source_label,
        ] {
            type_setter.lay_out_face(line, caps);
        }
        let link = theme.semibold_face(typography::SM * scale);
        for line in [&mut self.shuffle, &mut self.clear] {
            type_setter.lay_out_face(line, link);
        }
        for (line, fit) in [
            (&mut self.add, 0),
            (&mut self.save, 1),
            (&mut self.delete_label, 2),
            (&mut self.add_selected, 3),
        ] {
            type_setter.lay_out_face(line, semibold);
            self.fit[fit] = [line.layout.width(), 0.0];
        }
        type_setter.lay_out_face(&mut self.new_title, semibold);
        let regular = theme.regular_face(typography::SM * scale);
        type_setter.lay_out_face(&mut self.new_hint, regular);
        type_setter.lay_out_face(&mut self.queue_empty, regular);
        type_setter.lay_out_face(&mut self.source_library, semibold);
        type_setter.lay_out_face(&mut self.source_value, semibold);
        type_setter.lay_out_face(&mut self.detail_empty, regular);
        for line in &mut self.tips {
            type_setter.lay_out_face(line, theme.regular_face(typography::SM * scale));
        }
        self.now.stamp = u64::MAX;
        self.ghost.stamp = u64::MAX;
        self.list_ghost.stamp = u64::MAX;
        for row in self.queue.iter_mut().chain(self.detail_rows.iter_mut()) {
            row.stamp = u64::MAX;
        }
    }

    /// Wraps a button's label to `width` when it does not fit in one line. `fit` is the
    /// label's width in one line and the width it is wrapped to now (0 for none): it
    /// is laid out again only when that changes. Each line is in the middle of
    /// the width, for [`centre_fitted`].
    fn fit_button(
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        line: &mut Line,
        fit: &mut [f32; 2],
        width: f32,
    ) {
        let face = theme.semibold_face(typography::MD * scale);
        if fit[0] > width + 0.5 {
            if (fit[1] - width).abs() > 0.01 {
                type_setter.lay_out_centred(line, face, width, u32::MAX);
                fit[1] = width;
            }
        } else if fit[1] != 0.0 {
            type_setter.lay_out_face(line, face);
            fit[1] = 0.0;
        }
    }

    /// The card's eased level: 0 the tabs, 1 a playlist's card.
    pub(in crate::toolbar) fn detail_mix(&self) -> f32 {
        popup_shown(self.detail_level)
    }

    /// The panel height at the time of the next draw, before pushing its contents.
    pub(super) fn open_at(&self, showing: bool, now_ns: u64, theme: &Theme) -> f32 {
        let dt = self
            .last_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        let level = popup_step(self.open, showing, dt, theme);
        if theme.animations == Animations::Reduced {
            f32::from(level > 0.0)
        } else {
            popup_shown(level)
        }
    }

    /// How tall the panel's plate is as drawn: the shut panel's, grown by the source list as
    /// far as that is open (ADR-0233), and changing to the card's as far as that is open
    /// (ADR-0234).
    pub(in crate::toolbar) fn plate_height(
        &self,
        layout: &ToolbarLayout,
        panel: &PanelFrame,
        model: &PlayerSnapshot,
        now_ns: u64,
    ) -> f32 {
        let shape = PanelShape {
            detail: None,
            ..panel.shape()
        };
        let closed = panel
            .geom_for(
                layout,
                &PanelShape {
                    source_open: false,
                    ..shape
                },
                model,
                now_ns,
            )
            .plate
            .height;
        let dt = self
            .last_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        let theme = &layout.theme;
        let source = popup_step(
            self.source,
            panel.source_open && panel.tab == PanelTab::Playlists,
            dt,
            theme,
        );
        let mut tabs = closed;
        if shape.tab == PanelTab::Playlists && source > 0.0 {
            let open = panel
                .geom_for(
                    layout,
                    &PanelShape {
                        source_open: true,
                        ..shape
                    },
                    model,
                    now_ns,
                )
                .plate
                .height;
            let mix = if theme.animations == Animations::Reduced {
                1.0
            } else {
                popup_shown(source)
            };
            tabs = closed + (open - closed).max(0.0) * mix;
        }
        let level = if self.open <= 0.0 {
            f32::from(panel.detail.is_some())
        } else {
            popup_step(self.detail_level, panel.detail.is_some(), dt, theme)
        };
        let mix = popup_shown(level);
        if mix <= 0.0 {
            return tabs;
        }
        let detail = panel.detail.unwrap_or(self.detail_index);
        let model = if panel.detail.is_some() {
            model
        } else {
            &self.detail_model
        };
        let card_shape = PanelShape {
            detail: Some((detail, model.open_tracks(detail).len())),
            source_open: false,
            ..shape
        };
        let card = panel
            .geom_for(layout, &card_shape, model, now_ns)
            .plate
            .height;
        if theme.animations == Animations::Reduced && mix < 1.0 {
            tabs.max(card)
        } else {
            tabs + (card - tabs) * mix
        }
    }

    /// The row that came into the queue (0), the playlists (1) or the card (2) last, while
    /// it is still growing.
    #[cfg(test)]
    pub(in crate::toolbar) fn grown(&self, list: usize) -> Option<u16> {
        self.grow[list].map(|(row, _)| row)
    }

    /// `shape` as the card of the playlist the view shows.
    fn detail_shape(&self, shape: &PanelShape, model: &PlayerSnapshot) -> PanelShape {
        PanelShape {
            detail: Some((
                self.detail_index,
                model.open_tracks(self.detail_index).len(),
            )),
            source_open: false,
            ..*shape
        }
    }

    /// How open the panel was drawn last, 0 to 1 eased.
    pub(in crate::toolbar) fn eased_open(&self) -> f32 {
        popup_shown(self.open)
    }

    /// Follows the model: keeps the one before it for rows that leave, and notes a row that
    /// came in (ADR-0234). Allocates nothing.
    fn follow_model(&mut self, words: &NowPlayingText, panel: &PanelFrame, now_ns: u64) {
        // Keep the model which actually contained the removed row, even if an unrelated
        // change (source, selection, shuffle) publishes another snapshot during its exit.
        if self.leaving != panel.removed {
            self.leaving = None;
        }
        if Arc::ptr_eq(&self.model, &words.model) {
            return;
        }
        let old_model = std::mem::replace(&mut self.model, Arc::clone(&words.model));
        if let Some(removal) = panel
            .removal_in(&panel.shape())
            .filter(|r| self.leaving != Some(*r))
        {
            let old_count = match removal.list {
                ListKind::Queue => old_model.queue.len(),
                ListKind::Playlists => old_model.playlists.len() + 1,
                ListKind::Detail => panel
                    .detail
                    .map_or(0, |index| old_model.open_tracks(index).len()),
            };
            if old_count == panel.removed_count {
                self.previous = Arc::clone(&old_model);
                self.leaving = Some(removal);
                self.ghost_thumb = queue_slot(usize::from(removal.row), self.last_thumb_first)
                    .and_then(|slot| self.last_art.thumbs[slot]);
            }
        }
        self.shift = [0.0; SHIFT_ROWS];
        // Text storage for every row of the model, made now and not when a row first
        // scrolls into view: scrolling never allocates. The caches only grow.
        let new = &self.model;
        let open = new.open.as_ref().map_or(0, |o| o.tracks.len());
        if self.queue.len() < new.queue.len() {
            self.queue.resize_with(new.queue.len(), RowText::reserved);
        }
        if self.detail_rows.len() < open {
            self.detail_rows.resize_with(open, RowText::reserved);
        }
        if self.lists.len() < new.playlists.len() {
            self.lists
                .resize_with(new.playlists.len(), ListText::reserved);
        }
        let (old, new) = (&old_model, &self.model);
        let grown = [
            inserted_at(&old.queue, &new.queue, |a, b| {
                a.set == b.set && a.title == b.title
            }),
            inserted_at(&old.playlists, &new.playlists, |a, b| a.name == b.name),
            // The card's rows: only while the same playlist stays open.
            match (&old.open, &new.open) {
                (Some(o), Some(n)) if o.index == n.index => {
                    inserted_at(&o.tracks, &n.tracks, |a, b| {
                        a.set == b.set && a.title == b.title
                    })
                }
                _ => None,
            },
        ];
        let counts = [
            (old.queue.len(), new.queue.len()),
            (old.playlists.len(), new.playlists.len()),
            (
                old.open.as_ref().map_or(0, |o| o.tracks.len()),
                new.open.as_ref().map_or(0, |o| o.tracks.len()),
            ),
        ];
        for ((slot, at), (before, after)) in self.grow.iter_mut().zip(grown).zip(counts) {
            if let Some(at) = at {
                *slot = Some((at as u16, now_ns));
            } else if before != after
                || old.open.as_ref().map(|o| o.index) != new.open.as_ref().map(|o| o.index)
            {
                *slot = None;
            }
        }
    }

    /// Draws the panel of `frame` for the player's layout; `showing` says whether it is on.
    /// Returns how open it is, 0 to 1 eased, for the pill's popup to grow with it. Does not
    /// allocate once the texts are laid out.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::toolbar) fn push(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &ToolbarLayout,
        frame: &PlayerFrame,
        showing: bool,
        now: &NowPlayingFrame,
        words: &NowPlayingText,
        art: &PlayerArt,
        now_ns: u64,
        white: AtlasRegion,
    ) -> f32 {
        let theme = layout.theme;
        self.tip_rect.set(None);
        let dt = self
            .last_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        self.last_ns = Some(now_ns);
        let off = theme.animations != Animations::Full;
        let was_closed = self.open <= 0.0;
        // The toolbar's one popup motion (ADR-0233).
        self.open = popup_step(self.open, showing, dt, &theme);
        self.follow_model(words, &frame.panel, now_ns);
        self.last_art = *art;
        self.last_thumb_first = first_row(frame.panel.scroll_now());
        let scale = layout.scale;
        if scale != self.scale {
            self.lay_out(type_setter, &theme, scale);
        }
        // The parts that float over the player (the header's "+", the menu) light up with
        // the panel shut, too.
        self.hover.step(
            hit_key(frame.panel.hover),
            dt,
            fade_ms(&theme, theme.player_hover_ms),
        );
        self.pressed.step(
            hit_key(frame.panel.pressed),
            dt,
            fade_ms(&theme, theme.player_press_ms),
        );
        if self.open <= 0.0 {
            self.opened_ns = None;
            self.detail_opened_ns = None;
            return 0.0;
        }
        let panel = &frame.panel;
        let card = panel.detail;
        if let Some(index) = card {
            self.detail_index = index;
            if self
                .model
                .open
                .as_ref()
                .is_some_and(|open| open.index == index)
            {
                self.detail_model = Arc::clone(&self.model);
            }
        }
        if was_closed || self.opened_ns.is_none() {
            self.opened_ns = Some(now_ns);
            self.detail_opened_ns = Some(now_ns);
            self.tab = panel.tab;
            self.tab_mix = f32::from(panel.tab == PanelTab::Playlists);
            self.detail_level = f32::from(card.is_some());
            self.grow = [None; 3];
        }
        if panel.tab != self.tab {
            self.tab = panel.tab;
            self.opened_ns = Some(now_ns);
        }
        if card.is_some() && !self.detail_opening {
            // The outgoing tabs keep their settled rows. The incoming card has its
            // own wave, starting with the elapsed part of this frame's transition.
            self.detail_opened_ns = Some(now_ns.saturating_sub(dt));
        }
        self.detail_opening = card.is_some();
        self.detail_level = popup_step(self.detail_level, card.is_some(), dt, &theme);
        let to_tab = f32::from(panel.tab == PanelTab::Playlists);
        let tab_step = (dt as f64 / (f64::from(theme.player_part_ms.max(0.001)) * 1e6)) as f32;
        self.tab_mix = if off {
            to_tab
        } else if to_tab > self.tab_mix {
            (self.tab_mix + tab_step).min(to_tab)
        } else {
            (self.tab_mix - tab_step).max(to_tab)
        };
        let row_key = panel.hover.and_then(PanelHit::row).map_or(0, |i| {
            if panel
                .hover
                .is_some_and(|h| matches!(h, PanelHit::Option(_)))
            {
                0
            } else {
                u32::from(i) + 1
            }
        });
        // Nothing lights under a drag but the row that is carried.
        let row_key = if panel.drag.is_some() { 0 } else { row_key };
        self.row_hover
            .step(row_key, dt, fade_ms(&theme, theme.player_hover_ms));
        let model = Arc::clone(&self.model);
        // The source list opens and closes on the one popup motion; its card is drawn while
        // it is on its way out, though the update side has shut it.
        let sourcing = panel.source_open && panel.tab == PanelTab::Playlists;
        self.source = popup_step(self.source, sourcing, dt, &theme);
        let tabs_shape = PanelShape {
            source_open: sourcing || self.source > 0.0,
            detail: None,
            ..panel.shape()
        };
        let first = (shapes.len(), text.len());
        let open = self.eased_open();
        let opacity = ease_out_cubic(self.open);
        let mix = self.detail_mix();
        let card_alpha = ease_out_cubic(self.detail_level);
        // The tabs slide out to the left while the card comes in from the right, and back.
        let travel = if theme.animations == Animations::Full {
            layout.panel_geom(&tabs_shape).plate.width
        } else {
            0.0
        };
        let ctx = |geom: PanelGeom| Ctx {
            theme,
            scale,
            geom,
            frame,
            now_ns,
            white,
            dt_ns: dt,
        };
        if mix < 1.0 {
            let c = ctx(panel.geom_for(layout, &tabs_shape, &model, now_ns));
            let from = (shapes.len(), text.len());
            self.push_tabs(shapes, text, glyphs, &c);
            match panel.tab {
                PanelTab::Queue => {
                    self.push_queue(
                        type_setter,
                        shapes,
                        text,
                        glyphs,
                        &c,
                        &model,
                        now,
                        words,
                        art,
                    );
                }
                PanelTab::Playlists => {
                    self.push_playlists(type_setter, shapes, text, glyphs, &c, &model, art);
                }
            }
            if mix > 0.0 {
                let map = Affine::about([0.0, 0.0], 1.0, 0.0, [-mix * travel, 0.0]);
                shapes.transform_from(from.0, &map, [1.0, 1.0, 1.0, 1.0 - card_alpha]);
                text.transform_from(from.1, &map, [1.0, 1.0, 1.0, 1.0 - card_alpha]);
            }
        }
        if mix > 0.0 {
            let detail_model = if card.is_some() {
                Arc::clone(&model)
            } else {
                Arc::clone(&self.detail_model)
            };
            let shape = self.detail_shape(&tabs_shape, &detail_model);
            let c = ctx(panel.geom_for(layout, &shape, &detail_model, now_ns));
            let from = (shapes.len(), text.len());
            self.push_detail(type_setter, shapes, text, glyphs, &c, &detail_model, art);
            if mix < 1.0 {
                let map = Affine::about([0.0, 0.0], 1.0, 0.0, [(1.0 - mix) * travel, 0.0]);
                shapes.transform_from(from.0, &map, [1.0, 1.0, 1.0, card_alpha]);
                text.transform_from(from.1, &map, [1.0, 1.0, 1.0, card_alpha]);
            }
        }
        // Whatever slid sideways stays inside the card's plate.
        if mix > 0.0 && mix < 1.0 {
            let plate = layout.panel_geom(&tabs_shape).plate;
            shapes.clip_x_from(first.0, plate.x, plate.x + plate.width);
            text.clip_x_from(first.1, plate.x, plate.x + plate.width);
        }
        // The window grows with the panel; what is in it fades in with it.
        let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, 0.0]);
        shapes.transform_from(first.0, &map, [1.0, 1.0, 1.0, opacity]);
        text.transform_from(first.1, &map, [1.0, 1.0, 1.0, opacity]);
        open
    }

    /// Shrinks what was drawn since `mark` about the centre of `rect` while `hit` is held
    /// down, and lets it back (ADR-0233).
    fn press(
        &self,
        c: &Ctx,
        hit: PanelHit,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        mark: (usize, usize),
        rect: &Rect,
    ) {
        if c.frame.panel.hover == Some(hit) && (hit == PanelHit::AddHeader || c.frame.queue_open) {
            self.tip_rect.set(Some((hit_key(Some(hit)), *rect)));
        }
        let level = self.pressed.of(hit_key(Some(hit)));
        if level <= 0.0 {
            return;
        }
        let size = if c.theme.animations == Animations::Full {
            1.0 - (1.0 - c.theme.player_press_scale) * level
        } else {
            1.0
        };
        let map = Affine::about(rect.centre(), size, 0.0, [0.0, 0.0]);
        shapes.transform_from(mark.0, &map, [1.0; 4]);
        text.transform_from(mark.1, &map, [1.0; 4]);
    }

    /// How far the row `k` of the visible ones has faded in since the panel opened.
    pub(super) fn row_alpha(&self, k: usize, theme: &Theme, now_ns: u64, detail: bool) -> f32 {
        if theme.animations == Animations::Off {
            return 1.0;
        }
        let Some(since) = (if detail {
            self.detail_opened_ns
        } else {
            self.opened_ns
        }) else {
            return 1.0;
        };
        let elapsed = now_ns.saturating_sub(since) as f32 / 1e6;
        let delay = if theme.animations == Animations::Full {
            k as f32 * theme.player_queue_stagger_ms
        } else {
            0.0
        };
        let span = fade_ms(theme, theme.player_queue_ms).max(0.001);
        ease_out_cubic(((elapsed - delay) / span).clamp(0.0, 1.0))
    }

    fn push_tabs(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
    ) {
        let theme = &c.theme;
        let g = &c.geom;
        let u = c.scale;
        rounded(
            shapes,
            c.white,
            &g.tab_bar,
            9.0 * u,
            faded(theme.bg[0], 0.9),
        );
        let (a, b) = (g.tabs[0], g.tabs[1]);
        let lit = Rect {
            x: a.x + (b.x - a.x) * ease_in_out(self.tab_mix),
            ..a
        };
        rounded(shapes, c.white, &lit, 7.0 * u, theme.bg[3]);
        for (i, rect) in g.tabs.iter().enumerate() {
            let tab = if i == 0 {
                PanelTab::Queue
            } else {
                PanelTab::Playlists
            };
            let active = c.frame.panel.tab == tab;
            let hot = self.hover.of(hit_key(Some(PanelHit::Tab(tab))));
            let mark = (shapes.len(), text.len());
            if !active && hot > 0.0 {
                rounded(
                    shapes,
                    c.white,
                    rect,
                    7.0 * u,
                    faded(Color::rgb(1.0, 1.0, 1.0), 0.05 * hot),
                );
            }
            let ink = faded(theme.text, if active { 1.0 } else { 0.62 + 0.2 * hot });
            centre(text, glyphs, theme, &self.tabs[i], rect, ink);
            self.press(c, PanelHit::Tab(tab), shapes, text, mark, rect);
        }
    }

    /// A thumbnail's plate, with its picture over it when there is one.
    fn push_thumb(
        shapes: &mut ShapeBatch,
        c: &Ctx,
        rect: &Rect,
        radius: f32,
        region: Option<AtlasRegion>,
        alpha: f32,
    ) {
        let plate = Shape {
            radius,
            ..Shape::new(
                c.white.texture,
                c.white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                faded(c.theme.bg[3], alpha),
            )
        };
        shapes.push_shape(&plate);
        if let Some(region) = region {
            push_cover(shapes, region, &plate, alpha);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_queue(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        model: &PlayerSnapshot,
        now: &NowPlayingFrame,
        words: &NowPlayingText,
        art: &PlayerArt,
    ) {
        let theme = &c.theme;
        let g = &c.geom;
        let u = c.scale;
        let dim = faded(theme.text, 0.5);
        // "Now playing".
        let a0 = self.row_alpha(0, theme, c.now_ns, c.geom.detail.is_some());
        left_middle(
            text,
            glyphs,
            theme,
            &self.now_head,
            &g.now_head,
            faded(dim, a0),
        );
        let np = g.now_row;
        rounded(shapes, c.white, &np, 8.0 * u, faded(theme.accent, 0.2 * a0));
        rounded(
            shapes,
            c.white,
            &Rect {
                x: np.x,
                y: np.y + np.height * 0.18,
                width: 3.0 * u,
                height: np.height * 0.64,
            },
            1.5 * u,
            faded(theme.accent, a0),
        );
        let parts = g.queue_row(np);
        Self::push_thumb(shapes, c, &parts.thumb, 5.0 * u, art.playing(), a0);
        if now.available {
            let length = now.length_ms.max(0.0) as u32;
            let stamp = words
                .key
                .wrapping_mul(0x9e37_79b9)
                .wrapping_add(u64::from(length));
            // The playing row stays one line, cut at its end.
            self.now.follow(
                type_setter,
                theme,
                u,
                0.0,
                stamp,
                &words.title,
                &words.artist,
                length,
            );
            // The playing row has no handle and no "x": the "+" takes the cross's place.
            let adds = model.playing;
            let parts = g.playing_row(adds);
            if adds {
                self.push_add_button(shapes, text, glyphs, c, &parts.add, PanelHit::AddNow, a0);
            }
            push_row_texts(text, glyphs, theme, &self.now, &parts, &np, a0, u, true);
        }
        // "Up next" and its links.
        let a1 = self.row_alpha(1, theme, c.now_ns, c.geom.detail.is_some());
        left_middle(
            text,
            glyphs,
            theme,
            &self.up_head,
            &g.up_head,
            faded(dim, a1),
        );
        if !model.queue.is_empty() {
            let link = |hit: PanelHit| {
                faded(
                    theme.accent,
                    (0.8 + 0.2 * self.hover.of(hit_key(Some(hit)))) * a1,
                )
            };
            let mark = (shapes.len(), text.len());
            right_middle(
                text,
                glyphs,
                theme,
                &self.clear,
                &g.clear,
                link(PanelHit::Clear),
            );
            self.press(c, PanelHit::Clear, shapes, text, mark, &g.clear);
            let mark = (shapes.len(), text.len());
            let shuffle = Rect {
                width: g.shuffle.width - 6.0 * u,
                ..g.shuffle
            };
            right_middle(
                text,
                glyphs,
                theme,
                &self.shuffle,
                &shuffle,
                link(PanelHit::Shuffle),
            );
            self.press(c, PanelHit::Shuffle, shapes, text, mark, &shuffle);
        }
        self.push_track_list(
            type_setter,
            shapes,
            text,
            glyphs,
            c,
            model,
            art,
            ListKind::Queue,
        );
        // The footer.
        let a2 = self.row_alpha(g.visible + 2, theme, c.now_ns, c.geom.detail.is_some());
        shapes.push_shape(&Shape::new(
            c.white.texture,
            c.white.uv,
            [g.list.x + 4.0 * u, g.add.y - 3.0 * u],
            [(g.list.width - 8.0 * u).max(0.0), u.max(1.0)],
            faded(theme.text, 0.07 * a2),
        ));
        for (rect, hit, primary) in [
            (g.add, PanelHit::Add, true),
            (g.save, PanelHit::Save, false),
        ] {
            let hot = self.hover.of(hit_key(Some(hit)));
            let mark = (shapes.len(), text.len());
            let fill = if primary {
                faded(theme.widget_accent_fill, (0.85 + 0.15 * hot) * a2)
            } else {
                faded(mix(theme.bg[3], theme.bg[4], hot), a2)
            };
            rounded(shapes, c.white, &rect, theme.button_radius * u, fill);
            let ink = if primary {
                faded(Color::rgb(1.0, 1.0, 1.0), a2)
            } else {
                faded(theme.text, a2)
            };
            let (line, fit) = if primary {
                (&mut self.add, &mut self.fit[0])
            } else {
                (&mut self.save, &mut self.fit[1])
            };
            Self::fit_button(type_setter, theme, u, line, fit, rect.width - 12.0 * u);
            centre_fitted(text, glyphs, theme, line, *fit, &rect, ink);
            self.press(c, hit, shapes, text, mark, &rect);
        }
    }

    /// The tracks a list of `kind` shows now, and the ones it showed before the model changed.
    fn tracks<'m>(
        &'m self,
        model: &'m PlayerSnapshot,
        kind: ListKind,
    ) -> (&'m [QueueRow], &'m [QueueRow]) {
        match kind {
            ListKind::Detail => (
                model.open_tracks(self.detail_index),
                self.previous.open_tracks(self.detail_index),
            ),
            _ => (&model.queue, &self.previous.queue),
        }
    }

    /// The rows of a track list (the queue's or a playlist's card): the rows parting for a
    /// dragged one, one that leaves, one that comes in, and the dragged one on top.
    #[allow(clippy::too_many_arguments)]
    fn push_track_list(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        model: &PlayerSnapshot,
        art: &PlayerArt,
        kind: ListKind,
    ) {
        let theme = &c.theme;
        let g = &c.geom;
        let u = c.scale;
        let panel = &c.frame.panel;
        let list_at = if kind == ListKind::Detail { 2 } else { 0 };
        let rows = self.tracks(model, kind).0.len();
        let leaving = self.leaving.filter(|r| {
            r.list == kind
                && panel.removed == Some(*r)
                && self.tracks(model, kind).1.len() == rows + 1
        });
        let leave = leaving
            .map(|Removal { row, since_ns, .. }| {
                let p = progress(theme, c.now_ns, since_ns, theme.player_remove_ms);
                (usize::from(row), p)
            })
            .filter(|(_, p)| *p < 1.0);
        if rows == 0 {
            let a = self.row_alpha(2, theme, c.now_ns, c.geom.detail.is_some())
                * leave.map_or(1.0, |(_, p)| p);
            let line = if kind == ListKind::Detail {
                &self.detail_empty
            } else {
                &self.queue_empty
            };
            centre(
                text,
                glyphs,
                theme,
                line,
                &g.list,
                faded(theme.text, 0.45 * a),
            );
        }
        let scroll = panel.shown[list_at];
        let first = first_row(scroll);
        let thumb_first = first_row(panel.scroll[list_at]);
        let sizes = g.sizes(model);
        let list_end = g.list.y + g.list.height;
        // Where the dragged row would land, and the rows that part for it.
        let drag = panel.drag;
        let slot = drag.map(|d| g.drop_slot_in(&sizes, d.y, d.grab, scroll, usize::from(d.from)));
        let part_ms = motion_ms(theme, theme.player_part_ms);
        let part_step = if part_ms <= 0.0 || theme.animations == Animations::Off {
            1.0
        } else {
            (c.dt_ns as f64 / (f64::from(part_ms) * 1e6)) as f32
        };
        for (i, shift) in self.shift.iter_mut().enumerate().take(rows) {
            let target = match (drag, slot) {
                (Some(d), Some(s)) => {
                    let (from, i) = (usize::from(d.from), i);
                    if from < s && i > from && i <= s {
                        -1.0
                    } else if from > s && i >= s && i < from {
                        1.0
                    } else {
                        0.0
                    }
                }
                _ => 0.0,
            };
            *shift = if target > *shift {
                (*shift + part_step).min(target)
            } else {
                (*shift - part_step).max(target)
            };
        }
        // The rows part by the height of the one carried.
        let part_h = drag.map_or(0.0, |d| sizes.height(usize::from(d.from)));
        // A row that came in grows to its height while it fades in.
        let came = self.grow[list_at].map(|(row, since)| {
            (
                usize::from(row),
                progress(theme, c.now_ns, since, theme.player_remove_ms),
            )
        });
        let rows_first = text.len();
        let shapes_first = shapes.len();
        for i in first..rows {
            if drag.is_some_and(|d| usize::from(d.from) == i) {
                continue;
            }
            let smooth = self.shift.get(i).copied().unwrap_or(0.0);
            let mut rect = g.row_in(&sizes, i, scroll);
            if rect.y >= list_end {
                break;
            }
            rect.y += ease_in_out(smooth.abs()) * smooth.signum() * part_h;
            let mut grow_alpha = 1.0;
            if let Some((row, p)) = came {
                if i > row {
                    if theme.animations == Animations::Full {
                        rect.y -= (1.0 - ease_in_out(p)) * sizes.height(row);
                    }
                } else if i == row {
                    grow_alpha = ease_out_cubic(p);
                }
            }
            let wave = self.row_alpha(i - first, theme, c.now_ns, c.geom.detail.is_some());
            if theme.animations == Animations::Full {
                rect.y += (1.0 - wave) * theme.toolbar_popup_slide * u * 0.4;
            }
            let frac = visible_share(&rect, &g.list);
            if frac <= 0.0 {
                continue;
            }
            let alpha = wave * frac * grow_alpha;
            let thumb = queue_slot(i, thumb_first).and_then(|s| art.thumbs[s]);
            self.push_track_row(
                type_setter,
                shapes,
                text,
                glyphs,
                c,
                model,
                &sizes,
                i,
                &rect,
                alpha,
                thumb,
                0.0,
                kind,
            );
        }
        if let Some((index, away)) = leave
            && let Some(old) = self.tracks(model, kind).1.get(index).cloned()
        {
            let mut rect = Rect {
                y: g.list.y + sizes.gap_top(index) - sizes.offset(scroll),
                height: sizes.track_row_height(&old, kind),
                ..g.list
            };
            if theme.animations == Animations::Full {
                rect.x += ease_in_out(away) * design::AWAY * u;
            }
            let frac = visible_share(&rect, &g.list);
            if frac > 0.0 {
                let stamp = (panel.removed.map_or(0, |r| r.since_ns) << 8) ^ index as u64;
                self.ghost.follow(
                    type_setter,
                    theme,
                    u,
                    sizes.track_text_width(kind, old.length_ms),
                    stamp,
                    &old.title,
                    &old.artist,
                    old.length_ms,
                );
                let alpha = (1.0 - ease_in_out(away)) * frac;
                let parts = if kind == ListKind::Detail {
                    g.detail_row(rect)
                } else {
                    g.queue_row(rect)
                };
                Self::push_thumb(shapes, c, &parts.thumb, 5.0 * u, self.ghost_thumb, alpha);
                icons::push_icon(
                    text,
                    glyphs,
                    &parts.handle,
                    0.8,
                    faded(theme.text, 0.45 * alpha),
                    Icon::Handle,
                    theme,
                );
                push_cross(
                    text,
                    glyphs,
                    theme,
                    &parts.close,
                    faded(theme.text, 0.4 * alpha),
                );
                if kind == ListKind::Queue {
                    icons::push_icon(
                        text,
                        glyphs,
                        &parts.add,
                        0.55,
                        faded(theme.text, 0.6 * alpha),
                        Icon::Plus,
                        theme,
                    );
                }
                push_row_texts(
                    text,
                    glyphs,
                    theme,
                    &self.ghost,
                    &parts,
                    &rect,
                    alpha,
                    u,
                    false,
                );
            }
        }
        // A row half under the list's edge keeps its parts out of what is around the list
        // (the footer's buttons): plates, thumbnails and text are cut to the window, as a
        // scissor would.
        text.clip_y_from(rows_first, g.list.y, g.list.y + g.list.height);
        shapes.clip_y_from(shapes_first, g.list.y, g.list.y + g.list.height);
        shapes.clip_x_from(shapes_first, g.list.x, g.list.x + g.list.width);
        text.clip_x_from(rows_first, g.list.x, g.list.x + g.list.width);
        // The dragged row, lifted, on top and following the pointer.
        let lifted_first = (shapes.len(), text.len());
        if let Some(d) = drag {
            let i = usize::from(d.from);
            if i < rows {
                let lo = g.list.y - part_h / 2.0;
                let hi = g.list.y + g.list.height - part_h / 2.0;
                let mut rect = g.row_in(&sizes, i, scroll);
                rect.y = (d.y - d.grab).clamp(lo, hi);
                let plate = Shape {
                    radius: 8.0 * u,
                    ..Shape::new(
                        c.white.texture,
                        c.white.uv,
                        [rect.x, rect.y],
                        [rect.width, rect.height],
                        theme.bg[3],
                    )
                };
                push_shadow(shapes, &plate, theme, u, 1.0);
                shapes.push_shape(&plate);
                shapes.push_shape(&Shape {
                    outline: theme.outline_width * u,
                    colour: faded(theme.accent, 0.8),
                    ..plate
                });
                let thumb = queue_slot(i, thumb_first).and_then(|s| art.thumbs[s]);
                self.push_track_row(
                    type_setter,
                    shapes,
                    text,
                    glyphs,
                    c,
                    model,
                    &sizes,
                    i,
                    &rect,
                    1.0,
                    thumb,
                    1.0,
                    kind,
                );
            }
        }
        shapes.clip_y_from(lifted_first.0, g.list.y, g.list.y + g.list.height);
        text.clip_y_from(lifted_first.1, g.list.y, g.list.y + g.list.height);
    }

    /// One row of "Up next", or of a playlist's card. `lift` is 1 for the row being dragged
    /// (no hover plate).
    #[allow(clippy::too_many_arguments)]
    fn push_track_row(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        model: &PlayerSnapshot,
        sizes: &RowSizes,
        i: usize,
        rect: &Rect,
        alpha: f32,
        thumb: Option<AtlasRegion>,
        lift: f32,
        kind: ListKind,
    ) {
        let theme = &c.theme;
        let u = c.scale;
        let g = &c.geom;
        let detail = kind == ListKind::Detail;
        let Some(row) = self.tracks(model, kind).0.get(i).cloned() else {
            return;
        };
        let cache = if detail {
            &mut self.detail_rows
        } else {
            &mut self.queue
        };
        if cache.len() <= i {
            cache.resize_with(i + 1, RowText::reserved);
        }
        // The card's rows are another list than the queue's: the stamp tells them apart.
        let stamp = model.generation ^ (u64::from(detail) << 62);
        cache[i].follow(
            type_setter,
            theme,
            u,
            sizes.track_text_width(kind, row.length_ms),
            stamp,
            &row.title,
            &row.artist,
            row.length_ms,
        );
        let hot = self.row_hover.of(i as u32 + 1).max(lift);
        if hot > 0.0 && lift == 0.0 {
            rounded(
                shapes,
                c.white,
                rect,
                7.0 * u,
                faded(Color::rgb(1.0, 1.0, 1.0), 0.04 * hot * alpha),
            );
        }
        let parts = if detail {
            g.detail_row(*rect)
        } else {
            g.queue_row(*rect)
        };
        icons::push_icon(
            text,
            glyphs,
            &parts.handle,
            0.8,
            faded(theme.text, (0.45 + 0.4 * hot) * alpha),
            Icon::Handle,
            theme,
        );
        Self::push_thumb(shapes, c, &parts.thumb, 5.0 * u, thumb, alpha);
        let cache = if detail {
            &self.detail_rows
        } else {
            &self.queue
        };
        push_row_texts(
            text, glyphs, theme, &cache[i], &parts, rect, alpha, u, false,
        );
        if !detail {
            self.push_add_button(
                shapes,
                text,
                glyphs,
                c,
                &parts.add,
                PanelHit::AddQueue(i as u16),
                alpha,
            );
        }
        let remove = if detail {
            PanelHit::DetailRemove(i as u16)
        } else {
            PanelHit::Remove(i as u16)
        };
        let close_hot = self.hover.of(hit_key(Some(remove)));
        let mark = (shapes.len(), text.len());
        if close_hot > 0.0 {
            rounded(
                shapes,
                c.white,
                &parts.close,
                parts.close.width / 2.0,
                faded(Color::rgb(1.0, 1.0, 1.0), 0.09 * close_hot * alpha),
            );
        }
        push_cross(
            text,
            glyphs,
            theme,
            &parts.close,
            faded(theme.text, (0.4 + 0.5 * close_hot) * alpha),
        );
        self.press(c, remove, shapes, text, mark, &parts.close);
    }

    /// The "+" that opens the add-to-playlist menu, in `rect`.
    #[allow(clippy::too_many_arguments)]
    fn push_add_button(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        rect: &Rect,
        hit: PanelHit,
        alpha: f32,
    ) {
        let theme = &c.theme;
        let hot = self.hover.of(hit_key(Some(hit)));
        let mark = (shapes.len(), text.len());
        if hot > 0.0 {
            rounded(
                shapes,
                c.white,
                rect,
                rect.width / 2.0,
                faded(Color::rgb(1.0, 1.0, 1.0), 0.09 * hot * alpha),
            );
        }
        icons::push_icon(
            text,
            glyphs,
            rect,
            0.55,
            faded(theme.text, (0.4 + 0.5 * hot) * alpha),
            Icon::Plus,
            theme,
        );
        self.press(c, hit, shapes, text, mark, rect);
    }

    /// The texts of playlist `k` (and its option), laid out when the model changed.
    fn follow_list(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        width: f32,
        model: &PlayerSnapshot,
        k: usize,
    ) {
        let Some(row) = model.playlists.get(k) else {
            return;
        };
        if self.lists.len() <= k {
            self.lists.resize_with(k + 1, ListText::reserved);
        }
        Self::lay_list(
            &mut self.lists[k],
            type_setter,
            theme,
            scale,
            width,
            row,
            model.generation,
        );
    }

    /// Lays out the texts of `row` into `item`, unless they are as `stamp`, `scale` and
    /// `width` say already.
    fn lay_list(
        item: &mut ListText,
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
        width: f32,
        row: &PlaylistRow,
        stamp: u64,
    ) {
        if item.stamp == stamp && item.scale == scale && item.width == width {
            return;
        }
        item.stamp = stamp;
        item.scale = scale;
        item.width = width;
        for (line, value) in [
            (&mut item.name, &row.name[..]),
            (&mut item.detail, &row.detail[..]),
            (&mut item.option, &row.name[..]),
            (&mut item.head, &row.name[..]),
        ] {
            line.text.clear();
            line.text.push_str(value);
        }
        // A step up from the detail; a long name wraps (ADR-0233).
        let heading = theme.semibold_face(typography::LG * scale);
        if width > 0.0 {
            type_setter.lay_out_wrapped(&mut item.name, heading, width);
        } else {
            type_setter.lay_out_face(&mut item.name, heading);
        }
        type_setter.lay_out_face(
            &mut item.option,
            theme.semibold_face(typography::MD * scale),
        );
        type_setter.lay_out_face(&mut item.head, heading);
        type_setter.lay_out_face(&mut item.detail, theme.regular_face(typography::MD * scale));
    }

    /// A playlist's card (ADR-0234): the header, its tracks, and the footer.
    #[allow(clippy::too_many_arguments)]
    fn push_detail(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        model: &PlayerSnapshot,
        art: &PlayerArt,
    ) {
        let theme = &c.theme;
        let g = &c.geom;
        let u = c.scale;
        let panel = &c.frame.panel;
        let index = self.detail_index;
        if model.playlists.get(usize::from(index)).is_none() {
            return;
        }
        let a0 = self.row_alpha(0, theme, c.now_ns, c.geom.detail.is_some());
        // The back arrow.
        let hot = self.hover.of(hit_key(Some(PanelHit::Back)));
        let mark = (shapes.len(), text.len());
        if hot > 0.0 {
            rounded(
                shapes,
                c.white,
                &g.back,
                7.0 * u,
                faded(Color::rgb(1.0, 1.0, 1.0), 0.09 * hot * a0),
            );
        }
        icons::push_icon(
            text,
            glyphs,
            &g.back,
            0.6,
            faded(theme.text, (0.65 + 0.3 * hot) * a0),
            Icon::ChevronLeft,
            theme,
        );
        self.press(c, PanelHit::Back, shapes, text, mark, &g.back);
        // The name and the count, or the field the name is typed in.
        let width = g.sizes(model).playlist_text_width();
        self.follow_list(type_setter, theme, u, width, model, usize::from(index));
        if let Some((_, buf)) = panel.rename.filter(|(i, _)| *i == index) {
            self.push_edit(type_setter, shapes, text, glyphs, c, &g.head_text, &buf, a0);
        } else if let Some(item) = self.lists.get(usize::from(index)) {
            let block = item.head.layout.height() + item.detail.layout.height();
            let y0 = g.head_text.y + (g.head_text.height - block) / 2.0;
            put_clipped(
                text,
                glyphs,
                theme,
                &item.head,
                [g.head_text.x, y0],
                &g.head_text,
                faded(theme.text, a0),
                u,
            );
            put_clipped(
                text,
                glyphs,
                theme,
                &item.detail,
                [g.head_text.x, y0 + item.head.layout.height()],
                &g.head_text,
                faded(theme.text, 0.55 * a0),
                u,
            );
        }
        // The pencil, and the play button.
        let h = self.hover.of(hit_key(Some(PanelHit::HeadRename)));
        let mark = (shapes.len(), text.len());
        if h > 0.0 {
            rounded(
                shapes,
                c.white,
                &g.head_rename,
                6.0 * u,
                faded(Color::rgb(1.0, 1.0, 1.0), 0.09 * h * a0),
            );
        }
        icons::push_icon(
            text,
            glyphs,
            &g.head_rename,
            0.62,
            faded(theme.text, (0.5 + 0.4 * h) * a0),
            Icon::Pen,
            theme,
        );
        self.press(c, PanelHit::HeadRename, shapes, text, mark, &g.head_rename);
        let h = self.hover.of(hit_key(Some(PanelHit::HeadPlay)));
        let play = grow(&g.head_play, 0.08 * h);
        let mark = (shapes.len(), text.len());
        rounded(
            shapes,
            c.white,
            &play,
            play.width / 2.0,
            faded(mix(theme.widget_accent_fill, theme.accent, h), a0),
        );
        icons::push_icon(
            text,
            glyphs,
            &play,
            0.5,
            faded(Color::rgb(1.0, 1.0, 1.0), a0),
            Icon::Play,
            theme,
        );
        self.press(c, PanelHit::HeadPlay, shapes, text, mark, &play);
        self.push_track_list(
            type_setter,
            shapes,
            text,
            glyphs,
            c,
            model,
            art,
            ListKind::Detail,
        );
        // The footer: the delete that is held, and the selected map's "+".
        let a2 = self.row_alpha(g.visible + 2, theme, c.now_ns, c.geom.detail.is_some());
        let rule_y = g.foot_delete.y - 3.0 * u;
        shapes.push_shape(&Shape::new(
            c.white.texture,
            c.white.uv,
            [g.list.x + 4.0 * u, rule_y],
            [(g.list.width - 8.0 * u).max(0.0), u.max(1.0)],
            faded(theme.text, 0.07 * a2),
        ));
        let held = panel.hold.filter(|(i, _)| *i == index);
        let rect = g.foot_delete;
        let hot = self.hover.of(hit_key(Some(PanelHit::DetailDelete)));
        let danger = hot.max(f32::from(held.is_some()));
        let mark = (shapes.len(), text.len());
        rounded(
            shapes,
            c.white,
            &rect,
            theme.button_radius * u,
            faded(
                mix(
                    mix(theme.bg[3], theme.bg[4], hot),
                    theme.error,
                    0.18 * danger,
                ),
                a2,
            ),
        );
        let side = design::ICON_BTN * u;
        let icon = Rect {
            x: rect.x + 8.0 * u,
            y: rect.y + (rect.height - side) / 2.0,
            width: side,
            height: side,
        };
        let ink = mix(theme.text, theme.error, danger);
        icons::push_icon(
            text,
            glyphs,
            &icon,
            0.62,
            faded(ink, a2),
            Icon::Trash,
            theme,
        );
        let label = Rect {
            x: icon.x + icon.width + 4.0 * u,
            width: (rect.x + rect.width - 8.0 * u - (icon.x + icon.width + 4.0 * u)).max(0.0),
            ..rect
        };
        Self::fit_button(
            type_setter,
            theme,
            u,
            &mut self.delete_label,
            &mut self.fit[2],
            label.width,
        );
        centre_fitted(
            text,
            glyphs,
            theme,
            &self.delete_label,
            self.fit[2],
            &label,
            faded(ink, a2),
        );
        if let Some((_, hold)) = held {
            self.holds
                .push(shapes, &hold, &icon, theme.error, a2, c.now_ns, c.white, u);
        }
        self.press(c, PanelHit::DetailDelete, shapes, text, mark, &rect);
        if panel.on_song_select {
            let rect = g.foot_add;
            let hot = self.hover.of(hit_key(Some(PanelHit::DetailAdd)));
            let mark = (shapes.len(), text.len());
            rounded(
                shapes,
                c.white,
                &rect,
                theme.button_radius * u,
                faded(theme.widget_accent_fill, (0.85 + 0.15 * hot) * a2),
            );
            Self::fit_button(
                type_setter,
                theme,
                u,
                &mut self.add_selected,
                &mut self.fit[3],
                rect.width - 12.0 * u,
            );
            centre_fitted(
                text,
                glyphs,
                theme,
                &self.add_selected,
                self.fit[3],
                &rect,
                faded(Color::rgb(1.0, 1.0, 1.0), a2),
            );
            self.press(c, PanelHit::DetailAdd, shapes, text, mark, &rect);
        }
    }

    /// What floats over the player: the "+" in the header on the song select, the "add to
    /// playlist" menu and the tooltips (ADR-0234). Drawn whether or not the panel is open.
    /// Whether the menu or a tooltip is showing: they have to cover the texts under them.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::toolbar) fn push_overlays(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &ToolbarLayout,
        frame: &PlayerFrame,
        now_ns: u64,
        white: AtlasRegion,
    ) -> bool {
        let theme = layout.theme;
        let u = layout.scale;
        let panel = &frame.panel;
        let dt = self
            .overlay_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        self.overlay_ns = Some(now_ns);
        let geom = layout.panel_geom(&PanelShape::default());
        let c = Ctx {
            theme,
            scale: u,
            geom,
            frame,
            now_ns,
            white,
            dt_ns: dt,
        };
        if panel.on_song_select {
            let rect = layout.header_add();
            let hot = self.hover.of(hit_key(Some(PanelHit::AddHeader)));
            let mark = (shapes.len(), text.len());
            rounded(
                shapes,
                white,
                &rect,
                rect.width / 2.0,
                faded(Color::rgb(0.0, 0.0, 0.0), 0.45 + 0.2 * hot),
            );
            icons::push_icon(
                text,
                glyphs,
                &rect,
                0.55,
                Color::rgb(1.0, 1.0, 1.0),
                Icon::Plus,
                &theme,
            );
            self.press(&c, PanelHit::AddHeader, shapes, text, mark, &rect);
        }
        // The menu, on the popup motion.
        if let Some(menu) = panel.menu {
            self.menu_last = Some(menu);
        }
        self.menu_level = popup_step(self.menu_level, panel.menu.is_some(), dt, &theme);
        let mut layered = self.push_tip(shapes, text, glyphs, &c, layout);
        if self.menu_level <= 0.0 {
            self.menu_last = None;
        } else if let Some(menu) = self.menu_last {
            layered = true;
            let mark = (shapes.len(), text.len());
            self.push_menu(type_setter, shapes, text, glyphs, &c, layout, &menu);
            popup_pose(&theme, self.menu_level, u).apply(
                shapes,
                text,
                mark,
                [
                    menu.anchor.x + menu.anchor.width / 2.0,
                    menu.anchor.y + menu.anchor.height,
                ],
            );
        }
        layered
    }

    pub(super) fn clear_overlays(&mut self) {
        self.tip = (0, 0);
        self.leaving = None;
        self.tip_rect.set(None);
        self.tip_shown = None;
        self.tip_alpha = 0.0;
        self.menu_last = None;
        self.menu_level = 0.0;
        self.overlay_ns = None;
    }

    #[cfg(test)]
    pub(super) fn tooltip_opacity(&self) -> f32 {
        self.tip_alpha
    }

    #[cfg(test)]
    pub(super) fn leaving_row(&self) -> Option<Removal> {
        self.leaving
    }

    /// The tooltip of the part the pointer rests on.
    fn push_tip(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        layout: &ToolbarLayout,
    ) -> bool {
        let theme = &c.theme;
        let u = c.scale;
        let panel = &c.frame.panel;
        let hover = panel
            .hover
            .filter(|_| panel.drag.is_none() && panel.menu.is_none() && panel.pressed.is_none());
        let which = match hover {
            Some(PanelHit::Rename(_) | PanelHit::HeadRename) => Some(0),
            Some(PanelHit::Delete(_)) => Some(1),
            Some(PanelHit::AddQueue(_) | PanelHit::AddNow | PanelHit::AddHeader) => Some(2),
            Some(PanelHit::Back) => Some(3),
            Some(PanelHit::HeadPlay | PanelHit::Play(_)) => Some(4),
            _ => None,
        };
        let key = hit_key(hover);
        let candidate = which.zip(self.tip_rect.get().filter(|(k, _)| *k == key));
        if let Some((which, (_, anchor))) = candidate {
            if self.tip.0 != key {
                self.tip = (key, c.now_ns);
            }
            let delay = if theme.animations == Animations::Off {
                0.0
            } else {
                theme.tooltip_delay_ms
            };
            if c.now_ns.saturating_sub(self.tip.1) >= Theme::ns(delay) || delay == 0.0 {
                self.tip_shown = Some((which, anchor));
                self.tip_alpha = approach(
                    self.tip_alpha,
                    1.0,
                    c.dt_ns,
                    fade_ms(theme, theme.tooltip_fade_ms),
                );
            } else {
                self.tip_alpha = approach(
                    self.tip_alpha,
                    0.0,
                    c.dt_ns,
                    fade_ms(theme, theme.tooltip_fade_ms),
                );
            }
        } else {
            self.tip = (0, c.now_ns);
            self.tip_alpha = approach(
                self.tip_alpha,
                0.0,
                c.dt_ns,
                fade_ms(theme, theme.tooltip_fade_ms),
            );
        }
        let Some((which, anchor)) = self.tip_shown.filter(|_| self.tip_alpha > 0.0) else {
            self.tip_shown = None;
            return false;
        };
        let alpha = ease_out_cubic(self.tip_alpha);
        let line = &self.tips[which];
        let pad = [8.0 * u, 5.0 * u];
        let size = [
            line.layout.width() + 2.0 * pad[0],
            line.layout.height() + 2.0 * pad[1],
        ];
        let [ww, wh] = layout.window;
        let below = anchor.y + anchor.height + 6.0 * u;
        let y = if below + size[1] > wh - 4.0 * u {
            (anchor.y - 6.0 * u - size[1]).max(0.0)
        } else {
            below
        };
        let plate = Rect {
            x: (anchor.x + anchor.width / 2.0 - size[0] / 2.0)
                .clamp(4.0 * u, (ww - size[0] - 4.0 * u).max(0.0)),
            y,
            width: size[0],
            height: size[1],
        };
        let card = Shape {
            radius: 7.0 * u,
            ..Shape::new(
                c.white.texture,
                c.white.uv,
                [plate.x, plate.y],
                [plate.width, plate.height],
                faded(theme.widget_popup_fill, alpha),
            )
        };
        push_shadow(shapes, &card, theme, u, alpha);
        shapes.push_shape(&card);
        shapes.push_shape(&Shape {
            outline: u.max(1.0),
            colour: faded(theme.text, 0.14 * alpha),
            ..card
        });
        let at = [plate.x + pad[0], plate.y + pad[1]];
        crate::text::push_text(
            text,
            &line.layout,
            at,
            faded(theme.text, alpha),
            glyphs,
            theme,
        );
        true
    }

    /// The "add to playlist" menu: the playlists with a check on those that have the track,
    /// then "New playlist".
    #[allow(clippy::too_many_arguments)]
    fn push_menu(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        layout: &ToolbarLayout,
        menu: &AddMenu,
    ) {
        let theme = &c.theme;
        let u = c.scale;
        let panel = &c.frame.panel;
        let model = Arc::clone(&self.model);
        let count = model.playlists.len() + 1;
        let probe = layout.panel_geom(&PanelShape {
            tab: PanelTab::Playlists,
            add_slot: panel.on_song_select,
            ..PanelShape::default()
        });
        let mg = probe.add_menu(&menu.anchor, count, layout.window);
        let first = usize::from(panel.menu_first).min(count.saturating_sub(mg.visible));
        let card = Shape {
            radius: 9.0 * u,
            ..Shape::new(
                c.white.texture,
                c.white.uv,
                [mg.rect.x, mg.rect.y],
                [mg.rect.width, mg.rect.height],
                theme.bg[2],
            )
        };
        push_shadow(shapes, &card, theme, u, 1.0);
        shapes.push_shape(&card);
        shapes.push_shape(&Shape {
            outline: u.max(1.0),
            colour: faded(theme.text, 0.12),
            ..card
        });
        let mask = match menu.track {
            TrackRef::Queue(i) => model
                .queue
                .get(usize::from(i))
                .map_or(0, |row| row.in_playlists),
            TrackRef::Playing => model.playing_in,
            TrackRef::Selected => model.selected_in,
        };
        let width = probe.sizes(&model).playlist_text_width();
        for k in first..count.min(first + mg.visible) {
            let rect = mg.item(k, first);
            let hit = PanelHit::MenuItem(k as u16);
            let hot = self.hover.of(hit_key(Some(hit)));
            let mark = (shapes.len(), text.len());
            if hot > 0.0 {
                rounded(
                    shapes,
                    c.white,
                    &rect,
                    6.0 * u,
                    faded(Color::rgb(1.0, 1.0, 1.0), 0.08 * hot),
                );
            }
            let slot = Rect {
                width: 20.0 * u,
                ..rect
            };
            let area = Rect {
                x: rect.x + 22.0 * u,
                width: (rect.width - 28.0 * u).max(0.0),
                ..rect
            };
            let is_new = k == model.playlists.len();
            let has = !is_new && k < 64 && mask & (1 << k) != 0;
            if is_new {
                icons::push_icon(text, glyphs, &slot, 0.5, theme.accent, Icon::Plus, theme);
            } else if has {
                icons::push_icon(text, glyphs, &slot, 0.55, theme.accent, Icon::Check, theme);
            }
            let line = if is_new {
                &self.new_title
            } else {
                self.follow_list(type_setter, theme, u, width, &model, k);
                &self.lists[k].option
            };
            let ink = if is_new {
                theme.accent
            } else {
                faded(theme.text, if has { 0.6 } else { 1.0 })
            };
            let y = rect.y + (rect.height - line.layout.height()) / 2.0;
            put_clipped(text, glyphs, theme, line, [area.x, y], &area, ink, u);
            self.press(c, hit, shapes, text, mark, &rect);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_playlists(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        model: &PlayerSnapshot,
        art: &PlayerArt,
    ) {
        let theme = &c.theme;
        let g = &c.geom;
        let u = c.scale;
        let panel = &c.frame.panel;
        let count = model.playlists.len();
        let rows = count + 1;
        let scroll = panel.shown[1];
        let first = first_row(scroll);
        let thumb_first = first_row(panel.scroll[1]);
        let sizes = g.sizes(model);
        let list_end = g.list.y + g.list.height;
        // A playlist taken out slides away while the rows below move up; one that came in
        // grows to its height (ADR-0234).
        let leave = self
            .leaving
            .filter(|r| {
                r.list == ListKind::Playlists
                    && panel.removed == Some(*r)
                    && self.previous.playlists.len() == count + 1
            })
            .map(|r| {
                (
                    usize::from(r.row),
                    r.since_ns,
                    progress(theme, c.now_ns, r.since_ns, theme.player_remove_ms),
                )
            })
            .filter(|(_, _, p)| *p < 1.0);
        let came = self.grow[1].map(|(row, since)| {
            (
                usize::from(row),
                progress(theme, c.now_ns, since, theme.player_remove_ms),
            )
        });
        let rows_first = text.len();
        let shapes_first = shapes.len();
        for i in first..rows {
            let mut rect = g.row_in(&sizes, i, scroll);
            if rect.y >= list_end {
                break;
            }
            let mut grow_alpha = 1.0;
            if let Some((row, p)) = came {
                if i > row {
                    if theme.animations == Animations::Full {
                        rect.y -= (1.0 - ease_in_out(p)) * sizes.height(row);
                    }
                } else if i == row {
                    grow_alpha = ease_out_cubic(p);
                }
            }
            let wave = self.row_alpha(i - first, theme, c.now_ns, c.geom.detail.is_some());
            if theme.animations == Animations::Full {
                rect.y += (1.0 - wave) * theme.toolbar_popup_slide * u * 0.4;
            }
            let frac = visible_share(&rect, &g.list);
            if frac <= 0.0 {
                continue;
            }
            let alpha = wave * frac * grow_alpha;
            let hot = self.row_hover.of(i as u32 + 1);
            if i == count {
                self.push_new_row(shapes, text, glyphs, c, &rect, alpha);
                continue;
            }
            self.follow_list(type_setter, theme, u, sizes.playlist_text_width(), model, i);
            let row = &model.playlists[i];
            if hot > 0.0 {
                rounded(
                    shapes,
                    c.white,
                    &rect,
                    7.0 * u,
                    faded(Color::rgb(1.0, 1.0, 1.0), 0.04 * hot * alpha),
                );
            }
            let parts = g.playlist_row(rect, panel.on_song_select);
            // The 2x2 collage.
            let gap = 2.0 * u;
            let tile = (parts.collage.width - gap) / 2.0;
            for k in 0..COLLAGE {
                let r = Rect {
                    x: parts.collage.x + (k % 2) as f32 * (tile + gap),
                    y: parts.collage.y + (k / 2) as f32 * (tile + gap),
                    width: tile,
                    height: tile,
                };
                let region = (k < usize::from(row.sets_known))
                    .then(|| playlist_slot(i, k, thumb_first))
                    .flatten()
                    .and_then(|s| art.thumbs[s]);
                Self::push_thumb(shapes, c, &r, 3.0 * u, region, alpha);
            }
            // The name, or the field it is renamed in.
            let renaming = panel.rename.filter(|(index, _)| usize::from(*index) == i);
            if let Some((_, buf)) = renaming {
                self.push_edit(
                    type_setter,
                    shapes,
                    text,
                    glyphs,
                    c,
                    &parts.text,
                    &buf,
                    alpha,
                );
            } else {
                let item = &self.lists[i];
                let block = item.name.layout.height() + item.detail.layout.height();
                let y0 = rect.y + (rect.height - block) / 2.0;
                put_text(
                    text,
                    glyphs,
                    theme,
                    &item.name,
                    [parts.text.x, y0],
                    &parts.text,
                    faded(theme.text, alpha),
                    0.0,
                );
                put_text(
                    text,
                    glyphs,
                    theme,
                    &item.detail,
                    [parts.text.x, y0 + item.name.layout.height()],
                    &parts.text,
                    faded(theme.text, 0.55 * alpha),
                    0.0,
                );
            }
            // The actions: the row's own show on hover, "+" always on the song select.
            let icon_alpha = (hot
                .max(self.hover.of(hit_key(Some(PanelHit::Rename(i as u16)))))
                .max(self.hover.of(hit_key(Some(PanelHit::Delete(i as u16))))))
                * alpha;
            let held = panel.hold.filter(|(index, _)| usize::from(*index) == i);
            for (rect, icon, hit, danger) in [
                (parts.rename, Icon::Pen, PanelHit::Rename(i as u16), false),
                (parts.delete, Icon::Trash, PanelHit::Delete(i as u16), true),
            ] {
                let h = self.hover.of(hit_key(Some(hit)));
                let mark = (shapes.len(), text.len());
                if h > 0.0 {
                    rounded(
                        shapes,
                        c.white,
                        &rect,
                        6.0 * u,
                        faded(Color::rgb(1.0, 1.0, 1.0), 0.09 * h * alpha),
                    );
                }
                let ink = if danger && (h > 0.0 || held.is_some()) {
                    mix(theme.text, theme.error, h.max(f32::from(held.is_some())))
                } else {
                    theme.text
                };
                icons::push_icon(
                    text,
                    glyphs,
                    &rect,
                    0.62,
                    faded(ink, (0.5 + 0.4 * h) * icon_alpha),
                    icon,
                    theme,
                );
                self.press(c, hit, shapes, text, mark, &rect);
            }
            if let Some((_, hold)) = held {
                self.holds.push(
                    shapes,
                    &hold,
                    &parts.delete,
                    theme.error,
                    alpha,
                    c.now_ns,
                    c.white,
                    u,
                );
            }
            if panel.on_song_select {
                let h = self.hover.of(hit_key(Some(PanelHit::AddMap(i as u16))));
                let mark = (shapes.len(), text.len());
                rounded(
                    shapes,
                    c.white,
                    &parts.add,
                    6.0 * u,
                    faded(theme.accent, (0.14 + 0.2 * h) * alpha),
                );
                icons::push_icon(
                    text,
                    glyphs,
                    &parts.add,
                    0.62,
                    faded(theme.accent, alpha),
                    Icon::Plus,
                    theme,
                );
                self.press(
                    c,
                    PanelHit::AddMap(i as u16),
                    shapes,
                    text,
                    mark,
                    &parts.add,
                );
            }
            // The play button: an accent disc.
            let h = self.hover.of(hit_key(Some(PanelHit::Play(i as u16))));
            let play = grow(&parts.play, 0.08 * h);
            let mark = (shapes.len(), text.len());
            rounded(
                shapes,
                c.white,
                &play,
                play.width / 2.0,
                faded(mix(theme.widget_accent_fill, theme.accent, h), alpha),
            );
            icons::push_icon(
                text,
                glyphs,
                &play,
                0.5,
                faded(Color::rgb(1.0, 1.0, 1.0), alpha),
                Icon::Play,
                theme,
            );
            self.press(c, PanelHit::Play(i as u16), shapes, text, mark, &play);
        }
        if let Some((index, since, away)) = leave
            && let Some(old) = self.previous.playlists.get(index).cloned()
        {
            let mut rect = Rect {
                y: g.list.y + sizes.gap_top(index) - sizes.offset(scroll),
                height: sizes.playlist_row_height(&old),
                ..g.list
            };
            if theme.animations == Animations::Full {
                rect.x += ease_in_out(away) * design::AWAY * u;
            }
            let frac = visible_share(&rect, &g.list);
            if frac > 0.0 {
                let alpha = (1.0 - ease_in_out(away)) * frac;
                Self::lay_list(
                    &mut self.list_ghost,
                    type_setter,
                    theme,
                    u,
                    sizes.playlist_text_width(),
                    &old,
                    since ^ (index as u64) ^ 0x5bd1_e995,
                );
                let parts = g.playlist_row(rect, panel.on_song_select);
                let gap = 2.0 * u;
                let tile = (parts.collage.width - gap) / 2.0;
                for k in 0..COLLAGE {
                    let r = Rect {
                        x: parts.collage.x + (k % 2) as f32 * (tile + gap),
                        y: parts.collage.y + (k / 2) as f32 * (tile + gap),
                        width: tile,
                        height: tile,
                    };
                    Self::push_thumb(shapes, c, &r, 3.0 * u, None, alpha);
                }
                let item = &self.list_ghost;
                let block = item.name.layout.height() + item.detail.layout.height();
                let y0 = rect.y + (rect.height - block) / 2.0;
                put_text(
                    text,
                    glyphs,
                    theme,
                    &item.name,
                    [parts.text.x, y0],
                    &parts.text,
                    faded(theme.text, alpha),
                    0.0,
                );
                put_text(
                    text,
                    glyphs,
                    theme,
                    &item.detail,
                    [parts.text.x, y0 + item.name.layout.height()],
                    &parts.text,
                    faded(theme.text, 0.55 * alpha),
                    0.0,
                );
            }
        }
        text.clip_y_from(rows_first, g.list.y, g.list.y + g.list.height);
        shapes.clip_y_from(shapes_first, g.list.y, g.list.y + g.list.height);
        shapes.clip_x_from(shapes_first, g.list.x, g.list.x + g.list.width);
        text.clip_x_from(rows_first, g.list.x, g.list.x + g.list.width);
        // The footer: where the menu music plays from.
        let a = self.row_alpha(g.visible + 2, theme, c.now_ns, c.geom.detail.is_some());
        left_middle(
            text,
            glyphs,
            theme,
            &self.source_label,
            &g.source_label,
            faded(theme.text, 0.5 * a),
        );
        let hot = self.hover.of(hit_key(Some(PanelHit::Source)));
        let mark = (shapes.len(), text.len());
        rounded(
            shapes,
            c.white,
            &g.source,
            theme.button_radius * u,
            faded(mix(theme.bg[3], theme.bg[4], hot), a),
        );
        // The name of the source, laid out again when it changes.
        let name: &str = model.source.as_deref().unwrap_or(&self.source_library.text);
        if self.source_value.text != name {
            let name = name.to_owned();
            self.source_value.text = name;
            type_setter.lay_out_face(
                &mut self.source_value,
                theme.semibold_face(typography::MD * u),
            );
        }
        let value = Rect {
            x: g.source.x + 8.0 * u,
            width: (g.source.width - 8.0 * u - 22.0 * u).max(0.0),
            ..g.source
        };
        let y = value.y + (value.height - self.source_value.layout.height()) / 2.0;
        put_clipped(
            text,
            glyphs,
            theme,
            &self.source_value,
            [value.x, y],
            &value,
            faded(theme.accent, a),
            u,
        );
        let chevron = Rect {
            x: g.source.x + g.source.width - 22.0 * u,
            y: g.source.y,
            width: 18.0 * u,
            height: g.source.height,
        };
        icons::push_icon(
            text,
            glyphs,
            &chevron,
            0.6,
            faded(theme.accent, a),
            Icon::Chevron,
            theme,
        );
        self.press(c, PanelHit::Source, shapes, text, mark, &g.source);
        if g.options_visible > 0 {
            let mark = (shapes.len(), text.len());
            self.push_options(type_setter, shapes, text, glyphs, c, model);
            // It fades with its own level, and grows from the source button.
            let pose = popup_pose(theme, self.source, u);
            pose.apply(
                shapes,
                text,
                mark,
                [
                    g.source.x + g.source.width / 2.0,
                    g.source.y + g.source.height,
                ],
            );
        }
    }

    fn push_new_row(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        rect: &Rect,
        alpha: f32,
    ) {
        let theme = &c.theme;
        let u = c.scale;
        let hot = self.hover.of(hit_key(Some(PanelHit::New)));
        let mark = (shapes.len(), text.len());
        let border = Rect {
            x: rect.x + 2.0 * u,
            y: rect.y + 2.0 * u,
            width: rect.width - 4.0 * u,
            height: rect.height - 4.0 * u,
        };
        dashed(
            shapes,
            c,
            &border,
            faded(theme.text, (0.16 + 0.2 * hot) * alpha),
        );
        let side = design::COLLAGE * u;
        let tile = Rect {
            x: rect.x + 6.0 * u,
            y: rect.y + (rect.height - side) / 2.0,
            width: side,
            height: side,
        };
        rounded(shapes, c.white, &tile, 7.0 * u, faded(theme.bg[2], alpha));
        icons::push_icon(
            text,
            glyphs,
            &tile,
            0.5,
            faded(theme.text, (0.6 + 0.3 * hot) * alpha),
            Icon::Plus,
            theme,
        );
        let area = Rect {
            x: tile.x + tile.width + 10.0 * u,
            width: (rect.x + rect.width - 8.0 * u - (tile.x + tile.width + 10.0 * u)).max(0.0),
            ..*rect
        };
        let block = self.new_title.layout.height() + self.new_hint.layout.height();
        let y0 = rect.y + (rect.height - block) / 2.0;
        put_clipped(
            text,
            glyphs,
            theme,
            &self.new_title,
            [area.x, y0],
            &area,
            faded(theme.text, alpha),
            u,
        );
        put_clipped(
            text,
            glyphs,
            theme,
            &self.new_hint,
            [area.x, y0 + self.new_title.layout.height()],
            &area,
            faded(theme.text, 0.55 * alpha),
            u,
        );
        self.press(c, PanelHit::New, shapes, text, mark, rect);
    }

    /// The field a playlist is renamed in: the text, selected or with a caret.
    #[allow(clippy::too_many_arguments)]
    fn push_edit(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        area: &Rect,
        buf: &EditBuf,
        alpha: f32,
    ) {
        let theme = &c.theme;
        let u = c.scale;
        let face = theme.semibold_face(typography::MD * u);
        self.edit.sync(type_setter, face, buf.as_str());
        let (drawn_ns, selection) = self.edit_seen;
        if c.now_ns.saturating_sub(drawn_ns) > EDIT_GONE_NS {
            // Another name than the last one drawn.
            self.edit_feedback.reset(c.now_ns);
            self.edit_scroll = 0.0;
        }
        self.edit_feedback.observe(buf.as_str(), c.now_ns);
        if selection != *buf.selection() {
            // The caret shows where it went.
            self.edit_feedback.reset(c.now_ns);
            self.edit_feedback.observe(buf.as_str(), c.now_ns);
        }
        self.edit_seen = (c.now_ns, *buf.selection());
        let field = Rect {
            x: area.x - 4.0 * u,
            y: area.y + area.height / 2.0 - 13.0 * u,
            width: area.width + 4.0 * u,
            height: 26.0 * u,
        };
        rounded(shapes, c.white, &field, 7.0 * u, faded(theme.bg[0], alpha));
        shapes.push_shape(&Shape {
            radius: 7.0 * u,
            outline: theme.outline_width * u,
            ..Shape::new(
                c.white.texture,
                c.white.uv,
                [field.x, field.y],
                [field.width, field.height],
                faded(theme.accent, alpha),
            )
        });
        let inner = Rect {
            x: field.x + 6.0 * u,
            width: (field.width - 12.0 * u).max(0.0),
            ..field
        };
        let y = field.y + (field.height - self.edit.line.layout.height()) / 2.0;
        let stops = self.edit.stops();
        self.edit_scroll = follow(
            self.edit_scroll,
            stops.x(buf.selection().head()),
            stops.width(),
            inner.width,
            2.0 * u,
        );
        self.edit.push(
            shapes,
            text,
            glyphs,
            c.white,
            theme,
            &inner,
            y,
            self.edit_scroll,
            buf.selection(),
            faded(theme.text, alpha),
            Some(self.edit_feedback.caret_alpha(c.now_ns, theme, true)),
            alpha,
            u,
        );
    }

    /// The open list of sources over the panel: the library, then the playlists.
    fn push_options(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        c: &Ctx,
        model: &PlayerSnapshot,
    ) {
        let theme = &c.theme;
        let g = &c.geom;
        let u = c.scale;
        let panel = &c.frame.panel;
        let card = Shape {
            radius: 9.0 * u,
            ..Shape::new(
                c.white.texture,
                c.white.uv,
                [g.options.x, g.options.y],
                [g.options.width, g.options.height],
                theme.bg[2],
            )
        };
        push_shadow(shapes, &card, theme, u, 1.0);
        shapes.push_shape(&card);
        shapes.push_shape(&Shape {
            outline: u.max(1.0),
            colour: faded(theme.text, 0.12),
            ..card
        });
        let count = model.playlists.len() + 1;
        let first = usize::from(panel.source_first).min(count.saturating_sub(g.options_visible));
        let current = model
            .source
            .as_ref()
            .and_then(|name| model.playlists.iter().position(|p| p.name == *name))
            .map_or(0, |k| k + 1);
        for k in first..count.min(first + g.options_visible) {
            let rect = g.option(k, first);
            let hot = self.hover.of(hit_key(Some(PanelHit::Option(k as u16))));
            let mark = (shapes.len(), text.len());
            if hot > 0.0 {
                rounded(
                    shapes,
                    c.white,
                    &rect,
                    6.0 * u,
                    faded(Color::rgb(1.0, 1.0, 1.0), 0.08 * hot),
                );
            }
            let ink = if k == current {
                theme.accent
            } else {
                theme.text
            };
            let line = if k == 0 {
                &self.source_library
            } else {
                let width = g.sizes(model).playlist_text_width();
                self.follow_list(type_setter, theme, u, width, model, k - 1);
                &self.lists[k - 1].option
            };
            let area = Rect {
                x: rect.x + 6.0 * u,
                width: (rect.width - 12.0 * u).max(0.0),
                ..rect
            };
            let y = rect.y + (rect.height - line.layout.height()) / 2.0;
            put_clipped(text, glyphs, theme, line, [area.x, y], &area, ink, u);
            self.press(c, PanelHit::Option(k as u16), shapes, text, mark, &rect);
        }
    }
}

/// Where `new` has the row `old` has not, when it is `old` with one row more.
fn inserted_at<T>(old: &[T], new: &[T], same: impl Fn(&T, &T) -> bool) -> Option<usize> {
    if new.len() != old.len() + 1 {
        return None;
    }
    Some(
        (0..old.len())
            .find(|&i| !same(&old[i], &new[i]))
            .unwrap_or(old.len()),
    )
}

/// Linear progress of a list change, using the same duration as its disappearing gap.
fn progress(theme: &Theme, now_ns: u64, since_ns: u64, ms: f32) -> f32 {
    let ms = fade_ms(theme, ms);
    crate::anim::progress(since_ns, now_ns, if ms > 0.0 { Theme::ns(ms) } else { 0 })
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn grow(rect: &Rect, share: f32) -> Rect {
    let dx = rect.width * share / 2.0;
    let dy = rect.height * share / 2.0;
    Rect {
        x: rect.x - dx,
        y: rect.y - dy,
        width: rect.width + 2.0 * dx,
        height: rect.height + 2.0 * dy,
    }
}

/// How much of `rect` (a row) is inside `window`, 0 to 1.
fn visible_share(rect: &Rect, window: &Rect) -> f32 {
    if rect.height <= 0.0 {
        return 0.0;
    }
    let top = rect.y.max(window.y);
    let bottom = (rect.y + rect.height).min(window.y + window.height);
    ((bottom - top) / rect.height).clamp(0.0, 1.0)
}

/// `line` centred in `rect`.
/// [`centre`] for a label that `fit_button` may have wrapped: its lines are in the middle of
/// the wrapped width already.
fn centre_fitted(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    line: &Line,
    fit: [f32; 2],
    rect: &Rect,
    colour: Color,
) {
    if fit[1] == 0.0 {
        return centre(text, glyphs, theme, line, rect, colour);
    }
    let position = [
        rect.x + (rect.width - fit[1]) / 2.0,
        rect.y + (rect.height - line.layout.height()) / 2.0,
    ];
    crate::text::push_text(text, &line.layout, position, colour, glyphs, theme);
}

fn centre(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    line: &Line,
    rect: &Rect,
    colour: Color,
) {
    let position = [
        rect.x + (rect.width - line.layout.width()) / 2.0,
        rect.y + (rect.height - line.layout.height()) / 2.0,
    ];
    crate::text::push_text(text, &line.layout, position, colour, glyphs, theme);
}

fn left_middle(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    line: &Line,
    rect: &Rect,
    colour: Color,
) {
    push_left(text, line, rect, 0.0, colour, glyphs, theme);
}

fn right_middle(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    line: &Line,
    rect: &Rect,
    colour: Color,
) {
    push_right(text, line, rect, 0.0, colour, glyphs, theme);
}

/// `line` at `position`, cut to the right edge of `area` with a soft fade.
#[allow(clippy::too_many_arguments)]
fn put_clipped(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    line: &Line,
    position: [f32; 2],
    area: &Rect,
    colour: Color,
    scale: f32,
) {
    let right = area.x + area.width;
    let clip = Clip {
        left: area.x.min(position[0]),
        right,
        fade_left: 0.0,
        fade_right: if position[0] + line.layout.width() > right {
            10.0 * scale
        } else {
            0.0
        },
    };
    crate::text::push_text_clipped(text, &line.layout, position, colour, &clip, glyphs, theme);
}

/// `line` at `position`, cut to the right edge of `area`; with `fade` above 0 the cut is soft
/// over that many pixels.
#[allow(clippy::too_many_arguments)]
fn put_text(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    line: &Line,
    position: [f32; 2],
    area: &Rect,
    colour: Color,
    fade: f32,
) {
    let right = area.x + area.width;
    let clip = Clip {
        left: area.x.min(position[0]),
        right,
        fade_left: 0.0,
        fade_right: if fade > 0.0 && position[0] + line.layout.width() > right {
            10.0 * fade
        } else {
            0.0
        },
    };
    crate::text::push_text_clipped(text, &line.layout, position, colour, &clip, glyphs, theme);
}

/// The title and the artist of a row, and its length when there is one.
#[allow(clippy::too_many_arguments)]
fn push_row_texts(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    row: &RowText,
    parts: &QueueRowParts,
    rect: &Rect,
    alpha: f32,
    scale: f32,
    fade: bool,
) {
    let has_length = !row.length.text.is_empty();
    let left = parts.thumb.x + parts.thumb.width + 8.0 * scale;
    let end = if has_length {
        parts.length.x
    } else if parts.add.width > 0.0 {
        parts.add.x
    } else {
        parts.close.x
    } - 4.0 * scale;
    let area = Rect {
        x: left,
        y: rect.y,
        width: (end - left).max(0.0),
        height: rect.height,
    };
    let block = row.title.layout.height() + row.artist.layout.height();
    let y0 = rect.y + (rect.height - block) / 2.0;
    // The wrapped rows end their lines where the words do: no fade at the edge.
    let fade = if fade { scale } else { 0.0 };
    put_text(
        text,
        glyphs,
        theme,
        &row.title,
        [left, y0],
        &area,
        faded(theme.text, alpha),
        fade,
    );
    put_text(
        text,
        glyphs,
        theme,
        &row.artist,
        [left, y0 + row.title.layout.height()],
        &area,
        faded(theme.text, 0.55 * alpha),
        fade,
    );
    if has_length {
        let x = parts.length.x + parts.length.width - row.length.layout.width();
        let y = rect.y + (rect.height - row.length.layout.height()) / 2.0;
        crate::text::push_text(
            text,
            &row.length.layout,
            [x, y],
            faded(theme.text, 0.45 * alpha),
            glyphs,
            theme,
        );
    }
}

/// A cross: the plus turned an eighth.
fn push_cross(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    theme: &Theme,
    rect: &Rect,
    colour: Color,
) {
    let first = text.len();
    icons::push_icon(text, glyphs, rect, 0.55, colour, Icon::Plus, theme);
    let map = Affine::about(rect.centre(), 1.0, std::f32::consts::FRAC_PI_4, [0.0, 0.0]);
    text.transform_from(first, &map, [1.0; 4]);
}

/// A dashed border: short bars along the four edges.
fn dashed(shapes: &mut ShapeBatch, c: &Ctx, rect: &Rect, colour: Color) {
    let u = c.scale;
    let thick = u.max(1.0);
    let dash = 5.0 * u;
    let gap = 3.5 * u;
    let mut bar = |x: f32, y: f32, w: f32, h: f32| {
        shapes.push_shape(&Shape::new(
            c.white.texture,
            c.white.uv,
            [x, y],
            [w, h],
            colour,
        ));
    };
    let mut x = rect.x + 4.0 * u;
    while x + dash <= rect.x + rect.width - 4.0 * u {
        bar(x, rect.y, dash, thick);
        bar(x, rect.y + rect.height - thick, dash, thick);
        x += dash + gap;
    }
    let mut y = rect.y + 4.0 * u;
    while y + dash <= rect.y + rect.height - 4.0 * u {
        bar(rect.x, y, thick, dash);
        bar(rect.x + rect.width - thick, y, thick, dash);
        y += dash + gap;
    }
}
