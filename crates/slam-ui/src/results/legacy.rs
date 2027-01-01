//! «Как в stable» from lazer's Legacy components (ADR-0303): the stable look of the results
//! screen (ADR-0158, ADR-0161) cut into the components lazer's `LegacySkin` places on its
//! `Results` target. The look still lays every sprite out where stable has it; each
//! component's element then moves, scales, turns and fades its sprites from where the
//! built-in layout puts the component.

use slam_render::sprite::Affine;

use crate::hud_layout::{Anchor, ComponentKind, LayoutElement};
use crate::menu::Rect;

/// lazer's type names of the Legacy components, without the assembly.
pub const BACKGROUND_OVERLAY: &str =
    "osu.Game.Screens.RankingV2.Legacy.LegacyRankingBackgroundOverlay";
pub const RANKING_PANEL: &str = "osu.Game.Screens.RankingV2.Legacy.LegacyRankingPanel";
pub const HEALTH_GRAPH: &str = "osu.Game.Screens.RankingV2.Legacy.LegacyRankingHealthGraph";
pub const RANKING_GRADE: &str = "osu.Game.Screens.RankingV2.Legacy.LegacyRankingGrade";
pub const PERFECT_INDICATOR: &str =
    "osu.Game.Screens.RankingV2.Legacy.LegacyRankingPerfectIndicator";
pub const RETRY_BUTTON: &str = "osu.Game.Screens.RankingV2.Legacy.LegacyRankingRetryButton";
pub const WATCH_REPLAY_BUTTON: &str =
    "osu.Game.Screens.RankingV2.Legacy.LegacyRankingWatchReplayButton";
pub const ONLINE_RANKING_BUTTON: &str =
    "osu.Game.Screens.RankingV2.Legacy.LegacyOnlineRankingButton";
/// Components lazer shares with the HUD.
pub const BOX_ELEMENT: &str = "osu.Game.Skinning.Components.BoxElement";
pub const BEATMAP_TEXT: &str = "osu.Game.Skinning.Components.BeatmapAttributeText";
pub const SCORE_TEXT: &str = "osu.Game.Skinning.Components.ScoreAttributeText";
pub const SPRITE: &str = "osu.Game.Skinning.SkinnableSprite";
pub const MOD_DISPLAY: &str = "osu.Game.Screens.Play.HUD.SkinnableModDisplay";

/// The sprite of the title image, as `LegacySkin` names it.
pub const TITLE_SPRITE: &str = "ranking-title";

/// A component of the stable look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Legacy {
    /// The overlay turning behind the rank letter (ADR-0313).
    Overlay,
    /// The panel with the score, the hit counts, max combo and accuracy.
    Panel,
    /// `ranking-graph` and the health line on it.
    Graph,
    /// The big rank letter.
    Grade,
    /// The mods, right to left.
    Mods,
    /// `ranking-retry`.
    Retry,
    /// `ranking-replay`. Kept, not drawn: lazer hides it while the replay cannot be
    /// watched, and SLAM's results cannot play it yet.
    Replay,
    /// The online ranking button. Kept, not drawn (SLAM has no online ranking).
    Online,
    /// The black bar across the top.
    Bar,
    /// The first beatmap text: artist, title and difficulty.
    Heading,
    /// The second beatmap text: who mapped it.
    By,
    /// Who played and when.
    Played,
    /// `ranking-title`.
    Title,
    /// The full combo banner.
    Perfect,
}

/// Number of [`Legacy`] components.
pub const LEGACY_COUNT: usize = 14;

impl Legacy {
    pub const ALL: [Legacy; LEGACY_COUNT] = [
        Legacy::Overlay,
        Legacy::Panel,
        Legacy::Graph,
        Legacy::Grade,
        Legacy::Mods,
        Legacy::Retry,
        Legacy::Replay,
        Legacy::Online,
        Legacy::Bar,
        Legacy::Heading,
        Legacy::By,
        Legacy::Played,
        Legacy::Title,
        Legacy::Perfect,
    ];

    pub fn index(self) -> usize {
        Legacy::ALL.iter().position(|l| *l == self).unwrap_or(0)
    }

    /// The element's type name.
    pub fn class(self) -> &'static str {
        match self {
            Legacy::Overlay => BACKGROUND_OVERLAY,
            Legacy::Panel => RANKING_PANEL,
            Legacy::Graph => HEALTH_GRAPH,
            Legacy::Grade => RANKING_GRADE,
            Legacy::Mods => MOD_DISPLAY,
            Legacy::Retry => RETRY_BUTTON,
            Legacy::Replay => WATCH_REPLAY_BUTTON,
            Legacy::Online => ONLINE_RANKING_BUTTON,
            Legacy::Bar => BOX_ELEMENT,
            Legacy::Heading | Legacy::By => BEATMAP_TEXT,
            Legacy::Played => SCORE_TEXT,
            Legacy::Title => SPRITE,
            Legacy::Perfect => PERFECT_INDICATOR,
        }
    }

    /// Its element's index in [`builtin_stable_section`].
    pub fn default_index(self) -> usize {
        match self {
            Legacy::Overlay => 0,
            Legacy::Panel => 1,
            Legacy::Graph => 2,
            Legacy::Grade => 3,
            Legacy::Mods => 4,
            Legacy::Retry => 5,
            Legacy::Replay => 6,
            Legacy::Online => 7,
            Legacy::Bar => 8,
            Legacy::Perfect => 9,
            Legacy::Heading => 10,
            Legacy::By => 11,
            Legacy::Played => 12,
            Legacy::Title => 13,
        }
    }

    /// Whether the stable look scrolls it with the panel (the bar and its texts stay).
    pub fn scrolls(self) -> bool {
        !matches!(
            self,
            Legacy::Bar | Legacy::Heading | Legacy::By | Legacy::Played | Legacy::Title
        )
    }
}

/// The element's type name: an unknown component's own, and lazer's mod display for SLAM's
/// (lazer's layouts read into it, ADR-0198).
fn class(e: &LayoutElement) -> Option<&str> {
    match &e.component {
        ComponentKind::Unknown(name) => Some(name.as_str()),
        ComponentKind::ModDisplay => Some(MOD_DISPLAY),
        _ => None,
    }
}

/// Whether `e` is stable's title image (`ranking-title` of the skin), not an image of the
/// player's own.
pub fn is_title(e: &LayoutElement) -> bool {
    class(e) == Some(SPRITE)
        && e.properties
            .get(crate::hud_editor::SPRITE_NAME)
            .and_then(|v| v.as_str())
            == Some(TITLE_SPRITE)
}

/// Whether `e` is one of lazer's own Legacy results components (not the shared ones).
pub fn is_legacy(e: &LayoutElement) -> bool {
    class(e).is_some_and(|c| c.starts_with("osu.Game.Screens.RankingV2.Legacy."))
}

/// Whether `section` is built of the stable look's components: it has one of lazer's own
/// Legacy results components and none of SLAM's or lazer's other parts.
pub fn is_stable_section(section: &[LayoutElement]) -> bool {
    has_legacy(section)
        && !section
            .iter()
            .any(|e| super::parts::Part::of(&e.component).is_some())
}

/// Whether `section` has any of stable's components: alone they make stable's look, beside
/// SLAM's or lazer's parts they are drawn under them, as lazer mixes its components
/// (ADR-0313).
pub fn has_legacy(section: &[LayoutElement]) -> bool {
    section.iter().any(is_legacy)
}

/// The component of each element of `section`, in order; `None` for one the stable look
/// does not draw (the player's own images, a second copy, an unknown component). The two
/// beatmap texts go by their order, as `LegacySkin` finds them; the title image by its
/// sprite.
pub fn components(section: &[LayoutElement]) -> impl Iterator<Item = Option<Legacy>> + '_ {
    let mut seen = [false; LEGACY_COUNT];
    let mut texts = 0;
    section.iter().map(move |e| {
        let c = class(e)?;
        let legacy = match c {
            BEATMAP_TEXT => {
                texts += 1;
                match texts {
                    1 => Legacy::Heading,
                    2 => Legacy::By,
                    _ => return None,
                }
            }
            SPRITE => {
                let name = e
                    .properties
                    .get(crate::hud_editor::SPRITE_NAME)
                    .and_then(|v| v.as_str());
                if name != Some(TITLE_SPRITE) {
                    return None;
                }
                Legacy::Title
            }
            _ => *Legacy::ALL.iter().find(|l| {
                !matches!(l, Legacy::Heading | Legacy::By | Legacy::Title) && l.class() == c
            })?,
        };
        let first = !seen[legacy.index()];
        seen[legacy.index()] = true;
        first.then_some(legacy)
    })
}

/// An element of the built-in layout.
fn element(legacy: Legacy, anchor: Anchor, origin: Anchor, position: [f32; 2]) -> LayoutElement {
    let kind = match legacy {
        Legacy::Mods => ComponentKind::ModDisplay,
        _ => ComponentKind::Unknown(legacy.class().to_owned()),
    };
    let mut e = LayoutElement::new(kind, anchor, position);
    e.origin = origin;
    e
}

/// `LegacySkin`'s `Results` target in SLAM's units (stable's 640×480 ones: lazer's
/// positions less its factor of 1.6), in its drawing order. `modern` is a skin whose
/// `Version` is above 1.
// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Skinning/LegacySkin.cs (GlobalSkinnableContainers.Results)
pub fn builtin_stable_section(modern: bool) -> Vec<LayoutElement> {
    use Anchor::*;
    let v = |old: f32, new: f32| if modern { new } else { old };
    let mut overlay = element(Legacy::Overlay, TopRight, Centre, [-180.0, v(170.0, 200.0)]);
    overlay.alpha = 1.0;
    let panel = element(Legacy::Panel, TopLeft, TopLeft, [0.0, v(46.0, 64.0)]);
    let graph = element(Legacy::Graph, TopLeft, TopLeft, [160.0, v(360.0, 380.0)]);
    let grade = element(Legacy::Grade, TopRight, Centre, [-120.0, v(170.0, 200.0)]);
    let mut mods = element(Legacy::Mods, TopRight, CentreRight, [-20.0, 260.0]);
    mods.scale = [1.5, 1.5];
    let retry = element(Legacy::Retry, TopRight, CentreRight, [0.0, 360.0]);
    let replay = element(Legacy::Replay, TopRight, CentreRight, [0.0, 420.0]);
    let online = element(Legacy::Online, BottomCentre, TopLeft, [-100.0, -26.0]);
    let mut bar = element(Legacy::Bar, TopLeft, TopLeft, [-5.0 / 1.6, -5.0 / 1.6]);
    bar.alpha = 0.8;
    // Its size as lazer writes it: lazer's pixels (ADR-0198).
    bar.properties
        .insert("lazer_width".into(), (9999.0 * 1.6 + 5.0).into());
    bar.properties
        .insert("lazer_height".into(), (60.0 * 1.6 + 5.0).into());
    let perfect = element(Legacy::Perfect, TopLeft, Centre, [v(200.0, 260.0), 430.0]);
    let heading = element(Legacy::Heading, TopLeft, TopLeft, [0.0, 0.0]);
    let by = element(Legacy::By, TopLeft, TopLeft, [1.0, 20.0]);
    let played = element(Legacy::Played, TopLeft, TopLeft, [1.0, 34.0]);
    let mut title = element(Legacy::Title, TopRight, TopRight, [-20.0, 0.0]);
    title.sprite = Some(TITLE_SPRITE.to_owned());
    title.properties.insert(
        crate::hud_editor::SPRITE_NAME.to_owned(),
        TITLE_SPRITE.into(),
    );
    vec![
        overlay, panel, graph, grade, mods, retry, replay, online, bar, perfect, heading, by,
        played, title,
    ]
}

/// Where an element puts its component: from the built-in place of its sprites to its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub map: Affine,
    pub alpha: f32,
    /// The element's own colours (ADR-0313).
    pub grade: slam_render::grade::Grade,
}

impl Placed {
    pub const IDENTITY: Placed = Placed {
        map: Affine::IDENTITY,
        alpha: 1.0,
        grade: slam_render::grade::Grade::NONE,
    };

    /// `rect` mapped, as its bounding box.
    pub fn rect(&self, r: Rect) -> Rect {
        if self.map == Affine::IDENTITY {
            return r;
        }
        let corners = [
            [r.x, r.y],
            [r.x + r.width, r.y],
            [r.x, r.y + r.height],
            [r.x + r.width, r.y + r.height],
        ]
        .map(|p| self.map.apply(p));
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in corners {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        Rect {
            x: lo[0],
            y: lo[1],
            width: hi[0] - lo[0],
            height: hi[1] - lo[1],
        }
    }
}

/// Where each component of a section goes: `None` for one the section does not have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegacyLayout {
    placed: [Option<Placed>; LEGACY_COUNT],
    /// The element of each component, its index in the section.
    elements: [Option<usize>; LEGACY_COUNT],
}

impl LegacyLayout {
    /// The built-in layout: every component where the stable look puts it.
    pub const BUILTIN: LegacyLayout = LegacyLayout {
        placed: [Some(Placed::IDENTITY); LEGACY_COUNT],
        elements: [None; LEGACY_COUNT],
    };

    /// The places of `section`'s components in a `width` × `height` window whose stable
    /// unit is `unit` pixels. `blocks` are the components' boxes where the stable look puts
    /// them; a component without one keeps its sprites where they are, moved by the
    /// difference of the anchors only.
    pub fn new(
        section: &[LayoutElement],
        modern: bool,
        width: f32,
        height: f32,
        unit: f32,
        blocks: &[Option<Rect>; LEGACY_COUNT],
    ) -> LegacyLayout {
        let builtin = builtin_stable_section(modern);
        let mut defaults: [Option<&LayoutElement>; LEGACY_COUNT] = [None; LEGACY_COUNT];
        for (e, legacy) in builtin.iter().zip(components(&builtin)) {
            if let Some(l) = legacy {
                defaults[l.index()] = Some(e);
            }
        }
        let mut layout = LegacyLayout {
            placed: [None; LEGACY_COUNT],
            elements: [None; LEGACY_COUNT],
        };
        for (index, (e, legacy)) in section.iter().zip(components(section)).enumerate() {
            let (Some(l), Some(d)) = (legacy, defaults[legacy.map_or(0, Legacy::index)]) else {
                continue;
            };
            layout.elements[l.index()] = Some(index);
            if !e.visible {
                continue;
            }
            let block = blocks[l.index()].unwrap_or_default();
            layout.placed[l.index()] = Some(Placed {
                map: element_map(e, d, block, width, height, unit),
                alpha: (e.alpha / d.alpha.max(1e-3)).clamp(0.0, 1.0),
                grade: super::grade::grade_of(e),
            });
        }
        layout
    }

    /// Where `legacy` goes; `None` when the section leaves it out or hides it.
    pub fn placed(&self, legacy: Legacy) -> Option<Placed> {
        self.placed[legacy.index()]
    }

    /// The section's element of `legacy`.
    pub fn element(&self, legacy: Legacy) -> Option<usize> {
        self.elements[legacy.index()]
    }
}

/// The point an element sits at in a `width` × `height` window.
fn point(e: &LayoutElement, width: f32, height: f32, unit: f32) -> [f32; 2] {
    let a = e.anchor.fraction();
    [
        a[0] * width + e.position[0] * unit,
        a[1] * height + e.position[1] * unit,
    ]
}

/// From where the built-in element `d` puts a component whose box is `block` to where `e`
/// puts it: `e`'s point moved as far as it is from `d`'s, `e`'s origin of the box onto it,
/// turned and scaled by `e` against `d`.
fn element_map(
    e: &LayoutElement,
    d: &LayoutElement,
    block: Rect,
    width: f32,
    height: f32,
    unit: f32,
) -> Affine {
    let at = |o: Anchor| {
        let f = o.fraction();
        [block.x + f[0] * block.width, block.y + f[1] * block.height]
    };
    let (pe, pd) = (point(e, width, height, unit), point(d, width, height, unit));
    let (od, oe) = (at(d.origin), at(e.origin));
    let to = [od[0] + pe[0] - pd[0], od[1] + pe[1] - pd[1]];
    let rotation = (e.rotation - d.rotation).to_radians();
    let scale = [
        e.scale[0] / d.scale[0].max(1e-3),
        e.scale[1] / d.scale[1].max(1e-3),
    ];
    let (sin, cos) = rotation.sin_cos();
    let (a, b, c, dd) = (
        cos * scale[0],
        sin * scale[0],
        -sin * scale[1],
        cos * scale[1],
    );
    Affine {
        a,
        b,
        c,
        d: dd,
        tx: to[0] - (a * oe[0] + c * oe[1]),
        ty: to[1] - (b * oe[0] + dd * oe[1]),
    }
}

/// The component a sprite of the stable look belongs to.
pub fn of_part(part: super::stable::Part) -> Legacy {
    use super::stable::Part;
    match part {
        Part::Panel
        | Part::MaxComboLabel
        | Part::AccuracyLabel
        | Part::Hit(_)
        | Part::Score(_)
        | Part::Combo(_) => Legacy::Panel,
        Part::Title => Legacy::Title,
        Part::Overlay => Legacy::Overlay,
        Part::Grade => Legacy::Grade,
        Part::Perfect => Legacy::Perfect,
        Part::Mod(_) => Legacy::Mods,
    }
}

/// The boxes of the components, grown one rectangle at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blocks(pub [Option<Rect>; LEGACY_COUNT]);

impl Blocks {
    pub fn add(&mut self, legacy: Legacy, r: Rect) {
        let slot = &mut self.0[legacy.index()];
        *slot = Some(match *slot {
            None => r,
            Some(b) => {
                let (x, y) = (b.x.min(r.x), b.y.min(r.y));
                Rect {
                    x,
                    y,
                    width: (b.x + b.width).max(r.x + r.width) - x,
                    height: (b.y + b.height).max(r.y + r.height) - y,
                }
            }
        });
    }
}

/// Where the stable look puts the player's own `image` of `size` pixels in a `width` ×
/// `height` window: its box in window pixels (an image pixel is a pixel of a 1080 pixels
/// high screen, as on SLAM's screen, ADR-0302) and the map from it to the window. Its
/// position is in stable's units.
pub fn image_place(
    image: &super::images::PlacedImage,
    size: [f32; 2],
    width: f32,
    height: f32,
) -> ([f32; 2], Affine) {
    let unit = super::stable::Metrics::new(width, height).ui(1.0);
    let own = super::images::PlacedImage::own_size(size, height / 1080.0);
    (own, image.map(width, height, unit, own, 1.0))
}

/// stable's sprites at their usual sizes: what the editor measures the components by when
/// it has no skin's images (the update side knows only the buttons' and the title's).
pub fn nominal_skin(art: &super::stable::StableArt, modern: bool) -> super::stable::StableSkin {
    use super::stable::{StableImages, StableSkin, StableSprite};
    let sprite = |size: [f32; 2]| {
        Some(StableSprite {
            texture: slam_render::textures::TextureId(0),
            uv: slam_render::atlas::UvRect::FULL,
            size,
            density: 1.0,
        })
    };
    let of = |a: Option<super::stable::ArtSize>| {
        a.map(|a| StableSprite {
            texture: slam_render::textures::TextureId(0),
            uv: slam_render::atlas::UvRect::FULL,
            size: a.size,
            density: a.density,
        })
    };
    let mut images: StableImages<Option<StableSprite>> = StableImages {
        panel: sprite([622.0, 505.0]),
        title: of(art.title),
        max_combo: sprite([162.0, 50.0]),
        accuracy: sprite([192.0, 58.0]),
        perfect: sprite([478.0, 150.0]),
        back: of(art.back),
        retry: of(art.retry),
        graph: sprite([296.0, 126.0]),
        ..StableImages::default()
    };
    images.grades = std::array::from_fn(|_| sprite([369.0, 422.0]));
    images.hits = std::array::from_fn(|_| sprite([128.0, 128.0]));
    images.score_font = std::array::from_fn(|_| sprite([40.0, 52.0]));
    images.combo_font = images.score_font;
    images.mods = std::array::from_fn(|_| sprite([68.0, 66.0]));
    StableSkin {
        modern,
        score_overlap: 0.0,
        combo_overlap: 0.0,
        images,
    }
}

/// The boxes of the components of the stable look in a `width` × `height` window, measured
/// on `skin`'s sprites and the sample `data`. The header's texts get boxes from their
/// lines: the heading three fifths of the window wide, the others a third.
pub fn blocks(
    skin: &super::stable::StableSkin,
    data: &super::ResultsData,
    width: f32,
    height: f32,
) -> Blocks {
    use super::stable::{self, HeaderKind, Item, Metrics};
    let unit = Metrics::new(width, height).ui(1.0);
    let mut blocks = Blocks::default();
    let info = stable::lay_out(
        skin,
        data,
        width,
        height,
        stable::header_min_height(unit),
        |item| match item {
            Item::Bar { height } => blocks.add(
                Legacy::Bar,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width,
                    height,
                },
            ),
            Item::Sprite {
                part, centre, size, ..
            } => blocks.add(
                of_part(part),
                Rect {
                    x: centre[0] - size[0] / 2.0,
                    y: centre[1] - size[1] / 2.0,
                    width: size[0],
                    height: size[1],
                },
            ),
        },
    );
    let geometry = stable::geometry(width, height, &skin.art());
    let f = geometry.screen_scale;
    if let Some(graph) = &skin.images.graph {
        blocks.add(
            Legacy::Graph,
            Rect {
                x: stable::GRAPH_AT[0] * f,
                y: stable::GRAPH_AT[1] * f,
                width: graph.size[0] / graph.density * f,
                height: graph.size[1] / graph.density * f,
            },
        );
    }
    blocks.add(Legacy::Retry, geometry.retry);
    let (lines, count) =
        stable::header_lines(unit, info.bar_height, !data.extra.beatmap_by.is_empty());
    let em = stable::header_em(unit);
    for line in &lines[..count] {
        let (legacy, share) = match line.kind {
            HeaderKind::Title => (Legacy::Heading, 0.6),
            HeaderKind::By => (Legacy::By, 1.0 / 3.0),
            HeaderKind::Played => (Legacy::Played, 1.0 / 3.0),
        };
        blocks.add(
            legacy,
            Rect {
                x: line.x,
                y: line.y,
                width: width * share,
                height: em * line.scale * 1.2,
            },
        );
    }
    blocks
}

/// What the editor shows of each component of `section` in a `width` × `height` canvas:
/// its element, its box before the element's own scale and turn, and where the element's
/// origin lands.
pub fn drawn(
    section: &[LayoutElement],
    blocks: &Blocks,
    modern: bool,
    width: f32,
    height: f32,
) -> Vec<(usize, [f32; 2], [f32; 2])> {
    let unit = super::stable::Metrics::new(width, height).ui(1.0);
    let layout = LegacyLayout::new(section, modern, width, height, unit, &blocks.0);
    Legacy::ALL
        .iter()
        .filter_map(|&l| {
            let index = layout.element(l)?;
            let placed = layout.placed(l)?;
            let block = blocks.0[l.index()]?;
            let e = &section[index];
            let d = builtin_stable_section(modern)
                .into_iter()
                .zip(0..)
                .find(|(_, i)| *i == l.default_index())
                .map(|(d, _)| d)?;
            let size = [
                block.width / d.scale[0].max(1e-3),
                block.height / d.scale[1].max(1e-3),
            ];
            let o = e.origin.fraction();
            let origin = placed
                .map
                .apply([block.x + o[0] * block.width, block.y + o[1] * block.height]);
            Some((index, size, origin))
        })
        .collect()
}

#[cfg(test)]
mod tests;
