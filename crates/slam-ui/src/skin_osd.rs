//! The line of a skin change (`skin-osd`), in the place of lazer's on-screen display: at the
//! middle of the window, three quarters down, over every screen and a play, taking no
//! input. A see-through pill with the new skin's name between its neighbours' in the list.
//!
//! [`SkinOsd`] is the update side: a press shows it or keeps it up, and the names step to
//! the side of the press. Nothing queues: the line always shows the last press.
//! [`SkinOsdView`] draws a [`SkinOsdFrame`].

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
use crate::widgets::{Look, draw, push_left};

/// The line's sizes, in the menu's points (ADR-0214): the mockup's pixels at 1080p.
const PAD: f32 = crate::theme::typography::units(25.0);
const PAD_Y: f32 = crate::theme::typography::units(10.0);
const GAP: f32 = crate::theme::typography::units(16.0);
/// How much of the room beside the name's column each neighbour takes.
const SIDE_SHARE: f32 = 0.27;
/// How far the names travel as one takes the other's place.
const NAME_SLIDE: f32 = crate::theme::typography::units(28.0);
/// Where its middle stands, a part of the window's height (lazer's on-screen display).
const HEIGHT_AT: f32 = 0.75;
/// The texts of one skin; cloning shares them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinOsdWords {
    pub name: Arc<str>,
    /// The skins before and after it in the list, with their arrows.
    pub previous: Arc<str>,
    pub next: Arc<str>,
}

/// The window on the update thread.
#[derive(Clone, Debug, Default)]
pub struct SkinOsd {
    words: SkinOsdWords,
    /// The names it steps away from.
    before: SkinOsdWords,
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
    pub before: SkinOsdWords,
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
        self.before = std::mem::replace(&mut self.words, words);
        self.from = from;
        self.pressed_ns = Some(now_ns);
        self.key = self.key.wrapping_add(1);
    }

    /// How visible the window is at `now_ns`, 0 to 1.
    pub fn opacity(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.pressed_ns
            .map_or(0.0, |at| opacity(at, self.from, now_ns, theme))
    }

    /// Whether the window is on screen, or coming, at `now_ns`.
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
            before: self.before.clone(),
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

/// The three names of one skin, laid out.
struct Names {
    /// The skin before, the skin, the skin after.
    lines: [Line; 3],
}

impl Names {
    fn new() -> Names {
        Names {
            lines: std::array::from_fn(|_| Line::new("")),
        }
    }

    fn height(&self) -> f32 {
        self.lines
            .iter()
            .map(|line| line.layout.height())
            .fold(0.0, f32::max)
    }
}

/// The draw side.
pub struct SkinOsdView {
    theme: Theme,
    type_setter: Typesetter,
    /// The press, the scale and the window's width laid out for.
    laid: Option<(u64, f32, f32)>,
    names: Names,
    before: Names,
}

impl SkinOsdView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme) -> SkinOsdView {
        SkinOsdView {
            theme,
            type_setter: Typesetter::new(registry, theme.font_weight),
            laid: None,
            names: Names::new(),
            before: Names::new(),
        }
    }

    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// The line in a `width` × `height` window, `text_height` pixels of names in it.
    fn plate(&self, width: f32, height: f32, text_height: f32) -> Rect {
        let scale = self.theme.scale(height);
        let w = (self.theme.skin_osd_width * scale).min(width);
        let h = (self.theme.skin_osd_height * scale).max(text_height + 2.0 * PAD_Y * scale);
        Rect {
            x: (width - w) / 2.0,
            y: height * HEIGHT_AT - h / 2.0,
            width: w,
            height: h,
        }
    }

    /// The columns of the three names in `plate`.
    fn columns(plate: &Rect, scale: f32) -> [Rect; 3] {
        let (pad, gap) = (PAD * scale, GAP * scale);
        let room = (plate.width - 2.0 * (pad + gap)).max(0.0);
        let side = room * SIDE_SHARE;
        let column = |x: f32, width: f32| Rect {
            x: plate.x + x,
            width,
            ..*plate
        };
        [
            column(pad, side),
            column(pad + side + gap, room - 2.0 * side),
            column(plate.width - pad - side, side),
        ]
    }

    /// Lays the names out when a press or the window changed them. Allocates then.
    fn lay_out(&mut self, frame: &SkinOsdFrame, width: f32, height: f32) {
        let scale = self.theme.scale(height);
        if self.laid == Some((frame.key, scale, width)) {
            return;
        }
        self.laid = Some((frame.key, scale, width));
        let theme = self.theme;
        let columns = Self::columns(&self.plate(width, height, 0.0), scale);
        let name = theme.heading_face(theme.skin_osd_name_size * scale);
        let side = theme.regular_face(theme.skin_osd_side_size * scale);
        for (names, words) in [
            (&mut self.names, &frame.words),
            (&mut self.before, &frame.before),
        ] {
            let texts = [&words.previous, &words.name, &words.next];
            for (i, (line, text)) in names.lines.iter_mut().zip(texts).enumerate() {
                line.text.clear();
                line.text.push_str(text);
                let face = if i == 1 { name } else { side };
                // Long names wrap: no ellipsis (ADR-0221).
                self.type_setter
                    .lay_out_wrapped(line, face, columns[i].width);
            }
        }
    }

    /// Draws the line of `frame` at `now_ns`.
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
    ) {
        let theme = self.theme;
        let alpha = frame.opacity(now_ns, &theme);
        let Some(pressed_ns) = frame.pressed_ns.filter(|_| alpha > 0.0) else {
            return;
        };
        self.lay_out(frame, width, height);
        let scale = theme.scale(height);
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
        let (from, to) = (self.before.height(), self.names.height());
        let plate = self.plate(width, height, from + (to - from) * turn);
        let first = (shapes.len(), text.len());
        let fill = Color {
            a: theme.skin_osd_alpha,
            ..theme.bg[0]
        };
        let radius = (plate.height / scale / 2.0).min(theme.skin_osd_radius);
        let look = Look::Radius(radius);
        draw(shapes, white, &plate, fill, look, &theme, scale);
        // A thin rim, to stand off a dark screen.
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
        let slide = if moves {
            f32::from(frame.step) * NAME_SLIDE * scale
        } else {
            0.0
        };
        let columns = Self::columns(&plate, scale);
        let mut row = |names: &Names, shift: f32, opacity: f32| {
            if opacity <= 0.0 {
                return;
            }
            for (i, (line, column)) in names.lines.iter().zip(&columns).enumerate() {
                let free = (column.width - line.layout.width()).max(0.0);
                // The neighbours keep to their sides, the name to the middle.
                let inset = [0.0, free / 2.0, free][i];
                let ink = faded(theme.text, opacity * if i == 1 { 1.0 } else { 0.72 });
                push_left(text, line, column, inset + shift, ink, glyphs, &theme);
            }
        };
        if turn < 1.0 {
            row(&self.before, -slide * turn, 1.0 - 2.0 * turn);
        }
        let came = if frame.step == 0 {
            1.0
        } else {
            2.0 * turn - 1.0
        };
        row(&self.names, slide * (1.0 - turn), came);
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
            name: Arc::from(name),
            ..SkinOsdWords::default()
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
        assert_eq!(&*frame.before.name, "B");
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

    #[test]
    fn the_names_keep_to_their_columns_inside_the_line() {
        let theme = Theme::default();
        let mut view = SkinOsdView::new(Arc::new(FontRegistry::with_builtin()), theme);
        let mut osd = SkinOsd::default();
        let long = "Seoul v11, a very long skin folder name that wraps onto more lines";
        osd.show(
            SkinOsdWords {
                name: Arc::from(long),
                previous: Arc::from(long),
                next: Arc::from("Aristia"),
            },
            1,
            0,
            &theme,
        );
        let (width, height) = (1920.0, 1080.0);
        view.lay_out(&osd.frame(), width, height);
        let text_height = view.names.height();
        let plate = view.plate(width, height, text_height);
        assert!(
            plate.height > view.plate(width, height, 0.0).height,
            "it grows"
        );
        assert!(plate.height >= text_height);
        let columns = SkinOsdView::columns(&plate, theme.scale(height));
        for (line, column) in view.names.lines.iter().zip(&columns) {
            assert!(line.layout.width() <= column.width + 0.5);
            assert!(column.x >= plate.x);
            assert!(column.x + column.width <= plate.x + plate.width + 0.01);
        }
        for pair in columns.windows(2) {
            assert!(pair[0].x + pair[0].width < pair[1].x);
        }
    }
}
