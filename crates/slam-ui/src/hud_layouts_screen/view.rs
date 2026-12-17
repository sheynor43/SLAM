//! The draw side of the HUD layouts screen.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, GlyphCache};

use super::{Button, Focus, Hover, LayoutRow, LayoutsFrame, LayoutsLayout, Message};
use crate::i18n::Localizer;
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};
use crate::typing::push_caret;
use crate::widgets::{Look, draw, push_left, push_right};

/// The texts of the screen, localised; the application builds them again when the language
/// changes ([`LayoutsLabels::from_localizer`]).
#[derive(Clone, Debug, Default)]
pub struct LayoutsLabels {
    pub title: String,
    pub activate: String,
    pub duplicate: String,
    pub rename: String,
    pub export: String,
    pub delete: String,
    pub back: String,
    pub active: String,
    pub name_taken: String,
    pub name_empty: String,
    pub failed: String,
}

impl LayoutsLabels {
    /// Resolves every key of the screen. Allocates: not for the hot path.
    pub fn from_localizer(loc: &Localizer) -> LayoutsLabels {
        let text = |key: &str| loc.format(key, None).into_owned();
        LayoutsLabels {
            title: text("hud-layouts-title"),
            activate: text("hud-layouts-activate"),
            duplicate: text("hud-layouts-duplicate"),
            rename: text("hud-layouts-rename"),
            export: text("hud-layouts-export"),
            delete: text("hud-layouts-delete"),
            back: text("hud-layouts-back"),
            active: text("hud-layouts-active"),
            name_taken: text("hud-layouts-name-taken"),
            name_empty: text("hud-layouts-name-empty"),
            failed: text("hud-layouts-failed"),
        }
    }
}

/// A list of rows laid out, and what it was laid out for.
#[derive(Default)]
struct Names {
    key: Option<(usize, usize)>,
    lines: Vec<Line>,
}

pub struct LayoutsView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    labels: [Line; 11],
    names: Names,
    typed: Line,
}

const TITLE: usize = 0;
/// The first of the six button labels, in [`Button::ALL`] order.
const ACTIVATE: usize = 1;
const ACTIVE: usize = 7;
const NAME_TAKEN: usize = 8;
const NAME_EMPTY: usize = 9;
const FAILED: usize = 10;

impl LayoutsView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: &LayoutsLabels) -> LayoutsView {
        let line = |s: &str| Line::new(s);
        LayoutsView {
            theme,
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 0.0,
            labels: [
                line(&labels.title),
                line(&labels.activate),
                line(&labels.duplicate),
                line(&labels.rename),
                line(&labels.export),
                line(&labels.delete),
                line(&labels.back),
                line(&labels.active),
                line(&labels.name_taken),
                line(&labels.name_empty),
                line(&labels.failed),
            ],
            names: Names::default(),
            typed: line(""),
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

    fn lay_out(&mut self, rows: &Arc<[LayoutRow]>, rename: Option<&str>, scale: f32) {
        let fresh = self.scale != scale;
        let theme = self.theme;
        let face = theme.caption_face(scale);
        let ts = &mut self.type_setter;
        if fresh {
            for (i, line) in self.labels.iter_mut().enumerate() {
                let face = match i {
                    TITLE => theme.heading_face(theme.settings_title_size * scale),
                    NAME_TAKEN | NAME_EMPTY | FAILED => theme.caption_face(scale),
                    _ => face,
                };
                ts.lay_out_face(line, face);
            }
            self.scale = scale;
        }
        let key = Some((Arc::as_ptr(rows) as *const LayoutRow as usize, rows.len()));
        if fresh || self.names.key != key {
            self.names.key = key;
            self.names.lines.clear();
            for row in rows.iter() {
                let mut line = Line::new(&row.name);
                ts.lay_out_face(&mut line, face);
                self.names.lines.push(line);
            }
        }
        if let Some(name) = rename
            && (fresh || self.typed.text != name)
        {
            self.typed.text.clear();
            self.typed.text.push_str(name);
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
        frame: &LayoutsFrame,
        layout: &LayoutsLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        self.lay_out(
            &frame.rows,
            frame.rename.as_ref().map(|n| n.as_str()),
            layout.scale(),
        );
        let this = &*self;
        let theme = this.theme;
        let scale = layout.scale();
        let pad = theme.widget_pad * scale;
        let ink = faded(theme.text, opacity);
        let dim = faded(theme.disabled_text, opacity);

        push_left(
            text,
            &this.labels[TITLE],
            &layout.title,
            0.0,
            ink,
            glyphs,
            &theme,
        );

        // The list.
        let visible = layout.visible_rows();
        for (i, line) in this
            .names
            .lines
            .iter()
            .enumerate()
            .skip(frame.scroll)
            .take(visible)
        {
            let rect = layout.row_rect(i, frame.scroll);
            let selected = i == frame.selected;
            let hovered = frame.hover == Hover::Row(i);
            let focus = selected && frame.focus == Focus::List;
            let fill = if selected {
                theme.widget_accent_fill
            } else if hovered {
                theme.button_hover_fill
            } else {
                theme.button_fill
            };
            let inner = Rect {
                height: rect.height - pad * 0.5,
                ..rect
            };
            draw(
                shapes,
                white,
                &inner,
                faded(fill, opacity),
                Look::Button {
                    highlighted: focus,
                    seed: i as f32,
                    fade: opacity,
                },
                &theme,
                scale,
            );
            push_left(text, line, &inner, pad, ink, glyphs, &theme);
            if frame.active == Some(i) {
                push_right(text, &this.labels[ACTIVE], &inner, pad, ink, glyphs, &theme);
            }
        }

        // The line over the buttons: the rename field, or the message.
        if let Some(name) = &frame.rename {
            let r = layout.input;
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
        }
        if let Some(message) = frame.message {
            let line = match message {
                Message::NameTaken => &this.labels[NAME_TAKEN],
                Message::NameEmpty => &this.labels[NAME_EMPTY],
                Message::Failed => &this.labels[FAILED],
            };
            // Beside the rename field, or alone on its line.
            let rect = if frame.rename.is_some() {
                Rect {
                    x: layout.input.x + layout.input.width + pad,
                    width: (layout.list.width - layout.input.width - pad).max(0.0),
                    ..layout.input
                }
            } else {
                layout.input
            };
            push_left(
                text,
                line,
                &rect,
                0.0,
                faded(theme.accent, opacity),
                glyphs,
                &theme,
            );
        }

        // The buttons.
        let progress = frame.hold_progress(now_ns);
        for (i, button) in Button::ALL.into_iter().enumerate() {
            let rect = layout.buttons[i];
            let enabled = frame.enabled[i];
            let hovered = frame.hover == Hover::Button(button);
            let focus = frame.focus == Focus::Button(button);
            let fill = if hovered || focus {
                theme.button_hover_fill
            } else {
                theme.button_fill
            };
            draw(
                shapes,
                white,
                &rect,
                faded(fill, if enabled { opacity } else { 0.5 * opacity }),
                Look::Button {
                    highlighted: hovered || focus,
                    seed: 1.0 + i as f32,
                    fade: opacity,
                },
                &theme,
                scale,
            );
            if button == Button::Delete && progress > 0.0 {
                let fill = Rect {
                    width: rect.width * progress,
                    ..rect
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
            let label = &this.labels[ACTIVATE + i];
            push_left(
                text,
                label,
                &rect,
                pad,
                if enabled { ink } else { dim },
                glyphs,
                &theme,
            );
        }
    }
}
