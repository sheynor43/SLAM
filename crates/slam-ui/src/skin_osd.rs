//! The window of a skin change (`skin-osd`), in the place of lazer's on-screen display: at
//! the middle of the window, three quarters down, over every screen and a play, taking no
//! input. It shows the new skin's hit circle with its approach circle closing in, the
//! skin's place in the list, its name and its neighbours'.
//!
//! [`SkinOsd`] is the update side: a press shows it or keeps it up, and the name steps to
//! the side of the press. Nothing queues: the window always shows the last press.
//! [`SkinOsdView`] draws a [`SkinOsdFrame`]; the circle is the caller's to draw, from the
//! skin's images.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{FontRegistry, GlyphCache};

use crate::anim::{ease_in_out_cubic, progress};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Animations, Theme, faded};
use crate::toast::push_soft_shadow;
use crate::widgets::{Look, draw, push_left};

/// The window's sizes, in the menu's points (ADR-0214): the mockup's pixels at 1080p.
const PAD: f32 = crate::theme::typography::units(26.0);
const CIRCLE_BOX: f32 = crate::theme::typography::units(98.0);
const CIRCLE: f32 = crate::theme::typography::units(66.0);
const GAP: f32 = crate::theme::typography::units(22.0);
const LINE_GAP: f32 = crate::theme::typography::units(5.0);
/// How far the names travel as one takes the other's place.
const NAME_SLIDE: f32 = crate::theme::typography::units(28.0);
/// Where its middle stands, a part of the window's height (lazer's on-screen display).
const HEIGHT_AT: f32 = 0.75;
/// The approach circle's size against the circle's, closing from and to.
const APPROACH_FROM: f32 = 1.5;
const APPROACH_TO: f32 = 1.0;
/// The approach circle standing still, with the animations reduced or off.
const APPROACH_STILL: f32 = 1.44;

/// The texts of one skin; cloning shares them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinOsdWords {
    /// «Skin · 4 of 48».
    pub title: Arc<str>,
    pub name: Arc<str>,
    /// The skins before and after it in the list.
    pub neighbours: Arc<str>,
}

/// The window on the update thread.
#[derive(Clone, Debug, Default)]
pub struct SkinOsd {
    words: SkinOsdWords,
    /// The name it steps away from.
    before: Arc<str>,
    /// The last press, the change it shows, and how visible the window was then.
    pressed_ns: Option<u64>,
    from: f32,
    step: i8,
    key: u64,
}

/// What the draw side shows; cloning shares the texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinOsdFrame {
    pub words: SkinOsdWords,
    pub before: Arc<str>,
    pub pressed_ns: Option<u64>,
    from: f32,
    /// -1 to the previous skin, 1 to the next, 0 from hidden.
    pub step: i8,
    /// Changes with each press.
    pub key: u64,
}

/// How visible the window is at `now_ns` after a press at `pressed_ns` when it stood at
/// `from`: it comes in from there, stays, and goes.
fn opacity(pressed_ns: u64, from: f32, now_ns: u64, theme: &Theme) -> f32 {
    let into = ease_in_out_cubic(progress(
        pressed_ns,
        now_ns,
        Theme::ns(theme.skin_osd_in_ms),
    ));
    let gone_from = pressed_ns.saturating_add(Theme::ns(theme.skin_osd_hold_ms));
    let out = if now_ns < gone_from {
        0.0
    } else {
        ease_in_out_cubic(progress(
            gone_from,
            now_ns,
            Theme::ns(theme.skin_osd_out_ms),
        ))
    };
    (from + (1.0 - from) * into) * (1.0 - out)
}

impl SkinOsd {
    /// A skin key at `now_ns` chose the skin of `words`, `step` the way it went through the
    /// list (-1, 1).
    pub fn show(&mut self, words: SkinOsdWords, step: i8, now_ns: u64, theme: &Theme) {
        let from = self.opacity(now_ns, theme);
        // From hidden there is nothing to step away from.
        self.step = if from > 0.0 { step.signum() } else { 0 };
        self.before = std::mem::replace(&mut self.words, words).name;
        self.from = from;
        self.pressed_ns = Some(now_ns);
        self.key = self.key.wrapping_add(1);
    }

    /// How visible the window is at `now_ns`, 0 to 1.
    pub fn opacity(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.pressed_ns
            .map_or(0.0, |at| opacity(at, self.from, now_ns, theme))
    }

    /// Whether the window is on screen, or coming, at `now_ns`: its images are wanted.
    pub fn visible(&self, now_ns: u64, theme: &Theme) -> bool {
        self.pressed_ns.is_some_and(|at| {
            now_ns
                < at.saturating_add(
                    Theme::ns(theme.skin_osd_hold_ms) + Theme::ns(theme.skin_osd_out_ms),
                )
        })
    }

    /// What the draw side shows. Allocation-free.
    pub fn frame(&self) -> SkinOsdFrame {
        SkinOsdFrame {
            words: self.words.clone(),
            before: Arc::clone(&self.before),
            pressed_ns: self.pressed_ns,
            from: self.from,
            step: self.step,
            key: self.key,
        }
    }
}

impl SkinOsdFrame {
    /// How visible the window is at `now_ns`, 0 to 1.
    pub fn opacity(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.pressed_ns
            .map_or(0.0, |at| opacity(at, self.from, now_ns, theme))
    }
}

/// Where the circle of the new skin goes, for the caller to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CirclePlace {
    pub centre: [f32; 2],
    pub diameter: f32,
    /// The approach circle's size against the circle's, and its own opacity.
    pub approach: f32,
    pub approach_alpha: f32,
    pub opacity: f32,
}

/// The draw side.
pub struct SkinOsdView {
    theme: Theme,
    type_setter: Typesetter,
    /// The press and scale laid out for.
    laid: Option<(u64, f32)>,
    title: Line,
    name: Line,
    before: Line,
    neighbours: Line,
}

impl SkinOsdView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme) -> SkinOsdView {
        SkinOsdView {
            theme,
            type_setter: Typesetter::new(registry, theme.font_weight),
            laid: None,
            title: Line::new(""),
            name: Line::new(""),
            before: Line::new(""),
            neighbours: Line::new(""),
        }
    }

    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// The window in a `width` × `height` window, `text_height` pixels of texts in it.
    fn plate(&self, width: f32, height: f32, text_height: f32) -> Rect {
        let scale = self.theme.scale(height);
        let w = (self.theme.skin_osd_width * scale).min(width);
        let h = (self.theme.skin_osd_height * scale).max(text_height + 2.0 * PAD * scale);
        Rect {
            x: (width - w) / 2.0,
            y: height * HEIGHT_AT - h / 2.0,
            width: w,
            height: h,
        }
    }

    /// Lays the texts out when a press or the scale changed them. Allocates then.
    fn lay_out(&mut self, frame: &SkinOsdFrame, width: f32, height: f32) {
        let scale = self.theme.scale(height);
        if self.laid == Some((frame.key, scale)) {
            return;
        }
        self.laid = Some((frame.key, scale));
        let theme = self.theme;
        let room =
            (theme.skin_osd_width * scale).min(width) - (2.0 * PAD + CIRCLE_BOX + GAP) * scale;
        let title = theme.heading_face(theme.badge_text_size * scale);
        let name = theme.heading_face(theme.skin_osd_name_size * scale);
        let small = theme.regular_face(theme.note_size * scale);
        for (line, text, face) in [
            (&mut self.title, &frame.words.title, title),
            (&mut self.name, &frame.words.name, name),
            (&mut self.before, &frame.before, name),
            (&mut self.neighbours, &frame.words.neighbours, small),
        ] {
            line.text.clear();
            line.text.push_str(text);
            // Long names wrap: no ellipsis (ADR-0221).
            self.type_setter.lay_out_wrapped(line, face, room);
        }
    }

    /// Draws the window of `frame` at `now_ns`; `circle` draws the skin's circle in it.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &SkinOsdFrame,
        width: f32,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
        circle: &mut dyn FnMut(&mut ShapeBatch, CirclePlace),
    ) {
        let theme = self.theme;
        let alpha = frame.opacity(now_ns, &theme);
        let Some(pressed_ns) = frame.pressed_ns.filter(|_| alpha > 0.0) else {
            return;
        };
        self.lay_out(frame, width, height);
        let scale = theme.scale(height);
        let gap = LINE_GAP * scale;
        let heights = [
            self.title.layout.height(),
            self.name.layout.height(),
            self.neighbours.layout.height(),
        ];
        let text_height = heights.iter().sum::<f32>() + 2.0 * gap;
        let plate = self.plate(width, height, text_height);
        let first = (shapes.len(), text.len());
        // As opaque as a toast, and standing off the screen as it does: its soft shadow
        // and a thin rim.
        let fill = Color {
            a: theme.skin_osd_alpha,
            ..theme.bg[1]
        };
        let radius = theme.skin_osd_radius;
        push_soft_shadow(
            shapes,
            white,
            plate,
            radius * scale,
            theme.notice_toast_shadow,
            &theme,
            scale,
            1.0,
        );
        draw(
            shapes,
            white,
            &plate,
            fill,
            Look::Radius(radius),
            &theme,
            scale,
        );
        shapes.push_shape(&Shape {
            radius: radius * scale,
            outline: scale.max(1.0),
            ..Shape::new(
                white.texture,
                white.uv,
                [plate.x, plate.y],
                [plate.width, plate.height],
                faded(theme.text, 0.10),
            )
        });
        let moves = theme.animations == Animations::Full;
        let approach_ns = Theme::ns(theme.skin_osd_approach_ms);
        let phase = (now_ns.saturating_sub(pressed_ns) % approach_ns) as f32 / approach_ns as f32;
        let (approach, approach_alpha) = if moves {
            (
                APPROACH_FROM + (APPROACH_TO - APPROACH_FROM) * phase,
                (phase * 4.0).min(1.0),
            )
        } else {
            (APPROACH_STILL, 1.0)
        };
        circle(
            shapes,
            CirclePlace {
                centre: [
                    plate.x + (PAD + CIRCLE_BOX / 2.0) * scale,
                    plate.y + plate.height / 2.0,
                ],
                diameter: CIRCLE * scale,
                approach,
                approach_alpha,
                opacity: 1.0,
            },
        );
        let x = plate.x + (PAD + CIRCLE_BOX + GAP) * scale;
        let mut y = plate.y + (plate.height - text_height) / 2.0;
        let line_rect = |y: f32, height: f32| Rect {
            x,
            y,
            width: (plate.x + plate.width - PAD * scale - x).max(0.0),
            height,
        };
        push_left(
            text,
            &self.title,
            &line_rect(y, heights[0]),
            0.0,
            faded(theme.text, 0.7),
            glyphs,
            &theme,
        );
        y += heights[0] + gap;
        // The names take each other's place, from the side of the press.
        let turn = if frame.step == 0 {
            1.0
        } else {
            ease_in_out_cubic(progress(
                pressed_ns,
                now_ns,
                Theme::ns(theme.skin_osd_slide_ms),
            ))
        };
        let slide = if moves {
            f32::from(frame.step) * NAME_SLIDE * scale
        } else {
            0.0
        };
        let name = line_rect(y, heights[1]);
        if turn < 1.0 {
            push_left(
                text,
                &self.before,
                &name,
                -slide * turn,
                faded(theme.text, (1.0 - 2.0 * turn).max(0.0)),
                glyphs,
                &theme,
            );
        }
        let came = if frame.step == 0 {
            1.0
        } else {
            (2.0 * turn - 1.0).max(0.0)
        };
        push_left(
            text,
            &self.name,
            &name,
            slide * (1.0 - turn),
            faded(theme.text, came),
            glyphs,
            &theme,
        );
        y += heights[1] + gap;
        push_left(
            text,
            &self.neighbours,
            &line_rect(y, heights[2]),
            0.0,
            theme.disabled_text,
            glyphs,
            &theme,
        );
        // A light rise as it comes.
        let rise = if moves && now_ns < pressed_ns + Theme::ns(theme.skin_osd_in_ms) {
            theme.skin_osd_rise * scale * (1.0 - alpha)
        } else {
            0.0
        };
        let map = Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, rise]);
        let tint = [1.0, 1.0, 1.0, alpha];
        shapes.transform_from(first.0, &map, tint);
        text.transform_from(first.1, &map, tint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn words(name: &str) -> SkinOsdWords {
        SkinOsdWords {
            title: Arc::from("Skin"),
            name: Arc::from(name),
            neighbours: Arc::from(""),
        }
    }

    #[test]
    fn it_fades_in_stays_after_the_last_press_and_goes_slowly() {
        let theme = Theme::default();
        let mut osd = SkinOsd::default();
        assert!(!osd.visible(0, &theme));
        osd.show(words("A"), 1, 0, &theme);
        let in_ms = theme.skin_osd_in_ms as u64 * MS;
        let hold = theme.skin_osd_hold_ms as u64 * MS;
        let out = theme.skin_osd_out_ms as u64 * MS;
        assert_eq!(osd.opacity(0, &theme), 0.0);
        assert!(osd.opacity(in_ms / 4, &theme) < 0.25, "gentle at the start");
        assert_eq!(osd.opacity(in_ms, &theme), 1.0);
        assert_eq!(osd.opacity(hold, &theme), 1.0);
        let half = osd.opacity(hold + out / 2, &theme);
        assert!(half > 0.3 && half < 0.7, "{half}");
        assert!(osd.visible(hold + out - 1, &theme));
        assert!(!osd.visible(hold + out, &theme));
        assert_eq!(osd.opacity(hold + out, &theme), 0.0);
    }

    #[test]
    fn a_press_while_it_shows_keeps_it_up_and_steps_the_name_without_queueing() {
        let theme = Theme::default();
        let mut osd = SkinOsd::default();
        osd.show(words("A"), 1, 0, &theme);
        assert_eq!(osd.frame().step, 0, "from hidden nothing steps away");
        let at = 1000 * MS;
        osd.show(words("B"), 1, at, &theme);
        osd.show(words("C"), -1, at + MS, &theme);
        let frame = osd.frame();
        assert_eq!(&*frame.words.name, "C");
        assert_eq!(&*frame.before, "B");
        assert_eq!(frame.step, -1);
        assert_eq!(osd.opacity(at + MS, &theme), 1.0, "no blink");
        let hold = theme.skin_osd_hold_ms as u64 * MS;
        assert_eq!(osd.opacity(at + hold, &theme), 1.0, "counted from the last");
        // Pressed while going: it comes back from where it was.
        let going = at + MS + hold + 300 * MS;
        let was = osd.opacity(going, &theme);
        assert!(was > 0.0 && was < 1.0);
        osd.show(words("D"), 1, going, &theme);
        assert!((osd.opacity(going, &theme) - was).abs() < 1e-6);
    }

    #[test]
    fn off_it_is_instant_and_still_stays() {
        let theme = Theme::default().with_animations(Animations::Off, 1.0);
        let mut osd = SkinOsd::default();
        osd.show(words("A"), 1, 0, &theme);
        assert_eq!(osd.opacity(MS, &theme), 1.0);
        assert!(osd.visible(1000 * MS, &theme));
    }
}
