//! Hands changed settings to the threads that use them (ADR-0048). Every update tick
//! compares the settings in force with what each receiver was last given and sends the
//! differences; a send that fails (a full ring) is retried on the next tick.

use slam_audio::{MixerHandle, MusicPlayer, VoiceGroup};
use slam_engine::UpdateRateControl;

use slam_osu::mods::ModSet;

use slam_ui::cursor::CursorStyle;
use slam_ui::theme::ColourScheme;

use crate::loader::PlayOptions;
use crate::settings::{Audio, Settings, skins};

/// A value last handed to another thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Applied<T>(T);

impl<T: Copy + PartialEq> Applied<T> {
    /// A value the receiver already has.
    pub fn new(value: T) -> Applied<T> {
        Applied(value)
    }

    /// Sends `wanted` if it is not the applied value, and takes it as applied once `send`
    /// succeeds. Returns whether the receiver has `wanted` now.
    pub fn sync<E>(&mut self, wanted: T, send: impl FnOnce(T) -> Result<(), E>) -> bool {
        if self.0 == wanted {
            return true;
        }
        let sent = send(wanted).is_ok();
        if sent {
            self.0 = wanted;
        }
        sent
    }

    #[cfg(test)]
    pub fn get(&self) -> T {
        self.0
    }
}

/// The audio gains the settings call for, linear, and the hitsound delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    /// The mixer's master gain; it leaves the music alone.
    pub master: f32,
    /// The track's volume, which takes the master volume itself.
    pub music: f32,
    /// The menus' tracks' volume: the music's times the menu music volume (ADR-0090).
    pub menu_music: f32,
    pub hitsounds: f32,
    pub effects: f32,
    /// Start delay of the hitsound group, milliseconds (ADR-0077).
    pub hitsound_delay_ms: f64,
}

impl Volumes {
    /// A non-finite volume counts as silence, as the mixer takes it; this also keeps
    /// [`Applied`] from resending a NaN every tick.
    pub fn of(settings: &Audio) -> Volumes {
        let gain = |v: f64| if v.is_finite() { v as f32 } else { 0.0 };
        let master = gain(settings.master_volume);
        let music = master * gain(settings.music_volume);
        Volumes {
            master,
            music,
            menu_music: music * gain(settings.menu_music_volume),
            hitsounds: gain(settings.hitsound_volume),
            effects: gain(settings.effects_volume),
            hitsound_delay_ms: settings.hitsound_delay.ms(),
        }
    }

    /// The same gains with the tracks' (the beatmap's and the menus') times `scale`: the
    /// window out of focus turns the music down.
    pub fn music_scaled(self, scale: f32) -> Volumes {
        Volumes {
            music: self.music * scale,
            menu_music: self.menu_music * scale,
            ..self
        }
    }

    /// The same gains, silent while `muted` (the volume overlay's mute, ADR-0145): the
    /// master gain and the tracks, which take it themselves, go to 0; the levels stay.
    pub fn muted(self, muted: bool) -> Volumes {
        if !muted {
            return self;
        }
        Volumes {
            master: 0.0,
            music: 0.0,
            menu_music: 0.0,
            ..self
        }
    }
}

/// The gains the mixer and the music player were last given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppliedVolumes {
    master: Applied<f32>,
    music: Applied<f32>,
    menu_music: [Applied<f32>; 2],
    hitsounds: Applied<f32>,
    effects: Applied<f32>,
    hitsound_delay_ms: Applied<f64>,
}

impl AppliedVolumes {
    /// Gains the output was opened with.
    pub fn new(volumes: Volumes) -> AppliedVolumes {
        AppliedVolumes {
            master: Applied::new(volumes.master),
            music: Applied::new(volumes.music),
            menu_music: [Applied::new(volumes.menu_music); 2],
            hitsounds: Applied::new(volumes.hitsounds),
            effects: Applied::new(volumes.effects),
            hitsound_delay_ms: Applied::new(volumes.hitsound_delay_ms),
        }
    }

    /// Sends the gains that changed. Does not allocate or block.
    pub fn sync(
        &mut self,
        wanted: Volumes,
        mixer: &mut MixerHandle,
        player: &mut MusicPlayer,
        previews: &mut [MusicPlayer; 2],
    ) {
        self.master
            .sync(wanted.master, |g| mixer.set_master_gain(g));
        self.music.sync(wanted.music, |g| player.set_volume(g));
        for (applied, preview) in self.menu_music.iter_mut().zip(previews) {
            applied.sync(wanted.menu_music, |g| preview.set_volume(g));
        }
        self.hitsounds.sync(wanted.hitsounds, |g| {
            mixer.set_group_gain(VoiceGroup::Hitsounds, g)
        });
        self.effects.sync(wanted.effects, |g| {
            mixer.set_group_gain(VoiceGroup::Effects, g)
        });
        // Only gameplay sounds wait; the effects and the music do not (ADR-0077).
        self.hitsound_delay_ms.sync(wanted.hitsound_delay_ms, |ms| {
            mixer.set_group_delay(VoiceGroup::Hitsounds, ms)
        });
    }
}

/// The update rate the engine was last given.
#[derive(Debug)]
pub struct AppliedUpdateRate {
    control: UpdateRateControl,
    hz: Applied<f64>,
}

impl AppliedUpdateRate {
    /// `control` runs at `hz` already.
    pub fn new(control: UpdateRateControl, hz: f64) -> AppliedUpdateRate {
        AppliedUpdateRate {
            control,
            hz: Applied::new(hz),
        }
    }

    /// Requests the rate if it changed; the engine applies it after this tick. Does not
    /// allocate or block.
    pub fn sync(&mut self, settings: &Settings) {
        let control = &self.control;
        // An invalid rate is never sent and never taken as applied; the settings are
        // validated when read and edited, so it does not happen.
        self.hz
            .sync(settings.frame.update_hz, |hz| control.set_hz(hz));
    }
}

/// The service elements the settings turn on (ADR-0142).
fn service_options(gameplay: &crate::settings::Gameplay) -> slam_play::service::ServiceOptions {
    use crate::settings::BreakDisplay as Setting;
    use slam_play::service::BreakDisplay;
    slam_play::service::ServiceOptions {
        warning_arrows: gameplay.warning_arrows,
        countdown: gameplay.countdown,
        sounds: gameplay.service_sounds,
        break_display: match gameplay.break_display {
            Setting::Section => BreakDisplay::Section,
            Setting::Slam => BreakDisplay::Slam,
        },
        skip_breaks: gameplay.skip_breaks,
    }
}

/// The skin profile of `settings` (ADR-0192): its file in the data folder and the `Skins`
/// folder next to the songs folder; `None` without a profile name, data folder or songs folder.
pub fn skin_profile(settings: &Settings) -> Option<crate::skin_profiles::ProfileChoice> {
    let name = settings.skin.profile.as_deref()?;
    let profiles = crate::settings::Dirs::detect()?.skin_profiles();
    Some(crate::skin_profiles::ProfileChoice {
        file: crate::skin_profiles::profile_file(&profiles, name),
        skins_root: skins::skins_root(settings.paths.songs.as_deref()?)?,
        beatmap_first: settings.gameplay.beatmap_skin_over_profile,
    })
}

/// What the next play takes from the settings, prepared on the loader thread.
pub fn play_options(settings: &Settings) -> PlayOptions {
    PlayOptions {
        dim: settings.gameplay.dim,
        gamma: settings.gameplay.gamma,
        beatmap_skins: settings.gameplay.beatmap_skins,
        beatmap_colours: settings.gameplay.beatmap_colours,
        beatmap_hitsounds: settings.gameplay.beatmap_hitsounds,
        always_play_first_combo_break: settings.gameplay.always_play_first_combo_break,
        service: service_options(&settings.gameplay),
        snaking_in: settings.gameplay.snaking_in,
        snaking_out: settings.gameplay.snaking_out,
        hit_lighting: settings.gameplay.hit_lighting,
        hit_animations: settings.gameplay.hit_animations,
        combo_bursts: settings.gameplay.combo_bursts,
        key_overlay: settings
            .gameplay
            .key_overlay
            .then(|| settings.gameplay.key_overlay_animation.into()),
        hud_animations: settings.gameplay.hud_animations,
        original_metadata: settings.general.original_metadata,
        cursor_trail: settings.gameplay.cursor_trail,
        cursor_ripple: settings.gameplay.cursor_ripple,
        skip_style: settings.gameplay.skip_button.play(),
        cursor_size: settings.gameplay.cursor_size,
        auto_cursor_size: settings.gameplay.auto_cursor_size,
        cursor_style: crate::menu_cursor::game_style(settings),
        cursor_scheme: if crate::menu_cursor::game_style(settings) == CursorStyle::Slam {
            settings.general.colour_scheme
        } else {
            ColourScheme::default()
        },
        positional_hitsounds_level: settings.audio.positional_hitsounds_level,
        hud_layout: settings.hud.layout.clone(),
        meter_scale: settings.hud.meter_scale(),
        rules: settings.gameplay.rules,
        game_scale: settings.general.game_scale,
        skin: skins::skin_path(
            settings.paths.songs.as_deref(),
            settings.skin.name.as_deref(),
        ),
        skin_profile: skin_profile(settings),
        mods: ModSet::default(),
        skin_generation: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{HitsoundDelay, STABLE_HITSOUND_DELAY_MS};

    #[test]
    fn the_music_scale_turns_down_only_the_tracks() {
        let volumes = Volumes::of(&Audio {
            master_volume: 0.8,
            music_volume: 0.5,
            ..Audio::default()
        });
        let quiet = volumes.music_scaled(0.25);
        assert_eq!(quiet.music, volumes.music * 0.25);
        assert_eq!(quiet.menu_music, volumes.menu_music * 0.25);
        assert_eq!(quiet.master, volumes.master);
        assert_eq!(quiet.hitsounds, volumes.hitsounds);
        assert_eq!(quiet.effects, volumes.effects);
        assert_eq!(volumes.music_scaled(1.0), volumes);
    }

    #[test]
    fn an_unchanged_value_is_not_sent() {
        let mut applied = Applied::new(0.5_f32);
        let mut sent = 0;
        assert!(applied.sync(0.5, |_| {
            sent += 1;
            Ok::<(), ()>(())
        }));
        assert_eq!(sent, 0);
    }

    #[test]
    fn a_change_is_sent_once() {
        let mut applied = Applied::new(0.5_f32);
        let mut sent = Vec::new();
        for _ in 0..3 {
            assert!(applied.sync(0.25, |v| {
                sent.push(v);
                Ok::<(), ()>(())
            }));
        }
        assert_eq!(sent, [0.25]);
        assert_eq!(applied.get(), 0.25);
    }

    #[test]
    fn a_failed_send_is_retried_until_it_succeeds() {
        let mut applied = Applied::new(1.0_f32);
        assert!(!applied.sync(0.3, |_| Err(())));
        assert_eq!(applied.get(), 1.0);
        assert!(!applied.sync(0.3, |_| Err(())));
        let mut sent = Vec::new();
        assert!(applied.sync(0.3, |v| {
            sent.push(v);
            Ok::<(), ()>(())
        }));
        assert_eq!(sent, [0.3]);
        assert_eq!(applied.get(), 0.3);
    }

    #[test]
    fn a_change_back_before_a_retry_sends_nothing() {
        let mut applied = Applied::new(1.0_f32);
        assert!(!applied.sync(0.3, |_| Err(())));
        let mut sent = 0;
        assert!(applied.sync(1.0, |_| {
            sent += 1;
            Ok::<(), ()>(())
        }));
        assert_eq!(sent, 0);
    }

    #[test]
    fn mute_silences_the_master_and_the_tracks_but_not_the_group_levels() {
        let audio = Audio {
            master_volume: 0.5,
            hitsound_volume: 0.75,
            effects_volume: 0.25,
            ..Audio::default()
        };
        let volumes = Volumes::of(&audio);
        assert_eq!(volumes.muted(false), volumes);
        let muted = volumes.muted(true);
        assert_eq!(
            (muted.master, muted.music, muted.menu_music),
            (0.0, 0.0, 0.0)
        );
        assert_eq!((muted.hitsounds, muted.effects), (0.75, 0.25));
    }

    #[test]
    fn the_music_takes_the_master_volume_and_the_groups_do_not() {
        let audio = Audio {
            master_volume: 0.5,
            music_volume: 0.5,
            menu_music_volume: 0.5,
            hitsound_volume: 0.75,
            effects_volume: 0.25,
            ..Audio::default()
        };
        assert_eq!(
            Volumes::of(&audio),
            Volumes {
                master: 0.5,
                music: 0.25,
                menu_music: 0.125,
                hitsounds: 0.75,
                effects: 0.25,
                hitsound_delay_ms: 0.0,
            }
        );
    }

    #[test]
    fn the_stable_hitsound_delay_reaches_the_hitsound_group_only() {
        use slam_audio::{
            AudioCallback, CallbackInfo, MixerConfig, MusicConfig, Sample, VoiceParams,
        };
        use std::sync::Arc;

        let config = MixerConfig {
            start_reports: 8,
            ..MixerConfig::default()
        };
        let (mut mixer, mut handle) = slam_audio::mixer(&config).unwrap();
        let (_music, mut player) = slam_audio::music(&MusicConfig::default()).unwrap();
        let audio = Audio::default();
        let mut applied = AppliedVolumes::new(Volumes::of(&audio));
        let stable = Audio {
            hitsound_delay: HitsoundDelay::Stable,
            ..audio
        };
        let mut previews = [0, 1].map(|_| slam_audio::music(&MusicConfig::default()).unwrap().1);
        applied.sync(
            Volumes::of(&stable),
            &mut handle,
            &mut player,
            &mut previews,
        );

        let sample = Arc::new(Sample::from_interleaved(vec![0.5; 2], 48_000, 2).unwrap());
        for group in [VoiceGroup::Hitsounds, VoiceGroup::Effects] {
            let params = VoiceParams {
                group,
                ..VoiceParams::default()
            };
            handle.play_voice(&sample, params).unwrap();
        }
        let info = CallbackInfo {
            frame: 0,
            timestamp_ns: 0,
            latency_ns: 0,
            sample_rate: 48_000,
            channels: 2,
        };
        mixer.process(&mut [0.0; 2], &info);
        let mut frames = Vec::new();
        handle.drain_started(|start| frames.push(start.frame));
        let delay = (STABLE_HITSOUND_DELAY_MS * 48.0).round() as u64;
        assert_eq!(frames, [delay, 0]);
    }

    #[test]
    fn a_non_finite_volume_is_silence() {
        let audio = Audio {
            master_volume: f64::NAN,
            hitsound_volume: f64::INFINITY,
            ..Audio::default()
        };
        let volumes = Volumes::of(&audio);
        assert_eq!(
            (volumes.master, volumes.music, volumes.hitsounds),
            (0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn the_update_rate_is_requested_only_on_a_change() {
        let control = UpdateRateControl::new();
        control.set_hz(1000.0).unwrap();
        let mut applied = AppliedUpdateRate::new(control.clone(), 1000.0);
        let mut settings = Settings::default();
        settings.frame.update_hz = 1000.0;
        // Nothing is written while the setting stays the same: a rate set elsewhere stays.
        control.set_hz(500.0).unwrap();
        applied.sync(&settings);
        assert_eq!(control.hz(), 500.0);
        settings.frame.update_hz = 4000.0;
        applied.sync(&settings);
        assert_eq!(control.hz(), 4000.0);
    }

    #[test]
    fn the_next_play_takes_the_dim_and_beatmap_settings() {
        let mut settings = Settings::default();
        settings.gameplay.dim = 0.3;
        settings.gameplay.beatmap_skins = false;
        settings.gameplay.beatmap_colours = false;
        settings.gameplay.beatmap_hitsounds = false;
        settings.gameplay.always_play_first_combo_break = false;
        settings.gameplay.warning_arrows = false;
        settings.gameplay.skip_breaks = true;
        settings.gameplay.service_sounds = false;
        settings.gameplay.break_display = crate::settings::BreakDisplay::Slam;
        settings.hud.layout = "my-hud".into();
        settings.gameplay.snaking_in = true;
        settings.gameplay.snaking_out = true;
        settings.gameplay.hit_lighting = false;
        settings.gameplay.hit_animations = false;
        settings.gameplay.combo_bursts = false;
        settings.gameplay.key_overlay = true;
        settings.gameplay.key_overlay_animation = crate::settings::KeyOverlayAnimation::Lazer;
        settings.gameplay.hud_animations = false;
        settings.gameplay.cursor_trail = false;
        settings.gameplay.cursor_ripple = true;
        settings.gameplay.cursor_size = 0.65;
        settings.gameplay.auto_cursor_size = true;
        settings.gameplay.cursor_style = CursorStyle::Slam;
        settings.general.colour_scheme = ColourScheme::Blue;
        settings.audio.positional_hitsounds_level = 0.65;
        settings.gameplay.gamma = 1.25;
        settings.general.original_metadata = true;
        assert_eq!(
            play_options(&settings),
            PlayOptions {
                dim: 0.3,
                gamma: 1.25,
                beatmap_skins: false,
                beatmap_colours: false,
                beatmap_hitsounds: false,
                always_play_first_combo_break: false,
                service: slam_play::service::ServiceOptions {
                    warning_arrows: false,
                    countdown: true,
                    sounds: false,
                    break_display: slam_play::service::BreakDisplay::Slam,
                    skip_breaks: true,
                },
                snaking_in: true,
                snaking_out: true,
                hit_lighting: false,
                hit_animations: false,
                combo_bursts: false,
                key_overlay: Some(slam_play::key_overlay::KeyAnimation::Lazer.into()),
                hud_animations: false,
                original_metadata: true,
                cursor_trail: false,
                cursor_ripple: true,
                skip_style: slam_play::skip::SkipStyle::Slam,
                cursor_size: 0.65,
                auto_cursor_size: true,
                cursor_style: CursorStyle::Slam,
                cursor_scheme: ColourScheme::Blue,
                positional_hitsounds_level: 0.65,
                hud_layout: "my-hud".into(),
                meter_scale: 1.0,
                rules: slam_osu::RulesProfile::default(),
                game_scale: 1.0,
                skin: None,
                skin_profile: None,
                mods: ModSet::default(),
                skin_generation: 0,
            }
        );
        // The skin is a folder of `Skins`, next to the songs folder.
        settings.skin.name = Some("Cool".into());
        assert_eq!(play_options(&settings).skin, None);
        settings.paths.songs = Some("/games/osu/Songs".into());
        assert_eq!(
            play_options(&settings).skin,
            Some(std::path::PathBuf::from("/games/osu/Skins/Cool"))
        );
        settings.skin.name = None;
        assert_eq!(play_options(&settings).skin, None);
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    #[test]
    fn the_play_takes_the_cursor_style_and_the_scheme_only_for_slams_cursor() {
        let mut settings = Settings::default();
        settings.general.colour_scheme = ColourScheme::Green;
        let skin = play_options(&settings);
        assert_eq!(skin.cursor_style, CursorStyle::Skin);
        assert_eq!(skin.cursor_scheme, ColourScheme::default());
        settings.gameplay.cursor_style = CursorStyle::Slam;
        let slam = play_options(&settings);
        assert_eq!(slam.cursor_scheme, ColourScheme::Green);
        // The OS cursor does not follow a relative mouse: the skin's cursor is drawn.
        settings.gameplay.cursor_style = CursorStyle::System;
        settings.input.high_precision_mouse = true;
        assert_eq!(play_options(&settings).cursor_style, CursorStyle::Skin);
        settings.input.high_precision_mouse = false;
        assert_eq!(play_options(&settings).cursor_style, CursorStyle::System);
    }
}
