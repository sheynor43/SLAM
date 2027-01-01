//! SLAM's results screen made of parts (ADR-0301): which parts there are, how big each is
//! and where a layout's `results` section puts them in a window. Each part draws itself
//! with its box's top-left corner at (0, 0) at [`BoardLayout::scale`] pixels per mockup
//! pixel; its element's map then moves, scales and turns it into place, as a HUD element's
//! (ADR-0109). Hit testing turns the pointer back into the part's own pixels.
//!
//! The built-in layout "SLAM" ([`builtin_section`]) puts the parts where screen B has them
//! (ADR-0248) for the window it is made for.

use slam_render::grade::Grade;
use slam_render::sprite::Affine;

use super::argon::{self, ArgonPanel, PANEL_COUNT};
use super::board::{
    BarButton, Card, FOOTER_BUTTON, FOOTER_GAP, FOOTER_HEIGHT, FOOTER_PAD, FOOTER_WIDTHS,
    MISS_ROWS, toolbar_band,
};
use super::images::{MAX_IMAGES, PlacedImage};
use crate::hud_layout::{Anchor, ComponentKind, LayoutElement, unit_scale};
use crate::menu::Rect;
use crate::theme::Theme;

/// Mockup pixels (the 1920×1080 mockups of ADR-0248) per screen unit (the 640×480 screen
/// of a layout): 1080 / 480.
pub const MOCKUP_PER_UNIT: f32 = 1080.0 / 480.0;

/// The most parts a screen places; further elements are left out.
pub const MAX_PARTS: usize = 24;

/// The property that says whether a part draws its own card under it; true without it.
pub const CARD_PROPERTY: &str = "card";
/// The properties with a part's size in screen units; the part's own size without them.
pub const WIDTH_PROPERTY: &str = "width";
pub const HEIGHT_PROPERTY: &str = "height";

/// A part of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A plain card other parts stand on.
    Panel,
    Beatmap,
    Accuracy,
    Tiles,
    Pp,
    Details,
    Card(Card),
    /// The bar of buttons along the bottom: as wide as the window. lazer's Argon footer
    /// places it too (ADR-0307).
    Footer,
    /// One of lazer's Argon panels, in SLAM's look (ADR-0307).
    Argon(ArgonPanel),
}

/// Top padding, a title line, the artist, the gap and the stars' row, in mockup pixels; a
/// taller part gives a long title a second line.
const BEATMAP_HEIGHT: f32 = 136.0;
/// The ring and the gap under it (as screen B measures it).
const ACCURACY_HEIGHT: f32 = 225.0;
/// The tiles and the gap under them.
const TILES_HEIGHT: f32 = 88.0;
/// The heading, three rows and the gap under them.
const PP_HEIGHT: f32 = 125.0;
/// The heading, three rows of two and the padding under them: the column ends where
/// screen B's card does (702 px).
const DETAILS_HEIGHT: f32 = 128.0;
/// The left column's width.
const LEFT_WIDTH: f32 = 600.0;

impl Part {
    /// SLAM's own parts: screen B's.
    pub const ALL: [Part; 13] = [
        Part::Panel,
        Part::Beatmap,
        Part::Accuracy,
        Part::Tiles,
        Part::Pp,
        Part::Details,
        Part::Card(Card::Judgements),
        Part::Card(Card::Timing),
        Part::Card(Card::HitError),
        Part::Card(Card::Health),
        Part::Card(Card::Misses),
        Part::Card(Card::Local),
        Part::Footer,
    ];

    /// lazer's Argon panels.
    pub const ARGON: [Part; PANEL_COUNT] = [
        Part::Argon(ArgonPanel::Rank),
        Part::Argon(ArgonPanel::Beatmap),
        Part::Argon(ArgonPanel::Player),
        Part::Argon(ArgonPanel::Score),
        Part::Argon(ArgonPanel::Statistics),
    ];

    /// The part an element of `kind` places, if it is one.
    pub fn of(kind: &ComponentKind) -> Option<Part> {
        if let Some(panel) = argon::panel_of(kind) {
            return Some(Part::Argon(panel));
        }
        if argon::is_footer(kind) {
            return Some(Part::Footer);
        }
        Some(match kind {
            ComponentKind::ResultsCard => Part::Panel,
            ComponentKind::ResultsBeatmap => Part::Beatmap,
            ComponentKind::ResultsAccuracy => Part::Accuracy,
            ComponentKind::ResultsTiles => Part::Tiles,
            ComponentKind::ResultsPp => Part::Pp,
            ComponentKind::ResultsDetails => Part::Details,
            ComponentKind::ResultsJudgements => Part::Card(Card::Judgements),
            ComponentKind::ResultsTiming => Part::Card(Card::Timing),
            ComponentKind::ResultsHitError => Part::Card(Card::HitError),
            ComponentKind::ResultsHealth => Part::Card(Card::Health),
            ComponentKind::ResultsMisses => Part::Card(Card::Misses),
            ComponentKind::ResultsLocal => Part::Card(Card::Local),
            ComponentKind::ResultsFooter => Part::Footer,
            _ => return None,
        })
    }

    /// The kind of the elements that place it.
    pub fn kind(self) -> ComponentKind {
        match self {
            Part::Panel => ComponentKind::ResultsCard,
            Part::Beatmap => ComponentKind::ResultsBeatmap,
            Part::Accuracy => ComponentKind::ResultsAccuracy,
            Part::Tiles => ComponentKind::ResultsTiles,
            Part::Pp => ComponentKind::ResultsPp,
            Part::Details => ComponentKind::ResultsDetails,
            Part::Card(Card::Judgements) => ComponentKind::ResultsJudgements,
            Part::Card(Card::Timing) => ComponentKind::ResultsTiming,
            Part::Card(Card::HitError) => ComponentKind::ResultsHitError,
            Part::Card(Card::Health) => ComponentKind::ResultsHealth,
            Part::Card(Card::Misses) => ComponentKind::ResultsMisses,
            Part::Card(Card::Local) => ComponentKind::ResultsLocal,
            Part::Footer => ComponentKind::ResultsFooter,
            Part::Argon(panel) => ComponentKind::Unknown(panel.class().to_owned()),
        }
    }

    /// Its own size in mockup pixels: screen B's at 1920×1080 (ADR-0248). The footer's
    /// width is the window's.
    pub fn mockup_size(self) -> [f32; 2] {
        let side = (1920.0 - 2.0 * 40.0 - LEFT_WIDTH - 2.0 * 18.0) / 2.0;
        match self {
            Part::Panel => [LEFT_WIDTH, left_height()],
            Part::Beatmap => [LEFT_WIDTH, BEATMAP_HEIGHT],
            Part::Accuracy => [LEFT_WIDTH, ACCURACY_HEIGHT],
            Part::Tiles => [LEFT_WIDTH, TILES_HEIGHT],
            Part::Pp => [LEFT_WIDTH, PP_HEIGHT],
            Part::Details => [LEFT_WIDTH, DETAILS_HEIGHT],
            Part::Card(card) => [side, card_height(card)],
            Part::Footer => [1920.0, FOOTER_HEIGHT],
            // lazer's pixels are 1080 / 768 of a mockup pixel.
            Part::Argon(panel) => panel
                .lazer_size()
                .map(|l| l * argon::UNITS_PER_LAZER * MOCKUP_PER_UNIT),
        }
    }

    /// Whether it may turn: the footer stays level, as lazer's (ADR-0301).
    pub fn can_rotate(self) -> bool {
        self != Part::Footer
    }

    /// Whether it draws a card under itself unless told not to: all but the footer, which
    /// is a bar, and lazer's panels, which draw their own. The plain card is nothing but its
    /// card.
    pub(crate) fn carded(self) -> bool {
        !matches!(self, Part::Footer | Part::Argon(_))
    }

    /// Whether its element says its size: lazer's panels keep theirs (ADR-0307).
    fn sized(self) -> bool {
        !matches!(self, Part::Argon(_))
    }
}

/// The heights of the mockup's cards.
fn card_height(card: Card) -> f32 {
    match card {
        Card::Judgements => 266.0,
        Card::Timing => 273.0,
        Card::HitError => 230.0,
        Card::Health => 222.0,
        Card::Misses => 277.0,
        Card::Local => 174.0,
    }
}

/// The left column: its five parts one under the other.
fn left_height() -> f32 {
    BEATMAP_HEIGHT + ACCURACY_HEIGHT + TILES_HEIGHT + PP_HEIGHT + DETAILS_HEIGHT
}

/// One placed part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedPart {
    pub part: Part,
    /// Its box in its own pixels, before its element's scale.
    pub size: [f32; 2],
    /// From its own pixels to the window's.
    pub map: Affine,
    /// From the window's pixels to its own; `None` when the map squashes it flat.
    inverse: Option<Affine>,
    pub alpha: f32,
    /// Whether it draws a card under itself.
    pub card: bool,
    /// The index of its element in the section it was placed from; `None` for the built-in
    /// layout.
    pub element: Option<usize>,
    /// Its element's own colours (ADR-0313).
    pub grade: Grade,
}

impl PlacedPart {
    /// `point` (window pixels) in the part's own pixels.
    pub fn local(&self, point: [f32; 2]) -> Option<[f32; 2]> {
        self.inverse.map(|inverse| inverse.apply(point))
    }

    /// Whether `point` (window pixels) is on `rect` (the part's own pixels).
    pub fn hits(&self, rect: &Rect, point: [f32; 2]) -> bool {
        self.local(point).is_some_and(|[x, y]| rect.contains(x, y))
    }

    /// The window's box around `rect` (the part's own pixels).
    pub fn bounds(&self, rect: &Rect) -> Rect {
        let corners = [
            [rect.x, rect.y],
            [rect.x + rect.width, rect.y],
            [rect.x, rect.y + rect.height],
            [rect.x + rect.width, rect.y + rect.height],
        ]
        .map(|p| self.map.apply(p));
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for [x, y] in corners {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        Rect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        }
    }

    /// Its whole box in its own pixels.
    pub fn own(&self) -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            width: self.size[0],
            height: self.size[1],
        }
    }
}

/// `map`'s inverse, if it has one.
fn inverse(map: &Affine) -> Option<Affine> {
    let det = map.a * map.d - map.b * map.c;
    if det.abs() < 1e-9 || !det.is_finite() {
        return None;
    }
    let (a, b, c, d) = (map.d / det, -map.b / det, -map.c / det, map.a / det);
    Some(Affine {
        a,
        b,
        c,
        d,
        tx: -(a * map.tx + c * map.ty),
        ty: -(b * map.tx + d * map.ty),
    })
}

/// What an element says of its part, without its properties' map: what placing needs,
/// so that the built-in layout is placed without allocating.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    part: Part,
    anchor: Anchor,
    origin: Anchor,
    /// Screen units.
    position: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    alpha: f32,
    visible: bool,
    /// Screen units; the part's own without it.
    size: [Option<f32>; 2],
    card: Option<bool>,
    /// Its own colours (ADR-0313).
    grade: Grade,
}

impl Placement {
    fn of(e: &LayoutElement) -> Option<Placement> {
        let number = |key: &str| {
            e.properties
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .map(|v| v as f32)
        };
        let part = Part::of(&e.component)?;
        let sized = part.sized() && !argon::is_footer(&e.component);
        Some(Placement {
            part,
            anchor: e.anchor,
            origin: e.origin,
            position: e.position,
            scale: e.scale,
            rotation: e.rotation,
            alpha: e.alpha,
            visible: e.visible,
            size: if sized {
                [number(WIDTH_PROPERTY), number(HEIGHT_PROPERTY)]
            } else {
                [None; 2]
            },
            card: e
                .properties
                .get(CARD_PROPERTY)
                .and_then(serde_json::Value::as_bool),
            grade: super::grade::grade_of(e),
        })
    }

    /// The element that says it.
    fn element(&self) -> LayoutElement {
        let mut e = LayoutElement::new(self.part.kind(), self.anchor, self.position);
        e.origin = self.origin;
        e.scale = self.scale;
        e.rotation = self.rotation;
        e.alpha = self.alpha;
        e.visible = self.visible;
        for (key, side) in [WIDTH_PROPERTY, HEIGHT_PROPERTY].into_iter().zip(self.size) {
            if let Some(n) = side.and_then(|v| serde_json::Number::from_f64(f64::from(v))) {
                e.properties.insert(key.to_owned(), n.into());
            }
        }
        if let Some(card) = self.card {
            e.properties.insert(CARD_PROPERTY.to_owned(), card.into());
        }
        e
    }

    /// The map from the part's own pixels of `size` to the window's, as
    /// [`LayoutElement::transform`] at the interface scale `k`.
    /// `top` window pixels at the top are not the screen's: lazer's toolbar (ADR-0311).
    fn transform(&self, width: f32, height: f32, size: [f32; 2], k: f32, band: [f32; 2]) -> Affine {
        let unit = unit(width, height);
        let anchor = self.anchor.fraction();
        let origin = self.origin.fraction();
        let [top, bottom] = band;
        let at = [
            anchor[0] * width + self.position[0] * k * unit,
            top + anchor[1] * (height - top - bottom) + self.position[1] * k * unit,
        ];
        let pivot = [origin[0] * size[0], origin[1] * size[1]];
        let rotation = if self.part.can_rotate() {
            self.rotation
        } else {
            0.0
        };
        let (sin, cos) = rotation.to_radians().sin_cos();
        let [sx, sy] = self.scale.map(|s| s * k);
        let (a, b, c, d) = (cos * sx, sin * sx, -sin * sy, cos * sy);
        Affine {
            a,
            b,
            c,
            d,
            tx: at[0] - (a * pivot[0] + c * pivot[1]),
            ty: at[1] - (b * pivot[0] + d * pivot[1]),
        }
    }
}

/// The footer's bar and buttons in its own pixels at `s` pixels per mockup pixel.
pub fn footer_geometry(size: [f32; 2], s: f32) -> (Rect, [Rect; BarButton::COUNT]) {
    let bar = Rect {
        x: 0.0,
        y: 0.0,
        width: size[0],
        height: size[1],
    };
    let button_h = FOOTER_BUTTON * s;
    let mut x = FOOTER_PAD * s;
    let buttons = FOOTER_WIDTHS.map(|w| {
        let r = Rect {
            x,
            y: (size[1] - button_h) / 2.0,
            width: w * s,
            height: button_h,
        };
        x += (w + FOOTER_GAP) * s;
        r
    });
    (bar, buttons)
}

/// How far under its card's top the performance's part stands on the statistics page:
/// its title then lines up with the cards' (mockup pixels).
pub const PAGE_INSET: f32 = 17.0;

/// How many parts the statistics page has (ADR-0313).
pub const STATISTICS_PARTS: usize = 8;

/// The statistics page in SLAM's cards (ADR-0313): under lazer's results, and in place of
/// stable's details. Where each part goes on a page `width` pixels wide whose top is at
/// 0, at `s` pixels per mockup pixel. Three columns: the judgements, the health and the
/// local scores; the timing and the hit error over time; the performance and the details
/// on one card, and the misses, which open the miss browser.
pub fn statistics_page(width: f32, s: f32) -> [(Part, Rect); STATISTICS_PARTS] {
    let (margin, gap) = (40.0 * s, 18.0 * s);
    let column = ((width - 2.0 * margin - 2.0 * gap) / 3.0).max(0.0);
    let mut tops = [margin; 3];
    let mut at = |i: usize, part: Part| {
        let height = part.mockup_size()[1] * s;
        // The performance's title stands as low on its card as the cards' titles do.
        if part == Part::Pp {
            tops[i] += PAGE_INSET * s;
        }
        let r = Rect {
            x: margin + i as f32 * (column + gap),
            y: tops[i],
            width: column,
            height,
        };
        // The performance and the details share one card, as on screen B's left.
        tops[i] += height + if part == Part::Pp { 0.0 } else { gap };
        (part, r)
    };
    [
        at(0, Part::Card(Card::Judgements)),
        at(0, Part::Card(Card::Health)),
        at(0, Part::Card(Card::Local)),
        at(1, Part::Card(Card::Timing)),
        at(1, Part::Card(Card::HitError)),
        at(2, Part::Pp),
        at(2, Part::Details),
        at(2, Part::Card(Card::Misses)),
    ]
}

/// The statistics page's height in mockup pixels: its tallest column and its margins.
pub fn statistics_page_height() -> f32 {
    let items = statistics_page(3000.0, 1.0);
    items
        .iter()
        .map(|(_, r)| r.y + r.height)
        .fold(0.0, f32::max)
        + 40.0
}

/// Pixels per mockup pixel of stable's statistics page in a window `height` high whose
/// page scrolls `scroll_area` pixels: the interface's scale, smaller where the page would
/// not fit (ADR-0313).
pub fn stable_page_scale(height: f32, ui_scale: f32, scroll_area: f32) -> f32 {
    (height / 1080.0 * ui_scale).min(scroll_area / statistics_page_height())
}

/// The misses card on the statistics page: its box on the page (see [`statistics_page`]).
pub fn statistics_misses(width: f32, s: f32) -> Rect {
    statistics_page(width, s)
        .into_iter()
        .find(|(p, _)| *p == Part::Card(Card::Misses))
        .map_or(Rect::default(), |(_, r)| r)
}

/// What of the statistics page's misses card is under `point` (page pixels): `Some(Some)`
/// a row showing one of `count` misses, `Some(None)` the card's button.
pub fn statistics_miss_at(
    width: f32,
    s: f32,
    point: [f32; 2],
    count: usize,
) -> Option<Option<usize>> {
    let card = statistics_misses(width, s);
    let local = [point[0] - card.x, point[1] - card.y];
    let (rows, browse) = misses_geometry([card.width, card.height], s);
    if let Some(i) = rows
        .iter()
        .take(count.min(MISS_ROWS))
        .position(|r| r.contains(local[0], local[1]))
    {
        return Some(Some(i));
    }
    (count > 0 && browse.contains(local[0], local[1])).then_some(None)
}

/// Where the bar's last button ends, in its own pixels at `s`.
pub fn footer_end(s: f32) -> f32 {
    (FOOTER_PAD + FOOTER_WIDTHS.iter().sum::<f32>() + 3.0 * FOOTER_GAP + FOOTER_PAD) * s
}

/// The misses card's rows and its button in its own pixels at `s`.
pub fn misses_geometry(size: [f32; 2], s: f32) -> ([Rect; MISS_ROWS], Rect) {
    let pad_x = 22.0 * s;
    let rows = std::array::from_fn(|i| Rect {
        x: pad_x - 8.0 * s,
        y: 42.0 * s + i as f32 * 34.0 * s,
        width: size[0] - 2.0 * pad_x + 16.0 * s,
        height: 34.0 * s,
    });
    let browse = Rect {
        x: pad_x,
        y: size[1] - 18.0 * s - 44.0 * s,
        width: size[0] - 2.0 * pad_x,
        height: 44.0 * s,
    };
    (rows, browse)
}

/// Where a layout's results parts are in a window (ADR-0301). Fixed size: the update side
/// keeps it for hit testing and the draw side builds it each frame without allocating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardLayout {
    /// Pixels per mockup pixel in a part's own pixels.
    pub scale: f32,
    parts: [PlacedPart; MAX_PARTS],
    len: usize,
    /// The player's own images, in the section's order (ADR-0302).
    images: [Option<PlacedImage>; MAX_IMAGES],
    /// The window.
    pub size: [f32; 2],
    /// Whether it places lazer's Argon components: the screen is under lazer's toolbar and
    /// the footer is lazer's (ADR-0311).
    pub lazer: bool,
    /// The window pixels at the top its parts are placed under.
    pub(crate) top: f32,
    /// The window pixels at the bottom its parts are placed over: lazer's screen footer
    /// (ADR-0313). The footer itself stands on the window's bottom.
    pub(crate) bottom: f32,
}

/// Window pixels per screen unit at the interface scale: the 640×480 screen fitted in the
/// window, grown with the menu's scale (as the HUD with the game's, ADR-0118).
fn unit(width: f32, height: f32) -> f32 {
    unit_scale(width, height)
}

impl BoardLayout {
    /// The built-in layout "SLAM" (ADR-0301): screen B's parts where they are for this
    /// window. Does not allocate.
    pub fn new(width: f32, height: f32, theme: &Theme) -> BoardLayout {
        let mut layout = BoardLayout::empty(width, height);
        for p in builtin_placements(width, height, theme) {
            layout.place(&p, theme, None);
        }
        layout
    }

    /// The parts of `section` (a layout's `results`) in a `width` × `height` window. The
    /// first element of each part counts; hidden ones and other kinds are left out.
    pub fn from_section(
        section: &[LayoutElement],
        width: f32,
        height: f32,
        theme: &Theme,
    ) -> BoardLayout {
        let mut layout = BoardLayout::empty(width, height);
        if argon::is_argon_section(section) {
            // lazer's results screen is under its toolbar, 40 of its pixels high.
            layout.lazer = true;
            let lazer_pixel = argon::UNITS_PER_LAZER * unit(width, height) * theme.ui_scale;
            layout.top = argon::TOOLBAR * lazer_pixel;
            // ...and over its screen footer, which its screen's content leaves room for.
            layout.bottom = argon::FOOTER * lazer_pixel;
        }
        let mut images = 0;
        for (i, e) in section.iter().enumerate() {
            if let Some(p) = Placement::of(e) {
                layout.place(&p, theme, Some(i));
            } else if images < MAX_IMAGES
                && let Some(image) = PlacedImage::of(i, layout.len, e)
            {
                layout.images[images] = Some(image);
                images += 1;
            }
        }
        layout
    }

    fn empty(width: f32, height: f32) -> BoardLayout {
        let blank = PlacedPart {
            part: Part::Panel,
            size: [0.0; 2],
            map: Affine::IDENTITY,
            inverse: None,
            alpha: 0.0,
            card: false,
            element: None,
            grade: Grade::NONE,
        };
        BoardLayout {
            scale: unit(width, height) / MOCKUP_PER_UNIT,
            parts: [blank; MAX_PARTS],
            len: 0,
            images: [None; MAX_IMAGES],
            size: [width, height],
            lazer: false,
            top: 0.0,
            bottom: 0.0,
        }
    }

    /// The player's own images of the section, in its order (ADR-0302).
    pub fn images(&self) -> impl Iterator<Item = &PlacedImage> {
        self.images.iter().flatten()
    }

    /// The box in its own pixels and the map to the window's of `image`, an image `size`
    /// pixels big, at the interface scale `k`.
    pub fn image_place(&self, image: &PlacedImage, size: [f32; 2], k: f32) -> ([f32; 2], Affine) {
        let own = PlacedImage::own_size(size, self.scale);
        let [width, height] = self.size;
        (own, image.map(width, height, unit(width, height), own, k))
    }

    /// Adds `p` if it places a part not placed yet.
    fn place(&mut self, p: &Placement, theme: &Theme, element: Option<usize>) {
        let part = p.part;
        if !p.visible || self.len == MAX_PARTS || self.find(part).is_some() {
            return;
        }
        let [width, height] = self.size;
        let unit = unit(width, height);
        let k = theme.ui_scale;
        let own = part.mockup_size().map(|m| m / MOCKUP_PER_UNIT);
        let side = |i: usize| p.size[i].unwrap_or(own[i]).max(0.0) * unit;
        let size = [
            match part {
                // As wide as the window whatever its scale (lazer's footer, ADR-0301).
                Part::Footer => width / (p.scale[0].abs() * k).max(1e-3),
                _ => side(0),
            },
            side(1),
        ];
        let bottom = if part == Part::Footer {
            0.0
        } else {
            self.bottom
        };
        let map = p.transform(width, height, size, k, [self.top, bottom]);
        self.parts[self.len] = PlacedPart {
            part,
            size,
            map,
            inverse: inverse(&map),
            alpha: p.alpha.clamp(0.0, 1.0),
            card: p.card.unwrap_or(part.carded()),
            element,
            grade: p.grade,
        };
        self.len += 1;
    }

    /// How far the screen is scrolled up, in window pixels, with lazer's statistics page
    /// `scroll` (0 to 1) of the way in: by the room between its toolbar and its footer.
    /// Only lazer's screen scrolls (ADR-0313).
    pub fn scrolled(&self, scroll: f32) -> f32 {
        match self.lazer {
            true => self.page_span() * scroll.clamp(0.0, 1.0),
            false => 0.0,
        }
    }

    /// The top of lazer's statistics page in the window at `scroll`.
    pub fn page_top(&self, scroll: f32) -> f32 {
        self.top + self.page_span() - self.scrolled(scroll)
    }

    fn page_span(&self) -> f32 {
        (self.size[1] - self.top - self.bottom).max(0.0)
    }

    /// The placed parts in drawing order.
    pub fn parts(&self) -> &[PlacedPart] {
        &self.parts[..self.len]
    }

    pub fn find(&self, part: Part) -> Option<&PlacedPart> {
        self.parts().iter().find(|p| p.part == part)
    }

    /// The topmost part under `point` among those `wanted`.
    fn top(&self, point: [f32; 2], wanted: impl Fn(Part) -> bool) -> Option<&PlacedPart> {
        self.parts()
            .iter()
            .rev()
            .find(|p| wanted(p.part) && p.hits(&p.own(), point))
    }

    /// The footer button under the pointer.
    pub fn button_at(&self, x: f32, y: f32) -> Option<BarButton> {
        let footer = self.top([x, y], |p| p == Part::Footer)?;
        let (_, buttons) = footer_geometry(footer.size, self.scale);
        BarButton::ALL
            .into_iter()
            .find(|b| footer.hits(&buttons[*b as usize], [x, y]))
    }

    /// The miss row under the pointer, if it shows a miss of `count`.
    pub fn miss_row_at(&self, x: f32, y: f32, count: usize) -> Option<usize> {
        let card = self.top([x, y], |p| p == Part::Card(Card::Misses))?;
        let (rows, _) = misses_geometry(card.size, self.scale);
        rows.iter().take(count).position(|r| card.hits(r, [x, y]))
    }

    /// Whether the pointer is on the misses card's button.
    pub fn browse_at(&self, x: f32, y: f32) -> bool {
        self.top([x, y], |p| p == Part::Card(Card::Misses))
            .is_some_and(|card| card.hits(&misses_geometry(card.size, self.scale).1, [x, y]))
    }

    /// A footer button's box in the window; `None` without a footer.
    pub fn button(&self, button: BarButton) -> Option<Rect> {
        let footer = self.find(Part::Footer)?;
        let (_, buttons) = footer_geometry(footer.size, self.scale);
        Some(footer.bounds(&buttons[button as usize]))
    }

    /// The `i`th miss row's box in the window; `None` without a misses card.
    pub fn miss_row(&self, i: usize) -> Option<Rect> {
        let card = self.find(Part::Card(Card::Misses))?;
        let (rows, _) = misses_geometry(card.size, self.scale);
        Some(card.bounds(rows.get(i)?))
    }

    /// The free part of the footer, right of its buttons, in the window: the key hints go
    /// there. Empty without a footer.
    pub fn bar_room(&self) -> Rect {
        let Some(footer) = self.find(Part::Footer) else {
            return Rect::default();
        };
        let s = self.scale;
        let (bar, buttons) = footer_geometry(footer.size, s);
        let end = buttons.iter().map(|r| r.x + r.width).fold(0.0, f32::max);
        let gap = 24.0 * s;
        footer.bounds(&Rect {
            x: end + gap,
            y: bar.y,
            width: (bar.width - end - 2.0 * gap).max(0.0),
            height: bar.height,
        })
    }
}

/// Screen B's boxes for a window (ADR-0248), in window pixels at its scale.
struct Classic {
    /// Window pixels per mockup pixel.
    s: f32,
    top: f32,
    margin: f32,
    left_w: f32,
    side_w: f32,
    gap: f32,
}

impl Classic {
    fn new(width: f32, height: f32, theme: &Theme) -> Classic {
        let s = super::board::mockup_scale(width, height, theme);
        let margin = 40.0 * s;
        let gap = 18.0 * s;
        // A window taller than the mockup's shape keeps the cards in the middle; the top bar,
        // when it stays over the screen, keeps its band (ADR-0249).
        let top = margin + ((height - 1080.0 * s) / 2.0).max(0.0) + toolbar_band(height, theme);
        let left_w = (LEFT_WIDTH * s).min(width * 0.36);
        let side_w = ((width - 2.0 * margin - left_w - 2.0 * gap) / 2.0).max(0.0);
        Classic {
            s,
            top,
            margin,
            left_w,
            side_w,
            gap,
        }
    }
}

/// A placement of `part` with its box at `rect` (window pixels, drawn at `s` window
/// pixels per mockup pixel) in a `width` × `height` window at `theme`'s scale.
fn placement_at(
    part: Part,
    rect: Rect,
    s: f32,
    width: f32,
    height: f32,
    theme: &Theme,
) -> Placement {
    let unit = unit(width, height);
    let k = theme.ui_scale.max(1e-3);
    // The part's own pixels are `unit / MOCKUP_PER_UNIT` per mockup pixel; the scale makes
    // them `s`, after the interface scale it is placed at.
    let scale = s * MOCKUP_PER_UNIT / unit / k;
    let units = |px: f32| (px / s / MOCKUP_PER_UNIT * 1000.0).round() / 1000.0;
    Placement {
        part,
        anchor: Anchor::TopLeft,
        origin: Anchor::TopLeft,
        position: [rect.x / unit / k, rect.y / unit / k],
        scale: [scale; 2],
        rotation: 0.0,
        alpha: 1.0,
        visible: true,
        size: match part {
            Part::Footer => [None; 2],
            _ => [Some(units(rect.width)), Some(units(rect.height))],
        },
        card: None,
        grade: Grade::NONE,
    }
}

/// The placements of the built-in layout "SLAM" for a `width` × `height` window: screen
/// B's parts where ADR-0248 puts them, the left column's five on one card.
fn builtin_placements(width: f32, height: f32, theme: &Theme) -> [Placement; 13] {
    let c = Classic::new(width, height, theme);
    let s = c.s;
    let at = |part: Part, x: f32, y: f32, w: f32, h: f32| {
        placement_at(
            part,
            Rect {
                x,
                y,
                width: w,
                height: h,
            },
            s,
            width,
            height,
            theme,
        )
    };
    let x0 = c.margin;
    let mut y = c.top;
    let mut left = |part: Part| {
        let h = part.mockup_size()[1] * s;
        let p = Placement {
            card: Some(false),
            grade: Grade::NONE,
            ..at(part, x0, y, c.left_w, h)
        };
        y += h;
        p
    };
    let beatmap = left(Part::Beatmap);
    let accuracy = left(Part::Accuracy);
    let tiles = left(Part::Tiles);
    let pp = left(Part::Pp);
    let details = left(Part::Details);
    let panel = at(Part::Panel, x0, c.top, c.left_w, left_height() * s);
    let x1 = x0 + c.left_w + c.gap;
    let x2 = x1 + c.side_w + c.gap;
    let column = |x: f32, cards: [Card; 3]| {
        let mut y = c.top;
        cards.map(|card| {
            let h = card_height(card) * s;
            let p = at(Part::Card(card), x, y, c.side_w, h);
            y += h + c.gap;
            p
        })
    };
    let [judgements, timing, hit_error] =
        column(x1, [Card::Judgements, Card::Timing, Card::HitError]);
    let [health, misses, local] = column(x2, [Card::Health, Card::Misses, Card::Local]);
    // The bar stands on the window's bottom whatever its shape.
    let footer = Placement {
        anchor: Anchor::BottomLeft,
        origin: Anchor::BottomLeft,
        position: [0.0; 2],
        ..at(Part::Footer, 0.0, 0.0, width, FOOTER_HEIGHT * s)
    };
    // The ring is drawn after the tiles: its blow sends waves across them (ADR-0297).
    [
        panel, beatmap, tiles, pp, details, accuracy, judgements, timing, hit_error, health,
        misses, local, footer,
    ]
}

/// A new element of `part` at its own size, placed by its middle at the screen's middle:
/// as the editor adds one.
pub fn new_element(part: Part) -> LayoutElement {
    let own = part.mockup_size().map(|m| m / MOCKUP_PER_UNIT);
    let mut p = Placement {
        part,
        anchor: Anchor::Centre,
        origin: Anchor::Centre,
        position: [0.0; 2],
        scale: [1.0; 2],
        rotation: 0.0,
        alpha: 1.0,
        visible: true,
        size: if part.sized() {
            [Some(own[0]), Some(own[1])]
        } else {
            [None; 2]
        },
        card: None,
        grade: Grade::NONE,
    };
    if part == Part::Footer {
        p.anchor = Anchor::BottomCentre;
        p.origin = Anchor::BottomCentre;
        p.size[0] = None;
    }
    let mut e = p.element();
    for v in e.properties.values_mut() {
        if let Some(n) = v
            .as_f64()
            .and_then(|f| serde_json::Number::from_f64((f * 1000.0).round() / 1000.0))
        {
            *v = n.into();
        }
    }
    e
}

/// The `results` section of the built-in layout "SLAM" for a `width` × `height` window
/// (ADR-0301): what a copy of it starts from.
pub fn builtin_section(width: f32, height: f32, theme: &Theme) -> Vec<LayoutElement> {
    builtin_placements(width, height, theme)
        .iter()
        .map(Placement::element)
        .collect()
}

#[cfg(test)]
mod tests;
