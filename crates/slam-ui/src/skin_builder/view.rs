//! The draw side of the skin builder screen.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Sprite, SpriteBatch};
use slam_skin::registry::BUILDER_CATEGORIES;
use slam_text::{FontRegistry, GlyphCache};

use super::{
    BuilderFrame, BuilderLayout, Column, ELEMENT_COUNT, Hover, ListKind, Notice, Preview,
    SourceChoice, element_of, is_sound,
};
use crate::i18n::Localizer;
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter, push_centred};
use crate::theme::{Theme, faded};
use crate::typing::push_caret;
use crate::widgets::{Look, draw, push_left};

/// Stands for `$name` in [`BuilderLabels::saved`].
pub const NAME_SLOT: &str = "\u{1}";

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

/// Texts that stay while the screen is shown, one line each.
struct Fixed {
    title: Line,
    profile: Line,
    base: Line,
    new: Line,
    rename: Line,
    delete: Line,
    back: Line,
    source_base: Line,
    source_default: Line,
    source_files: Line,
    no_profile: Line,
    preview_current: Line,
    preview_selected: Line,
    drop_hint: Line,
    play_sample: Line,
    no_image: Line,
    name_taken: Line,
    save_as_skin: Line,
    save_failed: Line,
    default_skin: Line,
}

/// A list of names laid out, and what it was laid out for.
#[derive(Default)]
struct Names {
    key: Option<(usize, usize)>,
    lines: Vec<Line>,
}

impl Names {
    fn sync(
        &mut self,
        names: &Arc<[String]>,
        fresh: bool,
        ts: &mut Typesetter,
        face: crate::menu::view::Face,
    ) {
        let key = Some((Arc::as_ptr(names) as *const String as usize, names.len()));
        if !fresh && self.key == key {
            return;
        }
        self.key = key;
        self.lines.clear();
        for name in names.iter() {
            let mut line = Line::new(name);
            ts.lay_out_face(&mut line, face);
            self.lines.push(line);
        }
    }
}

/// The draw side of the screen.
pub struct SkinBuilderView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    fixed: Fixed,
    categories: Vec<Line>,
    elements: Vec<Line>,
    profiles: Names,
    skins: Names,
    typed: Line,
    base_name: Line,
    notice: Line,
    notice_for: Option<Notice>,
    saved_pattern: String,
}

impl SkinBuilderView {
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        labels: &BuilderLabels,
    ) -> SkinBuilderView {
        let line = |s: &str| Line::new(s);
        SkinBuilderView {
            theme,
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 0.0,
            fixed: Fixed {
                title: line(&labels.title),
                profile: line(&labels.profile),
                base: line(&labels.base),
                new: line(&labels.new),
                rename: line(&labels.rename),
                delete: line(&labels.delete),
                back: line(&labels.back),
                source_base: line(&labels.source_base),
                source_default: line(&labels.source_default),
                source_files: line(&labels.source_files),
                no_profile: line(&labels.no_profile),
                preview_current: line(&labels.preview_current),
                preview_selected: line(&labels.preview_selected),
                drop_hint: line(&labels.drop_hint),
                play_sample: line(&labels.play_sample),
                no_image: line(&labels.no_image),
                name_taken: line(&labels.name_taken),
                save_as_skin: line(&labels.save_as_skin),
                save_failed: line(&labels.save_failed),
                default_skin: line(&labels.default_skin),
            },
            categories: labels.categories.iter().map(|s| line(s)).collect(),
            elements: labels.elements.iter().map(|s| line(s)).collect(),
            profiles: Names::default(),
            skins: Names::default(),
            typed: line(""),
            base_name: line(""),
            notice: line(""),
            notice_for: None,
            saved_pattern: labels.saved.clone(),
        }
    }

    /// Takes another interface scale (ADR-0230); the texts are laid out again at the next
    /// `push`, which sees the scale changed. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// Takes another theme; the texts are laid out again.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.scale = 0.0;
    }

    fn lay_out(&mut self, frame: &BuilderFrame, scale: f32) {
        let fresh = self.scale != scale;
        let theme = self.theme;
        let face = theme.caption_face(scale);
        let ts = &mut self.type_setter;
        if fresh {
            let f = &mut self.fixed;
            for line in [
                &mut f.new,
                &mut f.rename,
                &mut f.delete,
                &mut f.back,
                &mut f.source_base,
                &mut f.source_default,
                &mut f.source_files,
                &mut f.no_profile,
                &mut f.play_sample,
                &mut f.no_image,
                &mut f.default_skin,
                &mut f.save_as_skin,
                &mut f.save_failed,
            ] {
                ts.lay_out_face(line, face);
            }
            let small = theme.caption_face(scale);
            for line in [
                &mut f.profile,
                &mut f.base,
                &mut f.preview_current,
                &mut f.preview_selected,
                &mut f.drop_hint,
                &mut f.name_taken,
            ] {
                ts.lay_out_face(line, small);
            }
            ts.lay_out_face(
                &mut f.title,
                theme.heading_face(theme.settings_title_size * scale),
            );
            for line in self.categories.iter_mut().chain(self.elements.iter_mut()) {
                ts.lay_out_face(line, face);
            }
            self.scale = scale;
            self.base_name.text.clear();
            self.notice_for = None;
        }
        self.profiles.sync(&frame.profiles, fresh, ts, face);
        self.skins.sync(&frame.skins, fresh, ts, face);
        let base: &str = frame
            .base
            .as_deref()
            .unwrap_or(&self.fixed.default_skin.text);
        if self.base_name.text != base {
            self.base_name.text.clear();
            self.base_name.text.push_str(base);
            ts.lay_out_face(&mut self.base_name, face);
        } else if fresh {
            ts.lay_out_face(&mut self.base_name, face);
        }
        if self.notice_for != frame.notice {
            self.notice_for = frame.notice;
            match frame.notice {
                Some(Notice::Saved(name)) => {
                    self.notice.text.clear();
                    let (head, tail) = self
                        .saved_pattern
                        .split_once(NAME_SLOT)
                        .unwrap_or((&self.saved_pattern, ""));
                    self.notice.text.push_str(head);
                    self.notice.text.push_str(name.as_str());
                    self.notice.text.push_str(tail);
                    ts.lay_out_face(&mut self.notice, theme.caption_face(scale));
                }
                Some(Notice::SaveFailed) | None => {}
            }
        }
        if let Some(name) = &frame.rename
            && self.typed.text != name.as_str()
        {
            self.typed.text.clear();
            self.typed.text.push_str(name.as_str());
            ts.lay_out_face(&mut self.typed, face);
        }
    }

    /// Writes the screen into `shapes` and `text`.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &BuilderFrame,
        layout: &BuilderLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        self.lay_out(frame, layout.scale);
        let this = &*self;
        let theme = this.theme;
        let scale = layout.scale;
        let pad = theme.widget_pad * scale;
        let ink = faded(theme.text, opacity);
        let dim = faded(theme.disabled_text, opacity);
        let f = &this.fixed;
        let has_profile = frame.profile.is_some();

        let button = |shapes: &mut ShapeBatch,
                      text: &mut SpriteBatch,
                      glyphs: &mut GlyphCache,
                      rect: &Rect,
                      line: &Line,
                      hovered: bool,
                      seed: f32| {
            let fill = if hovered {
                theme.button_hover_fill
            } else {
                theme.button_fill
            };
            draw(
                shapes,
                white,
                rect,
                faded(fill, opacity),
                Look::Button {
                    highlighted: hovered,
                    seed,
                    fade: opacity,
                },
                &theme,
                scale,
            );
            push_left(text, line, rect, pad, ink, glyphs, &theme);
        };

        push_left(text, &f.title, &layout.title, 0.0, ink, glyphs, &theme);
        button(
            shapes,
            text,
            glyphs,
            &layout.new_button,
            &f.new,
            frame.hover == Hover::New,
            1.0,
        );
        button(
            shapes,
            text,
            glyphs,
            &layout.back_button,
            &f.back,
            frame.hover == Hover::Back,
            2.0,
        );
        if !has_profile {
            let c = layout.body.centre();
            push_centred(text, &f.no_profile, c, dim, glyphs, &theme);
            return;
        }
        button(
            shapes,
            text,
            glyphs,
            &layout.rename_button,
            &f.rename,
            frame.hover == Hover::Rename,
            3.0,
        );
        button(
            shapes,
            text,
            glyphs,
            &layout.delete_button,
            &f.delete,
            frame.hover == Hover::Delete,
            4.0,
        );
        let progress = frame.hold_progress(now_ns);
        if progress > 0.0 {
            let r = layout.delete_button;
            let fill = Rect {
                width: r.width * progress,
                ..r
            };
            draw(
                shapes,
                white,
                &fill,
                faded(theme.accent, 0.5 * opacity),
                Look::Round,
                &theme,
                scale,
            );
        }

        // The profile and the base skin.
        push_left(text, &f.base, &layout.captions[1], 0.0, dim, glyphs, &theme);
        // Read-only: the base is fixed when the profile is made.
        let r = layout.base_box;
        draw(
            shapes,
            white,
            &r,
            faded(theme.button_fill, 0.6 * opacity),
            Look::Round,
            &theme,
            scale,
        );
        push_left(text, &this.base_name, &r, pad, dim, glyphs, &theme);
        button(
            shapes,
            text,
            glyphs,
            &layout.save_button,
            &f.save_as_skin,
            frame.hover == Hover::SaveAsSkin,
            7.0,
        );
        match frame.notice {
            Some(Notice::Saved(_)) => {
                push_left(text, &this.notice, &layout.notice, 0.0, ink, glyphs, &theme)
            }
            Some(Notice::SaveFailed) => push_left(
                text,
                &f.save_failed,
                &layout.notice,
                0.0,
                faded(theme.accent, opacity),
                glyphs,
                &theme,
            ),
            None => {}
        }
        if let Some(name) = &frame.rename {
            let caption = if frame.name_taken {
                &f.name_taken
            } else {
                &f.rename
            };
            let colour = if frame.name_taken {
                faded(theme.accent, opacity)
            } else {
                dim
            };
            push_left(
                text,
                caption,
                &layout.captions[0],
                0.0,
                colour,
                glyphs,
                &theme,
            );
            let r = layout.profile_box;
            draw(
                shapes,
                white,
                &r,
                faded(theme.button_hover_fill, opacity),
                Look::Round,
                &theme,
                scale,
            );
            push_left(text, &this.typed, &r, pad, ink, glyphs, &theme);
            let x = r.x
                + pad
                + if name.as_str().is_empty() {
                    0.0
                } else {
                    this.typed.layout.width()
                };
            let caret = 0.5 + 0.5 * ((now_ns as f64 / 1e9) * std::f64::consts::TAU).sin() as f32;
            push_caret(
                shapes,
                white,
                x,
                r.centre()[1],
                this.typed.layout.height(),
                caret * opacity,
                &theme,
                scale,
            );
        } else {
            push_left(
                text,
                &f.profile,
                &layout.captions[0],
                0.0,
                dim,
                glyphs,
                &theme,
            );
            if let Some(line) = frame.profile.and_then(|i| this.profiles.lines.get(i)) {
                button(
                    shapes,
                    text,
                    glyphs,
                    &layout.profile_box,
                    line,
                    frame.hover == Hover::ProfileBox,
                    6.0,
                );
            }
        }

        // The columns.
        let cursor_in = |c: Column| frame.column == c;
        for i in 0..BUILDER_CATEGORIES.len() {
            let rect = layout.row_rect(0, i, frame.scroll[0]);
            if !inside(&layout.columns[0], &rect) {
                continue;
            }
            let selected = i == frame.category;
            let hovered = frame.hover == Hover::Category(i);
            self.row(
                shapes,
                text,
                glyphs,
                &rect,
                &this.categories[i],
                Mark {
                    selected,
                    focus: selected && cursor_in(Column::Category),
                    hovered,
                    enabled: true,
                },
                opacity,
                white,
                i as f32,
            );
        }
        let shown = frame.element_def(frame.element).map(|(g, _)| g);
        for i in 0..frame.element_count() {
            let rect = layout.row_rect(1, i, frame.scroll[1]);
            if !inside(&layout.columns[1], &rect) {
                continue;
            }
            let Some((g, _)) = element_of(frame.category, i) else {
                continue;
            };
            let selected = Some(g) == shown;
            let hovered = frame.hover == Hover::Element(i);
            self.row(
                shapes,
                text,
                glyphs,
                &rect,
                &this.elements[g.min(ELEMENT_COUNT - 1)],
                Mark {
                    selected,
                    focus: selected && cursor_in(Column::Element),
                    hovered,
                    enabled: true,
                },
                opacity,
                white,
                i as f32,
            );
            if frame.sources[g].is_some() {
                let d = rect.height * 0.3;
                let dot = Rect {
                    x: rect.x + rect.width - pad - d,
                    y: rect.y + (rect.height - d) / 2.0,
                    width: d,
                    height: d,
                };
                draw(
                    shapes,
                    white,
                    &dot,
                    faded(theme.accent, opacity),
                    Look::Pill,
                    &theme,
                    scale,
                );
            }
        }
        let current = shown.and_then(|g| frame.sources[g]);
        let count = 3 + frame.skins.len();
        for i in 0..count {
            let rect = layout.row_rect(2, i, frame.scroll[2]);
            if !inside(&layout.columns[2], &rect) {
                continue;
            }
            let (line, choice) = match i {
                0 => (&f.source_base, None),
                1 => (&f.source_default, Some(SourceChoice::Default)),
                i if i + 1 == count => (&f.source_files, Some(SourceChoice::Files)),
                i => (&this.skins.lines[i - 2], Some(SourceChoice::Skin(i - 2))),
            };
            let enabled = i + 1 != count || frame.files_available;
            self.row(
                shapes,
                text,
                glyphs,
                &rect,
                line,
                Mark {
                    selected: choice == current,
                    focus: i == frame.cursor && cursor_in(Column::Source),
                    hovered: frame.hover == Hover::Source(i) && enabled,
                    enabled,
                },
                opacity,
                white,
                i as f32,
            );
        }
        for (c, total) in [
            (0, BUILDER_CATEGORIES.len()),
            (1, frame.element_count()),
            (2, count),
        ] {
            self.scrollbar(shapes, white, layout, c, total, frame.scroll[c], opacity);
        }

        // The previews and the hint.
        let sound = shown.is_some_and(|g| is_sound(&slam_skin::registry::ELEMENTS[g]));
        let captions = [&f.preview_current, &f.preview_selected];
        for (i, preview) in [frame.now, frame.selected].into_iter().enumerate() {
            push_left(
                text,
                captions[i],
                &layout.preview_captions[i],
                0.0,
                dim,
                glyphs,
                &theme,
            );
            let r = layout.previews[i];
            draw(
                shapes,
                white,
                &r,
                faded(theme.widget_popup_fill, opacity),
                Look::Round,
                &theme,
                scale,
            );
            match preview {
                Preview::Image(sprite) => {
                    let w = (sprite.size[0] / sprite.density).max(1.0);
                    let h = (sprite.size[1] / sprite.density).max(1.0);
                    let fit = (r.width / w).min(r.height / h);
                    let size = [w * fit * 0.9, h * fit * 0.9];
                    let mut s = Sprite::new(
                        sprite.texture,
                        sprite.uv,
                        [
                            r.x + (r.width - size[0]) / 2.0,
                            r.y + (r.height - size[1]) / 2.0,
                        ],
                        size,
                    );
                    s.colour = faded(Color::WHITE, opacity);
                    shapes.push(&s);
                }
                Preview::Sample => {
                    push_centred(text, &f.play_sample, r.centre(), ink, glyphs, &theme)
                }
                Preview::None => push_centred(text, &f.no_image, r.centre(), dim, glyphs, &theme),
                Preview::Pending => {}
            }
            let _ = sound;
        }
        push_left(text, &f.drop_hint, &layout.hint, 0.0, dim, glyphs, &theme);

        // An open list goes over everything.
        if let Some(open) = frame.open {
            let (lines, count) = match open.kind {
                ListKind::Profile => (&this.profiles.lines[..], frame.profiles.len()),
            };
            let list = layout.list(open.kind, count, open.scroll);
            let first = list.first();
            #[allow(clippy::needless_range_loop)]
            for i in first..(first + list.visible()).min(count) {
                let rect = list.option(i);
                let line = match open.kind {
                    ListKind::Profile => &lines[i],
                };
                let lit = i == open.highlight;
                let fill = if lit {
                    theme.widget_accent_fill
                } else {
                    theme.widget_popup_fill
                };
                draw(
                    shapes,
                    white,
                    &rect,
                    faded(fill, opacity),
                    Look::Round,
                    &theme,
                    scale,
                );
                push_left(text, line, &rect, pad, ink, glyphs, &theme);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rect: &Rect,
        line: &Line,
        mark: Mark,
        opacity: f32,
        white: AtlasRegion,
        seed: f32,
    ) {
        let theme = &self.theme;
        let scale = self.scale;
        let fill = if mark.selected {
            theme.widget_accent_fill
        } else if mark.hovered || mark.focus {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        let inner = Rect {
            height: rect.height - theme.widget_pad * scale * 0.5,
            ..*rect
        };
        draw(
            shapes,
            white,
            &inner,
            faded(fill, opacity),
            Look::Button {
                highlighted: mark.focus,
                seed,
                fade: opacity,
            },
            theme,
            scale,
        );
        let colour = if mark.enabled {
            theme.text
        } else {
            theme.disabled_text
        };
        push_left(
            text,
            line,
            &inner,
            theme.widget_pad * scale,
            faded(colour, opacity),
            glyphs,
            theme,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn scrollbar(
        &self,
        shapes: &mut ShapeBatch,
        white: AtlasRegion,
        layout: &BuilderLayout,
        column: usize,
        total: usize,
        scroll: usize,
        opacity: f32,
    ) {
        let visible = layout.visible_rows();
        if total <= visible {
            return;
        }
        let c = layout.columns[column];
        let width = self.theme.scrollbar_width * self.scale;
        let thumb = (c.height * visible as f32 / total as f32)
            .max(self.theme.scrollbar_min_thumb * self.scale);
        let range = (total - visible) as f32;
        let y = c.y + (c.height - thumb) * (scroll.min(total - visible) as f32 / range);
        let rect = Rect {
            x: c.x + c.width - width,
            y,
            width,
            height: thumb,
        };
        let colour = Color {
            a: self.theme.scrollbar_alpha * opacity,
            ..Color::WHITE
        };
        draw(
            shapes,
            white,
            &rect,
            colour,
            Look::Pill,
            &self.theme,
            self.scale,
        );
    }
}

#[derive(Clone, Copy)]
struct Mark {
    selected: bool,
    focus: bool,
    hovered: bool,
    enabled: bool,
}

fn inside(outer: &Rect, r: &Rect) -> bool {
    r.y >= outer.y - 0.5 && r.y + r.height <= outer.y + outer.height + 0.5
}
