//! Draw side of the settings screen. Texts are laid out again only when the window size
//! changes; once warm, `push` does not allocate.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Gradient, Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::skin_actions::SkinActionsView;
use super::tablet::{
    AREA_CELLS, CHIP_CELLS, DEVICE_CELLS, FILTER_CELLS, HERO_CELLS, MINI_CELLS, STEPS_CELLS,
    UNSAVED_CELLS,
};
use super::tablet_view::{Paint, TabletKind, TabletView};
use super::{
    AreaPreview, BUTTON_CELLS, Conflict, EDGE_FIRST, EDGE_LAST, FIELD_CELLS, FIELD_HINT_CELLS,
    Grow, KeyValue, LINE_CELLS, MAX_ROWS, MAX_SECTIONS, MouseKey, NAV_CELLS, NOTE_CELLS,
    PREVIEW_LINES, RowKind, RowSpec, RowWidget, SECTION_HEAD_CELLS, STRIP_CELLS, SettingsLayout,
    SettingsScreen, SettingsSnapshot, StablePlace, TILE_CELLS, TOGGLE_CELLS, TOGGLE_HINT_CELLS,
    TOGGLE_SHORT_HINT_CELLS, UNBIND_CELLS, icons,
};
use super::{DIALOG_CARD_GAP, DIALOG_CARD_PAD, DIALOG_GAP, SKIN_ACTIONS_CELLS, rename_cells};
use crate::anim::{
    Towards, ease_in_out_cubic, ease_out_back, ease_out_cubic, ease_swift, linear, progress,
};
use crate::menu::Rect;
use crate::menu::view::{Face, Frame, Line, Typesetter};
use crate::screen::Pose;
use crate::scrollbar::{Scrollbar, ScrollbarLook};
use crate::song_select::SearchQuery;
use crate::theme::typography::pins;
use crate::theme::{
    Animations, SETTINGS_CARD_RADIUS, SETTINGS_CONTROL_RADIUS, SETTINGS_ICON_RADIUS,
    SETTINGS_PLATE_RADIUS, SETTINGS_SCALE, SETTINGS_TILE_RADIUS, Theme, faded,
};
use crate::widgets::edit_line::EditLineView;
use crate::widgets::{
    BadgeKind, BadgeView, Button, ButtonIcon, ButtonInput, ButtonKind, ButtonLayout, ButtonView,
    DropdownView, LinkTile, LinkTileView, Look, PickerLabels, SegmentedView, SliderLayout,
    SliderView, TextFieldLayout, TextFieldView, ToggleLayout, ToggleView, TooltipLayout,
    TooltipView, draw, push_changed_dot, push_left,
};

mod field;
mod keys;
mod list;
mod marks;
mod measure;
mod outside;
mod parts;
mod stable;

pub use field::FieldTexts;
use field::{FieldPose, FieldView};
pub use keys::KeyLabels;
#[cfg(test)]
pub(super) use keys::bind_name;
pub use list::PanelLayers;
pub use marks::StripPlacement;
#[cfg(test)]
pub(super) use marks::find_marks;
pub(super) use marks::{SEARCH_COUNTER_ROOM, SEARCH_GAP, SEARCH_ICON, SEARCH_ICON_INK};
pub(crate) use marks::{find_ci, push_marks, visible_mark};
pub use measure::{
    RowLabels, SettingsLabels, StableLabels, measure_chip, measure_options, measure_rows,
    short_hints,
};
#[cfg(test)]
pub(super) use outside::RowBoxes;
pub(crate) use parts::preview_share;
pub(super) use parts::push_row_state;

use keys::{KEY_EDGE, KEY_SHRINK, KeyLines};
use marks::{MARK_OPACITY, MAX_COUNT, RESULTS_CAPACITY, RowMarks};
use measure::{decimals, is_dynamic, row_text, value_key, view_cells};
use outside::apply_pin_feedback;
use parts::{StatusView, VALUE_CAPACITY, ValueButton, push_preview, push_sound_plate};

/// Quintic ease-out: fast at first, long and soft at the end (the reset pill's slide).
fn ease_out_quint(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(5)
}

/// Bytes reserved up front for a row's runtime name; longer ones are cut with an ellipsis.
pub const DYNAMIC_LABEL_CAPACITY: usize = 64;

/// Most lines of a hint; more are dropped.
pub const MAX_HINT_LINES: usize = 2;

/// How much a disabled row is faded.
const DISABLED_OPACITY: f32 = 0.5;

/// The rows below `rows` in the order they stand in the list.
fn in_order(snapshot: &SettingsSnapshot, rows: usize) -> impl Iterator<Item = usize> + '_ {
    snapshot.order[..snapshot.len.min(MAX_ROWS)]
        .iter()
        .map(|row| usize::from(*row))
        .filter(move |row| *row < rows)
}

/// The mark of the row under the focus or the pointer: when the focus moves, it slides and
/// resizes from where it was to the new row. Kept in the list's own space, so that scrolling
/// does not restart it.
#[derive(Clone, Copy, Debug, Default)]
struct Indicator {
    from: Rect,
    target: Rect,
    since_ns: u64,
    /// Whether a mark was drawn on the frame before; a mark that comes back does not slide
    /// from where it was long ago.
    live: bool,
}

impl Indicator {
    fn at(&self, now_ns: u64, duration_ns: u64) -> Rect {
        let t = ease_out_cubic(progress(self.since_ns, now_ns, duration_ns));
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Rect {
            x: mix(self.from.x, self.target.x),
            y: mix(self.from.y, self.target.y),
            width: mix(self.from.width, self.target.width),
            height: mix(self.from.height, self.target.height),
        }
    }

    /// The mark's rect at `now_ns` for the row now at `target` (list space).
    fn follow(&mut self, target: Rect, now_ns: u64, duration_ns: u64) -> Rect {
        if !self.live {
            *self = Indicator {
                from: target,
                target,
                since_ns: now_ns,
                live: true,
            };
        } else if self.target != target {
            self.from = self.at(now_ns, duration_ns);
            self.target = target;
            self.since_ns = now_ns;
        }
        self.at(now_ns, duration_ns)
    }
}

/// How much of white a hovered row is washed with: the mockups' `.row.hover`.
const ROW_HOVER_ALPHA: f32 = 0.035;

/// The accent's share in the wash of a row under the keys' focus.
const ROW_FOCUS_ALPHA: f32 = 0.12;

/// Lines a toggle's hint wraps to before it is cut.
const TOGGLE_HINT_LINES: u32 = 3;

/// Lines a slider's description wraps to below its track.
const SLIDER_HINT_LINES: u32 = 2;

/// How long without a frame makes the next one an opening panel's (the list rises again).
const WAVE_GAP_NS: u64 = 250_000_000;

/// Groups that rise one after another; the later ones rise with the last of them.
pub(crate) const WAVE_GROUPS: usize = 7;

/// How far a list slides while the page changes, as a share of its width.
const PAGE_SHIFT: f32 = 0.3;

/// Lines a name or a dropdown's value wraps to before it is cut with an ellipsis.
const MAX_WRAP_LINES: u32 = 2;

/// How much of a row must lie in the list for the band under the focused row to show.
const WHOLE_ROW: f32 = 0.999;

/// The size of a key's name on its plate against the labels'.
/// How long the caret of a field that waits for a key is on, and then off.
const CARET_BLINK_NS: u64 = 530_000_000;

/// The room between a toggle's name and the hint under it, in cells.
const HINT_GAP: f32 = 0.35;

const ELLIPSIS: char = '\u{2026}';

// The views are built once and live in a `Vec`; boxing them would only add a hop per frame.
#[allow(clippy::large_enum_variant)]
enum RowView {
    Key,
    Note,
    Preview,
    Strip,
    /// A row of the key bindings page.
    Bind,
    /// The button that opens the page: its title, and the part of its summary that is in
    /// the danger colour.
    Nav(NavLines),
    /// The badges of a status row, one per option.
    Status(StatusView),
    Toggle(ToggleView),
    Slider(SliderView),
    Field(FieldView),
    Dropdown(DropdownView),
    Segmented(SegmentedView),
    /// A big button with its text inside.
    Action(ButtonView),
    /// The skin's rename, export and delete buttons side by side.
    SkinActions(SkinActionsView),
    Tile(LinkTileView),
    /// A row of the tablet page.
    Tablet(TabletView),
}

/// The lines of a nav row beside its summary (the row's label line).
struct NavLines {
    /// The icon on the button's square instead of its section's.
    icon: Option<icons::Icon>,
    title: Line,
    /// The part of the summary after the line break: in the danger colour.
    danger: Line,
}

/// The cells a number field's row takes under its box (0 for the other rows).
fn extra_cells(snapshot: &SettingsSnapshot, row: usize) -> u16 {
    match &snapshot.widgets[row] {
        RowWidget::Numbers(n) => n.extra_cells(snapshot.hotkey_hints),
        _ => 0,
    }
}

/// The depth of the pinned head's shadow and the scroll at which it reaches full opacity,
/// both in list cells.
const SHADOW_DEPTH_CELLS: f32 = 2.5;

const SHADOW_SCROLL_CELLS: f32 = 3.0;

/// How much of its brightness the icon of a section without results keeps.
const EMPTY_TAB_ALPHA: f32 = 0.35;

/// How opaque the strip of section icons is, over the panel.
const STRIP_OPACITY: f32 = 0.6;

/// The share of the accent square a section header's icon fills.
const ICON_SHARE: f32 = 0.6;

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
    search: EditLineView,
    search_seen: SearchQuery,
    /// The results counter's text and the number it shows; the clear button's mark.
    counter: Line,
    counter_seen: u16,
    results_texts: Vec<String>,
    clear_mark: Line,
    /// The key hints under the search box: three keys and three texts.
    hint_keys: Vec<Line>,
    hint_texts: Vec<Line>,
    /// The rename field that takes a dropdown box's place, and its key hints.
    rename_field: TextFieldView,
    rename_keys: Vec<Line>,
    rename_texts: Vec<Line>,
    /// The error text the field's line was made from.
    rename_error: Option<Arc<str>>,
    /// The numbers on the strip's icons: 1 to 99, then "99+".
    count_lines: Vec<Line>,
    /// Per group: "Section › Group", the title of its card in a search's results.
    path_lines: Vec<Line>,
    /// Per row: where the search's words are in the name and the hint lines (byte ranges).
    marks: Vec<RowMarks>,
    marks_seen: SearchQuery,
    /// Where the sprite strip was drawn by the last [`Self::push`].
    strip: Option<StripPlacement>,
    toolbar_editor: crate::toolbar::EditorView,
    /// Per row of the key bindings page: the text of its conflict, laid out; and the texts
    /// of the snapshot they were made from.
    conflict_lines: Vec<Line>,
    /// Complete binding names in the confirmation card, independent of the narrow rows.
    dialog_targets: Vec<Line>,
    dialog_key: Line,
    dialog_key_seen: Option<(KeyValue, u32, u32)>,
    conflicts_seen: Arc<[Box<str>]>,
    /// Per row: the whole text of its hint lines.
    hint_full: Vec<Vec<String>>,
    /// The typing feedback of the search text (ADR-0167).
    search_type: crate::typing::TypeFeedback,
    /// The scrollbar's fades.
    bar_look: ScrollbarLook,
    /// Per tab: how lit its icon is, and how much of its accent bar shows (ADR-0173).
    tab_lit: [Towards; MAX_SECTIONS],
    tab_bar: [Towards; MAX_SECTIONS],
    /// Per section: how much of its result count shows (pop in, fade out), the count last
    /// shown (kept while it fades out) and when it last changed.
    badge_show: [Towards; MAX_SECTIONS],
    badge_count: [u16; MAX_SECTIONS],
    badge_bump_ns: [u64; MAX_SECTIONS],
    tabs_ready: bool,
    indicator: Indicator,
    /// How much of the focused or pointed row's band shows, and how much of it has the
    /// keys' look rather than the pointer's.
    band_fade: Towards,
    band_keys: Towards,
    /// Whether a frame has drawn the indicator yet.
    indicator_drawn: bool,
    /// When the panel was last drawn, and when its list last began to rise into place.
    last_push_ns: Option<u64>,
    wave_start_ns: u64,
    /// Per row: whether it was hidden the frame before, and when it last came into a
    /// search's results (`u64::MAX`: not lately), for the fade-in of new results.
    seen_hidden: [bool; MAX_ROWS],
    row_in_ns: [u64; MAX_ROWS],
    seen_searching: bool,
    /// The list rises into place as the panel opens (off for tests of the rest).
    wave_on: bool,
    /// Per row: how much of its "changed" dot shows.
    dots: Vec<Towards>,
    /// How much of the reset button shows, and the row it was last shown on.
    reset_fade: Towards,
    /// The help popup's fade, and the row it was last shown for (it fades out there).
    help_fade: Towards,
    help_last: Option<(usize, Rect, f32)>,
    reset_last: Option<usize>,
    /// Per row: the value it showed (`u64::MAX` before it is first drawn) and when a restart
    /// badge's flash began (`u64::MAX`: none).
    flash: Vec<(u64, u64)>,
    /// The strip's accent marker, in the strip's own space, sliding to the section's icon.
    tab_marker: Indicator,
    /// The snapshot of the frame before and the one a page transition fades out.
    prev: Box<SettingsSnapshot>,
    ghost: Option<Box<SettingsSnapshot>>,
    last_page: bool,
    /// The start of a page transition and its direction: 1 to the page, -1 back.
    page_move: Option<(u64, f32)>,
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
    pin_headings: Vec<Line>,
    pin_rows: Vec<(Line, Option<(f32, f32)>)>,
    pin_names: Vec<(usize, Line)>,
    pin_values: Vec<(Line, Option<(f32, f32)>)>,
    /// Per row: its section, its position in it and whether it needs a restart.
    meta: Vec<(usize, usize, bool)>,
    /// How many plates a page row's line holds, counted at its name's row: 2 for the first
    /// of a primary and alternative pair, 1 otherwise.
    plate_count: Vec<u8>,
    views: Vec<RowView>,
    /// Per row: the lines of its hint, empty without one.
    hints: Vec<Vec<Line>>,
    /// The width each row's name is cut to with an ellipsis (ADR-0210), pixels.
    label_room: Vec<f32>,
    value: Option<ValueButton>,
    keys: KeyLines,
    /// [`Self::keys`] at [`KEY_SHRINK`] of the size.
    keys_small: KeyLines,
    /// The rows whose names can change, with their static labels.
    dynamic: Vec<(usize, Box<str>)>,
    /// The generation of the dynamic labels laid out.
    dynamic_seen: u64,
    /// Per row: how far an accordion's or the unsaved bar's animation holds it off its
    /// place, pixels.
    shift: Vec<f32>,
    /// The texts of the stable interface's panel (ADR-0320), laid out in that style only.
    stable: stable::StableLines,
}

impl std::fmt::Debug for SettingsView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsView")
            .field("placeholder", &self.placeholder.text)
            .finish_non_exhaustive()
    }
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
        let theme = theme.settings();
        let rows = &rows[..rows.len().min(MAX_ROWS)];
        // The same placement as the screen's, which owns the rule.
        let screen = SettingsScreen::new(rows, labels.sections.len());
        let meta = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| (screen.section_of(i), screen.slot(i), spec.restart_required))
            .collect();
        let plate_count = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let pair = matches!(spec.kind, RowKind::Bind { alt: false, .. })
                    && matches!(
                        rows.get(i + 1).map(|next| &next.kind),
                        Some(RowKind::Bind { alt: true, .. })
                    );
                if pair { 2 } else { 1 }
            })
            .collect();
        let views: Vec<RowView> = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let row = labels.rows.get(i).cloned().unwrap_or_default();
                match spec.kind {
                    RowKind::Key { .. } => RowView::Key,
                    RowKind::Button | RowKind::Primary | RowKind::Hold => {
                        let text = if row.button.is_empty() {
                            &row.label
                        } else {
                            &row.button
                        };
                        let view = ButtonView::new(Arc::clone(&registry), theme, text, row.icon);
                        let view = if row.centred {
                            view.centred(row.external)
                        } else {
                            view.left_aligned(row.external)
                        };
                        // A button that shows a value, such as a folder path.
                        RowView::Action(if row.shows_value {
                            view.with_tail_cut(VALUE_CAPACITY)
                        } else if matches!(spec.kind, RowKind::Hold) {
                            view.with_wrap()
                        } else {
                            view
                        })
                    }
                    RowKind::SkinActions => RowView::SkinActions(SkinActionsView::new(
                        Arc::clone(&registry),
                        theme,
                        &row,
                    )),
                    RowKind::Tile => RowView::Tile(LinkTileView::new(
                        Arc::clone(&registry),
                        theme,
                        row.icon.unwrap_or(ButtonIcon::Char('\u{2022}')),
                        &row.label,
                        &row.subtitle,
                    )),
                    RowKind::Note => RowView::Note,
                    RowKind::Device { buttons } => RowView::Tablet(TabletView::new(
                        TabletKind::Device,
                        DEVICE_CELLS,
                        buttons,
                        theme,
                        &row,
                    )),
                    RowKind::Unsaved => RowView::Tablet(TabletView::new(
                        TabletKind::Unsaved,
                        UNSAVED_CELLS,
                        2,
                        theme,
                        &row,
                    )),
                    RowKind::MiniButtons { count, .. } => RowView::Tablet(TabletView::new(
                        TabletKind::Mini,
                        MINI_CELLS,
                        count.clamp(1, 2),
                        theme,
                        &row,
                    )),
                    RowKind::Area => RowView::Tablet(TabletView::new(
                        TabletKind::Area,
                        AREA_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::Numbers { count, .. } => {
                        let count = count.clamp(1, 6);
                        RowView::Tablet(TabletView::new(
                            TabletKind::Numbers,
                            super::tablet::number_cells(count),
                            count,
                            theme,
                            &row,
                        ))
                    }
                    RowKind::Filter { .. } | RowKind::Sound { .. } => {
                        let mut view =
                            TabletView::new(TabletKind::Filter, FILTER_CELLS, 0, theme, &row);
                        view.play = matches!(spec.kind, RowKind::Sound { .. });
                        RowView::Tablet(view)
                    }
                    RowKind::Chip { .. } => RowView::Tablet(TabletView::new(
                        TabletKind::Chip,
                        CHIP_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::ChipAdd => RowView::Tablet(TabletView::new(
                        TabletKind::ChipAdd,
                        CHIP_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::Steps => RowView::Tablet(TabletView::new(
                        TabletKind::Steps,
                        STEPS_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::Hero => RowView::Tablet(TabletView::new(
                        TabletKind::Hero,
                        HERO_CELLS,
                        0,
                        theme,
                        &row,
                    )),
                    RowKind::NavTo { .. } => RowView::Nav(NavLines {
                        icon: match row.icon {
                            Some(ButtonIcon::Msdf(i)) => Some(i),
                            _ => None,
                        },
                        title: Line::new(&row.label),
                        danger: {
                            let mut line = Line::new("");
                            line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                            line
                        },
                    }),
                    RowKind::Preview => RowView::Preview,
                    RowKind::Strip => RowView::Strip,
                    RowKind::Bind { .. } => RowView::Bind,
                    RowKind::Nav => RowView::Nav(NavLines {
                        icon: match row.icon {
                            Some(ButtonIcon::Msdf(i)) => Some(i),
                            _ => None,
                        },
                        title: Line::new(&row.label),
                        danger: {
                            let mut line = Line::new("");
                            line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                            line
                        },
                    }),
                    RowKind::Status { tones, .. } => RowView::Status(StatusView::new(
                        tones
                            .iter()
                            .zip(&row.options)
                            .map(|(kind, text)| {
                                BadgeView::new(Arc::clone(&registry), theme, *kind, text)
                            })
                            .collect(),
                    )),
                    RowKind::Toggle { .. } => RowView::Toggle(ToggleView::new(theme)),
                    RowKind::Field { .. } => RowView::Field(FieldView::new(
                        Arc::clone(&registry),
                        &theme,
                        &row.unit,
                        &row.field,
                    )),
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
                    // A value that does not fit wraps to a second line (ADR-0210).
                    RowKind::Dropdown { .. } => RowView::Dropdown({
                        let view = DropdownView::new(Arc::clone(&registry), theme, &row.options)
                            .with_lines(MAX_WRAP_LINES)
                            .with_notes(Arc::clone(&registry), &row.notes);
                        match &row.picker {
                            Some(picker) => view.with_picker(Arc::clone(&registry), picker),
                            None => view,
                        }
                    }),
                    RowKind::Segmented { .. } => RowView::Segmented(SegmentedView::new(
                        Arc::clone(&registry),
                        theme,
                        &row.options,
                    )),
                    RowKind::SegmentedBare { .. } => RowView::Segmented(
                        SegmentedView::new(Arc::clone(&registry), theme, &row.options).bare(),
                    ),
                }
            })
            .collect();
        let value = rows
            .iter()
            .enumerate()
            .zip(&labels.rows)
            .find(|(_, row)| row.shows_value)
            .map(|((row, _), _)| ValueButton {
                row,
                fallback: labels.rows[row].button.clone(),
                seen: String::with_capacity(VALUE_CAPACITY + ELLIPSIS.len_utf8()),
            });
        let help = rows
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let hint = labels.rows.get(i).map_or("", |r| r.hint.as_str());
                let inline = matches!(
                    spec.kind,
                    RowKind::Toggle { .. }
                        | RowKind::Bind { .. }
                        | RowKind::Nav
                        | RowKind::NavTo { .. }
                        | RowKind::SkinActions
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
            pin_rows: (0..rows.len())
                .map(|i| {
                    (
                        Line::new(labels.rows.get(i).map_or("", |row| &row.label)),
                        None,
                    )
                })
                .collect(),
            pin_headings: (0..rows.len())
                .map(|i| Line::new(labels.rows.get(i).map_or("", |row| &row.label)))
                .collect(),
            pin_values: (0..rows.len())
                .map(|i| {
                    let mut line = Line::new("");
                    if let Some(row) = labels.rows.get(i) {
                        line.text
                            .reserve(row.options.iter().map(String::len).max().unwrap_or(32));
                    }
                    (line, None)
                })
                .collect(),
            pin_names: labels
                .toolbar_pin_names
                .iter()
                .map(|(row, text)| (*row, Line::new(text)))
                .collect(),
            popup_labels: (0..rows.len())
                .map(|i| Line::new(labels.rows.get(i).map_or("", |r| &r.label)))
                .collect(),
            value,
            type_setter: Typesetter::new(Arc::clone(&registry), theme.font_weight),
            frame: Frame { width, height },
            layout: SettingsLayout::new(width, height, &theme),
            placeholder: Line::new(&labels.search_placeholder),
            stable: stable::StableLines::new(labels, rows.len()),
            no_results: Line::new(&labels.no_results),
            search: EditLineView::new(),
            search_seen: SearchQuery::default(),
            counter: {
                let mut line = Line::new("");
                line.text.reserve(RESULTS_CAPACITY);
                line
            },
            counter_seen: u16::MAX,
            results_texts: labels.results.clone(),
            clear_mark: Line::new("\u{d7}"),
            rename_field: TextFieldView::new(Arc::clone(&registry), theme, "", None),
            rename_keys: labels
                .rename_hints
                .iter()
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            rename_texts: labels
                .rename_hints
                .iter()
                .skip(1)
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            rename_error: None,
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
            toolbar_editor: crate::toolbar::EditorView::new(&labels.toolbar_icon_hint),
            conflict_lines: Vec::new(),
            dialog_targets: rows
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    if matches!(views.get(i), Some(RowView::Bind | RowView::Key)) {
                        let source = row_text(rows, labels, i);
                        let mut line = Line::with_capacity(source.len(), source.len().max(1));
                        line.text.push_str(source);
                        line
                    } else {
                        Line::new("")
                    }
                })
                .collect(),
            dialog_key: Line::with_capacity(
                labels
                    .keys
                    .keys
                    .iter()
                    .chain(&labels.keys.mouse)
                    .map(String::len)
                    .max()
                    .unwrap_or(0)
                    .max(labels.keys.empty.len())
                    + labels.keys.mods.iter().map(String::len).sum::<usize>(),
                8,
            ),
            dialog_key_seen: None,
            conflicts_seen: Arc::from([]),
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
            badge_show: [Towards::default(); MAX_SECTIONS],
            badge_count: [0; MAX_SECTIONS],
            badge_bump_ns: [u64::MAX; MAX_SECTIONS],
            tabs_ready: false,
            indicator: Indicator::default(),
            band_fade: Towards::default(),
            last_push_ns: None,
            wave_start_ns: 0,
            seen_hidden: [true; MAX_ROWS],
            row_in_ns: [u64::MAX; MAX_ROWS],
            seen_searching: false,
            wave_on: true,
            dots: vec![Towards::default(); rows.len()],
            reset_fade: Towards::default(),
            help_fade: Towards::default(),
            help_last: None,
            reset_last: None,
            flash: vec![(u64::MAX, u64::MAX); rows.len()],
            tab_marker: Indicator::default(),
            prev: Box::new(screen.snapshot()),
            ghost: Some(Box::new(screen.snapshot())),
            last_page: false,
            page_move: None,
            band_keys: Towards::default(),
            indicator_drawn: false,
            tabs: labels.sections.iter().map(|s| Line::new(s)).collect(),
            headers: labels.sections.iter().map(|s| Line::new(s)).collect(),
            labels: (0..rows.len())
                .map(|i| {
                    let mut line = Line::new(row_text(rows, labels, i));
                    // Room for the ellipsis a cut name ends with.
                    line.text.reserve(ELLIPSIS.len_utf8());
                    if is_dynamic(rows, labels, i) {
                        line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                    }
                    line
                })
                .collect(),
            label_texts: (0..rows.len())
                .map(|i| {
                    let mut text = String::new();
                    if is_dynamic(rows, labels, i) {
                        text.reserve(DYNAMIC_LABEL_CAPACITY);
                    }
                    text.push_str(row_text(rows, labels, i));
                    text
                })
                .collect(),
            dynamic: (0..rows.len())
                .filter(|i| is_dynamic(rows, labels, *i))
                .map(|i| (i, row_text(rows, labels, i).into()))
                .collect(),
            dynamic_seen: 0,
            keys: KeyLines::new(&labels.keys),
            keys_small: KeyLines::new(&labels.keys),
            meta,
            plate_count,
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
            shift: vec![0.0; rows.len()],
            theme,
        };
        view.conflict_lines = (0..rows.len())
            .map(|i| {
                let mut line = Line::new("");
                if matches!(view.views[i], RowView::Bind) {
                    line.text.reserve(DYNAMIC_LABEL_CAPACITY);
                }
                line
            })
            .collect();
        view.lay_out();
        view.warm_dialog_key();
        view.warm_dynamic();
        view.warm_conflicts();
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
        let panel = super::panel::width_in(width, height, &self.theme);
        self.lay_out_for(panel, height);
    }

    /// Keeps the active list and pointer animations when the worker replaces the layout.
    pub fn carry_motion(&mut self, old: &mut Self) {
        self.last_push_ns = old.last_push_ns;
        self.wave_start_ns = old.wave_start_ns;
        self.last_page = old.last_page;
        self.page_move = old.page_move;
        self.tabs_ready = old.tabs_ready;
        self.tab_lit = old.tab_lit;
        self.tab_bar = old.tab_bar;
        self.tab_marker = old.tab_marker;
        self.badge_show = old.badge_show;
        self.badge_count = old.badge_count;
        self.badge_bump_ns = old.badge_bump_ns;
        self.indicator = old.indicator;
        self.indicator_drawn = old.indicator_drawn;
        self.band_fade = old.band_fade;
        self.band_keys = old.band_keys;
        self.seen_hidden = old.seen_hidden;
        self.row_in_ns = old.row_in_ns;
        self.seen_searching = old.seen_searching;
        self.bar_look = old.bar_look;
        self.reset_fade = old.reset_fade;
        self.reset_last = old.reset_last;
        // The rows are the same ones: the views are made for the same screen.
        for (dot, old) in self.dots.iter_mut().zip(&old.dots) {
            *dot = *old;
        }
        for (flash, old) in self.flash.iter_mut().zip(&old.flash) {
            *flash = *old;
        }
        for (view, old) in self.views.iter_mut().zip(&old.views) {
            match (view, old) {
                (RowView::Action(view), RowView::Action(old)) => view.carry_motion(old),
                (RowView::Status(view), RowView::Status(old)) => {
                    view.shown = old.shown;
                    view.before = old.before;
                    view.since_ns = old.since_ns;
                }
                (RowView::Slider(view), RowView::Slider(old)) => view.carry_motion(old),
                _ => {}
            }
        }
        self.toolbar_editor.carry_motion(&old.toolbar_editor);
        std::mem::swap(&mut self.prev, &mut old.prev);
        std::mem::swap(&mut self.ghost, &mut old.ghost);
    }

    /// Draws the list at once, as it is after the panel's opening motion.
    pub fn disable_wave(&mut self) {
        self.wave_on = false;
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

    /// Takes another interface scale (ADR-0230); the next `push` lays the texts out again,
    /// as after a resize. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.frame = Frame::STALE;
        }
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
            &self.search.line,
            &self.title,
            &self.subtitle,
        ]
        .into_iter()
        .chain(&self.tabs)
        .chain(&self.headers)
        .chain(&self.group_lines)
        .chain(&self.labels)
        .chain(self.keys.all())
        .chain(&self.conflict_lines)
        .chain(&self.dialog_targets)
        .chain(self.hints.iter().flatten())
        .chain(&self.rename_keys)
        .chain(&self.rename_texts)
        .chain(self.stable_lines())
        .flat_map(|line| line.layout.glyphs())
        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
        .count();
        own + self.badge.request_glyphs(glyphs)
            + self.rename_field.request_glyphs(glyphs)
            + self
                .help
                .iter()
                .flatten()
                .map(|tip| tip.request_glyphs(glyphs))
                .sum::<usize>()
            + self.toolbar_editor.pending(glyphs)
            + self
                .pin_headings
                .iter()
                .chain(self.pin_names.iter().map(|(_, line)| line))
                .chain(self.pin_rows.iter().map(|(line, _)| line))
                .flat_map(|line| line.layout.glyphs())
                .filter(|glyph| matches!(glyphs.glyph(GlyphKey::of(glyph)), Glyph::Pending))
                .count()
            + self
                .views
                .iter()
                .map(|view| match view {
                    RowView::Toggle(_)
                    | RowView::Key
                    | RowView::Bind
                    | RowView::Note
                    | RowView::Preview
                    | RowView::Strip => 0,
                    RowView::Nav(nav) => [&nav.title, &nav.danger]
                        .into_iter()
                        .flat_map(|line| line.layout.glyphs())
                        .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
                        .count(),
                    RowView::Status(status) => {
                        status.badges.iter().map(|b| b.request_glyphs(glyphs)).sum()
                    }
                    RowView::Segmented(v) => v.request_glyphs(glyphs),
                    RowView::Action(v) => v.request_glyphs(glyphs),
                    RowView::SkinActions(v) => v.request_glyphs(glyphs),
                    RowView::Tile(v) => v.request_glyphs(glyphs),
                    RowView::Tablet(v) => v.pending(glyphs),
                    RowView::Slider(v) => v.request_glyphs(glyphs),
                    RowView::Field(v) => v.request_glyphs(glyphs),
                    RowView::Dropdown(v) => v.request_glyphs(glyphs),
                })
                .sum::<usize>()
    }

    /// Writes the screen at `pose` on a `width` × `height` window: rectangles into `shapes`
    /// (tinting `white`, an opaque white image) and texts into `text` (drawn with the MSDF
    /// shader). Allocation-free once warm and once the batches have room.
    ///
    /// Returns where the list's quads start and end in `shapes` and `text` ([`PanelLayers`]):
    /// the caller draws the list as a layer clipped to its viewport, and what lies over it
    /// (the scrollbar, an open list, the tooltips) as a layer of its own, over the rows' texts.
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
    ) -> PanelLayers {
        self.push_with_strip(
            shapes,
            text,
            glyphs,
            width,
            height,
            snapshot,
            pose,
            white,
            now_ns,
            &mut |_, _| {},
        )
    }
}
