//! The draw side of the player's popup: its texts, and the levels of its motion. The chip
//! and the pill in the bar are drawn by [`super::chip`] from the same view.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Gradient, Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::GlyphCache;

use super::anim::{PlayerAnim, Target as AnimTarget, ease_in_out, popup_pose};
use super::layout::design;
use super::panel_view::PanelView;
use super::snapshot::{PlayerArt, PlayerSnapshot};
use super::{
    NowPlayingFrame, NowPlayingText, PlayerFrame, PlayerRects, ToolbarLayout, button, push_cover,
};
use crate::anim::ease_out_cubic;
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons;
use crate::theme::typography;
use crate::theme::{Theme, faded};
use crate::toolbar::{PIN_DESIGN_UNIT, Repeat, bar_height_ratio, surfaces};
use crate::widgets::{Look, draw, push_left, push_right, push_shadow};

/// What the texts were laid out for: the track's key, its strings, the model's generation.
type Seen = (u64, Arc<str>, Arc<str>, u64);

/// The turning disc's angle: it advances while the music plays and stays when paused.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Disc {
    /// Radians.
    pub angle: f32,
    last_ns: Option<u64>,
}

impl Disc {
    /// Steps to `now_ns`: one turn per `turn_ms` while `spinning`.
    pub fn step(&mut self, now_ns: u64, spinning: bool, turn_ms: f32) {
        let dt = self
            .last_ns
            .map_or(0, |last| now_ns.saturating_sub(last).min(100_000_000));
        self.last_ns = Some(now_ns);
        if spinning && turn_ms > 0.0 {
            let turns = dt as f64 / (f64::from(turn_ms) * 1e6);
            self.angle = (f64::from(self.angle) + turns * std::f64::consts::TAU)
                .rem_euclid(std::f64::consts::TAU) as f32;
        }
    }
}

/// The draw side of the player: its texts, and the levels of its motion.
pub(in crate::toolbar) struct PlayerView {
    pub(super) title: Line,
    /// "artist · source", wrapped.
    pub(super) sub: Line,
    /// The texts of the previous track, fading out.
    old_title: Line,
    old_sub: Line,
    has_old: bool,
    pub(super) nothing: Line,
    /// The chip's and the pill's texts, one line each.
    pub(super) chip_title: Line,
    pub(super) chip_artist: Line,
    pub(super) chip_nothing: Line,
    /// The chip's texts of the previous track, fading out (ADR-0233), how far the
    /// cross-fade of the bar's texts has come (1 settled), and when it was last stepped.
    pub(super) old_chip_title: Line,
    pub(super) old_chip_artist: Line,
    pub(super) has_old_chip: bool,
    pub(super) chip_swap: f32,
    pub(super) chip_ns: Option<u64>,
    /// The cover the bar's thumbnail or disc shows, the one before it, and the share of the
    /// cross-fade between them.
    pub(super) chip_cover: Option<AtlasRegion>,
    pub(super) chip_old_cover: Option<AtlasRegion>,
    pub(super) chip_cover_mix: f32,
    elapsed: Line,
    total: Line,
    /// Every digit at the times' size, so that their glyphs are asked for up front.
    times_warm: Line,
    times_seen: (u32, u32),
    seen: Option<Seen>,
    /// The widths (title, artist) the texts were cut to, and the room the title has.
    laid: [f32; 3],
    /// The subtitle (artist, dot and source) on one line at the design size: the card's
    /// layout counts its lines with it, not with the artist alone.
    sub_probe: Line,
    sub_width: f32,
    pub(super) cover: Option<AtlasRegion>,
    pub(super) old_cover: Option<AtlasRegion>,
    pub(super) anim: PlayerAnim,
    /// The last open popup: what the closing animation goes on drawing.
    last: Option<(PlayerFrame, NowPlayingFrame)>,
    /// Where the layer over the rows' texts begins this frame, when the menu or a tooltip
    /// needs one.
    layer: Option<(u32, u32)>,
    pub(super) scale: f32,
    /// The source label of the menu music.
    pub(in crate::toolbar) source_menu: String,
    pub(super) disc: Disc,
    /// The queue and playlists panel.
    pub(super) panel: PanelView,
    /// How lit the pill's four buttons are, and when they were last stepped.
    pub(super) pill_lit: [f32; 4],
    /// How far each of the pill's buttons is held down.
    pub(super) pill_down: [f32; 4],
    pub(super) pill_ns: Option<u64>,
    pub(super) pill_play: f32,
    /// How far the plate of the chip or the pill is held down (ADR-0233), and when it was
    /// last stepped.
    pub(super) plate_down: f32,
    pub(super) plate_ns: Option<u64>,
    /// How much of the plate the Fade style shows: 0 at rest, 1 under the pointer or open.
    pub(super) plate_lit: f32,
}

impl PlayerView {
    pub(in crate::toolbar) fn new(
        nothing: &str,
        labels: &super::panel_view::PanelLabels,
        theme: Theme,
    ) -> PlayerView {
        PlayerView {
            title: Line::new(""),
            sub: Line::new(""),
            old_title: Line::new(""),
            old_sub: Line::new(""),
            has_old: false,
            nothing: Line::new(nothing),
            chip_title: Line::new(""),
            chip_artist: Line::new(""),
            chip_nothing: Line::new(nothing),
            old_chip_title: Line::new(""),
            old_chip_artist: Line::new(""),
            has_old_chip: false,
            chip_swap: 1.0,
            chip_ns: None,
            chip_cover: None,
            chip_old_cover: None,
            chip_cover_mix: 1.0,
            elapsed: Line::new("0:00"),
            total: Line::new("0:00"),
            times_warm: Line::new("0123456789:"),
            times_seen: (u32::MAX, u32::MAX),
            seen: None,
            laid: [0.0; 3],
            sub_probe: Line::new(""),
            sub_width: 0.0,
            cover: None,
            old_cover: None,
            anim: PlayerAnim::default(),
            last: None,
            layer: None,
            scale: 0.0,
            source_menu: String::new(),
            disc: Disc::default(),
            panel: PanelView::new(labels, theme),
            pill_lit: [0.0; 4],
            pill_down: [0.0; 4],
            pill_ns: None,
            pill_play: 0.0,
            plate_down: 0.0,
            plate_ns: None,
            plate_lit: 0.0,
        }
    }

    /// The scale of the chip's and the pill's design pixels, with the player's size setting
    /// (ADR-0233); the texts take the setting's value at once, the plate eases to it.
    fn bar_scale(&self, theme: &Theme) -> f32 {
        self.scale * PIN_DESIGN_UNIT * bar_height_ratio(theme) * theme.toolbar_player_scale
    }

    pub(in crate::toolbar) fn lay_out(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        scale: f32,
    ) {
        self.scale = scale;
        self.seen = None;
        self.has_old = false;
        self.has_old_chip = false;
        self.times_seen = (u32::MAX, u32::MAX);
        type_setter.lay_out_face(
            &mut self.nothing,
            theme.regular_face(theme.player_artist_size * scale),
        );
        let bar = self.bar_scale(theme);
        type_setter.lay_out_face(
            &mut self.chip_nothing,
            theme.regular_face(design::ARTIST * bar),
        );
        let times = theme.regular_face(typography::XS * scale);
        for line in [&mut self.times_warm, &mut self.elapsed, &mut self.total] {
            type_setter.lay_out_face(line, times);
        }
    }

    /// The subtitle's one-line width at the design size, for the layout.
    pub(in crate::toolbar) fn sub_width(&self) -> f32 {
        self.sub_width
    }

    /// The lines whose glyphs the toolbar asks for up front.
    pub(in crate::toolbar) fn lines(&self) -> impl Iterator<Item = &Line> {
        let fixed = [
            &self.nothing,
            &self.chip_nothing,
            &self.title,
            &self.sub,
            &self.chip_title,
            &self.chip_artist,
            &self.old_chip_title,
            &self.old_chip_artist,
            &self.times_warm,
            &self.elapsed,
        ];
        fixed.into_iter().chain(self.panel.lines())
    }

    /// Follows the playing track's texts and the model's source label: the chip's and the
    /// popup's lines are laid out again when the track, the model or the widths change.
    pub(super) fn follow(
        &mut self,
        type_setter: &mut Typesetter,
        theme: &Theme,
        text: &NowPlayingText,
        widths: [f32; 3],
        animate: bool,
    ) {
        let generation = text.model.generation;
        let same_track = self.seen.as_ref().is_some_and(|(key, title, artist, _)| {
            *key == text.key && Arc::ptr_eq(title, &text.title) && Arc::ptr_eq(artist, &text.artist)
        });
        let same = same_track && self.seen.as_ref().is_some_and(|s| s.3 == generation);
        if same && self.laid == widths {
            return;
        }
        if !same_track {
            // The texts shown go behind, to fade out; the first ones have nothing to
            // replace, and a popup that opens shows what plays now, not the change it
            // missed closed.
            if self.seen.is_some() && animate {
                std::mem::swap(&mut self.title, &mut self.old_title);
                std::mem::swap(&mut self.sub, &mut self.old_sub);
                self.has_old = true;
                self.anim.text_changed();
            } else {
                self.has_old = false;
            }
            // The bar's texts cross-fade whether or not the popup is open.
            if self.seen.is_some() {
                std::mem::swap(&mut self.chip_title, &mut self.old_chip_title);
                std::mem::swap(&mut self.chip_artist, &mut self.old_chip_artist);
                self.has_old_chip = true;
                self.chip_swap = 0.0;
            } else {
                self.has_old_chip = false;
            }
            self.title.text.clear();
            self.title.text.push_str(&text.title);
            self.chip_title.text.clear();
            self.chip_title.text.push_str(&text.title);
            self.chip_artist.text.clear();
            self.chip_artist.text.push_str(&text.artist);
        }
        self.seen = Some((
            text.key,
            Arc::clone(&text.title),
            Arc::clone(&text.artist),
            generation,
        ));
        let source = text
            .model
            .source
            .as_deref()
            .unwrap_or(self.source_menu.as_str());
        self.sub.text.clear();
        self.sub.text.push_str(&text.artist);
        self.sub.text.push_str(" \u{b7} ");
        self.sub.text.push_str(source);
        self.sub_probe.text.clone_from(&self.sub.text);
        type_setter.lay_out_face(&mut self.sub_probe, theme.regular_face(design::ARTIST));
        self.sub_width = self.sub_probe.layout.width();
        self.lay_out_texts(type_setter, theme, widths);
    }

    /// Lays the texts out: the title and the subtitle wrapped at their widths, the chip's
    /// in one line each (the bar clips them).
    fn lay_out_texts(&mut self, type_setter: &mut Typesetter, theme: &Theme, widths: [f32; 3]) {
        let scale = self.scale;
        self.laid = widths;
        // Wrapped at the width; a title of more lines than there is room for is set a
        // little smaller, up to the type scale's fit steps.
        for step in typography::FIT_STEPS {
            type_setter.lay_out_wrapped(
                &mut self.title,
                theme.heading_face(theme.player_title_size * scale * step),
                widths[0],
            );
            if self.title.layout.height() <= widths[2] + 0.5 {
                break;
            }
        }
        type_setter.lay_out_wrapped(
            &mut self.sub,
            theme.regular_face(theme.player_artist_size * scale),
            widths[1],
        );
        let bar = self.bar_scale(theme);
        type_setter.lay_out_face(
            &mut self.chip_title,
            theme.semibold_face(design::TITLE * bar),
        );
        type_setter.lay_out_face(
            &mut self.chip_artist,
            theme.regular_face(design::ARTIST * bar),
        );
    }

    /// Writes `m:ss` of `ms` into `line` and lays it out again when the second changed.
    fn follow_times(&mut self, type_setter: &mut Typesetter, theme: &Theme, now: &NowPlayingFrame) {
        let seconds = |ms: f32| (ms.max(0.0) / 1000.0) as u32;
        let shown = (seconds(now.position_ms), seconds(now.length_ms));
        if shown == self.times_seen {
            return;
        }
        let face = theme.regular_face(typography::XS * self.scale);
        for (line, secs) in [(&mut self.elapsed, shown.0), (&mut self.total, shown.1)] {
            line.text.clear();
            let _ = write!(line.text, "{}:{:02}", secs / 60, secs % 60);
            type_setter.lay_out_face(line, face);
        }
        self.times_seen = shown;
    }

    /// Notes the cover shown: another picture fades in over the previous one, a first one
    /// fades in and a cover that goes fades out. A popup that opens (`animate` false) shows
    /// the cover of now at once.
    pub(super) fn follow_cover(&mut self, cover: Option<AtlasRegion>, animate: bool) {
        if cover == self.cover {
            return;
        }
        self.old_cover = self.cover.filter(|_| animate);
        self.cover = cover;
        if animate {
            self.anim.cover_changed();
        } else {
            self.anim.cover = 1.0;
        }
    }

    /// How much of a cover the plate shows, 0 to 1, at cross-fade `mix`: what the dim over
    /// it follows, so that it comes and goes with the picture.
    pub(super) fn cover_presence(&self, mix: f32) -> f32 {
        match (self.old_cover.is_some() && mix < 1.0, self.cover.is_some()) {
            (true, true) => 1.0,
            (false, true) => mix,
            (true, false) => 1.0 - mix,
            (false, false) => 0.0,
        }
    }

    /// Draws the popup of `popup` under the player, or goes on drawing the closing one
    /// when it is `None`. Does not allocate once the texts are laid out.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::toolbar) fn push(
        &mut self,
        type_setter: &mut Typesetter,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &ToolbarLayout,
        popup: Option<&PlayerFrame>,
        now: &NowPlayingFrame,
        words: &NowPlayingText,
        art: &PlayerArt,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let theme = layout.theme;
        let scale = layout.scale;
        // Fully closed until now: the popup opens on what plays, without the cross-fades
        // of changes made while it was shut.
        let animate = self.last.is_some()
            && theme.animations != crate::theme::Animations::Off
            && theme.effects;
        if let Some(popup) = popup {
            self.last = Some((*popup, *now));
        }
        let Some((mut shown, now)) = self.last else {
            return;
        };
        // A closing popup is drawn from its last contents, without live input.
        if popup.is_none() {
            shown.panel.hover = None;
            shown.panel.pressed = None;
            shown.panel.menu = None;
        }
        let target = AnimTarget {
            open: popup.is_some(),
            hover: popup.and(shown.hover).filter(|_| now.available),
            pressed: popup.and(shown.pressed).filter(|_| now.available),
            bar_hot: popup.is_some() && now.available && (shown.bar_hover || shown.seeking),
            paused: now.paused,
            progress: now.progress(),
        };
        self.anim.step(now_ns, &target, &theme);
        if !self.anim.visible(&target) {
            self.last = None;
            self.panel.clear_overlays();
            return;
        }
        let first = (shapes.len(), text.len());
        let rects = layout.player_rects(0.0);
        let pill = layout.is_pill();
        if now.available {
            self.follow(
                type_setter,
                &theme,
                words,
                [rects.title.width, rects.artist.width, rects.title.height],
                animate,
            );
            self.follow_times(type_setter, &theme, &now);
        }
        self.follow_cover(art.playing(), animate);
        let showing_queue = popup.is_some() && shown.queue_open;
        // The queue and playlists panel is the card's (and the pill popup's) lower part:
        // the window grows downward by as much as the panel is open this frame.
        let open = self.panel.open_at(showing_queue, now_ns, &theme);
        let extension = if open > 0.0 {
            self.panel
                .plate_height(layout, &shown.panel, &words.model, now_ns)
                * open
        } else {
            0.0
        };
        let plate = Shape {
            radius: theme.panel_radius * scale,
            ..Shape::new(
                white.texture,
                white.uv,
                [rects.popup.x, rects.popup.y],
                [rects.popup.width, rects.popup.height + extension],
                theme.widget_popup_fill,
            )
        };
        push_shadow(shapes, &plate, &theme, scale, 1.0);
        self.push_glow(shapes, &plate, &theme, scale, &now, now_ns);
        surfaces::fill(shapes, &plate, surfaces::Surface::Popup, &theme);
        if pill {
            self.disc.step(
                now_ns,
                now.available && !now.paused && theme.animations == crate::theme::Animations::Full,
                theme.player_disc_turn_ms / theme.animation_speed,
            );
            self.push_disc(
                shapes,
                white,
                &rects.disc,
                self.cover,
                self.old_cover,
                self.anim.cover,
                &theme,
                scale,
            );
        } else {
            self.push_header(shapes, &plate, &rects, &theme, white);
        }
        surfaces::rim(shapes, &plate, &theme, scale);
        let panel_mark = (shapes.len(), text.len());
        self.panel.push(
            type_setter,
            shapes,
            text,
            glyphs,
            layout,
            &shown,
            showing_queue,
            &now,
            words,
            art,
            now_ns,
            white,
        );
        // The panel's content fades ahead of its expanding plate. Reveal it within
        // the moving bottom edge so rows never float below the player.
        let top = rects.popup.y + rects.popup.height - theme.player_pad * scale * 0.4;
        let bottom = rects.popup.y + rects.popup.height + extension;
        shapes.clip_y_from(panel_mark.0, top, bottom);
        text.clip_y_from(panel_mark.1, top, bottom);
        let swap = ease_out_cubic(self.anim.text);
        if now.available {
            if self.has_old && swap < 1.0 {
                push_title(
                    text,
                    &self.old_title,
                    &rects.title,
                    faded(theme.text, 1.0 - swap),
                    glyphs,
                    &theme,
                );
                push_title(
                    text,
                    &self.old_sub,
                    &artist_box(pill, rects.artist, self.old_sub.layout.height()),
                    faded(theme.text, 0.75 * (1.0 - swap)),
                    glyphs,
                    &theme,
                );
            }
            push_title(
                text,
                &self.title,
                &rects.title,
                faded(theme.text, swap),
                glyphs,
                &theme,
            );
            push_title(
                text,
                &self.sub,
                &artist_box(pill, rects.artist, self.sub.layout.height()),
                faded(theme.text, 0.75 * swap),
                glyphs,
                &theme,
            );
        } else {
            push_title(
                text,
                &self.nothing,
                &rects.title,
                faded(theme.text, 0.75),
                glyphs,
                &theme,
            );
        }
        // The outline in the theme's accent, over the cover's edge (ADR-0233).
        shapes.push_shape(&Shape {
            outline: theme.player_outline_width * scale,
            colour: if theme.toolbar_style == crate::toolbar::ToolbarStyle::Fade {
                // A quiet rim, like the Fade style's other popups.
                faded(theme.text, 0.16)
            } else {
                faded(theme.accent, 0.9)
            },
            ..plate
        });
        self.push_bar(shapes, &rects, &now, &theme, scale, white);
        if now.available {
            push_left(
                text,
                &self.elapsed,
                &rects.elapsed,
                0.0,
                faded(theme.text, 0.55),
                glyphs,
                &theme,
            );
            push_right(
                text,
                &self.total,
                &rects.total,
                0.0,
                faded(theme.text, 0.55),
                glyphs,
                &theme,
            );
        }
        if !pill {
            self.push_buttons(
                shapes,
                text,
                glyphs,
                &rects,
                &now,
                &words.model,
                shown.queue_open,
                &theme,
                scale,
                white,
            );
        }
        let mark = (shapes.len() as u32, text.len() as u32);
        if self.panel.push_overlays(
            type_setter,
            shapes,
            text,
            glyphs,
            layout,
            &shown,
            now_ns,
            white,
        ) {
            self.layer = Some(mark);
        }
        // The toolbar's one popup motion, from the button the popup belongs to.
        let pose = popup_pose(&theme, self.anim.open, scale);
        pose.apply(
            shapes,
            text,
            first,
            [layout.player.centre()[0], rects.popup.y],
        );
    }

    /// Forgets the layer of the last frame.
    pub(in crate::toolbar) fn clear_layer(&mut self) {
        self.layer = None;
    }

    /// Where the layer over the texts begins in what the last frame drew.
    pub(in crate::toolbar) fn layer(&self) -> Option<(u32, u32)> {
        self.layer
    }

    /// The card's header: the cover, cross-fading, dimmed, fading into the card below.
    fn push_header(
        &self,
        shapes: &mut ShapeBatch,
        plate: &Shape,
        rects: &PlayerRects,
        theme: &Theme,
        white: AtlasRegion,
    ) {
        let header = Shape {
            radius: plate.radius,
            ..Shape::new(
                white.texture,
                white.uv,
                [rects.header.x, rects.header.y],
                [rects.header.width, rects.header.height],
                theme.widget_popup_fill,
            )
        };
        let mix = ease_out_cubic(self.anim.cover);
        if let Some(old) = self.old_cover.filter(|_| mix < 1.0) {
            let under = if self.cover.is_some() { 1.0 } else { 1.0 - mix };
            push_cover(shapes, old, &header, under);
        }
        if let Some(region) = self.cover {
            push_cover(shapes, region, &header, mix);
        }
        let presence = self.cover_presence(mix);
        if presence > 0.0 {
            shapes.push_shape(&Shape {
                colour: Color {
                    a: theme.player_cover_dim * presence,
                    ..Color::rgb(0.0, 0.0, 0.0)
                },
                ..header
            });
            // Into the card's colour at the bottom of the header.
            shapes.push_shape(&Shape {
                colour: faded(theme.widget_popup_fill, 0.0),
                gradient: Some(Gradient::Vertical(faded(
                    theme.widget_popup_fill,
                    presence.max(0.0),
                ))),
                ..header
            });
        }
    }

    /// The accent glow around the plate, with the effects on (ADR-0123), in the theme's accent: it flares on the
    /// music's beat like the song select's selection (ADR-0167), or breathes with the clock
    /// when the beat is not known.
    #[allow(clippy::too_many_arguments)]
    fn push_glow(
        &self,
        shapes: &mut ShapeBatch,
        plate: &Shape,
        theme: &Theme,
        scale: f32,
        now: &NowPlayingFrame,
        now_ns: u64,
    ) {
        // The Fade style's popups are plain surfaces: no beat glow ring around them.
        if !theme.effects || theme.toolbar_style == crate::toolbar::ToolbarStyle::Fade {
            return;
        }
        let strength = if theme.animations != crate::theme::Animations::Full {
            theme.player_glow_rest
        } else {
            match now.beat.filter(|_| now.available && !now.paused) {
                Some(beat) => {
                    theme.player_glow_rest + (1.0 - theme.player_glow_rest) * beat.clamp(0.0, 1.0)
                }
                None => {
                    let seconds = (now_ns as f64 / 1e9) as f32;
                    let wave = 0.5
                        + 0.5 * (seconds * theme.player_glow_breath * std::f32::consts::TAU).sin();
                    theme.player_glow_rest * (0.75 + 0.25 * wave)
                }
            }
        };
        shapes.push_shape(&Shape {
            glow: theme.player_glow_width * scale,
            sheen: 0.0,
            colour: faded(theme.accent, theme.glow_alpha * strength),
            ..*plate
        });
    }

    /// The progress bar: a track and the part played, and a knob; it grows under the
    /// pointer.
    fn push_bar(
        &self,
        shapes: &mut ShapeBatch,
        rects: &PlayerRects,
        now: &NowPlayingFrame,
        theme: &Theme,
        scale: f32,
        white: AtlasRegion,
    ) {
        let grow = 1.0 + (theme.player_bar_hot - 1.0) * ease_in_out(self.anim.bar);
        let height = rects.bar.height * grow;
        let bar = Rect {
            y: rects.bar.y + (rects.bar.height - height) / 2.0,
            height,
            ..rects.bar
        };
        draw(
            shapes,
            white,
            &bar,
            faded(theme.text, 0.2),
            Look::Pill,
            theme,
            scale,
        );
        if now.available && self.anim.fill > 0.0 {
            let fill = Rect {
                width: (bar.width * self.anim.fill).max(bar.height),
                ..bar
            };
            draw(
                shapes,
                white,
                &fill,
                theme.widget_accent_fill,
                Look::Pill,
                theme,
                scale,
            );
        }
        if now.available {
            // The knob rides the end of the fill.
            let side = rects.bar.height * 3.0 * (1.0 + 0.3 * ease_in_out(self.anim.bar));
            let x = (bar.x + bar.width * self.anim.fill)
                .clamp(bar.x + side / 2.0, bar.x + bar.width - side / 2.0);
            let centre = bar.y + bar.height / 2.0;
            shapes.push_shape(&Shape {
                radius: side / 2.0,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [x - side / 2.0, centre - side / 2.0],
                    [side, side],
                    Color::rgb(1.0, 1.0, 1.0),
                )
            });
        }
    }

    /// The six buttons: rounded plates that brighten under the pointer and pop when
    /// pressed, with a faint shadow; the play and pause icons cross-fade; shuffle, repeat
    /// and queue light in the accent when on.
    #[allow(clippy::too_many_arguments)]
    fn push_buttons(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        rects: &PlayerRects,
        now: &NowPlayingFrame,
        model: &PlayerSnapshot,
        queue_open: bool,
        theme: &Theme,
        scale: f32,
        white: AtlasRegion,
    ) {
        let live = if now.available { 1.0 } else { 0.35 };
        let swap = ease_out_cubic(self.anim.play);
        for (i, rect) in rects.buttons.iter().enumerate() {
            let hover = ease_out_cubic(self.anim.hover[i]);
            let press = if theme.animations == crate::theme::Animations::Full {
                ease_in_out(self.anim.press[i])
            } else {
                0.0
            };
            // Held buttons shrink about their centre.
            let size = 1.0 - (1.0 - theme.player_press_scale) * press;
            let [cx, cy] = rect.centre();
            let rect = Rect {
                x: cx - rect.width * size / 2.0,
                y: cy - rect.height * size / 2.0,
                width: rect.width * size,
                height: rect.height * size,
            };
            let index = i as u8;
            let main = index == button::PLAY;
            let lit = match index {
                button::SHUFFLE => model.shuffle,
                button::REPEAT => model.repeat != Repeat::Off,
                button::QUEUE => queue_open,
                _ => false,
            };
            let mix = |a: f32, b: f32| a + (b - a) * hover;
            let (base, bright) = if main {
                (theme.widget_accent_fill, theme.accent)
            } else if lit {
                (faded(theme.accent, 0.26), faded(theme.accent, 0.4))
            } else {
                (theme.button_fill, theme.button_hover_fill)
            };
            let plate = Shape {
                radius: theme.button_radius * scale,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x, rect.y],
                    [rect.width, rect.height],
                    Color {
                        r: mix(base.r, bright.r),
                        g: mix(base.g, bright.g),
                        b: mix(base.b, bright.b),
                        a: if main || lit {
                            mix(base.a, bright.a)
                        } else {
                            mix(base.a * 0.6, bright.a) * (0.5 + 0.5 * live)
                        },
                    },
                )
            };
            push_shadow(
                shapes,
                &plate,
                theme,
                scale,
                theme.player_button_shadow * (1.0 - 0.6 * press),
            );
            surfaces::fill(shapes, &plate, surfaces::Surface::Button, theme);
            surfaces::rim(shapes, &plate, theme, scale);
            if theme.effects && hover > 0.0 && !main {
                shapes.push_shape(&Shape {
                    outline: theme.outline_width * scale,
                    colour: faded(theme.accent, 0.8 * hover),
                    ..plate
                });
            }
            let share = 0.62 + 0.04 * hover;
            let ink = if main {
                Color::rgb(1.0, 1.0, 1.0)
            } else if lit {
                theme.accent
            } else {
                theme.text
            };
            let ink = faded(ink, live);
            match index {
                button::PLAY => {
                    let pause = faded(ink, 1.0 - swap);
                    let play = faded(ink, swap);
                    if swap < 1.0 {
                        icons::push_icon(text, glyphs, &rect, share, pause, icons::PAUSE, theme);
                    }
                    if swap > 0.0 {
                        icons::push_icon(text, glyphs, &rect, share, play, icons::PLAY, theme);
                    }
                }
                button::PREVIOUS => {
                    icons::push_icon(text, glyphs, &rect, share, ink, icons::PREV, theme);
                }
                button::NEXT => {
                    icons::push_icon(text, glyphs, &rect, share, ink, icons::NEXT, theme);
                }
                button::SHUFFLE => {
                    icons::push_icon(text, glyphs, &rect, share, ink, icons::SHUFFLE, theme);
                }
                button::REPEAT => {
                    icons::push_icon(
                        text,
                        glyphs,
                        &rect,
                        share,
                        ink,
                        repeat_icon(model.repeat),
                        theme,
                    );
                }
                _ => icons::push_icon(text, glyphs, &rect, share, ink, icons::QUEUE, theme),
            }
        }
    }
}

/// The repeat button's icon: the arrows, with a "1" for repeating the track.
pub(super) fn repeat_icon(repeat: Repeat) -> slam_text::Icon {
    match repeat {
        Repeat::One => icons::REPEAT_ONE,
        Repeat::Off | Repeat::All => icons::REPEAT,
    }
}

/// A wrapped text, its last line on the bottom of `rect`.
/// Where an artist line `height` high goes in its `rect`: the card's right under the
/// title's last line, with the spare room below it; the pill's at the bottom, so that its
/// block stays centred on the disc.
fn artist_box(pill: bool, rect: Rect, height: f32) -> Rect {
    if pill {
        rect
    } else {
        Rect {
            height: height.min(rect.height),
            ..rect
        }
    }
}

fn push_title(
    text: &mut SpriteBatch,
    line: &Line,
    rect: &Rect,
    colour: Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) {
    let y = rect.y + rect.height - line.layout.height();
    let mark = text.len();
    crate::text::push_text(text, &line.layout, [rect.x, y], colour, glyphs, theme);
    text.clip_x_from(mark, rect.x, rect.x + rect.width);
    text.clip_y_from(mark, rect.y, rect.y + rect.height);
}
