//! Copies a skin's HUD sprites into a layout's own folders (ADR-0196, ADR-0252), so that the
//! layout looks the same with any skin.

use std::path::{Path, PathBuf};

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

/// Whether nothing of `layout` changes with the skin.
pub fn independent(layout: &[LayoutElement]) -> bool {
    layout
        .iter()
        .all(|e| e.sprite.is_some() || !HudLayers::takes(&e.component))
}

/// The name of the folder for the sprites of `kind`; `None` for kinds without any.
fn folder(kind: &ComponentKind) -> Option<&'static str> {
    Some(match kind {
        ComponentKind::Score | ComponentKind::PpCounter => "score",
        ComponentKind::Accuracy => "accuracy",
        ComponentKind::Combo => "combo",
        ComponentKind::Health => "health",
        ComponentKind::KeyCounter => "keys",
        ComponentKind::SkipButton => "skip",
        _ => return None,
    })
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
        if element.sprite.is_some() {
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
