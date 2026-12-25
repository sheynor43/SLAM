//! The play's textures: which files of the skins they are, asked for once and looked up as
//! they come in.

use super::*;

/// Skin textures of a play, by element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Element {
    Circle,
    Overlay,
    Approach,
    /// `sliderstartcircle` and its overlay; requested only when the skin has it.
    HeadCircle,
    HeadOverlay,
    /// `sliderendcircle` and its overlay; requested only when the skin has it.
    TailCircle,
    TailOverlay,
    /// `sliderscorepoint`.
    ScorePoint,
    /// `reversearrow`.
    ReverseArrow,
    /// `sliderb-nd` and `sliderb-spec` of the skin that provides the ball.
    BallNd,
    BallSpec,
    /// `cursor`, `cursormiddle` of the skin with `cursor`, `cursortrail` of the skin with it.
    Cursor,
    CursorMiddle,
    CursorTrail,
    /// `cursor-smoke` and `cursor-ripple` of the first skin with them (ADR-0159).
    CursorSmoke,
    CursorRipple,
    /// `star2`, the first skin with it (`OsuLegacySkinTransformer`, `CursorParticles`).
    Star2,
    Digit(u8),
    /// A legacy spinner texture.
    Spinner(SpinnerPart),
}

/// The textures of legacy spinners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpinnerPart {
    Background,
    Circle,
    Metre,
    Glow,
    Bottom,
    Top,
    Middle2,
    Middle,
    Approach,
    Spin,
    Clear,
    Rpm,
}

impl SpinnerPart {
    pub(super) fn name(self) -> &'static str {
        match self {
            SpinnerPart::Background => "spinner-background",
            SpinnerPart::Circle => "spinner-circle",
            SpinnerPart::Metre => "spinner-metre",
            SpinnerPart::Glow => "spinner-glow",
            SpinnerPart::Bottom => "spinner-bottom",
            SpinnerPart::Top => "spinner-top",
            SpinnerPart::Middle2 => "spinner-middle2",
            SpinnerPart::Middle => "spinner-middle",
            SpinnerPart::Approach => "spinner-approachcircle",
            SpinnerPart::Spin => "spinner-spin",
            SpinnerPart::Clear => "spinner-clear",
            SpinnerPart::Rpm => "spinner-rpm",
        }
    }

    pub(super) fn slot(self, textures: &mut SpinnerTextures) -> &mut Option<SkinSprite> {
        match self {
            SpinnerPart::Background => &mut textures.background,
            SpinnerPart::Circle => &mut textures.circle,
            SpinnerPart::Metre => &mut textures.metre,
            SpinnerPart::Glow => &mut textures.glow,
            SpinnerPart::Bottom => &mut textures.bottom,
            SpinnerPart::Top => &mut textures.top,
            SpinnerPart::Middle2 => &mut textures.middle2,
            SpinnerPart::Middle => &mut textures.middle,
            SpinnerPart::Approach => &mut textures.approach,
            SpinnerPart::Spin => &mut textures.spin,
            SpinnerPart::Clear => &mut textures.clear,
            SpinnerPart::Rpm => &mut textures.rpm,
        }
    }
}

const ELEMENTS: [Element; 39] = [
    Element::Circle,
    Element::Overlay,
    Element::Approach,
    Element::HeadCircle,
    Element::HeadOverlay,
    Element::TailCircle,
    Element::TailOverlay,
    Element::ScorePoint,
    Element::ReverseArrow,
    Element::BallNd,
    Element::BallSpec,
    Element::Cursor,
    Element::CursorMiddle,
    Element::CursorTrail,
    Element::CursorSmoke,
    Element::CursorRipple,
    Element::Star2,
    Element::Digit(0),
    Element::Digit(1),
    Element::Digit(2),
    Element::Digit(3),
    Element::Digit(4),
    Element::Digit(5),
    Element::Digit(6),
    Element::Digit(7),
    Element::Digit(8),
    Element::Digit(9),
    Element::Spinner(SpinnerPart::Background),
    Element::Spinner(SpinnerPart::Circle),
    Element::Spinner(SpinnerPart::Metre),
    Element::Spinner(SpinnerPart::Glow),
    Element::Spinner(SpinnerPart::Bottom),
    Element::Spinner(SpinnerPart::Top),
    Element::Spinner(SpinnerPart::Middle2),
    Element::Spinner(SpinnerPart::Middle),
    Element::Spinner(SpinnerPart::Approach),
    Element::Spinner(SpinnerPart::Spin),
    Element::Spinner(SpinnerPart::Clear),
    Element::Spinner(SpinnerPart::Rpm),
];

/// A requested skin texture with the pixel density of its file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Requested {
    pub(super) handle: TextureHandle,
    pub(super) scale: f32,
}

/// Why skin textures could not be requested.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("{path}: {source}")]
    Read {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("texture request rejected: {0}")]
    Rejected(#[from] slam_render::upload::Rejected),
    #[error("white texture request rejected: {0}")]
    PixelsRejected(#[from] slam_render::upload::Rejected<Image>),
}

/// The skin image check of a play (ADR-0110): an image decodes when it reads and decodes
/// within `limits`, the texture loader's ([`TextureLoaderConfig::image_limits`]). A file that
/// fails is logged here, once, and skin lookups then treat it as missing.
///
/// [`TextureLoaderConfig::image_limits`]: slam_render::upload::TextureLoaderConfig::image_limits
pub fn skin_image_check(limits: ImageLimits) -> ImageCheck {
    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Textures/TextureLoaderStore.cs
    ImageCheck::new(move |path| {
        let decoded = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| decode_image(&bytes, limits).map_err(|e| e.to_string()));
        decoded
            .inspect_err(|e| {
                tracing::warn!(path = %path.display(), "skin image treated as missing: {e}");
            })
            .is_ok()
    })
}

/// The display size of the image `file` (pixels over its density), read off the disk;
/// `None` when it does not decode within the texture loader's `limits`.
pub(super) fn image_size(file: &TextureFile, limits: ImageLimits) -> Option<[f32; 2]> {
    let bytes = std::fs::read(&file.path).ok()?;
    let image = decode_image(&bytes, limits).ok()?;
    Some([
        image.size.width as f32 / file.scale,
        image.size.height as f32 / file.scale,
    ])
}

/// Reads `file` and queues it for upload into the atlas.
pub(super) fn request_file(
    requests: &mut TextureRequests,
    file: &TextureFile,
) -> Result<Requested, RequestError> {
    request_file_as(requests, file, TextureKind::Atlas)
}

/// Reads `file` and queues it for upload as `kind`.
fn request_file_as(
    requests: &mut TextureRequests,
    file: &TextureFile,
    kind: TextureKind,
) -> Result<Requested, RequestError> {
    let bytes = std::fs::read(&file.path).map_err(|source| RequestError::Read {
        path: file.path.clone(),
        source,
    })?;
    let handle = requests.load(bytes, kind)?;
    Ok(Requested {
        handle,
        scale: file.scale,
    })
}

/// Side of the white image the HUD's rectangles tint: the atlas border keeps its edge
/// texels white, a few pixels keep filtering inside.
const WHITE_SIDE: u32 = 4;

/// The skin textures of a play: requested once, looked up every frame.
#[derive(Debug, Clone)]
pub struct PlayTextures {
    requested: [Option<Requested>; ELEMENTS.len()],
    white: TextureHandle,
    /// The hit error meters' disc, gradient and triangle.
    disc: TextureHandle,
    /// Flashlight's mask (ADR-0300).
    flashlight: TextureHandle,
    gradient: TextureHandle,
    triangle: TextureHandle,
    outline: TextureHandle,
    /// Whether slider heads use `sliderstartcircle` rather than the hit circle's textures.
    head_prefix: bool,
    /// Whether slider tails use `sliderendcircle` rather than the hit circle's textures.
    tail_prefix: bool,
    /// The frames of the slider ball.
    ball: Vec<Requested>,
    /// The frames of the follow circle and their length.
    follow: Vec<Requested>,
    follow_frame_length: f64,
    /// The frames of the follow points and their length.
    follow_points: Vec<Requested>,
    follow_point_frame_length: f64,
    combo_bursts: Vec<Requested>,
    combo_burst_shuffle: bool,
    cursor: CursorSkinConfig,
    /// The judgement popups' frames and particles, by `judgements::slot`.
    judgements: [RequestedPiece; PIECE_SLOTS],
    lighting: Option<Requested>,
    /// The score and combo fonts and the health bar.
    hud: HudRequests,
    /// The song progress's ring.
    ring: TextureHandle,
    /// The stable pause and fail menus' images, in [`PAUSE_IMAGES`] order (ADR-0122).
    pause: [Option<Requested>; PAUSE_IMAGES.len()],
    /// The display sizes of stable's three pause buttons, read when requested: the update
    /// side lays them out without the uploads.
    pause_sizes: [Option<[f32; 2]>; 3],
    /// The service elements' images, in [`SERVICE_IMAGES`] order (ADR-0140).
    service: [Option<Requested>; SERVICE_IMAGES.len()],
}

/// The skin images of the service elements (ADR-0140): the countdown's steps, the warning
/// arrow, the section pass and fail.
pub const SERVICE_IMAGES: [&str; COUNTDOWN_STEPS + 3] = [
    COUNTDOWN_IMAGES[0],
    COUNTDOWN_IMAGES[1],
    COUNTDOWN_IMAGES[2],
    COUNTDOWN_IMAGES[3],
    COUNTDOWN_IMAGES[4],
    "play-warningarrow",
    "section-pass",
    "section-fail",
];

/// The skin images of stable's pause and fail menus (ADR-0122): the backgrounds, then the
/// buttons in the order the pause menu shows them.
// Ported from McOsu db2add2: src/App/Osu/OsuSkin.cpp (load)
pub const PAUSE_IMAGES: [&str; 5] = [
    "pause-overlay",
    "fail-background",
    "pause-continue",
    "pause-retry",
    "pause-back",
];

/// The requested textures of one result's popup.
#[derive(Debug, Clone, Default)]
struct RequestedPiece {
    kind: PieceKind,
    frames: Vec<Requested>,
    frame_length: f64,
    particle: Option<Requested>,
}

/// Whether a circle piece looked up with `prefix` (`sliderstartcircle`, `sliderendcircle`) uses
/// it: when the skin that provides `hitcircle` has it, otherwise the piece falls back to
/// `hitcircle`, overlay included.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyMainCirclePiece.cs (load)
fn uses_prefix(skins: SkinView<'_>, prefix: &str) -> bool {
    match skins.find_provider(|s| s.texture("hitcircle").is_some()) {
        Some(provider) => skins.skin(provider).texture(prefix).is_some(),
        None => skins.texture(prefix).is_some(),
    }
}

impl PlayTextures {
    /// Reads the textures of hit circles, slider heads, tails, ticks, reverse arrows, balls and
    /// follow circles, follow points, legacy spinners and the cursor from `skins` and queues them for upload
    /// with a white image for the HUD. Missing ones are not drawn. Does file I/O: call it off the hot paths.
    /// `layers` are the HUD layout's own sprite folders (ADR-0196).
    pub fn request(
        skins: &SkinChain,
        layers: &HudLayers,
        requests: &mut TextureRequests,
        limits: ImageLimits,
    ) -> Result<PlayTextures, RequestError> {
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkinExtensions.cs (GetFontPrefix)
        // Each element is looked up in its own view of the chain: a skin profile may take it
        // from another skin (ADR-0192).
        let numbers = skins.element("combo-numbers");
        let prefix = numbers
            .config(|s| s.setting("HitCirclePrefix").map(str::to_owned))
            .map_or_else(|| "default".to_owned(), |f| f.value);
        let heads = skins.element("slider-start-circle");
        let tails = skins.element("slider-end-circle");
        let head_prefix = uses_prefix(heads, "sliderstartcircle");
        let tail_prefix = uses_prefix(tails, "sliderendcircle");
        let ball_view = skins.element("slider-ball");
        let ball_skin = BallStyle::provider(skins).map(|p| ball_view.skin(p));
        let cursor_sources = CursorSources::new(skins);
        let cursor_view = skins.element("cursor");
        let trail_view = skins.element("cursor-trail");
        let mut requested = [None; ELEMENTS.len()];
        for (slot, element) in requested.iter_mut().zip(ELEMENTS) {
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderBall.cs (load)
            let ball_layer = match element {
                Element::BallNd => Some("sliderb-nd"),
                Element::BallSpec => Some("sliderb-spec"),
                _ => None,
            };
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyCursor.cs (load)
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyCursorTrail.cs (load)
            let cursor_piece = match element {
                Element::Cursor => {
                    Some((cursor_sources.cursor.map(|s| cursor_view.skin(s)), "cursor"))
                }
                Element::CursorMiddle => Some((
                    cursor_sources.cursor.map(|s| cursor_view.skin(s)),
                    "cursormiddle",
                )),
                Element::CursorTrail => Some((
                    cursor_sources.trail.map(|s| trail_view.skin(s)),
                    "cursortrail",
                )),
                _ => None,
            };
            let layer = ball_layer.map(|name| (ball_skin, name)).or(cursor_piece);
            if let Some((skin, name)) = layer {
                if let Some(file) = skin.and_then(|skin| skin.texture(name)) {
                    *slot = Some(request_file(requests, &file)?);
                }
                continue;
            }
            let name = match element {
                Element::Circle => "hitcircle".to_owned(),
                Element::Overlay => "hitcircleoverlay".to_owned(),
                Element::Approach => "approachcircle".to_owned(),
                Element::HeadCircle if head_prefix => "sliderstartcircle".to_owned(),
                Element::HeadOverlay if head_prefix => "sliderstartcircleoverlay".to_owned(),
                Element::TailCircle if tail_prefix => "sliderendcircle".to_owned(),
                Element::TailOverlay if tail_prefix => "sliderendcircleoverlay".to_owned(),
                Element::HeadCircle
                | Element::HeadOverlay
                | Element::TailCircle
                | Element::TailOverlay => continue,
                Element::ScorePoint => "sliderscorepoint".to_owned(),
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (CursorSmoke, CursorRipple)
                Element::CursorSmoke => "cursor-smoke".to_owned(),
                Element::CursorRipple => "cursor-ripple".to_owned(),
                Element::Star2 => "star2".to_owned(),
                Element::ReverseArrow => "reversearrow".to_owned(),
                Element::BallNd
                | Element::BallSpec
                | Element::Cursor
                | Element::CursorMiddle
                | Element::CursorTrail => continue,
                Element::Digit(d) => format!("{prefix}-{d}"),
                Element::Spinner(part) => part.name().to_owned(),
            };
            // Digits are looked up in their element's view; other names find their element in
            // the registry (`SkinChain::texture`).
            let found = match element {
                Element::Digit(_) => numbers.texture(&name),
                _ => skins.texture(&name),
            };
            let Some(found) = found else {
                continue;
            };
            *slot = Some(request_file(requests, &found.value)?);
        }
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderBall.cs (load)
        let ball_options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: false,
            separator: "",
        };
        let ball_frames = ball_skin
            .and_then(|skin| skin.animation("sliderb", ball_options))
            .map_or_else(Vec::new, |a| a.frames);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (SliderFollowCircle)
        let follow_options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: true,
            separator: "-",
        };
        let follow_animation = skins.animation("sliderfollowcircle", follow_options);
        let follow_frame_length = follow_animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.value.frame_length_ms);
        let follow_frames = follow_animation.map_or_else(Vec::new, |a| a.value.frames);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (FollowPoint)
        let follow_point_animation = skins.animation("followpoint", follow_options);
        let follow_point_frame_length = follow_point_animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.value.frame_length_ms);
        let follow_point_frames = follow_point_animation.map_or_else(Vec::new, |a| a.value.frames);
        let request_frames = |requests: &mut TextureRequests, frames: &[TextureFile]| {
            frames
                .iter()
                .take(MAX_ANIMATION_FRAMES)
                .map(|f| request_file(requests, f))
                .collect::<Result<Vec<_>, _>>()
        };
        let ball = request_frames(requests, &ball_frames)?;
        let follow = request_frames(requests, &follow_frames)?;
        let follow_points = request_frames(requests, &follow_point_frames)?;
        let mut judgements: [RequestedPiece; PIECE_SLOTS] = Default::default();
        let mut frame_count = 0;
        for (slot, source) in judgements.iter_mut().zip(piece_sources(skins)) {
            // The pieces share the frame budget; one past it is not drawn.
            let frames = source.frames.len().min(MAX_ANIMATION_FRAMES);
            if frame_count + frames > MAX_JUDGEMENT_FRAMES {
                tracing::warn!(
                    frames,
                    "judgement animation over the frame budget, not drawn"
                );
                continue;
            }
            frame_count += frames;
            *slot = RequestedPiece {
                kind: source.kind,
                frames: request_frames(requests, &source.frames)?,
                frame_length: source.frame_length,
                particle: source
                    .particle
                    .map(|p| request_file(requests, &p))
                    .transpose()?,
            };
        }
        let lighting = skins
            .texture("lighting")
            .map(|f| request_file(requests, &f.value))
            .transpose()?;
        let side = WHITE_SIDE as usize;
        let white = requests.load_pixels(
            Image {
                size: Extent {
                    width: WHITE_SIDE,
                    height: WHITE_SIDE,
                },
                pixels: vec![u8::MAX; side * side * 4],
            },
            TextureKind::Atlas,
        )?;
        let disc = requests.load_pixels(disc_image(), TextureKind::Atlas)?;
        let flashlight =
            requests.load_pixels(crate::mod_cover::flashlight_image(), TextureKind::Atlas)?;
        let gradient = requests.load_pixels(gradient_image(), TextureKind::Atlas)?;
        let triangle = requests.load_pixels(triangle_image(), TextureKind::Atlas)?;
        let outline = requests.load_pixels(outline_image(), TextureKind::Atlas)?;
        let ring = requests.load_pixels(ring_image(), TextureKind::Atlas)?;
        let hud = HudRequests::request(skins, layers, requests, limits)?;
        let mut pause = [None; PAUSE_IMAGES.len()];
        let mut pause_sizes = [None; 3];
        for (index, (slot, name)) in pause.iter_mut().zip(PAUSE_IMAGES).enumerate() {
            if let Some(found) = skins.texture(name) {
                if let Some(size) = index.checked_sub(2).and_then(|i| pause_sizes.get_mut(i)) {
                    *size = image_size(&found.value, limits);
                }
                // The backgrounds fill the screen: too large for the atlas.
                let kind = if name.ends_with("overlay") || name.ends_with("background") {
                    TextureKind::Standalone
                } else {
                    TextureKind::Atlas
                };
                *slot = Some(request_file_as(requests, &found.value, kind)?);
            }
        }
        let mut service = [None; SERVICE_IMAGES.len()];
        for (slot, name) in service.iter_mut().zip(SERVICE_IMAGES) {
            if let Some(found) = skins.texture(name) {
                // The countdown and the sections can be large: kept out of the atlas.
                let kind = if name == "play-warningarrow" {
                    TextureKind::Atlas
                } else {
                    TextureKind::Standalone
                };
                *slot = Some(request_file_as(requests, &found.value, kind)?);
            }
        }
        let burst_skin = skins.element("combo-burst");
        // The numbered images are alternatives: their animation framerate is irrelevant.
        let mut combo_bursts = Vec::new();
        if let Some(found) = burst_skin.animation(
            "comboburst",
            AnimationOptions {
                animatable: true,
                ..AnimationOptions::default()
            },
        ) {
            for file in found.value.frames.iter().take(MAX_ANIMATION_FRAMES) {
                combo_bursts.push(request_file_as(requests, file, TextureKind::Standalone)?);
            }
        }
        let combo_burst_shuffle = burst_skin
            .config(|skin| skin.setting_bool("ComboBurstRandom"))
            .is_some_and(|found| found.value);
        Ok(PlayTextures {
            requested,
            white,
            disc,
            flashlight,
            gradient,
            triangle,
            outline,
            head_prefix,
            tail_prefix,
            ball,
            follow,
            follow_frame_length,
            follow_points,
            follow_point_frame_length,
            combo_bursts,
            combo_burst_shuffle,
            cursor: CursorSkinConfig::new(skins),
            judgements,
            lighting,
            hud,
            ring,
            pause,
            pause_sizes,
            service,
        })
    }

    /// The display size of a `play-skip` frame, if the skins have one (ADR-0141).
    pub fn skip_size(&self) -> Option<[f32; 2]> {
        self.hud.skip_size
    }

    /// The display sizes of stable's three pause buttons when the skins have them all:
    /// without them stable's pause menu shows SLAM's (ADR-0122).
    pub fn stable_pause_sizes(&self) -> Option<[[f32; 2]; 3]> {
        let [a, b, c] = self.pause_sizes;
        Some([a?, b?, c?])
    }

    /// The textures uploaded by this frame; pending and failed ones are `None`.
    pub fn resolve(&self, uploads: &TextureUploads) -> FrameTextures {
        let mut frame = FrameTextures::default();
        frame.cursor.config = self.cursor;
        if let TextureState::Ready(region) = uploads.get(self.white) {
            frame.white = Some(region);
        }
        if let TextureState::Ready(disc) = uploads.get(self.disc) {
            frame.disc = Some(disc);
        }
        if let TextureState::Ready(mask) = uploads.get(self.flashlight) {
            frame.flashlight = Some(mask);
        }
        if let (
            Some(white),
            TextureState::Ready(disc),
            TextureState::Ready(gradient),
            TextureState::Ready(triangle),
            TextureState::Ready(outline),
        ) = (
            frame.white,
            uploads.get(self.disc),
            uploads.get(self.gradient),
            uploads.get(self.triangle),
            uploads.get(self.outline),
        ) {
            frame.meter = Some(MeterTextures {
                white,
                disc,
                gradient,
                triangle,
                outline,
            });
        }
        for (requested, element) in self.requested.iter().zip(ELEMENTS) {
            let Some(r) = requested else { continue };
            let TextureState::Ready(region) = uploads.get(r.handle) else {
                continue;
            };
            match element {
                Element::Circle => frame.circles.circle = Some(SkinSprite::circle(region, r.scale)),
                Element::Overlay => {
                    frame.circles.overlay = Some(SkinSprite::circle(region, r.scale))
                }
                Element::Approach => {
                    let sprite = SkinSprite::circle(region, r.scale);
                    let clear = uploads.clear_radius(r.handle);
                    frame.circles.approach_hole = sprite.hole(clear, r.scale);
                    frame.circles.approach = Some(sprite);
                }
                Element::HeadCircle => {
                    frame.sliders.head.circle = Some(SkinSprite::circle(region, r.scale))
                }
                Element::HeadOverlay => {
                    frame.sliders.head.overlay = Some(SkinSprite::circle(region, r.scale))
                }
                Element::TailCircle => {
                    frame.sliders.tail.circle = Some(SkinSprite::circle(region, r.scale))
                }
                Element::TailOverlay => {
                    frame.sliders.tail.overlay = Some(SkinSprite::circle(region, r.scale))
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs (SliderScorePoint)
                Element::ScorePoint => {
                    frame.sliders.tick = Some(SkinSprite::new(region, r.scale, OBJECT_SIZE))
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyReverseArrow.cs (load)
                Element::ReverseArrow => {
                    frame.sliders.arrow = Some(SkinSprite::new(region, r.scale, OBJECT_SIZE * 2.0))
                }
                Element::BallNd => {
                    frame.sliders.ball_nd = Some(SkinSprite::new(
                        region,
                        r.scale,
                        MAX_FOLLOW_CIRCLE_AREA_SIZE,
                    ))
                }
                Element::BallSpec => {
                    frame.sliders.ball_spec = Some(SkinSprite::new(
                        region,
                        r.scale,
                        MAX_FOLLOW_CIRCLE_AREA_SIZE,
                    ))
                }
                Element::Cursor => {
                    frame.cursor.cursor = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorMiddle => {
                    frame.cursor.middle = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorTrail => {
                    frame.cursor.trail = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorSmoke => {
                    frame.cursor.smoke = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::CursorRipple => {
                    frame.cursor.ripple = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::Star2 => {
                    frame.cursor.star = Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
                Element::Digit(d) => {
                    frame.circles.digits[usize::from(d)] = Some(SkinSprite::digit(region, r.scale))
                }
                // Legacy spinner sprites are not cropped.
                Element::Spinner(part) => {
                    *part.slot(&mut frame.spinners) =
                        Some(SkinSprite::new(region, r.scale, f32::MAX))
                }
            }
        }
        // An animation is drawn once all its frames are uploaded.
        let animation = |frames: &[Requested], frame_length, max_size| {
            let sprites = frames.iter().map(|r| match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::within(region, r.scale, max_size)),
                _ => None,
            });
            if sprites.clone().all(|s| s.is_some()) {
                AnimationSprites::new(sprites.flatten(), frame_length)
            } else {
                AnimationSprites::default()
            }
        };
        // The ball's frame length depends on the slider: see `BallPose::frame_length`.
        let follow_area = Vec2::new(MAX_FOLLOW_CIRCLE_AREA_SIZE, MAX_FOLLOW_CIRCLE_AREA_SIZE);
        frame.sliders.ball = animation(&self.ball, SIXTY_FRAME_TIME, follow_area);
        frame.sliders.follow = animation(&self.follow, self.follow_frame_length, follow_area);
        frame.follow_points = animation(
            &self.follow_points,
            self.follow_point_frame_length,
            MAX_FOLLOW_POINT_SIZE,
        );
        frame.combo_bursts = ComboBurstTextures::new(
            self.combo_bursts
                .iter()
                .map(|r| match uploads.get(r.handle) {
                    TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                    _ => None,
                }),
            self.combo_burst_shuffle,
        );
        if !self.head_prefix {
            frame.sliders.head = PieceTextures::from(&frame.circles);
        }
        if !self.tail_prefix {
            frame.sliders.tail = PieceTextures::from(&frame.circles);
        }
        self.resolve_judgements(uploads, &mut frame.judgements);
        frame.hud = self.hud.resolve(uploads);
        frame.hud.disc = frame.disc;
        if let TextureState::Ready(ring) = uploads.get(self.ring) {
            frame.hud.ring = Some(ring);
        }
        for (sprite, requested) in frame.pause.images.iter_mut().zip(&self.pause) {
            *sprite = requested.and_then(|r| match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                _ => None,
            });
        }
        let service = self.service.map(|requested| {
            requested.and_then(|r| match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                _ => None,
            })
        });
        let [ready, three, two, one, go, arrow, pass, fail] = service;
        frame.service = ServiceTextures {
            countdown: [ready, three, two, one, go],
            warning_arrow: arrow,
            section_pass: pass,
            section_fail: fail,
        };
        // The spinners' counters are in the score font too.
        frame.spinners.score_digits = frame.hud.score.digits;
        frame
    }

    /// The popup textures uploaded by this frame: a piece is drawn once all its textures are.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkinExtensions.cs (GetAnimation)
    fn resolve_judgements(&self, uploads: &TextureUploads, textures: &mut JudgementTextures) {
        // Neither popups nor the lighting are cropped (no `maxSize`).
        let sprite = |r: &Requested| match uploads.get(r.handle) {
            TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
            _ => None,
        };
        textures.lighting = self.lighting.as_ref().and_then(sprite);
        let mut next = 0;
        for (piece, out) in self.judgements.iter().zip(&mut textures.pieces) {
            let start = next;
            let mut ready = true;
            for r in &piece.frames {
                textures.frames[next] = sprite(r);
                ready &= textures.frames[next].is_some();
                next += 1;
            }
            let particle = piece.particle.as_ref().map(sprite);
            ready &= particle.is_none_or(|p| p.is_some());
            if ready && !piece.frames.is_empty() {
                *out = PieceSprites {
                    kind: piece.kind,
                    // The request kept the frames within `MAX_JUDGEMENT_FRAMES`.
                    frames: (start as u16, piece.frames.len() as u16),
                    frame_length: piece.frame_length,
                    particle: particle.flatten(),
                };
            }
        }
    }

    /// Requests whose file was found in the skins, animation frames included.
    pub fn found(&self) -> usize {
        let judgements: usize = self
            .judgements
            .iter()
            .map(|p| p.frames.len() + usize::from(p.particle.is_some()))
            .sum();
        self.requested.iter().flatten().count()
            + self.ball.len()
            + self.follow.len()
            + self.follow_points.len()
            + self.combo_bursts.len()
            + judgements
            + usize::from(self.lighting.is_some())
            + self.hud.found()
            + self.pause.iter().flatten().count()
            + self.service.iter().flatten().count()
    }
}

/// The textures of one frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameTextures {
    pub circles: CircleTextures,
    pub sliders: SliderTextures,
    pub spinners: SpinnerTextures,
    pub cursor: CursorTextures,
    pub judgements: JudgementTextures,
    /// The frames of `followpoint`.
    pub follow_points: AnimationSprites,
    pub combo_bursts: ComboBurstTextures,
    /// An opaque white image.
    pub white: Option<AtlasRegion>,
    /// The hit error meter's images.
    pub meter: Option<MeterTextures>,
    /// A white disc on transparent.
    pub disc: Option<AtlasRegion>,
    /// Flashlight's mask (ADR-0300).
    pub flashlight: Option<AtlasRegion>,
    /// The HUD's skin textures.
    pub hud: HudTextures,
    /// Stable's pause and fail menus' images (ADR-0122).
    pub pause: PauseTextures,
    /// The countdown's, warning arrows' and sections' images (ADR-0140).
    pub service: ServiceTextures,
}

/// The images of stable's pause and fail menus, in [`PAUSE_IMAGES`] order; missing or not
/// uploaded ones are `None`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PauseTextures {
    pub images: [Option<SkinSprite>; PAUSE_IMAGES.len()],
}
