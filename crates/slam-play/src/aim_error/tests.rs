use slam_osu::judgement::{HitResult, ObjectRef};
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::textures::TextureId;
use slam_render::{Extent, Origin};

use super::*;

fn region(id: u32) -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(id),
        uv: UvRect::FULL,
        origin: Origin { x: 0, y: 0 },
        size: Extent::new(8, 8),
    }
}

fn textures() -> MeterTextures {
    MeterTextures {
        white: region(1),
        disc: region(2),
        gradient: region(3),
        triangle: region(4),
        outline: region(5),
    }
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

fn hit(time: f64, at: [f32; 2]) -> AimError {
    AimError {
        time,
        absolute: at,
        normalised: [-at[0], -at[1]],
    }
}

/// The middles of the sprites `view` draws at `time` once `map` took them, with the alpha.
fn drawn(view: &AimErrorView, map: &Affine, time: f64) -> Vec<([f32; 2], f32)> {
    let mut batch = SpriteBatch::with_capacity(MAX_AIM_METER_SPRITES);
    view.push(&mut batch, 1.0, map, time, &textures());
    batch.transform_from(0, map, [1.0; 4]);
    batch
        .vertices()
        .chunks(4)
        .map(|q| {
            let middle = [0, 1].map(|i| q.iter().map(|v| v.position[i]).sum::<f32>() / 4.0);
            (middle, q[0].colour[3])
        })
        .collect()
}

#[test]
fn a_hit_past_the_centre_is_up_to_the_right_of_it() {
    let at =
        |hit| relative_hit_position(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), hit, 20.0, 45.0);
    let d = std::f32::consts::FRAC_1_SQRT_2;
    // Overaimed, underaimed, and beside the way.
    assert!(near(at(Vec2::new(120.0, 0.0)), [d, -d]));
    assert!(near(at(Vec2::new(90.0, 0.0)), [-d / 2.0, d / 2.0]));
    assert!(near(at(Vec2::new(100.0, 20.0)), [d, d]));
    assert!(near(at(Vec2::new(100.0, 0.0)), [0.0, 0.0]));
}

#[test]
fn only_pressed_circles_and_heads_have_a_place() {
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:5\n\n[TimingPoints]\n0,1000,4,2,0,100,1,0\n\n\
        [HitObjects]\n100,100,1000,1,0\n200,100,1500,1,0\n256,192,2000,8,0,3000\n";
    let map = Beatmap::decode(text.as_bytes()).unwrap();
    let targets = HitErrorTargets::new(&map);
    let mut aim = AimErrorTargets::new(&map);
    let judged = |index, result| Judgement {
        object: ObjectRef {
            index,
            nested: None,
        },
        time: 1000.0,
        result,
        max_result: HitResult::Great,
        keeps_combo: false,
    };
    let radius = aim.radius;
    let press = |x: f32| Some(Vec2::new(x, 100.0));
    assert_eq!(aim.error(&judged(0, HitResult::Miss), &targets, None), None);
    // Without a circle before, both places are the same; a miss has one too.
    let first = aim
        .error(
            &judged(0, HitResult::Miss),
            &targets,
            press(100.0 + radius * 2.0),
        )
        .unwrap();
    assert!(near(first.absolute, [2.0, 0.0]));
    assert_eq!(first.normalised, first.absolute);
    let second = aim
        .error(
            &judged(1, HitResult::Great),
            &targets,
            press(200.0 - radius / 2.0),
        )
        .unwrap();
    assert!(near(second.absolute, [-0.5, 0.0]));
    let d = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
    assert!(near(second.normalised, [-d, d]));
    assert_eq!(
        aim.error(&judged(2, HitResult::Great), &targets, press(0.0)),
        None
    );
}

#[test]
fn hits_show_where_they_landed_and_fade() {
    let mut view = AimErrorView::new(AimLook::default());
    let behind = drawn(&view, &Affine::IDENTITY, 0.0).len();
    let mut ring = AimErrorRing::default();
    ring.push(hit(1000.0, [1.0, 0.0]));
    view.update(&ring, 0, 1100.0);
    let shown = drawn(&view, &Affine::IDENTITY, 1100.0);
    // The cross's two strokes, their straight parts on the edge of the disc.
    assert_eq!(shown.len(), behind + 6);
    let edge = [50.0 + 42.5, 50.0];
    assert!(
        shown
            .iter()
            .filter(|(at, a)| near(*at, edge) && *a > 0.99)
            .count()
            == 2
    );
    // Half way out, then gone.
    let shown = drawn(&view, &Affine::IDENTITY, 3600.0);
    let half = shown.iter().find(|(at, _)| near(*at, edge)).unwrap();
    // The average's cross is there by now, over the hit's.
    assert!((half.1 - 0.5).abs() < 0.01, "{half:?}");
    view.update(&ring, 0, 6101.0);
    assert_eq!(drawn(&view, &Affine::IDENTITY, 6101.0).len(), behind);
    // The first hit is the average; the next moves it by a tenth.
    assert!(near(view.average_at(9000.0), [0.425, 0.0]));
    ring.push(hit(9000.0, [0.0, 9.0]));
    view.update(&ring, 0, 9000.0);
    assert!(near(view.average_at(9800.0), [0.3825, 0.05]));
    assert!(near(view.markers[0].at, [0.0, 0.5]));
    // A restart clears it.
    ring.restart();
    view.update(&ring, 1, 0.0);
    assert_eq!((view.len, view.average_at(0.0)), (0, [0.0; 2]));
}

#[test]
fn over_thirty_hits_fade_the_oldest_quickly() {
    let mut view = AimErrorView::new(AimLook::default());
    let mut ring = AimErrorRing::default();
    for i in 0..32 {
        ring.push(hit(1000.0 + f64::from(i), [0.0; 2]));
    }
    view.update(&ring, 0, 1032.0);
    assert_eq!(view.len, 32);
    assert_eq!(view.markers[0].cut, Some(1031.0));
    assert_eq!(view.markers[1].cut, None);
    view.update(&ring, 0, 1332.0);
    assert_eq!(view.len, 31);
}

#[test]
fn the_absolute_meter_stays_upright_and_the_other_turns() {
    let mut ring = AimErrorRing::default();
    ring.push(hit(1000.0, [1.0, 0.0]));
    // A quarter turn clockwise, mirrored and stretched.
    let map = Affine {
        a: 0.0,
        b: -3.0,
        c: -2.0,
        d: 0.0,
        tx: 500.0,
        ty: 400.0,
    };
    let [cx, cy] = map.apply([50.0, 50.0]);
    let place = |normalised| {
        let mut view = AimErrorView::new(AimLook {
            normalised,
            ..AimLook::default()
        });
        let behind = drawn(&view, &map, 0.0).len();
        view.update(&ring, 0, 1100.0);
        // The straight part of the hit's first stroke.
        drawn(&view, &map, 1100.0)[behind - 6 + 1].0
    };
    assert!(near(place(false), [cx + 42.5 * 2.0, cy]));
    // Its place is mirrored and turned with the box.
    assert!(near(place(true), map.apply([50.0 - 42.5, 50.0])));
}

#[test]
fn drawing_the_most_hits_fits() {
    let mut view = AimErrorView::new(AimLook {
        normalised: true,
        ..AimLook::default()
    });
    let mut ring = AimErrorRing::default();
    for i in 0..100 {
        ring.push(hit(1000.0 + f64::from(i) * 0.1, [0.1, 0.2]));
        view.update(&ring, 0, 1010.0);
    }
    assert_eq!(view.len, MAX_MARKERS);
    let sprites = drawn(&view, &Affine::IDENTITY, 1100.0).len();
    assert_eq!(sprites, MAX_AIM_METER_SPRITES);
}
