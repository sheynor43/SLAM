//! Screen B's footer (ADR-0248, ADR-0249, ADR-0301): the bar of buttons along the bottom.

use slam_render::Color;

use super::{BoardMotion, BoardView};
use crate::menu::Rect;
use crate::results::board::{BarButton, FOOTER_RADIUS, ResultsDetail};
use crate::results::parts::footer_geometry;
use crate::results::pen::Pen;
use crate::settings_screen::icons::Icon;
use crate::theme::faded;

impl BoardView {
    pub(super) fn push_bar(
        &self,
        pen: &mut Pen<'_>,
        size: [f32; 2],
        detail: Option<&ResultsDetail>,
        motion: &BoardMotion,
        notice: f32,
        lazer: bool,
    ) {
        let s = pen.s;
        let (bar, buttons) = footer_geometry(size, s);
        let t = *pen.theme;
        let hover = &motion.bar_hover;
        if lazer {
            self.push_lazer_bar(pen, bar, &buttons, detail, motion);
            return;
        }
        // The song select's footer (ADR-0175, ADR-0249): the bar in the screen's darkest
        // fill with its shadow above; Back a chevron and its word with a fill only under the
        // pointer, the others flat buttons with their key hint where they have one.
        pen.panel(&bar, t.bg[0], 0.0);
        let exportable = detail.is_some_and(|d| d.replay_saved);
        let mix = |a: Color, b: Color, k: f32| Color {
            r: a.r + (b.r - a.r) * k,
            g: a.g + (b.g - a.g) * k,
            b: a.b + (b.b - a.b) * k,
            a: a.a + (b.a - a.a) * k,
        };
        for button in BarButton::ALL {
            let i = button as usize;
            let r = buttons[i];
            let enabled = match button {
                BarButton::Replay => false,
                BarButton::Export => exportable,
                _ => true,
            };
            let press = if enabled { motion.bar_press[i] } else { 0.0 };
            let hot = if enabled { hover[i].max(press) } else { 0.0 };
            let first = (pen.shapes.len(), pen.text.len());
            let mut fill = mix(t.bg[3], t.bg[4], hot);
            if button == BarButton::Back {
                fill.a *= hot;
            }
            pen.rect(&r, fill, FOOTER_RADIUS);
            let ink = if !enabled {
                faded(t.text, 0.42)
            } else if button == BarButton::Back {
                faded(t.text, 0.65 + 0.35 * hover[i])
            } else {
                t.text
            };
            let cy = r.y + r.height / 2.0;
            let label = &self.buttons[i];
            if button == BarButton::Back {
                let side = r.height * 0.42;
                let total = side + 4.0 * s + label.layout.width();
                let x = r.x + (r.width - total) / 2.0;
                pen.icon(Icon::ChevronLeft, [x + side / 2.0, cy], side, ink);
                pen.left(label, x + side + 4.0 * s, cy, ink);
            } else {
                let hinted = button == BarButton::Retry && t.hotkey_hints;
                let chip_w = self.retry_key.layout.width() + 10.0 * s;
                let (hint, gap) = if hinted {
                    (chip_w, 8.0 * s)
                } else {
                    (0.0, 0.0)
                };
                let total = label.layout.width() + gap + hint;
                let x = r.x + (r.width - total) / 2.0;
                pen.left(label, x, cy, ink);
                if hinted {
                    let h = self.retry_key.layout.height() + 4.0 * s;
                    let key = Rect {
                        x: x + label.layout.width() + gap,
                        y: cy - h / 2.0,
                        width: chip_w,
                        height: h,
                    };
                    pen.rect(&key, t.bg[4], 4.0);
                    pen.left(&self.retry_key, key.x + 5.0 * s, cy, faded(t.text, 0.42));
                }
            }
            // A press pops the button a little larger, as the song select's footer does.
            if press > 0.0 {
                let map = slam_render::sprite::Affine::about(
                    r.centre(),
                    1.0 + t.footer_pop * press,
                    0.0,
                    [0.0, 0.0],
                );
                pen.shapes.transform_from(first.0, &map, [1.0; 4]);
                pen.text.transform_from(first.1, &map, [1.0; 4]);
            }
        }
        if notice > 0.0 {
            let anchor = buttons[BarButton::Replay as usize];
            let w = self.notice.layout.width() + 24.0 * s;
            let h = 34.0 * s;
            let r = Rect {
                x: anchor.x,
                y: anchor.y - h - 10.0 * s,
                width: w,
                height: h,
            };
            let alpha = pen.alpha;
            pen.alpha = alpha * notice;
            pen.panel(&r, t.widget_popup_fill, 8.0);
            pen.left(&self.notice, r.x + 12.0 * s, r.y + h / 2.0, t.text);
            pen.alpha = alpha;
        }
    }

    /// lazer's footer (ADR-0311): its dark bar, the buttons leaning, Back in its pink,
    /// Retry in blue and the replay in green, at SLAM's places so the clicks stay.
    fn push_lazer_bar(
        &self,
        pen: &mut Pen<'_>,
        bar: Rect,
        buttons: &[Rect; BarButton::COUNT],
        detail: Option<&ResultsDetail>,
        motion: &BoardMotion,
    ) {
        let ink = super::argon::colours::Ink::of(pen.theme);
        let s = pen.s;
        pen.rect(&bar, ink.background5, 0.0);
        let exportable = detail.is_some_and(|d| d.replay_saved);
        for button in BarButton::ALL {
            let i = button as usize;
            let r = buttons[i];
            let enabled = match button {
                BarButton::Replay => false,
                BarButton::Export => exportable,
                _ => true,
            };
            let hot = if enabled {
                motion.bar_hover[i].max(motion.bar_press[i])
            } else {
                0.0
            };
            let base = match button {
                BarButton::Back => ink.back,
                BarButton::Retry => ink.retry,
                BarButton::Replay => ink.replay,
                BarButton::Export => ink.export,
            };
            let lift = Color {
                r: base.r + (1.0 - base.r) * 0.18 * hot,
                g: base.g + (1.0 - base.g) * 0.18 * hot,
                b: base.b + (1.0 - base.b) * 0.18 * hot,
                a: if enabled { 1.0 } else { 0.45 },
            };
            // Straight, as the song select's buttons are (ADR-0313).
            pen.rect(&r, lift, FOOTER_RADIUS);
            let ink = if enabled {
                Color::WHITE
            } else {
                faded(Color::WHITE, 0.55)
            };
            let cy = r.y + r.height / 2.0;
            let label = &self.buttons[i];
            if button == BarButton::Back {
                let side = r.height * 0.42;
                let total = side + 6.0 * s + label.layout.width();
                let x = r.x + (r.width - total) / 2.0;
                pen.icon(Icon::ChevronLeft, [x + side / 2.0, cy], side, ink);
                pen.left(label, x + side + 6.0 * s, cy, ink);
            } else {
                pen.centred(label, [r.x + r.width / 2.0, cy], ink);
            }
        }
    }
}
