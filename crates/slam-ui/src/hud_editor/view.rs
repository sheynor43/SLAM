//! Draw side of the editor: replays the layout's items where the storyboard, the panels and
//! the scrolls have them. The texts are laid out when the state, the window or the theme
//! change; a steady frame does not allocate once the batches have room.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey, Icon};

use super::layout::{Item, Layer, Paint, lerp_rect, rect};
use super::{EditorFrame, EditorLabels, EditorLayout, EditorMeasure, Id};
use crate::choreography::{EditorPart, editor_flight, editor_part, editor_wave};
use crate::hud_screen::PREVIEW_TEXTURE;
use crate::menu::Rect;
use crate::menu::view::{Face, Line};
use crate::results::board::text;
use crate::results::pen::Pen;
use crate::results::picture::Painter;
use crate::screen::Stage;
use crate::theme::{Animations, Theme, faded};

/// The draw side of the screen.
pub struct EditorView {
    theme: Theme,
    measure: EditorMeasure,
    layout: Option<EditorLayout>,
    canvas: Option<Rect>,
    /// The play's time and length, and the seconds they show.
    times: [Line; 2],
    seconds: [Option<u64>; 2],
    digits: Line,
}

impl std::fmt::Debug for EditorView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorView").finish_non_exhaustive()
    }
}

fn time_face(theme: &Theme, s: f32) -> Face {
    Face {
        size: text(14.0) * s,
        weight: theme.font_weight,
        width: slam_text::NORMAL_WIDTH,
    }
}

impl EditorView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: &EditorLabels) -> EditorView {
        EditorView {
            measure: EditorMeasure::new(registry, &theme, labels),
            theme,
            layout: None,
            canvas: None,
            times: [Line::with_capacity(16, 1), Line::with_capacity(16, 1)],
            seconds: [None; 2],
            digits: Line::new("0123456789:"),
        }
    }

    /// Takes another theme; everything is laid out again.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.layout = None;
    }

    /// Takes another interface scale (ADR-0230). Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.layout = None;
        }
    }

    /// The size of a component's picture in the list and what is behind it.
    pub fn component(&self) -> Option<([f32; 2], Color)> {
        let layout = self.layout.as_ref()?;
        Some((layout.component_size(), self.theme.bg[0]))
    }

    /// Where the picture was last drawn.
    pub fn canvas(&self) -> Option<Rect> {
        self.canvas
    }

    /// Starts the glyphs the screen's texts still need and returns how many are pending.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.layout
            .iter()
            .flat_map(|l| l.layers.iter().flatten())
            .filter_map(|item| match &item.paint {
                Paint::Text { line, .. } => Some(&**line),
                _ => None,
            })
            .chain([&self.digits])
            .flat_map(|l| l.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    fn lay_out(&mut self, frame: &EditorFrame, width: f32, height: f32) {
        if self
            .layout
            .as_ref()
            .is_none_or(|l| !l.is_current(frame, width, height))
        {
            let layout = EditorLayout::new(width, height, &self.theme, &mut self.measure, frame);
            let s = layout.s;
            self.measure
                .typesetter
                .lay_out_face(&mut self.digits, time_face(&self.theme, s));
            self.seconds = [None; 2];
            self.layout = Some(layout);
        }
        let s = self.layout.as_ref().map_or(1.0, |l| l.s);
        let t = frame.timeline;
        for (i, ms) in [t.at_ms, t.length_ms].into_iter().enumerate() {
            let seconds = (ms.max(0.0) / 1000.0) as u64;
            if self.seconds[i] != Some(seconds) {
                let line = &mut self.times[i];
                line.text.clear();
                let _ = write!(line.text, "{}:{:02}", seconds / 60, seconds % 60);
                self.measure
                    .typesetter
                    .lay_out_face(line, time_face(&self.theme, s));
                self.seconds[i] = Some(seconds);
            }
        }
    }

    /// Writes the screen into `shapes` and `text`. `from` is where the picture is on the
    /// screen it comes from and goes back to. With a menu or a dialog up, returns where it
    /// begins in both batches: it goes on a layer over everything before it.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        sprites: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &EditorFrame,
        width: f32,
        height: f32,
        opacity: f32,
        stage: Stage,
        from: Option<Rect>,
        white: AtlasRegion,
        picture: Option<&mut Painter<'_>>,
        now_ns: u64,
    ) -> Option<(usize, usize)> {
        if opacity <= 0.0 || width <= 0.0 || height <= 0.0 {
            return None;
        }
        self.lay_out(frame, width, height);
        let theme = self.theme;
        let layout = self.layout.as_ref()?;
        let mut pen = Pen {
            shapes,
            text: sprites,
            glyphs,
            white,
            theme: &theme,
            s: layout.s,
            alpha: opacity,
            clip: None,
        };
        let draw = Draw {
            layout,
            frame,
            now_ns,
            opacity,
            stage,
            thumbnails: std::cell::RefCell::new(Thumbnails::default()),
        };
        let s = layout.s;
        let mut draw_picture = picture;

        pen.alpha = opacity * editor_part(stage, EditorPart::Backdrop).opacity;
        pen.rect(&rect(0.0, 0.0, width, height), theme.bg[0], 0.0);

        // The picture, on its way from the screen before to the canvas.
        let settled = layout.canvas_settled();
        let resting = layout.canvas_rect(frame, now_ns);
        let flight = editor_flight(stage);
        let picture = match from {
            Some(from) => lerp_rect(from, resting, flight),
            None => resting,
        };
        self.canvas = Some(picture);
        pen.alpha = opacity * if from.is_some() { 1.0 } else { flight };
        pen.rect(&picture, theme.bg[1], 8.0 * (1.0 - flight.min(1.0)) + 2.0);
        if frame.picture_ready {
            let shown = crate::anim::ease_out_cubic(crate::anim::progress(
                frame.picture_since,
                now_ns,
                Theme::ns(theme.results_window_ms),
            ));
            pen.alpha *= shown;
            let alpha = pen.alpha;
            match draw_picture.as_mut() {
                Some(draw) => draw(pen.shapes, pen.text, pen.glyphs, picture, alpha, None),
                None => pen.image(&picture, PREVIEW_TEXTURE, UvRect::FULL, Color::WHITE, 0.0),
            }
        }

        // The boxes over it.
        let first = (pen.shapes.len(), pen.text.len());
        draw.layer(&mut pen, Layer::Canvas, EditorPart::Frames);
        if picture != settled && settled.width > 0.0 {
            let pivot = [settled.x, settled.y];
            let shift = [picture.x - settled.x, picture.y - settled.y];
            let map = Affine::about(pivot, picture.width / settled.width, 0.0, shift);
            pen.shapes.transform_from(first.0, &map, [1.0; 4]);
            pen.text.transform_from(first.1, &map, [1.0; 4]);
        }

        draw.layer(&mut pen, Layer::Bar, EditorPart::Middle);
        draw.layer(&mut pen, Layer::Under, EditorPart::Middle);
        draw.play(&mut pen, &self.times);
        draw.layer(&mut pen, Layer::Left, EditorPart::Left);
        draw.thumbnails(&mut pen, draw_picture);
        draw.layer(&mut pen, Layer::Right, EditorPart::Right);
        draw.layer(&mut pen, Layer::Top, EditorPart::TopBar);

        // The menu and the dialog, on top.
        let menu = frame.menu.at(now_ns, &theme);
        let dialog = frame.dialog.at(now_ns, &theme);
        if menu <= 0.0 && dialog <= 0.0 {
            return None;
        }
        let overlay = (pen.shapes.len(), pen.text.len());
        let full = theme.animations == Animations::Full;
        for (layer, shown, rise) in [(Layer::Menu, menu, -8.0), (Layer::Dialog, dialog, 16.0)] {
            if shown <= 0.0 {
                continue;
            }
            let first = (pen.shapes.len(), pen.text.len());
            let (offset, scroll, view) = layout.motion(layer, frame, now_ns);
            for item in &layout.layers[layer as usize] {
                pen.alpha = opacity * shown;
                draw.item(&mut pen, item, offset, scroll, view);
            }
            if full && shown < 1.0 {
                let shift = [0.0, rise * s * (1.0 - shown)];
                let map = Affine::about([0.0, 0.0], 1.0, 0.0, shift);
                pen.shapes.transform_from(first.0, &map, [1.0; 4]);
                pen.text.transform_from(first.1, &map, [1.0; 4]);
            }
        }
        Some(overlay)
    }
}

/// A results component's picture in the list: its index, its box, the opacity, the list's
/// visible part and the shift of the list's entrance.
type Thumbnail = (u8, Rect, f32, Option<Rect>, [f32; 2]);

/// The results components' pictures of a frame's list, drawn after it by the painter.
/// Fixed size, no heap.
#[derive(Default)]
struct Thumbnails {
    items: [Thumbnail; 32],
    len: usize,
}

/// One frame's drawing.
struct Draw<'a> {
    layout: &'a EditorLayout,
    frame: &'a EditorFrame,
    now_ns: u64,
    opacity: f32,
    stage: Stage,
    thumbnails: std::cell::RefCell<Thumbnails>,
}

impl Draw<'_> {
    /// The results components' pictures the list asked for, by `painter`; none without one.
    fn thumbnails(&self, pen: &mut Pen<'_>, painter: Option<&mut Painter<'_>>) {
        let mut list = self.thumbnails.borrow_mut();
        let len = std::mem::take(&mut list.len);
        let Some(painter) = painter else {
            return;
        };
        for &(index, r, alpha, cut, shift) in &list.items[..len] {
            let first = (pen.shapes.len(), pen.text.len());
            painter(
                pen.shapes,
                pen.text,
                pen.glyphs,
                r,
                alpha,
                Some(usize::from(index)),
            );
            if let Some(v) = cut {
                pen.shapes.clip_y_from(first.0, v.y, v.y + v.height);
                pen.text.clip_y_from(first.1, v.y, v.y + v.height);
            }
            if shift != [0.0, 0.0] {
                let map = Affine::about([0.0, 0.0], 1.0, 0.0, shift);
                pen.shapes.transform_from(first.0, &map, [1.0; 4]);
                pen.text.transform_from(first.1, &map, [1.0; 4]);
            }
        }
    }

    fn layer(&self, pen: &mut Pen<'_>, layer: Layer, part: EditorPart) {
        let pose = editor_part(self.stage, part);
        if pose.opacity <= 0.0 {
            return;
        }
        let layout = self.layout;
        let (offset, scroll, view) = layout.motion(layer, self.frame, self.now_ns);
        let first = (pen.shapes.len(), pen.text.len());
        for item in &layout.layers[layer as usize] {
            pen.alpha = self.opacity * pose.opacity;
            let rise = if item.wave == 0 {
                1.0
            } else {
                editor_wave(self.stage, usize::from(item.wave))
            };
            if rise >= 1.0 {
                self.item(pen, item, offset, scroll, view);
            } else {
                pen.alpha *= rise.max(0.0);
                let offset = [offset[0], offset[1] + (1.0 - rise) * 14.0 * layout.s];
                self.item(pen, item, offset, scroll, view);
            }
        }
        if !pose.is_rest() {
            let shift = [pose.dx * layout.width, pose.dy * layout.height];
            let map = Affine::about([0.0, 0.0], 1.0, 0.0, shift);
            pen.shapes.transform_from(first.0, &map, [1.0; 4]);
            pen.text.transform_from(first.1, &map, [1.0; 4]);
        }
    }

    fn item(
        &self,
        pen: &mut Pen<'_>,
        item: &Item,
        offset: [f32; 2],
        scroll: f32,
        view: Option<Rect>,
    ) {
        let t = *pen.theme;
        let s = pen.s;
        let dy = offset[1] - if item.scrolls { scroll } else { 0.0 };
        let mut r = item.rect;
        r.x += offset[0];
        r.y += dy;
        let cut = view.filter(|_| item.scrolls);
        if let Some(v) = cut
            && (r.y >= v.y + v.height || r.y + r.height <= v.y)
            && !matches!(item.paint, Paint::Segment { .. } | Paint::Dashed { .. })
        {
            return;
        }
        let first = (pen.shapes.len(), pen.text.len());
        let moved = |p: [f32; 2]| [p[0] + offset[0], p[1] + dy];
        match &item.paint {
            Paint::Area => {}
            Paint::Fill { colour, radius } => pen.rect(&r, *colour, *radius),
            Paint::Thumbnail(index) => {
                let mut list = self.thumbnails.borrow_mut();
                let at = list.len;
                if at < list.items.len() {
                    let pose = editor_part(self.stage, EditorPart::Left);
                    let shift = [pose.dx * self.layout.width, pose.dy * self.layout.height];
                    list.items[at] = (*index, r, pen.alpha, cut, shift);
                    list.len += 1;
                }
            }
            Paint::Component(index) => {
                let index = usize::from(*index);
                let columns = super::COMPONENT_COLUMNS;
                let (w, h) = (1.0 / columns as f32, 1.0 / super::component_rows() as f32);
                let (u, v) = ((index % columns) as f32 * w, (index / columns) as f32 * h);
                let uv = UvRect {
                    u0: u,
                    v0: v,
                    u1: u + w,
                    v1: v + h,
                };
                pen.image(
                    &r.whole_pixels(),
                    super::COMPONENTS_TEXTURE,
                    uv,
                    Color::WHITE,
                    10.0,
                );
            }
            Paint::Spectrum(colours) => {
                let parts = colours.len().saturating_sub(1).max(1) as f32;
                for (i, pair) in colours.windows(2).enumerate() {
                    let x = r.x + r.width * i as f32 / parts;
                    let part = rect(x, r.y, r.width / parts, r.height);
                    pen.gradient_across(&part, pair[0], pair[1]);
                }
            }
            Paint::Panel { colour, radius } => pen.panel(&r, *colour, *radius),
            Paint::Button {
                colour,
                hot,
                radius,
            } => {
                let lit = if item.id == Id::Ground {
                    0.0
                } else {
                    self.frame.hover.amount(item.id, self.now_ns, &t)
                };
                let press = self.frame.pressed.amount(item.id, self.now_ns, &t);
                let by = (1.0 - t.control_press_scale) * press / 2.0;
                let by = by * r.width.min(4.0 * r.height);
                let shrunk = rect(r.x + by, r.y + by, r.width - 2.0 * by, r.height - 2.0 * by);
                let fill = Color::mix(*colour, *hot, (lit + press).min(1.0));
                pen.rect(&shrunk, fill, *radius);
            }
            Paint::Text { line, colour } => pen.line(line, [r.x, r.y], *colour),
            Paint::Icon { icon, colour } => pen.icon(*icon, r.centre(), r.width, *colour),
            Paint::Circle { colour, stroke } => {
                if *stroke > 0.0 {
                    pen.ring(r.centre(), r.width / 2.0, *stroke, *colour);
                } else {
                    pen.dot(r.centre(), r.width / 2.0, *colour);
                }
            }
            Paint::Segment { to, width, colour } => {
                pen.segment([r.x, r.y], moved(*to), *width, *colour);
            }
            Paint::Dashed { quad, colour } => {
                for k in 0..4 {
                    let (a, b) = (moved(quad[k]), moved(quad[(k + 1) % 4]));
                    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
                    let step = 9.0 * s.max(0.5);
                    // A box far larger than the screen is not dashed for ever.
                    let count = ((length / step).ceil() as usize).min(512);
                    for i in 0..count {
                        let at = |d: f32| {
                            let f = d.min(length) / length;
                            [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
                        };
                        let from = i as f32 * step;
                        pen.segment(at(from), at(from + 5.0 * s), s.max(1.0), *colour);
                    }
                }
            }
        }
        if let Some(c) = item.clip {
            let (x, y) = (c.x + offset[0], c.y + dy);
            pen.shapes.clip_x_from(first.0, x, x + c.width);
            pen.text.clip_x_from(first.1, x, x + c.width);
            pen.shapes.clip_y_from(first.0, y, y + c.height);
            pen.text.clip_y_from(first.1, y, y + c.height);
        }
        if let Some(v) = cut {
            pen.shapes.clip_y_from(first.0, v.y, v.y + v.height);
            pen.text.clip_y_from(first.1, v.y, v.y + v.height);
        }
    }

    /// What the play bar shows of the play.
    fn play(&self, pen: &mut Pen<'_>, times: &[Line; 2]) {
        let t = *pen.theme;
        let s = pen.s;
        let layout = self.layout;
        if self.frame.content.kind != super::EditorKind::Hud {
            return;
        }
        let pose = editor_part(self.stage, EditorPart::Middle);
        pen.alpha = self.opacity * pose.opacity;
        let (offset, ..) = layout.motion(Layer::Under, self.frame, self.now_ns);
        let dy = offset[1] + pose.dy * layout.height;
        let timeline = self.frame.timeline;
        let icon = if timeline.playing {
            Icon::Pause
        } else {
            Icon::Play
        };
        let centre = layout.play.centre();
        pen.icon(icon, [centre[0], centre[1] + dy], 16.0 * s, t.text);
        for (line, at) in times.iter().zip([layout.time_at, layout.length_at]) {
            pen.centred(line, [at[0], at[1] + dy], faded(t.text, 0.68));
        }
        let seek = layout.seek;
        let mid = seek.y + seek.height / 2.0 + dy;
        let line = rect(seek.x, mid - 3.0 * s, seek.width, 6.0 * s);
        pen.rect(&line, t.bg[4], 3.0);
        let at = if timeline.length_ms > 0.0 {
            (timeline.at_ms / timeline.length_ms).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        pen.rect(
            &rect(line.x, line.y, line.width * at, line.height),
            t.primary,
            3.0,
        );
        pen.dot([line.x + line.width * at, mid], 8.0 * s, Color::WHITE);
    }
}
