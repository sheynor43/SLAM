use super::*;

fn strip(width: f32) -> Rect {
    Rect {
        x: 100.0,
        y: 200.0,
        width,
        height: 132.0,
    }
}

fn within(rect: &Rect, centre: [f32; 2], size: [f32; 2]) -> bool {
    centre[0] - size[0] / 2.0 >= rect.x
        && centre[1] - size[1] / 2.0 >= rect.y
        && centre[0] + size[0] / 2.0 <= rect.x + rect.width
        && centre[1] + size[1] / 2.0 <= rect.y + rect.height
}

#[test]
fn every_piece_of_the_layout_lies_in_a_strip_of_the_card_width() {
    // Narrowest card, and a wide one, at the reference height and at twice it.
    for (width, height) in [(468.0, 132.0), (700.0, 132.0), (936.0, 264.0)] {
        let rect = Rect {
            height,
            ..strip(width)
        };
        let u = height / 132.0;
        for n in 0..2 {
            let size = [CIRCLE * APPROACH * u; 2];
            assert!(within(&rect, circle_centre(&rect, n), size), "{n}");
        }
        for n in 0..4 {
            let size = JUDGEMENT_BOX.map(|b| b * u);
            assert!(within(&rect, judgement_centre(&rect, n), size), "{n}");
        }
        for n in 0..TRAIL_PARTS {
            assert!(
                within(&rect, trail_centre(&rect, n), [TRAIL_BOX * u; 2]),
                "{n}"
            );
        }
        assert!(within(&rect, cursor_centre(&rect), [CURSOR_BOX * u; 2]));
    }
}

#[test]
fn the_pieces_keep_apart_on_the_narrowest_strip() {
    let rect = strip(468.0);
    // The circles do not overlap; the judgements stay right of the second circle and left
    // of the trail.
    let gap = circle_centre(&rect, 1)[0] - circle_centre(&rect, 0)[0];
    assert!(gap > CIRCLE);
    let circle2_right = circle_centre(&rect, 1)[0] + CIRCLE / 2.0;
    let widest_right = judgement_centre(&rect, 1)[0] + JUDGEMENT_BOX[0] / 2.0;
    for n in 0..4 {
        assert!(judgement_centre(&rect, n)[0] - JUDGEMENT_BOX[0] / 2.0 > circle2_right);
    }
    assert!(widest_right < trail_centre(&rect, 0)[0]);
    // The trail climbs towards the cursor, which is its last stop.
    for n in 1..TRAIL_PARTS {
        assert!(trail_centre(&rect, n)[0] > trail_centre(&rect, n - 1)[0]);
        assert!(trail_centre(&rect, n)[1] < trail_centre(&rect, n - 1)[1]);
    }
    assert!(cursor_centre(&rect)[0] > trail_centre(&rect, TRAIL_PARTS - 1)[0]);
}

#[test]
fn an_image_fits_its_box_keeping_its_proportions() {
    assert_eq!(fitted([100.0, 50.0], [20.0, 20.0]), [20.0, 10.0]);
    assert_eq!(fitted([10.0, 40.0], [20.0, 20.0]), [5.0, 20.0]);
    assert_eq!(fitted([0.0, 40.0], [20.0, 20.0]), [0.0, 0.0]);
}

fn ready(side: f32) -> Option<Ready> {
    Some(Ready {
        texture: slam_render::textures::TextureId(3),
        uv: slam_render::atlas::UvRect::FULL,
        size: [side, side],
    })
}

fn full() -> Resolved {
    Resolved {
        circle: ready(128.0),
        overlay: ready(128.0),
        approach: ready(128.0),
        digits: [ready(40.0), ready(40.0)],
        judgements: [ready(90.0); 4],
        cursor: ready(64.0),
        middle: ready(16.0),
        trail: ready(64.0),
    }
}

fn placement(content_y: f32, opacity: f32) -> StripPlacement {
    StripPlacement {
        row: 0,
        rect: strip(468.0),
        content: Rect {
            x: 0.0,
            y: content_y,
            width: 2000.0,
            height: 2000.0,
        },
        opacity,
        hovered: false,
    }
}

fn drawn(placement: &StripPlacement, skin: &PreviewSkin, images: &Resolved) -> usize {
    let mut shapes = ShapeBatch::with_capacity(MAX_PREVIEW_SHAPES);
    draw(&mut shapes, placement, skin, images);
    shapes.len()
}

#[test]
fn a_full_set_of_images_is_drawn_within_the_shape_budget() {
    let skin = PreviewSkin {
        loaded: true,
        combo: [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]],
        ..PreviewSkin::default()
    };
    // Approach, two circles with overlay and number, four judgements, the trail, and the
    // cursor with its middle.
    let all = 1 + 2 * 3 + 4 + TRAIL_PARTS + 2;
    assert_eq!(all, MAX_PREVIEW_SHAPES);
    assert_eq!(drawn(&placement(0.0, 1.0), &skin, &full()), all);
    // A missing image leaves only its own sprites out.
    let no_cursor = Resolved {
        cursor: None,
        middle: None,
        ..full()
    };
    assert_eq!(drawn(&placement(0.0, 1.0), &skin, &no_cursor), all - 2);
    let no_trail = Resolved {
        trail: None,
        ..full()
    };
    assert_eq!(
        drawn(&placement(0.0, 1.0), &skin, &no_trail),
        all - TRAIL_PARTS
    );
    assert_eq!(drawn(&placement(0.0, 1.0), &skin, &Resolved::default()), 0);
}

#[test]
fn nothing_is_drawn_when_faded_out_and_a_partly_scrolled_strip_is_drawn_for_the_clip() {
    let skin = PreviewSkin {
        loaded: true,
        ..PreviewSkin::default()
    };
    let images = full();
    assert!(drawn(&placement(0.0, 1.0), &skin, &images) > 0);
    // The list's top is below the strip's top: part of it is under the header; the layer's
    // clip cuts it, the sprites are all written.
    assert_eq!(
        drawn(&placement(250.0, 1.0), &skin, &images),
        drawn(&placement(0.0, 1.0), &skin, &images)
    );
    assert_eq!(drawn(&placement(0.0, 0.0), &skin, &images), 0);
    // An unanswered skin draws nothing through the view either.
    let mut view = PreviewView::new(None, None);
    let mut shapes = ShapeBatch::with_capacity(MAX_PREVIEW_SHAPES);
    view.advance(
        0,
        0,
        PreviewSkin::default(),
        &slam_ui::theme::Theme::default(),
    );
    view.push(&mut shapes, &placement(0.0, 1.0));
    assert_eq!(shapes.len(), 0);
}

fn rig() -> (
    PreviewLink,
    rtrb::Consumer<Command>,
    rtrb::Producer<Reply>,
    CursorShown,
) {
    let (commands, commands_rx) = rtrb::RingBuffer::new(RING);
    let (replies_tx, replies) = rtrb::RingBuffer::new(4);
    let shown = CursorShown::default();
    let link = PreviewLink {
        commands,
        replies,
        thread: std::thread::current(),
        shown: shown.share(),
        seq: 0,
        generation: 0,
        loading: false,
        asked: None,
        published: None,
        current: PreviewSkin::default(),
        retiring: [None; MAX_PREVIEW_TEXTURES as usize],
    };
    (link, commands_rx, replies_tx, shown)
}

fn wish(name: &str) -> Arc<PreviewWish> {
    Arc::new(PreviewWish {
        skin: Some(Arc::from(Path::new(name))),
        profile_name: None,
        profile: None,
    })
}

fn requests() -> TextureRequests {
    let limits = slam_render::hal::Limits {
        max_texture_size: 1024,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    texture_loader(&TextureLoaderConfig {
        max_textures: MAX_PREVIEW_TEXTURES,
        request_capacity: 512,
        ..TextureLoaderConfig::new(limits)
    })
    .unwrap()
    .0
}

#[test]
fn the_next_set_loads_over_the_current_set_and_retires_it_after_ack() {
    let mut requests = requests();
    let (mut link, mut commands, mut replies, shown) = rig();
    let (a, b, c) = (wish("a"), wish("b"), wish("c"));
    link.tick(Some(&a));
    let Ok(Command::Load { generation, .. }) = commands.pop() else {
        panic!("first load")
    };
    let handle = requests
        .load(vec![0], slam_render::upload::TextureKind::Standalone)
        .unwrap();
    let first = PreviewSkin {
        loaded: true,
        circle: Some(SkinImage { handle, scale: 1.0 }),
        ..PreviewSkin::default()
    };
    replies
        .push(Reply {
            generation,
            skin: first,
        })
        .ok()
        .unwrap();
    assert_eq!(link.tick(Some(&a)), first);
    assert!(commands.pop().is_err());

    assert_eq!(link.tick(Some(&b)), first);
    let Ok(Command::Load { generation, .. }) = commands.pop() else {
        panic!("replacement load")
    };
    let second = PreviewSkin {
        combo: [[0.5; 4]; 2],
        ..first
    };
    let new_handle = requests
        .load(vec![1], slam_render::upload::TextureKind::Standalone)
        .unwrap();
    let second = PreviewSkin {
        circle: Some(SkinImage {
            handle: new_handle,
            scale: 1.0,
        }),
        ..second
    };
    replies
        .push(Reply {
            generation,
            skin: second,
        })
        .ok()
        .unwrap();
    assert_eq!(link.tick(Some(&b)), second);
    let replaced = link.seq();
    assert_eq!(link.retiring(), 1);
    shown.set(replaced.wrapping_sub(1));
    assert_eq!(link.tick(Some(&c)), second);
    assert!(commands.pop().is_err());
    shown.set(replaced);
    assert_eq!(link.tick(Some(&c)), second);
    assert!(matches!(commands.pop(), Ok(Command::Release(h)) if h == handle));
    assert!(matches!(commands.pop(), Ok(Command::Load { .. })));
}

#[test]
fn the_draw_side_waits_for_uploads_and_acks_only_after_the_fade() {
    let first = PreviewSkin {
        loaded: true,
        combo: [[1.0; 4]; 2],
        ..PreviewSkin::default()
    };
    let next = PreviewSkin {
        combo: [[0.5; 4]; 2],
        ..first
    };
    let mut motion = PreviewMotion {
        active: first,
        ..PreviewMotion::default()
    };
    assert!(!motion.advance(10, next, false, 100));
    assert_eq!(motion.active, first);
    assert!(motion.incoming.is_none());
    assert!(!motion.advance(20, next, true, 100));
    assert!(!motion.advance(70, next, true, 100));
    assert_eq!(motion.mix, 0.5);
    assert!(motion.advance(120, next, true, 100));
    assert_eq!(motion.active, next);
    assert!(motion.incoming.is_none());
}

#[test]
fn closing_the_panel_releases_the_images_once_drawn_without_them() {
    let mut requests = requests();
    let (mut link, mut commands, mut replies, shown) = rig();
    let a = wish("a");
    link.tick(Some(&a));
    let Ok(Command::Load { generation, .. }) = commands.pop() else {
        panic!("a load was asked for");
    };
    let handle = requests
        .load(vec![0], slam_render::upload::TextureKind::Standalone)
        .unwrap();
    let skin = PreviewSkin {
        loaded: true,
        approach: Some(SkinImage { handle, scale: 2.0 }),
        ..PreviewSkin::default()
    };
    replies.push(Reply { generation, skin }).ok().unwrap();
    assert_eq!(link.tick(Some(&a)), skin);
    assert_eq!(link.tick(None), PreviewSkin::default());
    let released_at = link.seq();
    link.tick(None);
    assert!(commands.pop().is_err());
    shown.set(released_at);
    link.tick(None);
    assert!(matches!(commands.pop(), Ok(Command::Release(h)) if h == handle));
    // Opened again: the images load anew.
    link.tick(Some(&a));
    assert!(matches!(commands.pop(), Ok(Command::Load { .. })));
}

#[test]
fn an_answer_for_a_wish_given_up_is_released_unseen() {
    let mut requests = requests();
    let (mut link, mut commands, mut replies, _shown) = rig();
    let a = wish("a");
    link.tick(Some(&a));
    let Ok(Command::Load { generation, .. }) = commands.pop() else {
        panic!("a load was asked for");
    };
    // The panel closes before the answer comes.
    link.tick(None);
    let handle = requests
        .load(vec![0], slam_render::upload::TextureKind::Standalone)
        .unwrap();
    let skin = PreviewSkin {
        loaded: true,
        circle: Some(SkinImage { handle, scale: 1.0 }),
        ..PreviewSkin::default()
    };
    replies.push(Reply { generation, skin }).ok().unwrap();
    assert_eq!(link.tick(None), PreviewSkin::default());
    assert!(matches!(commands.pop(), Ok(Command::Release(h)) if h == handle));
}

#[test]
fn the_default_skin_alone_gives_a_full_set_of_images() {
    let Ok(dir) = crate::default_skin::dir() else {
        return;
    };
    let default = Skin::load_default(&dir).unwrap();
    let chain = SkinChain::new(None, default);
    let mut requests = requests();
    let skin = load_chain(&mut requests, &chain);
    assert!(skin.loaded);
    assert!(skin.circle.is_some() && skin.overlay.is_some() && skin.approach.is_some());
    assert!(skin.digits.iter().all(Option::is_some));
    assert!(skin.judgements.iter().all(Option::is_some));
    assert!(skin.cursor.is_some());
    // The default skin's combo colours, opaque.
    assert!(skin.combo.iter().all(|c| c[3] == 1.0));
    assert_eq!(skin.handles().count(), skin.images().count());
}

#[test]
fn the_circle_alone_stands_at_its_place_with_the_approach_circle_round_it() {
    let images = Resolved {
        circle: ready(128.0),
        overlay: ready(128.0),
        approach: ready(128.0),
        digits: [ready(40.0), ready(40.0)],
        judgements: [ready(10.0); 4],
        cursor: ready(10.0),
        ..Resolved::default()
    };
    let at = CirclePlace {
        centre: [300.0, 400.0],
        diameter: 64.0,
        approach: 1.5,
        approach_alpha: 1.0,
        opacity: 1.0,
    };
    let mut shapes = ShapeBatch::with_capacity(16);
    draw_circle(&mut shapes, &at, &PreviewSkin::default(), &images, 1.0);
    // Circle, overlay, the number 1 and the approach circle: nothing of the strip's rest.
    assert_eq!(shapes.len(), 4);
    let xs = shapes.vertices().iter().map(|v| v.position[0]);
    let (left, right) = xs.fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
    assert!((left - (300.0 - 48.0)).abs() < 0.5, "{left}");
    assert!((right - (300.0 + 48.0)).abs() < 0.5, "{right}");
}
