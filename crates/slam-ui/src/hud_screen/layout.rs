//! The texts and the geometry of the screen. Card heights depend on wrapped texts, so both
//! sides measure with [`HudMeasure`] and build the same [`ScreenLayout`]: the update side to
//! hit test, the view to draw. Pixels of the 1920x1080 mockup at [`mockup_scale`].

use std::sync::Arc;

use slam_text::FontRegistry;

use super::{Badge, Button, DROP_ROWS, LayoutRow, THUMB_TEXTURES};
use crate::i18n::{FluentArgs, Localizer};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::results::board::{mockup_scale, text};
use crate::theme::Theme;

/// Counts of own layouts with their own plural form; above that the last hundred repeats.
const COUNTS: usize = 200;

const MARGIN: f32 = 40.0;
const COLUMN_GAP: f32 = 16.0;
const HEADER_TOP: f32 = 20.0;
const BUTTON_H: f32 = 42.0;
const BUTTON_PAD: f32 = 14.0;
const BUTTON_ICON: f32 = 16.0;
const BUTTON_ICON_GAP: f32 = 8.0;
const BUTTON_GAP: f32 = 12.0;
const BOTTOM: f32 = 74.0;
const HINT_UP: f32 = 36.0;
const SECTION_H: f32 = 38.0;
pub(super) const CARD_PAD: f32 = 10.0;
pub(super) const THUMB: [f32; 2] = [208.0, 117.0];
const THUMB_GAP: f32 = 14.0;
const CARD_MARGIN: f32 = 12.0;
const CARD_GAP: f32 = 10.0;
pub(super) const ICON_BOX: f32 = 34.0;
const ICON_GAP: f32 = 8.0;
pub(super) const NOTE_GAP: f32 = 3.0;
pub(super) const PILL_TOP: f32 = 8.0;
pub(super) const PILL_GAP: f32 = 5.0;
pub(super) const PILL_PAD: f32 = 9.0;
pub(super) const PILL_ICON: f32 = 13.0;
pub(super) const PILL_ICON_GAP: f32 = 6.0;
const CAPTION_H: f32 = 44.0;
const STRIP_H: f32 = 68.0;
const STRIP_PAD: f32 = 14.0;
const SKIN_W: f32 = 300.0;
const SKIN_W_MIN: f32 = 180.0;
const NOTE_BESIDE_MIN: f32 = 200.0;
const DROP_W: f32 = 420.0;
const DROP_ROW: f32 = 48.0;
const DROP_PAD: f32 = 6.0;

/// The texts of the screen, localised; the application builds them again when the language
/// changes ([`HudScreenLabels::from_localizer`]).
#[derive(Clone, Debug, Default)]
pub struct HudScreenLabels {
    pub title: String,
    pub new: String,
    pub import: String,
    pub export: String,
    pub duplicate: String,
    pub edit: String,
    pub activate: String,
    pub active: String,
    pub section_skin: String,
    pub section_own: String,
    /// "n layouts", by n.
    pub counts: Vec<String>,
    pub empty: String,
    /// In [`Badge`] order.
    pub badges: [String; 3],
    pub preview: String,
    pub no_map: String,
    pub show_with_skin: String,
    /// The skin's row, the stable row, an own row.
    pub notes: [String; 3],
    /// The title, the picture's caption and the built-in rows' note of the results layouts
    /// (ADR-0301).
    pub results_title: String,
    pub results_preview: String,
    pub results_note: String,
    pub results_section: String,
    pub name_taken: String,
    pub name_empty: String,
    pub failed: String,
    /// Arrows, Enter, E, Esc.
    pub keys: [String; 4],
    pub hints: [String; 4],
}

impl HudScreenLabels {
    /// Resolves every key of the screen. Allocates: not for the hot path.
    pub fn from_localizer(loc: &Localizer) -> HudScreenLabels {
        let t = |key: &str| loc.format(key, None).into_owned();
        let counts = (0..COUNTS)
            .map(|n| {
                let mut args = FluentArgs::new();
                args.set("count", n);
                loc.format("hud-layouts-count", Some(&args)).into_owned()
            })
            .collect();
        HudScreenLabels {
            title: t("hud-layouts-title"),
            new: t("hud-layouts-new"),
            import: t("hud-layouts-import"),
            export: t("hud-layouts-export"),
            duplicate: t("hud-layouts-duplicate"),
            edit: t("hud-layouts-edit"),
            activate: t("hud-layouts-activate"),
            active: t("hud-layouts-active").to_uppercase(),
            section_skin: t("hud-layouts-section-skin"),
            section_own: t("hud-layouts-section-own"),
            counts,
            empty: t("hud-layouts-empty"),
            badges: [
                t("hud-layouts-badge-follows-skin"),
                t("hud-layouts-badge-independent"),
                t("hud-layouts-badge-skin-sprites"),
            ],
            preview: t("hud-layouts-preview-autoplay"),
            no_map: t("hud-layouts-preview-none"),
            show_with_skin: t("hud-layouts-show-with-skin"),
            notes: [
                t("hud-layouts-note-skin"),
                t("hud-layouts-note-stable"),
                t("hud-layouts-note-own"),
            ],
            results_title: t("results-layouts-title"),
            results_preview: t("results-layouts-preview"),
            results_note: t("results-layouts-note-builtin"),
            results_section: t("results-layouts-section-builtin"),
            name_taken: t("hud-layouts-name-taken"),
            name_empty: t("hud-layouts-name-empty"),
            failed: t("hud-layouts-failed"),
            keys: [
                t("hud-layouts-key-arrows"),
                t("hud-layouts-key-enter"),
                t("hud-layouts-key-edit"),
                t("hud-layouts-key-esc"),
            ],
            hints: [
                t("hud-layouts-hint-select"),
                t("hud-layouts-hint-activate"),
                t("hud-layouts-hint-edit"),
                t("hud-layouts-hint-back"),
            ],
        }
    }
}

/// One row's texts.
pub(super) struct RowLines {
    pub name: Line,
    pub note: Line,
    pub caption: Line,
}

/// The screen's texts, laid out.
#[derive(Default)]
pub(super) struct Texts {
    pub title: Option<Line>,
    /// In [`Button::HEADER`] order, then "Edit a copy".
    pub buttons: Vec<Line>,
    pub sections: Vec<Line>,
    pub count: Option<Line>,
    pub empty: Option<Line>,
    pub rows: Vec<RowLines>,
    /// "Active" and the three badges, for a built-in's column and for an own one's.
    pub pills: Vec<Line>,
    pub preview: Option<Line>,
    pub no_map: Option<Line>,
    pub skin_label: Option<Line>,
    pub activate: Option<Line>,
    pub notes: Vec<Line>,
    /// Name taken, name empty, failed: in the header.
    pub messages: Vec<Line>,
    /// Name taken and name empty, in a card.
    pub card_messages: Vec<Line>,
    pub keys: Vec<Line>,
    pub hints: Vec<Line>,
}

impl Texts {
    pub(super) fn all(&self) -> impl Iterator<Item = &Line> {
        self.title
            .iter()
            .chain(&self.buttons)
            .chain(&self.sections)
            .chain(&self.count)
            .chain(&self.empty)
            .chain(
                self.rows
                    .iter()
                    .flat_map(|r| [&r.name, &r.note, &r.caption]),
            )
            .chain(&self.pills)
            .chain(&self.preview)
            .chain(&self.no_map)
            .chain(&self.skin_label)
            .chain(&self.activate)
            .chain(&self.notes)
            .chain(&self.messages)
            .chain(&self.card_messages)
            .chain(&self.keys)
            .chain(&self.hints)
    }

    /// The pill of kind `kind` (0 is "Active", then [`Badge`] order) in a column.
    pub(super) fn pill(&self, kind: usize, own: bool) -> &Line {
        &self.pills[kind + if own { 4 } else { 0 }]
    }
}

/// Lays the screen's texts out: keep one on each side, a new one when the language changes.
pub struct HudMeasure {
    pub(super) typesetter: Typesetter,
    pub(super) labels: HudScreenLabels,
    pub(super) texts: Texts,
}

impl std::fmt::Debug for HudMeasure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HudMeasure").finish_non_exhaustive()
    }
}

pub(super) fn face(size: f32, weight: u16) -> Face {
    Face {
        size,
        weight,
        width: slam_text::NORMAL_WIDTH,
    }
}

fn single(ts: &mut Typesetter, text: &str, face: Face) -> Line {
    let mut line = Line::new(text);
    ts.lay_out_face(&mut line, face);
    line
}

fn wrapped(ts: &mut Typesetter, text: &str, face: Face, width: f32) -> Line {
    let mut line = Line::new(text);
    ts.lay_out_wrapped(&mut line, face, width);
    line
}

impl HudMeasure {
    pub fn new(registry: Arc<FontRegistry>, theme: &Theme, labels: &HudScreenLabels) -> HudMeasure {
        HudMeasure {
            typesetter: Typesetter::new(registry, theme.font_weight),
            labels: labels.clone(),
            texts: Texts::default(),
        }
    }
}

/// Where a card is, in the list's own coordinates from its top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CardGeometry {
    pub y: f32,
    pub height: f32,
    pub own: bool,
}

/// The open skins' list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DropList {
    pub area: Rect,
    pub row_height: f32,
    pub pad: f32,
    pub visible: usize,
}

impl DropList {
    pub(crate) fn max_scroll(&self, count: usize) -> f32 {
        count.saturating_sub(self.visible) as f32 * self.row_height
    }

    pub(crate) fn row_at(&self, x: f32, y: f32, scroll: f32) -> Option<usize> {
        if !self.area.contains(x, y) {
            return None;
        }
        let at = y - self.area.y - self.pad;
        if at < 0.0 || at >= self.visible as f32 * self.row_height {
            return None;
        }
        Some(((at + scroll) / self.row_height) as usize)
    }

    /// The scroll that shows row `row`, starting from `scroll`.
    pub(crate) fn reveal(&self, row: usize, scroll: f32) -> f32 {
        let top = row as f32 * self.row_height;
        let room = self.visible as f32 * self.row_height;
        scroll.min(top).max(top + self.row_height - room).max(0.0)
    }
}

/// Where everything goes. Build it again after new rows, a resize, another theme, interface
/// scale or language.
#[derive(Clone, Debug)]
pub struct ScreenLayout {
    pub(super) theme: Theme,
    /// Pixels per mockup pixel.
    pub(super) s: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    /// One wheel line of the list.
    pub(super) line_step: f32,
    /// The title's left and middle.
    pub(super) title: [f32; 2],
    /// In [`Button::HEADER`] order.
    pub(super) buttons: [Rect; 5],
    /// The message's right end and middle.
    pub(super) message: [f32; 2],
    /// The left panel, which is also the list's viewport.
    pub(super) list: Rect,
    pub(super) content_height: f32,
    pub(super) section_room: f32,
    /// The sections' headers, in content coordinates.
    pub(super) sections: [f32; 2],
    /// The hint of an empty "Own" section, in content coordinates.
    pub(super) empty_y: Option<f32>,
    pub(super) cards: Vec<CardGeometry>,
    order: Vec<usize>,
    pub(super) own_count: usize,
    pub(super) right: Rect,
    pub(super) picture: Rect,
    pub(super) strip: Rect,
    pub(super) skin_label: [f32; 2],
    pub(super) skin: Rect,
    pub(super) activate: Rect,
    /// The footnote's right end and middle.
    pub(super) note: [f32; 2],
    /// The hint line's left and middle.
    pub(super) hint: [f32; 2],
}

/// The size of a row's thumbnail: the window in miniature, inside the card's box.
pub fn thumb_size(width: f32, height: f32, theme: &Theme) -> [f32; 2] {
    let s = mockup_scale(width, height, theme);
    fit([THUMB[0] * s, THUMB[1] * s], width / height.max(1.0))
}

/// The largest size of `aspect` inside `room`.
fn fit(room: [f32; 2], aspect: f32) -> [f32; 2] {
    let w = room[0].min(room[1] * aspect);
    [w, w / aspect.max(1e-3)]
}

impl ScreenLayout {
    /// Measures the texts into `measure` and places everything. Allocates.
    pub fn new(
        width: f32,
        height: f32,
        theme: &Theme,
        measure: &mut HudMeasure,
        rows: &[LayoutRow],
        results: bool,
    ) -> ScreenLayout {
        let s = mockup_scale(width, height, theme);
        let band = theme.toolbar_extent() * theme.scale(height);
        let x0 = MARGIN * s;
        let x1 = width - MARGIN * s;
        let inner = (x1 - x0).max(0.0);
        let HudMeasure {
            typesetter: ts,
            labels: l,
            texts,
        } = measure;
        let regular = theme.font_weight;

        // The header: the buttons beside the title, or under it.
        let title = if results { &l.results_title } else { &l.title };
        texts.title = Some(single(ts, title, face(30.0 * s, 700)));
        texts.buttons = [&l.new, &l.import, &l.export, &l.duplicate, &l.edit]
            .into_iter()
            .map(|t| single(ts, t, face(text(14.5) * s, 600)))
            .collect();
        let fixed = (2.0 * BUTTON_PAD + BUTTON_ICON + BUTTON_ICON_GAP) * s;
        let widths: [f32; 5] = std::array::from_fn(|i| texts.buttons[i].layout.width() + fixed);
        let gap = BUTTON_GAP * s;
        let total: f32 = widths.iter().sum::<f32>() + 4.0 * gap;
        let title_w = texts.title.as_ref().map_or(0.0, |t| t.layout.width());
        let top = band + HEADER_TOP * s;
        let button_h = BUTTON_H * s;
        let beside = title_w + 14.0 * s + gap + total <= inner;
        let mut buttons = [Rect::default(); 5];
        let mut y = if beside { top } else { top + button_h + gap };
        let mut first = 0;
        while first < 5 {
            // As many as fit on this line, pushed to the right.
            let mut end = first + 1;
            let mut used = widths[first];
            while end < 5 && used + gap + widths[end] <= inner {
                used += gap + widths[end];
                end += 1;
            }
            let mut x = x1 - used;
            for i in first..end {
                buttons[i] = Rect {
                    x,
                    y,
                    width: widths[i],
                    height: button_h,
                };
                x += widths[i] + gap;
            }
            first = end;
            y += button_h + gap;
        }
        let header_bottom = buttons[4].y + button_h;
        let title = [x0, top + button_h / 2.0];
        let content_top = header_bottom + 24.0 * s;
        let content_bottom = height - BOTTOM * s;
        let message = [x1, header_bottom + 12.0 * s];
        texts.messages = [&l.name_taken, &l.name_empty, &l.failed]
            .into_iter()
            .map(|t| single(ts, t, face(text(12.5) * s, 600)))
            .collect();

        // The columns: the mockup gives the left one 684 of 1840.
        let left = (inner * 0.3717)
            .max((560.0 * s).min(inner * 0.45))
            .min(760.0 * s);
        let right_x = x0 + left + COLUMN_GAP * s;
        let right_w = (x1 - right_x).max(0.0);

        // The cards.
        let card_w = left - 2.0 * CARD_MARGIN * s;
        let column = card_w - (2.0 * CARD_PAD + THUMB[0] + THUMB_GAP) * s;
        let own_column = column - (ICON_BOX + ICON_GAP) * s;
        let widths_of = [column.max(1.0), own_column.max(1.0)];
        let builtin = if results {
            &l.results_section
        } else {
            &l.section_skin
        };
        texts.sections = [builtin, &l.section_own]
            .into_iter()
            .map(|t| single(ts, &t.to_uppercase(), face(text(12.5) * s, 700)))
            .collect();
        texts.pills.clear();
        for col in widths_of {
            let labels = [&l.active, &l.badges[0], &l.badges[1], &l.badges[2]];
            for (kind, label) in labels.into_iter().enumerate() {
                let room = col - (2.0 * PILL_PAD + pill_icon_room(kind)) * s;
                texts
                    .pills
                    .push(wrapped(ts, label, face(text(12.0) * s, 700), room));
            }
        }
        texts.card_messages = [&l.name_taken, &l.name_empty]
            .into_iter()
            .map(|t| wrapped(ts, t, face(text(13.0) * s, 600), widths_of[1]))
            .collect();
        let caption = if results {
            &l.results_preview
        } else {
            &l.preview
        };
        let preview = single(ts, caption, face(text(12.5) * s, 600));
        let caption_room = right_w - (2.0 * 16.0 + 14.0) * s - preview.layout.width();
        texts.preview = Some(preview);
        texts.rows.clear();
        for row in rows {
            let col = widths_of[usize::from(!row.builtin)];
            texts.rows.push(RowLines {
                name: wrapped(ts, &row.name, face(text(16.5) * s, 700), col),
                note: wrapped(ts, &row.note, face(text(13.0) * s, regular), col),
                caption: wrapped(
                    ts,
                    &row.name.to_uppercase(),
                    face(text(12.5) * s, 700),
                    caption_room,
                ),
            });
        }
        let own_count = rows.iter().filter(|r| !r.builtin).count();
        let count = l
            .counts
            .get(own_count)
            .or_else(|| l.counts.get(COUNTS / 2 + own_count % (COUNTS / 2)))
            .map_or("", String::as_str);
        texts.count = Some(single(ts, count, face(text(12.5) * s, 600)));
        texts.empty = Some(wrapped(
            ts,
            &l.empty,
            face(text(13.0) * s, regular),
            card_w - 8.0 * s,
        ));

        let mut cards = vec![
            CardGeometry {
                y: 0.0,
                height: 0.0,
                own: false,
            };
            rows.len()
        ];
        let mut order = Vec::with_capacity(rows.len());
        let mut sections = [0.0; 2];
        let mut empty_y = None;
        let section_h = SECTION_H * s;
        let mut y = 0.0;
        for (section, builtin) in [true, false].into_iter().enumerate() {
            sections[section] = y;
            y += section_h;
            for (i, row) in rows.iter().enumerate() {
                if row.builtin != builtin {
                    continue;
                }
                let lines = &texts.rows[i];
                let own = !row.builtin;
                let mut note = lines.note.layout.height();
                if own {
                    for m in &texts.card_messages {
                        note = note.max(m.layout.height());
                    }
                }
                let pills = pill_block(texts, row.badge, own, widths_of[usize::from(own)], s);
                let block = lines.name.layout.height() + NOTE_GAP * s + note + PILL_TOP * s + pills;
                let h = (THUMB[1] * s).max(block) + 2.0 * CARD_PAD * s;
                cards[i] = CardGeometry { y, height: h, own };
                order.push(i);
                y += h + CARD_GAP * s;
            }
            if !builtin && own_count == 0 {
                empty_y = Some(y);
                y += texts.empty.as_ref().map_or(0.0, |e| e.layout.height()) + 16.0 * s;
            }
        }
        let content_height = y + 2.0 * s;
        let list = Rect {
            x: x0,
            y: content_top,
            width: left,
            height: content_height.min(content_bottom - content_top).max(0.0),
        };

        // The right panel: caption, picture, strip.
        let pad = STRIP_PAD * s;
        texts.skin_label = Some(wrapped(
            ts,
            &l.show_with_skin,
            face(text(14.5) * s, regular),
            240.0 * s,
        ));
        texts.activate = Some(single(ts, &l.activate, face(text(14.5) * s, 600)));
        let activate_w = texts.activate.as_ref().map_or(0.0, |t| t.layout.width()) + 28.0 * s;
        let inner_w = (right_w - 2.0 * pad).max(0.0);
        // The results layouts offer no skin to show them with: "Make active" starts the row.
        let (label_w, skin_w) = if results {
            (0.0, 0.0)
        } else {
            let label_w = texts.skin_label.as_ref().map_or(0.0, |t| t.layout.width());
            let skin_w = (inner_w - label_w - activate_w - 2.0 * pad)
                .min(SKIN_W * s)
                .max(SKIN_W_MIN * s);
            (label_w, skin_w)
        };
        let skin_x = right_x + pad + label_w + pad;
        let activate_x = if results {
            right_x + pad
        } else {
            skin_x + skin_w + pad
        };
        let beside_w = right_x + right_w - pad - (activate_x + activate_w + pad);
        let note_below = beside_w < NOTE_BESIDE_MIN * s;
        let note_w = if note_below { inner_w } else { beside_w };
        // The results layouts' built-ins are all edited in a copy.
        let notes = match results {
            true => [&l.results_note, &l.results_note, &l.notes[2]],
            false => [&l.notes[0], &l.notes[1], &l.notes[2]],
        };
        texts.notes = notes
            .iter()
            .map(|t| wrapped(ts, t, face(text(13.0) * s, regular), note_w))
            .collect();
        let note_h = texts
            .notes
            .iter()
            .fold(0.0, |h: f32, n| h.max(n.layout.height()));
        let strip_h = if note_below {
            STRIP_H * s + note_h + 10.0 * s
        } else {
            (STRIP_H * s).max(note_h + 16.0 * s)
        };
        let picture_top = content_top + CAPTION_H * s;
        let room_h = (content_bottom - picture_top - strip_h).max(0.0);
        let aspect = width / height.max(1.0);
        let [pw, ph] = fit([right_w, room_h], aspect);
        let picture = Rect {
            x: right_x + (right_w - pw) / 2.0,
            y: picture_top,
            width: pw,
            height: ph,
        };
        let picture = picture.whole_pixels();
        let strip = Rect {
            x: right_x,
            y: picture_top + ph,
            width: right_w,
            height: strip_h,
        };
        let right = Rect {
            x: right_x,
            y: content_top,
            width: right_w,
            height: strip.y + strip.height - content_top,
        };
        let row_centre = strip.y
            + if note_below {
                STRIP_H * s / 2.0
            } else {
                strip_h / 2.0
            };
        let control = |x: f32, w: f32| Rect {
            x,
            y: row_centre - BUTTON_H * s / 2.0,
            width: w,
            height: BUTTON_H * s,
        };
        let note_centre = if note_below {
            strip.y + STRIP_H * s + note_h / 2.0
        } else {
            row_centre
        };
        texts.no_map = Some(wrapped(
            ts,
            &l.no_map,
            face(text(15.0) * s, regular),
            (pw - 48.0 * s).max(1.0),
        ));
        texts.keys = l
            .keys
            .iter()
            .map(|t| single(ts, t, face(text(12.0) * s, 600)))
            .collect();
        texts.hints = l
            .hints
            .iter()
            .map(|t| single(ts, t, face(text(13.5) * s, regular)))
            .collect();

        ScreenLayout {
            theme: *theme,
            s,
            width,
            height,
            line_step: 48.0 * s,
            title,
            buttons,
            message,
            list,
            content_height,
            section_room: section_h,
            sections,
            empty_y,
            cards,
            order,
            own_count,
            right,
            picture,
            strip,
            skin_label: [right_x + pad, row_centre],
            skin: control(skin_x, skin_w),
            activate: control(activate_x, activate_w),
            note: [right_x + right_w - pad, note_centre],
            hint: [x0, height - HINT_UP * s],
        }
    }

    /// Where the big picture goes: the size to render [`super::PREVIEW_TEXTURE`] at. It
    /// does not depend on the rows or on the selection.
    pub fn picture_rect(&self) -> Rect {
        self.picture
    }

    /// The button that opens the skins' list.
    pub fn skin_button(&self) -> Rect {
        self.skin
    }

    /// The rows in the order shown.
    pub(crate) fn order(&self) -> &[usize] {
        &self.order
    }

    pub(crate) fn max_scroll(&self) -> f32 {
        (self.content_height - self.list.height).max(0.0)
    }

    /// The card of `row`, its `y` in content coordinates.
    pub(crate) fn card_content(&self, row: usize) -> Option<Rect> {
        self.cards.get(row).map(|c| Rect {
            x: self.list.x + CARD_MARGIN * self.s,
            y: c.y,
            width: self.list.width - 2.0 * CARD_MARGIN * self.s,
            height: c.height,
        })
    }

    /// The card of `row` in the window at `scroll`.
    pub(crate) fn card_rect(&self, row: usize, scroll: f32) -> Option<Rect> {
        self.card_content(row).map(|r| Rect {
            y: self.list.y + r.y - scroll,
            ..r
        })
    }

    /// The rename or delete square of a selected own card: one over the other at its right.
    pub(crate) fn card_icon(&self, card: &Rect, button: Button) -> Rect {
        let side = ICON_BOX * self.s;
        let gap = ICON_GAP * self.s;
        let top = card.y + card.height / 2.0 - side - gap / 2.0;
        Rect {
            x: card.x + card.width - CARD_PAD * self.s - side,
            y: if button == Button::Rename {
                top
            } else {
                top + side + gap
            },
            width: side,
            height: side,
        }
    }

    /// The skins' list under its button: down, as tall as the room allows.
    pub(crate) fn drop_list(&self, count: usize) -> DropList {
        let s = self.s;
        let row_height = DROP_ROW * s;
        let pad = DROP_PAD * s;
        let y = self.skin.y + self.skin.height + 6.0 * s;
        let room = self.height - y - 8.0 * s - 2.0 * pad;
        let visible = ((room / row_height) as usize)
            .min(DROP_ROWS)
            .min(count)
            .max(1);
        let width = (DROP_W * s).max(self.skin.width);
        DropList {
            area: Rect {
                x: self.skin.x.min(self.width - width - 8.0 * s),
                y,
                width,
                height: visible as f32 * row_height + 2.0 * pad,
            },
            row_height,
            pad,
            visible,
        }
    }
}

/// The room a pill's icon takes, mockup pixels: "Active" and "skin sprites" have none.
pub(super) fn pill_icon_room(kind: usize) -> f32 {
    if kind == 1 || kind == 2 {
        PILL_ICON + PILL_ICON_GAP
    } else {
        0.0
    }
}

pub(super) fn badge_kind(badge: Badge) -> usize {
    1 + Badge::ALL.iter().position(|b| *b == badge).unwrap_or(0)
}

/// A pill's size.
pub(super) fn pill_size(line: &Line, kind: usize, s: f32) -> [f32; 2] {
    [
        line.layout.width() + (2.0 * PILL_PAD + pill_icon_room(kind)) * s,
        line.layout.height() + 6.0 * s,
    ]
}

/// The height of a card's pills, with room for "Active" whether it shows or not.
fn pill_block(texts: &Texts, badge: Badge, own: bool, column: f32, s: f32) -> f32 {
    let kind = badge_kind(badge);
    let active = pill_size(texts.pill(0, own), 0, s);
    let other = pill_size(texts.pill(kind, own), kind, s);
    if active[0] + PILL_GAP * s + other[0] <= column {
        active[1].max(other[1])
    } else {
        active[1] + PILL_GAP * s + other[1]
    }
}

// The thumbnails' textures cover the rows a ready mask has bits for.
const _: () = assert!(THUMB_TEXTURES == u64::BITS);
