//! The HUD's textures: fonts, the health bar, the keys and a layout's own sprite folders.

use super::*;

/// The requested textures of a legacy font and its overlap.
#[derive(Debug, Clone, Default)]
pub(super) struct FontRequests {
    /// The digits, then the characters of [`legacy_text::SYMBOLS`].
    pub(super) glyphs: [Option<Requested>; legacy_text::GLYPHS],
    pub(super) overlap: f32,
}

impl FontRequests {
    /// The font with `prefix` (`{prefix}-0`, ...): each character is looked up through the
    /// whole chain (`LegacyGlyphStore`).
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySpriteText.cs (LegacyGlyphStore.Get)
    pub(super) fn request(
        skins: SkinView<'_>,
        requests: &mut TextureRequests,
        prefix: &str,
        overlap: f32,
    ) -> Result<FontRequests, RequestError> {
        let mut glyphs = [None; legacy_text::GLYPHS];
        for (slot, name) in glyphs.iter_mut().zip(legacy_text::glyph_names(prefix)) {
            if let Some(found) = skins.texture(&name) {
                *slot = Some(request_file(requests, &found.value)?);
            }
        }
        Ok(FontRequests { glyphs, overlap })
    }

    pub(super) fn resolve(&self, uploads: &TextureUploads) -> FontSprites {
        let mut loaded = true;
        let mut sprite = |r: &Option<Requested>| {
            let r = r.as_ref()?;
            glyph_sprite(uploads.get(r.handle), r.scale, &mut loaded)
        };
        let mut font = FontSprites {
            overlap: self.overlap,
            ..FontSprites::default()
        };
        for (out, r) in font.digits.iter_mut().zip(&self.glyphs[..10]) {
            *out = sprite(r);
        }
        for (out, r) in font.symbols.iter_mut().zip(&self.glyphs[10..]) {
            *out = sprite(r);
        }
        font.loaded = loaded;
        font
    }

    pub(super) fn found(&self) -> usize {
        self.glyphs.iter().flatten().count()
    }
}

/// The sprite of a requested glyph in `state`: a failed one is missing, a pending one
/// clears `loaded` (the font is not drawn yet).
pub(super) fn glyph_sprite(
    state: TextureState,
    scale: f32,
    loaded: &mut bool,
) -> Option<SkinSprite> {
    match state {
        TextureState::Ready(region) => Some(SkinSprite::new(region, scale, f32::MAX)),
        TextureState::Failed(_) => None,
        TextureState::Pending => {
            *loaded = false;
            None
        }
    }
}

/// A health bar texture in `state`: the sprite once ready. Anything else unsets `ready`
/// (the skin's bar is not drawn); one still uploading also sets `pending` (ADR-0191).
pub(super) fn health_sprite(
    state: TextureState,
    scale: f32,
    ready: &mut bool,
    pending: &mut bool,
) -> Option<SkinSprite> {
    match state {
        TextureState::Ready(region) => Some(SkinSprite::new(region, scale, f32::MAX)),
        TextureState::Pending => {
            *ready = false;
            *pending = true;
            None
        }
        TextureState::Failed(_) => {
            *ready = false;
            None
        }
    }
}

/// The requested textures of the health bar, all from the first skin with `scorebar-bg`.
#[derive(Debug, Clone, Default)]
pub(super) struct HealthRequests {
    background: Option<Requested>,
    fill: Vec<Requested>,
    frame_length: f64,
    /// `None` without a skin; the new style's marker, or the old style's three.
    marker: Option<HealthMarkerRequests>,
}

#[derive(Debug, Clone)]
pub(super) enum HealthMarkerRequests {
    New(Option<Requested>),
    Old([Option<Requested>; 3]),
}

impl HealthRequests {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyHealthDisplay.cs (load, LegacyFill, LegacyOldStyleMarker, LegacyNewStyleMarker)
    /// `skins` is the view of the `health-bar` element.
    pub(super) fn request(
        skins: SkinView<'_>,
        requests: &mut TextureRequests,
    ) -> Result<HealthRequests, RequestError> {
        let Some(provider) = skins.find_provider(|s| s.texture("scorebar-bg").is_some()) else {
            return Ok(HealthRequests::default());
        };
        let skin = skins.skin(provider);
        let mut request = |name: &str| {
            skin.texture(name)
                .map(|f| request_file(requests, &f))
                .transpose()
        };
        let background = request("scorebar-bg")?;
        // The marker decides the style.
        let marker = if skin.texture("scorebar-marker").is_some() {
            HealthMarkerRequests::New(request("scorebar-marker")?)
        } else {
            HealthMarkerRequests::Old([
                request("scorebar-ki")?,
                request("scorebar-kidanger")?,
                request("scorebar-kidanger2")?,
            ])
        };
        let options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: true,
            separator: "-",
        };
        let animation = skin.animation("scorebar-colour", options);
        let frame_length = animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.frame_length_ms);
        let fill = animation
            .map_or_else(Vec::new, |a| a.frames)
            .iter()
            .take(MAX_FILL_FRAMES)
            .map(|f| request_file(requests, f))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(HealthRequests {
            background,
            fill,
            frame_length,
            marker: Some(marker),
        })
    }

    /// The textures once all of them are uploaded; none before, marked pending while any
    /// is still on its way (the HUD then draws nothing rather than its plain bar).
    pub(super) fn resolve(&self, uploads: &TextureUploads) -> HealthTextures {
        let mut ready = true;
        let mut pending = false;
        let mut sprite =
            |r: &Requested| health_sprite(uploads.get(r.handle), r.scale, &mut ready, &mut pending);
        let mut textures = HealthTextures {
            background: self.background.as_ref().and_then(&mut sprite),
            frame_length: self.frame_length,
            fill_frames: self.fill.len(),
            ..HealthTextures::default()
        };
        for (out, r) in textures.fill.iter_mut().zip(&self.fill) {
            *out = sprite(r);
        }
        textures.marker = match &self.marker {
            None => MarkerTextures::None,
            Some(HealthMarkerRequests::New(marker)) => {
                MarkerTextures::New(marker.as_ref().and_then(&mut sprite))
            }
            Some(HealthMarkerRequests::Old(ki)) => {
                MarkerTextures::Old(ki.each_ref().map(|r| r.as_ref().and_then(&mut sprite)))
            }
        };
        if ready {
            textures
        } else {
            HealthTextures {
                pending,
                ..HealthTextures::default()
            }
        }
    }

    pub(super) fn found(&self) -> usize {
        let marker = match &self.marker {
            None => 0,
            Some(HealthMarkerRequests::New(m)) => usize::from(m.is_some()),
            Some(HealthMarkerRequests::Old(ki)) => ki.iter().flatten().count(),
        };
        usize::from(self.background.is_some()) + self.fill.len() + marker
    }
}

/// The requested textures of the HUD.
#[derive(Debug, Clone, Default)]
pub(super) struct HudRequests {
    /// `inputoverlay-background`, `inputoverlay-key`, and `InputOverlayText`.
    key_background: Option<Requested>,
    pub(super) key: Option<Requested>,
    pub(super) key_text: Option<Color>,
    /// The frames of `play-skip` and their length.
    pub(super) skip: Vec<Requested>,
    skip_frame_length: f64,
    /// The display size of the first frame, if it decodes.
    pub(super) skip_size: Option<[f32; 2]>,
    pub(super) score: FontRequests,
    /// `None` when the accuracy font is the score font.
    pub(super) accuracy: Option<FontRequests>,
    /// `None` when the combo font is the score font.
    pub(super) combo: Option<FontRequests>,
    pub(super) combo_overlap: f32,
    /// The numbers of the hit circles, for the counters that take them.
    pub(super) circle: Option<FontRequests>,
    pub(super) health: HealthRequests,
    pub(super) sprites: Vec<Option<Requested>>,
    /// `ranking-X-small` and the others, by [`ScoreRank`].
    pub(super) ranks: [Option<Requested>; RANKS],
}

/// The `skin.ini` key of a layout's sprite folder that holds all its element had when it was
/// copied from a skin: what it lacks is not looked for in another skin (ADR-0252).
pub const WHOLE_KEY: &str = "SlamWhole";

/// The HUD's skin textures requested apart from a play's others: a layout with sprites of
/// its own takes them along when it replaces another on a scene (ADR-0252).
#[derive(Debug, Clone)]
pub struct HudSprites(HudRequests);

impl HudSprites {
    /// As [`PlayTextures::request`], for the HUD's textures only. Does file I/O.
    pub fn request(
        skins: &SkinChain,
        layers: &HudLayers,
        requests: &mut TextureRequests,
        limits: ImageLimits,
    ) -> Result<HudSprites, RequestError> {
        HudRequests::request(skins, layers, requests, limits).map(HudSprites)
    }

    /// Puts the textures uploaded so far in place of the HUD's in `frame`; the images every
    /// HUD shares stay.
    pub fn resolve_into(&self, uploads: &TextureUploads, frame: &mut FrameTextures) {
        frame.hud = HudTextures {
            disc: frame.hud.disc,
            ring: frame.hud.ring,
            ..self.0.resolve(uploads)
        };
        frame.spinners.score_digits = frame.hud.score.digits;
    }

    /// The display size of the first `play-skip` frame, if it decodes.
    pub fn skip_size(&self) -> Option<[f32; 2]> {
        self.0.skip_size
    }
}

/// The own sprite folders of a HUD layout's elements, loaded as skins (ADR-0196): each is
/// looked up before the skin chain for the textures and configuration of its kind of element.
#[derive(Debug, Clone, Default)]
pub struct HudLayers {
    score: Option<Skin>,
    accuracy: Option<Skin>,
    combo: Option<Skin>,
    health: Option<Skin>,
    keys: Option<Skin>,
    skip: Option<Skin>,
    /// Whether an element takes the numbers of the hit circles for its digits.
    pub circle_digits: bool,
    /// The names of the layout's images ([`is_sprite`]), each with its own folder, if any.
    sprites: Vec<(String, Option<Skin>)>,
}

impl HudLayers {
    /// Adds the next image of the layout: `name` in the folder `own`, or in the skin.
    pub fn add_sprite(&mut self, name: String, own: Option<Skin>) {
        self.sprites.push((name, own));
    }

    /// Whether elements of `kind` draw skin textures that a sprite folder can replace.
    pub fn takes(kind: &ComponentKind) -> bool {
        matches!(
            kind,
            ComponentKind::Score
                | ComponentKind::PpCounter
                | ComponentKind::Accuracy
                | ComponentKind::Combo
                | ComponentKind::Health
                | ComponentKind::KeyCounter
                | ComponentKind::SkipButton
        ) || is_sprite(kind)
    }

    /// Gives elements of `kind` the folder `skin` unless they already have one; returns
    /// whether it was taken ([`HudLayers::takes`] and the first for its kind).
    pub fn set(&mut self, kind: &ComponentKind, skin: Skin) -> bool {
        let slot = match kind {
            // The pp counter draws in the score font.
            ComponentKind::Score | ComponentKind::PpCounter => &mut self.score,
            ComponentKind::Accuracy => &mut self.accuracy,
            ComponentKind::Combo => &mut self.combo,
            ComponentKind::Health => &mut self.health,
            ComponentKind::KeyCounter => &mut self.keys,
            ComponentKind::SkipButton => &mut self.skip,
            _ => return false,
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(skin);
        true
    }

    /// Whether elements of `kind` have a folder.
    pub fn has(&self, kind: &ComponentKind) -> bool {
        self.get(kind).is_some()
    }

    pub(super) fn get(&self, kind: &ComponentKind) -> Option<&Skin> {
        match kind {
            ComponentKind::Score | ComponentKind::PpCounter => self.score.as_ref(),
            ComponentKind::Accuracy => self.accuracy.as_ref(),
            ComponentKind::Combo => self.combo.as_ref(),
            ComponentKind::Health => self.health.as_ref(),
            ComponentKind::KeyCounter => self.keys.as_ref(),
            ComponentKind::SkipButton => self.skip.as_ref(),
            _ => None,
        }
    }
}

impl HudRequests {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkinExtensions.cs (GetFontPrefix, GetFontOverlap)
    pub(super) fn request(
        skins: &SkinChain,
        layers: &HudLayers,
        requests: &mut TextureRequests,
        limits: ImageLimits,
    ) -> Result<HudRequests, RequestError> {
        // The score and combo fonts are separate elements of a skin profile (ADR-0192); each
        // HUD element may put its layout's sprite folder before them (ADR-0196).
        let layer = |kind: ComponentKind| layers.get(&kind);
        let score_view = skins
            .element("score-font")
            .with_layer(layer(ComponentKind::Score));
        let accuracy_view = skins
            .element("score-font")
            .with_layer(layer(ComponentKind::Accuracy));
        let combo_view = skins
            .element("combo-font")
            .with_layer(layer(ComponentKind::Combo));
        let setting = |view: SkinView<'_>, key: &str, default: &str| {
            view.config(|s| s.setting(key).map(str::to_owned))
                .map_or_else(|| default.to_owned(), |f| f.value)
        };
        let overlap = |view: SkinView<'_>, key: &str| {
            view.config(|s| s.setting_f32(key)).map_or(0.0, |f| f.value)
        };
        let score_prefix = setting(score_view, "ScorePrefix", "score");
        let combo_prefix = setting(combo_view, "ComboPrefix", "score");
        let score = FontRequests::request(
            score_view,
            requests,
            &score_prefix,
            overlap(score_view, "ScoreOverlap"),
        )?;
        let own_layers = layers.score.is_some() || layers.accuracy.is_some();
        let accuracy = if own_layers {
            let prefix = setting(accuracy_view, "ScorePrefix", "score");
            Some(FontRequests::request(
                accuracy_view,
                requests,
                &prefix,
                overlap(accuracy_view, "ScoreOverlap"),
            )?)
        } else {
            None
        };
        let combo_overlap = overlap(combo_view, "ComboOverlap");
        let own_fonts = skins
            .overridden()
            .any(|id| id == "score-font" || id == "combo-font")
            || layers.score.is_some()
            || layers.combo.is_some();
        let combo = if combo_prefix == score_prefix && !own_fonts {
            None
        } else {
            Some(FontRequests::request(
                combo_view,
                requests,
                &combo_prefix,
                combo_overlap,
            )?)
        };
        let numbers = skins.element("combo-numbers");
        let circle = layers
            .circle_digits
            .then(|| {
                let prefix = setting(numbers, "HitCirclePrefix", "default");
                let overlap = numbers
                    .config(|s| s.setting_f32("HitCircleOverlap"))
                    .map_or(-2.0, |f| f.value);
                FontRequests::request(numbers, requests, &prefix, overlap)
            })
            .transpose()?;
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyKeyCounterDisplay.cs (load)
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacySkin.cs (InputOverlayText)
        let keys_layer = layer(ComponentKind::KeyCounter);
        let texture = |requests: &mut TextureRequests, name: &str| {
            skins
                .for_texture(name)
                .with_layer(keys_layer)
                .texture(name)
                .map(|f| request_file(requests, &f.value))
                .transpose()
        };
        let key_background = texture(requests, "inputoverlay-background")?;
        let key = texture(requests, "inputoverlay-key")?;
        let key_text = skins
            .element("key-overlay")
            .with_layer(keys_layer)
            .config(|s| s.custom_colour("InputOverlayText"))
            .map(|f| crate::spinners::rgba(f.value));
        // Ported from McOsu db2add2: src/App/Osu/OsuSkin.cpp (play-skip, animatable)
        let skip_options = AnimationOptions {
            animatable: true,
            looping: true,
            apply_config_frame_rate: true,
            separator: "-",
        };
        let skip_animation = skins
            .for_texture("play-skip")
            .with_layer(layer(ComponentKind::SkipButton))
            .animation("play-skip", skip_options)
            // A folder that says it is whole has no skip button of its own to show.
            .filter(|found| {
                found.source == slam_skin::SkinSource::Layout
                    || layer(ComponentKind::SkipButton)
                        .is_none_or(|own| own.setting_bool(WHOLE_KEY) != Some(true))
            });
        let skip_frame_length = skip_animation
            .as_ref()
            .map_or(SIXTY_FRAME_TIME, |a| a.value.frame_length_ms);
        let skip_frames = skip_animation.map_or_else(Vec::new, |a| a.value.frames);
        // The update side places the button for clicks by its first frame (ADR-0141).
        let skip_size = skip_frames.first().and_then(|f| image_size(f, limits));
        let skip = skip_frames
            .iter()
            .take(MAX_SKIP_FRAMES)
            .map(|f| request_file(requests, f))
            .collect::<Result<Vec<_>, _>>()?;
        let sprites = layers
            .sprites
            .iter()
            .take(MAX_HUD_SPRITES)
            .map(|(name, own)| {
                skins
                    .for_texture(name)
                    .with_layer(own.as_ref())
                    .texture(name)
                    .map(|found| request_file(requests, &found.value))
                    .transpose()
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyRankDisplay.cs (updateRank)
        let mut ranks = [None; RANKS];
        for (out, name) in ranks.iter_mut().zip(RANK_NAMES) {
            let name = format!("ranking-{name}-small");
            if let Some(found) = skins.texture(&name) {
                *out = Some(request_file(requests, &found.value)?);
            }
        }
        Ok(HudRequests {
            sprites,
            ranks,
            key_background,
            key,
            key_text,
            skip,
            skip_frame_length,
            skip_size,
            score,
            accuracy,
            combo,
            combo_overlap,
            circle,
            health: HealthRequests::request(
                skins
                    .element("health-bar")
                    .with_layer(layer(ComponentKind::Health)),
                requests,
            )?,
        })
    }

    pub(super) fn resolve(&self, uploads: &TextureUploads) -> HudTextures {
        let score = self.score.resolve(uploads);
        let accuracy = self
            .accuracy
            .as_ref()
            .map_or(score, |accuracy| accuracy.resolve(uploads));
        let combo = match &self.combo {
            Some(combo) => combo.resolve(uploads),
            None => FontSprites {
                overlap: self.combo_overlap,
                ..score
            },
        };
        let circle = self.circle.as_ref();
        let circle = circle.map_or(score, |circle| circle.resolve(uploads));
        let sprite = |r: &Option<Requested>| {
            let r = r.as_ref()?;
            match uploads.get(r.handle) {
                TextureState::Ready(region) => Some(SkinSprite::new(region, r.scale, f32::MAX)),
                _ => None,
            }
        };
        let mut skip = SkipTextures {
            frame_length: self.skip_frame_length,
            ..SkipTextures::default()
        };
        // An animation is drawn once all its frames are uploaded.
        let mut ready = !self.skip.is_empty();
        for (out, r) in skip.frames.iter_mut().zip(&self.skip) {
            *out = sprite(&Some(*r));
            ready &= out.is_some();
        }
        skip.count = if ready { self.skip.len() } else { 0 };
        let mut sprites = [None; MAX_HUD_SPRITES];
        for (out, r) in sprites.iter_mut().zip(&self.sprites) {
            *out = sprite(r);
        }
        HudTextures {
            score,
            accuracy,
            combo,
            circle,
            health: self.health.resolve(uploads),
            keys: KeyOverlayTextures {
                background: sprite(&self.key_background),
                key: sprite(&self.key),
            },
            key_text: self.key_text,
            skip,
            sprites,
            ranks: self.ranks.map(|r| sprite(&r)),
            ..HudTextures::default()
        }
    }

    pub(super) fn found(&self) -> usize {
        usize::from(self.key_background.is_some())
            + usize::from(self.key.is_some())
            + self.skip.len()
            + self.score.found()
            + self.accuracy.as_ref().map_or(0, FontRequests::found)
            + self.combo.as_ref().map_or(0, FontRequests::found)
            + self.circle.as_ref().map_or(0, FontRequests::found)
            + self.health.found()
    }
}
