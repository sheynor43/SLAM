//! The search on the panel: the marks under what was found and the strip it is typed in.

use super::*;

/// Most words of a search marked in one text.
pub(super) const MAX_MARKS: usize = 4;

/// Bytes reserved for the results counter's text.
pub(super) const RESULTS_CAPACITY: usize = 64;

/// The largest number a strip icon's badge shows; more shows as "99+".
pub(super) const MAX_COUNT: usize = 99;

/// How opaque the highlight behind a matched word is.
pub(super) const MARK_OPACITY: f32 = 0.4;

/// Where the words of a search are in a row's texts: byte ranges, `(0, 0)` for none.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RowMarks {
    pub(super) label: [(u16, u16); MAX_MARKS],
    pub(super) hints: [[(u16, u16); MAX_MARKS]; MAX_HINT_LINES],
}

/// Draws a highlight behind each of the byte ranges `marks` of `line`, which is drawn left in
/// `rect`. A range the laid out text does not reach (it was cut) is left out. Does not
/// allocate.
/// The part of the byte range `mark` of `line`'s text that is shown: a line cut with an
/// ellipsis shows its text up to the end of its last line only.
pub(crate) fn visible_mark(line: &Line, (from, to): (u16, u16)) -> Option<(u16, u16)> {
    let shown = line
        .layout
        .lines()
        .last()
        .map_or(line.text.len(), |l| l.text.end)
        .min(usize::from(u16::MAX)) as u16;
    let to = to.min(shown);
    (from < to).then_some((from, to))
}

pub(crate) fn push_marks(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    line: &Line,
    rect: &Rect,
    marks: &[(u16, u16)],
    colour: Color,
    scale: f32,
) {
    let layout = &line.layout;
    let lines = layout.lines();
    if lines.is_empty() {
        return;
    }
    // Every line of a layout is as tall as the next; the text is centred in `rect`.
    let line_height = layout.height() / lines.len() as f32;
    let top = rect.y + (rect.height - layout.height()) / 2.0;
    let pad = 1.5 * scale;
    for &mark in marks {
        // What was cut away for an ellipsis is not lit, nor is the ellipsis.
        let Some((from, to)) = visible_mark(line, mark) else {
            continue;
        };
        let (from, to) = (usize::from(from), usize::from(to));
        // One band per line of the layout the mark reaches, from the first glyph of the range
        // on that line to the first glyph after it (or the line's end).
        for (n, l) in lines.iter().enumerate() {
            let (a, b) = (from.max(l.text.start), to.min(l.text.end));
            if a >= b {
                continue;
            }
            let glyphs = &layout.glyphs()[l.glyphs.clone()];
            let Some(start) = glyphs.iter().find(|g| g.cluster as usize >= a) else {
                continue;
            };
            let end = glyphs
                .iter()
                .find(|g| g.cluster as usize >= b)
                .map_or(l.width, |g| g.x);
            if end <= start.x {
                continue;
            }
            shapes.push_shape(&Shape {
                radius: (crate::theme::SETTINGS_PLATE_RADIUS * scale).min(line_height * 0.4),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x + start.x - pad, top + n as f32 * line_height],
                    [end - start.x + 2.0 * pad, line_height],
                    colour,
                )
            });
        }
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

/// The magnifier's em in the search field, as a share of the field's height: its drawing
/// fills about three quarters of it, which makes the mockup's 18 reference pixels.
pub(in crate::settings_screen) const SEARCH_ICON: f32 = 0.62;

/// The part of the em the magnifier's drawing spans, and the gap after it (reference px).
pub(in crate::settings_screen) const SEARCH_ICON_INK: f32 = 0.725;

pub(in crate::settings_screen) const SEARCH_GAP: f32 = 10.0;

/// The room kept at the search box's right end, before the clear button, for the results
/// counter (reference pixels): text never runs under it.
pub(in crate::settings_screen) const SEARCH_COUNTER_ROOM: f32 = 86.0;

/// Where the sprite strip ([`RowKind::Strip`]) is on screen, as of the last
/// [`SettingsView::push`]: the application draws its sprites over it.
///
/// The application draws the sprites in the list's clipped layer (ADR-0211), so a strip
/// scrolled partly under the header or off the bottom shows cut at `content`'s edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripPlacement {
    /// The settings row that reserved the strip.
    pub row: usize,
    /// The strip's plate, pixels.
    pub rect: Rect,
    /// The list's visible area, pixels.
    pub content: Rect,
    /// The screen's opacity (its transition).
    pub opacity: f32,
    /// The pointer is over the visible part of the plate.
    pub hovered: bool,
}

impl SettingsView {
    /// Finds the words of `query` in every row's name and hint lines. Does not allocate.
    pub(super) fn compute_marks(&mut self, query: &SearchQuery) {
        let (texts, hints) = (&self.label_texts, &self.hint_full);
        let marks = &mut self.marks;
        crate::song_select::filter::with_term_pairs(query, |terms| {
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

    /// Draws the sprite strip's plate at `slot` (the layer's clip cuts what is out of the
    /// content area) and records where it is for [`Self::strip`].
    pub(super) fn push_strip(
        &mut self,
        shapes: &mut ShapeBatch,
        white: AtlasRegion,
        layout: &SettingsLayout,
        row: usize,
        snapshot: &SettingsSnapshot,
        opacity: f32,
    ) -> Option<StripPlacement> {
        let (theme, scale) = (self.theme, layout.scale);
        let rect = layout.inner(usize::from(snapshot.slots[row]), STRIP_CELLS);
        let content = layout.content();
        let top = rect.y.max(content.y);
        let bottom = (rect.y + rect.height).min(content.y + content.height);
        if bottom <= top || rect.height <= 0.0 {
            return None;
        }
        let clipped = rect;
        // A short fade at the viewport edge keeps the scroll reveal and its reverse soft.
        let opacity = opacity * ((bottom - top) / (rect.height * 0.28)).clamp(0.0, 1.0);
        let hovered = Rect {
            y: top,
            height: bottom - top,
            ..rect
        }
        .contains(snapshot.pointer[0], snapshot.pointer[1]);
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
        Some(StripPlacement {
            row,
            rect,
            content,
            opacity,
            hovered,
        })
    }

    /// Where the sprite strip was drawn by the last [`Self::push`]; `None` when there is no
    /// strip row, it is out of view or hidden.
    pub fn strip(&self) -> Option<StripPlacement> {
        self.strip
    }

    /// Notes which rows came into the results this frame: they fade in and rise
    /// ([`Theme::settings_results_ms`]). When a search starts or ends the whole list is new.
    /// Does not allocate.
    pub(super) fn note_results(&mut self, snapshot: &SettingsSnapshot, now_ns: u64, opened: bool) {
        let len = snapshot.len.min(MAX_ROWS);
        let mode_change = self.seen_searching != snapshot.searching && !snapshot.page;
        let changed = self.marks_seen != snapshot.search;
        for row in 0..len {
            let shown = !snapshot.hidden[row];
            if opened {
                self.row_in_ns[row] = u64::MAX;
            } else if shown && (self.seen_hidden[row] || mode_change) && (changed || mode_change) {
                self.row_in_ns[row] = now_ns;
            }
            self.seen_hidden[row] = !shown;
        }
        self.seen_searching = snapshot.searching;
    }
}
