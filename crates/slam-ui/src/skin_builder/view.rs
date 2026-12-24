//! The draw side of the skin builder screen. The texts are laid out when what they say, the
//! window or the theme change; a steady frame does not allocate once the batches have room.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, Sprite, SpriteBatch};
use slam_skin::registry::{self, BUILDER_CATEGORIES, ELEMENTS};
use slam_text::{FontRegistry, GlyphCache, NORMAL_WIDTH};

use super::{
    BuilderFrame, BuilderLayout, Column, Hover, NAME_MAX_BYTES, NameBuf, Notice, OpenList,
    PlayPicture, Preview, PreviewMode, PreviewSprite, SourceChoice, Thumb, ThumbShows, Thumbs,
    is_sound,
};
use crate::anim::{ease_out_cubic, progress};
use crate::choreography::{LayoutsPart, layouts_part};
use crate::hud_screen::{Hover as Lit, PREVIEW_TEXTURE, Press};
use crate::i18n::Localizer;
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::popup_motion::{PopupMotion, Pose};
use crate::results::board::text;
use crate::results::pen::Pen;
use crate::screen::Stage;
use crate::settings_screen::icons::Icon;
use crate::theme::{Animations, Theme, faded};
use crate::typing::push_caret;

/// Stands for `$name` in [`BuilderLabels::saved`].
pub const NAME_SLOT: &str = "\u{1}";
/// Stands for `$count` in [`BuilderLabels::changed`].
pub const COUNT_SLOT: &str = "\u{2}";

/// The texts of the screen, localised; the application builds them again when the language
/// changes ([`BuilderLabels::from_localizer`]).
#[derive(Clone, Debug, Default)]
pub struct BuilderLabels {
    pub title: String,
    pub profile: String,
    pub base: String,
    pub new: String,
    pub rename: String,
    pub delete: String,
    pub back: String,
    pub source_base: String,
    pub source_default: String,
    pub source_files: String,
    pub no_profile: String,
    pub preview_current: String,
    pub preview_selected: String,
    pub drop_hint: String,
    pub play_sample: String,
    pub no_image: String,
    pub name_taken: String,
    pub save_as_skin: String,
    /// `skin-builder-saved` formatted with [`NAME_SLOT`] for `$name`; the view puts the
    /// skin's name in its place.
    pub saved: String,
    pub save_failed: String,
    pub column_category: String,
    pub column_element: String,
    pub column_source: String,
    pub column_preview: String,
    pub search_element: String,
    pub search_source: String,
    pub as_base: String,
    pub no_files: String,
    pub drop_own: String,
    pub mode_play: String,
    pub mode_element: String,
    pub mode_whole: String,
    pub changed: String,
    pub key_column: String,
    pub key_choose: String,
    pub key_apply: String,
    pub key_back: String,
    pub no_play: String,
    /// The first option of the base list: `settings-option-default-skin`.
    pub default_skin: String,
    /// One per entry of `BUILDER_CATEGORIES`: `skin-category-<key>`.
    pub categories: Vec<String>,
    /// One per registry element, in its order: `skin-element-<id>`.
    pub elements: Vec<String>,
}

impl BuilderLabels {
    /// Resolves every key of the screen. Allocates: not for the hot path.
    pub fn from_localizer(loc: &Localizer) -> BuilderLabels {
        let text = |key: &str| loc.format(key, None).into_owned();
        BuilderLabels {
            title: text("skin-builder-title"),
            profile: text("skin-builder-profile"),
            base: text("skin-builder-base"),
            new: text("skin-builder-new"),
            rename: text("skin-builder-rename"),
            delete: text("skin-builder-delete"),
            back: text("skin-builder-back"),
            source_base: text("skin-builder-source-base"),
            source_default: text("skin-builder-source-default"),
            source_files: text("skin-builder-source-files"),
            no_profile: text("skin-builder-no-profile"),
            preview_current: text("skin-builder-preview-current"),
            preview_selected: text("skin-builder-preview-selected"),
            drop_hint: text("skin-builder-drop-hint"),
            play_sample: text("skin-builder-play-sample"),
            no_image: text("skin-builder-no-image"),
            name_taken: text("skin-builder-name-taken"),
            save_as_skin: text("skin-builder-save-as-skin"),
            saved: {
                let mut args = crate::i18n::FluentArgs::new();
                args.set("name", NAME_SLOT);
                loc.format("skin-builder-saved", Some(&args)).into_owned()
            },
            save_failed: text("skin-builder-save-failed"),
            column_category: text("skin-builder-column-category"),
            column_element: text("skin-builder-column-element"),
            column_source: text("skin-builder-column-source"),
            column_preview: text("skin-builder-column-preview"),
            search_element: text("skin-builder-search-element"),
            search_source: text("skin-builder-search-source"),
            as_base: text("skin-builder-as-base"),
            no_files: text("skin-builder-no-files"),
            drop_own: text("skin-builder-drop-own"),
            mode_play: text("skin-builder-mode-play"),
            mode_element: text("skin-builder-mode-element"),
            mode_whole: text("skin-builder-mode-whole"),
            changed: {
                let mut args = crate::i18n::FluentArgs::new();
                args.set("count", COUNT_SLOT);
                loc.format("skin-builder-changed", Some(&args)).into_owned()
            },
            key_column: text("skin-builder-key-column"),
            key_choose: text("skin-builder-key-choose"),
            key_apply: text("skin-builder-key-apply"),
            key_back: text("skin-builder-key-back"),
            no_play: text("skin-builder-no-play"),
            default_skin: text("settings-option-default-skin"),
            categories: BUILDER_CATEGORIES
                .iter()
                .map(|c| text(&format!("skin-category-{}", c.key())))
                .collect(),
            elements: slam_skin::registry::ELEMENTS
                .iter()
                .map(|e| text(&format!("skin-element-{}", e.id)))
                .collect(),
        }
    }
}

/// A size and weight of the mockup, at the screen's scale.
fn face(px: f32, weight: u16, s: f32) -> Face {
    Face {
        size: text(px) * s,
        weight,
        width: NORMAL_WIDTH,
    }
}

const TITLE: (f32, u16) = (15.0, 600);
const NOTE: (f32, u16) = (12.5, 500);
const CAPS: (f32, u16) = (12.5, 700);

/// Texts that stay while the screen is shown.
struct Fixed {
    title: Line,
    profile: Line,
    base: Line,
    buttons: [Line; 4],
    heads: [Line; 4],
    searches: [Line; 2],
    source_base: Line,
    source_default: Line,
    source_files: Line,
    as_base: Line,
    /// The note under "Own files" when there are none.
    no_files: Line,
    default_note: Line,
    no_profile: Line,
    modes: [Line; 3],
    current: Line,
    selected: Line,
    drop_hint: Line,
    play_sample: Line,
    no_image: Line,
    no_play: Line,
    name_taken: Line,
    save_failed: Line,
    /// The keys' names and what they do.
    keys: [(Line, Line); 4],
    categories: Vec<(Line, Line)>,
    elements: Vec<Line>,
}

/// What the lists were laid out for.
#[derive(Default)]
struct Key {
    size: [u32; 2],
    ui_scale: u32,
    skins: Option<Arc<[String]>>,
    profiles: Option<Arc<[String]>>,
    thumbs: Option<Arc<Thumbs>>,
}

/// How long what comes in takes, milliseconds, and how much later each next row starts.
const IN_MS: f32 = 240.0;
const ROW_LAG_MS: f32 = 16.0;
/// How far a row rises as it comes in, reference units.
const RISE: f32 = 12.0;

/// What a list shows, to tell when it shows something else.
type Listing = (Option<usize>, usize, NameBuf);

/// What moves between two states of the frame.
struct Moves {
    /// Where the chosen category, element and source are marked, in rows; `None`: nowhere.
    marks: [Option<f32>; 3],
    /// What the elements and the sources list, and since when.
    lists: [Option<(Listing, u64)>; 2],
    /// The pictures in the lists, by registry index and by source entry, and since when.
    thumbs: [Vec<(ThumbShows, u64)>; 2],
    /// What the boxes show and since when: the current, the selected.
    previews: [(Preview, u64); 2],
    mode: (PreviewMode, u64),
    /// The mode's plate, in segments.
    plate: f32,
    popup: PopupMotion,
    /// The presets' list as it was last open: it stays drawn on its way out.
    list: Option<OpenList>,
    listed: f32,
    notice: (Option<Notice>, u64),
    /// How much of the delete button is filled: it drains when it is let go early.
    held: f32,
    /// How far the buttons that need a preset are on, and the name is being changed.
    enabled: f32,
    renaming: f32,
    /// How far the elements' marks of a change are in, and the outlines of the searches.
    dots: [f32; super::ELEMENT_COUNT],
    searching: [f32; 2],
    /// The preset shown and its base, and since when; whether there is one, and since when.
    preset: (Option<usize>, u64),
    base: (Option<Arc<str>>, u64),
    has: (Option<bool>, u64),
}

impl Moves {
    fn new() -> Moves {
        Moves {
            marks: [None; 3],
            lists: [None; 2],
            thumbs: [
                vec![(ThumbShows::Pending, 0); super::ELEMENT_COUNT],
                Vec::new(),
            ],
            previews: [(Preview::Pending, 0); 2],
            mode: (PreviewMode::ALL[0], 0),
            plate: 0.0,
            popup: PopupMotion::default(),
            list: None,
            listed: 0.0,
            notice: (None, 0),
            held: 0.0,
            enabled: 0.0,
            renaming: 0.0,
            dots: [0.0; super::ELEMENT_COUNT],
            searching: [0.0; 2],
            preset: (None, 0),
            base: (None, 0),
            has: (None, 0),
        }
    }

    /// Follows `frame`; what glides has `left` of its way left. Allocates only when there
    /// are more sources than before.
    fn follow(&mut self, frame: &BuilderFrame, now_ns: u64, left: f32, theme: &Theme) {
        let glide = |shown: f32, to: f32| {
            let at = to + (shown - to) * left;
            if (at - to).abs() < 0.002 { to } else { at }
        };
        let [elements, sources] = frame.queries;
        let listings = [
            (frame.profile, frame.category, elements),
            (frame.profile, 0, sources),
        ];
        let mut fresh = [false; 2];
        for (i, listing) in listings.into_iter().enumerate() {
            fresh[i] = !matches!(self.lists[i], Some((was, _)) if was == listing);
            if fresh[i] {
                self.lists[i] = Some((listing, now_ns));
            }
        }
        let shown = frame.shown_index();
        let current = shown.and_then(|i| frame.sources[i]);
        let last = 2 + frame.skins.len();
        let source = match current {
            None => 0,
            Some(SourceChoice::Default) => 1,
            Some(SourceChoice::Skin(i)) => 2 + i,
            Some(SourceChoice::Files) => last,
        };
        let at = [
            frame.queries[0].is_blank().then_some(frame.category),
            frame.listed_elements().position(|i| Some(i) == shown),
            frame.listed_sources().position(|i| i == source),
        ];
        for (i, to) in at.into_iter().enumerate() {
            // In another list there is nowhere to come from.
            let stays = i == 0 || !fresh[i - 1];
            self.marks[i] = to.map(|to| match self.marks[i] {
                Some(shown) if stays => glide(shown, to as f32),
                _ => to as f32,
            });
        }
        if self.thumbs[1].len() <= last {
            self.thumbs[1].resize(last + 1, (ThumbShows::Pending, 0));
        }
        let lists = [&frame.thumbs.elements, &frame.thumbs.sources];
        for (known, list) in self.thumbs.iter_mut().zip(lists) {
            for (i, thumb) in list {
                if let Some(slot) = known.get_mut(*i)
                    && slot.0 != thumb.shows
                {
                    *slot = (thumb.shows, now_ns);
                }
            }
        }
        for (slot, preview) in self.previews.iter_mut().zip([frame.now, frame.selected]) {
            if slot.0 != preview {
                *slot = (preview, now_ns);
            }
        }
        if self.mode.0 != frame.mode {
            self.mode = (frame.mode, now_ns);
        }
        let mode = PreviewMode::ALL.iter().position(|m| *m == frame.mode);
        self.plate = glide(self.plate, mode.unwrap_or(0) as f32);
        if frame.open.is_some() {
            self.list = frame.open;
        }
        self.listed = self.popup.update(frame.open.is_some(), now_ns, theme);
        if frame.open.is_none() && self.listed <= 0.0 {
            self.list = None;
        }
        let on = |on: bool| f32::from(u8::from(on));
        let held = frame.hold_progress(now_ns);
        self.held = if held > 0.0 {
            held
        } else {
            glide(self.held, 0.0)
        };
        self.enabled = glide(self.enabled, on(frame.profile.is_some()));
        self.renaming = glide(self.renaming, on(frame.rename.is_some()));
        for (dot, source) in self.dots.iter_mut().zip(&frame.sources) {
            *dot = glide(*dot, on(source.is_some()));
        }
        for (level, query) in self.searching.iter_mut().zip(&frame.queries) {
            *level = glide(*level, on(!query.is_blank()));
        }
        if self.preset.0 != frame.profile {
            self.preset = (frame.profile, now_ns);
        }
        if self.base.0 != frame.base {
            self.base = (frame.base.clone(), now_ns);
        }
        if self.has.0 != Some(frame.profile.is_some()) {
            self.has = (Some(frame.profile.is_some()), now_ns);
        }
        if self.notice.0 != frame.notice {
            self.notice = (frame.notice, now_ns);
        }
    }
}

/// How far in something is that came `since`, `lag_ms` later than the first.
fn came(theme: &Theme, since: u64, now_ns: u64, lag_ms: f32) -> f32 {
    if theme.animations == Animations::Off {
        return 1.0;
    }
    let start = since.saturating_add(Theme::ns(lag_ms));
    ease_out_cubic(progress(start, now_ns, Theme::ns(IN_MS)))
}

/// The draw side of the screen.
pub struct SkinBuilderView {
    theme: Theme,
    ts: Typesetter,
    labels: BuilderLabels,
    fixed: Option<Fixed>,
    key: Key,
    /// Each skin's name over the sources, under an element and in a card.
    skins: Vec<[Line; 3]>,
    profiles: Vec<Line>,
    /// The files of the sources in view.
    files: Vec<(usize, Line)>,
    base: [Line; 3],
    changed: Line,
    changed_for: Option<usize>,
    typed: [Line; 3],
    notice: Line,
    notice_for: Option<Notice>,
    lit: Lit<Hover>,
    press: Press<Hover>,
    presses: u32,
    /// The lists' scrolls as they glide, in rows.
    scrolls: [f32; 3],
    last_ns: u64,
    moves: Moves,
}

impl SkinBuilderView {
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        labels: &BuilderLabels,
    ) -> SkinBuilderView {
        let empty = || Line::with_capacity(NAME_MAX_BYTES, 1);
        SkinBuilderView {
            theme,
            ts: Typesetter::new(registry, theme.font_weight),
            labels: labels.clone(),
            fixed: None,
            key: Key::default(),
            skins: Vec::new(),
            profiles: Vec::new(),
            files: Vec::new(),
            base: [empty(), empty(), empty()],
            changed: empty(),
            changed_for: None,
            typed: [empty(), empty(), empty()],
            notice: empty(),
            notice_for: None,
            lit: Lit::default(),
            press: Press::default(),
            presses: 0,
            scrolls: [0.0; 3],
            last_ns: 0,
            moves: Moves::new(),
        }
    }

    /// Takes another interface scale (ADR-0230). Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// Takes another theme; the texts are laid out again.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.fixed = None;
    }

    fn line(
        ts: &mut Typesetter,
        content: &str,
        (px, weight): (f32, u16),
        s: f32,
        width: f32,
    ) -> Line {
        let mut line = Line::new(content);
        ts.lay_out_wrapped(&mut line, face(px, weight, s), width.max(1.0));
        line
    }

    fn lay_out(&mut self, frame: &BuilderFrame, layout: &BuilderLayout) {
        let s = layout.scale();
        let [w, h] = layout.window();
        let size = [w.to_bits(), h.to_bits()];
        let ui_scale = self.theme.ui_scale.to_bits();
        let fresh = self.fixed.is_none() || self.key.size != size || self.key.ui_scale != ui_scale;
        let ts = &mut self.ts;
        let l = &self.labels;
        let source_w = layout.columns[2].width - 140.0 * s;
        let element_w = layout.columns[1].width - 90.0 * s;
        let card_w = layout.previews[0].width;
        if fresh {
            self.key = Key {
                size,
                ui_scale,
                ..Key::default()
            };
            self.changed_for = None;
            self.notice_for = None;
            for line in self.base.iter_mut().chain(&mut self.typed) {
                line.text.clear();
            }
            let mut line =
                |content: &str, look, width: f32| Self::line(ts, content, look, s, width);
            let button = |r: &Rect| r.width - 46.0 * s;
            let column = |i: usize| layout.columns[i].width - 24.0 * s;
            self.fixed = Some(Fixed {
                title: line(&l.title, (28.0, 600), layout.title.width),
                profile: line(&l.profile, (13.5, 500), 90.0 * s),
                base: line(&l.base, (13.5, 500), 150.0 * s),
                buttons: [
                    line(&l.new, TITLE, button(&layout.new_button)),
                    line(&l.rename, TITLE, button(&layout.rename_button)),
                    line(&l.save_as_skin, TITLE, button(&layout.save_button)),
                    line(&l.delete, TITLE, button(&layout.delete_button)),
                ],
                heads: [
                    line(&l.column_category, CAPS, column(0)),
                    line(&l.column_element, CAPS, column(1) * 0.6),
                    line(&l.column_source, CAPS, column(2)),
                    line(&l.column_preview, CAPS, layout.picture.width - 32.0 * s),
                ],
                searches: [
                    line(
                        &l.search_element,
                        (14.5, 500),
                        layout.searches[0].width - 50.0 * s,
                    ),
                    line(
                        &l.search_source,
                        (14.5, 500),
                        layout.searches[1].width - 50.0 * s,
                    ),
                ],
                source_base: line(&l.source_base, TITLE, source_w),
                source_default: line(&l.source_default, TITLE, source_w),
                source_files: line(&l.source_files, TITLE, source_w),
                as_base: line(&l.as_base, NOTE, element_w),
                no_files: line(&l.no_files, NOTE, source_w),
                default_note: line(&l.source_default, NOTE, element_w),
                no_profile: line(&l.no_profile, (16.5, 500), layout.body.width * 0.6),
                modes: [
                    line(&l.mode_play, (14.5, 600), layout.modes[0].width - 12.0 * s),
                    line(
                        &l.mode_element,
                        (14.5, 600),
                        layout.modes[1].width - 12.0 * s,
                    ),
                    line(&l.mode_whole, (14.5, 600), layout.modes[2].width - 12.0 * s),
                ],
                current: line(&l.preview_current, NOTE, card_w),
                selected: line(&l.preview_selected, NOTE, card_w),
                drop_hint: line(&l.drop_own, (13.5, 500), layout.drop_hint.width - 24.0 * s),
                play_sample: line(&l.play_sample, TITLE, card_w - 16.0 * s),
                no_image: line(&l.no_image, TITLE, card_w - 16.0 * s),
                no_play: line(&l.no_play, TITLE, layout.picture.width * 0.7),
                name_taken: line(&l.name_taken, (13.5, 500), layout.hints.width * 0.4),
                save_failed: line(&l.save_failed, (13.5, 500), layout.hints.width * 0.4),
                keys: [
                    ("Tab", &l.key_column),
                    ("\u{2191} \u{2193}", &l.key_choose),
                    ("Enter", &l.key_apply),
                    ("Esc", &l.key_back),
                ]
                .map(|(key, does)| {
                    (
                        line(key, (12.5, 600), 90.0 * s),
                        line(does, (13.5, 500), 260.0 * s),
                    )
                }),
                categories: l
                    .categories
                    .iter()
                    .zip(BUILDER_CATEGORIES)
                    .map(|(name, category)| {
                        let count = registry::elements_in(category).count().to_string();
                        (
                            line(name, (14.5, 500), column(0) - 44.0 * s),
                            line(&count, NOTE, 40.0 * s),
                        )
                    })
                    .collect(),
                elements: l
                    .elements
                    .iter()
                    .map(|name| line(name, TITLE, element_w - 16.0 * s))
                    .collect(),
            });
        }
        let same = |a: &Option<Arc<[String]>>, b: &Arc<[String]>| {
            a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b))
        };
        if !same(&self.key.skins, &frame.skins) {
            self.key.skins = Some(Arc::clone(&frame.skins));
            let mut line = |name: &String| {
                [
                    Self::line(ts, name, TITLE, s, source_w),
                    Self::line(ts, name, NOTE, s, element_w),
                    Self::line(ts, name, TITLE, s, card_w),
                ]
            };
            self.skins = frame.skins.iter().map(&mut line).collect();
        }
        if !same(&self.key.profiles, &frame.profiles) {
            self.key.profiles = Some(Arc::clone(&frame.profiles));
            let width = layout.profile_box.width - 36.0 * s;
            let mut line = |name: &String| Self::line(ts, name, TITLE, s, width);
            self.profiles = frame.profiles.iter().map(&mut line).collect();
        }
        if !self
            .key
            .thumbs
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, &frame.thumbs))
        {
            self.key.thumbs = Some(Arc::clone(&frame.thumbs));
            self.files.clear();
            for (entry, thumb) in &frame.thumbs.sources {
                if !thumb.files.is_empty() {
                    let line = Self::line(ts, &thumb.files, NOTE, s, source_w);
                    self.files.push((*entry, line));
                }
            }
        }
        let base: &str = frame.base.as_deref().unwrap_or(&l.default_skin);
        if self.base[0].text != base {
            let label = self.fixed.as_ref().map_or(0.0, |f| f.base.layout.width());
            let widths = [layout.base.width - label - 10.0 * s, source_w, card_w];
            for ((line, width), look) in self.base.iter_mut().zip(widths).zip([TITLE, NOTE, TITLE])
            {
                line.text.clear();
                line.text.push_str(base);
                ts.lay_out_wrapped(line, face(look.0, look.1, s), width.max(1.0));
            }
            // Two lines at most stand in the header.
            if self.base[0].layout.lines().len() > 2 {
                self.base[0].layout.clear();
            }
        }
        let changed = frame.sources.iter().flatten().count();
        if self.changed_for != Some(changed) {
            self.changed_for = Some(changed);
            let (head, tail) = l.changed.split_once(COUNT_SLOT).unwrap_or((&l.changed, ""));
            self.changed.text.clear();
            let _ = write!(self.changed.text, "{head}{changed}{tail}");
            ts.lay_out_face(&mut self.changed, face(12.5, 500, s));
        }
        if self.notice_for != frame.notice {
            self.notice_for = frame.notice;
            if let Some(Notice::Saved(name)) = frame.notice {
                let (head, tail) = l.saved.split_once(NAME_SLOT).unwrap_or((&l.saved, ""));
                self.notice.text.clear();
                let _ = write!(self.notice.text, "{head}{}{tail}", name.as_str());
                ts.lay_out_face(&mut self.notice, face(13.5, 500, s));
            }
        }
        let typed = [
            frame.rename.as_ref().map_or("", |name| name.as_str()),
            frame.queries[0].as_str(),
            frame.queries[1].as_str(),
        ];
        for (line, content) in self.typed.iter_mut().zip(typed) {
            if line.text != content || fresh {
                line.text.clear();
                line.text.push_str(content);
                ts.lay_out_face(line, face(14.5, 500, s));
            }
        }
    }

    /// Follows the pointer and the lists' scrolls.
    fn follow(&mut self, frame: &BuilderFrame, now_ns: u64) {
        self.lit.to(frame.hover, now_ns);
        let (on, count, held) = frame.pressed;
        if count != self.presses {
            self.presses = count;
            self.press = Press::down(on, now_ns);
        }
        if !held {
            self.press.release(now_ns);
        }
        let elapsed = now_ns.saturating_sub(self.last_ns) as f64 / 1e6;
        self.last_ns = now_ns;
        let window = f64::from(self.theme.results_window_ms.max(1.0)) / 4.0;
        let left = if self.theme.animations == crate::theme::Animations::Full {
            (-elapsed / window).exp() as f32
        } else {
            0.0
        };
        for (shown, &to) in self.scrolls.iter_mut().zip(&frame.scroll) {
            let to = to as f32;
            *shown = to + (*shown - to) * left;
            if (*shown - to).abs() < 0.002 {
                *shown = to;
            }
        }
        self.moves.follow(frame, now_ns, left, &self.theme);
    }

    /// Where the picture of the play goes: the size to render it at.
    pub fn picture_rect(width: f32, height: f32, theme: &Theme) -> Rect {
        BuilderLayout::new(width, height, theme).picture
    }

    /// Writes the screen into `shapes` and `text`; `picture` gives a small picture by its
    /// number. With the presets' list open, returns where it begins in both batches: it
    /// goes on a layer over everything before it.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        sprites: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &BuilderFrame,
        layout: &BuilderLayout,
        opacity: f32,
        stage: Stage,
        white: AtlasRegion,
        now_ns: u64,
        picture: &dyn Fn(usize) -> Option<PreviewSprite>,
    ) -> Option<(usize, usize)> {
        if opacity <= 0.0 || layout.scale() <= 0.0 {
            return None;
        }
        self.lay_out(frame, layout);
        self.follow(frame, now_ns);
        let theme = self.theme;
        let mut pen = Pen {
            shapes,
            text: sprites,
            glyphs,
            white,
            theme: &theme,
            s: layout.scale(),
            alpha: opacity,
            clip: None,
        };
        let draw = Draw {
            view: self,
            fixed: self.fixed.as_ref()?,
            layout,
            frame,
            now_ns,
            opacity,
            stage,
            picture,
        };
        draw.part(&mut pen, LayoutsPart::Header, Draw::header);
        if frame.profile.is_none() {
            draw.part(&mut pen, LayoutsPart::List, Draw::no_profile);
            return None;
        }
        draw.part(&mut pen, LayoutsPart::List, |draw, pen| {
            let alpha = pen.alpha;
            for column in [Draw::categories, Draw::elements, Draw::sources] {
                pen.alpha = alpha;
                column(draw, pen);
            }
        });
        draw.part(&mut pen, LayoutsPart::Picture, Draw::preview);
        draw.part(&mut pen, LayoutsPart::Hints, Draw::hints);
        draw.profiles(&mut pen)
    }
}

/// One frame's drawing.
struct Draw<'a> {
    view: &'a SkinBuilderView,
    fixed: &'a Fixed,
    layout: &'a BuilderLayout,
    frame: &'a BuilderFrame,
    now_ns: u64,
    opacity: f32,
    stage: Stage,
    picture: &'a dyn Fn(usize) -> Option<PreviewSprite>,
}

fn expand(r: &Rect, by: f32) -> Rect {
    Rect {
        x: r.x - by,
        y: r.y - by,
        width: r.width + 2.0 * by,
        height: r.height + 2.0 * by,
    }
}

impl Draw<'_> {
    fn part(&self, pen: &mut Pen<'_>, part: LayoutsPart, draw: impl FnOnce(&Self, &mut Pen<'_>)) {
        let pose = layouts_part(self.stage, part);
        let first = (pen.shapes.len(), pen.text.len());
        pen.alpha = self.opacity * pose.opacity;
        draw(self, pen);
        if !pose.is_rest() {
            let [w, h] = self.layout.window();
            let map = Affine::about([0.0; 2], 1.0, 0.0, [pose.dx * w, pose.dy * h]);
            pen.shapes.transform_from(first.0, &map, [1.0; 4]);
            pen.text.transform_from(first.1, &map, [1.0; 4]);
        }
    }

    /// How bright `on` is: under the pointer, and more as it is pressed.
    fn glow(&self, on: Hover) -> f32 {
        let t = &self.view.theme;
        self.view.lit.amount(on, self.now_ns, t) + self.view.press.amount(on, self.now_ns, t)
    }

    /// A control's box: a little smaller while it is pressed in.
    fn pressed(&self, r: &Rect, on: Hover) -> Rect {
        let t = &self.view.theme;
        let by = (1.0 - t.control_press_scale) * self.view.press.amount(on, self.now_ns, t) / 2.0;
        expand(r, -by * r.width.min(4.0 * r.height))
    }

    fn header(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        let (f, l, frame) = (self.fixed, self.layout, self.frame);
        let s = pen.s;
        let back = self.pressed(&l.back_button, Hover::Back);
        pen.rect(&back, faded(t.bg[3], self.glow(Hover::Back).min(1.0)), 10.0);
        pen.icon(Icon::ChevronLeft, back.centre(), 18.0 * s, t.text);
        pen.left(&f.title, l.title.x, l.title.centre()[1], t.text);
        let moves = &self.view.moves;
        let alpha = pen.alpha;
        let buttons = [
            (l.new_button, Hover::New, Icon::Plus, 1.0),
            (l.rename_button, Hover::Rename, Icon::Pen, moves.enabled),
            (
                l.save_button,
                Hover::SaveAsSkin,
                Icon::Export,
                moves.enabled,
            ),
            (l.delete_button, Hover::Delete, Icon::Trash, moves.enabled),
        ];
        for ((r, on, icon, enabled), label) in buttons.into_iter().zip(&f.buttons) {
            let glow = self.glow(on).min(1.0);
            let mut r = self.pressed(&r, on);
            if on == Hover::Delete && t.animations == Animations::Full {
                // It gives in more the longer it is held, and trembles towards the end.
                let shake = (moves.held - 0.5).max(0.0) * 3.0 * s;
                r = expand(&r, -2.0 * s * moves.held);
                r.x += (self.now_ns as f64 / 1e9 * 95.0).sin() as f32 * shake;
            }
            let (fill, ink) = match on {
                Hover::SaveAsSkin => (
                    Color::mix(t.primary, t.primary_light, 0.4 * glow),
                    Color::WHITE,
                ),
                Hover::Delete => (faded(t.error, 0.16 + 0.1 * glow), t.error),
                _ => (Color::mix(t.bg[2], t.bg[3], glow), t.text),
            };
            pen.alpha = alpha * (0.45 + 0.55 * enabled);
            pen.panel(&r, fill, 10.0);
            if on == Hover::Delete {
                let held = moves.held;
                if held > 0.0 {
                    // Cut from the whole plate, so that its corners stay round.
                    let first = pen.shapes.len();
                    pen.rect(&r, faded(t.error, 0.35 + 0.3 * held), 10.0);
                    pen.shapes.clip_x_from(first, r.x, r.x + r.width * held);
                }
            }
            // The sign and the word stand in the middle together, by the sign's ink: a plus is
            // far narrower than its box.
            let size = 18.0 * s;
            let [left, wide] = crate::widgets::icon_ink(icon).map(|v| v / 24.0 * size);
            let gap = 8.0 * s;
            let x = r.x + (r.width - wide - gap - label.layout.width()) / 2.0;
            let cy = r.centre()[1];
            let grown = if on == Hover::Delete {
                1.0 + 0.3 * moves.held
            } else {
                1.0
            };
            pen.icon(icon, [x - left + size / 2.0, cy], size * grown, ink);
            pen.left(label, x + wide + gap, cy, ink);
        }
        pen.alpha = alpha;
        if frame.profile.is_none() {
            return;
        }
        pen.alpha *= came(&t, moves.has.1, self.now_ns, 0.0);
        let whole = pen.alpha;
        if moves.renaming > 0.0 {
            let ring = faded(t.primary, moves.renaming);
            pen.rect(
                &expand(&l.profile_box, 2.0 * s * moves.renaming),
                ring,
                12.0,
            );
        }
        // The preset: its name to change, or to choose another.
        let r = l.profile_box;
        let cy = r.centre()[1];
        if frame.rename.is_some() {
            pen.rect(&r, t.bg[2], 10.0);
            self.typed(pen, 0, &r, 14.0 * s);
        } else {
            let r = self.pressed(&r, Hover::ProfileBox);
            let glow = self.glow(Hover::ProfileBox).min(1.0);
            pen.panel(&r, Color::mix(t.bg[2], t.bg[3], glow), 10.0);
            let mut x = r.x + 14.0 * s;
            pen.left(&f.profile, x, cy, faded(t.text, 0.68));
            x += f.profile.layout.width() + 10.0 * s;
            if let Some(name) = frame.profile.and_then(|i| self.view.profiles.get(i)) {
                let first = pen.text.len();
                let room = Rect {
                    x,
                    width: r.x + r.width - 34.0 * s - x,
                    ..r
                };
                pen.alpha = whole * came(&t, moves.preset.1, self.now_ns, 0.0);
                pen.left(name, x, cy, t.text);
                pen.alpha = whole;
                pen.text.clip_x_from(first, room.x, room.x + room.width);
            }
            let chevron = [r.x + r.width - 18.0 * s, cy];
            // It turns over as the list opens.
            let (first, turn) = (pen.text.len(), moves.listed * std::f32::consts::PI);
            pen.icon(Icon::Chevron, chevron, 14.0 * s, t.text);
            let turn = Affine::about(chevron, 1.0, turn, [0.0; 2]);
            pen.text.transform_from(first, &turn, [1.0; 4]);
        }
        // Without room for the name neither shows: the first source says it too.
        if !self.view.base[0].layout.lines().is_empty() {
            pen.left(&f.base, l.base.x, cy, faded(t.text, 0.68));
            let x = l.base.x + f.base.layout.width() + 10.0 * s;
            pen.alpha = whole * came(&t, moves.base.1, self.now_ns, 0.0);
            pen.left(&self.view.base[0], x, cy, t.text);
        }
        pen.alpha = alpha;
    }

    /// The typed text `i` (the name, the two searches) in `r` with its caret.
    fn typed(&self, pen: &mut Pen<'_>, i: usize, r: &Rect, inset: f32) {
        let t = *pen.theme;
        let s = pen.s;
        let line = &self.view.typed[i];
        let room = r.width - inset - 12.0 * s;
        let width = if line.text.is_empty() {
            0.0
        } else {
            line.layout.width()
        };
        // A long text shows its end.
        let x = r.x + inset - (width - room).max(0.0);
        let cy = r.centre()[1];
        if width > 0.0 {
            let first = pen.text.len();
            pen.left(line, x, cy, t.text);
            pen.text
                .clip_x_from(first, r.x + inset, r.x + r.width - 8.0 * s);
        }
        let beat = (self.now_ns as f64 / 1e9 * std::f64::consts::TAU).sin() as f32;
        push_caret(
            pen.shapes,
            pen.white,
            x + width,
            cy,
            text(14.5) * s * 1.3,
            (0.5 + 0.5 * beat) * pen.alpha,
            &t,
            s,
        );
    }

    fn no_profile(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        pen.panel(&self.layout.body, faded(t.bg[0], 0.9), 16.0);
        let ink = faded(t.text, 0.68);
        let came = came(&t, self.view.moves.has.1, self.now_ns, 0.0);
        let [x, y] = self.layout.body.centre();
        let at = [x, y + (1.0 - came) * RISE * pen.s];
        pen.centred(&self.fixed.no_profile, at, faded(ink, came));
    }

    fn panel(&self, pen: &mut Pen<'_>, i: usize) {
        let t = *pen.theme;
        let s = pen.s;
        let mut p = self.layout.panels[i];
        let came = came(&t, self.view.moves.has.1, self.now_ns, i as f32 * 45.0);
        pen.alpha *= came;
        if t.animations == Animations::Full {
            p.y += (1.0 - came) * 2.0 * RISE * s;
        }
        pen.panel(&p, faded(t.bg[0], 0.92), 16.0);
        let at = [p.x + 16.0 * s, p.y + 21.0 * s];
        pen.left(&self.fixed.heads[i], at[0], at[1], faded(t.text, 0.68));
    }

    fn search(&self, pen: &mut Pen<'_>, i: usize) {
        let t = *pen.theme;
        let s = pen.s;
        let column = [Column::Element, Column::Source][i];
        let r = self.layout.searches[i];
        let blank = self.frame.queries[i].is_blank();
        let ring = self.view.moves.searching[i];
        if ring > 0.0 {
            pen.rect(&expand(&r, 1.5 * s * ring), faded(t.primary, ring), 11.0);
        }
        let glow = self.glow(Hover::Search(column)).min(1.0);
        pen.rect(&r, Color::mix(t.bg[1], t.bg[2], 0.4 + 0.6 * glow), 10.0);
        let cy = r.centre()[1];
        let dim = faded(t.text, 0.48);
        pen.icon(Icon::Search, [r.x + 20.0 * s, cy], 14.0 * s, dim);
        if blank {
            pen.left(&self.fixed.searches[i], r.x + 36.0 * s, cy, dim);
        } else {
            self.typed(pen, 1 + i, &r, 36.0 * s);
        }
    }

    /// Draws the rows of column `c` in view with `draw`, cut to the list, and its scrollbar.
    fn rows(
        &self,
        pen: &mut Pen<'_>,
        c: usize,
        rows: impl Iterator<Item = usize>,
        draw: impl Fn(&mut Pen<'_>, usize, Rect),
    ) {
        let t = *pen.theme;
        let view = self.layout.columns[c];
        let tall = self.layout.row_heights[c];
        let scroll = self.view.scrolls[c];
        let moves = &self.view.moves;
        let since = c.checked_sub(1).and_then(|i| moves.lists[i]).map(|l| l.1);
        let first = (pen.shapes.len(), pen.text.len());
        if let Some(at) = moves.marks[c] {
            let mut r = self.layout.row_rect(c, 0, 0);
            r.y += (at - scroll) * tall;
            if r.y + r.height > view.y && r.y < view.y + view.height {
                self.mark(pen, c, &r);
            }
        }
        let mut count = 0;
        for (i, row) in rows.enumerate() {
            count += 1;
            let mut r = self.layout.row_rect(c, i, 0);
            r.y -= scroll * tall;
            if r.y + r.height > view.y && r.y < view.y + view.height {
                let nth = ((r.y - view.y) / tall).max(0.0);
                let came =
                    since.map_or(1.0, |since| came(&t, since, self.now_ns, nth * ROW_LAG_MS));
                let alpha = pen.alpha;
                pen.alpha *= came;
                if t.animations == Animations::Full {
                    r.y += (1.0 - came) * RISE * pen.s;
                }
                draw(pen, row, r);
                pen.alpha = alpha;
            }
        }
        // Room for the outline of a chosen row at the top.
        let top = view.y - 3.0 * pen.s;
        pen.shapes.clip_y_from(first.0, top, view.y + view.height);
        pen.text.clip_y_from(first.1, top, view.y + view.height);
        let content = count as f32 * tall;
        if content > view.height + 1.0 {
            let h = view.height * view.height / content;
            let most = (count as f32 - (view.height / tall).floor()).max(1.0);
            let bar = Rect {
                x: view.x + view.width + 1.0 * pen.s,
                y: view.y + (view.height - h) * (scroll / most).clamp(0.0, 1.0),
                width: 3.0 * pen.s,
                height: h,
            };
            pen.rect(&bar, faded(t.text, 0.25), 1.5);
        }
    }

    /// The ground of the chosen row of column `c`, under the rows: it glides from one to the
    /// next.
    fn mark(&self, pen: &mut Pen<'_>, c: usize, r: &Rect) {
        let t = *pen.theme;
        let s = pen.s;
        if c == 2 {
            pen.rect(&expand(r, 2.0 * s), t.primary, 14.0);
            return;
        }
        pen.rect(r, faded(t.primary, 0.26), 10.0);
        let bar = Rect {
            y: r.y + r.height * 0.15,
            width: 3.0 * s,
            height: r.height * 0.7,
            ..*r
        };
        let column = [Column::Category, Column::Element][c];
        let focus = self.frame.column == column;
        let ink = if focus { t.primary_light } else { t.primary };
        pen.rect(&bar, ink, 1.5);
    }

    /// How much of the mark of the sources is on the row at `r`.
    fn marked(&self, r: &Rect) -> f32 {
        let tall = self.layout.row_heights[2].max(1.0);
        let top = self.layout.row_rect(2, 0, 0).y;
        let at = (r.y - top) / tall + self.view.scrolls[2];
        let mark = self.view.moves.marks[2];
        mark.map_or(0.0, |mark| (1.0 - (mark - at).abs()).clamp(0.0, 1.0))
    }

    /// The light on a row under the pointer.
    fn row(&self, pen: &mut Pen<'_>, r: &Rect, on: Hover) {
        let glow = self.glow(on).min(1.0);
        if glow > 0.0 {
            let light = faded(pen.theme.text, 0.05 * glow);
            pen.rect(r, light, 10.0);
        }
    }

    /// The mark of a change, `level` in.
    fn dot(&self, pen: &mut Pen<'_>, x: f32, y: f32, level: f32) {
        if level > 0.0 {
            let pink = faded(pen.theme.accent, level);
            pen.dot([x, y], 3.5 * pen.s * level, pink);
        }
    }

    fn categories(&self, pen: &mut Pen<'_>) {
        self.panel(pen, 0);
        self.rows(pen, 0, 0..BUILDER_CATEGORIES.len(), |pen, i, r| {
            let t = *pen.theme;
            let s = pen.s;
            let r = self.pressed(&r, Hover::Category(i));
            self.row(pen, &r, Hover::Category(i));
            let Some((name, count)) = self.fixed.categories.get(i) else {
                return;
            };
            let cy = r.centre()[1];
            pen.left(name, r.x + 12.0 * s, cy, t.text);
            let end = r.x + r.width - 12.0 * s;
            pen.right(count, end, cy, faded(t.text, 0.48));
            let changed = ELEMENTS
                .iter()
                .zip(&self.view.moves.dots)
                .filter(|(e, _)| e.category == BUILDER_CATEGORIES[i])
                .fold(0.0, |most: f32, (_, dot)| most.max(*dot));
            self.dot(pen, r.x + 22.0 * s + name.layout.width(), cy, changed);
        });
    }

    /// The small picture of `thumb` in `r`.
    fn thumb(
        &self,
        pen: &mut Pen<'_>,
        r: &Rect,
        (thumb, since): (Option<&Thumb>, Option<u64>),
        fallback: Icon,
    ) {
        let t = *pen.theme;
        pen.rect(r, faded(t.bg[1], 0.9), 9.0);
        let dim = faded(t.text, 0.55);
        let alpha = pen.alpha;
        pen.alpha *= since.map_or(1.0, |since| came(&t, since, self.now_ns, 0.0));
        match thumb.map(|thumb| thumb.shows) {
            Some(ThumbShows::Image(n)) => {
                if let Some(sprite) = (self.picture)(n) {
                    self.fit(pen, &expand(r, -0.1 * r.width), &sprite);
                }
            }
            Some(ThumbShows::Sound) => {
                pen.icon(Icon::Audio, r.centre(), 0.42 * r.width, dim);
            }
            Some(ThumbShows::Pending) => {}
            Some(ThumbShows::Nothing) | None => {
                pen.icon(fallback, r.centre(), 0.4 * r.width, faded(dim, 0.6));
            }
        }
        pen.alpha = alpha;
    }

    /// `sprite` whole in the middle of `r`.
    fn fit(&self, pen: &mut Pen<'_>, r: &Rect, sprite: &PreviewSprite) {
        let [w, h] = sprite.size.map(|side| (side / sprite.density).max(1.0));
        let k = (r.width / w).min(r.height / h);
        let size = [w * k, h * k];
        let [cx, cy] = r.centre();
        let at = [cx - size[0] / 2.0, cy - size[1] / 2.0];
        let mut drawn = Sprite::new(sprite.texture, sprite.uv, at, size);
        drawn.colour = faded(Color::WHITE, pen.alpha);
        pen.shapes.push(&drawn);
    }

    /// Two lines in the middle of a row's height.
    fn pair(&self, pen: &mut Pen<'_>, x: f32, r: &Rect, [name, note]: [&Line; 2], dim: f32) -> f32 {
        let t = *pen.theme;
        let gap = 2.0 * pen.s;
        let tall = name.layout.height() + gap + note.layout.height();
        let y = r.y + (r.height - tall) / 2.0;
        pen.line(name, [x, y], faded(t.text, dim));
        let under = y + name.layout.height() + gap;
        pen.line(note, [x, under], faded(t.text, 0.68 * dim));
        y + name.layout.height() / 2.0
    }

    fn elements(&self, pen: &mut Pen<'_>) {
        let frame = self.frame;
        let f = self.fixed;
        let s = pen.s;
        self.panel(pen, 1);
        let p = self.layout.panels[1];
        if self.view.changed_for.is_some_and(|n| n > 0) {
            let ink = faded(pen.theme.text, 0.48);
            let end = p.x + p.width - 16.0 * s;
            pen.right(&self.view.changed, end, p.y + 21.0 * s, ink);
        }
        self.search(pen, 0);
        // A row's number is its place in the list, for the pointer.
        let listed: ListedElements = frame.listed_elements().enumerate().collect();
        self.rows(pen, 1, 0..listed.len, |pen, at, r| {
            let Some(&index) = listed.items.get(at) else {
                return;
            };
            let index = usize::from(index);
            let r = self.pressed(&r, Hover::Element(at));
            self.row(pen, &r, Hover::Element(at));
            let slot = Rect {
                x: r.x + 10.0 * s,
                y: r.y + (r.height - 46.0 * s) / 2.0,
                width: 46.0 * s,
                height: 46.0 * s,
            };
            let thumb = frame.thumbs.elements.iter().find(|(i, _)| *i == index);
            let sound = is_sound(&ELEMENTS[index]);
            let icon = if sound { Icon::Audio } else { Icon::Skin };
            let since = self.view.moves.thumbs[0]
                .get(index)
                .map(|(_, since)| *since);
            self.thumb(pen, &slot, (thumb.map(|(_, t)| t), since), icon);
            let note = match frame.sources[index] {
                None => &f.as_base,
                Some(SourceChoice::Default) => &f.default_note,
                Some(SourceChoice::Files) => &f.source_files,
                Some(SourceChoice::Skin(i)) => {
                    self.view.skins.get(i).map_or(&f.as_base, |lines| &lines[1])
                }
            };
            let Some(name) = f.elements.get(index) else {
                return;
            };
            let x = slot.x + slot.width + 10.0 * s;
            let y = self.pair(pen, x, &r, [name, note], 1.0);
            let level = self.view.moves.dots[index];
            self.dot(pen, x + name.layout.width() + 10.0 * s, y, level);
        });
    }

    /// The name of a source, and in a card.
    fn source_name(&self, choice: Option<SourceChoice>, card: bool) -> &Line {
        let f = self.fixed;
        match choice {
            None if card => &self.view.base[2],
            None => &f.source_base,
            Some(SourceChoice::Default) => &f.source_default,
            Some(SourceChoice::Files) => &f.source_files,
            Some(SourceChoice::Skin(i)) => self
                .view
                .skins
                .get(i)
                .map_or(&f.source_base, |lines| &lines[if card { 2 } else { 0 }]),
        }
    }

    fn choice(&self, entry: usize) -> Option<SourceChoice> {
        let skins = self.frame.skins.len();
        match entry {
            0 => None,
            1 => Some(SourceChoice::Default),
            i if i < 2 + skins => Some(SourceChoice::Skin(i - 2)),
            _ => Some(SourceChoice::Files),
        }
    }

    fn sources(&self, pen: &mut Pen<'_>) {
        let frame = self.frame;
        let f = self.fixed;
        self.panel(pen, 2);
        self.search(pen, 1);
        let current = frame.shown_index().and_then(|i| frame.sources[i]);
        let last = 2 + frame.skins.len();
        self.rows(pen, 2, frame.listed_sources(), |pen, entry, r| {
            let t = *pen.theme;
            let s = pen.s;
            let choice = self.choice(entry);
            let chosen = choice == current;
            let enabled = entry != last || frame.files_available;
            let on = Hover::Source(entry);
            let glow = if enabled { self.glow(on).min(1.0) } else { 0.0 };
            let focus = entry == frame.cursor && frame.column == Column::Source;
            let marked = self.marked(&r);
            let r = if enabled { self.pressed(&r, on) } else { r };
            if focus && !chosen {
                pen.rect(&expand(&r, 2.0 * s), t.bg[4], 14.0);
            }
            let ground = Color::mix(t.bg[2], t.bg[3], glow);
            let fill = Color::mix(ground, t.primary, 0.2 * marked);
            let alpha = pen.alpha;
            pen.rect(&r, fill, 12.0);
            pen.alpha *= if enabled { 1.0 } else { 0.45 };
            let slot = Rect {
                x: r.x + 10.0 * s,
                y: r.y + (r.height - 64.0 * s) / 2.0,
                width: 64.0 * s,
                height: 64.0 * s,
            };
            let thumb = frame.thumbs.sources.iter().find(|(i, _)| *i == entry);
            let icon = if entry == last {
                Icon::Library
            } else {
                Icon::Skin
            };
            let since = self.view.moves.thumbs[1]
                .get(entry)
                .map(|(_, since)| *since);
            self.thumb(pen, &slot, (thumb.map(|(_, t)| t), since), icon);
            let files = self.view.files.iter().find(|(i, _)| *i == entry);
            let note = match (entry, files) {
                (0, _) => &self.view.base[1],
                (_, Some((_, files))) => files,
                _ => &f.no_files,
            };
            let x = slot.x + slot.width + 12.0 * s;
            self.pair(pen, x, &r, [self.source_name(choice, false), note], 1.0);
            let at = [r.x + r.width - 24.0 * s, r.centre()[1]];
            pen.ring(at, 11.0 * s, 2.0 * s, faded(t.text, 0.4 * (1.0 - marked)));
            if marked > 0.0 {
                pen.dot(at, 11.0 * s * marked, t.primary);
            }
            pen.alpha = alpha;
        });
        let t = *pen.theme;
        let hint = self.layout.drop_hint;
        dashes(pen, &hint, faded(t.text, 0.28));
        pen.centred(&f.drop_hint, hint.centre(), faded(t.text, 0.68));
    }

    fn preview(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        let s = pen.s;
        let (f, l, frame) = (self.fixed, self.layout, self.frame);
        self.panel(pen, 3);
        let r = l.picture;
        pen.rect(&r, Color::BLACK, 0.0);
        let dim = faded(t.text, 0.68);
        let moves = &self.view.moves;
        let alpha = pen.alpha;
        pen.alpha *= came(&t, moves.mode.1, self.now_ns, 0.0);
        match (frame.mode, frame.picture) {
            (PreviewMode::Element, _) => {
                self.shown(pen, &expand(&r, -24.0 * s), moves.previews[1]);
            }
            (_, PlayPicture::Ready) => {
                pen.image(&r, PREVIEW_TEXTURE, UvRect::FULL, Color::WHITE, 0.0);
            }
            (_, PlayPicture::Loading) => {}
            (_, PlayPicture::None) => pen.centred(&f.no_play, r.centre(), dim),
        }
        pen.alpha = alpha;
        let all = Rect {
            width: l.modes[2].x + l.modes[2].width - l.modes[0].x,
            ..l.modes[0]
        };
        pen.rect(&all, t.bg[1], 9.0);
        // The plate of the chosen one glides between them.
        let from = l.modes[(moves.plate as usize).min(2)];
        let to = l.modes[(moves.plate.ceil() as usize).min(2)];
        let part = moves.plate.fract();
        let plate = Rect {
            x: from.x + (to.x - from.x) * part,
            width: from.width + (to.width - from.width) * part,
            ..from
        };
        let chosen = PreviewMode::ALL.iter().position(|m| *m == frame.mode);
        let on = Hover::Mode(chosen.unwrap_or(0));
        let plate = self.pressed(&expand(&plate, -3.0 * s), on);
        pen.rect(&plate, Color::mix(t.bg[3], t.primary, 0.25), 8.0);
        for (i, (r, line)) in l.modes.iter().zip(&f.modes).enumerate() {
            let on = Hover::Mode(i);
            let chosen = PreviewMode::ALL[i] == frame.mode;
            let glow = self.glow(on).min(1.0);
            let r = self.pressed(&expand(r, -3.0 * s), on);
            if !chosen {
                pen.rect(&r, faded(t.bg[2], glow), 8.0);
            }
            let ink = if chosen { t.text } else { dim };
            pen.centred(line, r.centre(), ink);
        }
        let current = frame.shown_index().and_then(|i| frame.sources[i]);
        let cards = [
            (current, &f.current),
            (self.choice(frame.cursor), &f.selected),
        ];
        for (i, (choice, caption)) in cards.into_iter().enumerate() {
            let card = l.cards[i];
            if i == 1 {
                pen.rect(&expand(&card, 2.0 * s), t.primary, 14.0);
                pen.rect(&card, Color::mix(t.bg[2], t.primary, 0.2), 12.0);
            } else {
                pen.rect(&card, t.bg[2], 12.0);
            }
            let x = card.x + 12.0 * s;
            pen.line(caption, [x, card.y + 10.0 * s], dim);
            let y = card.y + 10.0 * s + caption.layout.height() + 1.0 * s;
            let first = pen.text.len();
            pen.line(self.source_name(choice, true), [x, y], t.text);
            // A name of many lines ends where the picture starts.
            pen.text.clip_y_from(first, card.y, l.previews[i].y);
            pen.rect(&l.previews[i], t.bg[0], 9.0);
            self.shown(pen, &expand(&l.previews[i], -12.0 * s), moves.previews[i]);
        }
    }

    /// `preview` in the middle of `r`.
    fn shown(&self, pen: &mut Pen<'_>, r: &Rect, (preview, since): (Preview, u64)) {
        let t = *pen.theme;
        let came = came(&t, since, self.now_ns, 0.0);
        let alpha = pen.alpha;
        pen.alpha *= came;
        let grown = match t.animations {
            Animations::Full => 0.05 * (1.0 - came),
            _ => 0.0,
        };
        let r = &expand(r, -grown * r.width.min(r.height));
        let dim = faded(t.text, 0.68);
        let [cx, cy] = r.centre();
        match preview {
            Preview::Image(sprite) => self.fit(pen, r, &sprite),
            Preview::Sample => {
                let line = &self.fixed.play_sample;
                let side = 34.0 * pen.s;
                pen.icon(Icon::Audio, [cx, cy - 0.6 * side], side, dim);
                let under = cy + 0.4 * side + line.layout.height() / 2.0;
                pen.centred(line, [cx, under], dim);
            }
            Preview::None => pen.centred(&self.fixed.no_image, [cx, cy], dim),
            Preview::Pending => {}
        }
        pen.alpha = alpha;
    }

    fn hints(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        let s = pen.s;
        let r = self.layout.hints;
        let cy = r.centre()[1];
        let dim = faded(t.text, 0.68);
        let mut x = r.x;
        for (key, does) in &self.fixed.keys {
            let cap = Rect {
                x,
                y: cy - 11.0 * s,
                width: key.layout.width() + 16.0 * s,
                height: 22.0 * s,
            };
            pen.rect(&cap, t.bg[2], 6.0);
            pen.centred(key, cap.centre(), t.text);
            x += cap.width + 8.0 * s;
            pen.left(does, x, cy, dim);
            x += does.layout.width() + 18.0 * s;
        }
        let (line, ink) = match self.frame.notice {
            _ if self.frame.name_taken => (&self.fixed.name_taken, t.error),
            Some(Notice::Saved(_)) => (&self.view.notice, t.success),
            Some(Notice::SaveFailed) => (&self.fixed.save_failed, t.error),
            None => return,
        };
        let came = match self.frame.name_taken {
            true => 1.0,
            false => came(&t, self.view.moves.notice.1, self.now_ns, 0.0),
        };
        pen.right(line, r.x + r.width, cy, faded(ink, came));
    }

    fn profiles(&self, pen: &mut Pen<'_>) -> Option<(usize, usize)> {
        let open = self.view.moves.list?;
        let level = self.view.moves.listed;
        let t = *pen.theme;
        let s = pen.s;
        let from = (pen.shapes.len(), pen.text.len());
        pen.alpha = self.opacity;
        let count = self.frame.profiles.len();
        let list = self.layout.list(open.kind, count, open.scroll);
        let mut pivot = [0.0; 2];
        let first = list.first();
        let shown = first..(first + list.visible()).min(count);
        if let (Some(a), Some(b)) = (shown.clone().next(), shown.clone().last()) {
            let (a, b) = (list.option(a), list.option(b));
            let area = Rect {
                height: b.y + b.height - a.y,
                ..a
            };
            pivot = [area.centre()[0], area.y];
            pen.panel(&expand(&area, 6.0 * s), t.bg[2], 12.0);
        }
        for i in shown {
            let r = list.option(i);
            if i == open.highlight {
                pen.rect(&r, faded(t.primary, 0.3), 9.0);
            }
            if let Some(line) = self.view.profiles.get(i) {
                pen.left(line, r.x + 14.0 * s, r.centre()[1], t.text);
            }
        }
        Pose::at(&t, level, s).apply(pen.shapes, pen.text, from, pivot);
        Some(from)
    }
}

/// The listed elements of a frame, kept inline.
struct ListedElements {
    items: [u16; super::ELEMENT_COUNT],
    len: usize,
}

impl FromIterator<(usize, usize)> for ListedElements {
    fn from_iter<I: IntoIterator<Item = (usize, usize)>>(iter: I) -> Self {
        let mut out = ListedElements {
            items: [0; super::ELEMENT_COUNT],
            len: 0,
        };
        for (at, index) in iter {
            out.items[at] = index as u16;
            out.len = at + 1;
        }
        out
    }
}

/// The dashed outline of `r`.
fn dashes(pen: &mut Pen<'_>, r: &Rect, colour: Color) {
    let s = pen.s;
    let (step, dash) = (10.0 * s.max(0.3), 6.0 * s);
    let corners = [
        [r.x, r.y],
        [r.x + r.width, r.y],
        [r.x + r.width, r.y + r.height],
        [r.x, r.y + r.height],
    ];
    for k in 0..4 {
        let (a, b) = (corners[k], corners[(k + 1) % 4]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
        let count = ((length / step).ceil() as usize).min(256);
        for i in 0..count {
            let at = |d: f32| {
                let k = d.min(length) / length;
                [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
            };
            let from = i as f32 * step;
            pen.segment(at(from), at(from + dash), (1.5 * s).max(1.0), colour);
        }
    }
}
