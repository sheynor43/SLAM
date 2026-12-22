//! The combo break sound (lazer's `ComboEffects`).

mod common;

use std::sync::Arc;

use common::skin::SampleDir;
use common::skin::hitsounds;
use slam_audio::{PlayError, Sample, VoiceGroup, VoiceId, VoiceParams};
use slam_osu::{Beatmap, ModSet};
use slam_play::gameplay_sounds::{GameplaySounds, SoundSettings, VoiceSink};
use slam_play::{SampleCache, SampleSkins, combo_burst::ComboBurstSamples};
use slam_skin::{Skin, SkinChain};

slam_testkit::install_counting_allocator!();

const MAP: &str = "osu file format v14

[Difficulty]
OverallDifficulty:5

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
64,192,1000,1,0
";

/// Counts the combo break sounds; nothing else plays here.
#[derive(Default)]
struct Sink {
    plays: u64,
    full: bool,
    last_sample: Option<Arc<Sample>>,
}

impl VoiceSink for Sink {
    fn play_voice(
        &mut self,
        sample: &Arc<Sample>,
        params: VoiceParams,
    ) -> Result<VoiceId, PlayError> {
        if self.full {
            return Err(PlayError::QueueFull);
        }
        // Under the effects volume, centred, as it is (ADR-0046).
        assert_eq!(params.group, VoiceGroup::Effects);
        assert_eq!((params.gain, params.balance, params.rate), (1.0, 0.0, 1.0));
        assert!(!params.looping);
        self.plays += 1;
        self.last_sample = Some(sample.clone());
        Ok(VoiceId::from_play(self.plays))
    }

    fn stop_voice(&mut self, _: VoiceId) -> Result<(), PlayError> {
        Ok(())
    }

    fn set_voice_balance(&mut self, _: VoiceId, _: f32) -> Result<(), PlayError> {
        unreachable!()
    }

    fn set_voice_gain(&mut self, _: VoiceId, _: f32, _: f64) -> Result<(), PlayError> {
        unreachable!()
    }

    fn set_voice_rate(&mut self, _: VoiceId, _: f64) -> Result<(), PlayError> {
        unreachable!()
    }
}

#[test]
fn combo_burst_sounds_follow_milestones_and_the_setting() {
    let dir = SampleDir::new(&["comboburst.wav"]);
    let chain = SkinChain::new(None, Skin::load(&dir.0).unwrap());
    let skins = SampleSkins {
        beatmap: None,
        chain: &chain,
    };
    let mut cache = SampleCache::new(48_000, 2);
    let mut sound = sounds(false, false)
        .with_combo_burst_samples(ComboBurstSamples::load(skins, &mut cache, true));
    let mut sink = Sink::default();
    slam_testkit::assert_no_alloc(|| {
        for (old, new) in [(29, 30), (30, 30), (30, 31), (59, 60), (60, 0), (29, 30)] {
            sound.combo_changed(old, new, 100.0, &mut sink);
        }
    });
    assert_eq!(sink.plays, 3);
    let mut disabled = sounds(false, false)
        .with_combo_burst_samples(ComboBurstSamples::load(skins, &mut cache, false));
    assert!(sound.replace_samples(&mut disabled, &mut sink));
    sound.combo_changed(59, 60, 200.0, &mut sink);
    assert_eq!(sink.plays, 3);
}

#[test]
fn combo_burst_custom_sound_counts_are_independent_of_image_milestones() {
    let dir = SampleDir::new(&["comboburst-0.wav", "comboburst-1.wav", "comboburst.wav"]);
    std::fs::write(
        dir.0.join("skin.ini"),
        "[General]\nCustomComboBurstSounds: 50,175\n",
    )
    .unwrap();
    let chain = SkinChain::new(None, Skin::load(&dir.0).unwrap());
    let skins = SampleSkins {
        beatmap: None,
        chain: &chain,
    };
    let mut cache = SampleCache::new(48_000, 2);
    let samples = ComboBurstSamples::load(skins, &mut cache, true);
    let first = cache.get(&dir.0.join("comboburst-0.wav")).unwrap();
    let second = cache.get(&dir.0.join("comboburst-1.wav")).unwrap();
    let mut sound = sounds(false, false).with_combo_burst_samples(samples);
    let mut sink = Sink::default();
    sound.combo_changed(29, 30, 100.0, &mut sink);
    assert_eq!(sink.plays, 0);
    sound.combo_changed(49, 50, 200.0, &mut sink);
    assert!(Arc::ptr_eq(sink.last_sample.as_ref().unwrap(), &first));
    sound.combo_changed(174, 175, 300.0, &mut sink);
    assert!(Arc::ptr_eq(sink.last_sample.as_ref().unwrap(), &second));
    sound.combo_changed(175, 0, 400.0, &mut sink);
    sound.combo_changed(49, 50, 500.0, &mut sink);
    assert_eq!(sink.plays, 3);
    assert!(Arc::ptr_eq(sink.last_sample.as_ref().unwrap(), &first));
}

#[test]
fn combo_burst_sound_provider_respects_the_beatmap_hitsounds_setting() {
    let user = SampleDir::new(&["comboburst.wav"]);
    let builtin = SampleDir::new(&["comboburst-0.wav"]);
    let beatmap = SampleDir::new(&["comboburst-0.wav"]);
    std::fs::write(
        beatmap.0.join("skin.ini"),
        "[General]\nCustomComboBurstSounds:50\n",
    )
    .unwrap();
    let beatmap_skin = Skin::load(&beatmap.0).unwrap();
    let chain = SkinChain::new(
        Some(Skin::load(&user.0).unwrap()),
        Skin::load(&builtin.0).unwrap(),
    )
    .with_beatmap(Some(Skin::load(&beatmap.0).unwrap()));
    let mut cache = SampleCache::new(48_000, 2);
    let user_sample = cache.get(&user.0.join("comboburst.wav")).unwrap();
    let map_sample = cache.get(&beatmap.0.join("comboburst-0.wav")).unwrap();
    let skins = SampleSkins {
        beatmap: None,
        chain: &chain,
    };
    let mut sound = sounds(false, false)
        .with_combo_burst_samples(ComboBurstSamples::load(skins, &mut cache, true));
    let mut sink = Sink::default();
    sound.combo_changed(29, 30, 100.0, &mut sink);
    assert!(Arc::ptr_eq(
        sink.last_sample.as_ref().unwrap(),
        &user_sample
    ));
    sound.combo_changed(49, 50, 200.0, &mut sink);
    assert_eq!(sink.plays, 1);
    let mut reskin = sounds(false, false).with_combo_burst_samples(ComboBurstSamples::load(
        SampleSkins {
            beatmap: Some(&beatmap_skin),
            chain: &chain,
        },
        &mut cache,
        true,
    ));
    assert!(sound.replace_samples(&mut reskin, &mut sink));
    sound.combo_changed(29, 30, 300.0, &mut sink);
    assert_eq!(sink.plays, 1);
    sound.combo_changed(49, 50, 400.0, &mut sink);
    assert!(Arc::ptr_eq(sink.last_sample.as_ref().unwrap(), &map_sample));
}

fn sounds(always_play_first: bool, sample: bool) -> GameplaySounds {
    let map = Beatmap::decode(MAP.as_bytes()).unwrap();
    let (hitsounds, _) = hitsounds(&map, &[]);
    let settings = SoundSettings {
        always_play_first_combo_break: always_play_first,
        ..SoundSettings::for_mods(&ModSet::default())
    };
    GameplaySounds::new(&map, hitsounds, settings).with_combo_break_sound(
        sample.then(|| Arc::new(Sample::from_interleaved(vec![0.1; 20], 48_000, 2).unwrap())),
    )
}

#[test]
fn lazer_plays_the_first_break_by_default() {
    assert!(SoundSettings::for_mods(&ModSet::default()).always_play_first_combo_break);
}

#[test]
fn the_first_break_sounds_then_only_breaks_from_above_twenty() {
    let mut s = sounds(true, true);
    let mut sink = Sink::default();
    // No change: a miss at no combo.
    s.combo_changed(0, 0, 100.0, &mut sink);
    assert_eq!(sink.plays, 0);
    s.combo_changed(0, 1, 200.0, &mut sink);
    s.combo_changed(1, 0, 300.0, &mut sink);
    assert_eq!(sink.plays, 1, "the first break");
    s.combo_changed(20, 0, 400.0, &mut sink);
    assert_eq!(sink.plays, 1, "20 is not above 20");
    s.combo_changed(21, 0, 500.0, &mut sink);
    assert_eq!(sink.plays, 2);
    // A growing combo is silent.
    s.combo_changed(21, 22, 600.0, &mut sink);
    assert_eq!(sink.plays, 2);
}

#[test]
fn without_always_play_first_only_breaks_from_above_twenty_sound() {
    let mut s = sounds(false, true);
    let mut sink = Sink::default();
    s.combo_changed(5, 0, 100.0, &mut sink);
    assert_eq!(sink.plays, 0);
    s.combo_changed(21, 0, 200.0, &mut sink);
    assert_eq!(sink.plays, 1);
}

#[test]
fn a_restart_makes_the_next_break_the_first_again() {
    let mut s = sounds(true, true);
    let mut sink = Sink::default();
    s.combo_changed(3, 0, 100.0, &mut sink);
    s.combo_changed(3, 0, 200.0, &mut sink);
    assert_eq!(sink.plays, 1);
    assert!(s.reset(&mut sink));
    s.combo_changed(3, 0, 50.0, &mut sink);
    assert_eq!(sink.plays, 2);
}

#[test]
fn a_skin_without_the_sample_is_silent_and_a_full_queue_drops_it() {
    let mut s = sounds(true, false);
    let mut sink = Sink::default();
    s.combo_changed(30, 0, 100.0, &mut sink);
    assert_eq!(sink.plays, 0);
    assert_eq!(s.failed_commands(), 0);

    let mut s = sounds(true, true);
    let mut sink = Sink {
        full: true,
        ..Sink::default()
    };
    s.combo_changed(30, 0, 100.0, &mut sink);
    assert_eq!(s.failed_commands(), 1);
    // The break counted as the first even though it was dropped.
    sink.full = false;
    s.combo_changed(3, 0, 200.0, &mut sink);
    assert_eq!(sink.plays, 0);
}

#[test]
fn replaced_samples_sound_and_the_attempt_state_stays() {
    // A skin without combobreak, then one with it (ADR-0096).
    let mut s = sounds(true, false);
    let mut sink = Sink::default();
    s.combo_changed(3, 0, 100.0, &mut sink);
    assert_eq!(sink.plays, 0);
    let mut other = sounds(false, true);
    assert!(s.replace_samples(&mut other, &mut sink));
    // The first break was spent before the swap: a low break stays silent, although the new
    // settings would also not play it; a break from above 20 sounds with the new sample.
    s.combo_changed(3, 0, 200.0, &mut sink);
    assert_eq!(sink.plays, 0);
    s.combo_changed(25, 0, 300.0, &mut sink);
    assert_eq!(sink.plays, 1);
    // The old samples went to `other`, to be freed elsewhere: it has none.
    let mut sink2 = Sink::default();
    other.combo_changed(30, 0, 100.0, &mut sink2);
    assert_eq!(sink2.plays, 0);
}

#[test]
fn the_first_break_state_survives_with_always_play_first() {
    let mut s = sounds(true, true);
    let mut sink = Sink::default();
    s.combo_changed(3, 0, 100.0, &mut sink);
    assert_eq!(sink.plays, 1);
    let mut other = sounds(true, true);
    s.replace_samples(&mut other, &mut sink);
    // Not the first break any more.
    s.combo_changed(3, 0, 200.0, &mut sink);
    assert_eq!(sink.plays, 1);
}

/// The restart sound plays as an effect, once a restart (ADR-0164); without a sample, nothing.
#[test]
fn the_restart_sound_plays_once_a_restart() {
    let sample = Arc::new(Sample::from_interleaved(vec![0.1; 20], 48_000, 2).unwrap());
    let mut s = sounds(true, false).with_restart_sound(Some(sample));
    let mut sink = Sink::default();
    s.play_restart(&mut sink);
    assert_eq!(sink.plays, 1);
    let mut silent = sounds(true, false);
    silent.play_restart(&mut sink);
    assert_eq!(sink.plays, 1);
}
