use super::*;

/// A 2x2 GIF of `frames` frames, each one colour of the palette, 50 ms each.
fn gif(frames: u8) -> Vec<u8> {
    let palette = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
    let mut out = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut out, 2, 2, &palette).unwrap();
        for i in 0..frames {
            let frame = gif::Frame {
                width: 2,
                height: 2,
                delay: 5,
                buffer: std::borrow::Cow::Owned(vec![i % 4; 4]),
                ..gif::Frame::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
    }
    out
}

#[test]
fn a_gif_is_laid_out_frame_by_frame_in_a_grid() {
    let animation = decode_animation(&gif(5), AnimationLimits::default()).unwrap();
    assert_eq!(animation.frames(), 5);
    assert_eq!(animation.columns, 3);
    assert_eq!(animation.cell, Extent::new(2, 2));
    assert_eq!(animation.size, Extent::new(2, 2));
    assert_eq!(animation.texture.size, Extent::new(6, 4));
    assert_eq!(animation.delays_ms, [50; 5]);
    // The second frame is green, in the second cell of the first row.
    let at = |x: u32, y: u32| {
        let i = ((y * 6 + x) * 4) as usize;
        &animation.texture.pixels[i..i + 4]
    };
    assert_eq!(at(0, 0), [255, 0, 0, 255]);
    assert_eq!(at(2, 0), [0, 255, 0, 255]);
    assert_eq!(at(0, 2), [255, 255, 255, 255]);
}

#[test]
fn the_frames_past_the_limit_are_left_out_and_big_cells_shrink() {
    let limits = AnimationLimits {
        max_frames: 3,
        max_side: 4,
        ..AnimationLimits::default()
    };
    let animation = decode_animation(&gif(10), limits).unwrap();
    assert_eq!(animation.frames(), 3);
    // Two columns of 2 px would make 4 px: they fit; a smaller texture shrinks the cells.
    assert!(animation.texture.size.width <= 4 && animation.texture.size.height <= 4);
    let tiny = AnimationLimits {
        max_side: 3,
        ..limits
    };
    let small = decode_animation(&gif(4), tiny).unwrap();
    assert_eq!(small.cell, Extent::new(1, 1));
    assert_eq!(small.size, Extent::new(2, 2));
}

#[test]
fn the_frame_follows_the_delays_and_loops() {
    let delays = [100, 50, 200];
    assert_eq!(Animation::frame_at(&delays, 0), 0);
    assert_eq!(Animation::frame_at(&delays, 120), 1);
    assert_eq!(Animation::frame_at(&delays, 349), 2);
    assert_eq!(Animation::frame_at(&delays, 350), 0);
    assert_eq!(Animation::frame_at(&[0], 1000), 0);
}

#[test]
fn a_file_too_big_or_not_an_image_is_refused() {
    let limits = AnimationLimits {
        max_bytes: 10,
        ..AnimationLimits::default()
    };
    assert!(matches!(
        decode_animation(&gif(2), limits),
        Err(AnimationError::TooLarge)
    ));
    assert!(decode_animation(b"hello", AnimationLimits::default()).is_err());
}
