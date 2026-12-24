//! The skin builder screen (ADR-0193): a profile and its base skin on top, then three
//! columns (categories, the elements of a category, the sources of an element) and the
//! previews of the element's current and selected source on the right.
//!
//! The model ([`SkinBuilder`]) knows nothing of the disk: the application feeds it the
//! profiles, the skins, the sources the profile has and the previews, and does what the
//! returned [`BuilderEvent`]s ask. The draw side is [`SkinBuilderView`]. Neither the
//! input nor [`SkinBuilder::frame`] allocate.

use std::sync::Arc;

use slam_render::atlas::UvRect;
use slam_render::textures::TextureId;
use slam_skin::registry::{self, BUILDER_CATEGORIES, ELEMENTS, ElementDef};

use crate::menu::Rect;
use crate::results::board::mockup_scale;
use crate::settings_screen::SettingsInput;
use crate::theme::Theme;
use crate::widgets::DropdownLayout;

mod view;

pub use view::{BuilderLabels, COUNT_SLOT, NAME_SLOT, SkinBuilderView};

/// How many elements the registry has.
pub const ELEMENT_COUNT: usize = ELEMENTS.len();

/// The longest profile name the rename field takes, in bytes.
pub const NAME_MAX_BYTES: usize = 64;

/// Where an element's files come from, when the profile overrides the base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceChoice {
    /// The built-in default skin.
    Default,
    /// The skin at this index of the skins list.
    Skin(usize),
    /// The files in the profile's own folder.
    Files,
}

/// An uploaded image of a preview: the file's size in pixels and its density (2 for
/// `@2x`), like the results screen's skin images.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewSprite {
    pub texture: TextureId,
    pub uv: UvRect,
    pub size: [f32; 2],
    pub density: f32,
}

/// What a preview box shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preview {
    /// The element has no image there.
    None,
    /// The image is being loaded.
    Pending,
    Image(PreviewSprite),
    /// A sound element: the box offers to play it.
    Sample,
}

/// What the big picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewMode {
    /// A play with the profile, without its HUD.
    #[default]
    Play,
    /// The element alone.
    Element,
    /// The play with its HUD.
    Whole,
}

impl PreviewMode {
    pub const ALL: [PreviewMode; 3] = [PreviewMode::Play, PreviewMode::Element, PreviewMode::Whole];
}

/// The small pictures of the shown elements and sources, by their number in the list the
/// application keeps for the draw side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thumbs {
    /// By registry index.
    pub elements: Vec<(usize, Thumb)>,
    /// By source entry ([`SkinBuilder::choice_at`]).
    pub sources: Vec<(usize, Thumb)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thumb {
    pub shows: ThumbShows,
    /// The files the source itself has for the element; empty when it has none.
    pub files: Arc<str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbShows {
    Pending,
    Nothing,
    Sound,
    /// The picture of this number.
    Image(usize),
}

/// Whether the play's picture is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayPicture {
    #[default]
    None,
    Loading,
    Ready,
}

/// What the screen asks the application to do.
#[derive(Clone, Debug, PartialEq)]
pub enum BuilderEvent {
    /// The profile at this index of the list was picked.
    SelectProfile(usize),
    /// "Save as skin" was clicked: the application turns the profile into a skin folder and
    /// answers with [`SkinBuilder::set_notice`].
    SaveAsSkin,
    NewProfile,
    /// The rename field was confirmed. The field stays open until the application calls
    /// [`SkinBuilder::set_profiles`] (done) or [`SkinBuilder::set_name_taken`] (refused).
    Rename(String),
    /// The delete button was held long enough.
    DeleteProfile,
    /// The shown element changed (or the first frame came, or the profile did): the
    /// application loads its previews and whether "Own files" is available. The candidate
    /// is the element's current source until a [`BuilderEvent::Candidate`] says otherwise.
    ElementShown(&'static str),
    /// The source under the cursor changed: the application loads the "Selected" preview.
    /// `None` is "as in base".
    Candidate(Option<SourceChoice>),
    /// A source was picked for an element; `None` is "as in base" (drops the override).
    SetSource {
        element: &'static str,
        source: Option<SourceChoice>,
    },
    /// A click on a sample preview of the element.
    PlaySample(&'static str),
    Back,
}

/// What the line under the bar says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The profile was saved as a skin folder of this name.
    Saved(NameBuf),
    SaveFailed,
}

/// A name being typed, kept inline so typing does not allocate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameBuf {
    bytes: [u8; NAME_MAX_BYTES],
    len: u8,
}

impl NameBuf {
    pub const fn new() -> NameBuf {
        NameBuf {
            bytes: [0; NAME_MAX_BYTES],
            len: 0,
        }
    }

    /// `text`, cut at a character boundary to fit.
    pub fn from_text(text: &str) -> NameBuf {
        let mut buf = NameBuf::new();
        for c in text.chars() {
            if !buf.push(c) {
                break;
            }
        }
        buf
    }

    pub fn as_str(&self) -> &str {
        // Only whole characters are ever pushed.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }

    pub fn is_blank(&self) -> bool {
        self.as_str().trim().is_empty()
    }

    /// Appends `c`; control characters and a leading space are refused, and so is what
    /// does not fit.
    pub fn push(&mut self, c: char) -> bool {
        let at = usize::from(self.len);
        if c.is_control() || (c == ' ' && at == 0) || at + c.len_utf8() > NAME_MAX_BYTES {
            return false;
        }
        c.encode_utf8(&mut self.bytes[at..]);
        self.len += c.len_utf8() as u8;
        true
    }

    pub fn pop(&mut self) {
        if let Some(c) = self.as_str().chars().next_back() {
            self.len -= c.len_utf8() as u8;
        }
    }

    /// Erases the trailing spaces and then the word before them.
    pub fn pop_word(&mut self) {
        while self.as_str().ends_with(' ') {
            self.pop();
        }
        while self.as_str().chars().next_back().is_some_and(|c| c != ' ') {
            self.pop();
        }
    }
}

impl Default for NameBuf {
    fn default() -> NameBuf {
        NameBuf::new()
    }
}

/// The three columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Category,
    Element,
    Source,
}

impl Column {
    fn index(self) -> usize {
        self as usize
    }

    fn from_index(i: usize) -> Column {
        [Column::Category, Column::Element, Column::Source][i % 3]
    }
}

/// The two lists that open under the top bar's boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Profile,
}

/// An open list: the highlighted option and the first one shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenList {
    pub kind: ListKind,
    pub highlight: usize,
    pub scroll: usize,
}

/// What the pointer is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hover {
    #[default]
    None,
    ProfileBox,
    SaveAsSkin,
    New,
    Rename,
    Delete,
    Back,
    Category(usize),
    Element(usize),
    Source(usize),
    /// A preview box: 0 "Now", 1 "Selected".
    Preview(usize),
    /// An option of the open list.
    ListOption(usize),
    /// A mode of the big picture, in [`PreviewMode::ALL`]'s order.
    Mode(usize),
    /// The search over the elements or the sources.
    Search(Column),
}

/// Where the screen's parts are in a window: the 1920x1080 mockup at [`mockup_scale`], the
/// columns sharing the width.
#[derive(Clone, Copy, Debug)]
pub struct BuilderLayout {
    window: [f32; 2],
    scale: f32,
    pub back_button: Rect,
    pub title: Rect,
    pub profile_box: Rect,
    /// The room for the base skin's caption and name.
    pub base: Rect,
    pub save_button: Rect,
    pub new_button: Rect,
    pub rename_button: Rect,
    pub delete_button: Rect,
    /// The four panels: the columns' and the preview's.
    pub panels: [Rect; 4],
    /// The viewports of the three columns' lists.
    pub columns: [Rect; 3],
    /// The search fields of the elements and the sources.
    pub searches: [Rect; 2],
    pub row_heights: [f32; 3],
    /// The note about dropped files, under the sources.
    pub drop_hint: Rect,
    /// The big picture and the switch of what it shows.
    pub picture: Rect,
    pub modes: [Rect; 3],
    /// The "Now" and "Selected" cards, and the pictures in them.
    pub cards: [Rect; 2],
    pub previews: [Rect; 2],
    /// The line of the keys' hints and of the notice.
    pub hints: Rect,
    /// The room for the no-profile note.
    pub body: Rect,
}

const MARGIN: f32 = 40.0;
const GAP: f32 = 16.0;
/// The panels' widths in the mockup.
const PANELS: [f32; 4] = [230.0, 320.0, 622.0, 620.0];
const HEAD: f32 = 38.0;
const ROWS: [f32; 3] = [40.0, 68.0, 88.0];
/// The air under a row, in it.
const ROW_GAPS: [f32; 3] = [4.0, 4.0, 6.0];

impl BuilderLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> BuilderLayout {
        // Its four panels have no more room than at the menu scale of 1 (ADR-0275).
        let s = mockup_scale(width, height, theme) / theme.ui_scale.max(1.0);
        let rect = |x: f32, y: f32, width: f32, height: f32| Rect {
            x,
            y,
            width: width.max(0.0),
            height: height.max(0.0),
        };
        let m = MARGIN * s;
        let bar = (theme.toolbar_extent() * theme.scale(height)).max(44.0 * s);
        let top = bar + 20.0 * s;
        let tall = 42.0 * s;
        let back_button = rect(m, top, 36.0 * s, tall);
        let title = rect(m + 46.0 * s, top, 224.0 * s, tall);
        let profile_box = rect(title.x + title.width + 10.0 * s, top, 270.0 * s, tall);
        let mut right = width - m;
        let mut button = |w: f32| {
            right -= w * s;
            let r = rect(right, top, w * s, tall);
            right -= 12.0 * s;
            r
        };
        let [delete_button, save_button, rename_button, new_button] =
            [250.0, 244.0, 208.0, 130.0].map(&mut button);
        let base_x = profile_box.x + profile_box.width + 24.0 * s;
        let base = rect(base_x, top, new_button.x - 16.0 * s - base_x, tall);
        let y = top + tall + 24.0 * s;
        let hints = rect(m, height - 50.0 * s, width - 2.0 * m, 26.0 * s);
        let body = rect(m, y, width - 2.0 * m, hints.y - 24.0 * s - y);
        let room = (body.width - 3.0 * GAP * s).max(0.0);
        let total: f32 = PANELS.iter().sum();
        let mut x = m;
        let panels = PANELS.map(|w| {
            let r = rect(x, y, room * w / total, body.height);
            x += r.width + GAP * s;
            r
        });
        let head = HEAD * s;
        let search = |p: &Rect| rect(p.x + 10.0 * s, y + head, p.width - 20.0 * s, 40.0 * s);
        let searches = [search(&panels[1]), search(&panels[2])];
        let hint_h = 62.0 * s;
        let list = |i: usize| {
            let p = panels[i];
            let from = if i == 0 {
                y + head
            } else {
                y + head + 48.0 * s
            };
            let low = y + p.height - 8.0 * s - if i == 2 { hint_h } else { 0.0 };
            rect(p.x + 8.0 * s, from, p.width - 16.0 * s, low - from)
        };
        let columns = [list(0), list(1), list(2)];
        let drop_hint = rect(
            columns[2].x,
            columns[2].y + columns[2].height + 6.0 * s,
            columns[2].width,
            hint_h - 10.0 * s,
        );
        let p = panels[3];
        let cards_h = (258.0 * s).min(p.height * 0.32);
        let modes_h = 38.0 * s;
        let picture_h = (p.width * 9.0 / 16.0).min(p.height - head - modes_h - cards_h - 38.0 * s);
        let picture = rect(p.x, y + head, p.width, picture_h).whole_pixels();
        let my = picture.y + picture.height + 12.0 * s;
        let mode_w = (p.width - 24.0 * s) / 3.0;
        let modes = [0.0, 1.0, 2.0].map(|i| rect(p.x + 12.0 * s + i * mode_w, my, mode_w, modes_h));
        let cy = my + modes_h + 14.0 * s;
        let card_w = (p.width - 36.0 * s) / 2.0;
        let cards = [0.0, 1.0].map(|i| {
            rect(
                p.x + 12.0 * s + i * (card_w + 12.0 * s),
                cy,
                card_w,
                cards_h,
            )
        });
        let previews = cards.map(|c| {
            rect(
                c.x + 12.0 * s,
                c.y + 56.0 * s,
                c.width - 24.0 * s,
                c.height - 68.0 * s,
            )
        });
        BuilderLayout {
            window: [width, height],
            scale: s,
            back_button,
            title,
            profile_box,
            base,
            save_button,
            new_button,
            rename_button,
            delete_button,
            panels,
            columns,
            searches,
            row_heights: ROWS.map(|h| h * s),
            drop_hint,
            picture,
            modes,
            cards,
            previews,
            hints,
            body,
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn window(&self) -> [f32; 2] {
        self.window
    }

    /// How many whole rows a column shows.
    pub fn visible_rows(&self, column: usize) -> usize {
        if self.row_heights[column] <= 0.0 {
            return 0;
        }
        ((self.columns[column].height / self.row_heights[column]).floor() as usize).max(1)
    }

    /// The place of row `row` of column `column` when it is scrolled to `scroll`, with the
    /// air under it left out.
    pub fn row_rect(&self, column: usize, row: usize, scroll: usize) -> Rect {
        let c = self.columns[column];
        Rect {
            y: c.y + self.row_heights[column] * (row as f32 - scroll as f32),
            height: self.row_heights[column] - ROW_GAPS[column] * self.scale,
            ..c
        }
    }

    /// The row of `column` under the point, whatever the column holds.
    pub fn row_at(&self, column: usize, scroll: usize, x: f32, y: f32) -> Option<usize> {
        let c = self.columns[column];
        let tall = self.row_heights[column];
        if !c.contains(x, y) || tall <= 0.0 {
            return None;
        }
        Some(((y - c.y) / tall) as usize + scroll)
    }

    fn column_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..3).find(|&i| self.columns[i].contains(x, y))
    }

    fn list(&self, kind: ListKind, count: usize, scroll: usize) -> DropdownLayout {
        let bounds = match kind {
            ListKind::Profile => self.profile_box,
        };
        DropdownLayout::new(bounds, count, self.scale)
            .within(self.window[1])
            .scrolled(scroll)
    }
}

/// The screen as the draw side sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct BuilderFrame {
    pub profiles: Arc<[String]>,
    pub profile: Option<usize>,
    pub skins: Arc<[String]>,
    /// The base skin's name; `None` is the built-in default skin.
    pub base: Option<Arc<str>>,
    pub notice: Option<Notice>,
    /// The override of each element, in the registry's order.
    pub sources: [Option<SourceChoice>; ELEMENT_COUNT],
    pub files_available: bool,
    pub now: Preview,
    pub selected: Preview,
    pub category: usize,
    pub element: usize,
    /// The source under the cursor: 0 is "as in base", 1 the built-in skin, then the
    /// skins, and "Own files" last.
    pub cursor: usize,
    pub column: Column,
    pub scroll: [usize; 3],
    pub hover: Hover,
    pub open: Option<OpenList>,
    pub rename: Option<NameBuf>,
    pub name_taken: bool,
    pub hold_since: Option<u64>,
    pub hold_ns: u64,
    pub mode: PreviewMode,
    /// What is typed over the elements and the sources.
    pub queries: [NameBuf; 2],
    /// The elements' names in the screen's language, by registry index.
    pub element_names: Arc<[String]>,
    pub thumbs: Arc<Thumbs>,
    pub picture: PlayPicture,
    /// What the pointer pressed last, how many presses there were, and whether it still
    /// holds.
    pub pressed: (Hover, u32, bool),
}

impl BuilderFrame {
    /// The registry indices of the listed elements: the category's, or all that match the
    /// search.
    pub fn listed_elements(&self) -> impl Iterator<Item = usize> + '_ {
        listed_elements(self.category, &self.queries[0], &self.element_names)
    }

    /// The listed source entries.
    pub fn listed_sources(&self) -> impl Iterator<Item = usize> + '_ {
        listed_sources(&self.skins, &self.queries[1])
    }

    /// The registry index of the shown element.
    pub fn shown_index(&self) -> Option<usize> {
        element_of(self.category, self.element).map(|(i, _)| i)
    }

    /// The registry index and definition of the shown category's element `i`.
    pub fn element_def(&self, i: usize) -> Option<(usize, &'static ElementDef)> {
        element_of(self.category, i)
    }

    /// How far the delete hold is at `now_ns`, 0 to 1.
    pub fn hold_progress(&self, now_ns: u64) -> f32 {
        match self.hold_since {
            Some(since) if self.hold_ns > 0 => {
                (now_ns.saturating_sub(since) as f64 / self.hold_ns as f64).min(1.0) as f32
            }
            Some(_) => 1.0,
            None => 0.0,
        }
    }
}

/// Whether `text` has `query` in it, whatever their case. Does not allocate.
fn matches_query(text: &str, query: &str) -> bool {
    let mut rest = text.chars();
    loop {
        let mut here = rest.clone().flat_map(char::to_lowercase);
        if query
            .trim()
            .chars()
            .flat_map(char::to_lowercase)
            .all(|c| here.next() == Some(c))
        {
            return true;
        }
        if rest.next().is_none() {
            return false;
        }
    }
}

fn listed_elements<'a>(
    category: usize,
    query: &'a NameBuf,
    names: &'a [String],
) -> impl Iterator<Item = usize> + 'a {
    let shown = BUILDER_CATEGORIES.get(category).copied();
    ELEMENTS.iter().enumerate().filter_map(move |(i, e)| {
        let listed = if query.is_blank() {
            Some(e.category) == shown
        } else {
            BUILDER_CATEGORIES.contains(&e.category)
                && names
                    .get(i)
                    .is_some_and(|name| matches_query(name, query.as_str()))
        };
        listed.then_some(i)
    })
}

/// "As in base", built-in, the skins and "Own files"; with a search the skins that match.
fn listed_sources<'a>(skins: &'a [String], query: &'a NameBuf) -> impl Iterator<Item = usize> + 'a {
    (0..3 + skins.len()).filter(move |&i| {
        query.is_blank()
            || (2..2 + skins.len()).contains(&i) && matches_query(&skins[i - 2], query.as_str())
    })
}

fn element_of(category: usize, i: usize) -> Option<(usize, &'static ElementDef)> {
    let cat = *BUILDER_CATEGORIES.get(category)?;
    ELEMENTS
        .iter()
        .enumerate()
        .filter(|(_, e)| e.category == cat)
        .nth(i)
}

/// A sound element has samples and no images.
pub fn is_sound(element: &ElementDef) -> bool {
    element.textures.is_empty() && !element.samples.is_empty()
}

/// The screen on the update thread.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinBuilder {
    profiles: Arc<[String]>,
    profile: Option<usize>,
    skins: Arc<[String]>,
    base: Option<Arc<str>>,
    notice: Option<Notice>,
    sources: [Option<SourceChoice>; ELEMENT_COUNT],
    files_available: bool,
    now: Preview,
    selected: Preview,
    category: usize,
    element: usize,
    cursor: usize,
    column: Column,
    scroll: [usize; 3],
    hover: Hover,
    pointer: [f32; 2],
    open: Option<OpenList>,
    rename: Option<NameBuf>,
    name_taken: bool,
    hold_since: Option<u64>,
    hold_ns: u64,
    shown_pending: bool,
    mode: PreviewMode,
    queries: [NameBuf; 2],
    element_names: Arc<[String]>,
    thumbs: Arc<Thumbs>,
    picture: PlayPicture,
    pressed: (Hover, u32, bool),
}

impl Default for SkinBuilder {
    fn default() -> SkinBuilder {
        SkinBuilder::new()
    }
}

impl SkinBuilder {
    pub fn new() -> SkinBuilder {
        SkinBuilder {
            profiles: Arc::from(Vec::new()),
            profile: None,
            skins: Arc::from(Vec::new()),
            base: None,
            notice: None,
            sources: [None; ELEMENT_COUNT],
            files_available: false,
            now: Preview::None,
            selected: Preview::None,
            category: 0,
            element: 0,
            cursor: 0,
            column: Column::Category,
            scroll: [0; 3],
            hover: Hover::None,
            pointer: [0.0; 2],
            open: None,
            rename: None,
            name_taken: false,
            hold_since: None,
            hold_ns: 1_000_000_000,
            shown_pending: false,
            mode: PreviewMode::Play,
            queries: [NameBuf::new(); 2],
            element_names: Arc::from(Vec::new()),
            thumbs: Arc::default(),
            picture: PlayPicture::None,
            pressed: (Hover::None, 0, false),
        }
    }

    // ---- State the application feeds in. ----

    /// The profiles and the selected one. Closes the lists and the rename field, and asks
    /// for the shown element's previews again.
    pub fn set_profiles(&mut self, names: Arc<[String]>, selected: Option<usize>) {
        self.profiles = names;
        self.profile = selected.filter(|&i| i < self.profiles.len());
        self.open = None;
        self.rename = None;
        self.name_taken = false;
        self.hold_since = None;
        self.shown_pending = self.profile.is_some();
        self.sync_cursor();
    }

    /// The folders of `Skins`.
    pub fn set_skins(&mut self, names: Arc<[String]>) {
        self.skins = names;
        self.open = None;
        self.sync_cursor();
    }

    /// The name the base skin box shows; `None` is the built-in default skin. A name, not an
    /// index: the base may not be in the skins list.
    pub fn set_base_name(&mut self, base: Option<Arc<str>>) {
        self.base = base;
    }

    /// The line under the bar; cleared by any other event the screen emits.
    pub fn set_notice(&mut self, notice: Option<Notice>) {
        self.notice = notice;
    }

    /// The profile's override of an element; unknown ids are ignored.
    pub fn set_source(&mut self, element_id: &str, source: Option<SourceChoice>) {
        if let Some(i) = ELEMENTS.iter().position(|e| e.id == element_id) {
            self.sources[i] = source;
            if self.shown_index() == Some(i) {
                self.sync_cursor();
            }
        }
    }

    /// Forgets every override (another profile came).
    pub fn clear_sources(&mut self) {
        self.sources = [None; ELEMENT_COUNT];
        self.sync_cursor();
    }

    /// Whether "Own files" can be picked for the shown element.
    pub fn set_files_available(&mut self, available: bool) {
        self.files_available = available;
    }

    /// The previews of the shown element's current source and of the source under the
    /// cursor.
    pub fn set_previews(&mut self, now: Preview, selected: Preview) {
        self.now = now;
        self.selected = selected;
    }

    /// The rename was refused: the name is taken.
    pub fn set_name_taken(&mut self, taken: bool) {
        self.name_taken = taken;
    }

    /// The names the search over the elements looks in, by registry index.
    pub fn set_element_names(&mut self, names: Arc<[String]>) {
        self.element_names = names;
    }

    pub fn set_thumbs(&mut self, thumbs: Arc<Thumbs>) {
        self.thumbs = thumbs;
    }

    /// Whether the picture of the play is there.
    pub fn set_picture(&mut self, picture: PlayPicture) {
        self.picture = picture;
    }

    /// How long the delete button must be held.
    pub fn set_hold_ns(&mut self, ns: u64) {
        self.hold_ns = ns;
    }

    // ---- Reading. ----

    /// How far the held delete is at `now_ns`, 0 to 1.
    pub fn delete_progress(&self, now_ns: u64) -> f32 {
        self.hold_since.map_or(0.0, |since| {
            let held = now_ns.saturating_sub(since) as f64;
            (held / self.hold_ns.max(1) as f64).min(1.0) as f32
        })
    }

    pub fn has_profile(&self) -> bool {
        self.profile.is_some()
    }

    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    pub fn column(&self) -> Column {
        self.column
    }

    pub fn category(&self) -> usize {
        self.category
    }

    pub fn element_index(&self) -> usize {
        self.element
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn mode(&self) -> PreviewMode {
        self.mode
    }

    /// The registry indices of the elements in view, and the source entries in view.
    pub fn in_view(
        &self,
        layout: &BuilderLayout,
    ) -> (
        impl Iterator<Item = usize> + '_,
        impl Iterator<Item = usize> + '_,
    ) {
        // One more than fits whole: the next is cut by the edge.
        let [elements, sources] = [1, 2].map(|c| layout.visible_rows(c) + 1);
        (
            self.listed_elements().skip(self.scroll[1]).take(elements),
            self.listed_sources().skip(self.scroll[2]).take(sources),
        )
    }

    fn listed_elements(&self) -> impl Iterator<Item = usize> + '_ {
        listed_elements(self.category, &self.queries[0], &self.element_names)
    }

    fn listed_sources(&self) -> impl Iterator<Item = usize> + '_ {
        listed_sources(&self.skins, &self.queries[1])
    }

    pub fn open_list(&self) -> Option<OpenList> {
        self.open
    }

    /// The element shown now.
    pub fn shown(&self) -> Option<&'static ElementDef> {
        element_of(self.category, self.element).map(|(_, e)| e)
    }

    fn shown_index(&self) -> Option<usize> {
        element_of(self.category, self.element).map(|(i, _)| i)
    }

    /// The entries of the sources column: "as in base", built-in, the skins, "Own files".
    pub fn source_count(&self) -> usize {
        3 + self.skins.len()
    }

    /// The source entry `i` stands for; `None` is "as in base".
    pub fn choice_at(&self, i: usize) -> Option<SourceChoice> {
        let skins = self.skins.len();
        match i {
            0 => None,
            1 => Some(SourceChoice::Default),
            i if i < 2 + skins => Some(SourceChoice::Skin(i - 2)),
            _ => Some(SourceChoice::Files),
        }
    }

    fn entry_of(&self, choice: Option<SourceChoice>) -> usize {
        match choice {
            None => 0,
            Some(SourceChoice::Default) => 1,
            Some(SourceChoice::Skin(i)) if i < self.skins.len() => 2 + i,
            Some(SourceChoice::Skin(_)) => 0,
            Some(SourceChoice::Files) => 2 + self.skins.len(),
        }
    }

    /// Whether source entry `i` can be picked: "Own files" only when there are files.
    pub fn selectable(&self, i: usize) -> bool {
        i < self.source_count() && (i + 1 < self.source_count() || self.files_available)
    }

    /// What the draw side shows.
    pub fn frame(&self) -> BuilderFrame {
        BuilderFrame {
            profiles: Arc::clone(&self.profiles),
            profile: self.profile,
            skins: Arc::clone(&self.skins),
            base: self.base.clone(),
            notice: self.notice,
            sources: self.sources,
            files_available: self.files_available,
            now: self.now,
            selected: self.selected,
            category: self.category,
            element: self.element,
            cursor: self.cursor,
            column: self.column,
            scroll: self.scroll,
            hover: self.hover,
            open: self.open,
            rename: self.rename,
            name_taken: self.name_taken,
            hold_since: self.hold_since,
            hold_ns: self.hold_ns,
            mode: self.mode,
            queries: self.queries,
            element_names: Arc::clone(&self.element_names),
            thumbs: Arc::clone(&self.thumbs),
            picture: self.picture,
            pressed: self.pressed,
        }
    }

    // ---- Time. ----

    /// Events that come without input: the first `ElementShown` (and after
    /// [`SkinBuilder::set_profiles`]), and the completed delete hold. Call it every tick.
    pub fn poll(&mut self, now_ns: u64) -> Option<BuilderEvent> {
        if self.shown_pending {
            self.shown_pending = false;
            return self.shown().map(|e| BuilderEvent::ElementShown(e.id));
        }
        let since = self.hold_since?;
        if now_ns.saturating_sub(since) >= self.hold_ns {
            self.hold_since = None;
            return self.profile.map(|_| BuilderEvent::DeleteProfile);
        }
        None
    }

    /// The delete key (or button) is held or let go.
    pub fn hold_delete(&mut self, held: bool, now_ns: u64) {
        if !held {
            self.hold_since = None;
        } else if self.profile.is_some() && self.rename.is_none() && self.hold_since.is_none() {
            self.hold_since = Some(now_ns);
        }
    }

    // ---- Input. ----

    /// One input at `now_ns`. `Clear` (the Delete key) holds the delete; the application
    /// lets it go with [`SkinBuilder::hold_delete`].
    pub fn input(
        &mut self,
        input: SettingsInput,
        layout: &BuilderLayout,
        now_ns: u64,
    ) -> Option<BuilderEvent> {
        match input {
            SettingsInput::PointerRelease => self.pressed.2 = false,
            SettingsInput::PointerPress { x, y } => {
                let on = match (self.rename, self.open) {
                    (None, None) => self.hit(x, y, layout),
                    _ => Hover::None,
                };
                self.pressed = (on, self.pressed.1.wrapping_add(1), true);
            }
            _ => {}
        }
        let event = self.handle(input, layout, now_ns);
        if event.is_some() && event != Some(BuilderEvent::SaveAsSkin) {
            self.notice = None;
        }
        event
    }

    fn handle(
        &mut self,
        input: SettingsInput,
        layout: &BuilderLayout,
        now_ns: u64,
    ) -> Option<BuilderEvent> {
        if self.rename.is_some() {
            return self.rename_input(input);
        }
        if self.open.is_some() {
            return self.list_input(input, layout);
        }
        match input {
            SettingsInput::PointerMove { x, y } => self.pointer_move(x, y, layout),
            SettingsInput::PointerPress { x, y } => self.press(x, y, layout, now_ns),
            SettingsInput::PointerRelease => {
                self.hold_since = None;
                None
            }
            SettingsInput::Scroll { lines } => {
                self.scroll_wheel(lines, layout);
                None
            }
            // A search goes first.
            SettingsInput::Back if self.queries.iter().any(|q| !q.is_blank()) => {
                self.queries = [NameBuf::new(); 2];
                self.scroll[1] = 0;
                self.scroll[2] = 0;
                None
            }
            SettingsInput::Back => Some(BuilderEvent::Back),
            SettingsInput::Clear => {
                self.hold_delete(true, now_ns);
                None
            }
            _ if self.profile.is_none() => match input {
                SettingsInput::Activate => Some(BuilderEvent::NewProfile),
                _ => None,
            },
            SettingsInput::Type(c) => {
                self.search(|query| {
                    query.push(c);
                });
                None
            }
            SettingsInput::Erase => {
                self.search(NameBuf::pop);
                None
            }
            SettingsInput::EraseWord => {
                self.search(NameBuf::pop_word);
                None
            }
            SettingsInput::Up => self.step(false, layout),
            SettingsInput::Down => self.step(true, layout),
            SettingsInput::Left => {
                self.column = Column::from_index(self.column.index().saturating_sub(1));
                None
            }
            SettingsInput::Right => {
                self.column = Column::from_index((self.column.index() + 1).min(2));
                None
            }
            SettingsInput::NextSection => {
                self.column = Column::from_index(self.column.index() + 1);
                None
            }
            SettingsInput::PrevSection => {
                self.column = Column::from_index(self.column.index() + 2);
                None
            }
            SettingsInput::Activate => match self.column {
                Column::Category => {
                    self.column = Column::Element;
                    None
                }
                Column::Element => {
                    self.column = Column::Source;
                    None
                }
                Column::Source => self.pick_source(self.cursor),
            },
            _ => None,
        }
    }

    /// Changes what is typed over the focused column: the elements' from the categories too.
    fn search(&mut self, change: impl FnOnce(&mut NameBuf)) {
        let i = usize::from(self.column == Column::Source);
        change(&mut self.queries[i]);
        self.scroll[1 + i] = 0;
        if i == 0 {
            self.column = Column::Element;
        }
    }

    fn rename_input(&mut self, input: SettingsInput) -> Option<BuilderEvent> {
        let name = self.rename.as_mut()?;
        match input {
            SettingsInput::Type(c) => {
                name.push(c);
                self.name_taken = false;
            }
            SettingsInput::Erase => {
                name.pop();
                self.name_taken = false;
            }
            SettingsInput::EraseWord => {
                name.pop_word();
                self.name_taken = false;
            }
            SettingsInput::Activate => {
                if !name.is_blank() {
                    return Some(BuilderEvent::Rename(name.as_str().trim().to_owned()));
                }
            }
            SettingsInput::Back => {
                self.rename = None;
                self.name_taken = false;
            }
            _ => {}
        }
        None
    }

    fn list_count(&self, kind: ListKind) -> usize {
        match kind {
            ListKind::Profile => self.profiles.len(),
        }
    }

    fn open_list_at(&mut self, kind: ListKind, layout: &BuilderLayout) {
        let highlight = match kind {
            ListKind::Profile => self.profile.unwrap_or(0),
        };
        self.open = Some(OpenList {
            kind,
            highlight,
            scroll: 0,
        });
        self.follow_list(layout);
    }

    fn follow_list(&mut self, layout: &BuilderLayout) {
        let Some(mut open) = self.open else { return };
        let count = self.list_count(open.kind);
        let visible = layout.list(open.kind, count, open.scroll).visible().max(1);
        if open.highlight < open.scroll {
            open.scroll = open.highlight;
        } else if open.highlight >= open.scroll + visible {
            open.scroll = open.highlight + 1 - visible;
        }
        open.scroll = open.scroll.min(count.saturating_sub(visible));
        self.open = Some(open);
    }

    fn choose_option(&mut self, kind: ListKind, i: usize) -> Option<BuilderEvent> {
        self.open = None;
        match kind {
            ListKind::Profile => {
                (i < self.profiles.len()).then_some(BuilderEvent::SelectProfile(i))
            }
        }
    }

    fn list_input(&mut self, input: SettingsInput, layout: &BuilderLayout) -> Option<BuilderEvent> {
        let mut open = self.open?;
        let count = self.list_count(open.kind);
        match input {
            SettingsInput::Up if count > 0 => {
                open.highlight = (open.highlight + count - 1) % count;
            }
            SettingsInput::Down if count > 0 => open.highlight = (open.highlight + 1) % count,
            SettingsInput::Activate => return self.choose_option(open.kind, open.highlight),
            SettingsInput::Back => self.open = None,
            SettingsInput::PointerMove { x, y } => {
                self.pointer = [x, y];
                let list = layout.list(open.kind, count, open.scroll);
                if let Some(i) = list.option_at(x, y) {
                    open.highlight = i;
                }
                self.hover = list.option_at(x, y).map_or(Hover::None, Hover::ListOption);
            }
            SettingsInput::PointerPress { x, y } => {
                let list = layout.list(open.kind, count, open.scroll);
                return match list.option_at(x, y) {
                    Some(i) => self.choose_option(open.kind, i),
                    None => {
                        self.open = None;
                        None
                    }
                };
            }
            SettingsInput::Scroll { lines } => {
                let step = lines.round() as isize;
                let step = if step == 0 {
                    lines.signum() as isize
                } else {
                    step
                };
                let max = count.saturating_sub(layout.list(open.kind, count, 0).visible());
                open.scroll = open.scroll.saturating_add_signed(step).min(max);
            }
            _ => {}
        }
        if self.open.is_some() {
            self.open = Some(open);
            if matches!(input, SettingsInput::Up | SettingsInput::Down) {
                self.follow_list(layout);
            }
        }
        None
    }

    /// Up or down in the focused column.
    fn step(&mut self, forward: bool, layout: &BuilderLayout) -> Option<BuilderEvent> {
        let advance = |at: usize, count: usize| {
            if count == 0 {
                0
            } else if forward {
                (at + 1) % count
            } else {
                (at + count - 1) % count
            }
        };
        match self.column {
            Column::Category => {
                let to = advance(self.category, BUILDER_CATEGORIES.len());
                self.follow(0, to, layout);
                self.select_category(to)
            }
            Column::Element => {
                let count = self.listed_elements().count();
                let shown = self.shown_index();
                let to = match self.listed_elements().position(|i| Some(i) == shown) {
                    Some(at) => advance(at, count),
                    None => 0,
                };
                self.follow(1, to, layout);
                self.show_listed(to)
            }
            Column::Source => {
                let count = self.listed_sources().count();
                let at = self.listed_sources().position(|i| i == self.cursor);
                // From outside the list, its first is the next.
                let mut row = at.unwrap_or(if forward { count.saturating_sub(1) } else { 0 });
                let mut to = self.cursor;
                for _ in 0..count {
                    row = advance(row, count);
                    to = self.listed_sources().nth(row)?;
                    if self.selectable(to) {
                        break;
                    }
                }
                if to == self.cursor || !self.selectable(to) {
                    return None;
                }
                self.follow(2, row, layout);
                self.cursor = to;
                Some(BuilderEvent::Candidate(self.choice_at(to)))
            }
        }
    }

    /// Scrolls column `column` so `row` is in view.
    fn follow(&mut self, column: usize, row: usize, layout: &BuilderLayout) {
        let visible = layout.visible_rows(column);
        let scroll = &mut self.scroll[column];
        if row < *scroll {
            *scroll = row;
        } else if row >= *scroll + visible {
            *scroll = row + 1 - visible;
        }
    }

    fn select_category(&mut self, i: usize) -> Option<BuilderEvent> {
        // The category's own elements again.
        self.queries[0] = NameBuf::new();
        if i >= BUILDER_CATEGORIES.len() || i == self.category {
            return None;
        }
        self.category = i;
        self.element = 0;
        self.scroll[1] = 0;
        self.element_changed()
    }

    /// Shows the element in row `row` of the list, with its category.
    fn show_listed(&mut self, row: usize) -> Option<BuilderEvent> {
        let index = self.listed_elements().nth(row)?;
        if self.shown_index() == Some(index) {
            return None;
        }
        let own = ELEMENTS[index].category;
        self.category = BUILDER_CATEGORIES.iter().position(|c| *c == own)?;
        self.element = registry::elements_in(own).position(|e| e.id == ELEMENTS[index].id)?;
        self.element_changed()
    }

    fn element_changed(&mut self) -> Option<BuilderEvent> {
        self.files_available = false;
        self.now = Preview::None;
        self.selected = Preview::None;
        self.scroll[2] = 0;
        self.sync_cursor();
        self.shown().map(|e| BuilderEvent::ElementShown(e.id))
    }

    /// The cursor goes to the shown element's current source.
    fn sync_cursor(&mut self) {
        let current = self.shown_index().and_then(|i| self.sources[i]);
        self.cursor = self.entry_of(current);
    }

    fn pick_source(&mut self, i: usize) -> Option<BuilderEvent> {
        if !self.selectable(i) {
            return None;
        }
        let index = self.shown_index()?;
        let source = self.choice_at(i);
        self.sources[index] = source;
        self.cursor = i;
        Some(BuilderEvent::SetSource {
            element: ELEMENTS[index].id,
            source,
        })
    }

    fn hit(&self, x: f32, y: f32, layout: &BuilderLayout) -> Hover {
        let has = self.profile.is_some();
        let buttons = [
            (layout.new_button, Hover::New, true),
            (layout.rename_button, Hover::Rename, has),
            (layout.save_button, Hover::SaveAsSkin, has),
            (layout.delete_button, Hover::Delete, has),
            (layout.back_button, Hover::Back, true),
            (layout.profile_box, Hover::ProfileBox, has),
        ];
        if let Some((_, hover, _)) = buttons
            .iter()
            .find(|(rect, _, enabled)| *enabled && rect.contains(x, y))
        {
            return *hover;
        }
        if !has {
            return Hover::None;
        }
        if let Some(i) = (0..2).find(|&i| layout.cards[i].contains(x, y)) {
            return Hover::Preview(i);
        }
        if let Some(i) = (0..3).find(|&i| layout.modes[i].contains(x, y)) {
            return Hover::Mode(i);
        }
        for (r, column) in layout
            .searches
            .iter()
            .zip([Column::Element, Column::Source])
        {
            if r.contains(x, y) {
                return Hover::Search(column);
            }
        }
        let Some(column) = layout.column_at(x, y) else {
            return Hover::None;
        };
        let Some(row) = layout.row_at(column, self.scroll[column], x, y) else {
            return Hover::None;
        };
        match column {
            0 if row < BUILDER_CATEGORIES.len() => Hover::Category(row),
            1 if row < self.listed_elements().count() => Hover::Element(row),
            2 => self
                .listed_sources()
                .nth(row)
                .map_or(Hover::None, Hover::Source),
            _ => Hover::None,
        }
    }

    fn pointer_move(&mut self, x: f32, y: f32, layout: &BuilderLayout) -> Option<BuilderEvent> {
        self.pointer = [x, y];
        self.hover = self.hit(x, y, layout);
        if self.hold_since.is_some() && self.hover != Hover::Delete {
            self.hold_since = None;
        }
        if let Hover::Source(i) = self.hover
            && self.selectable(i)
            && i != self.cursor
        {
            self.cursor = i;
            return Some(BuilderEvent::Candidate(self.choice_at(i)));
        }
        None
    }

    fn press(
        &mut self,
        x: f32,
        y: f32,
        layout: &BuilderLayout,
        now_ns: u64,
    ) -> Option<BuilderEvent> {
        let hover = self.hit(x, y, layout);
        self.hover = hover;
        match hover {
            Hover::New => Some(BuilderEvent::NewProfile),
            Hover::Back => Some(BuilderEvent::Back),
            Hover::Delete => {
                self.hold_delete(true, now_ns);
                None
            }
            Hover::Rename => {
                let name = self.profiles.get(self.profile?)?;
                self.rename = Some(NameBuf::from_text(name));
                self.name_taken = false;
                None
            }
            Hover::ProfileBox => {
                self.open_list_at(ListKind::Profile, layout);
                None
            }
            Hover::SaveAsSkin => Some(BuilderEvent::SaveAsSkin),
            Hover::Category(i) => {
                self.column = Column::Category;
                self.select_category(i)
            }
            Hover::Element(i) => {
                self.column = Column::Element;
                self.show_listed(i)
            }
            Hover::Source(i) => {
                self.column = Column::Source;
                self.pick_source(i)
            }
            Hover::Preview(i) => {
                let shown = self.shown()?;
                let preview = if i == 0 { self.now } else { self.selected };
                (preview == Preview::Sample).then_some(BuilderEvent::PlaySample(shown.id))
            }
            Hover::Mode(i) => {
                self.mode = PreviewMode::ALL[i];
                None
            }
            Hover::Search(column) => {
                self.column = column;
                None
            }
            Hover::ListOption(_) | Hover::None => None,
        }
    }

    fn scroll_wheel(&mut self, lines: f32, layout: &BuilderLayout) {
        let Some(column) = layout.column_at(self.pointer[0], self.pointer[1]) else {
            return;
        };
        let count = match column {
            0 => BUILDER_CATEGORIES.len(),
            1 => self.listed_elements().count(),
            _ => self.listed_sources().count(),
        };
        let step = lines.round() as isize;
        let step = if step == 0 {
            lines.signum() as isize
        } else {
            step
        };
        let max = count.saturating_sub(layout.visible_rows(column));
        self.scroll[column] = self.scroll[column].saturating_add_signed(step).min(max);
    }
}

#[cfg(test)]
mod tests;
