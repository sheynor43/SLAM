//! Where everything of the editor goes. The screen is laid out as a list of things to draw,
//! in layers: the update side hit tests it and the draw side replays it. Pixels of the
//! 1920x1080 mockups at [`mockup_scale`].

mod canvas;
mod overlay;
mod panels;
mod right;

pub(crate) use panels::{colour_of, number_of};

use std::sync::Arc;

use slam_render::Color;
use slam_text::{FontRegistry, Icon};

use super::{EditorFrame, EditorLabels, FieldId, Id, Num, SaveProblem, Snapshot};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::results::board::{mockup_scale, text};
use crate::theme::{Theme, faded};

const TOP_H: f32 = 52.0;
/// The place of a component's picture on its card.
pub(crate) const COMPONENT: [f32; 2] = [100.0, 58.0];
const LEFT_W: f32 = 290.0;
const RIGHT_W: f32 = 330.0;
const EDGE: f32 = 14.0;
const TOOLS_TOP: f32 = 66.0;
const TOOLS_H: f32 = 38.0;
const CANVAS_TOP: f32 = 124.0;
/// What stays under the canvas: the play bar, the keys' hints and the air about them.
const UNDER_H: f32 = 150.0;
const PLAY_H: f32 = 52.0;
pub(crate) const HANDLE: f32 = 9.0;

/// The layers, bottom first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    /// The elements' boxes over the picture, in the settled canvas's place.
    Canvas,
    /// The snapping and the shape, over the canvas.
    Bar,
    /// The play bar and the hints, which follow the canvas's lower edge.
    Under,
    Left,
    Right,
    Top,
    Menu,
    Dialog,
}

pub(crate) const LAYERS: usize = 8;

/// How an item is drawn.
pub(crate) enum Paint {
    /// Nothing: only somewhere to press.
    Area,
    Fill {
        colour: Color,
        radius: f32,
    },
    /// A bar whose colour runs through these, evenly from left to right.
    Spectrum(Box<[Color]>),
    /// The picture of the component at this place of the list.
    Component(u8),
    /// A results component at this place of the list, drawn as the screen draws it by the
    /// picture's painter (ADR-0313).
    Thumbnail(u8),
    /// A fill with a soft shadow.
    Panel {
        colour: Color,
        radius: f32,
    },
    /// A fill that lights under the pointer and gives in when pressed.
    Button {
        colour: Color,
        hot: Color,
        radius: f32,
    },
    /// A line with its top left at the item's.
    Text {
        line: Box<Line>,
        colour: Color,
    },
    Icon {
        icon: Icon,
        colour: Color,
    },
    /// A circle filling the item: a disc, or a ring of `stroke`.
    Circle {
        colour: Color,
        stroke: f32,
    },
    /// A stroke from the item's top left.
    Segment {
        to: [f32; 2],
        width: f32,
        colour: Color,
    },
    /// The dashed outline of four corners.
    Dashed {
        quad: [[f32; 2]; 4],
        colour: Color,
    },
}

pub(crate) struct Item {
    pub rect: Rect,
    pub id: Id,
    pub paint: Paint,
    /// Moves with its panel's scroll and is cut to it.
    pub scrolls: bool,
    /// Cut to this box.
    pub clip: Option<Rect>,
    /// Which of the rising cards it belongs to as the screen comes in.
    pub wave: u8,
}

/// Lays the screen's texts out: keep one on each side, a new one when the language changes.
pub struct EditorMeasure {
    pub(crate) typesetter: Typesetter,
    pub(crate) labels: EditorLabels,
}

impl std::fmt::Debug for EditorMeasure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorMeasure").finish_non_exhaustive()
    }
}

impl EditorMeasure {
    pub fn new(registry: Arc<FontRegistry>, theme: &Theme, labels: &EditorLabels) -> EditorMeasure {
        EditorMeasure {
            typesetter: Typesetter::new(registry, theme.font_weight),
            labels: labels.clone(),
        }
    }
}

/// Where everything goes. Build it again when [`EditorLayout::is_current`] says no, and
/// after a resize, another theme, interface scale or language.
pub struct EditorLayout {
    pub(super) default_text: String,
    pub(crate) theme: Theme,
    /// Pixels per mockup pixel.
    pub(crate) s: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    revision: u64,
    pub(crate) layers: [Vec<Item>; LAYERS],
    /// The canvas with the panels shown and hidden.
    pub(crate) canvas_shown: Rect,
    pub(crate) canvas_hidden: Rect,
    hidden: bool,
    pub(crate) left_view: Rect,
    pub(crate) left_content: f32,
    pub(crate) right_view: Rect,
    pub(crate) right_content: f32,
    pub(crate) menu_view: Rect,
    pub(crate) menu_content: f32,
    /// The seek bar, as with the panels shown.
    pub(crate) seek: Rect,
    /// The play button and the middles of the two times.
    pub(crate) play: Rect,
    pub(crate) time_at: [f32; 2],
    pub(crate) length_at: [f32; 2],
    pub(crate) tracks: Vec<(Num, Rect)>,
    /// The layers' rows: the element and its row in the list's content.
    pub(crate) rows: Vec<(usize, Rect)>,
}

impl std::fmt::Debug for EditorLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorLayout")
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

pub(crate) fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rect {
        x: mix(a.x, b.x),
        y: mix(a.y, b.y),
        width: mix(a.width, b.width),
        height: mix(a.height, b.height),
    }
}

pub(crate) fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

impl EditorLayout {
    /// Measures the texts into `measure` and places everything. Allocates.
    pub fn new(
        width: f32,
        height: f32,
        theme: &Theme,
        measure: &mut EditorMeasure,
        frame: &EditorFrame,
    ) -> EditorLayout {
        let s = mockup_scale(width, height, theme);
        let snapshot = &*frame.content;
        let window = width / height.max(1.0);
        let ratio = snapshot.aspect.ratio(window);
        let canvas_in = |x0: f32, x1: f32| {
            let room = (x1 - x0).max(1.0);
            let tall = (height - (CANVAS_TOP + UNDER_H) * s).max(1.0);
            let w = room.min(tall * ratio);
            rect(x0 + (room - w) / 2.0, CANVAS_TOP * s, w, w / ratio)
        };
        let column = [(LEFT_W + EDGE) * s, width - (RIGHT_W + EDGE) * s];
        let mut layout = EditorLayout {
            default_text: measure.labels.t("hud-default-text").to_owned(),
            theme: *theme,
            s,
            width,
            height,
            revision: frame.revision,
            layers: std::array::from_fn(|_| Vec::new()),
            canvas_shown: canvas_in(column[0], column[1]).whole_pixels(),
            canvas_hidden: canvas_in(EDGE * s, width - EDGE * s).whole_pixels(),
            hidden: snapshot.hidden,
            left_view: Rect::default(),
            left_content: 0.0,
            right_view: Rect::default(),
            right_content: 0.0,
            menu_view: Rect::default(),
            menu_content: 0.0,
            seek: Rect::default(),
            play: Rect::default(),
            time_at: [0.0; 2],
            length_at: [0.0; 2],
            tracks: Vec::new(),
            rows: Vec::new(),
        };
        let mut b = Build {
            ts: &mut measure.typesetter,
            l: &measure.labels,
            theme: *theme,
            s,
            out: Vec::new(),
            scrolls: false,
            wave: 0,
        };
        panels::top(&mut b, &mut layout, snapshot);
        panels::middle(&mut b, &mut layout, snapshot, column);
        panels::left(&mut b, &mut layout, snapshot);
        right::right(&mut b, &mut layout, snapshot);
        canvas::canvas(&mut b, &mut layout, snapshot);
        overlay::menu(&mut b, &mut layout, snapshot);
        overlay::dialog(&mut b, &mut layout, snapshot);
        layout
    }

    /// Whether it was built from `frame`'s state for this window.
    pub fn is_current(&self, frame: &EditorFrame, width: f32, height: f32) -> bool {
        self.revision == frame.revision && self.width == width && self.height == height
    }

    /// Where the canvas rests: the size to render the picture at, and the document's.
    pub fn canvas_settled(&self) -> Rect {
        if self.hidden {
            self.canvas_hidden
        } else {
            self.canvas_shown
        }
    }

    /// Where the picture is now: it grows while the panels hide.
    pub fn canvas_rect(&self, frame: &EditorFrame, now_ns: u64) -> Rect {
        lerp_rect(
            self.canvas_shown,
            self.canvas_hidden,
            frame.panels.at(now_ns, &self.theme),
        )
    }

    /// The scrolled viewport of the left or the right panel and how far it goes.
    pub(crate) fn panel(&self, left: bool) -> (Rect, f32) {
        let (view, content) = if left {
            (self.left_view, self.left_content)
        } else {
            (self.right_view, self.right_content)
        };
        (view, (content - view.height).max(0.0))
    }

    pub(crate) fn menu_max_scroll(&self) -> f32 {
        (self.menu_content - self.menu_view.height).max(0.0)
    }

    /// How far a layer is moved and scrolled at `now_ns`: its offset, the scroll of what
    /// scrolls in it, and the box that cuts that.
    pub(crate) fn motion(
        &self,
        layer: Layer,
        frame: &EditorFrame,
        now_ns: u64,
    ) -> ([f32; 2], f32, Option<Rect>) {
        let hidden = frame.panels.at(now_ns, &self.theme);
        let scrolled =
            |scroll: &crate::hud_screen::Scroll, max: f32| scroll.at(now_ns, &self.theme, max);
        match layer {
            Layer::Left => (
                [-LEFT_W * self.s * hidden, 0.0],
                scrolled(&frame.left_scroll, self.panel(true).1),
                Some(self.left_view),
            ),
            Layer::Right => (
                [RIGHT_W * self.s * hidden, 0.0],
                scrolled(&frame.right_scroll, self.panel(false).1),
                Some(self.right_view),
            ),
            Layer::Menu => (
                [0.0, 0.0],
                scrolled(&frame.menu_scroll, self.menu_max_scroll()),
                Some(self.menu_view),
            ),
            Layer::Under => {
                let shown = self.canvas_shown.y + self.canvas_shown.height;
                let low = self.canvas_hidden.y + self.canvas_hidden.height;
                ([0.0, (low - shown) * hidden], 0.0, None)
            }
            _ => ([0.0; 2], 0.0, None),
        }
    }

    /// An item's box as it is now; `None` when it is cut away whole.
    fn placed(item: &Item, offset: [f32; 2], scroll: f32, view: Option<Rect>) -> Option<Rect> {
        let mut r = item.rect;
        r.x += offset[0];
        r.y += offset[1] - if item.scrolls { scroll } else { 0.0 };
        if item.scrolls
            && let Some(v) = view
        {
            let top = r.y.max(v.y);
            let bottom = (r.y + r.height).min(v.y + v.height);
            if bottom <= top {
                return None;
            }
            (r.y, r.height) = (top, bottom - top);
        }
        Some(r)
    }

    /// What is under `point`.
    pub(crate) fn hit(&self, frame: &EditorFrame, point: [f32; 2], now_ns: u64) -> Id {
        let [x, y] = point;
        let find = |layer: Layer| {
            let (offset, scroll, view) = self.motion(layer, frame, now_ns);
            self.layers[layer as usize]
                .iter()
                .rev()
                .filter(|item| item.id != Id::None)
                .find(|item| {
                    Self::placed(item, offset, scroll, view).is_some_and(|r| r.contains(x, y))
                })
                .map(|item| item.id)
        };
        if frame.dialog.open {
            return find(Layer::Dialog).unwrap_or(Id::Ground);
        }
        let menu = frame.menu.open.then(|| find(Layer::Menu)).flatten();
        menu.or_else(|| {
            [
                Layer::Top,
                Layer::Left,
                Layer::Right,
                Layer::Under,
                Layer::Bar,
                Layer::Canvas,
            ]
            .into_iter()
            .find_map(find)
        })
        .unwrap_or_default()
    }

    /// The seek bar where it is now.
    pub(crate) fn seek_bar(&self, frame: &EditorFrame) -> Rect {
        let mut bar = self.seek;
        if frame.panels.open {
            bar.y += self.motion(Layer::Under, frame, u64::MAX).0[1];
        }
        bar
    }

    /// The size of a component's picture, pixels.
    pub(crate) fn component_size(&self) -> [f32; 2] {
        COMPONENT.map(|side| side * self.s)
    }

    pub(crate) fn slider_track(&self, num: Num) -> Option<Rect> {
        self.tracks.iter().find(|(n, _)| *n == num).map(|(_, r)| *r)
    }

    /// The element whose layer row is at `point`'s height.
    pub(crate) fn layer_at(&self, frame: &EditorFrame, point: [f32; 2]) -> Option<usize> {
        let (_, scroll, _) = self.motion(Layer::Left, frame, u64::MAX);
        let y = point[1] + scroll;
        self.rows
            .iter()
            .find(|(_, r)| y >= r.y && y < r.y + r.height)
            .map(|(i, _)| *i)
    }

    /// The handle of the selection at `point` (window pixels).
    pub(crate) fn handle_at(&self, frame: &EditorFrame, point: [f32; 2]) -> Option<super::Held> {
        let bounds = frame.content.bounds?;
        let canvas = self.canvas_settled();
        canvas::handles(bounds, canvas, self.s)
            .into_iter()
            .find(|(_, at)| (point[0] - at[0]).hypot(point[1] - at[1]) <= HANDLE * 1.2 * self.s)
            .map(|(held, _)| held)
    }
}

/// The layout being built: the texts' setter and the items of one layer.
pub(crate) struct Build<'a> {
    pub ts: &'a mut Typesetter,
    pub l: &'a EditorLabels,
    pub theme: Theme,
    pub s: f32,
    pub out: Vec<Item>,
    pub scrolls: bool,
    pub wave: u8,
}

impl Build<'_> {
    pub(crate) fn push(&mut self, rect: Rect, id: Id, paint: Paint) -> usize {
        self.out.push(Item {
            rect,
            id,
            paint,
            scrolls: self.scrolls,
            clip: None,
            wave: self.wave,
        });
        self.out.len() - 1
    }

    pub(crate) fn finish(&mut self, layout: &mut EditorLayout, layer: Layer) {
        layout.layers[layer as usize] = std::mem::take(&mut self.out);
        self.scrolls = false;
        self.wave = 0;
    }

    /// A text of `size` mockup pixels, wrapped to `width` window pixels.
    pub(crate) fn line(&mut self, content: &str, size: f32, weight: u16, width: f32) -> Line {
        let face = Face {
            size: text(size) * self.s,
            weight,
            width: slam_text::NORMAL_WIDTH,
        };
        let mut line = Line::new(content);
        self.ts.lay_out_wrapped(&mut line, face, width.max(1.0));
        line
    }

    /// A text of `size` mockup pixels on one line, cut with "…" at `width` window pixels.
    pub(crate) fn line_cut(&mut self, content: &str, size: f32, weight: u16, width: f32) -> Line {
        let face = Face {
            size: text(size) * self.s,
            weight,
            width: slam_text::NORMAL_WIDTH,
        };
        let mut line = Line::new(content);
        self.ts.lay_out_ellipsis(&mut line, face, width.max(1.0), 1);
        line
    }

    /// Puts `line` with its top left at `at`; returns its height.
    pub(crate) fn put(&mut self, line: Line, at: [f32; 2], colour: Color) -> f32 {
        let (w, h) = (line.layout.width(), line.layout.height());
        self.push(
            rect(at[0], at[1], w, h),
            Id::None,
            Paint::Text {
                line: Box::new(line),
                colour,
            },
        );
        h
    }

    /// A wrapped text from `at`; returns its height.
    pub(crate) fn text(
        &mut self,
        content: &str,
        at: [f32; 2],
        width: f32,
        (size, weight): (f32, u16),
        colour: Color,
    ) -> f32 {
        let line = self.line(content, size, weight, width);
        self.put(line, at, colour)
    }

    /// `line` in the middle of `r`.
    pub(crate) fn centred(&mut self, line: Line, r: Rect, colour: Color) {
        let at = [
            r.x + (r.width - line.layout.width()) / 2.0,
            r.y + (r.height - line.layout.height()) / 2.0,
        ];
        self.put(line, at, colour);
    }

    pub(crate) fn fill(&mut self, r: Rect, colour: Color, radius: f32) {
        self.push(r, Id::None, Paint::Fill { colour, radius });
    }

    pub(crate) fn button(&mut self, r: Rect, id: Id, colour: Color, radius: f32) {
        // A see-through one lights by the same bar as a row.
        let hot = if colour.a < 0.5 {
            faded(self.theme.text, 0.09)
        } else {
            self.theme.bg[3]
        };
        let hot = if colour == self.theme.primary {
            self.theme.primary_light
        } else if colour == self.theme.bg[3] {
            self.theme.bg[4]
        } else {
            hot
        };
        self.push(
            r,
            id,
            Paint::Button {
                colour,
                hot,
                radius,
            },
        );
    }

    /// A button with its label in the middle, as tall as `r` or the wrapped label.
    pub(crate) fn labelled(
        &mut self,
        mut r: Rect,
        id: Id,
        content: &str,
        colour: Color,
        ink: Color,
    ) -> f32 {
        let line = self.line(content, 14.5, 600, r.width - 12.0 * self.s);
        r.height = r.height.max(line.layout.height() + 10.0 * self.s);
        self.button(r, id, colour, 9.0);
        self.centred(line, r, ink);
        r.height
    }

    pub(crate) fn icon(&mut self, icon: Icon, centre: [f32; 2], side: f32, colour: Color) {
        self.push(
            rect(centre[0] - side / 2.0, centre[1] - side / 2.0, side, side),
            Id::None,
            Paint::Icon { icon, colour },
        );
    }

    pub(crate) fn circle(&mut self, centre: [f32; 2], radius: f32, colour: Color, stroke: f32) {
        self.push(
            rect(
                centre[0] - radius,
                centre[1] - radius,
                2.0 * radius,
                2.0 * radius,
            ),
            Id::None,
            Paint::Circle { colour, stroke },
        );
    }

    pub(crate) fn segment(&mut self, from: [f32; 2], to: [f32; 2], width: f32, colour: Color) {
        self.push(
            rect(from[0], from[1], 0.0, 0.0),
            Id::None,
            Paint::Segment { to, width, colour },
        );
    }

    /// A text field: the typed text with its caret while it has the focus, else `shown`
    /// or, without one, the dim `hint`.
    pub(crate) fn field(
        &mut self,
        r: Rect,
        id: FieldId,
        snapshot: &Snapshot,
        shown: &str,
        hint: &str,
        inset: f32,
    ) {
        let t = self.theme;
        let s = self.s;
        let focused = snapshot.field.as_ref().filter(|f| f.id == id);
        if focused.is_some() {
            let by = 2.0 * s;
            self.fill(
                rect(r.x - by, r.y - by, r.width + 2.0 * by, r.height + 2.0 * by),
                t.primary,
                10.0,
            );
        }
        self.button(r, Id::Field(id), t.bg[2], 9.0);
        let inner = rect(r.x + inset, r.y, r.width - inset - 8.0 * s, r.height);
        let content = focused.map_or(shown, |f| f.text.as_str());
        let dim = faded(t.text, 0.48);
        let prefix = |b: &mut Self, to: usize| {
            if to == 0 {
                0.0
            } else {
                b.line(&content[..to], 14.5, 500, f32::MAX).layout.width()
            }
        };
        // A long text shows the end where the caret is.
        let (caret, selection) = match focused {
            Some(f) => {
                let (from, to) = f.sel.range();
                let caret = prefix(self, f.sel.head());
                let range = (from < to).then(|| (prefix(self, from), prefix(self, to)));
                (Some(caret), range)
            }
            None => (None, None),
        };
        let shift = caret.map_or(0.0, |c| (c + 2.0 * s - inner.width).max(0.0));
        let x = inner.x - shift;
        let tall = text(14.5) * s * 1.3;
        let top = r.y + (r.height - tall) / 2.0;
        if let Some((from, to)) = selection {
            let at = self.push(
                rect(x + from, top, to - from, tall),
                Id::None,
                Paint::Fill {
                    colour: faded(t.primary, 0.5),
                    radius: 0.0,
                },
            );
            self.out[at].clip = Some(inner);
        }
        let (value, colour) = if content.is_empty() && focused.is_none() {
            (hint, dim)
        } else {
            (content, t.text)
        };
        if !value.is_empty() {
            let line = self.line(value, 14.5, 500, f32::MAX);
            let y = r.y + (r.height - line.layout.height()) / 2.0;
            self.put(line, [x, y], colour);
            if let Some(last) = self.out.last_mut() {
                last.clip = Some(inner);
            }
        }
        if let Some(c) = caret {
            self.fill(rect(x + c, top, 1.5 * s, tall), t.text, 0.0);
        }
    }

    /// The text for a refused save.
    pub(crate) fn problem(&self, problem: SaveProblem) -> &'static str {
        match problem {
            SaveProblem::NameTaken => "hud-editor-name-taken",
            SaveProblem::Failed => "hud-editor-save-failed",
            SaveProblem::NotDrawn => "hud-editor-not-drawn",
            SaveProblem::Action => "hud-editor-action-failed",
        }
    }
}
