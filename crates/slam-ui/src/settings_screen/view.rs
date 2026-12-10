//! Draw side of the settings screen. Texts are laid out again only when the window size
//! changes; once warm, `push` does not allocate.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::{
    AreaPreview, BUTTON_CELLS, Conflict, EDGE_FIRST, EDGE_LAST, FIELD_CELLS, FIELD_HINT_CELLS,
    GROUP_HEAD_CELLS, KeyValue, MAX_ROWS, MAX_SECTIONS, MouseKey, NOTE_CELLS, PREVIEW_LINES,
    RowKind, RowSpec, RowWidget, SECTION_HEAD_CELLS, STRIP_CELLS, SettingsLayout, SettingsScreen,
    SettingsSnapshot, TILE_CELLS, TOGGLE_CELLS, TOGGLE_HINT_CELLS, icons,
};
use crate::anim::{Towards, ease_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Frame, Line, Typesetter};
use crate::screen::Pose;
use crate::scrollbar::{Scrollbar, ScrollbarLook};
use crate::song_select::{QUERY_CAPACITY, SearchQuery};
use crate::theme::{Theme, faded};
use crate::widgets::{
    BadgeKind, BadgeView, Button, ButtonIcon, ButtonInput, ButtonKind, ButtonLayout, ButtonView,
    DropdownView, LinkTile, LinkTileView, Look, SegmentedView, SliderLayout, SliderView,
    ToggleLayout, ToggleView, TooltipLayout, TooltipView, draw, push_focus_ring, push_left,
};

/// The texts of one row, already localised.
#[derive(Clone, Debug, Default)]
pub struct RowLabels {
    pub label: String,
    /// The unit shown after a slider's value, with its leading space if any.
    pub unit: String,
    /// The texts of a dropdown's options.
    pub options: Vec<String>,
    /// The text on a button row's button.
    pub button: String,
    /// The button row shows the screen's value text ([`SettingsScreen::set_value_text`])
    /// instead of `button`, which then is the placeholder for an empty value. At most one
    /// row of a screen does.
    pub shows_value: bool,
    /// A slider shows its value without trailing zeros (`0.##`).
    pub trim_zeros: bool,
    /// A slider shows this instead of its value at zero; empty shows the number.
    pub zero_text: String,
    /// A note on the row, shown while [`SettingsScreen::set_hint`] says so: in the room of
    /// a slider (which is then not drawn), beside a toggle. Lines are split by `\n`, at
    /// most [`MAX_HINT_LINES`]; each must fit the widget column on one line.
    pub hint: String,
    /// The row's name can be replaced at runtime ([`SettingsScreen::set_dynamic_labels`]);
    /// the view reserves room for it up front.
    pub dynamic_label: bool,
    /// The icon of a button or tile row.
    pub icon: Option<ButtonIcon>,
    /// A button that opens something outside the game: it ends in an arrow.
    pub external: bool,
    /// The short line under a tile's title.
    pub subtitle: String,
}

/// Most words of a search marked in one text.
const MAX_MARKS: usize = 4;
/// Bytes reserved for the results counter's text.
const RESULTS_CAPACITY: usize = 64;
/// The largest number a strip icon's badge shows; more shows as "99+".
const MAX_COUNT: usize = 99;
/// How opaque the highlight behind a matched word is.
const MARK_OPACITY: f32 = 0.4;

/// Where the words of a search are in a row's texts: byte ranges, `(0, 0)` for none.
#[derive(Clone, Copy, Debug, Default)]
struct RowMarks {
    label: [(u16, u16); MAX_MARKS],
    hints: [[(u16, u16); MAX_MARKS]; MAX_HINT_LINES],
}

/// Draws a highlight behind each of the byte ranges `marks` of `line`, which is drawn left in
/// `rect`. A range the laid out text does not reach (it was cut) is left out. Does not
/// allocate.
fn push_marks(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    line: &Line,
    rect: &Rect,
    marks: &[(u16, u16)],
    colour: Color,
    scale: f32,
) {
    let glyphs = line.layout.glyphs();
    let (height, top) = (
        line.layout.height(),
        rect.y + (rect.height - line.layout.height()) / 2.0,
    );
    for &(from, to) in marks {
        if to <= from {
            continue;
        }
        let Some(start) = glyphs
            .iter()
            .find(|g| g.cluster as usize >= usize::from(from))
        else {
            continue;
        };
        let end = glyphs
            .iter()
            .find(|g| g.cluster as usize >= usize::from(to))
            .map_or(line.layout.width(), |g| g.x);
        if end <= start.x {
            continue;
        }
        let pad = scale;
        shapes.push_shape(&Shape {
            radius: 3.0 * scale,
            ..Shape::new(
                white.texture,
                white.uv,
                [rect.x + start.x - pad, top],
                [end - start.x + 2.0 * pad, height],
                colour,
            )
        });
    }
}

/// The byte range of the first place `needle` (lowercase) is in `hay`, ignoring case.
/// Does not allocate.
pub(crate) fn find_ci(hay: &str, needle: &str) -> Option<(u16, u16)> {
    if needle.is_empty() {
        return None;
    }
    for (start, _) in hay.char_indices() {
        let mut rest = hay[start..].chars();
        let mut end = start;
        let mut matched = true;
        for want in needle.chars() {
            let Some(c) = rest.next() else {
                matched = false;
                break;
            };
            end += c.len_utf8();
            let mut lower = c.to_lowercase();
            if lower.next() != Some(want) || lower.next().is_some() {
                matched = false;
                break;
            }
        }
        if matched {
            return Some((
                start.min(usize::from(u16::MAX)) as u16,
                end.min(usize::from(u16::MAX)) as u16,
            ));
        }
    }
    None
}

/// Fills `out` with where each word of `terms` (as typed, or as read on the other layout) is
/// in `text`; a word that is not there is left out.
pub(crate) fn find_marks(out: &mut [(u16, u16); MAX_MARKS], text: &str, terms: &[(&str, &str)]) {
    *out = [(0, 0); MAX_MARKS];
    let mut n = 0;
    for &(term, alt) in terms {
        if n == MAX_MARKS {
            break;
        }
        if let Some(range) = find_ci(text, term).or_else(|| find_ci(text, alt)) {
            out[n] = range;
            n += 1;
        }
    }
}

/// Bytes reserved up front for a row's runtime name; longer ones are cut with an ellipsis.
pub const DYNAMIC_LABEL_CAPACITY: usize = 64;

/// Most lines of a hint; more are dropped.
pub const MAX_HINT_LINES: usize = 2;
/// How much a disabled row is faded.
const DISABLED_OPACITY: f32 = 0.5;

/// The texts of key bindings and of the question about a taken key. The application
/// formats them all when the screen opens, so that nothing is formatted later.
#[derive(Clone, Debug, Default)]
pub struct KeyLabels {
    /// An empty slot.
    pub empty: String,
    /// Shown by a key row that waits for a key.
    pub prompt: String,
    /// The name of each keyboard key, indexed by scancode. A scancode past the end shows
    /// as an empty slot.
    pub keys: Vec<String>,
    /// The name of each mouse button, in the order of [`MouseKey::ALL`].
    pub mouse: [String; 5],
    /// The prefixes of the modifiers of a hotkey: "Ctrl+", "Shift+", "Alt+".
    pub mods: [String; 3],
    /// "This input is already bound:".
    pub conflict_title: String,
    /// The answer that keeps the old binding.
    pub conflict_keep: String,
    /// The answer that takes the new one.
    pub conflict_apply: String,
}

/// The screen's localised texts, already formatted.
#[derive(Clone, Debug, Default)]
pub struct SettingsLabels {
    /// The screen's title, and the line under it.
    pub title: String,
    pub subtitle: String,
    /// The group names, indexed by [`RowSpec::group`]; the view shows them in capitals.
    pub groups: Vec<String>,
    /// The character on a help mark ("?").
    pub help_mark: String,
    /// Shown in the empty search box (ADR-0095).
    pub search_placeholder: String,
    /// Shown instead of rows when nothing matches the search.
    pub no_results: String,
    /// Section names, in section order.
    pub sections: Vec<String>,
    /// One entry per row, in row order.
    pub rows: Vec<RowLabels>,
    /// The badge of a row that needs a restart.
    pub restart: String,
    /// The results counter of a search, by the number of results (index 0 to
    /// [`MAX_ROWS`]; a count past the end shows the last): "6 results", in the right plural.
    pub results: Vec<String>,
    /// The key hints under the search box while a query is typed: a key and what it does,
    /// three times over ("↑↓", "move", "Enter", "edit", "Esc", "clear").
    pub search_hints: Vec<String>,
    pub keys: KeyLabels,
}

/// The boxes of the parts of one row (see [`SettingsView::row_boxes`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowBoxes {
    /// The row's inside, without the card's padding at its sides.
    pub inner: Rect,
    /// The name's text, as wide as it is laid out.
    pub label: Rect,
    /// The restart badge, after the name.
    pub badge: Option<Rect>,
    /// The help mark, after the name (and the badge).
    pub help: Option<Rect>,
    pub hints: [Rect; MAX_HINT_LINES],
}

/// The lines of [`KeyLabels`], laid out.
struct KeyLines {
    empty: Line,
    prompt: Line,
    keys: Vec<Line>,
    mouse: Vec<Line>,
    mods: Vec<Line>,
    title: Line,
    keep: Line,
    apply: Line,
}

impl KeyLines {
    fn new(labels: &KeyLabels) -> KeyLines {
        KeyLines {
            empty: Line::new(&labels.empty),
            prompt: Line::new(&labels.prompt),
            keys: labels.keys.iter().map(|k| Line::new(k)).collect(),
            mouse: labels.mouse.iter().map(|k| Line::new(k)).collect(),
            mods: labels.mods.iter().map(|k| Line::new(k)).collect(),
            title: Line::new(&labels.conflict_title),
            keep: Line::new(&labels.conflict_keep),
            apply: Line::new(&labels.conflict_apply),
        }
    }

    fn all(&self) -> impl Iterator<Item = &Line> {
        [
            &self.empty,
            &self.prompt,
            &self.title,
            &self.keep,
            &self.apply,
        ]
        .into_iter()
        .chain(&self.keys)
        .chain(&self.mouse)
        .chain(&self.mods)
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Line> {
        [
            &mut self.empty,
            &mut self.prompt,
            &mut self.title,
            &mut self.keep,
            &mut self.apply,
        ]
        .into_iter()
        .chain(&mut self.keys)
        .chain(&mut self.mouse)
        .chain(&mut self.mods)
    }

    /// The label of `value`'s key; [`KeyLines::prefixes`] has its modifiers.
    fn line(&self, value: KeyValue) -> &Line {
        match value {
            KeyValue::Empty => &self.empty,
            KeyValue::Key(code) | KeyValue::Chord { key: code, .. } => {
                self.keys.get(usize::from(code)).unwrap_or(&self.empty)
            }
            KeyValue::Mouse(button) => self
                .mouse
                .get(MouseKey::index(button))
                .unwrap_or(&self.empty),
        }
    }
}

impl KeyLines {
    /// The modifier prefixes of `value`, in order.
    fn prefixes(&self, value: KeyValue) -> impl Iterator<Item = &Line> {
        let mods = match value {
            KeyValue::Chord { mods, .. } => mods,
            _ => 0,
        };
        [KeyValue::CTRL, KeyValue::SHIFT, KeyValue::ALT]
            .into_iter()
            .zip(&self.mods)
            .filter(move |(bit, _)| mods & bit != 0)
            .map(|(_, line)| line)
    }

    /// Draws `value`, its modifiers first, left in `rect`.
    #[allow(clippy::too_many_arguments)]
    fn push(
        &self,
        text: &mut SpriteBatch,
        value: KeyValue,
        rect: &Rect,
        pad: f32,
        colour: Color,
        glyphs: &mut GlyphCache,
        theme: &Theme,
    ) {
        let mut x = pad;
        for prefix in self.prefixes(value) {
            push_left(text, prefix, rect, x, colour, glyphs, theme);
            x += prefix.layout.width();
        }
        push_left(text, self.line(value), rect, x, colour, glyphs, theme);
    }
}

/// The button row that shows a runtime text, such as a folder path.
struct ValueButton {
    row: usize,
    /// The text shown, cut from the left to fit the button; buffers reserved up front.
    line: Line,
    /// The whole text `line` was made from, to tell when it changes.
    seen: String,
    /// Width of the ellipsis at the widget text size.
    ellipsis: f32,
}

/// Bytes reserved up front for the value text; longer ones are cut from the left first.
const VALUE_CAPACITY: usize = 512;
const ELLIPSIS: char = '\u{2026}';

// The views are built once and live in a `Vec`; boxing them would only add a hop per frame.
#[allow(clippy::large_enum_variant)]
enum RowView {
    Key,
    Button(Line),
    Note,
    Preview,
    Strip,
    /// The badges of a status row, one per option.
    Status(Vec<BadgeView>),
    Toggle(ToggleView),
    Slider(SliderView),
    Dropdown(DropdownView),
    Segmented(SegmentedView),
    /// A big button with its text inside.
    Action(ButtonView),
    Tile(LinkTileView),
}

/// The cells a row of `view` takes with its hint `hinted` (as [`super::row_cells`]).
fn view_cells(view: &RowView, hinted: bool) -> u16 {
    match view {
        RowView::Note | RowView::Preview => NOTE_CELLS,
        RowView::Strip => STRIP_CELLS,
        RowView::Status(_) => NOTE_CELLS,
        RowView::Button(_) | RowView::Action(_) => BUTTON_CELLS,
        RowView::Tile(_) => TILE_CELLS,
        RowView::Toggle(_) if hinted => TOGGLE_HINT_CELLS,
        RowView::Toggle(_) => TOGGLE_CELLS,
        _ if hinted => FIELD_HINT_CELLS,
        _ => FIELD_CELLS,
    }
}

/// Where the sprite strip ([`RowKind::Strip`]) is on screen, as of the last
/// [`SettingsView::push`]: the application draws its sprites over it.
///
/// Nothing clips the sprites, so the application draws only those that lie within
/// `content` (the list's visible area): a strip scrolled partly under the header or off the
/// bottom shows its plate (clipped by the screen) and no sprites until it is whole again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripPlacement {
    /// The strip's plate, pixels.
    pub rect: Rect,
    /// The list's visible area, pixels.
    pub content: Rect,
    /// The screen's opacity (its transition) times the visible share of the strip.
    pub opacity: f32,
    /// The pointer is over the visible part of the plate.
    pub hovered: bool,
}

/// How much larger than a row's text a section header's is (ADR-0133).
const HEADER_TEXT: f32 = 1.25;
/// How much of its brightness the icon of a section without results keeps.
const EMPTY_TAB_ALPHA: f32 = 0.35;
/// How opaque the strip of section icons is, over the panel.
const STRIP_OPACITY: f32 = 0.6;
/// The share of the accent square a section header's icon fills.
const ICON_SHARE: f32 = 0.6;

/// How much (0 to 1) of the preview that starts at `slot` shows: the share of its height
/// inside the content area, eased so that its first visible pixels already read. The
/// preview has no clipping, so a part scrolled out is faded rather than cut.
pub(crate) fn preview_share(layout: &SettingsLayout, slot: usize) -> f32 {
    let first = layout.inner(slot, NOTE_CELLS);
    let last = layout.inner(
        slot + (PREVIEW_LINES - 1) * usize::from(NOTE_CELLS),
        NOTE_CELLS,
    );
    let height = last.y + last.height - first.y;
    if height <= 0.0 {
        return 0.0;
    }
    let content = layout.content();
    let top = first.y.max(content.y);
    let bottom = (last.y + last.height).min(content.y + content.height);
    ((bottom - top) / height).clamp(0.0, 1.0).sqrt()
}

/// Draws the tablet-area preview in `rect`: the surface fitted to it, the area turned about
/// its centre. Does not allocate; nothing is drawn for a surface without area.
fn push_preview(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    preview: &AreaPreview,
    theme: &Theme,
    scale: f32,
    opacity: f32,
) {
    let [sw, sh] = preview.surface;
    if !(sw > 0.0 && sh > 0.0 && rect.width > 0.0 && rect.height > 0.0 && opacity > 0.0) {
        return;
    }
    let pad = theme.widget_pad * scale;
    let room = [
        (rect.width - 2.0 * pad).max(0.0),
        (rect.height - 2.0 * pad).max(0.0),
    ];
    let fit = (room[0] / sw).min(room[1] / sh);
    if !(fit > 0.0 && fit.is_finite()) {
        return;
    }
    let size = [sw * fit, sh * fit];
    let origin = [
        rect.x + (rect.width - size[0]) / 2.0,
        rect.y + (rect.height - size[1]) / 2.0,
    ];
    let outline = (theme.widget_track_height * scale / 3.0).max(1.0);
    let radius = theme.widget_pad * scale;
    let plate =
        |position: [f32; 2], size: [f32; 2], colour: Color, outline: f32, radius: f32| Shape {
            radius: radius.min(size[0].min(size[1]) / 2.0),
            outline,
            ..Shape::new(white.texture, white.uv, position, size, colour)
        };
    shapes.push_shape(&plate(
        origin,
        size,
        faded(theme.button_fill, opacity),
        0.0,
        radius,
    ));
    shapes.push_shape(&plate(
        origin,
        size,
        faded(theme.row_hover_fill, opacity),
        outline,
        radius,
    ));
    let area = [preview.size[0] * fit, preview.size[1] * fit];
    let centre = [
        origin[0] + preview.centre[0] * fit,
        origin[1] + preview.centre[1] * fit,
    ];
    let corner = [centre[0] - area[0] / 2.0, centre[1] - area[1] / 2.0];
    let first = shapes.len();
    shapes.push_shape(&plate(
        corner,
        area,
        faded(theme.widget_accent_fill, opacity * AREA_FILL_OPACITY),
        0.0,
        0.0,
    ));
    shapes.push_shape(&plate(
        corner,
        area,
        faded(theme.accent, opacity),
        outline,
        0.0,
    ));
    let turn = Affine::about(centre, 1.0, preview.rotation_deg.to_radians(), [0.0; 2]);
    shapes.transform_from(first, &turn, [1.0; 4]);
    let dot = (2.0 * outline).max(3.0 * scale);
    shapes.push_shape(&plate(
        [centre[0] - dot / 2.0, centre[1] - dot / 2.0],
        [dot, dot],
        faded(theme.accent, opacity),
        0.0,
        dot / 2.0,
    ));
}

/// How opaque the area's fill is, against its outline.
const AREA_FILL_OPACITY: f32 = 0.35;

/// The draw side of [`SettingsScreen`].
pub struct SettingsView {
    theme: Theme,
    type_setter: Typesetter,
    frame: Frame,
    layout: SettingsLayout,
    title: Line,
    subtitle: Line,
    /// The group names in capitals, indexed by [`RowSpec::group`].
    group_lines: Vec<Line>,
    placeholder: Line,
    no_results: Line,
    /// The search as typed, laid out when it changes; its buffers are reserved up front.
    search: Line,
    search_seen: SearchQuery,
    /// The results counter's text and the number it shows; the clear button's mark.
    counter: Line,
    counter_seen: u16,
    results_texts: Vec<String>,
    clear_mark: Line,
    /// The key hints under the search box: three keys and three texts.
    hint_keys: Vec<Line>,
    hint_texts: Vec<Line>,
    /// The numbers on the strip's icons: 1 to 99, then "99+".
    count_lines: Vec<Line>,
    /// Per group: "Section › Group", the title of its card in a search's results.
    path_lines: Vec<Line>,
    /// Per row: where the search's words are in the name and the hint lines (byte ranges).
    marks: Vec<RowMarks>,
    marks_seen: SearchQuery,
    /// Where the sprite strip was drawn by the last [`Self::push`].
    strip: Option<StripPlacement>,
    /// Per row: the whole text of its hint lines.
    hint_full: Vec<Vec<String>>,
    /// The typing feedback of the search text (ADR-0167).
    search_type: crate::typing::TypeFeedback,
    /// The scrollbar's fades.
    bar_look: ScrollbarLook,
    /// Per tab: how lit its icon is, and how much of its accent bar shows (ADR-0173).
    tab_lit: [Towards; MAX_SECTIONS],
    tab_bar: [Towards; MAX_SECTIONS],
    tabs_ready: bool,
    tabs: Vec<Line>,
    /// The section names as headers of the list, larger than the tabs'.
    headers: Vec<Line>,
    labels: Vec<Line>,
    /// The rows' whole names: `labels` holds them as fitted to the label column.
    label_texts: Vec<String>,
    /// The restart badge, and its size at the scale laid out for.
    badge: BadgeView,
    badge_size: [f32; 2],
    /// Per row: the help mark and popup of a row with a hint that is not shown in place.
    help: Vec<Option<TooltipView>>,
    /// The rows' names cut to the label column of a single row (the toolbar's popup).
    popup_labels: Vec<Line>,
    /// Per row: its section, its position in it and whether it needs a restart.
    meta: Vec<(usize, usize, bool)>,
    views: Vec<RowView>,
    /// Per row: the lines of its hint, empty without one.
    hints: Vec<Vec<Line>>,
    /// The width each row's name is cut to with an ellipsis (ADR-0210), pixels.
    label_room: Vec<f32>,
    value: Option<ValueButton>,
    keys: KeyLines,
    /// The rows whose names can change, with their static labels.
    dynamic: Vec<(usize, Box<str>)>,
    /// The generation of the dynamic labels laid out.
    dynamic_seen: u64,
}

impl std::fmt::Debug for SettingsView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsView")
            .field("placeholder", &self.placeholder.text)
            .finish_non_exhaustive()
    }
}

/// Decimals a slider with this `step` shows.
fn decimals(step: f64) -> usize {
    let mut decimals = 0;
    let mut scaled = step;
    while decimals < 6 && (scaled - scaled.round()).abs() > 1e-9 {
        scaled *= 10.0;
        decimals += 1;
    }
    decimals
}

impl SettingsView {
    /// A view of `rows` (as given to [`SettingsScreen::new`]) with the fonts of `registry`.
    /// Lays the texts out once, so that later layouts do not allocate: call it off the hot
    /// paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        rows: &[RowSpec],
        labels: &SettingsLabels,
    ) -> SettingsView {
        let rows = &rows[..rows.len().min(MAX_ROWS)];
        // The same placement as the screen's, which owns the rule.
        let screen = SettingsScreen::new(rows, labels.sections.len());
        let meta = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| (screen.section_of(i), screen.slot(i), spec.restart_required))
            .collect();
        let views = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let row = labels.rows.get(i).cloned().unwrap_or_default();
                match spec.kind {
                    RowKind::Key { .. } => RowView::Key,
                    RowKind::Button | RowKind::Primary | RowKind::Hold if row.shows_value => {
                        RowView::Button(Line::new(&row.button))
                    }
                    RowKind::Button | RowKind::Primary | RowKind::Hold => {
                        let text = if row.button.is_empty() {
                            &row.label
                        } else {
                            &row.button
                        };
                        RowView::Action(
                            ButtonView::new(Arc::clone(&registry), theme, text, row.icon)
                                .left_aligned(row.external.then_some('\u{2197}')),
                        )
                    }
                    RowKind::Tile => RowView::Tile(LinkTileView::new(
                        Arc::clone(&registry),
                        theme,
                        row.icon.unwrap_or(ButtonIcon::Char('\u{2022}')),
                        &row.label,
                        &row.subtitle,
                    )),
                    RowKind::Note => RowView::Note,
                    RowKind::Preview => RowView::Preview,
                    RowKind::Strip => RowView::Strip,
                    RowKind::Status { tones, .. } => RowView::Status(
                        tones
                            .iter()
                            .zip(&row.options)
                            .map(|(kind, text)| {
                                BadgeView::new(Arc::clone(&registry), theme, *kind, text)
                            })
                            .collect(),
                    ),
                    RowKind::Toggle { .. } => RowView::Toggle(ToggleView::new(theme)),
                    RowKind::Slider { step, .. } => {
                        let view = SliderView::new(
                            Arc::clone(&registry),
                            theme,
                            decimals(step),
                            &row.unit,
                        );
                        let view = if row.trim_zeros { view.trimmed() } else { view };
                        RowView::Slider(if row.zero_text.is_empty() {
                            view
                        } else {
                            view.with_zero_text(&row.zero_text)
                        })
                    }
                    RowKind::Dropdown { .. } => RowView::Dropdown(DropdownView::new(
                        Arc::clone(&registry),
                        theme,
                        &row.options,
                    )),
                    RowKind::Segmented { .. } => RowView::Segmented(SegmentedView::new(
                        Arc::clone(&registry),
                        theme,
                        &row.options,
                    )),
                }
            })
            .collect();
        let value = rows
            .iter()
            .enumerate()
            .zip(&labels.rows)
            .find(|(_, row)| row.shows_value)
            .map(|((row, _), _)| {
                let mut line = Line::new("");
                line.text.reserve(VALUE_CAPACITY + ELLIPSIS.len_utf8());
                ValueButton {
                    row,
                    line,
                    seen: String::with_capacity(VALUE_CAPACITY + ELLIPSIS.len_utf8()),
                    ellipsis: 0.0,
                }
            });
        let help = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let hint = labels.rows.get(i).map_or("", |r| r.hint.as_str());
                let inline = matches!(
                    spec.kind,
                    RowKind::Toggle { .. }
                        | RowKind::Note
                        | RowKind::Preview
                        | RowKind::Strip
                        | RowKind::Status { .. }
                );
                (!inline && !hint.is_empty()).then(|| {
                    TooltipView::new(Arc::clone(&registry), theme, &labels.help_mark, hint)
                })
            })
            .collect();
        let badge = BadgeView::new(
            Arc::clone(&registry),
            theme,
            BadgeKind::Restart,
            &labels.restart,
        );
        let (width, height) = (1280.0, theme.reference_height);
        let mut view = SettingsView {
            help,
            badge,
            badge_size: [0.0; 2],
            title: Line::new(&labels.title),
            subtitle: Line::new(&labels.subtitle),
            group_lines: labels
                .groups
                .iter()
                .map(|g| Line::new(&g.to_uppercase()))
                .collect(),
            popup_labels: (0..rows.len())
                .map(|i| Line::new(labels.rows.get(i).map_or("", |r| &r.label)))
                .collect(),
            value,
            type_setter: Typesetter::new(registry, theme.font_weight),
            frame: Frame { width, height },
            layout: SettingsLayout::new(width, height, &theme),
            placeholder: Line::new(&labels.search_placeholder),
            no_results: Line::new(&labels.no_results),
            search: {
                let mut line = Line::new("");
                line.text.reserve(QUERY_CAPACITY);
                line
            },
            search_seen: SearchQuery::default(),
            counter: {
                let mut line = Line::new("");
                line.text.reserve(RESULTS_CAPACITY);
                line
            },
            counter_seen: u16::MAX,
            results_texts: labels.results.clone(),
            clear_mark: Line::new("\u{d7}"),
            hint_keys: labels
                .search_hints
                .iter()
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            hint_texts: labels
                .search_hints
                .iter()
                .skip(1)
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            count_lines: (1..=MAX_COUNT)
                .map(|n| {
                    if n < MAX_COUNT {
                        Line::new(&n.to_string())
                    } else {
                        Line::new("99+")
                    }
                })
                .collect(),
            path_lines: (0..labels.groups.len())
                .map(|group| {
                    let section = rows
                        .iter()
                        .find(|spec| usize::from(spec.group) == group)
                        .and_then(|spec| labels.sections.get(spec.section));
                    let name = &labels.groups[group];
                    Line::new(&match section {
                        Some(section) => format!("{section} \u{203a} {name}"),
                        None => name.clone(),
                    })
                })
                .collect(),
            marks: vec![RowMarks::default(); rows.len()],
            marks_seen: SearchQuery::default(),
            strip: None,
            hint_full: (0..rows.len())
                .map(|i| {
                    labels
                        .rows
                        .get(i)
                        .map_or("", |r| r.hint.as_str())
                        .lines()
                        .take(MAX_HINT_LINES)
                        .map(str::to_owned)
                        .collect()
                })
                .collect(),
            search_type: crate::typing::TypeFeedback::new(),
            bar_look: ScrollbarLook::on_left(),
            tab_lit: [Towards::default(); MAX_SECTIONS],
            tab_bar: [Towards::default(); MAX_SECTIONS],
            tabs_ready: false,
            tabs: labels.sections.iter().map(|s| Line::new(s)).collect(),
            headers: labels.sections.iter().map(|s| Line::new(s)).collect(),
            labels: (0..rows.len())
                .map(|i| {
                    let mut line = Line::new(labels.rows.get(i).map_or("", |r| &r.label));
                    // Room for the ellipsis a cut name ends with.
                    line.text.reserve(ELLIPSIS.len_utf8());
                    if labels.rows.get(i).is_some_and(|r| r.dynamic_label) {
                        line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                    }
                    line
                })
                .collect(),
            label_texts: (0..rows.len())
                .map(|i| {
                    let row = labels.rows.get(i);
                    let mut text = String::new();
                    if row.is_some_and(|r| r.dynamic_label) {
                        text.reserve(DYNAMIC_LABEL_CAPACITY);
                    }
                    text.push_str(row.map_or("", |r| &r.label));
                    text
                })
                .collect(),
            dynamic: labels
                .rows
                .iter()
                .enumerate()
                .take(rows.len())
                .filter(|(_, r)| r.dynamic_label)
                .map(|(i, r)| (i, r.label.as_str().into()))
                .collect(),
            dynamic_seen: 0,
            keys: KeyLines::new(&labels.keys),
            meta,
            views,
            hints: (0..rows.len())
                .map(|i| {
                    labels
                        .rows
                        .get(i)
                        .map_or("", |r| r.hint.as_str())
                        .lines()
                        .take(MAX_HINT_LINES)
                        .map(Line::new)
                        .collect()
                })
                .collect(),
            label_room: vec![f32::INFINITY; rows.len()],
            theme,
        };
        view.lay_out();
        view.warm_dynamic();
        view
    }

    /// Lays every dynamic row out once with a name as long as [`DYNAMIC_LABEL_CAPACITY`]
    /// allows, so that their layouts' buffers hold any later name and
    /// [`SettingsView::refresh_dynamic`] does not grow them on the draw thread; then puts
    /// the static labels back. A name in a fallback font not seen before may still grow
    /// the font caches once. Allocates: called by [`SettingsView::new`].
    fn warm_dynamic(&mut self) {
        let Some(last) = self.dynamic.iter().map(|(row, _)| *row).max() else {
            return;
        };
        // The widest glyphs, then the most words (a line break after every space): the
        // most glyphs and break opportunities a name can bring.
        for unit in ["W", "W "] {
            let long: Box<str> = unit.repeat(DYNAMIC_LABEL_CAPACITY / unit.len()).into();
            let names = vec![long; last + 1];
            self.refresh_dynamic(&names);
        }
        self.refresh_dynamic(&[]);
    }

    /// Finds the words of `query` in every row's name and hint lines. Does not allocate.
    fn compute_marks(&mut self, query: &SearchQuery) {
        let (texts, hints) = (&self.label_texts, &self.hint_full);
        let marks = &mut self.marks;
        super::super::song_select::filter::with_term_pairs(query, |terms| {
            for (i, mark) in marks.iter_mut().enumerate() {
                *mark = RowMarks::default();
                if terms.is_empty() {
                    continue;
                }
                if let Some(text) = texts.get(i) {
                    find_marks(&mut mark.label, text, terms);
                }
                for (line, text) in hints[i].iter().enumerate().take(MAX_HINT_LINES) {
                    find_marks(&mut mark.hints[line], text, terms);
                }
            }
        });
    }

    /// Lays the texts out for a `width` × `height` window ahead of the first `push`, so that
    /// a view made off the draw thread does not lay them out there (ADR-0091). Allocates:
    /// call it off the hot paths.
    pub fn lay_out_for(&mut self, width: f32, height: f32) {
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
    }

    /// Lays the texts out for the settings panel on a `width` × `height` window
    /// ([`super::panel::panel_width`]), as [`SettingsView::lay_out_for`]. Allocates: call it
    /// off the hot paths.
    pub fn lay_out_for_panel(&mut self, width: f32, height: f32) {
        let panel = super::panel::panel_width(width, height, &self.theme);
        self.lay_out_for(panel, height);
    }

    /// Row `row`'s name as shown (cut to its column) and its width, if the row exists.
    pub fn shown_label(&self, row: usize) -> Option<(&str, f32)> {
        self.labels
            .get(row)
            .map(|line| (line.text.as_str(), line.layout.width()))
    }

    /// The section row `row` is in, if the row exists.
    pub fn section_of(&self, row: usize) -> Option<usize> {
        self.meta.get(row).map(|(section, _, _)| *section)
    }

    /// Draws row `row` alone, as the toolbar's popup shows it (ADR-0168): its name and its
    /// widget in the state `widget`, laid out by `layout` ([`SettingsLayout::single`]) at
    /// slot 0. `panel_width` and `height` are the sizes the texts are laid out for, as
    /// [`SettingsView::push`] takes them. Buttons, keys and notes draw nothing but the
    /// name. Does not allocate once laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn push_row(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        panel_width: f32,
        height: f32,
        row: usize,
        widget: &RowWidget,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let frame = Frame {
            width: panel_width,
            height,
        };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        let (theme, scale) = (self.theme, layout.scale);
        let pad = theme.widget_pad * scale;
        let (Some(view), Some(label)) = (self.views.get_mut(row), self.popup_labels.get(row))
        else {
            return;
        };
        push_left(
            text,
            label,
            &layout.label(0),
            pad,
            faded(theme.text, opacity),
            glyphs,
            &theme,
        );
        match (view, widget) {
            (RowView::Toggle(view), RowWidget::Toggle(toggle)) => {
                let bounds = ToggleLayout::new(layout.row(0), &theme, scale);
                view.push_at(shapes, toggle, &bounds, opacity, white, now_ns);
            }
            (RowView::Slider(view), RowWidget::Slider(slider)) => {
                let bounds = SliderLayout::new(layout.widget(0), &theme, scale);
                view.push(
                    shapes, text, glyphs, slider, &bounds, opacity, white, now_ns,
                );
            }
            (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) => {
                let bounds = layout.dropdown_at(0, dropdown.count());
                view.set_theme(&theme);
                view.push(
                    shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
                );
            }
            (RowView::Segmented(view), RowWidget::Segmented(segmented)) => {
                let bounds = layout.segmented_at(0, segmented.count());
                view.set_theme(&theme);
                view.push(
                    shapes, text, glyphs, segmented, &bounds, opacity, white, now_ns,
                );
            }
            _ => {}
        }
    }

    /// Where the parts of row `row` at `slot` go: the name, the restart badge and the help
    /// mark after it, and the hint lines (under the name of a toggle, under the control of
    /// the other rows). `hinted` is whether the hint shows. No two overlap (ADR-0180), and
    /// none leaves the row's inside.
    pub(crate) fn row_boxes(
        &self,
        layout: &SettingsLayout,
        row: usize,
        slot: usize,
        hinted: bool,
    ) -> RowBoxes {
        let scale = layout.scale;
        let pad = self.theme.widget_pad * scale;
        let cell = layout.cell();
        let view = self.views.get(row);
        let cells = view.map_or(FIELD_CELLS, |v| view_cells(v, hinted));
        let inner = layout.inner(slot, cells);
        let toggle = matches!(view, Some(RowView::Toggle(_)));
        let area = if toggle {
            let track = (self.theme.widget_toggle_width + self.theme.widget_pad) * scale;
            let (y, height) = if hinted {
                (inner.y + cell, 3.0 * cell)
            } else {
                (inner.y, inner.height)
            };
            Rect {
                y,
                height,
                width: (inner.width - track).max(0.0),
                ..inner
            }
        } else if matches!(
            view,
            Some(RowView::Note | RowView::Preview | RowView::Strip | RowView::Status(_))
        ) {
            inner
        } else {
            layout.label(slot)
        };
        let gap = pad / 2.0;
        let text = self
            .labels
            .get(row)
            .map_or(0.0, |line| line.layout.width())
            .min(area.width);
        let label = Rect {
            width: text,
            ..area
        };
        let mut x = area.x + text + gap;
        let centred = |x: f32, width: f32, height: f32| Rect {
            x,
            y: area.y + (area.height - height) / 2.0,
            width,
            height,
        };
        let badge = self.meta.get(row).is_some_and(|m| m.2).then(|| {
            let [width, height] = self.badge_size;
            let rect = centred(x, width, height);
            x += width + gap;
            rect
        });
        let help = self.help.get(row).is_some_and(Option::is_some).then(|| {
            let side = self.theme.tooltip_mark_size * scale;
            centred(x, side, side)
        });
        let mut hints = [Rect::default(); MAX_HINT_LINES];
        if let Some(lines) = self.hints.get(row) {
            if toggle {
                let mut y = inner.y + 4.0 * cell;
                for (slot, line) in hints.iter_mut().zip(lines) {
                    let height = line.layout.height();
                    *slot = Rect {
                        y,
                        height,
                        width: area.width,
                        ..inner
                    };
                    y += height;
                }
            } else if let Some(line) = lines.first() {
                let widget = layout.widget(slot);
                let below = widget.y + widget.height;
                let height = line.layout.height();
                hints[0] = Rect {
                    y: below + (3.0 * cell - height) / 2.0,
                    height,
                    ..inner
                };
            }
        }
        RowBoxes {
            inner,
            label,
            badge,
            help,
            hints,
        }
    }

    /// Draws row `row`'s name in `rect`, `pad` from its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn push_label(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        row: usize,
        rect: &Rect,
        pad: f32,
        colour: Color,
        theme: &Theme,
    ) {
        if let Some(line) = self.labels.get(row) {
            push_left(text, line, rect, pad, colour, glyphs, theme);
        }
    }

    /// The width of line `line` of row `row`'s hint as laid out, if it exists.
    pub fn hint_width(&self, row: usize, line: usize) -> Option<f32> {
        self.hints
            .get(row)
            .and_then(|lines| lines.get(line))
            .map(|line| line.layout.width())
    }

    fn lay_out(&mut self) {
        let Frame { width, height } = self.frame;
        self.layout = SettingsLayout::new(width, height, &self.theme);
        let scale = self.layout.scale;
        let text = self.theme.widget_text_size * scale;
        // Every text class has one size: a name that does not fit its column is cut with
        // an ellipsis (ADR-0173, ADR-0210).
        let caption = self.theme.caption_face(scale);
        for (line, whole) in self.labels.iter_mut().zip(&self.label_texts) {
            line.text.clone_from(whole);
            self.type_setter.lay_out_face(line, caption);
        }
        for line in &mut self.tabs {
            self.type_setter.lay_out(line, text);
        }
        for line in &mut self.headers {
            // Section headers are Regular in lazer (ADR-0174).
            let face = self.theme.regular_face(text * HEADER_TEXT);
            self.type_setter.lay_out_face(line, face);
        }
        for line in [
            &mut self.placeholder,
            &mut self.no_results,
            &mut self.search,
        ] {
            self.type_setter.lay_out(line, text);
        }
        self.type_setter.lay_out_face(
            &mut self.title,
            self.theme
                .heading_face(self.theme.settings_title_size * scale * 0.8),
        );
        self.type_setter
            .lay_out_face(&mut self.subtitle, self.theme.caption_face(scale));
        let group_face = self.theme.note_face(scale);
        for line in self
            .group_lines
            .iter_mut()
            .chain(&mut self.path_lines)
            .chain(&mut self.hint_keys)
            .chain(&mut self.hint_texts)
            .chain(&mut self.count_lines)
            .chain([&mut self.counter])
        {
            self.type_setter.lay_out_face(line, group_face);
        }
        self.type_setter
            .lay_out_face(&mut self.clear_mark, self.theme.heading_face(text));
        self.badge_size = self.badge.size(scale);
        for line in self.keys.all_mut() {
            self.type_setter.lay_out(line, text);
        }
        let note = self.theme.note_face(scale);
        for lines in &mut self.hints {
            for line in lines {
                self.type_setter.lay_out_face(line, note);
            }
        }
        for view in &mut self.views {
            if let RowView::Button(line) = view {
                // Button labels are Bold (ADR-0174).
                self.type_setter
                    .lay_out_face(line, self.theme.heading_face(text));
            }
        }
        self.cut_rows();
        if let Some(value) = &mut self.value {
            let mut probe = Line::new(&ELLIPSIS.to_string());
            self.type_setter
                .lay_out_face(&mut probe, self.theme.caption_face(scale));
            value.ellipsis = probe.layout.width();
        }
        self.lay_out_value();
    }

    /// Cuts every row's name and hint lines to their boxes with an ellipsis (ADR-0210):
    /// the boxes are the same for every slot, so this runs when the layout changes.
    fn cut_rows(&mut self) {
        let scale = self.layout.scale;
        let pad = self.theme.widget_pad * scale;
        let gap = pad / 2.0;
        let (caption, note) = (self.theme.caption_face(scale), self.theme.note_face(scale));
        let toggle_room = (self.theme.widget_toggle_width + self.theme.widget_pad) * scale;
        for i in 0..self.labels.len() {
            let Some(view) = self.views.get(i) else {
                continue;
            };
            let cells = view_cells(view, false);
            let inner = self.layout.inner(0, cells).width;
            let mut room = match view {
                RowView::Toggle(_) => inner - toggle_room,
                _ => inner,
            };
            if self.meta.get(i).is_some_and(|m| m.2) {
                room -= self.badge_size[0] + gap;
            }
            if self.help.get(i).is_some_and(Option::is_some) {
                room -= self.theme.tooltip_mark_size * scale + gap;
            }
            let room = room.max(0.0);
            self.label_room[i] = room;
            self.type_setter
                .lay_out_ellipsis(&mut self.labels[i], caption, room, 1);
            // The toolbar's popup shows the name in the narrower column left of the widget.
            let column =
                (self.layout.row(0).width * self.theme.settings_label_ratio - 2.0 * pad).max(0.0);
            self.popup_labels[i].text.clone_from(&self.label_texts[i]);
            self.type_setter
                .lay_out_ellipsis(&mut self.popup_labels[i], caption, column, 1);
            let hint_room = match view {
                RowView::Toggle(_) => inner - toggle_room,
                _ => inner,
            };
            for line in &mut self.hints[i] {
                self.type_setter
                    .lay_out_ellipsis(line, note, hint_room.max(0.0), 1);
            }
        }
    }

    /// Copies the runtime names of the dynamic rows from the snapshot into their reserved
    /// buffers (cut at a character boundary to [`DYNAMIC_LABEL_CAPACITY`], with an ellipsis)
    /// and lays them out again. Does not allocate once [`SettingsView::warm_dynamic`] has
    /// grown the buffers (but for font caches meeting a new fallback font).
    fn refresh_dynamic(&mut self, overrides: &[Box<str>]) {
        let scale = self.layout.scale;
        let caption = self.theme.caption_face(scale);
        for (row, fallback) in &self.dynamic {
            let (Some(whole), Some(line)) =
                (self.label_texts.get_mut(*row), self.labels.get_mut(*row))
            else {
                continue;
            };
            let source = overrides
                .get(*row)
                .map(|text| &**text)
                .filter(|text| !text.is_empty())
                .unwrap_or(fallback);
            whole.clear();
            if source.len() <= DYNAMIC_LABEL_CAPACITY {
                whole.push_str(source);
            } else {
                let mut cut = DYNAMIC_LABEL_CAPACITY - ELLIPSIS.len_utf8();
                while !source.is_char_boundary(cut) {
                    cut -= 1;
                }
                whole.push_str(&source[..cut]);
                whole.push(ELLIPSIS);
            }
            line.text.clone_from(whole);
            let room = self.label_room.get(*row).copied().unwrap_or(f32::INFINITY);
            self.type_setter.lay_out_ellipsis(line, caption, room, 1);
            // A button's text is its status.
            if let Some(RowView::Action(button)) = self.views.get_mut(*row) {
                button.set_label(whole);
            }
        }
    }

    /// Lays the value text out, cut from the left with an ellipsis to fit its button. Reuses
    /// the buffers.
    fn lay_out_value(&mut self) {
        let Some(value) = &mut self.value else {
            return;
        };
        let face = self.theme.caption_face(self.layout.scale);
        // Only the width is used, which is the same for every slot, so the row's position
        // (which hiding rows changes) does not matter.
        let avail = self.layout.widget(0).width - 2.0 * self.theme.widget_pad * self.layout.scale;
        // Start from the end when the text is longer than the buffer.
        let mut start = value.seen.len().saturating_sub(VALUE_CAPACITY);
        while !value.seen.is_char_boundary(start) {
            start += 1;
        }
        value.line.text.clear();
        if start > 0 {
            value.line.text.push(ELLIPSIS);
        }
        value.line.text.push_str(&value.seen[start..]);
        self.type_setter.lay_out_face(&mut value.line, face);
        let total = value.line.layout.width();
        if total <= avail {
            return;
        }
        // Drop the head until the rest and an ellipsis fit.
        let need = total - (avail - value.ellipsis);
        let cut = value
            .line
            .layout
            .glyphs()
            .iter()
            .find(|g| g.x >= need)
            .map_or(value.line.text.len(), |g| g.cluster as usize)
            .min(value.line.text.len());
        let mut cut = cut;
        while !value.line.text.is_char_boundary(cut) {
            cut += 1;
        }
        // `need` is positive, so the cut is past the first glyph (which may be an ellipsis
        // already).
        value.line.text.replace_range(..cut, "");
        value.line.text.insert(0, ELLIPSIS);
        self.type_setter.lay_out_face(&mut value.line, face);
    }

    /// Exchanges `view` with the view of the dropdown row `row`; returns whether `row` is a
    /// dropdown (otherwise `view` is left as it is). The caller frees the old view off the
    /// hot paths. Does not allocate; the new view lays itself out again at the current
    /// scale when next drawn.
    pub fn swap_dropdown(&mut self, row: usize, view: &mut DropdownView) -> bool {
        match self.views.get_mut(row) {
            Some(RowView::Dropdown(own)) => {
                std::mem::swap(own, view);
                true
            }
            _ => false,
        }
    }

    /// The view of the dropdown row `row`, to move it to a screen that replaces this one
    /// (ADR-0091); `None` for other rows.
    pub fn dropdown_mut(&mut self, row: usize) -> Option<&mut DropdownView> {
        match self.views.get_mut(row) {
            Some(RowView::Dropdown(view)) => Some(view),
            _ => None,
        }
    }

    /// Asks `glyphs` for every glyph the screen shows. Returns how many are not ready yet;
    /// repeat with [`GlyphCache::process`] in between until none are.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let own = [
            &self.placeholder,
            &self.no_results,
            &self.search,
            &self.title,
            &self.subtitle,
        ]
        .into_iter()
        .chain(&self.tabs)
        .chain(&self.headers)
        .chain(&self.group_lines)
        .chain(&self.labels)
        .chain(self.keys.all())
        .chain(self.hints.iter().flatten())
        .flat_map(|line| line.layout.glyphs())
        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
        .count();
        own + self.badge.request_glyphs(glyphs)
            + self
                .help
                .iter()
                .flatten()
                .map(|tip| tip.request_glyphs(glyphs))
                .sum::<usize>()
            + self
                .views
                .iter()
                .map(|view| match view {
                    RowView::Toggle(_)
                    | RowView::Key
                    | RowView::Note
                    | RowView::Preview
                    | RowView::Strip => 0,
                    RowView::Status(badges) => {
                        badges.iter().map(|b| b.request_glyphs(glyphs)).sum()
                    }
                    RowView::Segmented(v) => v.request_glyphs(glyphs),
                    RowView::Action(v) => v.request_glyphs(glyphs),
                    RowView::Tile(v) => v.request_glyphs(glyphs),
                    RowView::Button(line) => line
                        .layout
                        .glyphs()
                        .iter()
                        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
                        .count(),
                    RowView::Slider(v) => v.request_glyphs(glyphs),
                    RowView::Dropdown(v) => v.request_glyphs(glyphs),
                })
                .sum::<usize>()
            + self.value.as_ref().map_or(0, |value| {
                value
                    .line
                    .layout
                    .glyphs()
                    .iter()
                    .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
                    .count()
            })
    }

    /// Draws the sprite strip's plate at `slot` (clipped to the content area, as the cards
    /// are) and records where it is for [`Self::strip`].
    fn push_strip(
        &mut self,
        shapes: &mut ShapeBatch,
        white: AtlasRegion,
        layout: &SettingsLayout,
        slot: usize,
        snapshot: &SettingsSnapshot,
        opacity: f32,
    ) {
        let (theme, scale) = (self.theme, layout.scale);
        let rect = layout.inner(slot, STRIP_CELLS);
        let content = layout.content();
        let top = rect.y.max(content.y);
        let bottom = (rect.y + rect.height).min(content.y + content.height);
        if bottom <= top || rect.height <= 0.0 {
            return;
        }
        let share = ((bottom - top) / rect.height).clamp(0.0, 1.0);
        let clipped = Rect {
            y: top,
            height: bottom - top,
            ..rect
        };
        let hovered = clipped.contains(snapshot.pointer[0], snapshot.pointer[1]);
        draw(
            shapes,
            white,
            &clipped,
            faded(theme.bg[0], opacity),
            Look::Round,
            &theme,
            scale,
        );
        if hovered {
            let width = theme.focus_ring_width * scale;
            shapes.push_shape(&Shape {
                radius: theme.button_radius * scale,
                outline: width,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [clipped.x, clipped.y],
                    [clipped.width, clipped.height],
                    faded(theme.control_accent, opacity),
                )
            });
        }
        self.strip = Some(StripPlacement {
            rect,
            content,
            opacity: opacity * share,
            hovered,
        });
    }

    /// Where the sprite strip was drawn by the last [`Self::push`]; `None` when there is no
    /// strip row, it is out of view or hidden.
    pub fn strip(&self) -> Option<StripPlacement> {
        self.strip
    }

    /// Writes the screen at `pose` on a `width` × `height` window: rectangles into `shapes`
    /// (tinting `white`, an opaque white image) and texts into `text` (drawn with the MSDF
    /// shader). Allocation-free once warm and once the batches have room.
    ///
    /// Returns where the hovered tab's tooltip starts in `shapes` and `text` when it is shown:
    /// the caller draws from there as a layer of its own, over the rows' texts.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &SettingsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        now_ns: u64,
    ) -> Option<(u32, u32)> {
        self.strip = None;
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        if self.dynamic_seen != snapshot.dynamic_generation {
            self.dynamic_seen = snapshot.dynamic_generation;
            self.refresh_dynamic(&snapshot.dynamic_labels);
        }
        if self
            .value
            .as_ref()
            .is_some_and(|value| value.seen != *snapshot.value_text)
        {
            if let Some(value) = &mut self.value {
                value.seen.clear();
                value.seen.push_str(&snapshot.value_text);
            }
            self.lay_out_value();
        }
        if self.marks_seen != snapshot.search {
            self.marks_seen = snapshot.search;
            self.compute_marks(&snapshot.search);
        }
        if snapshot.searching && self.counter_seen != snapshot.results {
            self.counter_seen = snapshot.results;
            if let Some(text) = self
                .results_texts
                .get(usize::from(snapshot.results))
                .or(self.results_texts.last())
            {
                self.counter.text.clear();
                self.counter.text.push_str(text);
                self.type_setter
                    .lay_out_face(&mut self.counter, self.theme.note_face(self.layout.scale));
            }
        }
        if self.search_seen != snapshot.search {
            self.search_seen = snapshot.search;
            self.search_type.observe(snapshot.search.as_str(), now_ns);
            self.search.text.clear();
            self.search.text.push_str(snapshot.search.as_str());
            self.type_setter.lay_out(
                &mut self.search,
                self.theme.widget_text_size * self.layout.scale,
            );
        }
        let layout = self
            .layout
            .shifted(pose.offset * width)
            .scrolled(snapshot.scroll);
        let (theme, opacity) = (self.theme, pose.opacity);
        let scale = layout.scale;
        let pad = theme.widget_pad * scale;

        // The strip of section icons, under the tabs.
        draw(
            shapes,
            white,
            &layout.strip,
            faded(theme.bg[0], opacity * STRIP_OPACITY),
            Look::Plain,
            &theme,
            scale,
        );
        // The pinned head: title, subtitle and the search box.
        push_left(
            text,
            &self.title,
            &layout.title,
            0.0,
            faded(theme.text, opacity),
            glyphs,
            &theme,
        );
        push_left(
            text,
            &self.subtitle,
            &layout.subtitle,
            0.0,
            faded(theme.disabled_text, opacity),
            glyphs,
            &theme,
        );
        let search = layout.search();
        let field = faded(theme.button_fill, opacity);
        draw(
            shapes,
            white,
            &search,
            field,
            Look::Round,
            &theme,
            layout.scale,
        );
        if snapshot.search.is_empty() {
            push_left(
                text,
                &self.placeholder,
                &search,
                pad,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
        } else {
            // The newest character slides in; an erase pops the text (ADR-0167).
            let line = &self.search;
            let pose = self.search_type.pose(now_ns, &theme, layout.scale);
            let position = [
                search.x + pad,
                search.y + (search.height - line.layout.height()) / 2.0,
            ];
            crate::text::push_text_styled(
                text,
                &line.layout,
                position,
                faded(theme.text, opacity),
                glyphs,
                &theme,
                crate::typing::styler(&line.layout, faded(theme.text, opacity), pose),
            );
        }
        // The caret: at the end of the typed text, at the start of the placeholder.
        let caret_alpha = self
            .search_type
            .caret_alpha(now_ns, &theme, !snapshot.search.is_empty());
        if caret_alpha > 0.0 {
            let reach = if snapshot.search.is_empty() {
                0.0
            } else {
                self.search.layout.width()
            };
            let height = self.search.layout.height();
            crate::typing::push_caret(
                shapes,
                white,
                search.x + pad + reach,
                search.y + search.height / 2.0,
                height,
                opacity * caret_alpha,
                &theme,
                layout.scale,
            );
        }
        let pointer = snapshot.pointer;
        if snapshot.searching {
            // The field takes an accent outline while a query is typed; the counter and the
            // clear button sit at its right end.
            let outline = theme.focus_ring_width * scale;
            shapes.push_shape(&slam_render::shape::Shape {
                radius: theme.button_radius * scale,
                outline,
                ..slam_render::shape::Shape::new(
                    white.texture,
                    white.uv,
                    [search.x, search.y],
                    [search.width, search.height],
                    faded(theme.accent, opacity),
                )
            });
            let clear = layout.search_clear();
            let hover = clear.contains(pointer[0], pointer[1]);
            let ink = if hover {
                theme.text
            } else {
                theme.disabled_text
            };
            push_left(
                text,
                &self.clear_mark,
                &Rect {
                    x: clear.x + (clear.width - self.clear_mark.layout.width()) / 2.0 - pad,
                    ..clear
                },
                pad,
                faded(ink, opacity),
                glyphs,
                &theme,
            );
            let counter = Rect {
                x: clear.x - self.counter.layout.width() - pad,
                width: self.counter.layout.width(),
                ..search
            };
            push_left(
                text,
                &self.counter,
                &counter,
                0.0,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
            if snapshot.hotkey_hints {
                // "↑↓ move · Enter edit · Esc clear": each key on a small plate.
                let row = layout.search_hints();
                let mut x = row.x;
                let small = pad / 2.0;
                for (key, what) in self.hint_keys.iter().zip(&self.hint_texts) {
                    let plate = Rect {
                        x,
                        y: row.y + (row.height - key.layout.height() - small) / 2.0,
                        width: key.layout.width() + 2.0 * small,
                        height: key.layout.height() + small,
                    };
                    draw(
                        shapes,
                        white,
                        &plate,
                        faded(theme.bg[3], opacity),
                        Look::Round,
                        &theme,
                        scale,
                    );
                    push_left(
                        text,
                        key,
                        &plate,
                        small,
                        faded(theme.text, opacity),
                        glyphs,
                        &theme,
                    );
                    x += plate.width + small;
                    let label = Rect {
                        x,
                        width: what.layout.width(),
                        ..plate
                    };
                    push_left(
                        text,
                        what,
                        &label,
                        0.0,
                        faded(theme.disabled_text, opacity),
                        glyphs,
                        &theme,
                    );
                    x += label.width + pad;
                }
            }
        }
        let mut hovered = None;
        let fade = (theme.settings_tab_fade_ms.max(0.0) * 1.0e6) as u64;
        for i in 0..self.tabs.len().min(MAX_SECTIONS) {
            // The icon alone, brightening when pointed at, a plate and a thin accent bar at
            // the strip's edge for the section at the top (ADR-0173, ADR-0210).
            let rect = layout.tabs[i];
            let hover = rect.contains(pointer[0], pointer[1]);
            if hover {
                hovered = Some(i);
            }
            let current = i == snapshot.section;
            let (lit, bar) = (
                f32::from(u8::from(hover || current)),
                f32::from(u8::from(current)),
            );
            if !self.tabs_ready {
                self.tab_lit[i] = Towards::rest(lit, now_ns);
                self.tab_bar[i] = Towards::rest(bar, now_ns);
            }
            self.tab_lit[i].aim(lit, now_ns, fade, ease_out_cubic);
            self.tab_bar[i].aim(bar, now_ns, fade, ease_out_cubic);
            let lit = self.tab_lit[i].at(now_ns, fade, ease_out_cubic);
            let bar = self.tab_bar[i].at(now_ns, fade, ease_out_cubic);
            if bar > 0.0 {
                draw(
                    shapes,
                    white,
                    &rect,
                    faded(theme.bg[3], opacity * bar),
                    Look::Round,
                    &theme,
                    scale,
                );
                let mark = Rect {
                    x: layout.strip.x,
                    y: rect.y + rect.height * 0.2,
                    width: theme.settings_tab_bar_width * scale,
                    height: rect.height * 0.6,
                };
                let colour = Color {
                    a: theme.accent.a * bar * opacity,
                    ..theme.accent
                };
                draw(shapes, white, &mark, colour, Look::Pill, &theme, scale);
            }
            let mut alpha =
                theme.settings_tab_idle_alpha + (1.0 - theme.settings_tab_idle_alpha) * lit;
            let count = snapshot.section_counts[i];
            if snapshot.searching && count == 0 {
                // No results here: dimmed, and a click does nothing.
                alpha *= EMPTY_TAB_ALPHA;
            }
            icons::push_icon(
                text,
                glyphs,
                &rect,
                theme.settings_tab_icon_share,
                faded(theme.text, opacity * alpha),
                icons::icon(i),
                &theme,
            );
            if snapshot.searching && count > 0 {
                // The number of results of the section, on a small plate at the icon's corner.
                let line = &self.count_lines[usize::from(count).min(MAX_COUNT) - 1];
                let height = line.layout.height();
                let width = (line.layout.width() + 0.6 * height).max(height);
                let plate = Rect {
                    x: rect.x + rect.width - width * 0.8,
                    y: rect.y + rect.height * 0.08,
                    width,
                    height,
                };
                draw(
                    shapes,
                    white,
                    &plate,
                    faded(theme.highlight, opacity),
                    Look::Pill,
                    &theme,
                    scale,
                );
                push_left(
                    text,
                    line,
                    &plate,
                    (width - line.layout.width()) / 2.0,
                    faded(theme.bg[0], opacity),
                    glyphs,
                    &theme,
                );
            }
        }
        self.tabs_ready = true;
        // The name of the hovered section, in a plate beside its tab, and the popup of a
        // help mark are drawn last: the caller draws the rest first, then the shapes and
        // texts from the returned split on, so they cover the list's texts.
        let tip = hovered.filter(|_| snapshot.conflict.is_none()).map(|i| {
            let tab = layout.tabs[i];
            (
                i,
                Rect {
                    x: tab.x + tab.width + pad,
                    y: tab.y,
                    width: self.tabs[i].layout.width() + 2.0 * pad,
                    height: tab.height,
                },
            )
        });

        if let Some(conflict) = snapshot.conflict {
            self.push_conflict(shapes, text, glyphs, &layout, &conflict, opacity, white);
            return None;
        }

        let content = layout.content();
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        // An open list covers whatever lies under it: those items are not drawn (their
        // shapes would show through, as all texts are drawn over all shapes).
        let open_list = (0..snapshot.len).find_map(|i| match &snapshot.widgets[i] {
            RowWidget::Dropdown(d) if d.is_open() && !snapshot.hidden[i] => {
                Some((usize::from(snapshot.slots[i]), d.count()))
            }
            _ => None,
        });
        let covered = |slot: usize, cells: u16| {
            open_list.is_some_and(|(open, count)| layout.covered_by_list(open, count, slot, cells))
        };
        // The open list is drawn last, over the other widgets' rectangles.
        let mut open_row = None;
        let mut help_tip = None;
        let mut any = false;
        let cell = layout.cell();
        // Section headers: the accent square with the section's icon, then its name.
        for (section, header) in snapshot.headers.iter().enumerate().take(self.headers.len()) {
            let Some(slot) = header.map(usize::from) else {
                continue;
            };
            if snapshot.searching
                || !layout.touches(slot, SECTION_HEAD_CELLS)
                || covered(slot, SECTION_HEAD_CELLS)
            {
                continue;
            }
            let fraction = layout.fraction(slot, SECTION_HEAD_CELLS);
            if fraction <= 0.0 {
                continue;
            }
            let rect = layout.section_header(slot);
            let side = theme.settings_section_icon * scale;
            let square = Rect {
                x: rect.x + layout.card_pad(),
                y: rect.y + (rect.height - side) / 2.0,
                width: side,
                height: side,
            };
            draw(
                shapes,
                white,
                &square,
                faded(theme.accent, opacity * fraction),
                Look::Round,
                &theme,
                scale,
            );
            icons::push_icon(
                text,
                glyphs,
                &square,
                ICON_SHARE,
                faded(theme.text, opacity * fraction),
                icons::icon(section),
                &theme,
            );
            let name = Rect {
                x: square.x + side + pad,
                ..rect
            };
            push_left(
                text,
                &self.headers[section],
                &name,
                0.0,
                faded(theme.text, opacity * fraction),
                glyphs,
                &theme,
            );
        }
        // The cards, under the rows: one per group of the rows shown, with its title. The
        // card is clipped to the content area, as nothing clips it otherwise.
        let mut first = None;
        for i in 0..snapshot.len.min(self.meta.len()) {
            any |= !snapshot.hidden[i];
            if snapshot.hidden[i] {
                continue;
            }
            let slot = usize::from(snapshot.slots[i]);
            let edges = snapshot.edges[i];
            if edges & EDGE_FIRST != 0 {
                first = Some(slot);
            }
            if edges & EDGE_LAST == 0 {
                continue;
            }
            let Some(first) = first.take() else {
                continue;
            };
            let cells = view_cells(
                &self.views[i],
                snapshot.hinted[i] && !self.hints[i].is_empty(),
            );
            let card = layout.card(first, slot, cells);
            let top = card.y.max(content.y);
            let bottom = (card.y + card.height).min(content.y + content.height);
            if bottom <= top || covered(first, GROUP_HEAD_CELLS) {
                continue;
            }
            let clipped = Rect {
                y: top,
                height: bottom - top,
                ..card
            };
            draw(
                shapes,
                white,
                &clipped,
                faded(theme.bg[2], opacity),
                Look::Round,
                &theme,
                scale,
            );
            let title = layout.group_title(first);
            let fraction =
                layout.fraction(first.saturating_sub(usize::from(GROUP_HEAD_CELLS)) + 1, 2);
            let titles = if snapshot.searching {
                &self.path_lines
            } else {
                &self.group_lines
            };
            if fraction > 0.0
                && let Some(line) = titles.get(usize::from(snapshot.groups[i]))
            {
                push_left(
                    text,
                    line,
                    &title,
                    0.0,
                    faded(theme.disabled_text, opacity * fraction),
                    glyphs,
                    &theme,
                );
            }
        }
        for i in 0..snapshot.len.min(self.meta.len()) {
            let slot = usize::from(snapshot.slots[i]);
            if snapshot.hidden[i] {
                continue;
            }
            let hinted = snapshot.hinted[i] && !self.hints[i].is_empty();
            let cells = view_cells(&self.views[i], hinted);
            if matches!(self.views[i], RowView::Preview) {
                // The preview spans several lines and shows as soon as any of them is in the
                // content area, not only when its first line is.
                let share = preview_share(&layout, slot);
                if share > 0.0 {
                    let rect = Rect {
                        height: (PREVIEW_LINES as f32 * f32::from(NOTE_CELLS) * cell).max(0.0),
                        ..layout.inner(slot, NOTE_CELLS)
                    };
                    push_preview(
                        shapes,
                        white,
                        &rect,
                        &snapshot.preview,
                        &theme,
                        scale,
                        opacity * share,
                    );
                }
                continue;
            }
            if matches!(self.views[i], RowView::Strip) {
                if layout.touches(slot, cells) && !covered(slot, cells) {
                    self.push_strip(shapes, white, &layout, slot, snapshot, opacity);
                }
                continue;
            }
            if !layout.touches(slot, cells) || covered(slot, cells) {
                continue;
            }
            // A row partly scrolled out fades by the part that is out: nothing clips it.
            let fraction = layout.fraction(slot, cells);
            if fraction <= 0.0 {
                continue;
            }
            let opacity = opacity * fraction;
            let boxes = self.row_boxes(&layout, i, slot, hinted);
            if matches!(self.views[i], RowView::Note) {
                // The whole line, left-aligned; there is no theme token for a warning.
                push_left(
                    text,
                    &self.labels[i],
                    &boxes.inner,
                    0.0,
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    &theme,
                );
                continue;
            }
            if let RowView::Status(badges) = &mut self.views[i] {
                // The line at the left, the badge at the right end, centred on the line.
                push_left(
                    text,
                    &self.labels[i],
                    &boxes.inner,
                    0.0,
                    faded(theme.text, opacity),
                    glyphs,
                    &theme,
                );
                let RowWidget::Status(shown) = snapshot.widgets[i] else {
                    continue;
                };
                if let Some(badge) = badges.get_mut(shown) {
                    let [width, height] = badge.size(scale);
                    badge.push(
                        shapes,
                        text,
                        glyphs,
                        boxes.inner.x + boxes.inner.width - width,
                        boxes.inner.y + (boxes.inner.height - height) / 2.0,
                        scale,
                        opacity,
                        white,
                    );
                }
                continue;
            }
            let focused = i == snapshot.focus && snapshot.keyboard_focus;
            let hover_at = ButtonInput::PointerMove {
                x: pointer[0],
                y: pointer[1],
            };
            match &mut self.views[i] {
                RowView::Action(view) => {
                    // A big button: no name above it, its own focus ring and hold bar.
                    let bounds = ButtonLayout::new(layout.button(slot), scale);
                    let mut state = match &snapshot.widgets[i] {
                        RowWidget::Hold(held) => *held,
                        RowWidget::Primary => Button::new(ButtonKind::Primary),
                        _ => Button::new(ButtonKind::Normal),
                    };
                    if !matches!(snapshot.widgets[i], RowWidget::Hold(_)) {
                        state.input(hover_at, &bounds, now_ns);
                    }
                    state.set_focused(focused);
                    view.set_theme(&self.theme);
                    view.push(
                        shapes, text, glyphs, &state, &bounds, opacity, white, now_ns,
                    );
                    continue;
                }
                RowView::Tile(view) => {
                    let bounds = ButtonLayout::new(
                        layout.tile(slot, usize::from(snapshot.columns[i])),
                        scale,
                    );
                    let mut tile = LinkTile::new();
                    tile.button.input(hover_at, &bounds, now_ns);
                    tile.button.set_focused(focused);
                    view.set_theme(&self.theme);
                    view.push(shapes, text, glyphs, &tile, &bounds, opacity, white);
                    continue;
                }
                RowView::Button(line) => {
                    // A button that shows a value, such as a folder path.
                    let rect = layout.button(slot);
                    let on = i == snapshot.focus;
                    let fill = if on {
                        theme.button_hover_fill
                    } else {
                        theme.button_fill
                    };
                    let look = Look::Button {
                        highlighted: on,
                        seed: i as f32 * 0.23,
                        fade: opacity,
                    };
                    draw(
                        shapes,
                        white,
                        &rect,
                        faded(fill, opacity),
                        look,
                        &theme,
                        scale,
                    );
                    let line = match &self.value {
                        Some(value) if value.row == i && !value.seen.is_empty() => &value.line,
                        _ => &*line,
                    };
                    push_left(
                        text,
                        line,
                        &rect,
                        pad,
                        faded(theme.text, opacity),
                        glyphs,
                        &theme,
                    );
                    continue;
                }
                _ => {}
            }
            if i == snapshot.focus {
                if snapshot.keyboard_focus {
                    // The keys' focus: a ring around the row, kept inside the card.
                    let ring = Rect {
                        y: boxes.inner.y + cell / 2.0,
                        height: (boxes.inner.height - cell).max(0.0),
                        ..boxes.inner
                    };
                    push_focus_ring(shapes, white, &ring, &theme, scale);
                } else {
                    let row = layout.row_cells(slot, cells);
                    let hover = Rect {
                        x: row.x + layout.card_pad() / 2.0,
                        width: (row.width - layout.card_pad()).max(0.0),
                        ..row
                    };
                    draw(
                        shapes,
                        white,
                        &hover,
                        faded(theme.row_hover_fill, opacity),
                        Look::Round,
                        &theme,
                        scale,
                    );
                }
            }
            let disabled = snapshot.disabled[i];
            let label_colour = if disabled {
                theme.disabled_text
            } else {
                theme.text
            };
            push_marks(
                shapes,
                white,
                &self.labels[i],
                &boxes.label,
                &self.marks[i].label,
                faded(theme.highlight, opacity * MARK_OPACITY),
                scale,
            );
            push_left(
                text,
                &self.labels[i],
                &boxes.label,
                0.0,
                faded(label_colour, opacity),
                glyphs,
                &theme,
            );
            let widget_opacity = if disabled {
                opacity * DISABLED_OPACITY
            } else {
                opacity
            };
            if let Some(badge) = boxes.badge {
                self.badge.push(
                    shapes, text, glyphs, badge.x, badge.y, scale, opacity, white,
                );
            }
            if let (Some(mark), Some(tip)) = (boxes.help, self.help[i].as_mut()) {
                let at = TooltipLayout::new(mark.x, mark.y, [0.0; 2], &screen, &theme, scale);
                let hover = mark.contains(pointer[0], pointer[1]);
                tip.push_mark(shapes, text, glyphs, hover, &at, opacity, white);
                if hover {
                    help_tip = Some((i, mark, opacity));
                }
            }
            let widget = layout.widget(slot);
            match (&mut self.views[i], &snapshot.widgets[i]) {
                (RowView::Key, RowWidget::Key(key)) => {
                    let colour = if key.is_listening() {
                        theme.button_hover_fill
                    } else {
                        theme.button_fill
                    };
                    let colour = faded(colour, opacity);
                    draw(shapes, white, &widget, colour, Look::Round, &theme, scale);
                    let text_colour = faded(theme.text, opacity);
                    if key.is_listening() {
                        push_left(
                            text,
                            &self.keys.prompt,
                            &widget,
                            pad,
                            text_colour,
                            glyphs,
                            &theme,
                        );
                    } else {
                        self.keys.push(
                            text,
                            key.value(),
                            &widget,
                            pad,
                            text_colour,
                            glyphs,
                            &theme,
                        );
                    }
                }
                (RowView::Toggle(view), RowWidget::Toggle(toggle)) => {
                    let bounds = ToggleLayout::new(boxes.inner, &theme, scale);
                    view.push_at(shapes, toggle, &bounds, widget_opacity, white, now_ns);
                }
                (RowView::Slider(view), RowWidget::Slider(slider)) => {
                    let bounds = SliderLayout::new(widget, &theme, scale);
                    view.push(
                        shapes,
                        text,
                        glyphs,
                        slider,
                        &bounds,
                        widget_opacity,
                        white,
                        now_ns,
                    );
                }
                (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) => {
                    if dropdown.is_open() {
                        open_row = Some(i);
                        continue;
                    }
                    let bounds = layout.dropdown_at(slot, dropdown.count());
                    view.set_theme(&self.theme);
                    view.push(
                        shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
                    );
                }
                (RowView::Segmented(view), RowWidget::Segmented(segmented)) => {
                    let bounds = layout.segmented_at(slot, segmented.count());
                    view.set_theme(&self.theme);
                    view.push(
                        shapes, text, glyphs, segmented, &bounds, opacity, white, now_ns,
                    );
                }
                _ => {}
            }
            if hinted {
                for (n, (line, rect)) in self.hints[i].iter().zip(boxes.hints).enumerate() {
                    if rect.width > 0.0 {
                        push_marks(
                            shapes,
                            white,
                            line,
                            &rect,
                            &self.marks[i].hints[n],
                            faded(theme.highlight, opacity * MARK_OPACITY),
                            scale,
                        );
                        push_left(
                            text,
                            line,
                            &rect,
                            0.0,
                            faded(theme.disabled_text, opacity),
                            glyphs,
                            &theme,
                        );
                    }
                }
            }
        }
        if snapshot.searching && !any {
            push_left(
                text,
                &self.no_results,
                &layout.dialog_row(0),
                pad,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
        }
        // The scrollbar over the rows, under an open list.
        let bar = Scrollbar::new(
            layout.scrollbar_track(),
            snapshot.scroll_lines,
            snapshot.scroll_view,
            theme.scrollbar_min_thumb * scale,
        );
        self.bar_look.push(
            shapes,
            white,
            &bar,
            snapshot.scroll,
            snapshot.pointer,
            snapshot.scrollbar_held,
            opacity,
            &theme,
            scale,
            now_ns,
        );
        if let Some(i) = open_row
            && let (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) =
                (&mut self.views[i], &snapshot.widgets[i])
        {
            let bounds = layout.dropdown_at(usize::from(snapshot.slots[i]), dropdown.count());
            view.set_theme(&self.theme);
            view.push(
                shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
            );
        }
        if tip.is_none() && help_tip.is_none() {
            return None;
        }
        let split = (shapes.len() as u32, text.len() as u32);
        if let Some((i, rect)) = tip {
            draw(
                shapes,
                white,
                &rect,
                faded(theme.widget_popup_fill, opacity),
                Look::Round,
                &theme,
                scale,
            );
            push_left(
                text,
                &self.tabs[i],
                &rect,
                pad,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
        }
        if let Some((i, mark, row_opacity)) = help_tip
            && let Some(tip) = self.help[i].as_mut()
        {
            let size = tip.popup_size(scale);
            let at = TooltipLayout::new(mark.x, mark.y, size, &screen, &theme, scale);
            tip.push_popup(shapes, text, glyphs, &at, row_opacity, white);
        }
        Some(split)
    }

    /// The question about a taken key, in place of the rows.
    #[allow(clippy::too_many_arguments)]
    fn push_conflict(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        conflict: &Conflict,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let theme = &self.theme;
        let pad = theme.widget_pad * layout.scale;
        let colour = faded(theme.text, opacity);
        let popup = faded(theme.widget_popup_fill, opacity);
        draw(
            shapes,
            white,
            &layout.dialog(),
            popup,
            Look::Panel,
            theme,
            layout.scale,
        );
        push_left(
            text,
            &self.keys.title,
            &layout.dialog_row(0),
            pad,
            colour,
            glyphs,
            theme,
        );
        self.keys.push(
            text,
            conflict.key,
            &layout.dialog_row(1),
            pad,
            colour,
            glyphs,
            theme,
        );
        if let Some(other) = conflict.other.and_then(|row| self.labels.get(row)) {
            push_left(
                text,
                other,
                &layout.dialog_row(2),
                pad,
                colour,
                glyphs,
                theme,
            );
        }
        let [keep, apply] = layout.conflict_buttons();
        for (rect, line, chosen) in [
            (keep, &self.keys.keep, !conflict.apply),
            (apply, &self.keys.apply, conflict.apply),
        ] {
            let fill_colour = if chosen {
                theme.button_hover_fill
            } else {
                theme.button_fill
            };
            let look = Look::Button {
                highlighted: chosen,
                seed: rect.x * 0.01,
                fade: opacity,
            };
            let fill_colour = faded(fill_colour, opacity);
            draw(shapes, white, &rect, fill_colour, look, theme, layout.scale);
            push_left(text, line, &rect, pad, colour, glyphs, theme);
        }
    }
}
