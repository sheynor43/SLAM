//! Copies a skin's HUD sprites into a layout's own folders (ADR-0196, ADR-0252), so that the
//! layout looks the same with any skin.

use std::path::{Path, PathBuf};

use slam_play::hud::{SPRITE_NAME, is_sprite};
use slam_play::legacy_text::glyph_names;
use slam_play::session::{HudLayers, WHOLE_KEY};
use slam_skin::{AnimationOptions, Skin, SkinChain, SkinView, TextureFile};
use slam_ui::hud_layout::{ComponentKind, LayoutElement};

use super::{Result, io, write_atomic};
use crate::skin_profiles::ProfileChoice;

/// The skin a layout is made from: its folder and the chosen profile, as a play takes them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkinRef {
    pub dir: Option<PathBuf>,
    pub profile: Option<ProfileChoice>,
}

impl SkinRef {
    fn chain(&self) -> std::result::Result<SkinChain, String> {
        let dir = crate::default_skin::dir()?;
        let default = Skin::load_default(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut chain =
            crate::skin_profiles::user_chain(self.profile.as_ref(), self.dir.as_deref(), default);
        // As in a play, an image that does not decode is missing (ADR-0110).
        chain.set_image_check(slam_play::session::skin_image_check(
            slam_render::image::ImageLimits::default(),
        ));
        Ok(chain)
    }
}

/// Whether `e` draws something of the skin: lazer's own looks do not, nor does an image not
/// chosen yet.
fn draws_skin(e: &LayoutElement) -> bool {
    let text = |key: &str| e.properties.get(key).and_then(|v| v.as_str());
    if is_sprite(&e.component) {
        return text(SPRITE_NAME).is_some_and(|name| !name.is_empty());
    }
    // Digits chosen from the skin and its ranks are not copied: they stay the skin's.
    let digits = text(slam_play::hud::DIGITS_PROPERTY).is_some_and(|d| !d.is_empty());
    if digits || slam_play::hud::is_rank(&e.component) {
        return true;
    }
    let own_look = matches!(text("style"), Some("argon" | "triangles" | "text"));
    HudLayers::takes(&e.component) && !own_look
}

/// Whether nothing of `layout` changes with the skin.
pub fn independent(layout: &[LayoutElement]) -> bool {
    layout.iter().all(|e| {
        let kept =
            e.sprite.is_some() && !e.properties.contains_key(slam_play::hud::DIGITS_PROPERTY);
        kept || !draws_skin(e)
    })
}

/// The name of the folder for the sprites of `kind`; `None` for kinds without any.
fn folder(kind: &ComponentKind) -> Option<&'static str> {
    Some(match kind {
        kind if is_sprite(kind) => IMAGE_FOLDER,
        ComponentKind::Score | ComponentKind::PpCounter => "score",
        ComponentKind::Accuracy => "accuracy",
        ComponentKind::Combo => "combo",
        ComponentKind::Health => "health",
        ComponentKind::KeyCounter => "keys",
        ComponentKind::SkipButton => "skip",
        _ => return None,
    })
}

/// The name of the folder of an image ([`is_sprite`]).
pub(super) const IMAGE_FOLDER: &str = "image";

/// Makes a folder for one image in `sprites`: a name no other layout has either, so that it
/// goes from one to another with it.
pub(super) fn image_folder(sprites: &Path) -> Result<(String, PathBuf)> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let ms = now.map_or(0, |t| t.as_millis());
    new_folder(sprites, &format!("{IMAGE_FOLDER}-{ms:x}"))
}

/// The folder of a skin for the images the editor puts there: the game looks for none of its
/// own in it, so none of them takes an element's place.
const SKIN_IMAGES: &str = "slam-hud";

/// Whether a file of this name is an image lazer and SLAM look for.
/// Whether `name` is a GIF's, which only the results screen draws (ADR-0302).
pub fn is_gif_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.len() > 4 && lower.ends_with(".gif")
}

pub(super) fn is_image_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg"]
        .iter()
        .any(|end| lower.len() > end.len() && lower.ends_with(end))
}

/// The images of `skin` that an element can show, as its files are named: folders with `/`,
/// without `@2x`. The default skin's for no folder.
pub fn images(skin: &SkinRef) -> Vec<String> {
    let dir = match &skin.dir {
        Some(dir) => dir.clone(),
        None => match crate::default_skin::dir() {
            Ok(dir) => dir,
            Err(_) => return Vec::new(),
        },
    };
    let mut names: Vec<String> = crate::skin_export::files_of(&dir)
        .into_iter()
        .filter(|name| is_image_name(name))
        .map(|name| name.replace("@2x", ""))
        .collect();
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// `name` as a path under a folder; `None` when it leads out of one.
fn inside(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    let plain = path
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)));
    (plain && !name.is_empty()).then(|| path.to_path_buf())
}

/// `name` with `density` before its extension.
fn with_density(name: &Path, density: &str) -> PathBuf {
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let end = name
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    name.with_file_name(format!("{stem}{density}{end}"))
}

/// Copies the image `name` of the folder `from` into the [`SKIN_IMAGES`] of the skin `skin`,
/// under its name or `name_2`, ..., unless the skin has the same image already; the name it
/// has there. The files written join `written`.
pub(super) fn to_skin(
    from: &Path,
    name: &str,
    skin: &Path,
    written: &mut Vec<PathBuf>,
) -> Result<Option<String>> {
    if !from.is_dir() {
        tracing::warn!("HUD layout: the image `{name}` is gone: {}", from.display());
        return Ok(None);
    }
    let load = |dir: &Path| Skin::load(dir).map_err(|e| super::StoreError::Skin(e.to_string()));
    let (Some(file), Some(base)) = (load(from)?.texture(name), inside(name)) else {
        return Ok(None);
    };
    let there = load(skin)?;
    let bytes = io(&file.path, std::fs::read(&file.path))?;
    let density = if file.scale == 2.0 { "@2x" } else { "" };
    let own = Path::new(SKIN_IMAGES).join(base.file_name().unwrap_or_default());
    for n in 0u32.. {
        let candidate = match n {
            // Its own name, only to find the same image there.
            0 => base.clone(),
            1 => own.clone(),
            n => with_density(&own, &format!("_{n}")),
        };
        let shown = candidate.to_string_lossy().replace('\\', "/");
        if let Some(old) = there.texture(&shown) {
            if old.scale == file.scale && std::fs::read(&old.path).is_ok_and(|b| b == bytes) {
                return Ok(Some(shown));
            }
            continue;
        }
        if n == 0 {
            continue;
        }
        let to = skin.join(with_density(&candidate, density));
        // Zero-length files are not images of the skin, but they are the player's.
        if to.exists() {
            continue;
        }
        if let Some(parent) = to.parent() {
            io(parent, std::fs::create_dir_all(parent))?;
        }
        write_atomic(&to, &bytes)?;
        written.push(to);
        return Ok(Some(shown));
    }
    unreachable!("an unbounded range always has a free name")
}

/// Copies the image `element` names into the new folder it gets in `sprites`.
fn copy_image(
    element: &LayoutElement,
    chain: &SkinChain,
    sprites: &Path,
) -> Result<Option<String>> {
    let name = element.properties.get(SPRITE_NAME).and_then(|v| v.as_str());
    let Some((name, base)) = name.and_then(|name| Some((name, inside(name)?))) else {
        return Ok(None);
    };
    let Some(file) = chain.for_texture(name).texture(name) else {
        return Ok(None);
    };
    let (folder, dir) = image_folder(sprites)?;
    let density = if file.value.scale == 2.0 { "@2x" } else { "" };
    let plain = with_density(
        Path::new(&base.to_string_lossy().replace("@2x", "")),
        density,
    );
    let to = dir.join(plain);
    let copied = to
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::copy(&file.value.path, &to));
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    io(&to, copied).map(|_| Some(folder))
}

const ANIMATED: AnimationOptions<'static> = AnimationOptions {
    animatable: true,
    looping: true,
    apply_config_frame_rate: true,
    separator: "-",
};

/// Copies the sprites that the elements of `layout` without a folder draw with `skin` into
/// folders of `sprites`, and names the folders in the elements. Always new folders: what is
/// there may be the player's own images. A skin that cannot be read leaves the elements with
/// the skin.
pub(super) fn copy(layout: &mut [LayoutElement], skin: &SkinRef, sprites: &Path) -> Result<()> {
    let chain = match skin.chain() {
        Ok(chain) => chain,
        Err(e) => {
            tracing::warn!("HUD layout: sprites are not copied: {e}");
            return Ok(());
        }
    };
    let mut copied: Vec<(&str, String)> = Vec::new();
    for element in layout {
        if element.sprite.is_some() || !draws_skin(element) {
            continue;
        }
        if is_sprite(&element.component) {
            element.sprite = copy_image(element, &chain, sprites)?;
            continue;
        }
        let Some(name) = folder(&element.component) else {
            continue;
        };
        let folder = match copied.iter().find(|(kind, _)| *kind == name) {
            Some((_, folder)) => folder.clone(),
            None => {
                let (folder, dir) = new_folder(sprites, name)?;
                if let Err(e) = copy_kind(&element.component, &chain, &dir) {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err(e);
                }
                copied.push((name, folder.clone()));
                folder
            }
        };
        element.sprite = Some(folder);
    }
    Ok(())
}

/// Makes the first of `name`, `name-2`, `name-3`, ... that is not in `sprites` yet.
pub(super) fn new_folder(sprites: &Path, name: &str) -> Result<(String, PathBuf)> {
    io(sprites, std::fs::create_dir_all(sprites))?;
    for n in 1u32.. {
        let folder = if n == 1 {
            name.to_owned()
        } else {
            format!("{name}-{n}")
        };
        let dir = sprites.join(&folder);
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return io(&dir, made).map(|()| (folder, dir.clone())),
        }
    }
    unreachable!("an unbounded range always has a free name")
}

fn copy_kind(kind: &ComponentKind, chain: &SkinChain, dir: &Path) -> Result<()> {
    let mut ini = format!("[General]\nVersion: latest\n{WHOLE_KEY}: 1\n");
    match kind {
        ComponentKind::Score | ComponentKind::PpCounter | ComponentKind::Accuracy => font(
            chain.element("score-font"),
            ["ScorePrefix", "ScoreOverlap"],
            dir,
            &mut ini,
        )?,
        ComponentKind::Combo => font(
            chain.element("combo-font"),
            ["ComboPrefix", "ComboOverlap"],
            dir,
            &mut ini,
        )?,
        ComponentKind::Health => {
            // All of the bar comes from the one skin that has its background.
            let view = chain.element("health-bar");
            if let Some(source) = view.find_provider(|s| s.texture("scorebar-bg").is_some()) {
                let skin = view.skin(source);
                for name in [
                    "scorebar-bg",
                    "scorebar-marker",
                    "scorebar-ki",
                    "scorebar-kidanger",
                    "scorebar-kidanger2",
                ] {
                    if let Some(file) = skin.texture(name) {
                        copy_texture(&file, name, dir)?;
                    }
                }
                animation(skin, "scorebar-colour", dir, &mut ini)?;
            }
        }
        ComponentKind::KeyCounter => {
            for name in ["inputoverlay-background", "inputoverlay-key"] {
                if let Some(file) = chain.for_texture(name).texture(name) {
                    copy_texture(&file.value, name, dir)?;
                }
            }
            let colour = chain
                .element("key-overlay")
                .config(|s| s.custom_colour("InputOverlayText"))
                .map_or([0; 3], |c| [c.value.r, c.value.g, c.value.b]);
            let [r, g, b] = colour;
            ini.push_str(&format!("[Colours]\nInputOverlayText: {r},{g},{b}\n"));
        }
        ComponentKind::SkipButton => {
            let view = chain.for_texture("play-skip");
            if let Some(source) =
                view.find_provider(|s| s.provides_animation("play-skip", ANIMATED))
            {
                animation(view.skin(source), "play-skip", dir, &mut ini)?;
            }
        }
        _ => {}
    }
    write_atomic(&dir.join("skin.ini"), ini.as_bytes())
}

/// The prefix of a copied font: one no skin uses, so that a glyph the skin lacks stays
/// missing instead of coming from another skin's font.
const OWN_PREFIX: &str = "slam-hud";

/// Copies the font of the prefix and overlap `keys` under [`OWN_PREFIX`].
fn font(view: SkinView<'_>, keys: [&str; 2], dir: &Path, ini: &mut String) -> Result<()> {
    let [prefix_key, overlap_key] = keys;
    let prefix = view
        .config(|s| s.setting(prefix_key).map(str::to_owned))
        .map_or_else(|| "score".to_owned(), |f| f.value);
    let overlap = view
        .config(|s| s.setting_f32(overlap_key))
        .map_or(0.0, |f| f.value);
    for (from, to) in glyph_names(&prefix).zip(glyph_names(OWN_PREFIX)) {
        if let Some(file) = view.texture(&from) {
            copy_texture(&file.value, &to, dir)?;
        }
    }
    ini.push_str(&format!(
        "[Fonts]\n{prefix_key}: {OWN_PREFIX}\n{overlap_key}: {overlap}\n"
    ));
    Ok(())
}

/// Copies the frames of `name` with their rate, or its static texture.
fn animation(skin: &Skin, name: &str, dir: &Path, ini: &mut String) -> Result<()> {
    let Some(animation) = skin.animation(name, ANIMATED) else {
        return Ok(());
    };
    let still = skin.texture(&format!("{name}-0")).is_none();
    for (n, file) in animation.frames.iter().enumerate() {
        let to = if still {
            name.to_owned()
        } else {
            format!("{name}-{n}")
        };
        copy_texture(file, &to, dir)?;
    }
    if let Some(rate) = skin.setting("AnimationFramerate") {
        // `[General]` is the section the file starts with.
        ini.push_str(&format!("AnimationFramerate: {rate}\n"));
    }
    Ok(())
}

fn copy_texture(file: &TextureFile, name: &str, dir: &Path) -> Result<()> {
    let density = if file.scale == 2.0 { "@2x" } else { "" };
    let extension = file
        .path
        .extension()
        .map_or_else(|| "png".into(), |e| e.to_string_lossy().to_lowercase());
    let to = dir.join(format!("{name}{density}.{extension}"));
    io(&to, std::fs::copy(&file.path, &to)).map(|_| ())
}

#[cfg(test)]
mod tests;
