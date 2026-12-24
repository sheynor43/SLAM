//! Small parts of the rows: the sound's plate, the status with its badge, value buttons and
//! the tablet areas' picture.

use super::*;

/// The tint under the open sound's header at `slot` and the `below` cells of its settings,
/// with the accent line beside the settings.
pub(super) fn push_sound_plate(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    theme: &Theme,
    layout: &SettingsLayout,
    slot: usize,
    below: f32,
    opacity: f32,
) {
    let scale = layout.scale;
    let row = layout.row_cells(slot, FILTER_CELLS);
    let inset = layout.card_pad() / 2.0;
    let head = Rect {
        x: row.x + inset,
        width: (row.width - 2.0 * inset).max(0.0),
        ..row
    };
    let plate = Rect {
        height: head.height + below * layout.cell(),
        ..head
    };
    let mut fill = |rect: &Rect, alpha: f32, radius: f32| {
        draw(
            shapes,
            white,
            rect,
            faded(theme.accent, alpha * opacity),
            Look::Radius(radius),
            theme,
            scale,
        );
    };
    fill(&plate, 0.08, SETTINGS_TILE_RADIUS);
    fill(&head, 0.08, SETTINGS_TILE_RADIUS);
    let bar = Rect {
        x: plate.x,
        y: head.y + head.height,
        width: ROW_BAR * scale,
        height: (plate.height - head.height - layout.cell()).max(0.0),
    };
    fill(&bar, 1.0, ROW_BAR / 2.0);
}

/// Width of the accent bar at the left edge of a row under the keys' focus, in reference px.
pub(super) const ROW_BAR: f32 = 3.0;

/// The band of the row under the pointer (a faint white wash) or under the keys' focus (the
/// accent's wash and a bar at its left edge) over `fill`, which is the row's whole width: flush
/// with the card's edges, flat (a card's rounded corners lie beyond the rows' cells). `keys`
/// is how much (0 to 1) of the focus look shows against the pointer's, `fade` how much of the
/// band shows at all; `cell` is the layout's cell, the bar keeps half of it off the row's top
/// and bottom.
#[allow(clippy::too_many_arguments)]
pub(in crate::settings_screen) fn push_row_state(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    theme: &Theme,
    fill: &Rect,
    keys: f32,
    fade: f32,
    cell: f32,
    opacity: f32,
    scale: f32,
) {
    let alpha = ROW_HOVER_ALPHA + (ROW_FOCUS_ALPHA - ROW_HOVER_ALPHA) * keys;
    let wash = Color {
        r: Color::WHITE.r + (theme.accent.r - Color::WHITE.r) * keys,
        g: Color::WHITE.g + (theme.accent.g - Color::WHITE.g) * keys,
        b: Color::WHITE.b + (theme.accent.b - Color::WHITE.b) * keys,
        a: alpha,
    };
    draw(
        shapes,
        white,
        fill,
        faded(wash, opacity * fade),
        Look::Plain,
        theme,
        scale,
    );
    if keys > 0.0 {
        let bar = Rect {
            x: fill.x,
            y: fill.y + cell / 2.0,
            width: ROW_BAR * scale,
            height: (fill.height - cell).max(0.0),
        };
        draw(
            shapes,
            white,
            &bar,
            faded(theme.accent, opacity * fade * keys),
            Look::Radius(ROW_BAR / 2.0),
            theme,
            scale,
        );
    }
}

/// The button row that shows a runtime text, such as a folder path.
pub(super) struct ValueButton {
    pub(super) row: usize,
    /// The text of the button when the value is empty ("Not selected").
    pub(super) fallback: String,
    /// The value shown, to tell when it changes; buffer reserved up front.
    pub(super) seen: String,
}

/// Bytes reserved up front for the value text; longer ones are cut from the left first.
pub(super) const VALUE_CAPACITY: usize = 512;

/// The badge of a status row. A new status takes the old one's place: the old badge leaves
/// upwards, the new one comes from below, each fading.
pub(super) struct StatusView {
    pub(super) badges: Vec<BadgeView>,
    /// The status shown and the one before it, and since when.
    pub(super) shown: Option<usize>,
    pub(super) before: Option<usize>,
    pub(super) since_ns: u64,
}

/// How far a badge moves as it comes or goes, in its heights.
pub(super) const STATUS_SHIFT: f32 = 0.55;

impl StatusView {
    pub(super) fn new(badges: Vec<BadgeView>) -> StatusView {
        StatusView {
            badges,
            shown: None,
            before: None,
            since_ns: 0,
        }
    }

    /// Draws the badge of status `shown` at the right end of `row`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        row: &Rect,
        shown: usize,
        theme: &Theme,
        scale: f32,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        if self.shown != Some(shown) {
            // The first one shown is there at once.
            self.before = self.shown;
            self.shown = Some(shown);
            self.since_ns = now_ns;
        }
        let t = if self.before.is_none() {
            1.0
        } else {
            ease_in_out_cubic(progress(
                self.since_ns,
                now_ns,
                Theme::ns(theme.status_change_ms),
            ))
        };
        if t >= 1.0 {
            self.before = None;
        }
        let shift = if theme.animations == Animations::Full {
            STATUS_SHIFT
        } else {
            0.0
        };
        for (at, alpha, dy) in [(self.before, 1.0 - t, -t), (self.shown, t, 1.0 - t)] {
            let Some(badge) = at.and_then(|at| self.badges.get_mut(at)) else {
                continue;
            };
            let [width, height] = badge.size(scale);
            badge.push(
                shapes,
                text,
                glyphs,
                row.x + row.width - width,
                row.y + (row.height - height) / 2.0 + dy * shift * height,
                scale,
                opacity * alpha,
                white,
            );
        }
    }
}

/// How much (0 to 1) of the preview that starts at `slot` shows: the share of its height
/// inside the content area; above 0 when any of it does (the layer's clip cuts the rest).
pub(crate) fn preview_share(layout: &SettingsLayout, slot: usize) -> f32 {
    let first = layout.inner(slot, NOTE_CELLS);
    let last = layout.inner(
        slot + (PREVIEW_LINES - 1) * usize::from(NOTE_CELLS),
        NOTE_CELLS,
    );
    let height = last.y + last.height - first.y;
    if height <= 0.0 {
        return 0.0;
    }
    let content = layout.content();
    let top = first.y.max(content.y);
    let bottom = (last.y + last.height).min(content.y + content.height);
    ((bottom - top) / height).clamp(0.0, 1.0).sqrt()
}

/// Draws the tablet-area preview in `rect`: the surface fitted to it, the area turned about
/// its centre. Does not allocate; nothing is drawn for a surface without area.
pub(super) fn push_preview(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    preview: &AreaPreview,
    theme: &Theme,
    scale: f32,
    opacity: f32,
) {
    let [sw, sh] = preview.surface;
    if !(sw > 0.0 && sh > 0.0 && rect.width > 0.0 && rect.height > 0.0 && opacity > 0.0) {
        return;
    }
    let pad = theme.widget_pad * scale;
    let room = [
        (rect.width - 2.0 * pad).max(0.0),
        (rect.height - 2.0 * pad).max(0.0),
    ];
    let fit = (room[0] / sw).min(room[1] / sh);
    if !(fit > 0.0 && fit.is_finite()) {
        return;
    }
    let size = [sw * fit, sh * fit];
    let origin = [
        rect.x + (rect.width - size[0]) / 2.0,
        rect.y + (rect.height - size[1]) / 2.0,
    ];
    let outline = (theme.widget_track_height * scale / 3.0).max(1.0);
    let radius = theme.widget_pad * scale;
    let plate =
        |position: [f32; 2], size: [f32; 2], colour: Color, outline: f32, radius: f32| Shape {
            radius: radius.min(size[0].min(size[1]) / 2.0),
            outline,
            ..Shape::new(white.texture, white.uv, position, size, colour)
        };
    shapes.push_shape(&plate(
        origin,
        size,
        faded(theme.button_fill, opacity),
        0.0,
        radius,
    ));
    shapes.push_shape(&plate(
        origin,
        size,
        faded(theme.row_hover_fill, opacity),
        outline,
        radius,
    ));
    let area = [preview.size[0] * fit, preview.size[1] * fit];
    let centre = [
        origin[0] + preview.centre[0] * fit,
        origin[1] + preview.centre[1] * fit,
    ];
    let corner = [centre[0] - area[0] / 2.0, centre[1] - area[1] / 2.0];
    let first = shapes.len();
    shapes.push_shape(&plate(
        corner,
        area,
        faded(theme.widget_accent_fill, opacity * AREA_FILL_OPACITY),
        0.0,
        0.0,
    ));
    shapes.push_shape(&plate(
        corner,
        area,
        faded(theme.accent, opacity),
        outline,
        0.0,
    ));
    let turn = Affine::about(centre, 1.0, preview.rotation_deg.to_radians(), [0.0; 2]);
    shapes.transform_from(first, &turn, [1.0; 4]);
    let dot = (2.0 * outline).max(3.0 * scale);
    shapes.push_shape(&plate(
        [centre[0] - dot / 2.0, centre[1] - dot / 2.0],
        [dot, dot],
        faded(theme.accent, opacity),
        0.0,
        dot / 2.0,
    ));
}

/// How opaque the area's fill is, against its outline.
pub(super) const AREA_FILL_OPACITY: f32 = 0.35;
