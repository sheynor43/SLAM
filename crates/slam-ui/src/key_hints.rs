//! The line of key hints at the bottom of a screen (ADR-0210): only what can be pressed
//! right now, each a key on a small plate and what it does.
//!
//! [`place`] is the look's geometry, shared with the play's menus, which draw their own
//! texts; [`KeyHintsView`] draws the line of the interface's screens.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, GlyphCache};

use crate::anim::{ease_in_out_cubic, progress};
use crate::i18n::Localizer;
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter, push_centred};
use crate::theme::{Theme, faded, typography};
use crate::widgets::{Look, draw};

/// Sizes in the menu's points: the mockup's pixels at 1080p.
pub const KEY_SIZE: f32 = typography::units(12.5);
pub const LABEL_SIZE: f32 = typography::units(14.0);
/// The key's plate: its height, the room beside its text and its corners.
pub const PLATE_HEIGHT: f32 = typography::units(22.0);
pub const PLATE_PAD: f32 = typography::units(9.0);
pub const PLATE_RADIUS: f32 = typography::units(6.0);
/// Between a plate and its label, and between two hints.
const LABEL_GAP: f32 = typography::units(8.0);
const HINT_GAP: f32 = typography::units(22.0);
/// How strong a label is against the interface's text.
pub const LABEL_ALPHA: f32 = 0.62;
/// The most hints a line has.
pub const MAX_HINTS: usize = 6;

/// Where one hint of a line goes, from the line's left edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HintPlace {
    pub plate_x: f32,
    pub plate_width: f32,
    pub label_x: f32,
}

/// The places of the hints whose key and label are `widths` pixels wide, at `scale` pixels
/// per point, in a line at most `room` wide: those that do not fit at the end are left out.
/// Returns how many are in, and the line's width. Does not allocate.
pub fn place(
    widths: &[[f32; 2]],
    scale: f32,
    room: f32,
    out: &mut [HintPlace; MAX_HINTS],
) -> (usize, f32) {
    let mut x = 0.0;
    let mut used = 0.0;
    let mut count = 0;
    for (slot, [key, label]) in out.iter_mut().zip(widths) {
        // A plate is at least square.
        let plate = (key + 2.0 * PLATE_PAD * scale).max(PLATE_HEIGHT * scale);
        let end = x + plate + LABEL_GAP * scale + label;
        if end > room {
            break;
        }
        *slot = HintPlace {
            plate_x: x,
            plate_width: plate,
            label_x: x + plate + LABEL_GAP * scale,
        };
        used = end;
        count += 1;
        x = end + HINT_GAP * scale;
    }
    (count, used)
}

/// What a hint says a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintLabel {
    Play,
    Select,
    Settings,
    HoldExit,
    Exit,
    Close,
    Back,
    Clear,
    Misses,
    Preview,
}

impl HintLabel {
    pub const ALL: [HintLabel; 10] = [
        HintLabel::Play,
        HintLabel::Select,
        HintLabel::Settings,
        HintLabel::HoldExit,
        HintLabel::Exit,
        HintLabel::Close,
        HintLabel::Back,
        HintLabel::Clear,
        HintLabel::Misses,
        HintLabel::Preview,
    ];

    /// The localization key of the label.
    pub fn key(self) -> &'static str {
        match self {
            HintLabel::Play => "key-hint-play",
            HintLabel::Select => "key-hint-select",
            HintLabel::Settings => "key-hint-settings",
            HintLabel::HoldExit => "key-hint-hold-exit",
            HintLabel::Exit => "key-hint-exit",
            HintLabel::Close => "key-hint-close",
            HintLabel::Back => "key-hint-back",
            HintLabel::Clear => "key-hint-clear",
            HintLabel::Misses => "key-hint-misses",
            HintLabel::Preview => "key-hint-preview",
        }
    }
}

/// The screen and state the line is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintContext {
    /// The logo alone; with the slam style the exit is held.
    MenuClosed {
        hold: bool,
    },
    MenuOpen,
    SongSelect,
    /// The song select with something typed into its search.
    SongSearch,
    Results,
    ResultsMisses,
}

/// A fixed keycap, the localized space bar, or the binding for settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintKey {
    Named(&'static str),
    Space,
    Settings,
}

impl HintContext {
    /// The hints, the most needed first: the last are the first left out.
    pub fn hints(self) -> &'static [(HintKey, HintLabel)] {
        use HintKey::{Named, Settings};
        use HintLabel as L;
        match self {
            HintContext::MenuClosed { hold: true } => &[
                (Named("Enter"), L::Play),
                (Settings, L::Settings),
                (Named("Esc"), L::HoldExit),
            ],
            HintContext::MenuClosed { hold: false } => &[
                (Named("Enter"), L::Play),
                (Settings, L::Settings),
                (Named("Esc"), L::Exit),
            ],
            HintContext::MenuOpen => &[
                (Named("Enter"), L::Select),
                (Settings, L::Settings),
                (Named("Esc"), L::Close),
            ],
            // The footer's buttons show their own keys.
            HintContext::SongSelect => &[(Named("Enter"), L::Play), (Named("Esc"), L::Back)],
            HintContext::SongSearch => &[(Named("Enter"), L::Play), (Named("Esc"), L::Clear)],
            // The retry button shows its own key.
            HintContext::Results => &[(Named("Esc"), L::Back)],
            HintContext::ResultsMisses => &[
                (Named("Esc"), L::Close),
                (Named("\u{2191}\u{2193}"), L::Misses),
                (HintKey::Space, L::Preview),
            ],
        }
    }
}

/// What the line shows; cloning shares the bound key's name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HintsFrame {
    /// `None`: no line.
    pub context: Option<HintContext>,
    /// The name of the key bound to the settings; empty when there is none.
    pub settings_key: Arc<str>,
}

/// The draw side.
pub struct KeyHintsView {
    theme: Theme,
    type_setter: Typesetter,
    labels: [Line; HintLabel::ALL.len()],
    keys: [Line; MAX_HINTS],
    space: String,
    /// What the keys and labels are laid out for.
    laid: Option<(HintContext, Arc<str>, f32)>,
    labels_scale: f32,
    /// Since when the line shown has been up.
    since_ns: u64,
    shown: Option<HintContext>,
}

impl KeyHintsView {
    /// Rebuilt with the other interface views on a language change.
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, localizer: &Localizer) -> KeyHintsView {
        KeyHintsView {
            theme,
            type_setter: Typesetter::new(registry, theme.font_weight),
            labels: HintLabel::ALL.map(|label| Line::new(&localizer.format(label.key(), None))),
            space: localizer.format("key-space", None).into_owned(),
            keys: std::array::from_fn(|_| Line::new("")),
            laid: None,
            labels_scale: 0.0,
            since_ns: 0,
            shown: None,
        }
    }

    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// Lays the texts out when the line or the scale changed. Allocates then.
    fn lay_out(&mut self, context: HintContext, settings_key: &Arc<str>, scale: f32) {
        if self.labels_scale != scale {
            self.labels_scale = scale;
            let face = Face {
                size: LABEL_SIZE * scale,
                weight: self.theme.font_weight,
                width: slam_text::NORMAL_WIDTH,
            };
            for line in &mut self.labels {
                self.type_setter.lay_out_face(line, face);
            }
            self.laid = None;
        }
        if self
            .laid
            .as_ref()
            .is_some_and(|(c, k, s)| *c == context && Arc::ptr_eq(k, settings_key) && *s == scale)
        {
            return;
        }
        let face = self.theme.heading_face(KEY_SIZE * scale);
        for (line, (key, _)) in self.keys.iter_mut().zip(context.hints()) {
            line.text.clear();
            line.text.push_str(match key {
                HintKey::Named(name) => name,
                HintKey::Space => &self.space,
                HintKey::Settings => settings_key,
            });
            self.type_setter.lay_out_face(line, face);
        }
        self.laid = Some((context, Arc::clone(settings_key), scale));
    }

    /// The line is not drawn this frame: when it comes back, it fades in again.
    pub fn hide(&mut self) {
        self.shown = None;
    }

    /// Draws the line of `frame` in `room`, `centred` in it or from its left edge, on a
    /// window `height` pixels high. It fades in when the line changes. Nothing with the
    /// hints off.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &HintsFrame,
        room: Rect,
        centred: bool,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = self.theme;
        let Some(context) = frame.context.filter(|_| theme.hotkey_hints) else {
            self.shown = None;
            return;
        };
        if self.shown != Some(context) {
            self.shown = Some(context);
            self.since_ns = now_ns;
        }
        let alpha = ease_in_out_cubic(progress(
            self.since_ns,
            now_ns,
            Theme::ns(theme.key_hints_fade_ms),
        ));
        let scale = theme.scale(height);
        self.lay_out(context, &frame.settings_key, scale);
        // A hint without a key (nothing bound) is left out.
        let mut widths = [[0.0; 2]; MAX_HINTS];
        let mut which = [0; MAX_HINTS];
        let mut n = 0;
        for (i, (key, label)) in context.hints().iter().enumerate() {
            if *key == HintKey::Settings && frame.settings_key.is_empty() {
                continue;
            }
            let at = HintLabel::ALL.iter().position(|l| l == label).unwrap_or(0);
            widths[n] = [self.keys[i].layout.width(), self.labels[at].layout.width()];
            which[n] = i;
            n += 1;
        }
        let mut places = [HintPlace::default(); MAX_HINTS];
        let (count, width) = place(&widths[..n], scale, room.width, &mut places);
        let left = if centred {
            room.x + (room.width - width) / 2.0
        } else {
            room.x
        };
        let mid = room.y + room.height / 2.0;
        for (place, &i) in places[..count].iter().zip(&which) {
            let plate = Rect {
                x: left + place.plate_x,
                y: mid - PLATE_HEIGHT * scale / 2.0,
                width: place.plate_width,
                height: PLATE_HEIGHT * scale,
            };
            draw(
                shapes,
                white,
                &plate,
                faded(theme.bg[3], alpha),
                Look::Radius(PLATE_RADIUS),
                &theme,
                scale,
            );
            push_centred(
                text,
                &self.keys[i],
                plate.centre(),
                faded(theme.text, alpha),
                glyphs,
                &theme,
            );
            let label = context.hints()[i].1;
            let at = HintLabel::ALL.iter().position(|l| *l == label).unwrap_or(0);
            let line = &self.labels[at];
            push_centred(
                text,
                line,
                [left + place.label_x + line.layout.width() / 2.0, mid],
                faded(theme.text, LABEL_ALPHA * alpha),
                glyphs,
                &theme,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_that_do_not_fit_are_left_out_from_the_end() {
        let widths = [[30.0, 40.0], [20.0, 40.0], [50.0, 60.0]];
        let mut out = [HintPlace::default(); MAX_HINTS];
        let (count, width) = place(&widths, 1.0, 1000.0, &mut out);
        assert_eq!(count, 3);
        assert_eq!(out[0].plate_x, 0.0);
        assert!(out[1].plate_x > out[0].label_x + 40.0);
        assert!(width <= 1000.0);
        let (fewer, narrow) = place(&widths, 1.0, width - 1.0, &mut out);
        assert_eq!(fewer, 2);
        assert!(narrow < width);
        assert_eq!(place(&widths, 1.0, 10.0, &mut out), (0, 0.0));
    }

    #[test]
    fn a_line_hidden_for_a_while_fades_in_again() {
        let mut view = KeyHintsView::new(
            Arc::new(slam_text::FontRegistry::with_builtin()),
            Theme::default(),
            &Localizer::builtin().unwrap(),
        );
        view.shown = Some(HintContext::SongSelect);
        view.hide();
        // The same line again is a change: its fade starts anew.
        assert_eq!(view.shown, None);
    }

    #[test]
    fn miss_preview_uses_the_localized_space_bar() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let loc = Localizer::builtin().unwrap();
        for (language, expected) in [("en", "Space"), ("zh-CN", "空格"), ("ru", "Пробел")] {
            loc.set_language(language).unwrap();
            let mut view = KeyHintsView::new(Arc::clone(&registry), Theme::default(), &loc);
            view.lay_out(HintContext::ResultsMisses, &Arc::from(""), 1.0);
            assert_eq!(view.keys[2].text, expected);
        }
    }

    #[test]
    fn every_context_fits_the_most_hints_a_line_has() {
        use HintContext::*;
        for context in [
            MenuClosed { hold: true },
            MenuClosed { hold: false },
            MenuOpen,
            SongSelect,
            SongSearch,
            Results,
            ResultsMisses,
        ] {
            assert!(!context.hints().is_empty());
            assert!(context.hints().len() <= MAX_HINTS, "{context:?}");
        }
    }
}
