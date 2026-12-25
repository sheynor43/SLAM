use super::*;

#[test]
fn the_pp_counts_the_object_that_ended_last_not_the_one_judged() {
    let judged = |index, nested, time| Judgement {
        object: slam_osu::judgement::ObjectRef { index, nested },
        time,
        result: HitResult::Great,
        max_result: HitResult::Great,
        keeps_combo: false,
    };
    // A slider until 3000 over three circles.
    let ends = [500.0, 3000.0, 1500.0, 2000.0, 2500.0];
    assert_eq!(ended_object(&judged(0, None, 510.0), &ends), 0);
    assert_eq!(ended_object(&judged(4, None, 2490.0), &ends), 4);
    // The slider's own end does not go back to its place.
    assert_eq!(ended_object(&judged(1, None, 3000.0), &ends), 4);
    // Its head comes while only the first has ended.
    assert_eq!(
        ended_object(&judged(1, Some(0), 1000.0), &[500.0, 3000.0]),
        0
    );
    assert_eq!(ended_object(&judged(0, Some(0), 100.0), &ends), 0);
}

#[test]
fn objects_are_kiai_by_the_effect_point_a_millisecond_after_their_start() {
    let map = Beatmap::decode(
        b"osu file format v14\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n999,-100,4,2,0,100,0,1\n2000,-100,4,2,0,100,0,0\n\n[HitObjects]\n100,100,997,1,0\n100,100,1500,1,0\n100,100,1999,1,0\n100,100,2500,1,0\n",
    )
    .unwrap();
    let kiai = KiaiObjects::new(&map);
    // 997 + 1 is still before kiai (from 999); 1999 + 1 is past it.
    assert_eq!(kiai.objects, [false, true, false, false]);
    // Out of kiai nothing is tracked, whatever the snapshot.
    assert!(!kiai.tracking(500.0, &PlaySnapshot::default()));
    // In kiai with nothing alive: nothing tracked.
    assert!(!kiai.tracking(1500.0, &PlaySnapshot::default()));
    let slider = |index: u32, tracking: bool| {
        let mut snapshot = PlaySnapshot::default();
        snapshot.sliders.push(
            slam_osu::rules::LiveSlider {
                index,
                tracking,
                press_time: None,
                head: None,
                tail: None,
                judgement: None,
                motion_theta: 0.0,
                pull_offset: Vec2::ZERO,
            },
            [],
        );
        snapshot
    };
    // A tracked kiai object: tracked; untracked, or not a kiai object: not.
    assert!(kiai.tracking(1500.0, &slider(1, true)));
    assert!(!kiai.tracking(1500.0, &slider(1, false)));
    assert!(!kiai.tracking(1500.0, &slider(0, true)));
    // Out of kiai even a tracked kiai object spews nothing.
    assert!(!kiai.tracking(2500.0, &slider(1, true)));
    // A spun kiai spinner.
    let mut spun = PlaySnapshot::default();
    spun.spinners.push(crate::spinners::SpinnerEntry {
        live: slam_osu::rules::LiveSpinner {
            index: 1,
            tracking: true,
            ..crate::spinners::EMPTY_LIVE
        },
        tick_fade: None,
        spm: 0.0,
    });
    assert!(kiai.tracking(1500.0, &spun));
}

#[test]
fn a_live_cursor_is_drawn_at_the_pointer() {
    let layout = PlayfieldLayout::new(1920.0, 1080.0);
    let pointer = Vec2::new(960.0, 540.0);
    let mut snapshot = PlaySnapshot {
        cursor: Vec2::new(10.0, 20.0),
        cursor_live: true,
        ..PlaySnapshot::default()
    };
    let at = cursor_position(&snapshot, &layout, Some(pointer));
    assert_eq!(at, layout.to_playfield(pointer));
    // Outside the window, or without a pointer: where the tick left it.
    assert_eq!(cursor_position(&snapshot, &layout, None), snapshot.cursor);
    // A mod or a pause moves it: the tick's position.
    snapshot.cursor_live = false;
    let at = cursor_position(&snapshot, &layout, Some(pointer));
    assert_eq!(at, snapshot.cursor);
}

#[test]
fn the_cursor_follows_the_pointer_only_while_gameplay_takes_its_moves() {
    use PlayState::*;
    for state in [Waiting, Playing, Failing, Passed] {
        assert!(state.cursor_follows_pointer(), "{state:?}");
    }
    for state in [Paused, Resuming, Failed, Results, Exited] {
        assert!(!state.cursor_follows_pointer(), "{state:?}");
    }
}
use slam_render::upload::LoadError;

#[test]
fn the_health_bar_waits_only_for_textures_still_uploading() {
    let region = AtlasRegion {
        texture: slam_render::textures::TextureId(1),
        origin: slam_render::Origin { x: 0, y: 0 },
        size: Extent::new(20, 40),
        uv: slam_render::atlas::UvRect::FULL,
    };
    let states = |list: &[TextureState]| {
        let (mut ready, mut pending) = (true, false);
        for state in list {
            health_sprite(*state, 1.0, &mut ready, &mut pending);
        }
        (ready, pending)
    };
    let failed = TextureState::Failed(LoadError::Decode);
    let ready = TextureState::Ready(region);
    // All ready: the skin's bar.
    assert_eq!(states(&[ready, ready]), (true, false));
    // One on its way: nothing yet.
    assert_eq!(
        states(&[ready, TextureState::Pending, failed]),
        (false, true)
    );
    // Done, one failed: the plain bar.
    assert_eq!(states(&[ready, failed]), (false, false));
}

#[test]
fn a_font_is_loaded_once_no_glyph_is_pending() {
    let region = AtlasRegion {
        texture: slam_render::textures::TextureId(1),
        origin: slam_render::Origin { x: 0, y: 0 },
        size: Extent::new(20, 40),
        uv: slam_render::atlas::UvRect::FULL,
    };
    let mut loaded = true;
    // Ready: a sprite at the file's density.
    let sprite = glyph_sprite(TextureState::Ready(region), 2.0, &mut loaded).unwrap();
    assert_eq!(sprite.size, Vec2::new(10.0, 20.0));
    // Failed: missing, but loaded.
    assert_eq!(
        glyph_sprite(TextureState::Failed(LoadError::Decode), 1.0, &mut loaded),
        None
    );
    assert!(loaded);
    // Pending: not loaded yet.
    assert_eq!(glyph_sprite(TextureState::Pending, 1.0, &mut loaded), None);
    assert!(!loaded);
    // A font none of whose glyphs the skins have is loaded and empty.
    let empty = FontRequests::default();
    let mut loaded = true;
    for r in &empty.glyphs {
        assert!(r.is_none());
        let _ = r.map(|r| glyph_sprite(TextureState::Pending, r.scale, &mut loaded));
    }
    assert!(loaded);
}

#[test]
fn the_cursor_flashes_red_for_a_second_after_a_blocked_press() {
    let mut snapshot = PlaySnapshot {
        time: 1000.0,
        ..PlaySnapshot::default()
    };
    assert_eq!(cursor_flash(&snapshot, 0), [1.0; 4]);
    snapshot.blocked_press = Some(1000.0);
    assert_eq!(cursor_flash(&snapshot, 0), [1.0, 0.0, 0.0, 1.0]);
    snapshot.time = 1100.0;
    let [r, g, b, a] = cursor_flash(&snapshot, 0);
    assert!(r == 1.0 && a == 1.0 && g == b && g > 0.5 && g < 1.0, "{g}");
    snapshot.time = 2000.0;
    assert_eq!(cursor_flash(&snapshot, 0), [1.0; 4]);
}

#[test]
fn target_practice_beats_only_with_its_metronome() {
    let map = Beatmap::decode(b"osu file format v14\n\n[HitObjects]\n256,192,1000,1,0\n").unwrap();
    let set = |metronome| {
        ModSet::new(vec![slam_osu::Mod::TargetPractice(
            slam_osu::mods::TargetPracticeSettings {
                seed: Some(1),
                metronome,
            },
        )])
        .unwrap()
    };
    let (beat, first) = practising::target_beat(&map, &set(true)).expect("a beat");
    assert!(beat.config().on);
    assert_eq!(first, 1000.0);
    assert!(practising::target_beat(&map, &set(false)).is_none());
    assert!(practising::target_beat(&map, &ModSet::default()).is_none());
}
