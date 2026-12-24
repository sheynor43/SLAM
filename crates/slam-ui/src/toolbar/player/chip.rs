//! The player in the bar (ADR-0232): the chip (cover thumbnail, beat bars, title and
//! artist) of the button view, and the pill (turning disc, texts, beat dot, transport
//! buttons) of the pill view; and the disc, which the pill's popup shares.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{Clip, GlyphCache};

use super::anim::{approach, ease_in_out, fade_ms};
use super::layout::design;
use super::snapshot::PlayerArt;
use super::view::PlayerView;
use super::{NowPlayingText, ToolbarLayout, push_cover};
use crate::anim::ease_out_cubic;
use crate::menu::Rect;
use crate::menu::view::Typesetter;
use crate::settings_screen::icons;
use crate::theme::{Animations, Theme, faded};
use crate::toolbar::{Target, ToolbarFrame, ToolbarStyle, pin_theme, push_pin_plate, surfaces};

/// How high each of the beat bars goes on the beat, 0 to 1.
const BAR_WEIGHTS: [f32; 4] = [0.7, 1.0, 0.85, 0.55];

impl PlayerView {
    /// Draws the player's item of the bar into `rect`: the chip or the pill. Does not
    /// allocate once the texts are laid out.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::toolbar) fn push_item(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &ToolbarLayout,
        rect: Rect,
        frame: &ToolbarFrame,
        words: &NowPlayingText,
        art: &PlayerArt,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = layout.theme;
        let now = &frame.now_playing;
        let rects = layout.player_rects(0.0);
        self.follow(
            type_setter,
            &theme,
            words,
            [rects.title.width, rects.artist.width, rects.title.height],
            frame.player.is_some() && theme.animations != Animations::Off,
        );
        let cover = art.playing().filter(|_| now.available);
        self.step_chip(cover, now_ns, &theme);
        // A held plate shrinks about its centre and comes back (ADR-0233).
        let dt = self
            .plate_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        self.plate_ns = Some(now_ns);
        self.plate_down = approach(
            self.plate_down,
            f32::from(frame.player_pressed),
            dt,
            fade_ms(&theme, theme.player_press_ms),
        );
        let lit_target = f32::from(
            (frame.drag.is_none() && frame.hover == Some(Target::Player)) || frame.player.is_some(),
        );
        self.plate_lit = if theme.animations == Animations::Off {
            lit_target
        } else {
            approach(
                self.plate_lit,
                lit_target,
                dt,
                fade_ms(&theme, theme.player_hover_ms),
            )
        };
        if layout.is_pill() {
            self.push_pill(shapes, text, glyphs, layout, rect, frame, now_ns, white);
        } else {
            let active = frame.player.is_some();
            let parts = layout.chip_parts_in(rect);
            let bar = layout.player_bar_scale();
            let mut compact = pin_theme(&theme);
            let mark = (shapes.len(), text.len());
            if theme.toolbar_style == ToolbarStyle::Fade {
                if self.plate_lit > 0.0 {
                    push_pin_plate(
                        shapes,
                        white,
                        parts.plate,
                        &compact,
                        bar,
                        false,
                        true,
                        ease_out_cubic(self.plate_lit),
                    );
                }
            } else {
                compact.button_hover_fill = Color::mix(
                    compact.bg[2],
                    compact.button_hover_fill,
                    ease_out_cubic(self.plate_lit),
                );
                push_pin_plate(shapes, white, parts.plate, &compact, bar, active, true, 1.0);
            }
            self.push_thumb(
                shapes,
                text,
                glyphs,
                &parts.thumb,
                now.available,
                &theme,
                bar,
                white,
            );
            if parts.bars.width > 0.0 {
                self.push_bars(shapes, &parts.bars, now, &theme, now_ns, white);
            }
            self.push_texts(text, glyphs, &parts.text, now.available, &theme, bar);
            self.press_plate(shapes, text, mark, &parts.plate, &theme);
        }
    }

    /// Shrinks the plate drawn since `mark` about its centre while it is held down.
    fn press_plate(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        mark: (usize, usize),
        plate: &Rect,
        theme: &Theme,
    ) {
        if self.plate_down <= 0.0 || theme.animations != Animations::Full {
            return;
        }
        let size = 1.0 - (1.0 - theme.player_press_scale) * ease_in_out(self.plate_down);
        let map = Affine::about(plate.centre(), size, 0.0, [0.0, 0.0]);
        shapes.transform_from(mark.0, &map, [1.0; 4]);
        text.transform_from(mark.1, &map, [1.0; 4]);
    }

    /// Steps the cross-fades of the bar's texts and cover (ADR-0233): a new track's title,
    /// artist and cover fade in over the old in `player_swap_ms` and `player_cover_ms`.
    pub(super) fn step_chip(&mut self, cover: Option<AtlasRegion>, now_ns: u64, theme: &Theme) {
        let dt = self
            .chip_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        let first = self.chip_ns.is_none();
        self.chip_ns = Some(now_ns);
        let off = theme.animations == Animations::Off;
        if cover != self.chip_cover {
            self.chip_old_cover = self.chip_cover.filter(|_| !first && !off);
            self.chip_cover = cover;
            self.chip_cover_mix = if first || off { 1.0 } else { 0.0 };
        }
        if off {
            self.chip_swap = 1.0;
            self.chip_cover_mix = 1.0;
        } else {
            self.chip_swap = approach(
                self.chip_swap,
                1.0,
                dt,
                fade_ms(theme, theme.player_swap_ms),
            );
            self.chip_cover_mix = approach(
                self.chip_cover_mix,
                1.0,
                dt,
                fade_ms(theme, theme.player_cover_ms),
            );
        }
        if self.chip_swap >= 1.0 {
            self.has_old_chip = false;
        }
        if self.chip_cover_mix >= 1.0 {
            self.chip_old_cover = None;
        }
    }

    /// `cover` over the one it replaces, which fades out under it as the mix rises.
    pub(super) fn push_covers(&self, shapes: &mut ShapeBatch, plate: &Shape, mix: f32) {
        let mix = ease_out_cubic(mix);
        if let Some(old) = self.chip_old_cover.filter(|_| mix < 1.0) {
            push_cover(
                shapes,
                old,
                plate,
                if self.chip_cover.is_some() {
                    1.0
                } else {
                    1.0 - mix
                },
            );
        }
        if let Some(region) = self.chip_cover {
            push_cover(shapes, region, plate, mix);
        }
    }

    /// The rounded cover thumbnail, or a note on a plate when nothing plays or the
    /// picture is not ready.
    #[allow(clippy::too_many_arguments)]
    fn push_thumb(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rect: &Rect,
        available: bool,
        theme: &Theme,
        bar: f32,
        white: AtlasRegion,
    ) {
        let plate = Shape {
            radius: 6.0 * bar,
            ..Shape::new(
                white.texture,
                white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                theme.bg[3],
            )
        };
        shapes.push_shape(&plate);
        self.push_covers(shapes, &plate, self.chip_cover_mix);
        if !available || self.chip_cover.is_none() {
            icons::push_icon(
                text,
                glyphs,
                rect,
                0.62,
                faded(theme.text, 0.6 * ease_out_cubic(self.chip_cover_mix)),
                icons::NOTE,
                theme,
            );
        }
    }

    /// Four bars that jump on the beat; still and low while paused.
    fn push_bars(
        &self,
        shapes: &mut ShapeBatch,
        rect: &Rect,
        now: &super::NowPlayingFrame,
        theme: &Theme,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let n = BAR_WEIGHTS.len() as f32;
        // Bars and gaps of one width: n bars, n - 1 gaps, 2n - 1 steps.
        let step = rect.width / (2.0 * n - 1.0);
        let seconds = (now_ns as f64 / 1e9) as f32;
        for (i, weight) in BAR_WEIGHTS.iter().enumerate() {
            let level = if !now.available || now.paused || theme.animations != Animations::Full {
                0.22
            } else {
                match now.beat {
                    Some(beat) => 0.28 + 0.72 * (beat.clamp(0.0, 1.0) * weight).min(1.0),
                    None => 0.4 + 0.25 * (seconds * 3.0 + i as f32 * 1.7).sin(),
                }
            };
            let height = (rect.height * level).max(step);
            let x = rect.x + 2.0 * step * i as f32;
            shapes.push_shape(&Shape {
                radius: step / 2.0,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [x, rect.y + rect.height - height],
                    [step, height],
                    faded(theme.primary_light, if now.available { 1.0 } else { 0.4 }),
                )
            });
        }
    }

    /// The title (bold) and after it the artist (dim), cut where `rect` ends; the artist
    /// goes first when there is not room for both. Nothing playing shows its own line. A
    /// track's texts fade in over the previous one's.
    fn push_texts(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rect: &Rect,
        available: bool,
        theme: &Theme,
        bar: f32,
    ) {
        if rect.width <= 0.0 {
            return;
        }
        let right = rect.x + rect.width;
        let line_y = |height: f32| rect.y + (rect.height - height) / 2.0;
        let mut put = |line: &crate::menu::view::Line, x: f32, y: f32, colour: Color| {
            let width = line.layout.width();
            let clip = Clip {
                left: x,
                right,
                fade_left: 0.0,
                fade_right: if x + width > right { 8.0 * bar } else { 0.0 },
            };
            crate::text::push_text_clipped(
                text,
                &line.layout,
                [x, y],
                colour,
                &clip,
                glyphs,
                theme,
            );
        };
        if !available {
            let y = line_y(self.chip_nothing.layout.height());
            put(&self.chip_nothing, rect.x, y, faded(theme.text, 0.7));
            return;
        }
        let mix = ease_out_cubic(self.chip_swap);
        let mut put_pair =
            |title: &crate::menu::view::Line, artist: &crate::menu::view::Line, alpha: f32| {
                let y = line_y(title.layout.height());
                put(title, rect.x, y, faded(theme.text, alpha));
                let after = rect.x + title.layout.width() + design::GAP * bar;
                if after + 18.0 * bar < right {
                    // Smaller, on the title's baseline.
                    let base = |line: &crate::menu::view::Line| {
                        line.layout.lines().first().map_or(0.0, |l| l.baseline)
                    };
                    let y = y + base(title) - base(artist);
                    put(artist, after, y, faded(theme.text, 0.62 * alpha));
                }
            };
        if self.has_old_chip && mix < 1.0 {
            put_pair(&self.old_chip_title, &self.old_chip_artist, 1.0 - mix);
        }
        put_pair(&self.chip_title, &self.chip_artist, mix);
    }

    /// The pill: a round plate with the disc, the texts, the beat dot and four buttons.
    #[allow(clippy::too_many_arguments)]
    fn push_pill(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &ToolbarLayout,
        rect: Rect,
        frame: &ToolbarFrame,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = layout.theme;
        let now = &frame.now_playing;
        let bar = layout.player_bar_scale();
        let parts = layout.pill_parts_in(rect);
        let active = frame.player.is_some();
        let lit = ease_out_cubic(self.plate_lit);
        let plate = Shape {
            radius: parts.plate.height / 2.0,
            ..Shape::new(
                white.texture,
                white.uv,
                [parts.plate.x, parts.plate.y],
                [parts.plate.width, parts.plate.height],
                Color::mix(theme.bg[2], theme.button_hover_fill, lit),
            )
        };
        let mark = (shapes.len(), text.len());
        if theme.toolbar_style == ToolbarStyle::Fade {
            // Plain text on the fade: the plate comes with the pointer only.
            if lit > 0.0 {
                let plate = Shape {
                    colour: faded(theme.button_hover_fill, lit),
                    ..plate
                };
                shapes.push_shape(&plate);
            }
        } else {
            surfaces::fill(shapes, &plate, surfaces::Surface::Button, &theme);
            surfaces::rim(shapes, &plate, &theme, bar);
            if active {
                shapes.push_shape(&Shape {
                    outline: bar,
                    colour: theme.primary_light,
                    ..plate
                });
            }
        }
        self.disc.step(
            now_ns,
            now.available && !now.paused && theme.animations == Animations::Full,
            theme.player_disc_turn_ms / theme.animation_speed,
        );
        if parts.disc.width > 0.0 {
            self.push_disc(
                shapes,
                white,
                &parts.disc,
                self.chip_cover,
                self.chip_old_cover,
                self.chip_cover_mix,
                &theme,
                bar,
            );
        }
        self.push_texts(text, glyphs, &parts.text, now.available, &theme, bar);
        // The beat dot: it flashes on the beat.
        let dot_alpha = if now.available && !now.paused && theme.animations == Animations::Full {
            0.35 + 0.65 * now.beat.unwrap_or(0.6).clamp(0.0, 1.0)
        } else {
            0.25
        };
        if parts.dot.width > 0.0 {
            shapes.push_shape(&Shape {
                radius: parts.dot.width / 2.0,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [parts.dot.x, parts.dot.y],
                    [parts.dot.width, parts.dot.height],
                    faded(theme.highlight, dot_alpha),
                )
            });
        }
        // The buttons light under the pointer, in their own time.
        let dt = self
            .pill_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        if self.pill_ns.is_none() {
            self.pill_play = f32::from(now.paused);
        }
        self.pill_ns = Some(now_ns);
        for (i, lit) in self.pill_lit.iter_mut().enumerate() {
            let want = f32::from(frame.pill_hover == Some(i as u8));
            *lit = approach(*lit, want, dt, fade_ms(&theme, theme.player_hover_ms));
        }
        for (i, down) in self.pill_down.iter_mut().enumerate() {
            let want = f32::from(frame.pill_pressed == Some(i as u8));
            *down = approach(*down, want, dt, fade_ms(&theme, theme.player_press_ms));
        }
        self.pill_play = approach(
            self.pill_play,
            f32::from(now.paused),
            dt,
            fade_ms(&theme, theme.player_swap_ms),
        );
        let live = if now.available { 1.0 } else { 0.35 };
        for (i, button) in parts.buttons.iter().enumerate() {
            if button.width <= 0.0 {
                continue;
            }
            let queue_on = i == 3 && frame.queue_open;
            let lit = ease_out_cubic(self.pill_lit[i]);
            // A held button shrinks about its centre and comes back (ADR-0233).
            let size = 1.0
                - (1.0 - theme.player_press_scale)
                    * if theme.animations == Animations::Full {
                        ease_in_out(self.pill_down[i])
                    } else {
                        0.0
                    };
            let [cx, cy] = button.centre();
            let button = &Rect {
                x: cx - button.width * size / 2.0,
                y: cy - button.height * size / 2.0,
                width: button.width * size,
                height: button.height * size,
            };
            if lit > 0.0 || queue_on {
                shapes.push_shape(&Shape {
                    radius: theme.button_radius * bar.min(1.0) * 1.2,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        [button.x, button.y],
                        [button.width, button.height],
                        if queue_on {
                            faded(theme.accent, 0.28)
                        } else {
                            faded(theme.button_hover_fill, lit)
                        },
                    )
                });
            }
            let ink = faded(if queue_on { theme.accent } else { theme.text }, live);
            if i == 1 {
                let swap = ease_out_cubic(self.pill_play);
                if swap < 1.0 {
                    icons::push_icon(
                        text,
                        glyphs,
                        button,
                        0.62,
                        faded(ink, 1.0 - swap),
                        icons::PAUSE,
                        &theme,
                    );
                }
                if swap > 0.0 {
                    icons::push_icon(
                        text,
                        glyphs,
                        button,
                        0.62,
                        faded(ink, swap),
                        icons::PLAY,
                        &theme,
                    );
                }
                continue;
            }
            let icon = match i {
                0 => icons::PREV,
                2 => icons::NEXT,
                _ => icons::QUEUE,
            };
            icons::push_icon(text, glyphs, button, 0.62, ink, icon, &theme);
        }
        self.press_plate(shapes, text, mark, &parts.plate, &theme);
    }

    /// A round cover with a groove ring and a hole in the middle, turned by the disc's
    /// angle (it stays where it stopped while paused).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_disc(
        &self,
        shapes: &mut ShapeBatch,
        white: AtlasRegion,
        rect: &Rect,
        cover: Option<AtlasRegion>,
        old: Option<AtlasRegion>,
        mix: f32,
        theme: &Theme,
        scale: f32,
    ) {
        let first = shapes.len();
        let plate = Shape {
            radius: rect.width.min(rect.height) / 2.0,
            ..Shape::new(
                white.texture,
                white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                theme.bg[3],
            )
        };
        shapes.push_shape(&plate);
        // The new picture fades in over the old one.
        let mix = ease_out_cubic(mix);
        if let Some(old) = old.filter(|_| mix < 1.0) {
            push_cover(
                shapes,
                old,
                &plate,
                if cover.is_some() { 1.0 } else { 1.0 - mix },
            );
        }
        if let Some(region) = cover {
            push_cover(shapes, region, &plate, mix);
        }
        shapes.push_shape(&Shape {
            outline: scale.max(1.0),
            colour: Color {
                a: 0.35,
                ..Color::rgb(0.0, 0.0, 0.0)
            },
            ..plate
        });
        let hole = rect.width.min(rect.height) * 0.2;
        let [cx, cy] = rect.centre();
        shapes.push_shape(&Shape {
            radius: hole / 2.0,
            ..Shape::new(
                white.texture,
                white.uv,
                [cx - hole / 2.0, cy - hole / 2.0],
                [hole, hole],
                theme.bg[0],
            )
        });
        if self.disc.angle != 0.0 {
            let map = Affine::about([cx, cy], 1.0, self.disc.angle, [0.0, 0.0]);
            shapes.transform_from(first, &map, [1.0; 4]);
        }
    }
}
