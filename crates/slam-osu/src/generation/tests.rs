use super::*;

#[test]
fn length_fast_is_osutks_approximation() {
    let diagonal = length_fast(PLAYFIELD_SIZE);
    assert!((diagonal - 640.0).abs() < 2.0, "{diagonal}");
    assert_ne!(diagonal, 640.0);
}

#[test]
fn rotating_away_from_the_edge_turns_towards_the_middle() {
    // From the middle nothing turns.
    let relative = Vec2::new(100.0, 0.0);
    assert_eq!(rotate_away_from_edge(MIDDLE, relative, 0.5), relative);
    // At the left edge, heading left turns back.
    let turned = rotate_away_from_edge(Vec2::new(0.0, 192.0), Vec2::new(-100.0, 0.0), 0.5);
    assert!(turned.y.abs() > 1.0, "{turned:?}");
    assert!((turned.length() - 100.0).abs() < 1e-3);
}

#[test]
fn repositioned_objects_stay_inside_the_playfield() {
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:4\nSliderMultiplier:1.4\n\n\
                [TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n\
                10,10,1000,1,0\n500,380,1500,1,0\n20,370,2000,2,0,L|480:370,1,460\n\
                256,192,3000,1,0\n";
    let mut map = crate::Beatmap::decode(text.as_bytes()).unwrap();
    let mut infos = position_infos(&map.hit_objects);
    // Push every object far out.
    for info in &mut infos {
        info.distance_from_previous = 600.0;
    }
    reposition(&mut map.hit_objects, &infos);
    for object in &map.hit_objects {
        let r = object.defaults.radius() as f32;
        let p = object.position;
        assert!(p.x >= r - 1e-3 && p.x <= 512.0 - r + 1e-3, "{p:?}");
        assert!(p.y >= r - 1e-3 && p.y <= 384.0 - r + 1e-3, "{p:?}");
        if let OsuHitObjectKind::Slider(slider) = &object.kind {
            // The nested objects follow the slider.
            assert_eq!(slider.nested[0].position, p);
        }
    }
}
