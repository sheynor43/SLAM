//! The beatmap's skin and the user skin in front of the default skin, with per-element
//! fallback, and the per-element sources of a skin profile (ADR-0192).

use std::path::PathBuf;

use crate::lookup::{Animation, AnimationOptions, TextureFile};
use crate::registry;
use crate::skin::{ImageCheck, Skin};

/// Which skin of a [`SkinChain`] provided a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SkinSource {
    /// The beatmap's folder (`LegacyBeatmapSkin`, [`Skin::load_beatmap`]).
    Beatmap,
    /// The user's skin: the base skin of a profile, or the source of the element a
    /// [`SkinView`] was taken for.
    User,
    /// The bundled default skin.
    Default,
    /// A HUD layout element's own sprite folder ([`SkinView::with_layer`], ADR-0196).
    Layout,
}

/// A lookup result together with the skin that provided it.
///
/// Which skin supplies configuration (version, settings) is decided per call site, as in
/// lazer; this crate does not force one rule:
///
/// - Drawing code that picks an element's provider (`FindProvider`, e.g. hit circle prefix,
///   spinner and cursor textures) interprets that element by its provider's `skin.ini`: use
///   [`SkinView::skin`]`(found.source)` in the element's view ([`SkinChain::element`]).
/// - Lookups made through the skin source (`ISkinSource`) read the first skin that has a value,
///   user skin first: `LegacyReverseArrow.cs` (`Version`; it additionally checks whether the
///   texture comes from the default skin), `DrawableSpinner.cs` (`SpinnerFrequencyModulate`),
///   `OsuCursor.cs` (`CursorExpand`). Use [`SkinView::config`] of the element's view for these.
#[derive(Debug, Clone, PartialEq)]
pub struct Found<T> {
    /// The skin the value came from.
    pub source: SkinSource,
    /// The value.
    pub value: T,
}

/// The skins used for gameplay, in lookup order: the beatmap's skin (if any), the user skin
/// (if any), then the default (ADR-0058).
///
/// Mirrors `SkinManager.lookupWithFallback`: every texture and sample falls back on its own,
/// so a user skin with `hitcircle` but no `hitcircleoverlay` shows the default overlay.
///
/// The beatmap layer holds what lazer's `BeatmapSkins` setting allows: textures and
/// configuration. Its combo colours (`BeatmapColours`) and samples (`BeatmapHitsounds`) are
/// gated separately and read from the beatmap's skin by their callers, so [`SkinView::sample`]
/// skips this layer.
///
/// A skin profile (ADR-0192) gives single elements another source: [`SkinChain::element`]
/// returns the chain with the user layer replaced by that source. The chain's own lookups are
/// those of the base skin ([`SkinChain::base`]).
#[derive(Debug, Clone)]
pub struct SkinChain {
    beatmap: Option<Skin>,
    user: Option<Skin>,
    default: Skin,
    /// Element ID and its source; `None` is the default skin.
    overrides: Vec<(&'static str, Option<Skin>)>,
    /// Whether the beatmap's skin comes before the user layer.
    beatmap_first: bool,
    /// Set on every skin that joins the chain (ADR-0110).
    image_check: Option<ImageCheck>,
}

impl SkinChain {
    /// Creates a chain without a beatmap skin. Without a skin of the user's the default one is
    /// the choice, and comes with its own settings (ADR-0272).
    pub fn new(user: Option<Skin>, default: Skin) -> Self {
        let default = if user.is_none() {
            default.with_own_settings()
        } else {
            default
        };
        Self {
            beatmap: None,
            user,
            default,
            overrides: Vec::new(),
            beatmap_first: true,
            image_check: None,
        }
    }

    /// Gives `skin` the chain's image check, if it has one.
    fn adopt(&self, mut skin: Skin) -> Skin {
        if let Some(check) = &self.image_check {
            skin.set_image_check(check.clone());
        }
        skin
    }

    /// The chain with `beatmap` ([`Skin::load_beatmap`]) as its first layer; `None` leaves the
    /// beatmap's elements out (`BeatmapSkins` off).
    pub fn with_beatmap(mut self, beatmap: Option<Skin>) -> Self {
        self.beatmap = beatmap.map(|s| self.adopt(s));
        self
    }

    /// Puts the beatmap's skin after the user layer (`false`) or before it (`true`, the
    /// default and lazer's order). A skin profile puts it after unless the player asks
    /// otherwise (ADR-0192).
    pub fn with_beatmap_first(mut self, beatmap_first: bool) -> Self {
        self.beatmap_first = beatmap_first;
        self
    }

    /// Sets `check` on every skin of the chain and on skins that join it later
    /// ([`Skin::set_image_check`], ADR-0110).
    pub fn set_image_check(&mut self, check: ImageCheck) {
        let overrides = self.overrides.iter_mut().filter_map(|(_, s)| s.as_mut());
        let skins = self.beatmap.iter_mut().chain(self.user.iter_mut());
        for skin in skins
            .chain(overrides)
            .chain(std::iter::once(&mut self.default))
        {
            skin.set_image_check(check.clone());
        }
        self.image_check = Some(check);
    }

    /// Replaces the user skin.
    pub fn set_user(&mut self, user: Option<Skin>) {
        self.user = user.map(|s| self.adopt(s));
    }

    /// Takes element `id` (a [`registry`] ID) from `source` instead of the user skin; `None`
    /// takes it from the default skin. Returns `false` and changes nothing for an unknown ID.
    pub fn set_override(&mut self, id: &str, source: Option<Skin>) -> bool {
        let Some(def) = registry::element(id) else {
            return false;
        };
        let source = source.map(|s| self.adopt(s));
        match self.overrides.iter_mut().find(|(e, _)| *e == def.id) {
            Some(slot) => slot.1 = source,
            None => self.overrides.push((def.id, source)),
        }
        true
    }

    /// The IDs of the elements with their own source, in the order they were set.
    pub fn overridden(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.overrides.iter().map(|(id, _)| *id)
    }

    /// The chain of the base skin, without any element's own source.
    pub fn base(&self) -> SkinView<'_> {
        SkinView {
            beatmap: self.beatmap.as_ref(),
            user: self.user.as_ref(),
            default: &self.default,
            beatmap_first: self.beatmap_first,
            layer: None,
        }
    }

    /// The chain as element `id` sees it: the user layer is the element's source when the
    /// profile gives it one, the base skin otherwise (ADR-0192). Files missing in the source
    /// come from the default skin, not from the base skin.
    pub fn element(&self, id: &str) -> SkinView<'_> {
        debug_assert!(registry::element(id).is_some(), "unknown skin element {id}");
        let mut view = self.base();
        if let Some((_, source)) = self.overrides.iter().find(|(e, _)| *e == id) {
            view.user = source.as_ref();
        }
        view
    }

    /// The view of the element that owns sample `name` ([`registry::sample_element`]); the
    /// base skin's view for a sample no element owns.
    pub fn for_sample(&self, name: &str) -> SkinView<'_> {
        if self.overrides.is_empty() {
            return self.base();
        }
        match registry::sample_element(name) {
            Some(def) => self.element(def.id),
            None => self.base(),
        }
    }

    /// [`SkinView::skin`] of the base skin.
    pub fn skin(&self, source: SkinSource) -> &Skin {
        self.base().skin(source)
    }

    /// [`SkinView::sources`] of the base skin.
    pub fn sources(&self) -> impl Iterator<Item = (SkinSource, &Skin)> {
        self.base().sources()
    }

    /// [`SkinView::skin_sources`] of the base skin.
    pub fn skin_sources(&self) -> impl Iterator<Item = (SkinSource, &Skin)> {
        self.base().skin_sources()
    }

    /// [`SkinView::find_provider`] of the base skin.
    pub fn find_provider(&self, has: impl Fn(&Skin) -> bool) -> Option<SkinSource> {
        self.base().find_provider(has)
    }

    /// [`SkinView::config`] of the base skin.
    pub fn config<T>(&self, get: impl Fn(&Skin) -> Option<T>) -> Option<Found<T>> {
        self.base().config(get)
    }

    /// The view of the element that owns texture `name` ([`registry::texture_element`]); the
    /// base skin's view for font glyphs and textures no element owns.
    pub fn for_texture(&self, name: &str) -> SkinView<'_> {
        if self.overrides.is_empty() {
            return self.base();
        }
        match registry::texture_element(name) {
            Some(def) => self.element(def.id),
            None => self.base(),
        }
    }

    /// [`SkinView::texture`] of the element that owns the texture ([`SkinChain::for_texture`]).
    pub fn texture(&self, name: &str) -> Option<Found<TextureFile>> {
        self.for_texture(name).texture(name)
    }

    /// [`SkinView::animation`] of the element that owns the texture
    /// ([`SkinChain::for_texture`]).
    pub fn animation(&self, name: &str, options: AnimationOptions<'_>) -> Option<Found<Animation>> {
        self.for_texture(name).animation(name, options)
    }

    /// [`SkinView::sample`] of the element that owns the sample ([`SkinChain::for_sample`]).
    pub fn sample(&self, name: &str) -> Option<Found<PathBuf>> {
        self.for_sample(name).sample(name)
    }
}

/// The skins one element is looked up in, in lookup order: [`SkinChain::base`] or
/// [`SkinChain::element`]. Cheap to copy; lookups do not allocate beyond their results.
#[derive(Debug, Clone, Copy)]
pub struct SkinView<'a> {
    beatmap: Option<&'a Skin>,
    user: Option<&'a Skin>,
    default: &'a Skin,
    beatmap_first: bool,
    /// Looked up before every other layer ([`SkinView::with_layer`]).
    layer: Option<&'a Skin>,
}

impl<'a> SkinView<'a> {
    /// The view with `layer` looked up before all its skins: a HUD layout element's own
    /// sprite folder (ADR-0196). Textures, animations and configuration come from it first;
    /// samples do not. `None` leaves the view as it is.
    pub fn with_layer(mut self, layer: Option<&'a Skin>) -> Self {
        if layer.is_some() {
            self.layer = layer;
        }
        self
    }

    /// The skin behind a source. `User` falls back to the default when the view has no user
    /// skin, `Beatmap` to the user skin (or the default) when it has no beatmap skin, `Layout`
    /// to the user skin (or the default) when it has no layer.
    pub fn skin(&self, source: SkinSource) -> &'a Skin {
        if source == SkinSource::Layout
            && let Some(layer) = self.layer
        {
            return layer;
        }
        let beatmap = match source {
            SkinSource::Beatmap => self.beatmap,
            _ => None,
        };
        let user = match source {
            SkinSource::Beatmap | SkinSource::User | SkinSource::Layout => self.user,
            SkinSource::Default => None,
        };
        beatmap.or(user).unwrap_or(self.default)
    }

    /// Skins in lookup order with their sources; the layer ([`SkinView::with_layer`]) first.
    pub fn sources(&self) -> impl Iterator<Item = (SkinSource, &'a Skin)> + use<'a> {
        let layer = self.layer.map(|s| (SkinSource::Layout, s));
        let beatmap = self.beatmap.map(|s| (SkinSource::Beatmap, s));
        let user = self.user.map(|s| (SkinSource::User, s));
        let (first, second) = if self.beatmap_first {
            (beatmap, user)
        } else {
            (user, beatmap)
        };
        layer
            .into_iter()
            .chain(first)
            .chain(second)
            .chain(std::iter::once((SkinSource::Default, self.default)))
    }

    /// The user and default skins in lookup order, without the beatmap's skin.
    pub fn skin_sources(&self) -> impl Iterator<Item = (SkinSource, &'a Skin)> + use<'a> {
        self.user
            .map(|s| (SkinSource::User, s))
            .into_iter()
            .chain(std::iter::once((SkinSource::Default, self.default)))
    }

    /// The layer order of [`SkinView::sources`], including layers the view does not have,
    /// without the layer of [`SkinView::with_layer`].
    pub fn order(&self) -> [SkinSource; 3] {
        if self.beatmap_first {
            [SkinSource::Beatmap, SkinSource::User, SkinSource::Default]
        } else {
            [SkinSource::User, SkinSource::Beatmap, SkinSource::Default]
        }
    }

    /// The skin of exactly this layer, without the fallbacks of [`SkinView::skin`].
    pub fn layer(&self, source: SkinSource) -> Option<&'a Skin> {
        match source {
            SkinSource::Beatmap => self.beatmap,
            SkinSource::User => self.user,
            SkinSource::Default => Some(self.default),
            SkinSource::Layout => self.layer,
        }
    }

    /// Whether the beatmap's skin comes before the user layer ([`SkinChain::with_beatmap_first`]).
    pub fn beatmap_first(&self) -> bool {
        self.beatmap_first
    }

    /// The first skin for which `has` is true (`ISkinSource.FindProvider`).
    pub fn find_provider(&self, has: impl Fn(&Skin) -> bool) -> Option<SkinSource> {
        self.sources().find(|(_, s)| has(s)).map(|(src, _)| src)
    }

    /// The first non-`None` value of a configuration lookup, in lookup order. This is how
    /// lazer resolves a `GetConfig` call across skin layers.
    pub fn config<T>(&self, get: impl Fn(&Skin) -> Option<T>) -> Option<Found<T>> {
        self.sources()
            .find_map(|(source, s)| get(s).map(|value| Found { source, value }))
    }

    /// Texture lookup with per-texture fallback.
    pub fn texture(&self, name: &str) -> Option<Found<TextureFile>> {
        self.sources()
            .find_map(|(source, s)| s.texture(name).map(|value| Found { source, value }))
    }

    /// Animation lookup. The provider is the first skin with frame 0 or the static texture
    /// (`GetTextures` in lazer); all frames then come from that skin only.
    pub fn animation(&self, name: &str, options: AnimationOptions<'_>) -> Option<Found<Animation>> {
        let source = self.find_provider(|s| s.provides_animation(name, options))?;
        self.skin(source)
            .animation(name, options)
            .map(|value| Found { source, value })
    }

    /// Sample lookup with per-sample fallback through the user and default skins; the
    /// beatmap's samples follow their own rules (`slam-play::hitsounds`).
    pub fn sample(&self, name: &str) -> Option<Found<PathBuf>> {
        self.skin_sources()
            .find_map(|(source, s)| s.sample(name).map(|value| Found { source, value }))
    }
}
