//! Draw side of the menu (ADR-0186): the logo in layers with its visualiser, triangles and
//! side flashes, and the buttons of either style. Text is laid out again only when the
//! window size changes; once warm, `push` does not allocate.

use super::links::{LinksSnapshot, MenuLink};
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
use super::{MenuItem, MenuLayout, MenuSnapshot, MenuStyle, Rect};
use crate::screen::Pose;
use crate::theme::{LogoColours, Theme, faded, typography};
use crate::widgets::{HoldShape, HoldView};

/// The menu's localised texts, already formatted.
#[derive(Clone, Debug)]
pub struct MenuLabels {
    /// The tile of links, in [`MenuLink::ALL`] order: the name and the address of each.
    pub links: [(String, String); MenuLink::ALL.len()],
    pub title: String,
    pub idle_hint: String,
    pub exit_hold: String,
    pub exit_release: String,
    /// Button labels in [`MenuItem::ALL`] order.
    pub buttons: [String; MenuItem::ALL.len()],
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
/// The icons of the tile of links.
const LINK_ICONS: [Icon; 2] = [Icon::Globe, Icon::Github];

fn bar_tint(theme: &Theme, i: usize) -> Color {
    match MenuItem::ALL[i] {
        MenuItem::Play => theme.primary,
        MenuItem::Settings => theme.menu_lazer_tints[0],
        MenuItem::Exit => theme.disabled_text,
        MenuItem::Skins => theme.primary,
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
    /// The tile of links: each link's name and address.
    links: [[Line; 2]; MenuLink::ALL.len()],
    /// The tile's way out of the window and back.
    links_glide: crate::anim::Glide,
    exit: [Line; 2],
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
            links: labels
                .links
                .each_ref()
                .map(|(name, address)| [Line::new(name), Line::new(address)]),
            links_glide: crate::anim::Glide::default(),
            exit: [
                Line::new(&labels.exit_hold),
                Line::new(&labels.exit_release),
            ],
            bar_scale: 1.0,
            logo_hidden: false,
            theme,
        };
        view.lay_out();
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
        let tile = MenuLayout::new(self.frame.width, self.frame.height, &self.theme).links;
        let unit = tile.height / super::links::HEIGHT;
        for [name, address] in &mut self.links {
            let room = tile.width - (LINK_TEXT_X + LINK_PAD) * unit;
            self.type_setter.lay_out_wrapped(
                name,
                self.theme.heading_face(typography::units(15.0) * unit),
                room,
            );
            self.type_setter.lay_out_wrapped(
                address,
                self.theme.regular_face(typography::units(12.5) * unit),
                room,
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
            .chain(&LINK_ICONS)
            .filter(|&&icon| matches!(glyphs.glyph(GlyphKey::icon(icon, false)), Glyph::Pending))
            .count();
        icons
            + self
                .buttons
                .iter()
                .chain(&self.small)
                .chain(std::iter::once(&self.hint))
                .chain(self.links.iter().flatten())
                .chain(&self.exit)
                .flat_map(|line| line.layout.glyphs())
                .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
                .count()
    }

    /// Draws the held Esc confirmation as a modal layer, including the full-window dim.
    /// Returns true while the modal exists. Draw after the menu and the toolbar.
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
        let opacity = opacity * exit.opacity;
        if opacity <= 0.0 {
            return true;
        }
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
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        let shift = pose.offset * width;
        let theme = &self.theme;
        let scale = self.scale;
        let bar_scale = self.bar_scale;
        // Keep the underlying menu visible while the confirmation fades in.
        let opacity = pose.opacity * (1.0 - snapshot.exit_hold.map_or(0.0, |exit| exit.opacity));
        if opacity <= 0.0 {
            return;
        }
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
            let pressed = if i == 0 {
                snapshot
                    .play_press
                    .map_or(0.0, |t| (std::f32::consts::PI * t).sin())
            } else {
                0.0
            };
            let shrink = rect.height * 0.06 * pressed;
            rect.y += shrink / 2.0;
            rect.height -= shrink;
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
                    fill.y = rect.y;
                    fill.height = rect.height;
                    let lit = button.lit.max(pressed);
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
                    shapes.push_shape(&plate);
                    let edge = (3.0 + 1.5 * lit) * bar_scale;
                    shapes.push_shape(&Shape::new(
                        white.texture,
                        white.uv,
                        [fill.x, fill.y + fill.height - edge],
                        [fill.width, edge],
                        faded(tint, (0.52 + 0.48 * lit) * alpha),
                    ));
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
                    let icon_colour = if button.lit.max(pressed) > 0.5 {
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
        if snapshot.style == MenuStyle::Slam
            && !self.logo_hidden
            && theme.hotkey_hints
            && snapshot.bar_alpha < 1.0
        {
            push_centred(
                text,
                &self.hint,
                [width / 2.0 + shift, height * 0.85],
                faded(theme.text, 0.62 * opacity * (1.0 - snapshot.bar_alpha)),
                glyphs,
                theme,
            );
        }
        if let Some(links) = &snapshot.links {
            // It leaves to the left at once: the song select's bar comes where it stands. It
            // comes back once the bar is gone.
            let leaving = matches!(pose.stage, crate::screen::Stage::Leave { back: false, .. });
            let speed = theme.footer_slide_ms / 400.0;
            let times = crate::anim::GlideTimes {
                leave_ms: 130.0 * speed,
                enter_ms: 420.0 * speed,
                wait_ms: 200.0 * speed,
            };
            let away_ns = Theme::ns(theme.song_footer_away_ms);
            let now_ns = links.now_ns;
            if pose.stage == crate::screen::Stage::Rest {
                self.links_glide.rest_if_away(now_ns, away_ns);
            }
            let away = self.links_glide.step(leaving, now_ns, away_ns, times);
            let mut links = *links;
            links.rect.x += shift - away * (links.rect.x + links.rect.width);
            self.push_links(shapes, text, glyphs, &links, opacity, white, art);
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

impl MenuView {
    /// The tile of links: a plate running from the accent into the card's colour, the
    /// faint logo drifting at its right, the link's icon, name and address, and a dot
    /// for each link.
    #[allow(clippy::too_many_arguments)]
    fn push_links(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        links: &LinksSnapshot,
        opacity: f32,
        white: AtlasRegion,
        art: Option<&LogoArt>,
    ) {
        let theme = &self.theme;
        let tile = links.rect;
        let unit = tile.height / super::links::HEIGHT;
        let radius = typography::units(14.0) * unit;
        let base = theme.bg[1];
        let tint = |amount: f32| Color {
            r: base.r + (theme.primary.r - base.r) * amount,
            g: base.g + (theme.primary.g - base.g) * amount,
            b: base.b + (theme.primary.b - base.b) * amount,
            a: 0.97,
        };
        let mut plate = Shape::new(
            white.texture,
            white.uv,
            [tile.x, tile.y],
            [tile.width, tile.height],
            faded(tint(0.30 + 0.10 * links.lit), opacity),
        );
        plate.radius = radius;
        plate.gradient = Some(Gradient::Horizontal(faded(
            tint(0.04 + 0.08 * links.lit),
            opacity,
        )));
        crate::widgets::push_shadow(shapes, &plate, theme, unit, opacity);
        shapes.push_shape(&plate);
        if let Some(art) = art {
            let first = shapes.len();
            let size = typography::units(112.0) * unit;
            let (sin, cos) = (links.drift * std::f32::consts::TAU).sin_cos();
            let drift = typography::units(5.0) * unit;
            let centre = [
                tile.x + tile.width - typography::units(44.0) * unit + cos * drift,
                tile.y + tile.height * 0.45 + sin * drift,
            ];
            push_whole(
                shapes,
                art.layers(size),
                &theme.logo,
                centre,
                size,
                0.22 * opacity,
            );
            // Kept off the rounded corners.
            shapes.clip_y_from(first, tile.y + 1.0, tile.y + tile.height - 1.0);
            shapes.clip_x_from(first, tile.x, tile.x + tile.width - radius * 0.3);
        }
        // Each link slides across the tile, the old one out as the new one comes.
        let first = (shapes.len(), text.len());
        let travel = links.way * tile.width;
        let pair = [
            (links.shown, travel * (1.0 - links.turn), links.turn),
            (links.from, -travel * links.turn, 1.0 - links.turn),
        ];
        for (link, dx, seen) in pair {
            // With nothing to slide, one fades out before the other fades in.
            let seen = if links.way == 0.0 {
                (2.0 * seen - 1.0).max(0.0)
            } else {
                seen
            };
            if seen <= 0.0 {
                continue;
            }
            let alpha = opacity * seen;
            let side = typography::units(44.0) * unit;
            let plate = Rect {
                x: tile.x + LINK_PAD * unit + dx,
                y: tile.y + (tile.height - side) / 2.0,
                width: side,
                height: side,
            };
            let mut square = Shape::new(
                white.texture,
                white.uv,
                [plate.x, plate.y],
                [plate.width, plate.height],
                faded(theme.primary, 0.28 * alpha),
            );
            square.radius = typography::units(11.0) * unit;
            shapes.push_shape(&square);
            let glyph = typography::units(23.0) * unit;
            let [cx, cy] = plate.centre();
            let icon = match link {
                MenuLink::Site => Icon::Globe,
                MenuLink::Github => Icon::Github,
                MenuLink::Support => Icon::Heart,
            };
            crate::text::push_icon(
                text,
                glyphs,
                icon,
                [cx - glyph / 2.0, cy - glyph / 2.0],
                glyph,
                faded(theme.text, alpha),
                theme,
            );
            let at = MenuLink::ALL.iter().position(|l| *l == link).unwrap_or(0);
            let [name, address] = &self.links[at];
            let x = tile.x + LINK_TEXT_X * unit + dx;
            let y = tile.y + (tile.height - name.layout.height() - address.layout.height()) / 2.0;
            crate::text::push_text(
                text,
                &name.layout,
                [x, y],
                faded(theme.text, alpha),
                glyphs,
                theme,
            );
            crate::text::push_text(
                text,
                &address.layout,
                [x, y + name.layout.height()],
                faded(theme.text, 0.65 * alpha),
                glyphs,
                theme,
            );
        }
        shapes.clip_x_from(first.0, tile.x, tile.x + tile.width);
        text.clip_x_from(first.1, tile.x, tile.x + tile.width);
        // The dots: a long one for the link shown.
        let height = typography::units(5.0) * unit;
        let gap = height;
        let long = typography::units(18.0) * unit;
        let mut x = tile.x + tile.width - typography::units(12.0) * unit;
        let y = tile.y + tile.height - typography::units(9.0) * unit - height;
        for link in MenuLink::ALL.into_iter().rev() {
            let part = if link == links.shown {
                links.turn
            } else if link == links.from {
                1.0 - links.turn
            } else {
                0.0
            };
            let width = height + (long - height) * part;
            x -= width;
            let off = theme.bg[4];
            let colour = Color {
                r: off.r + (theme.primary.r - off.r) * part,
                g: off.g + (theme.primary.g - off.g) * part,
                b: off.b + (theme.primary.b - off.b) * part,
                a: 1.0,
            };
            let mut dot = Shape::new(
                white.texture,
                white.uv,
                [x, y],
                [width, height],
                faded(colour, opacity),
            );
            dot.radius = height / 2.0;
            shapes.push_shape(&dot);
            x -= gap;
        }
    }
}

/// Where the tile's icon and texts start, mockup pixels as points.
const LINK_PAD: f32 = typography::units(16.0);
const LINK_TEXT_X: f32 = typography::units(73.0);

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
    fn a_new_ui_scale_lays_out_once_and_the_same_one_not_at_all() {
        let labels = MenuLabels {
            title: "SLAM".into(),
            idle_hint: "Click the logo or press Enter".into(),
            links: [
                ("SLAM website".into(), "sheynor-slam.pages.dev".into()),
                ("SLAM on GitHub".into(), "github.com/sheynor43/SLAM".into()),
                ("Support SLAM".into(), "A voluntary donation".into()),
            ],
            exit_hold: "Hold Esc to exit".into(),
            exit_release: "Release to stay".into(),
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
