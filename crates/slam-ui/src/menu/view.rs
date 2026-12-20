//! Draw side of the menu (ADR-0186): the logo in layers with its visualiser, triangles and
//! side flashes, and the buttons of either style. Text is laid out again only when the
//! window size changes; once warm, `push` does not allocate.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{
    FamilyId, FontRegistry, Glyph, GlyphCache, GlyphKey, Layout, LayoutContext, TextStyle,
    UI_FAMILY,
};

use slam_render::Color;
use slam_render::hal::Blend;
use slam_render::shape::{Gradient, Shape};
use slam_render::sprite::{Affine, Sprite};
use slam_text::Icon;

use super::logo::{BAR_ALPHA, BAR_LENGTH, BARS, DEAD_ZONE, LogoSnapshot, ROUNDS};
use super::{MenuItem, MenuLayout, MenuResumeSize, MenuSnapshot, MenuStyle, RESUME_WIDTH, Rect};
use crate::screen::Pose;
use crate::theme::{LogoColours, Theme, faded, typography};
use crate::widgets::{HoldShape, HoldView};

/// The menu's localised texts, already formatted.
#[derive(Clone, Debug)]
pub struct MenuLabels {
    pub title: String,
    pub idle_hint: String,
    pub exit_hold: String,
    pub exit_release: String,
    pub resume: Option<MenuResumeLabels>,
    /// Button labels in [`MenuItem::ALL`] order.
    pub buttons: [String; MenuItem::ALL.len()],
}

/// Localised card caption and the last played difficulty's formatted metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuResumeLabels {
    pub caption: String,
    pub title: String,
    pub star: Option<String>,
    pub detail: String,
}

/// One text and its layout at the current window height.
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) layout: Layout,
}

impl Line {
    pub(crate) fn new(text: &str) -> Line {
        Line {
            text: text.to_owned(),
            layout: Layout::new(),
        }
    }

    /// An empty line with room for a text of `bytes` bytes and its layout, so that laying
    /// a text that fits does not allocate.
    pub(crate) fn with_capacity(bytes: usize, lines: usize) -> Line {
        Line {
            text: String::with_capacity(bytes),
            layout: Layout::with_capacity(bytes, lines),
        }
    }
}

/// Size, weight and width of a text (ADR-0146): the caption and note styles are small and
/// condensed so long labels fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Face {
    pub(crate) size: f32,
    pub(crate) weight: u16,
    pub(crate) width: u16,
}

/// Fonts and the layout context shared by the views.
pub(crate) struct Typesetter {
    registry: Arc<FontRegistry>,
    family: FamilyId,
    context: LayoutContext,
    weight: u16,
}

impl Typesetter {
    pub(crate) fn new(registry: Arc<FontRegistry>, weight: u16) -> Typesetter {
        // An unknown family lays out nothing; the built-in registry has the UI family.
        let family = registry.family(UI_FAMILY).unwrap_or(FamilyId(u32::MAX));
        Typesetter {
            registry,
            family,
            context: LayoutContext::new(),
            weight,
        }
    }

    pub(crate) fn lay_out(&mut self, line: &mut Line, size: f32) {
        let face = Face {
            size,
            weight: self.weight,
            width: slam_text::NORMAL_WIDTH,
        };
        self.lay_out_face(line, face);
    }

    /// The default font weight.
    pub(crate) fn weight(&self) -> u16 {
        self.weight
    }

    /// Lays `line` out in `face`: its own weight and width instead of the default ones.
    pub(crate) fn lay_out_face(&mut self, line: &mut Line, face: Face) {
        let mut style = TextStyle::new(self.family, face.weight, face.size);
        style.width = face.width;
        self.context
            .layout_into(&self.registry, &line.text, &style, &mut line.layout);
    }

    /// Wraps the whole text to the width of its container.
    pub(crate) fn lay_out_wrapped(&mut self, line: &mut Line, face: Face, max_width: f32) {
        let mut style = TextStyle::new(self.family, face.weight, face.size);
        style.width = face.width;
        style.max_width = Some(max_width.max(0.0));
        self.context
            .layout_into(&self.registry, &line.text, &style, &mut line.layout);
    }

    /// Lays `line` out in `face` cut to `max_width` pixels: wrapped to at most
    /// `max_lines` lines, the last one ending with an ellipsis if text is left out
    /// (ADR-0210).
    pub(crate) fn lay_out_ellipsis(
        &mut self,
        line: &mut Line,
        face: Face,
        max_width: f32,
        max_lines: u32,
    ) {
        self.lay_out_ellipsis_spaced(line, face, max_width, max_lines, 1.0);
    }

    /// [`Typesetter::lay_out_ellipsis`] with every line centred in `max_width`: draw the line
    /// at the left edge of that width.
    pub(crate) fn lay_out_centred(
        &mut self,
        line: &mut Line,
        face: Face,
        max_width: f32,
        max_lines: u32,
    ) {
        let mut style = TextStyle::new(self.family, face.weight, face.size);
        style.width = face.width;
        style.max_width = Some(max_width.max(0.0));
        style.align = slam_text::Align::Center;
        style = style.with_ellipsis(max_lines);
        self.context
            .layout_into(&self.registry, &line.text, &style, &mut line.layout);
    }

    /// [`Typesetter::lay_out_ellipsis`] with the line advance scaled by `line_height`.
    pub(crate) fn lay_out_ellipsis_spaced(
        &mut self,
        line: &mut Line,
        face: Face,
        max_width: f32,
        max_lines: u32,
        line_height: f32,
    ) {
        let mut style = TextStyle::new(self.family, face.weight, face.size);
        style.width = face.width;
        style.max_width = Some(max_width.max(0.0));
        style.line_height = line_height;
        style = style.with_ellipsis(max_lines);
        self.context
            .layout_into(&self.registry, &line.text, &style, &mut line.layout);
    }
}

/// Draws `line` centred on `centre`.
pub(crate) fn push_centred(
    batch: &mut SpriteBatch,
    line: &Line,
    centre: [f32; 2],
    colour: slam_render::Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) {
    let position = [
        centre[0] - line.layout.width() / 2.0,
        centre[1] - line.layout.height() / 2.0,
    ];
    crate::text::push_text(batch, &line.layout, position, colour, glyphs, theme);
}

/// The window size the lines are laid out for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Frame {
    /// Equal to no window size: the lines are laid out again at the next `push`.
    pub(crate) const STALE: Frame = Frame {
        width: f32::NAN,
        height: f32::NAN,
    };
}

/// One set of the logo's masks (ADR-0186): white images whose alpha is the layer's
/// shape, coloured by the theme's [`LogoColours`] when drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogoLayers {
    pub disc: AtlasRegion,
    pub shine: AtlasRegion,
    pub ring: AtlasRegion,
    pub frame: AtlasRegion,
    pub play: AtlasRegion,
    pub facet: AtlasRegion,
    pub accent: AtlasRegion,
}

impl LogoLayers {
    /// Every layer at `region` (tests and tools).
    pub const fn all(region: AtlasRegion) -> LogoLayers {
        LogoLayers {
            disc: region,
            shine: region,
            ring: region,
            frame: region,
            play: region,
            facet: region,
            accent: region,
        }
    }
}

/// The logo's images in the atlas: its masks large and small (drawn below
/// [`SMALL_BELOW`] pixels, as there are no mipmaps) and the triangle it throws out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogoArt {
    pub big: LogoLayers,
    pub small: LogoLayers,
    pub triangle: AtlasRegion,
}

impl LogoArt {
    /// Every image at `region` (tests and tools).
    pub const fn all(region: AtlasRegion) -> LogoArt {
        LogoArt {
            big: LogoLayers::all(region),
            small: LogoLayers::all(region),
            triangle: region,
        }
    }

    /// The masks for a logo `size` pixels across.
    pub fn layers(&self, size: f32) -> &LogoLayers {
        if size < SMALL_BELOW {
            &self.small
        } else {
            &self.big
        }
    }
}

/// The mark's pieces, back to front, with their colours.
pub fn mark(layers: &LogoLayers, colours: &LogoColours) -> [(AtlasRegion, [Color; 2]); 4] {
    [
        (layers.frame, colours.frame),
        (layers.play, colours.play),
        (layers.facet, colours.facet),
        (layers.accent, colours.accent),
    ]
}

/// The disc's diameter as a part of the logo images' side (`assets/logo`: 940 of 1000).
pub const DISC_SHARE: f32 = 0.94;
/// Below this many pixels the logo is drawn from its small masks.
const SMALL_BELOW: f32 = 300.0;

/// Draws the mask `image` centred on `centre`, its disc `size` across, turned `rotation`
/// radians, running from `colours[0]` at the top to `colours[1]` at the bottom, faded by
/// `alpha`.
#[allow(clippy::too_many_arguments)]
pub fn push_mask(
    shapes: &mut ShapeBatch,
    image: AtlasRegion,
    centre: [f32; 2],
    size: f32,
    rotation: f32,
    colours: [Color; 2],
    alpha: f32,
    blend: Blend,
) {
    let side = size / DISC_SHARE;
    let first = shapes.len();
    let mut shape = Shape::new(
        image.texture,
        image.uv,
        [centre[0] - side / 2.0, centre[1] - side / 2.0],
        [side, side],
        faded(colours[0], alpha),
    );
    shape.gradient = Some(Gradient::Vertical(faded(colours[1], alpha)));
    shape.blend = blend;
    shapes.push_shape(&shape);
    if rotation != 0.0 {
        let turn = Affine::about(centre, 1.0, rotation, [0.0, 0.0]);
        shapes.transform_from(first, &turn, [1.0; 4]);
    }
}

/// Draws the whole logo from `layers` in `colours`: disc, shine, ring and mark.
pub fn push_whole(
    shapes: &mut ShapeBatch,
    layers: &LogoLayers,
    colours: &LogoColours,
    centre: [f32; 2],
    size: f32,
    alpha: f32,
) {
    let a = Blend::Alpha;
    push_mask(
        shapes,
        layers.disc,
        centre,
        size,
        0.0,
        colours.disc,
        alpha,
        a,
    );
    let shine = [colours.shine, faded(colours.shine, 0.0)];
    push_mask(shapes, layers.shine, centre, size, 0.0, shine, alpha, a);
    push_mask(
        shapes,
        layers.ring,
        centre,
        size,
        0.0,
        colours.ring,
        alpha,
        a,
    );
    for (image, piece) in mark(layers, colours) {
        push_mask(shapes, image, centre, size, 0.0, piece, alpha, a);
    }
}

/// Draws the beating logo `size` across at `centre`, faded by `opacity`: the side flashes
/// across the `width` × `height` window (when `sides`), the visualiser and the triangles
/// behind it, the logo, its ripple and flash. `white` is an opaque white image. Does not
/// allocate once the batch has room.
#[allow(clippy::too_many_arguments)]
pub fn push_logo(
    shapes: &mut ShapeBatch,
    art: &LogoArt,
    white: AtlasRegion,
    theme: &Theme,
    logo: &LogoSnapshot,
    centre: [f32; 2],
    size: f32,
    opacity: f32,
    sides: Option<[f32; 2]>,
) {
    if opacity <= 0.0 || size <= 0.0 {
        return;
    }
    let scale = theme.scale(sides.map_or(768.0, |[_, h]| h));
    if let Some([width, height]) = sides {
        // lazer's MenuSideFlashes: 400 wide, from the edge's colour to nothing.
        let flash_width = 400.0 * scale;
        for (side, alpha) in logo.sides.iter().enumerate() {
            let alpha = alpha * opacity;
            if alpha <= 0.0 {
                continue;
            }
            let edge = faded(theme.menu_side_flash, alpha);
            let clear = faded(theme.menu_side_flash, 0.0);
            let (x, from, to) = if side == 0 {
                (0.0, edge, clear)
            } else {
                (width - flash_width, clear, edge)
            };
            let mut shape = Shape::new(
                white.texture,
                white.uv,
                [x, 0.0],
                [flash_width, height],
                from,
            );
            shape.gradient = Some(Gradient::Horizontal(to));
            shape.blend = Blend::Additive;
            shapes.push_shape(&shape);
        }
    }
    let drawn = size * logo.scale;
    let radius = drawn / 2.0;
    // lazer's LogoVisualisation: rounds of bars around the edge, outward.
    let bar_width =
        drawn * (2.0 * (1.0 - (360.0f32 / BARS as f32).to_radians().cos())).sqrt() / 2.0;
    let bar_colour = faded(Color::WHITE, BAR_ALPHA * logo.visualiser_alpha * opacity);
    if bar_colour.a > 0.0 {
        for round in 0..ROUNDS {
            for (i, &amplitude) in logo.bars.iter().enumerate() {
                if amplitude < DEAD_ZONE {
                    continue;
                }
                let angle = (i as f32 / BARS as f32 * 360.0 + round as f32 * 360.0 / ROUNDS as f32)
                    .to_radians();
                let (sin, cos) = angle.sin_cos();
                let length = BAR_LENGTH * drawn * amplitude;
                let mut bar = Sprite::new(
                    white.texture,
                    white.uv,
                    [centre[0] + cos * radius, centre[1] + sin * radius],
                    [bar_width, length],
                );
                bar.origin = [bar_width / 2.0, 0.0];
                // The bar's length runs along +y; turn it to point outward.
                bar.rotation = angle - std::f32::consts::FRAC_PI_2;
                bar.colour = bar_colour;
                bar.blend = Blend::Additive;
                shapes.push(&bar);
            }
        }
    }
    for particle in logo.particles.iter().filter(|p| p.alpha > 0.0) {
        let colour = theme.menu_particle_colours[usize::from(particle.colour) % 2];
        let side = particle.size * size;
        let mut sprite = Sprite::new(
            art.triangle.texture,
            art.triangle.uv,
            [
                centre[0] + particle.offset[0] * size,
                centre[1] + particle.offset[1] * size,
            ],
            [side, side],
        );
        sprite.origin = [side / 2.0, side / 2.0];
        sprite.rotation = particle.rotation;
        sprite.colour = faded(colour, particle.alpha * opacity);
        shapes.push(&sprite);
    }
    let layers = art.layers(drawn);
    push_whole(shapes, layers, &theme.logo, centre, drawn, opacity);
    if logo.ripple_alpha > 0.0 {
        let ripple = [Color::WHITE; 2];
        push_mask(
            shapes,
            layers.disc,
            centre,
            drawn * logo.ripple_scale,
            0.0,
            ripple,
            logo.ripple_alpha * opacity,
            Blend::Additive,
        );
    }
    if logo.flash > 0.0 {
        let mut flash = Shape::new(
            white.texture,
            white.uv,
            [centre[0] - radius, centre[1] - radius],
            [drawn, drawn],
            faded(Color::WHITE, logo.flash * opacity),
        );
        flash.radius = radius;
        flash.blend = Blend::Additive;
        shapes.push_shape(&flash);
    }
}

/// The icon of each item, in [`MenuItem::ALL`] order.
const ICONS: [Icon; MenuItem::ALL.len()] = [Icon::Play, Icon::Gear, Icon::Power, Icon::Pen];

fn bar_tint(theme: &Theme, i: usize) -> Color {
    match MenuItem::ALL[i] {
        MenuItem::Play => theme.primary,
        MenuItem::Settings => theme.menu_lazer_tints[0],
        MenuItem::Exit => theme.disabled_text,
        MenuItem::Skins => theme.primary,
    }
}

/// The card geometry is derived from the exact wrapped text, so input and drawing
/// agree even when a song title takes several lines.
struct ResumeCard {
    lines: [Line; 3],
    star: Option<Line>,
    size: MenuResumeSize,
}

impl ResumeCard {
    fn new(labels: &MenuResumeLabels) -> Self {
        Self {
            lines: [&labels.caption, &labels.title, &labels.detail].map(|s| Line::new(s)),
            star: labels.star.as_deref().map(Line::new),
            size: MenuResumeSize(0.0),
        }
    }

    const PAD: f32 = 11.0;
    const GAP: f32 = 3.0;
    const CHIP_X: f32 = 5.0;
    const CHIP_Y: f32 = 1.5;
    const CHIP_GAP: f32 = 6.0;

    fn chip_size(&self, theme: &Theme) -> [f32; 2] {
        self.star.as_ref().map_or([0.0; 2], |star| {
            [
                star.layout.width()
                    + Self::CHIP_X * 2.0
                    + theme.star_icon_size
                    + theme.star_icon_gap,
                star.layout.height().max(theme.star_icon_size) + Self::CHIP_Y * 2.0,
            ]
        })
    }

    fn detail_offset(&self, theme: &Theme) -> f32 {
        if self.star.is_some() {
            self.chip_size(theme)[0] + Self::CHIP_GAP
        } else {
            0.0
        }
    }

    fn detail_height(&self, theme: &Theme) -> f32 {
        self.lines[2].layout.height().max(self.chip_size(theme)[1])
    }

    fn lay_out(&mut self, typesetter: &mut Typesetter, theme: &Theme) {
        if let Some(star) = &mut self.star {
            typesetter.lay_out_face(star, theme.heading_face(typography::MD));
        }
        let detail_offset = self.detail_offset(theme);
        for (i, line) in self.lines.iter_mut().enumerate() {
            let size = [typography::MD, typography::LG, typography::MD][i];
            let (face, offset) = if i == 2 {
                (theme.regular_face(size), detail_offset)
            } else {
                (theme.heading_face(size), 0.0)
            };
            typesetter.lay_out_wrapped(line, face, RESUME_WIDTH - 2.0 * Self::PAD - offset);
        }
        self.size = MenuResumeSize(
            self.lines[0].layout.height()
                + self.lines[1].layout.height()
                + self.detail_height(theme)
                + Self::PAD * 2.0
                + Self::GAP * 2.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        theme: &Theme,
        white: AtlasRegion,
        rect: Rect,
        shift: f32,
        alpha: f32,
        hovered: bool,
    ) {
        if alpha <= 0.0 {
            return;
        }
        let scale = rect.width / RESUME_WIDTH;
        let mut shape = Shape::new(
            white.texture,
            white.uv,
            [rect.x + shift, rect.y],
            [rect.width, rect.height],
            faded(theme.bg[if hovered { 2 } else { 1 }], 0.92 * alpha),
        );
        shape.radius = theme.panel_radius * scale;
        if theme.effects {
            shapes.push_shape(&Shape {
                colour: faded(Color::BLACK, theme.shadow_alpha * alpha),
                glow: theme.shadow_radius * scale,
                shadow: true,
                phase: 5.0 * scale,
                ..shape
            });
        }
        shapes.push_shape(&shape);
        let first = text.len();
        let mut y = Self::PAD;
        for (i, line) in self.lines[..2].iter().enumerate() {
            crate::text::push_text(
                text,
                &line.layout,
                [Self::PAD, y],
                faded(theme.text, alpha * if i == 1 { 1.0 } else { 0.72 }),
                glyphs,
                theme,
            );
            y += line.layout.height() + Self::GAP;
        }
        let detail = &self.lines[2];
        if let Some(star) = &self.star {
            let [w, h] = self.chip_size(theme);
            let mut chip = Shape::new(
                white.texture,
                white.uv,
                [rect.x + shift + Self::PAD * scale, rect.y + y * scale],
                [w * scale, h * scale],
                faded(theme.warning, alpha),
            );
            chip.radius = theme.button_radius * 0.5 * scale;
            shapes.push_shape(&chip);
            let icon = theme.star_icon_size;
            crate::widgets::draw(
                shapes,
                white,
                &Rect {
                    x: chip.position[0] + Self::CHIP_X * scale,
                    y: chip.position[1] + (h - icon) * scale / 2.0,
                    width: icon * scale,
                    height: icon * scale,
                },
                faded(Color::BLACK, alpha),
                crate::widgets::Look::Star,
                theme,
                scale,
            );
            slam_text::push_layout(
                text,
                &star.layout,
                [
                    Self::PAD + Self::CHIP_X + icon + theme.star_icon_gap,
                    y + (h - star.layout.height()) / 2.0,
                ],
                faded(Color::BLACK, alpha),
                glyphs,
            );
        }
        crate::text::push_text(
            text,
            &detail.layout,
            [
                Self::PAD + self.detail_offset(theme),
                y + (self.chip_size(theme)[1] - detail.layout.height()).max(0.0) * 0.5,
            ],
            faded(theme.text, alpha * 0.72),
            glyphs,
            theme,
        );
        text.transform_from(
            first,
            &Affine::about([0.0, 0.0], scale, 0.0, [rect.x + shift, rect.y]),
            [1.0; 4],
        );
    }
}

/// The draw side of [`super::MainMenu`].
pub struct MenuView {
    theme: Theme,
    type_setter: Typesetter,
    frame: Frame,
    scale: f32,
    buttons: [Line; MenuItem::ALL.len()],
    /// Button labels in the A3 bar, separate from the stable column.
    small: [Line; MenuItem::ALL.len()],
    hint: Line,
    exit: [Line; 2],
    resume: Option<ResumeCard>,
    bar_scale: f32,
    /// The startup intro draws the logo meanwhile (ADR-0186).
    logo_hidden: bool,
}

impl std::fmt::Debug for MenuView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuView").finish_non_exhaustive()
    }
}

impl MenuView {
    /// A view with the fonts of `registry`. Lays the texts out once, so that later layouts
    /// do not allocate: call it off the hot paths.
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: &MenuLabels) -> MenuView {
        let (width, height) = (1280.0, theme.reference_height);
        let mut view = MenuView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            frame: Frame { width, height },
            scale: theme.scale(height),
            buttons: labels.buttons.each_ref().map(|text| Line::new(text)),
            small: labels.buttons.each_ref().map(|text| Line::new(text)),
            hint: Line::new(&labels.idle_hint),
            exit: [
                Line::new(&labels.exit_hold),
                Line::new(&labels.exit_release),
            ],
            resume: labels.resume.as_ref().map(ResumeCard::new),
            bar_scale: 1.0,
            logo_hidden: false,
            theme,
        };
        view.lay_out();
        if let Some(card) = &mut view.resume {
            card.lay_out(&mut view.type_setter, &view.theme);
        }
        view
    }

    /// Lays the texts out for a `width` × `height` window ahead of the first `push`, so that
    /// a view made off the draw thread does not lay them out there (ADR-0091). Allocates:
    /// call it off the hot paths.
    pub fn lay_out_for(&mut self, width: f32, height: f32) {
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
    }

    /// Takes another interface scale (ADR-0230); the next `push` lays the texts out again,
    /// as after a resize. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if self.theme.set_ui_scale(ui_scale) {
            self.frame = Frame::STALE;
        }
    }

    /// Replaces the last-played card when its data changes, off the draw hot path.
    pub fn set_resume(&mut self, resume: Option<&MenuResumeLabels>) {
        self.resume = resume.map(ResumeCard::new);
        if let Some(card) = &mut self.resume {
            card.lay_out(&mut self.type_setter, &self.theme);
        }
    }

    /// Measures the card using the same wrapped layouts as the view. Call when its
    /// metadata or fonts change, and supply the result to `MainMenu` for input.
    pub fn measure_resume(
        registry: Arc<FontRegistry>,
        theme: &Theme,
        labels: &MenuResumeLabels,
    ) -> MenuResumeSize {
        let mut card = ResumeCard::new(labels);
        let mut typesetter = Typesetter::new(registry, theme.font_weight);
        card.lay_out(&mut typesetter, theme);
        card.size
    }

    pub fn resume_size(&self) -> Option<MenuResumeSize> {
        self.resume.as_ref().map(|card| card.size)
    }

    fn lay_out(&mut self) {
        self.scale = self.theme.scale(self.frame.height);
        for button in &mut self.buttons {
            // Button labels are Bold (ADR-0174).
            self.type_setter.lay_out_face(
                button,
                self.theme
                    .heading_face(self.theme.button_text_size * self.scale),
            );
        }
        self.bar_scale =
            MenuLayout::new(self.frame.width, self.frame.height, &self.theme).bar_scale();
        for (i, line) in self.small.iter_mut().enumerate() {
            let size = if i == 0 {
                typography::XL
            } else {
                typography::LG
            };
            let face = self.theme.heading_face(size * self.bar_scale);
            self.type_setter.lay_out_wrapped(
                line,
                face,
                (super::BUTTON_WIDTH - 12.0) * self.bar_scale,
            );
        }
        self.type_setter.lay_out_wrapped(
            &mut self.hint,
            self.theme.regular_face(typography::MD * self.bar_scale),
            self.frame.width * 0.9,
        );
        self.type_setter.lay_out_wrapped(
            &mut self.exit[0],
            self.theme.heading_face(typography::XXXL * self.bar_scale),
            self.frame.width * 0.9,
        );
        self.type_setter.lay_out_wrapped(
            &mut self.exit[1],
            self.theme.regular_face(typography::BASE * self.bar_scale),
            self.frame.width * 0.9,
        );
    }

    /// Leaves the logo out of [`MenuView::push`] while the startup intro draws it.
    pub fn set_logo_hidden(&mut self, hidden: bool) {
        self.logo_hidden = hidden;
    }

    /// Asks `glyphs` for every glyph the menu shows. Returns how many are not ready yet;
    /// repeat with [`GlyphCache::process`] in between until none are.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let icons = ICONS
            .iter()
            .filter(|&&icon| matches!(glyphs.glyph(GlyphKey::icon(icon, false)), Glyph::Pending))
            .count();
        icons
            + self
                .buttons
                .iter()
                .chain(&self.small)
                .chain(std::iter::once(&self.hint))
                .chain(&self.exit)
                .chain(
                    self.resume
                        .iter()
                        .flat_map(|card| card.lines.iter().chain(card.star.iter())),
                )
                .flat_map(|line| line.layout.glyphs())
                .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
                .count()
    }

    /// Draws the held Esc confirmation as a modal layer, including the full-window dim.
    /// Returns true while it replaces the menu's normal content.
    #[allow(clippy::too_many_arguments)]
    pub fn push_exit_hold(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &MenuSnapshot,
        opacity: f32,
        white: AtlasRegion,
    ) -> bool {
        let Some(exit) = snapshot.exit_hold else {
            return false;
        };
        self.lay_out_for(width, height);
        let theme = &self.theme;
        let scale = self.bar_scale;
        shapes.push_shape(&Shape::new(
            white.texture,
            white.uv,
            [0.0, 0.0],
            [width, height],
            faded(theme.bg[0], 0.72 * opacity),
        ));
        let side = 85.0 * scale;
        let gap = 13.0 * scale;
        let total = side
            + self
                .exit
                .iter()
                .map(|line| line.layout.height())
                .sum::<f32>()
            + 2.0 * gap;
        let top = (height - total) / 2.0;
        let rect = Rect {
            x: (width - side) / 2.0,
            y: top,
            width: side,
            height: side,
        };
        let hold_view = HoldView::new(*theme, HoldShape::Ring);
        if exit.hold.progress(exit.now_ns) <= 0.0 {
            let mut track = Shape::new(
                white.texture,
                white.uv,
                [rect.x, rect.y],
                [side, side],
                faded(theme.error, 0.25 * opacity),
            );
            track.radius = side / 2.0;
            track.outline = 0.12 * side;
            shapes.push_shape(&track);
        } else {
            hold_view.push(
                shapes,
                &exit.hold,
                &rect,
                theme.error,
                opacity,
                exit.now_ns,
                white,
                scale,
            );
        }
        let icon = side * 0.34;
        let [cx, cy] = rect.centre();
        crate::text::push_icon(
            text,
            glyphs,
            Icon::Power,
            [cx - icon / 2.0, cy - icon / 2.0],
            icon,
            faded(theme.error, opacity),
            theme,
        );
        let mut y = rect.y + rect.height + gap;
        for (i, line) in self.exit.iter().enumerate() {
            push_centred(
                text,
                line,
                [cx, y + line.layout.height() / 2.0],
                faded(theme.text, opacity * if i == 0 { 1.0 } else { 0.7 }),
                glyphs,
                theme,
            );
            y += line.layout.height() + gap;
        }
        true
    }

    /// Writes the menu at `pose` on a `width` × `height` window: shapes and the logo into
    /// `shapes` (`white` is an opaque white image, `art` the logo's), texts and icons into
    /// `text` (drawn with the MSDF shader). Allocation-free once warm and once the batches
    /// have room.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &MenuSnapshot,
        pose: Pose,
        white: AtlasRegion,
        art: Option<&LogoArt>,
    ) {
        if self.push_exit_hold(
            shapes,
            text,
            glyphs,
            width,
            height,
            snapshot,
            pose.opacity,
            white,
        ) {
            return;
        }
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        let shift = pose.offset * width;
        let theme = &self.theme;
        let scale = self.scale;
        let bar_scale = self.bar_scale;
        let opacity = pose.opacity;
        // The storyboard to and from the song select (ADR-0210): the buttons fly off to
        // the right one after another and the bar folds in height.
        let count = snapshot.buttons.len();
        let (_, fold) = crate::choreography::menu_away(pose.stage, 0, count);
        if snapshot.bar_alpha > 0.0 && fold < 1.0 {
            let bar = &snapshot.buttons[0].rect;
            let fill = faded(theme.menu_bar_fill, snapshot.bar_alpha * opacity);
            let folded = bar.height * (1.0 - fold);
            shapes.push_shape(&Shape::new(
                white.texture,
                white.uv,
                [0.0, bar.y + (bar.height - folded) / 2.0],
                [width, folded],
                fill,
            ));
        }
        for (i, button) in snapshot.buttons.iter().enumerate() {
            if button.rect.width <= 0.5 {
                continue;
            }
            let mut rect = button.rect;
            let ordinal = if snapshot.style == MenuStyle::Slam {
                [1, 0, 3, 2][i]
            } else {
                i
            };
            let (away, _) = crate::choreography::menu_away(pose.stage, ordinal, count);
            let slide = shift + away * (width - rect.x).max(0.0);
            rect.x += slide;
            match snapshot.style {
                MenuStyle::Slam => {
                    let alpha = opacity * snapshot.bar_alpha;
                    let tint = bar_tint(theme, i);
                    // Extend the two adjacent plates beneath the logo while keeping the
                    // content centred in the exposed part of each button.
                    let mut fill = super::bar_plate(button.rect, i, snapshot.logo_centre[0]);
                    fill.x += slide;
                    let lit = button.lit.max(if i == 0 && snapshot.play_press.is_some() {
                        1.0
                    } else {
                        0.0
                    });
                    let mut plate = Shape::new(
                        white.texture,
                        white.uv,
                        [fill.x, fill.y],
                        [fill.width, fill.height],
                        faded(Color::WHITE, 0.05 * alpha),
                    );
                    if theme.effects && lit > 0.0 {
                        shapes.push_shape(&Shape {
                            glow: theme.glow_width * bar_scale,
                            colour: faded(tint, theme.glow_alpha * lit * alpha),
                            ..plate
                        });
                    }
                    shapes.push_shape(&plate);
                    plate.colour = faded(tint, 0.45 * lit * alpha);
                    if theme.effects && i == 0 {
                        plate.pattern = theme.pattern_card * lit;
                    }
                    if let Some(progress) = snapshot.play_press.filter(|_| i == 0) {
                        shapes.push_shape_with_left_fill(
                            &plate,
                            fill.width * progress,
                            faded(tint, alpha),
                        );
                    } else {
                        shapes.push_shape(&plate);
                    }
                    let edge = (3.0 + 1.5 * lit) * bar_scale;
                    shapes.push_shape(&Shape::new(
                        white.texture,
                        white.uv,
                        [fill.x, fill.y + fill.height - edge],
                        [fill.width, edge],
                        faded(tint, (0.52 + 0.48 * lit) * alpha),
                    ));
                    if theme.effects
                        && let Some(progress) = snapshot.play_press.filter(|_| i == 0)
                    {
                        let [x, y] = snapshot.play_point;
                        let x = x + shift;
                        let r = ((rect.height * 0.45) * progress.sqrt())
                            .min((y - rect.y).min(rect.y + rect.height - y))
                            .max(0.0);
                        if r > 0.0 {
                            let mut ring = Shape::new(
                                white.texture,
                                white.uv,
                                [x - r, y - r],
                                [2.0 * r, 2.0 * r],
                                faded(theme.text, (1.0 - progress) * alpha),
                            );
                            ring.radius = r;
                            ring.outline = bar_scale * 1.5;
                            shapes.push_shape(&ring);
                        }
                    }
                }
                MenuStyle::Stable => {
                    // Stable's column: purple, the hovered button pink.
                    let tint = if button.hovered {
                        theme.menu_lazer_tints[2]
                    } else {
                        theme.menu_lazer_tints[0]
                    };
                    crate::widgets::tinted_button(
                        shapes,
                        white,
                        &rect,
                        theme,
                        scale,
                        tint,
                        button.hovered,
                        i as f32 * 0.37,
                        opacity * button.alpha.clamp(0.0, 1.0),
                        tint,
                    );
                }
            }
            let alpha = opacity
                * button.alpha
                * if snapshot.style == MenuStyle::Slam {
                    snapshot.bar_alpha
                } else {
                    1.0
                };
            let colour = faded(theme.text, alpha);
            if colour.a <= 0.0 {
                continue;
            }
            match snapshot.style {
                MenuStyle::Slam => {
                    let side = if i == 0 { 34.0 } else { 26.0 } * bar_scale;
                    let [cx, cy] = rect.centre();
                    let label = &self.small[i];
                    let gap = 7.0 * bar_scale;
                    let content = side + gap + label.layout.height();
                    let top = cy - content / 2.0;
                    let icon_colour = if button.lit > 0.5 || snapshot.play_press.is_some() && i == 0
                    {
                        colour
                    } else {
                        faded(bar_tint(theme, i), alpha)
                    };
                    crate::text::push_icon(
                        text,
                        glyphs,
                        ICONS[i],
                        [cx - side / 2.0, top],
                        side,
                        icon_colour,
                        theme,
                    );
                    push_centred(
                        text,
                        label,
                        [cx, top + side + gap + label.layout.height() / 2.0],
                        colour,
                        glyphs,
                        theme,
                    );
                }
                MenuStyle::Stable => {
                    // The label right of the logo, the icon at the far end.
                    let line = &self.buttons[i];
                    let left = snapshot.logo_centre[0]
                        + shift
                        + snapshot.logo_size / 2.0
                        + rect.height * 0.3;
                    let [_, cy] = rect.centre();
                    push_centred(
                        text,
                        line,
                        [left + line.layout.width() / 2.0, cy],
                        colour,
                        glyphs,
                        theme,
                    );
                    let side = rect.height * 0.5;
                    let right = rect.x + rect.width - rect.height * 0.4;
                    if right - side > left + line.layout.width() {
                        crate::text::push_icon(
                            text,
                            glyphs,
                            ICONS[i],
                            [right - side, cy - side / 2.0],
                            side,
                            colour,
                            theme,
                        );
                    }
                }
            }
        }
        if snapshot.style == MenuStyle::Slam {
            if !self.logo_hidden && theme.hotkey_hints && snapshot.bar_alpha < 1.0 {
                push_centred(
                    text,
                    &self.hint,
                    [width / 2.0 + shift, height * 0.85],
                    faded(theme.text, 0.62 * opacity * (1.0 - snapshot.bar_alpha)),
                    glyphs,
                    theme,
                );
            }
            if let (Some(card), Some(rect)) = (&self.resume, snapshot.resume) {
                card.push(
                    shapes,
                    text,
                    glyphs,
                    theme,
                    white,
                    rect,
                    shift,
                    opacity * snapshot.bar_alpha,
                    snapshot.resume_hovered,
                );
            }
        }
        if !self.logo_hidden
            && let Some(art) = art
        {
            let [cx, cy] = snapshot.logo_centre;
            push_logo(
                shapes,
                art,
                white,
                theme,
                &snapshot.logo,
                [cx + shift, cy],
                snapshot.logo_size,
                opacity,
                Some([width, height]),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_reaches_the_layout() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut type_setter = Typesetter::new(Arc::clone(&registry), 700);
        let mut line = Line::new("Hit error meter colour scheme");
        type_setter.lay_out(&mut line, 16.0);
        let bold = line.layout.width();
        assert_eq!(line.layout.glyphs()[0].weight, 700);
        let face = Face {
            size: 16.0,
            weight: 600,
            width: slam_text::NORMAL_WIDTH,
        };
        type_setter.lay_out_face(&mut line, face);
        assert_eq!(line.layout.glyphs()[0].weight, 600);
        assert!(line.layout.width() < bold);
        // A face with a `wdth` axis narrows by width.
        let mut narrow = Typesetter::new(registry, 600);
        narrow.family = narrow
            .registry
            .family(slam_text::FALLBACK_FAMILY)
            .expect("built-in");
        narrow.lay_out_face(&mut line, face);
        let normal = line.layout.width();
        narrow.lay_out_face(&mut line, Face { width: 80, ..face });
        assert_eq!(line.layout.glyphs()[0].width, 80);
        assert!(line.layout.width() < normal);
    }

    #[test]
    fn resume_card_wraps_long_russian_metadata_and_measurement_matches_view() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let theme = Theme::default();
        let labels = MenuResumeLabels {
            caption: "Продолжить".into(),
            star: Some("4,25".into()),
            title: "Очень длинное название карты для проверки корректного переноса текста на несколько строк без выхода за границы карточки".into(),
            detail: "Достаточно длинное название сложности — последнее прохождение вчера, точность 91,8%".into(),
        };
        let mut card = ResumeCard::new(&labels);
        card.lay_out(
            &mut Typesetter::new(Arc::clone(&registry), theme.font_weight),
            &theme,
        );
        assert_eq!(
            card.size,
            MenuView::measure_resume(registry, &theme, &labels)
        );
        assert!(card.lines[1].layout.lines().len() > 1);
        assert!(
            card.lines[2].layout.width() + card.detail_offset(&theme)
                <= RESUME_WIDTH - ResumeCard::PAD * 2.0 + 1.0
        );
        assert!(
            card.lines
                .iter()
                .all(|line| line.layout.width() <= RESUME_WIDTH - ResumeCard::PAD * 2.0 + 1.0)
        );
    }

    #[test]
    fn a_new_ui_scale_lays_out_once_and_the_same_one_not_at_all() {
        let labels = MenuLabels {
            title: "SLAM".into(),
            idle_hint: "Click the logo or press Enter".into(),
            exit_hold: "Hold Esc to exit".into(),
            exit_release: "Release to stay".into(),
            resume: None,
            buttons: [
                "Play".into(),
                "Settings".into(),
                "Exit".into(),
                "Skins".into(),
            ],
        };
        let mut view = MenuView::new(
            Arc::new(FontRegistry::with_builtin()),
            Theme::default(),
            &labels,
        );
        view.lay_out_for(1280.0, 720.0);
        let before = view.scale;
        // The same scale: nothing is stale.
        view.set_ui_scale(1.0);
        assert!(
            view.frame
                == Frame {
                    width: 1280.0,
                    height: 720.0
                }
        );
        view.set_ui_scale(1.5);
        assert!(
            view.frame
                != Frame {
                    width: 1280.0,
                    height: 720.0
                }
        );
        view.lay_out_for(1280.0, 720.0);
        assert_eq!(view.scale, before * 1.5);
        // Laid out: asking for the window again changes nothing.
        let laid = view.scale;
        view.lay_out_for(1280.0, 720.0);
        assert_eq!(view.scale, laid);
    }
}
