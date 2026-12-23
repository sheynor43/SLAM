//! The draw side of the skin's action row (ADR-0210): rename, export and delete (held)
//! side by side, and under them a line saying where a deleted skin goes.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::view::RowLabels;
use super::{Grow, SettingsLayout, SkinButtons};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::Icon;
use crate::theme::{Theme, faded};
use crate::widgets::{ButtonIcon, ButtonLayout, ButtonView, push_left};

const ICONS: [Icon; 3] = [Icon::Pen, Icon::Export, Icon::Trash];

/// The room between the buttons and the line under them, and under that line, cells.
const CAPTION_GAP_CELLS: f32 = 0.75;
const BOTTOM_CELLS: f32 = 1.0;

/// Where the line under the `button`s starts.
fn caption_top(button: &Rect, cell: f32) -> f32 {
    button.y + button.height + CAPTION_GAP_CELLS * cell
}

pub(super) struct SkinActionsView {
    buttons: [ButtonView; 3],
    caption: Line,
    type_setter: Typesetter,
    scale: f32,
    width: f32,
}

impl SkinActionsView {
    /// The buttons' texts are the row's `options`, the line under them its `subtitle`.
    pub(super) fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        labels: &RowLabels,
    ) -> SkinActionsView {
        let button = |i: usize| {
            let text = labels.options.get(i).map_or("", String::as_str);
            ButtonView::new(
                Arc::clone(&registry),
                theme,
                text,
                Some(ButtonIcon::Msdf(ICONS[i])),
            )
            .with_wrap()
        };
        let mut view = SkinActionsView {
            buttons: [button(0), button(1), button(2)],
            caption: Line::new(&labels.subtitle),
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 0.0,
            width: f32::INFINITY,
        };
        view.lay_out(&theme);
        view
    }

    pub(super) fn set_theme(&mut self, theme: &Theme) {
        for button in &mut self.buttons {
            button.set_theme(theme);
        }
    }

    fn lay_out(&mut self, theme: &Theme) {
        let face = theme.note_face(self.scale.max(0.01));
        self.type_setter
            .lay_out_wrapped(&mut self.caption, face, self.width);
    }

    pub(super) fn lay_out_for(&mut self, layout: &SettingsLayout) {
        self.scale = layout.scale;
        self.width = layout.inner(0, super::SKIN_ACTIONS_CELLS).width;
        self.lay_out(&layout.theme);
        for (button, rect) in self.buttons.iter_mut().zip(layout.skin_buttons(0)) {
            button.fit(&ButtonLayout::new(rect, layout.scale));
        }
    }

    pub(super) fn measure(
        registry: Arc<FontRegistry>,
        layout: &SettingsLayout,
        labels: &RowLabels,
    ) -> Grow {
        let theme = &layout.theme;
        let mut view = Self::new(registry, *theme, labels);
        view.lay_out_for(layout);
        let rects = layout.skin_buttons(0);
        let cell = layout.cell();
        if cell <= 0.0 {
            return Grow::default();
        }
        let mut text_height = 0.0_f32;
        for button in &view.buttons {
            text_height = text_height.max(button.label_height());
        }
        let value = ((text_height + cell - rects[0].height) / cell)
            .ceil()
            .max(0.0) as u8;
        // The row holds the buttons, the line under them and the room any row keeps
        // before the next name.
        let buttons = layout.skin_buttons_g(
            0,
            Grow {
                value,
                ..Grow::default()
            },
        )[0];
        let end = caption_top(&buttons, cell) + view.caption.layout.height() + BOTTOM_CELLS * cell;
        let room = f32::from(super::SKIN_ACTIONS_CELLS + u16::from(value)) * cell;
        let top = layout.row_cells(0, super::SKIN_ACTIONS_CELLS).y;
        Grow {
            value,
            hint: ((end - top - room) / cell).ceil().max(0.0) as u8,
            ..Grow::default()
        }
    }

    pub(super) fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let own = self
            .caption
            .layout
            .glyphs()
            .iter()
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count();
        own + self
            .buttons
            .iter()
            .map(|b| b.request_glyphs(glyphs))
            .sum::<usize>()
    }

    /// Draws the buttons of `state` in the row at `slot` and the line under them; `focused`
    /// rings the button the keys are on. Does not allocate once warm.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        slot: usize,
        grow: Grow,
        state: &SkinButtons,
        focused: bool,
        theme: &Theme,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let rects = layout.skin_buttons_g(slot, grow);
        let scale = layout.scale;
        let inner = layout.inner(slot, super::SKIN_ACTIONS_CELLS + grow.total());
        if scale != self.scale || inner.width != self.width {
            self.scale = scale;
            self.width = inner.width;
            self.lay_out(theme);
        }
        for (i, view) in self.buttons.iter_mut().enumerate() {
            let mut button = state.buttons[i];
            button.set_focused(focused && usize::from(state.focus) == i);
            view.push(
                shapes,
                text,
                glyphs,
                &button,
                &ButtonLayout::new(rects[i], scale),
                opacity,
                white,
                now_ns,
            );
        }
        let below = Rect {
            y: caption_top(&rects[0], layout.cell()),
            height: self.caption.layout.height(),
            ..inner
        };
        push_left(
            text,
            &self.caption,
            &below,
            0.0,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_under_the_buttons_keeps_its_room_before_the_next_row() {
        let theme = Theme::default().settings();
        let layout = SettingsLayout::new(1920.0, 1080.0, &theme);
        let registry = Arc::new(FontRegistry::with_builtin());
        let labels = RowLabels {
            subtitle: "The skin goes to the system trash; the selection moves on. ".repeat(3),
            options: vec!["Rename".into(), "Export".into(), "Delete".into()],
            ..RowLabels::default()
        };
        let grow = SkinActionsView::measure(Arc::clone(&registry), &layout, &labels);
        let mut view = SkinActionsView::new(registry, theme, &labels);
        view.lay_out_for(&layout);
        let buttons = layout.skin_buttons_g(0, grow)[0];
        let cell = layout.cell();
        let row = layout.row_cells(0, super::super::SKIN_ACTIONS_CELLS + grow.total());
        let end = caption_top(&buttons, cell) + view.caption.layout.height();
        assert!(row.y + row.height - end >= BOTTOM_CELLS * cell - 0.01);
        assert!(row.y + row.height - end < (BOTTOM_CELLS + 1.0) * cell + 2.0 * cell);
    }
}
