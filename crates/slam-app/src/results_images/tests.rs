use std::time::Instant;

use super::*;
use slam_render::Limits;

const LIMITS: Limits = Limits {
    max_texture_size: 4096,
    max_uniform_block_size: 16384,
    max_uniform_buffer_slots: 12,
    max_texture_slots: 16,
};

fn temp(tag: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("slam-results-images-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sprites/pic")).unwrap();
    dir
}

/// A 2x2 GIF of three frames.
fn gif() -> Vec<u8> {
    let palette = [255, 0, 0, 0, 255, 0, 0, 0, 255];
    let mut out = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut out, 2, 2, &palette).unwrap();
        for i in 0..3u8 {
            let frame = gif::Frame {
                width: 2,
                height: 2,
                delay: 10,
                buffer: std::borrow::Cow::Owned(vec![i; 4]),
                ..gif::Frame::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
    }
    out
}

fn element(folder: &str, name: &str) -> LayoutElement {
    let mut e = LayoutElement::new(
        slam_ui::hud_layout::ComponentKind::Unknown("osu.Game.Skinning.SkinnableSprite".into()),
        slam_ui::hud_layout::Anchor::Centre,
        [0.0, 0.0],
    );
    e.sprite = Some(folder.to_owned());
    e.properties
        .insert(slam_play::hud::SPRITE_NAME.to_owned(), name.into());
    e
}

#[test]
fn an_elements_file_is_in_its_folder_the_double_density_first() {
    let dir = temp("file");
    let sprites = dir.join("sprites");
    std::fs::write(sprites.join("pic/cat.gif"), gif()).unwrap();
    let (path, density) = image_file(&sprites, &element("pic", "cat.gif")).unwrap();
    assert_eq!((&*path, density), (&*sprites.join("pic/cat.gif"), 1.0));
    std::fs::write(sprites.join("pic/cat@2x.gif"), gif()).unwrap();
    assert_eq!(
        image_file(&sprites, &element("pic", "cat.gif")).unwrap().1,
        2.0
    );
    // Not out of the folder.
    assert!(image_file(&sprites, &element("pic", "../x.png")).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_gif_comes_in_with_its_frames_and_goes_once_shown_without_it() {
    let dir = temp("link");
    let path: Arc<Path> = dir.join("sprites/pic/cat.gif").into();
    std::fs::write(&path, gif()).unwrap();
    let (mut link, _uploads, shown, _thread) = spawn(&TextureLoaderConfig::new(LIMITS)).unwrap();
    let wanted = [(Arc::clone(&path), 1.0)];
    let start = Instant::now();
    while link.get(&path).is_none() {
        assert!(start.elapsed().as_secs() < 10, "no answer");
        link.tick(&wanted);
        std::thread::sleep(Duration::from_millis(2));
    }
    let image = link.get(&path).unwrap().clone();
    assert_eq!(image.delays.len(), 3);
    assert_eq!(image.columns, 2);
    assert_eq!(image.size, [2.0, 2.0]);
    // Not wanted, it waits for the draw thread to show a frame without it.
    link.tick(&[]);
    assert!(link.get(&path).is_none());
    assert_eq!(link.retiring(), 1);
    shown.set(link.seq());
    link.tick(&[]);
    assert_eq!(link.retiring(), 0);
    let _ = std::fs::remove_dir_all(dir);
}
