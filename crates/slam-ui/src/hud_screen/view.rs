//! Draw side of the HUD layouts screen. The texts are laid out when the rows, the skins,
//! the window or the theme change; a steady frame does not allocate once the batches have
//! room.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::layout::{
    CARD_PAD, HudMeasure, HudScreenLabels, NOTE_GAP, PILL_GAP, PILL_ICON, PILL_ICON_GAP, PILL_PAD,
    PILL_TOP, ScreenLayout, THUMB, badge_kind, face, pill_icon_room, pill_size, thumb_size,
};
use super::{
    Badge, Button, Hit, HudFrame, LayoutRow, Message, PREVIEW_TEXTURE, Picture, THUMB_TEXTURES,
    thumb_texture,
};
use crate::anim::{ease_out_cubic, progress};
use crate::menu::Rect;
use crate::menu::view::Line;
use crate::results::board::text;
use crate::results::pen::Pen;
use crate::settings_screen::icons::Icon;
use crate::skin_builder::NAME_MAX_BYTES;
use crate::theme::{Animations, Theme, faded};
use crate::typing::{TypeFeedback, push_caret};

/// What the screen was last laid out for.
struct Key {
    rows: Arc<[LayoutRow]>,
    skins: Arc<[Box<str>]>,
    size: [u32; 2],
}

/// The draw side of the screen.
pub struct HudScreenView {
    theme: Theme,
    measure: HudMeasure,
    layout: Option<ScreenLayout>,
    key: Option<Key>,
    /// The skins' names on the button and in the list.
    skin_names: Vec<[Line; 2]>,
    typed: Line,
    feedback: TypeFeedback,
}

impl std::fmt::Debug for HudScreenView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HudScreenView").finish_non_exhaustive()
    }
}

impl HudScreenView {
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        labels: &HudScreenLabels,
    ) -> HudScreenView {
        HudScreenView {
            measure: HudMeasure::new(registry, &theme, labels),
            theme,
            layout: None,
            key: None,
            skin_names: Vec::new(),
            typed: Line::with_capacity(NAME_MAX_BYTES, 1),
            feedback: TypeFeedback::new(),
        }
    }

    /// Takes another theme; the texts are laid out again.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.key = None;
    }

    /// Takes another interface scale (ADR-0230). Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.key = None;
        }
    }

    /// Where the big picture was last drawn; `None` before the first frame.
    pub fn picture_rect(&self) -> Option<Rect> {
        self.layout.as_ref().map(ScreenLayout::picture_rect)
    }

    /// Starts the glyphs the screen's texts still need and returns how many are pending.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.measure
            .texts
            .all()
            .chain(self.skin_names.iter().flatten())
            .flat_map(|l| l.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    fn lay_out(&mut self, frame: &HudFrame, width: f32, height: f32) {
        let size = [width.to_bits(), height.to_bits()];
        let fresh = self
            .key
            .as_ref()
            .is_none_or(|k| k.size != size || !Arc::ptr_eq(&k.rows, &frame.rows));
        let skins = fresh
            || self
                .key
                .as_ref()
                .is_some_and(|k| !Arc::ptr_eq(&k.skins, &frame.skins));
        if fresh {
            self.layout = Some(ScreenLayout::new(
                width,
                height,
                &self.theme,
                &mut self.measure,
                &frame.rows,
            ));
        }
        if skins {
            let Some(layout) = &self.layout else {
                return;
            };
            let s = layout.s;
            let button = layout.skin.width - 48.0 * s;
            let list = layout.drop_list(frame.skins.len()).area.width - 64.0 * s;
            let ts = &mut self.measure.typesetter;
            self.skin_names.clear();
            for name in frame.skins.iter() {
                let mut lines = [Line::new(name), Line::new(name)];
                ts.lay_out_wrapped(&mut lines[0], face(text(15.0) * s, 650), button);
                ts.lay_out_wrapped(&mut lines[1], face(text(14.5) * s, 500), list);
                self.skin_names.push(lines);
            }
            self.key = Some(Key {
                rows: Arc::clone(&frame.rows),
                skins: Arc::clone(&frame.skins),
                size,
            });
        }
    }

    /// Writes the screen into `shapes` and `text`. With the skins' list open, returns where
    /// it begins in both batches: it goes on a layer over everything before it.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &HudFrame,
        width: f32,
        height: f32,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) -> Option<(usize, usize)> {
        if opacity <= 0.0 || width <= 0.0 || height <= 0.0 {
            return None;
        }
        self.lay_out(frame, width, height);
        if let Some(name) = &frame.rename {
            self.lay_out_typed(name.as_str(), now_ns);
        }
        let theme = self.theme;
        let layout = self.layout.as_ref()?;
        let mut pen = Pen {
            shapes,
            text,
            glyphs,
            white,
            theme: &theme,
            s: layout.s,
            alpha: opacity,
            clip: None,
        };
        let draw = Draw {
            view: self,
            layout,
            frame,
            now_ns,
            opacity,
        };
        draw.header(&mut pen);
        draw.list(&mut pen);
        draw.right(&mut pen);
        draw.hints(&mut pen);
        draw.skins(&mut pen)
    }

    fn lay_out_typed(&mut self, name: &str, now_ns: u64) {
        self.feedback.observe(name, now_ns);
        let Some(layout) = &self.layout else {
            return;
        };
        let size = text(16.5) * layout.s;
        if self.typed.text != name || self.typed.layout.font_size() != size {
            self.typed.text.clear();
            self.typed.text.push_str(name);
            self.measure
                .typesetter
                .lay_out_face(&mut self.typed, face(size, 700));
        }
    }
}

/// One frame's drawing.
struct Draw<'a> {
    view: &'a HudScreenView,
    layout: &'a ScreenLayout,
    frame: &'a HudFrame,
    now_ns: u64,
    opacity: f32,
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn expand(r: Rect, by: f32) -> Rect {
    Rect {
        x: r.x - by,
        y: r.y - by,
        width: r.width + 2.0 * by,
        height: r.height + 2.0 * by,
    }
}

impl Draw<'_> {
    /// Sets the pen for the `k`-th part of the entrance wave; returns how far down the part
    /// still is, pixels.
    fn enter(&self, pen: &mut Pen<'_>, k: f32) -> f32 {
        let t = pen.theme;
        let a = if t.animations == Animations::Off {
            1.0
        } else {
            let start = self
                .frame
                .entered_ns
                .saturating_add((f64::from(k * t.results_card_stagger_ms) * 1e6) as u64);
            ease_out_cubic(progress(start, self.now_ns, Theme::ns(t.results_card_ms)))
        };
        pen.alpha = self.opacity * a;
        (1.0 - a) * t.settings_wave_rise * self.layout.s
    }

    fn lit(&self, hit: Hit, theme: &Theme) -> f32 {
        self.frame.hover.amount(hit, self.now_ns, theme)
    }

    /// A control's box: a little smaller while the pointer's button is down on it.
    fn pressed(&self, r: Rect, hit: Hit, theme: &Theme) -> Rect {
        if self.frame.pressed != hit {
            return r;
        }
        let by = (1.0 - theme.control_press_scale) / 2.0;
        Rect {
            x: r.x + r.width * by,
            y: r.y + r.height * by,
            width: r.width * (1.0 - 2.0 * by),
            height: r.height * (1.0 - 2.0 * by),
        }
    }

    fn header(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        let layout = self.layout;
        let texts = &self.view.measure.texts;
        let s = layout.s;
        let rise = self.enter(pen, 0.0);
        if let Some(title) = &texts.title {
            pen.left(title, layout.title[0], layout.title[1] + rise, t.text);
        }
        let row = self.frame.rows.get(self.frame.selected);
        let alpha = pen.alpha;
        for (i, button) in Button::HEADER.into_iter().enumerate() {
            let enabled = matches!(button, Button::New | Button::Import) || row.is_some();
            let mut r = layout.buttons[i];
            r.y += rise;
            let hit = Hit::Button(button);
            let r = self.pressed(r, hit, &t);
            let lit = self.lit(hit, &t);
            let accent = button == Button::Edit;
            let fill = if accent {
                mix(t.primary, t.primary_light, 0.3 * lit)
            } else {
                mix(t.bg[2], t.bg[3], lit)
            };
            pen.alpha = if enabled { alpha } else { 0.5 * alpha };
            pen.panel(&r, fill, 10.0);
            let label = if accent && row.is_some_and(|r| r.builtin) {
                &texts.buttons[5]
            } else {
                &texts.buttons[i]
            };
            let icon = match button {
                Button::New => Icon::Plus,
                Button::Import => Icon::Library,
                Button::Export => Icon::Export,
                Button::Duplicate => Icon::Copy,
                _ => Icon::Pen,
            };
            let total = 24.0 * s + label.layout.width();
            let x = r.x + (r.width - total) / 2.0;
            let cy = r.y + r.height / 2.0;
            let ink = if accent { Color::WHITE } else { t.text };
            pen.icon(icon, [x + 8.0 * s, cy], 16.0 * s, ink);
            pen.left(label, x + 24.0 * s, cy, ink);
        }
        pen.alpha = alpha;
        // Why an action was refused; a refused rename says so in its card instead.
        let line = match self.frame.message {
            Some(Message::Failed) => texts.messages.get(2),
            Some(Message::NameTaken) if self.frame.rename.is_none() => texts.messages.first(),
            Some(Message::NameEmpty) if self.frame.rename.is_none() => texts.messages.get(1),
            _ => None,
        };
        if let Some(line) = line {
            pen.right(line, layout.message[0], layout.message[1] + rise, t.error);
        }
    }

    fn list(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        let layout = self.layout;
        let texts = &self.view.measure.texts;
        let s = layout.s;
        let rise = self.enter(pen, 1.0);
        let view = Rect {
            y: layout.list.y + rise,
            ..layout.list
        };
        pen.panel(&view, faded(t.bg[0], 0.9), 16.0);
        let scroll = self.frame.scroll.at(self.now_ns, &t, layout.max_scroll());
        let first = (pen.shapes.len(), pen.text.len());
        let top = view.y - scroll;
        let dim = faded(t.text, 0.68);
        for (section, line) in texts.sections.iter().enumerate() {
            let cy = top + layout.sections[section] + 21.0 * s;
            pen.left(line, view.x + 16.0 * s, cy, dim);
            if section == 1
                && let Some(count) = &texts.count
                && layout.own_count > 0
            {
                pen.right(
                    count,
                    view.x + view.width - 16.0 * s,
                    cy,
                    faded(t.text, 0.48),
                );
            }
        }
        if let (Some(y), Some(hint)) = (layout.empty_y, &texts.empty) {
            pen.line(
                hint,
                [view.x + 16.0 * s, top + y + 4.0 * s],
                faded(t.text, 0.48),
            );
        }
        for i in 0..self.frame.rows.len() {
            let Some(mut card) = layout.card_rect(i, scroll) else {
                continue;
            };
            card.y += rise;
            if card.y + card.height < view.y || card.y > view.y + view.height {
                continue;
            }
            self.card(pen, i, card);
        }
        pen.shapes
            .clip_y_from(first.0, view.y, view.y + view.height);
        pen.text.clip_y_from(first.1, view.y, view.y + view.height);
        let max = layout.max_scroll();
        if max > 0.0 {
            let h = view.height * view.height / layout.content_height;
            pen.rect(
                &Rect {
                    x: view.x + view.width - 7.0 * s,
                    y: view.y + (view.height - h) * (scroll / max),
                    width: 3.0 * s,
                    height: h,
                },
                faded(t.text, 0.25),
                1.5,
            );
        }
    }

    fn card(&self, pen: &mut Pen<'_>, i: usize, card: Rect) {
        let t = *pen.theme;
        let layout = self.layout;
        let frame = self.frame;
        let texts = &self.view.measure.texts;
        let s = layout.s;
        let row = &frame.rows[i];
        let lines = &texts.rows[i];
        let selected = i == frame.selected;
        let own = !row.builtin;
        let lit = self.lit(Hit::Card(i), &t);
        let fill = if selected {
            mix(t.bg[2], t.primary, 0.14)
        } else {
            mix(t.bg[2], t.bg[3], lit)
        };
        if selected {
            pen.rect(&expand(card, 2.0 * s), t.primary, 16.0);
        }
        pen.rect(&card, fill, 14.0);

        // The thumbnail.
        let slot = Rect {
            x: card.x + CARD_PAD * s,
            y: card.y + (card.height - THUMB[1] * s) / 2.0,
            width: THUMB[0] * s,
            height: THUMB[1] * s,
        };
        let [tw, th] = thumb_size(layout.width, layout.height, &t);
        let picture = Rect {
            x: slot.x + (slot.width - tw) / 2.0,
            y: slot.y + (slot.height - th) / 2.0,
            width: tw,
            height: th,
        };
        pen.rect(&picture, t.bg[1], 9.0);
        if i < THUMB_TEXTURES as usize && frame.thumbs & (1 << i) != 0 {
            pen.image(&picture, thumb_texture(i), UvRect::FULL, Color::WHITE, 9.0);
        }

        // The text block, in the middle of the card.
        let x = slot.x + slot.width + 14.0 * s;
        let column = card.x + card.width - CARD_PAD * s - x - if own { 42.0 * s } else { 0.0 };
        let badge = badge_kind(row.badge);
        let active = frame.active == Some(i);
        let pill_a = pill_size(texts.pill(0, own), 0, s);
        let pill_b = pill_size(texts.pill(badge, own), badge, s);
        let stacked = pill_a[0] + PILL_GAP * s + pill_b[0] > column;
        let pills = if stacked {
            pill_a[1] + PILL_GAP * s + pill_b[1]
        } else {
            pill_a[1].max(pill_b[1])
        };
        let renaming = selected && frame.rename.is_some();
        let message = match frame.message {
            Some(Message::NameTaken) if renaming => texts.card_messages.first(),
            Some(Message::NameEmpty) if renaming => texts.card_messages.get(1),
            _ => None,
        };
        let mut note_h = lines.note.layout.height();
        if own {
            for m in &texts.card_messages {
                note_h = note_h.max(m.layout.height());
            }
        }
        let name_h = lines.name.layout.height();
        let block = name_h + NOTE_GAP * s + note_h + PILL_TOP * s + pills;
        let mut y = card.y + (card.height - block) / 2.0;
        if renaming {
            self.field(
                pen,
                Rect {
                    x: x - 6.0 * s,
                    y: y - 3.0 * s,
                    width: column + 6.0 * s,
                    height: name_h + 6.0 * s,
                },
            );
        } else {
            pen.line(&lines.name, [x, y], t.text);
        }
        y += name_h + NOTE_GAP * s;
        match message {
            Some(line) => pen.line(line, [x, y], t.error),
            None => pen.line(&lines.note, [x, y], faded(t.text, 0.68)),
        }
        y += note_h + PILL_TOP * s;
        let mut px = x;
        if active {
            self.pill(pen, [px, y], 0, own, t.primary, Color::WHITE);
            if stacked {
                y += pill_a[1] + PILL_GAP * s;
            } else {
                px += pill_a[0] + PILL_GAP * s;
            }
        }
        let tone = match row.badge {
            Badge::FollowsSkin => t.info,
            Badge::Independent => t.success,
            Badge::SkinSprites => t.warning,
        };
        self.pill(
            pen,
            [px, y],
            badge,
            own,
            faded(tone, 0.16),
            mix(tone, Color::WHITE, 0.3),
        );

        if selected && own {
            for button in [Button::Rename, Button::Delete] {
                let hit = Hit::Button(button);
                let r = self.pressed(layout.card_icon(&card, button), hit, &t);
                pen.rect(&r, mix(t.bg[3], t.bg[4], self.lit(hit, &t)), 9.0);
                if button == Button::Delete {
                    let held = frame.hold_progress(self.now_ns);
                    if held > 0.0 {
                        pen.rect(
                            &Rect {
                                width: r.width * held,
                                ..r
                            },
                            faded(t.error, 0.55),
                            9.0,
                        );
                    }
                    pen.icon(
                        Icon::Trash,
                        r.centre(),
                        18.0 * s,
                        mix(t.error, t.text, 0.35),
                    );
                } else {
                    pen.icon(Icon::Pen, r.centre(), 18.0 * s, t.text);
                }
            }
        }
    }

    fn pill(
        &self,
        pen: &mut Pen<'_>,
        at: [f32; 2],
        kind: usize,
        own: bool,
        fill: Color,
        ink: Color,
    ) {
        let s = pen.s;
        let line = self.view.measure.texts.pill(kind, own);
        let [w, h] = pill_size(line, kind, s);
        let r = Rect {
            x: at[0],
            y: at[1],
            width: w,
            height: h,
        };
        pen.rect(&r, fill, 7.0);
        let mut x = r.x + PILL_PAD * s;
        if pill_icon_room(kind) > 0.0 {
            let icon = if kind == 1 { Icon::Link } else { Icon::Lock };
            pen.icon(
                icon,
                [x + PILL_ICON * s / 2.0, r.y + h / 2.0],
                PILL_ICON * s,
                ink,
            );
            x += (PILL_ICON + PILL_ICON_GAP) * s;
        }
        pen.left(line, x, r.y + h / 2.0, ink);
    }

    /// The rename field in place of the name.
    fn field(&self, pen: &mut Pen<'_>, r: Rect) {
        let t = *pen.theme;
        let s = pen.s;
        let typed = &self.view.typed;
        pen.rect(&expand(r, s.max(1.0)), t.primary, 8.0);
        pen.rect(&r, t.bg[0], 7.0);
        let room = r.width - 12.0 * s;
        let empty = typed.text.is_empty();
        let w = if empty { 0.0 } else { typed.layout.width() };
        // A long name shows its end, where the caret is.
        let shift = (w + 4.0 * s - room).max(0.0);
        let x = r.x + 6.0 * s;
        let cy = r.y + r.height / 2.0;
        let first = pen.text.len();
        if !empty {
            pen.left(typed, x - shift, cy, t.text);
        }
        pen.text.clip_x_from(first, x, r.x + r.width - 6.0 * s);
        let caret = self.view.feedback.caret_alpha(self.now_ns, &t, true);
        push_caret(
            pen.shapes,
            pen.white,
            x + w - shift,
            cy,
            text(16.5) * s * 1.2,
            caret * pen.alpha,
            &t,
            s * 1080.0 / t.reference_height.max(1.0),
        );
    }

    fn right(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        let layout = self.layout;
        let frame = self.frame;
        let texts = &self.view.measure.texts;
        let s = layout.s;
        let rise = self.enter(pen, 2.0);
        let mut panel = layout.right;
        panel.y += rise;
        pen.panel(&panel, faded(t.bg[0], 0.9), 16.0);
        let alpha = pen.alpha;
        // The texts that belong to the selected row cross over to the next one's.
        let fresh = ease_out_cubic(progress(
            frame.selected_since,
            self.now_ns,
            Theme::ns(t.results_window_ms),
        ));
        let row = frame.rows.get(frame.selected);
        let caption_y = panel.y + 22.0 * s;
        if let Some(line) = texts.rows.get(frame.selected) {
            pen.alpha = alpha * fresh;
            pen.left(
                &line.caption,
                panel.x + 16.0 * s,
                caption_y,
                faded(t.text, 0.68),
            );
            pen.alpha = alpha;
        }
        if let Some(preview) = &texts.preview {
            pen.right(
                preview,
                panel.x + panel.width - 16.0 * s,
                caption_y,
                faded(t.text, 0.48),
            );
        }

        let mut picture = layout.picture;
        picture.y += rise;
        pen.rect(&picture, t.bg[1], 0.0);
        let shown = ease_out_cubic(progress(
            frame.picture_since,
            self.now_ns,
            Theme::ns(t.results_window_ms),
        ));
        match frame.picture {
            Picture::Ready => {
                pen.alpha = alpha * shown;
                pen.image(&picture, PREVIEW_TEXTURE, UvRect::FULL, Color::WHITE, 0.0);
            }
            Picture::None => {
                if let Some(hint) = &texts.no_map {
                    pen.alpha = alpha * shown;
                    pen.centred(hint, picture.centre(), faded(t.text, 0.68));
                }
            }
            Picture::Loading => {}
        }
        pen.alpha = alpha;

        let dim = faded(t.text, 0.68);
        if let Some(label) = &texts.skin_label {
            pen.left(
                label,
                layout.skin_label[0],
                layout.skin_label[1] + rise,
                dim,
            );
        }
        let mut skin = layout.skin;
        skin.y += rise;
        if let Some([name, _]) = self.view.skin_names.get(frame.skin) {
            let tall = (name.layout.height() + 10.0 * s)
                .max(skin.height)
                .min(layout.strip.height - 8.0 * s);
            skin.y -= (tall - skin.height) / 2.0;
            skin.height = tall;
            let skin = self.pressed(skin, Hit::Skin, &t);
            pen.panel(&skin, mix(t.bg[2], t.bg[3], self.lit(Hit::Skin, &t)), 10.0);
            let cy = skin.y + skin.height / 2.0;
            let first = pen.text.len();
            pen.left(name, skin.x + 14.0 * s, cy, t.text);
            pen.text.clip_y_from(first, skin.y, skin.y + skin.height);
            pen.icon(
                Icon::Chevron,
                [skin.x + skin.width - 20.0 * s, cy],
                16.0 * s,
                t.text,
            );
        }
        if row.is_some()
            && frame.active != Some(frame.selected)
            && let Some(label) = &texts.activate
        {
            let hit = Hit::Button(Button::Activate);
            let mut r = layout.activate;
            r.y += rise;
            let r = self.pressed(r, hit, &t);
            pen.alpha = alpha * fresh;
            pen.panel(&r, mix(t.bg[3], t.bg[4], self.lit(hit, &t)), 10.0);
            pen.centred(label, r.centre(), t.text);
            pen.alpha = alpha;
        }
        if let Some(row) = row {
            // The first built-in is the stable layout, the others are the skin's.
            let kind = if !row.builtin {
                2
            } else if frame.rows.iter().position(|r| r.builtin) == Some(frame.selected) {
                1
            } else {
                0
            };
            if let Some(note) = texts.notes.get(kind) {
                pen.alpha = alpha * fresh;
                pen.right(note, layout.note[0], layout.note[1] + rise, dim);
                pen.alpha = alpha;
            }
        }
    }

    fn hints(&self, pen: &mut Pen<'_>) {
        let t = *pen.theme;
        if !t.hotkey_hints {
            return;
        }
        let s = pen.s;
        let texts = &self.view.measure.texts;
        let rise = self.enter(pen, 3.0);
        let cy = self.layout.hint[1] + rise;
        let mut x = self.layout.hint[0];
        for (key, hint) in texts.keys.iter().zip(&texts.hints) {
            let cap = Rect {
                x,
                y: cy - key.layout.height() / 2.0 - 2.0 * s,
                width: (key.layout.width() + 16.0 * s).max(28.0 * s),
                height: key.layout.height() + 4.0 * s,
            };
            pen.rect(&expand(cap, s.max(1.0)), t.bg[4], 6.0);
            pen.rect(&cap, t.bg[2], 5.0);
            pen.centred(key, cap.centre(), t.text);
            x += cap.width + 8.0 * s;
            pen.left(hint, x, cy, faded(t.text, 0.68));
            x += hint.layout.width() + 18.0 * s;
        }
    }

    /// The open (or closing) skins' list, over everything.
    fn skins(&self, pen: &mut Pen<'_>) -> Option<(usize, usize)> {
        let t = *pen.theme;
        let frame = self.frame;
        let shown = frame.drop.shown(self.now_ns, &t);
        let count = self.view.skin_names.len();
        if shown <= 0.0 || count == 0 {
            return None;
        }
        let s = pen.s;
        let list = self.layout.drop_list(count);
        let overlay = (pen.shapes.len(), pen.text.len());
        pen.alpha = self.opacity * shown;
        let rise = if t.animations == Animations::Full {
            (shown - 1.0) * 8.0 * s
        } else {
            0.0
        };
        let mut area = list.area;
        area.y += rise;
        pen.panel(&expand(area, s.max(1.0)), t.bg[4], 12.0);
        pen.rect(&area, t.bg[2], 11.0);
        let scroll = frame
            .drop
            .scroll
            .at(self.now_ns, &t, list.max_scroll(count));
        let first = (pen.shapes.len(), pen.text.len());
        let top = area.y + list.pad;
        let from = (scroll / list.row_height) as usize;
        for (i, [_, name]) in self
            .view
            .skin_names
            .iter()
            .enumerate()
            .skip(from)
            .take(list.visible + 1)
        {
            let r = Rect {
                x: area.x + list.pad,
                y: top + i as f32 * list.row_height - scroll,
                width: area.width - 2.0 * list.pad,
                height: list.row_height,
            };
            let lit = self.lit(Hit::SkinRow(i), &t);
            let marked = i == frame.drop.highlight && lit <= 0.0;
            if lit > 0.0 || marked {
                let amount = if marked { 1.0 } else { lit };
                pen.rect(&r, faded(t.text, 0.07 * amount), 8.0);
            }
            if i == frame.skin {
                pen.rect(&r, faded(t.primary, 0.18), 8.0);
                pen.icon(
                    Icon::Check,
                    [r.x + r.width - 20.0 * s, r.y + r.height / 2.0],
                    16.0 * s,
                    t.primary_light,
                );
            }
            let line_first = pen.text.len();
            pen.left(name, r.x + 12.0 * s, r.y + r.height / 2.0, t.text);
            pen.text.clip_y_from(line_first, r.y, r.y + r.height);
        }
        let bottom = top + list.visible as f32 * list.row_height;
        pen.shapes.clip_y_from(first.0, top, bottom);
        pen.text.clip_y_from(first.1, top, bottom);
        Some(overlay)
    }
}
