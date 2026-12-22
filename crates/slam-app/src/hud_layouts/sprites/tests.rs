use slam_skin::Skin;
use slam_ui::hud_layout::Builtin;

use super::super::{LayoutId, LayoutStore};
use super::*;

/// A folder of its own, removed on drop.
struct Root(PathBuf);

impl Root {
    fn new(tag: &str) -> Root {
        let dir =
            std::env::temp_dir().join(format!("slam-hud-sprites-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("skin/fonts")).unwrap();
        Root(dir)
    }

    fn skin(&self) -> SkinRef {
        SkinRef {
            dir: Some(self.0.join("skin")),
            profile: None,
        }
    }

    fn file(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.0.join("skin").join(name), bytes).unwrap();
    }

    /// An image of the skin; its bytes.
    fn image(&self, name: &str, side: u32) -> Vec<u8> {
        let path = self.0.join("skin").join(name);
        crate::screenshot::Frame {
            width: side,
            height: side,
            pixels: vec![255; (side * side * 4) as usize],
        }
        .write_png(&path)
        .unwrap();
        std::fs::read(path).unwrap()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_copy_takes_the_skins_sprites_and_settings_along() {
    let root = Root::new("copy");
    root.file(
        "skin.ini",
        b"[General]\nAnimationFramerate: 12\n[Fonts]\nScorePrefix: fonts/num\nScoreOverlap: 7\n[Colours]\nInputOverlayText: 1,2,3\n",
    );
    let three_bytes = root.image("fonts/num-3@2x.png", 3);
    root.image("play-skip-0.png", 4);
    root.image("play-skip-1.png", 5);
    root.image("scorebar-bg.png", 6);
    let store = LayoutStore::new(root.0.join("layouts"));
    let from = LayoutId::parse("builtin:stable").unwrap();
    let id = store
        .with_sprites_of(root.skin())
        .duplicate(&from, "Mine")
        .unwrap();
    let copy = store.load(&id).unwrap();
    assert!(independent(&copy.gameplay));
    assert!(!independent(&Builtin::Stable.layout().gameplay));
    assert!(store.list().last().unwrap().independent);
    let sprites = store.sprites_dir(&id).unwrap();
    let score = Skin::load(sprites.join("score")).unwrap();
    assert_eq!(score.setting("ScorePrefix"), Some(OWN_PREFIX));
    assert_eq!(score.setting_f32("ScoreOverlap"), Some(7.0));
    let three = score.texture("slam-hud-3").unwrap();
    assert_eq!(three.scale, 2.0);
    assert_eq!(std::fs::read(three.path).unwrap(), three_bytes);
    // A glyph the skin lacks stays missing, whatever another skin has.
    assert!(score.texture("slam-hud-4").is_none());
    let skip = Skin::load(sprites.join("skip")).unwrap();
    assert_eq!(
        skip.animation("play-skip", ANIMATED).unwrap().frames.len(),
        2
    );
    assert_eq!(skip.setting_i32("AnimationFramerate"), Some(12));
    let health = Skin::load(sprites.join("health")).unwrap();
    assert!(health.texture("scorebar-bg").is_some());
}

#[test]
fn a_plain_copy_stays_with_the_skin_and_a_package_takes_the_sprites() {
    let root = Root::new("package");
    let bytes = root.image("score-0.png", 7);
    let store = LayoutStore::new(root.0.join("layouts"));
    let from = LayoutId::parse("builtin:stable").unwrap();
    let id = store.duplicate(&from, "Plain").unwrap();
    assert!(!independent(&store.load(&id).unwrap().gameplay));
    let file = store
        .with_sprites_of(root.skin())
        .export(&from, "Shared", &root.0.join("out"))
        .unwrap();
    let id = store.import(&file, &|_| true).unwrap();
    assert!(independent(&store.load(&id).unwrap().gameplay));
    let score = Skin::load(store.sprites_dir(&id).unwrap().join("score")).unwrap();
    let zero = score.texture("slam-hud-0").unwrap();
    assert_eq!(std::fs::read(zero.path).unwrap(), bytes);
}

#[test]
fn a_copy_leaves_out_broken_images_and_finds_no_missing_button_elsewhere() {
    let root = Root::new("broken");
    root.file("scorebar-bg.png", b"not an image");
    let store = LayoutStore::new(root.0.join("layouts"));
    let from = LayoutId::parse("builtin:stable").unwrap();
    let id = store
        .with_sprites_of(root.skin())
        .duplicate(&from, "Mine")
        .unwrap();
    let sprites = store.sprites_dir(&id).unwrap();
    // The bar is the default skin's, as a play would draw it.
    let bar = Skin::load(sprites.join("health")).unwrap();
    let copied = std::fs::read(bar.texture("scorebar-bg").unwrap().path).unwrap();
    assert_ne!(copied, b"not an image");
    // The skin has no skip button: the folder says so.
    let skip = Skin::load(sprites.join("skip")).unwrap();
    assert!(!skip.provides_animation("play-skip", ANIMATED));
    assert_eq!(skip.setting_bool(WHOLE_KEY), Some(true));
}

#[test]
fn sprites_taken_again_never_touch_the_players_own() {
    let root = Root::new("again");
    let store = LayoutStore::new(root.0.join("layouts"));
    let from = LayoutId::parse("builtin:stable").unwrap();
    let id = store
        .with_sprites_of(root.skin())
        .duplicate(&from, "Mine")
        .unwrap();
    let elements = store.load(&id).unwrap().gameplay;
    let score = elements.iter().find(|e| e.sprite.is_some()).unwrap();
    let old = score.sprite.clone().unwrap();
    let own = store.sprites_dir(&id).unwrap().join(&old).join("own.png");
    std::fs::write(&own, "mine").unwrap();
    let mut seen = vec![old];
    for _ in 0..2 {
        let folder = store.take_sprites(&id, score, &root.skin()).unwrap();
        let folder = folder.unwrap();
        assert!(!seen.contains(&folder), "{folder}");
        seen.push(folder);
    }
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "mine");
}
