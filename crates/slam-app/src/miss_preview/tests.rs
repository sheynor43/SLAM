use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use slam_osu::replay::ReplayInput;
use slam_play::PlaySnapshot;
use slam_render::Limits;
use slam_text::FontRegistry;
use slam_ui::i18n::Localizer;

use super::*;
use crate::play::scene::{PlaySettings, Prepared, hud_labels, prepare};

fn prepared() -> Prepared {
    let map =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
    let localizer = Localizer::builtin().unwrap();
    prepare(
        &map,
        &PlaySettings::default(),
        Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        },
        Arc::new(FontRegistry::with_builtin()),
        &hud_labels(&localizer),
    )
    .unwrap()
}

#[test]
fn a_replay_plays_to_the_miss_and_keeps_the_window_around_it() {
    let p = prepared();
    let frames = ReplayInput::new(slam_osu::auto::generate(&p.beatmap, &p.mods));
    let miss = p.beatmap.hit_objects[1].start_time;
    let preview = capture(
        &p.beatmap,
        &p.mods,
        RulesProfile::Lazer,
        p.sounds,
        Some(frames),
        None,
        miss,
        1,
        &AtomicU64::new(1),
    );
    // Four seconds at 60 a second.
    assert!((235..=243).contains(&preview.len()), "{}", preview.len());
    let span = preview.span();
    assert!((span[0] + 2000.0).abs() < 20.0, "{span:?}");
    assert!((span[1] - 2000.0).abs() < 20.0, "{span:?}");
    // The replay's presses hit: the frames' Autoplay played the first object.
    let mut snapshot = PlaySnapshot::default();
    preview.write(span[1], &mut snapshot).unwrap();
    assert!(snapshot.hud.combo > 0);
    assert!(snapshot.hud.accuracy > 0.99);
}

#[test]
fn the_cursor_moves_between_kept_snapshots() {
    let p = prepared();
    let frames = ReplayInput::new(slam_osu::auto::generate(&p.beatmap, &p.mods));
    let miss = p.beatmap.hit_objects[1].start_time;
    let preview = capture(
        &p.beatmap,
        &p.mods,
        RulesProfile::Lazer,
        p.sounds,
        Some(frames),
        None,
        miss,
        1,
        &AtomicU64::new(1),
    );
    let mut a = PlaySnapshot::default();
    let mut b = PlaySnapshot::default();
    let mut c = PlaySnapshot::default();
    // Somewhere the cursor travels: a slider's body.
    let first = p.beatmap.hit_objects[0].start_time - miss + 100.0;
    let now_a = preview.write(first, &mut a).unwrap();
    let now_b = preview.write(first + 5.0, &mut b).unwrap();
    let now_c = preview.write(first + 10.0, &mut c).unwrap();
    assert!(now_a < now_b && now_b < now_c);
    let moved = |x: &PlaySnapshot, y: &PlaySnapshot| {
        (x.cursor.x - y.cursor.x).abs() + (x.cursor.y - y.cursor.y).abs()
    };
    assert!(moved(&a, &c) > 0.0);
    assert!(moved(&a, &b) < moved(&a, &c));
}

#[test]
fn autoplay_plays_without_a_replay() {
    let localizer = Localizer::builtin().unwrap();
    let map =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
    let settings = PlaySettings {
        mods: mods_of(None, &["AT".to_owned()]).unwrap(),
        ..PlaySettings::default()
    };
    let p = prepare(
        &map,
        &settings,
        Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        },
        Arc::new(FontRegistry::with_builtin()),
        &hud_labels(&localizer),
    )
    .unwrap();
    let miss = p.beatmap.hit_objects[1].start_time;
    let preview = capture(
        &p.beatmap,
        &p.mods,
        RulesProfile::Lazer,
        p.sounds,
        None,
        None,
        miss,
        1,
        &AtomicU64::new(1),
    );
    let mut snapshot = PlaySnapshot::default();
    preview.write(preview.span()[1], &mut snapshot).unwrap();
    assert!(snapshot.hud.combo > 0);
}

#[test]
fn a_miss_near_the_end_stops_where_the_play_does() {
    let p = prepared();
    let frames = ReplayInput::new(slam_osu::auto::generate(&p.beatmap, &p.mods));
    let last = p.beatmap.hit_objects.last().unwrap().start_time;
    let started = std::time::Instant::now();
    let preview = capture(
        &p.beatmap,
        &p.mods,
        RulesProfile::Lazer,
        p.sounds,
        Some(frames),
        None,
        last,
        1,
        &AtomicU64::new(1),
    );
    assert!(!preview.is_empty());
    assert!(preview.span()[1] < 2000.0);
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}

#[test]
fn a_preview_nobody_wants_stops_with_nothing() {
    let p = prepared();
    let frames = ReplayInput::new(slam_osu::auto::generate(&p.beatmap, &p.mods));
    let miss = p.beatmap.hit_objects[1].start_time;
    let preview = capture(
        &p.beatmap,
        &p.mods,
        RulesProfile::Lazer,
        p.sounds,
        Some(frames),
        None,
        miss,
        1,
        &AtomicU64::new(2),
    );
    assert!(preview.is_empty());
}

/// A practiced attempt's replay begins where practice started it: the preview starts the
/// play there too, so the objects before it count as gone and those after are hit.
#[test]
fn a_practiced_attempts_replay_plays_from_where_practice_started_it() {
    let p = prepared();
    let from = p.beatmap.hit_objects[1].start_time - 200.0;
    let frames: Vec<_> = slam_osu::auto::generate(&p.beatmap, &p.mods)
        .into_iter()
        .filter(|frame| frame.time >= from)
        .collect();
    let miss = p.beatmap.hit_objects[2].start_time;
    let run = |start: Option<f64>| {
        let p = prepared();
        capture(
            &p.beatmap,
            &p.mods,
            RulesProfile::Lazer,
            p.sounds,
            Some(ReplayInput::new(frames.iter().copied())),
            start,
            miss,
            1,
            &AtomicU64::new(1),
        )
    };
    let practiced = run(Some(from));
    let mut snapshot = PlaySnapshot::default();
    practiced.write(practiced.span()[1], &mut snapshot).unwrap();
    assert!(snapshot.hud.accuracy > 0.99, "{}", snapshot.hud.accuracy);
    // From the start, the objects before the replay's first frame are missed.
    let whole = run(None);
    whole.write(whole.span()[1], &mut snapshot).unwrap();
    assert!(snapshot.hud.accuracy < 0.99, "{}", snapshot.hud.accuracy);
}
