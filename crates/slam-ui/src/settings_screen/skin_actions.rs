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
        Grow {
            value: ((text_height + cell - rects[0].height) / cell)
                .ceil()
                .max(0.0) as u8,
            hint: ((view.caption.layout.height() - 2.5 * cell) / cell)
                .ceil()
                .max(0.0) as u8,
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
            y: rects[0].y + rects[0].height + layout.cell() * 1.5,
            height: layout.cell() * (2.5 + f32::from(grow.hint)),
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
