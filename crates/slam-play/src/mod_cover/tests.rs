use super::*;
use slam_render::atlas::UvRect;
use slam_render::hal::Origin;
use slam_render::textures::TextureId;

fn region() -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(1),
        origin: Origin { x: 0, y: 0 },
        size: Extent::new(4, 4),
        uv: UvRect::FULL,
    }
}

fn frame(time: f64) -> CoverFrame {
    CoverFrame {
        time,
        cursor: Vec2::new(256.0, 192.0),
        combo: 0,
        is_break_time: false,
        health: 1.0,
        slider_held: false,
        restarts: 0,
        playfield_scale: 1.0,
    }
}

fn layout() -> PlayfieldLayout {
    PlayfieldLayout::linear(1.0, [1024.0, 768.0])
}

#[test]
fn the_mask_is_clear_inside_and_black_at_the_edge() {
    let image = flashlight_image();
    let side = MASK_SIDE as usize;
    let alpha = |x: usize, y: usize| image.pixels[(y * side + x) * 4 + 3];
    assert_eq!(alpha(side / 2, side / 2), 0);
    assert_eq!(alpha(0, 0), u8::MAX);
    assert_eq!(alpha(0, side / 2), u8::MAX);
    // Just inside the radius it is still clear.
    let inner = ((side as f32 / 2.0 - 1.0) / SMOOTHNESS) as usize;
    assert_eq!(alpha(side / 2 + inner - 2, side / 2), 0);
}

#[test]
fn the_flashlight_shrinks_with_the_combo_at_stables_speed() {
    let mut light = Flashlight::new(FlashlightSettings::default());
    let layout = layout();
    light.update(&layout, &frame(0.0));
    assert_eq!(light.size(), 125.0);
    let combo = CoverFrame {
        combo: 100,
        ..frame(0.0)
    };
    // 125 × 0.8125 = 101.5625 is 23.4375 osu!pixels away: 100 ms at 0.234375 a ms.
    light.update(
        &layout,
        &CoverFrame {
            time: 50.0,
            ..combo
        },
    );
    assert!(
        (light.size() - (125.0 - 11.71875)).abs() < 1e-3,
        "{}",
        light.size()
    );
    light.update(
        &layout,
        &CoverFrame {
            time: 200.0,
            ..combo
        },
    );
    assert_eq!(light.size(), 101.5625);
    let settings = FlashlightSettings {
        combo_based_size: false,
        size_multiplier: 2.0,
        ..FlashlightSettings::default()
    };
    assert_eq!(Flashlight::new(settings).target_size(300, false), 250.0);
    assert_eq!(Flashlight::new(settings).target_size(300, true), 625.0);
}

#[test]
fn the_flashlight_grows_in_breaks_and_shrinks_after_the_fade() {
    let mut light = Flashlight::new(FlashlightSettings::default());
    let layout = layout();
    let in_break = CoverFrame {
        is_break_time: true,
        ..frame(0.0)
    };
    // It grows from its size at no combo.
    light.update(
        &layout,
        &CoverFrame {
            time: -1000.0,
            ..in_break
        },
    );
    assert_eq!(light.size(), 125.0);
    light.update(&layout, &in_break);
    assert_eq!(light.size(), 312.5);
    light.update(&layout, &frame(100.0));
    // The break's fade out runs first.
    light.update(&layout, &frame(100.0 + BREAK_FADE_DURATION - 1.0));
    assert_eq!(light.size(), 312.5);
    light.update(&layout, &frame(100.0 + BREAK_FADE_DURATION + 10.0));
    assert!(light.size() < 312.5);
    // A combo change in the fade sizes it by the combo at once.
    let mut light = Flashlight::new(FlashlightSettings::default());
    light.update(
        &layout,
        &CoverFrame {
            time: -1000.0,
            ..in_break
        },
    );
    light.update(&layout, &in_break);
    light.update(&layout, &frame(100.0));
    let combo = CoverFrame {
        combo: 1,
        ..frame(110.0)
    };
    light.update(&layout, &combo);
    assert!(light.size() < 312.5);
}

#[test]
fn the_flashlight_eases_after_the_cursor_only_when_it_moves() {
    let mut light = Flashlight::new(FlashlightSettings::default());
    let layout = layout();
    light.update(&layout, &frame(0.0));
    assert_eq!(light.position(), Some([256.0, 192.0]));
    let moved = CoverFrame {
        cursor: Vec2::new(356.0, 192.0),
        ..frame(60.0)
    };
    light.update(&layout, &moved);
    // Half the follow delay with Easing.Out: 0.5 × (2 − 0.5) = 0.75 of the way.
    assert_eq!(light.position(), Some([331.0, 192.0]));
    light.update(
        &layout,
        &CoverFrame {
            time: 1000.0,
            ..moved
        },
    );
    assert_eq!(light.position(), Some([331.0, 192.0]));
    let held = CoverFrame {
        slider_held: true,
        ..frame(1100.0)
    };
    light.update(&layout, &held);
    assert_eq!(light.dim(), SLIDER_DIM);
}

#[test]
fn the_flashlight_covers_the_window_around_the_light() {
    let mut light = Flashlight::new(FlashlightSettings::default());
    let layout = layout();
    light.update(&layout, &frame(0.0));
    let white = region();
    let mut batch = SpriteBatch::new();
    let textures = CoverTextures {
        white,
        mask: Some(white),
    };
    light.push(&mut batch, &layout, textures);
    assert_eq!(batch.len(), 5);
    assert!(batch.len() <= MAX_COVER_SPRITES);
}

fn blinds_map() -> Beatmap {
    let osu = "osu file format v14\n\n[Difficulty]\nApproachRate:5\n\n[Events]\n2,5000,8000\n\n[HitObjects]\n256,192,2000,1,0\n256,192,10000,1,0\n";
    Beatmap::decode(osu.as_bytes()).unwrap()
}

#[test]
fn blinds_close_after_the_first_object_appears_and_open_for_breaks() {
    let blinds = Blinds::new(&blinds_map());
    // AR5 preempts 1200 ms: the blinds close from 800 + 250 ms.
    assert_eq!(blinds.break_multiplier_at(1000.0), 0.0);
    assert!(blinds.break_multiplier_at(1100.0) > 0.0);
    assert_eq!(blinds.break_multiplier_at(1050.0 + SHUT_DURATION), 1.0);
    // They open from 500 ms before the break and close 250 ms after it.
    assert_eq!(blinds.break_multiplier_at(4500.0), 1.0);
    assert!(blinds.break_multiplier_at(4800.0) < 1.0);
    assert_eq!(blinds.break_multiplier_at(8000.0), 0.0);
    assert_eq!(blinds.break_multiplier_at(8250.0), 0.0);
    assert!(blinds.break_multiplier_at(8300.0) > 0.0);
}

#[test]
fn blinds_follow_the_health_and_meet_at_full_health() {
    let mut blinds = Blinds::new(&blinds_map());
    blinds.update(&frame(4000.0));
    assert_eq!(blinds.gap(), 1.0);
    let lower = CoverFrame {
        health: 0.5,
        ..frame(4010.0)
    };
    blinds.update(&lower);
    assert_eq!(blinds.gap(), 1.0);
    blinds.update(&CoverFrame {
        time: 4110.0,
        ..lower
    });
    let halfway = blinds.gap();
    assert!(
        halfway < 1.0 && halfway > adjustment_curve(0.5),
        "{halfway}"
    );
    blinds.update(&CoverFrame {
        time: 4300.0,
        ..lower
    });
    assert_eq!(blinds.gap(), adjustment_curve(0.5));
    let mut batch = SpriteBatch::new();
    blinds.push(&mut batch, &layout(), region());
    assert_eq!(batch.len(), MAX_COVER_SPRITES);
}

#[test]
fn the_cover_follows_the_mods() {
    let map = blinds_map();
    let mods = |acronym: &str| ModSet::new(vec![Mod::from_acronym(acronym)]).unwrap();
    assert!(matches!(
        ModCover::new(&map, &mods("FL")),
        ModCover::Flashlight(_)
    ));
    assert!(matches!(
        ModCover::new(&map, &mods("BL")),
        ModCover::Blinds(_)
    ));
    assert!(matches!(ModCover::new(&map, &mods("HD")), ModCover::None));
}
