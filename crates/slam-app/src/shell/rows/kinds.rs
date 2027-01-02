//! What control each row is and the value it shows.

use super::*;

/// The range of the cursor size slider (lazer's `GameplayCursorSize`, ADR-0086).
pub(super) const CURSOR_SIZE_RANGE: (f64, f64) = (0.1, 2.0);

/// The range of the menu cursor size slider (ADR-0184).
pub(super) const MENU_CURSOR_SIZE_RANGE: (f64, f64) = (0.5, 2.0);

/// The range of the stable layout's meter size slider, in percents.
pub(super) const METER_SCALE_PERCENT: (f64, f64) = (50.0, 200.0);

/// The interface scale sliders show percents: this is their step (ADR-0118).
pub(super) const UI_SCALE_STEP_PERCENT: f64 = 5.0;

pub(super) const BUFFER_PRESETS: [u32; 6] = [64, 128, 256, 512, 1024, 2048];

/// The rate sliders' notches and labels: every 1000 Hz (ADR-0210); the low rates are typed
/// or reached with Shift.
pub(super) const RATE_NOTCHES: [f64; 8] = [
    1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0,
];

/// The gameplay and menu frame rate sliders' scale: 1 to 8000 Hz linear, then unlimited (value 0).
pub(crate) const DRAW_SCALE: RateScale = RateScale {
    min: crate::settings::MIN_FRAME_HZ,
    max: slam_engine::limiter::MAX_HZ,
    floor: 60.0,
    notches: &RATE_NOTCHES,
    labels: &[
        1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 0.0,
    ],
    unlimited: true,
};

/// The update rate slider's scale: the same range, no unlimited end.
pub(crate) const UPDATE_SCALE: RateScale = RateScale {
    min: crate::settings::MIN_UPDATE_HZ,
    max: slam_engine::limiter::MAX_HZ,
    floor: 1000.0,
    notches: &RATE_NOTCHES,
    labels: &RATE_NOTCHES,
    unlimited: false,
};

/// A frame rate as the rate slider holds it: hertz, 0 for unlimited.
pub(super) fn rate_value(rate: DrawRate) -> f64 {
    match rate {
        DrawRate::Unlimited => 0.0,
        DrawRate::Hz(hz) => hz,
    }
}

impl Rows {
    /// The kind of `row`: a choice of two to four options whose lists never change is shown
    /// as a segmented control (ADR-0210), any other as a dropdown.
    pub(super) fn kind(&self, row: Row, s: &Settings) -> RowKind {
        match self.base_kind(row, s) {
            RowKind::Dropdown { options, selected }
                if row.segmented() && (2..=MAX_SEGMENTS).contains(&options) =>
            {
                RowKind::Segmented { options, selected }
            }
            kind => kind,
        }
    }

    fn base_kind(&self, row: Row, s: &Settings) -> RowKind {
        let percent = |value: f64| RowKind::Slider {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: (value * 100.0).round(),
        };
        let choice = |len: usize, at: Option<usize>| RowKind::Dropdown {
            options: len,
            selected: at.unwrap_or(0),
        };
        if let Some(slot) = row.key_slot() {
            return RowKind::Bind {
                value: keybinds::key_value(s.key(slot)),
                // The second plate of an action's line.
                alt: matches!(row, Row::LeftKey2 | Row::RightKey2 | Row::SmokeKey2),
            };
        }
        match row {
            // Dangerous: a hold confirms them (ADR-0210).
            Row::ResetKeys | Row::ResetAll | Row::ToolbarResetLayout | Row::MenuSoundsReset => {
                RowKind::Hold
            }
            Row::KeyBindings => RowKind::Nav,
            Row::ConfigureTablet => RowKind::NavTo {
                page: slam_ui::settings_screen::TABLET_SECTION,
            },
            Row::Design => RowKind::NavTo {
                page: slam_ui::settings_screen::DESIGN_SECTION,
            },
            Row::Sounds => RowKind::NavTo {
                page: slam_ui::settings_screen::SOUNDS_SECTION,
            },
            Row::FeedbackHome
            | Row::FeedbackBug
            | Row::FeedbackFeature
            | Row::Documents
            | Row::Support => RowKind::Tile,
            // The main action of the updates group.
            Row::UpdatesStatus | Row::UpdatesInstall | Row::UpdatesRestart => RowKind::Primary,
            Row::QuickSetup
            | Row::OpenDataFolder
            | Row::MoveDataFolder
            | Row::OpenLogFile
            | Row::SongsFolder
            | Row::UpdatesPage
            | Row::SkinBuilder
            | Row::HudLayouts
            | Row::ResultsLayouts => RowKind::Button,
            Row::UpdatesCheck => RowKind::Toggle {
                value: s.updates.check,
            },
            Row::UpdatesChannel => choice(
                Channel::ALL.len(),
                Channel::ALL.iter().position(|c| *c == s.updates.channel),
            ),
            Row::NotFullscreenNote
            | Row::BufferLatency
            | Row::OffsetDevice
            | Row::ToolbarEditorHelp => RowKind::Note,
            Row::SkinPreview | Row::ToolbarEditor => RowKind::Strip,
            Row::SkinActions => RowKind::SkinActions,
            Row::UpdatesVersion => RowKind::Status {
                tones: &crate::shell::updates::BADGE_TONES,
                selected: 0,
            },
            Row::DiscordPresence => RowKind::Toggle {
                value: s.general.discord_presence && crate::discord::registered(),
            },
            Row::FileAssociations => RowKind::Toggle {
                value: s.general.file_associations,
            },
            Row::MasterVolume => percent(s.audio.master_volume),
            Row::MusicVolume => percent(s.audio.music_volume),
            Row::MenuMusic => RowKind::Toggle {
                value: s.audio.menu_music,
            },
            Row::MenuMusicVolume => percent(s.audio.menu_music_volume),
            Row::QuieterUnfocused => RowKind::Toggle {
                value: s.audio.quieter_unfocused,
            },
            Row::UnfocusedVolume => percent(s.audio.unfocused_volume),
            Row::HitsoundVolume => percent(s.audio.hitsound_volume),
            Row::EffectsVolume => percent(s.audio.effects_volume),
            Row::Dim => percent(s.gameplay.dim),
            Row::Gamma => RowKind::Slider {
                min: *s.gameplay.gamma_range().start(),
                max: *s.gameplay.gamma_range().end(),
                step: 0.05,
                value: round_to(s.gameplay.gamma, 2),
            },
            Row::SongSelectDim => percent(s.song_select.background_dim),
            Row::SongSelectSetHeight => RowKind::Slider {
                min: 48.0,
                max: 120.0,
                step: 1.0,
                value: f64::from(s.song_select.set_height).round(),
            },
            Row::SongSelectDifficultyHeight => RowKind::Slider {
                min: 30.0,
                max: 90.0,
                step: 1.0,
                value: f64::from(s.song_select.difficulty_height).round(),
            },
            Row::SongSelectCurve => RowKind::Slider {
                min: 0.0,
                max: 2.0,
                step: 0.1,
                value: round_to(f64::from(s.song_select.curve), 1),
            },
            Row::SongSelectInfoWidth => RowKind::Slider {
                min: 0.5,
                max: 1.5,
                step: 0.05,
                value: round_to(f64::from(s.song_select.info_width), 2),
            },
            Row::SongSelectInfoHeight => RowKind::Slider {
                min: 0.5,
                max: 1.5,
                step: 0.05,
                value: round_to(f64::from(s.song_select.info_height), 2),
            },
            Row::SongSelectInfoAutoWidth => RowKind::Toggle {
                value: s.song_select.info_auto_width,
            },
            Row::SongSelectSelectedPattern => RowKind::Toggle {
                value: s.song_select.selected_pattern,
            },
            Row::PositionalHitsoundsLevel => percent(f64::from(s.audio.positional_hitsounds_level)),
            Row::MenuCursorSize => RowKind::Slider {
                min: MENU_CURSOR_SIZE_RANGE.0,
                max: MENU_CURSOR_SIZE_RANGE.1,
                step: 0.05,
                value: round_to(s.general.menu_cursor_size, 2),
            },
            Row::CursorSize => RowKind::Slider {
                min: CURSOR_SIZE_RANGE.0,
                max: CURSOR_SIZE_RANGE.1,
                step: 0.01,
                value: round_to(s.gameplay.cursor_size, 2),
            },
            Row::HudMeterScale => RowKind::Slider {
                min: METER_SCALE_PERCENT.0,
                max: METER_SCALE_PERCENT.1,
                step: UI_SCALE_STEP_PERCENT,
                value: (f64::from(s.hud.stable_meter_scale) * 100.0).round(),
            },
            Row::MenuScale | Row::GameScale | Row::PauseMenuScale => {
                let scale = match row {
                    Row::MenuScale => s.general.menu_scale,
                    Row::GameScale => s.general.game_scale,
                    _ => s.gameplay.pause_menu_scale,
                };
                RowKind::Slider {
                    min: f64::from(UI_SCALE_RANGE.0) * 100.0,
                    max: f64::from(UI_SCALE_RANGE.1) * 100.0,
                    step: UI_SCALE_STEP_PERCENT,
                    value: (f64::from(scale) * 100.0).round(),
                }
            }
            Row::ScreenshotFormat => choice(
                ScreenshotFormat::ALL.len(),
                ScreenshotFormat::ALL
                    .iter()
                    .position(|f| *f == s.general.screenshot_format),
            ),
            Row::ScreenshotQuality => RowKind::Slider {
                min: 1.0,
                max: 100.0,
                step: 1.0,
                value: f64::from(s.general.screenshot_quality),
            },
            Row::ColourScheme => choice(
                ColourScheme::ALL.len(),
                ColourScheme::ALL
                    .iter()
                    .position(|c| *c == s.general.colour_scheme),
            ),
            Row::VolumeOverlay => choice(
                OverlayStyle::ALL.len(),
                OverlayStyle::ALL
                    .iter()
                    .position(|style| *style == s.general.volume_overlay),
            ),
            Row::Animations => choice(
                Animations::ALL.len(),
                Animations::ALL
                    .iter()
                    .position(|a| *a == s.general.animations),
            ),
            Row::AnimationSpeed => percent_slider_between(s.general.animation_speed, 50.0),
            Row::ShowHotkeyHints => RowKind::Toggle {
                value: s.general.show_hotkey_hints,
            },
            Row::OriginalMetadata => RowKind::Toggle {
                value: s.general.original_metadata,
            },
            Row::SongSelectDifficultyInfo => choice(
                DifficultyInfo::ALL.len(),
                DifficultyInfo::ALL
                    .iter()
                    .position(|i| *i == s.song_select.difficulty_info),
            ),
            Row::SongSelectModHotkeys => choice(
                ModHotkeyStyle::ALL.len(),
                ModHotkeyStyle::ALL
                    .iter()
                    .position(|h| *h == s.song_select.mod_hotkeys),
            ),
            Row::SongSelectThumbnails => choice(
                Thumbnails::ALL.len(),
                Thumbnails::ALL
                    .iter()
                    .position(|t| *t == s.song_select.thumbnails),
            ),
            Row::SongSelectThumbnailStyle => choice(
                ThumbnailStyle::ALL.len(),
                ThumbnailStyle::ALL
                    .iter()
                    .position(|t| *t == s.song_select.thumbnail_style),
            ),
            Row::MenuBackground => choice(
                MenuBackground::ALL.len(),
                MenuBackground::ALL
                    .iter()
                    .position(|b| *b == s.general.menu_background),
            ),
            Row::MenuCursor => choice(
                CursorStyle::ALL.len(),
                CursorStyle::ALL
                    .iter()
                    .position(|c| *c == s.general.menu_cursor),
            ),
            Row::CursorStyle => choice(
                CursorStyle::ALL.len(),
                CursorStyle::ALL
                    .iter()
                    .position(|c| *c == s.gameplay.cursor_style),
            ),
            Row::MenuSounds => RowKind::Segmented {
                options: MenuSounds::ALL.len(),
                selected: MenuSounds::ALL
                    .iter()
                    .position(|m| *m == s.audio.menu_sounds)
                    .unwrap_or(0),
            },
            Row::MenuSoundsVolume => percent(s.audio.menu_sounds_volume),
            Row::Language => choice(
                BUILTIN_LANGUAGES.len(),
                BUILTIN_LANGUAGES.iter().position(|l| {
                    l.langid == s.general.language.as_deref().unwrap_or(FALLBACK_LANGUAGE)
                }),
            ),
            Row::Intro => RowKind::Toggle {
                value: s.general.intro,
            },
            Row::IntroVoice => RowKind::Toggle {
                value: s.general.intro_voice,
            },
            Row::Effects => RowKind::Toggle {
                value: s.general.effects,
            },
            Row::ParallaxEnabled => RowKind::Toggle {
                value: s.general.parallax_enabled,
            },
            Row::Parallax => percent_slider(s.general.parallax),
            Row::Blur => RowKind::Toggle {
                value: s.general.blur,
            },
            Row::BlurStrength => percent_slider(s.general.blur_strength),
            Row::Shadows => RowKind::Toggle {
                value: s.general.shadows,
            },
            Row::ShadowStrength => percent_slider(s.general.shadow_strength),
            Row::MenuCursorRotate => RowKind::Toggle {
                value: s.general.cursor_rotate,
            },
            Row::MenuCursorSpin => RowKind::Toggle {
                value: s.general.cursor_spin,
            },
            Row::MenuCursorTrail => RowKind::Toggle {
                value: s.general.cursor_trail,
            },
            Row::MenuCursorRipple => RowKind::Toggle {
                value: s.general.cursor_ripple,
            },
            Row::HitsoundDelay => choice(
                HitsoundDelay::ALL.len(),
                HitsoundDelay::ALL
                    .iter()
                    .position(|d| *d == s.audio.hitsound_delay),
            ),
            Row::SkipButton => choice(
                SkipButtonStyle::ALL.len(),
                SkipButtonStyle::ALL
                    .iter()
                    .position(|p| *p == s.gameplay.skip_button),
            ),
            Row::MenuLinks => RowKind::Toggle {
                value: s.general.menu_links,
            },
            Row::UiStyle => choice(
                UiStyle::ALL.len(),
                UiStyle::ALL
                    .iter()
                    .position(|style| *style == s.general.ui_style),
            ),
            Row::MenuStyle => choice(
                MenuStyle::ALL.len(),
                MenuStyle::ALL
                    .iter()
                    .position(|p| *p == s.general.menu_style),
            ),
            Row::ToolbarStyle => choice(
                ToolbarStyle::ALL.len(),
                ToolbarStyle::ALL
                    .iter()
                    .position(|style| *style == s.general.toolbar_style),
            ),
            Row::ToolbarVisibility => choice(
                ToolbarVisibility::ALL.len(),
                ToolbarVisibility::ALL
                    .iter()
                    .position(|mode| *mode == s.general.toolbar_visibility),
            ),
            Row::PinnedStyle => choice(
                PinnedStyle::ALL.len(),
                PinnedStyle::ALL
                    .iter()
                    .position(|style| *style == s.general.pinned_style),
            ),
            Row::ToolbarPlayer => choice(
                ToolbarPlayer::ALL.len(),
                ToolbarPlayer::ALL
                    .iter()
                    .position(|player| *player == s.general.toolbar_player),
            ),
            Row::ToolbarTransparency => normalized_percent_slider(s.general.toolbar_transparency),
            Row::ToolbarBlur => normalized_percent_slider(s.general.toolbar_blur),
            Row::ToolbarHeight => pixel_slider(28.0, 80.0, s.general.toolbar_height),
            Row::ToolbarIconSize => RowKind::Slider {
                min: 25.0,
                max: 85.0,
                step: 1.0,
                value: (s.general.toolbar_icon_size * 100.0).round(),
            },
            Row::ToolbarGridSnap => RowKind::Toggle {
                value: s.general.toolbar_grid_snap,
            },
            Row::ToolbarGridSize => pixel_slider(4.0, 64.0, s.general.toolbar_grid_size),
            Row::ToolbarPlayerScale => {
                toolbar_size_slider(s.general.toolbar_player_scale, 75.0, 150.0)
            }
            Row::ToolbarChipWidth => toolbar_size_slider(s.general.toolbar_chip_width, 60.0, 200.0),
            Row::ToolbarPopupWidth => {
                toolbar_size_slider(s.general.toolbar_popup_width, 70.0, 160.0)
            }
            Row::ToolbarPopupHeight => {
                toolbar_size_slider(s.general.toolbar_popup_height, 75.0, 150.0)
            }
            Row::ToolbarMarginTop => pixel_slider(0.0, 96.0, s.general.toolbar_margin_top),
            Row::ToolbarMarginRight => pixel_slider(0.0, 96.0, s.general.toolbar_margin_right),
            Row::ToolbarMarginBottom => pixel_slider(0.0, 96.0, s.general.toolbar_margin_bottom),
            Row::ToolbarMarginLeft => pixel_slider(0.0, 96.0, s.general.toolbar_margin_left),
            Row::ToolbarShadowStrength => percent_slider(s.general.toolbar_shadow_strength),
            Row::ToolbarFadeLength => RowKind::Slider {
                min: 0.0,
                max: 400.0,
                step: 5.0,
                value: (s.general.toolbar_fade_length * 100.0).round(),
            },
            Row::ResultsLayout => {
                let (options, selected) = self.results_layout_choice(s);
                choice(options, Some(selected))
            }
            Row::ResultsToolbar => choice(
                ResultsToolbar::ALL.len(),
                ResultsToolbar::ALL
                    .iter()
                    .position(|p| *p == s.general.results_toolbar),
            ),
            Row::Rules => choice(
                RulesProfile::ALL.len(),
                RulesProfile::ALL
                    .iter()
                    .position(|p| *p == s.gameplay.rules),
            ),
            Row::PauseMenuStyle => choice(
                PauseMenuStyle::ALL.len(),
                PauseMenuStyle::ALL
                    .iter()
                    .position(|p| *p == s.gameplay.pause_menu_style),
            ),
            Row::KeyOverlayAnimation => choice(
                KeyOverlayAnimation::ALL.len(),
                KeyOverlayAnimation::ALL
                    .iter()
                    .position(|a| *a == s.gameplay.key_overlay_animation),
            ),
            Row::Backend => choice(
                self.backends.len(),
                self.backends.iter().position(|b| *b == s.audio.backend),
            ),
            Row::Device => choice(
                self.devices.len(),
                self.devices.iter().position(|d| d.id == s.audio.device),
            ),
            Row::BufferFrames => choice(
                self.buffers.len(),
                self.buffers
                    .iter()
                    .position(|b| *b == s.audio.buffer_frames),
            ),
            Row::HoldToConfirm => RowKind::Slider {
                min: *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.start(),
                max: *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.end(),
                step: crate::settings::model::Gameplay::HOLD_TO_CONFIRM_STEP,
                value: s.gameplay.hold_to_confirm_ms,
            },
            Row::GlobalOffset => RowKind::Slider {
                min: *Timing::OFFSET_RANGE.start(),
                max: *Timing::OFFSET_RANGE.end(),
                step: 1.0,
                value: self.shown_offset(s),
            },
            Row::OffsetPerDevice => RowKind::Toggle {
                value: s.timing.offset_per_device,
            },
            Row::MouseButtons => RowKind::Toggle {
                value: s.gameplay.mouse_buttons,
            },
            Row::HighPrecisionMouse => RowKind::Toggle {
                value: s.input.high_precision_mouse,
            },
            Row::MouseSideButtons => RowKind::Toggle {
                value: s.input.mouse_side_buttons,
            },
            Row::ScalingMode => choice(
                ScalingMode::ALL.len(),
                ScalingMode::ALL.iter().position(|m| *m == s.scaling.mode),
            ),
            Row::ScalingWidth => share_slider(s.scaling.width, 20.0),
            Row::ScalingHeight => share_slider(s.scaling.height, 20.0),
            Row::ScalingX => share_slider(s.scaling.x, 0.0),
            Row::ScalingY => share_slider(s.scaling.y, 0.0),
            Row::ScalingDim => share_slider(s.scaling.dim, 0.0),
            Row::ScalingBackground => RowKind::Toggle {
                value: s.scaling.background,
            },
            Row::MinimiseOnFocusLoss => RowKind::Toggle {
                value: s.window.minimise_on_focus_loss,
            },
            Row::Sensitivity => RowKind::Slider {
                min: *InputSettings::SENSITIVITY_RANGE.start(),
                max: *InputSettings::SENSITIVITY_RANGE.end(),
                step: InputSettings::SENSITIVITY_STEP,
                value: InputSettings::clean_sensitivity(s.input.sensitivity),
            },
            Row::UpdateHz => RowKind::Rate {
                scale: UPDATE_SCALE,
                value: s.frame.update_hz,
            },
            Row::DrawHz => RowKind::Rate {
                scale: DRAW_SCALE,
                value: rate_value(s.frame.draw),
            },
            Row::MenuDrawHz => RowKind::Rate {
                scale: DRAW_SCALE,
                value: rate_value(s.frame.menu_draw),
            },
            Row::ShowFps => RowKind::Toggle {
                value: s.frame.show_fps,
            },
            Row::FpsCorner => choice(
                FpsCorner::ALL.len(),
                FpsCorner::ALL.iter().position(|c| *c == s.frame.fps_corner),
            ),
            Row::FpsScreens => choice(
                FpsScreens::ALL.len(),
                FpsScreens::ALL
                    .iter()
                    .position(|w| *w == s.frame.fps_screens),
            ),
            Row::FpsMode => choice(
                slam_play::FpsMode::ALL.len(),
                slam_play::FpsMode::ALL
                    .iter()
                    .position(|m| *m == s.frame.fps_mode),
            ),
            Row::BeatmapSkins => RowKind::Toggle {
                value: s.gameplay.beatmap_skins,
            },
            Row::BeatmapSkinOverProfile => RowKind::Toggle {
                value: s.gameplay.beatmap_skin_over_profile,
            },
            Row::PlayerLoader => RowKind::Toggle {
                value: s.gameplay.player_loader,
            },
            Row::ExtendedGamma => RowKind::Toggle {
                value: s.gameplay.extended_gamma,
            },
            Row::BeatmapColours => RowKind::Toggle {
                value: s.gameplay.beatmap_colours,
            },
            Row::BeatmapHitsounds => RowKind::Toggle {
                value: s.gameplay.beatmap_hitsounds,
            },
            Row::AlwaysPlayFirstComboBreak => RowKind::Toggle {
                value: s.gameplay.always_play_first_combo_break,
            },
            Row::WarningArrows => RowKind::Toggle {
                value: s.gameplay.warning_arrows,
            },
            Row::PlayfieldBorder => choice(
                PlayfieldBorder::ALL.len(),
                PlayfieldBorder::ALL
                    .iter()
                    .position(|b| *b == s.gameplay.playfield_border),
            ),
            Row::SkipBreaks => RowKind::Toggle {
                value: s.gameplay.skip_breaks,
            },
            Row::Practice => RowKind::Toggle {
                value: s.gameplay.practice,
            },
            Row::Countdown => RowKind::Toggle {
                value: s.gameplay.countdown,
            },
            Row::ServiceSounds => RowKind::Toggle {
                value: s.gameplay.service_sounds,
            },
            Row::BreakDisplay => choice(
                BreakDisplay::ALL.len(),
                BreakDisplay::ALL
                    .iter()
                    .position(|d| *d == s.gameplay.break_display),
            ),
            Row::DisableWinKey => RowKind::Toggle {
                value: s.gameplay.disable_win_key,
            },
            Row::SnakingIn => RowKind::Toggle {
                value: s.gameplay.snaking_in,
            },
            Row::SnakingOut => RowKind::Toggle {
                value: s.gameplay.snaking_out,
            },
            Row::HitLighting => RowKind::Toggle {
                value: s.gameplay.hit_lighting,
            },
            Row::HitAnimations => RowKind::Toggle {
                value: s.gameplay.hit_animations,
            },
            Row::ComboBursts => RowKind::Toggle {
                value: s.gameplay.combo_bursts,
            },
            Row::KeyOverlay => RowKind::Toggle {
                value: s.gameplay.key_overlay,
            },
            Row::HudAnimations => RowKind::Toggle {
                value: s.gameplay.hud_animations,
            },
            Row::RestartAnimation => RowKind::Toggle {
                value: s.gameplay.restart_animation,
            },
            Row::CursorTrail => RowKind::Toggle {
                value: s.gameplay.cursor_trail,
            },
            Row::CursorRipple => RowKind::Toggle {
                value: s.gameplay.cursor_ripple,
            },
            Row::AutoCursorSize => RowKind::Toggle {
                value: s.gameplay.auto_cursor_size,
            },
            Row::Skin => {
                let (options, selected) = self.skin_choice(s);
                choice(options, Some(selected))
            }
            Row::SkinProfile => {
                let (options, selected) = self.profile_choice(s);
                choice(options, Some(selected))
            }
            Row::SkinHotkeysScope => choice(
                SkinHotkeyScope::ALL.len(),
                SkinHotkeyScope::ALL
                    .iter()
                    .position(|scope| *scope == s.skin.hotkeys_scope),
            ),
            Row::SkinHotkeyToast => RowKind::Toggle {
                value: s.skin.hotkey_toast,
            },
            Row::SkinApplyInPlay => choice(
                ReskinTiming::ALL.len(),
                ReskinTiming::ALL
                    .iter()
                    .position(|timing| *timing == s.skin.apply_in_play),
            ),
            Row::HudLayout => {
                let (options, selected) = self.layout_choice(s);
                choice(options, Some(selected))
            }
            Row::ScreenMode => choice(
                WindowMode::ALL.len(),
                WindowMode::ALL.iter().position(|m| *m == s.window.mode),
            ),
            Row::VideoDriver => choice(
                VideoDriver::ALL.len(),
                VideoDriver::ALL
                    .iter()
                    .position(|d| *d == s.window.video_driver),
            ),
            Row::Renderer => choice(
                RendererChoice::ALL.len(),
                RendererChoice::ALL
                    .iter()
                    .position(|r| *r == s.window.renderer),
            ),
            Row::Display | Row::FullscreenSize | Row::WindowedSize => {
                let (options, selected) = self.display_choice(row, s);
                choice(options, Some(selected))
            }
            // Handled above.
            Row::LeftKey1
            | Row::LeftKey2
            | Row::RightKey1
            | Row::RightKey2
            | Row::SmokeKey1
            | Row::SmokeKey2
            | Row::ToggleFpsKey
            | Row::ToggleSettingsKey
            | Row::VolumeUpKey
            | Row::VolumeDownKey
            | Row::VolumePreviousKey
            | Row::VolumeNextKey
            | Row::ToggleMuteKey
            | Row::PreviousSkinKey
            | Row::NextSkinKey
            | Row::RandomSkinKey
            | Row::ScreenshotKey
            | Row::ToggleLeaderboardKey
            | Row::PracticeKey
            | Row::ToggleHudKey
            | Row::ToggleModsKey
            | Row::RandomBeatmapKey
            | Row::BeatmapOptionsKey => RowKind::Button,
        }
    }
}

/// The interface scale a percent slider value stands for, in the allowed range and a
/// multiple of the step.
pub(super) fn scale_from_percent(percent: f64) -> f32 {
    let stepped = (percent / UI_SCALE_STEP_PERCENT).round() * UI_SCALE_STEP_PERCENT / 100.0;
    (stepped as f32).clamp(UI_SCALE_RANGE.0, UI_SCALE_RANGE.1)
}

/// A 0 to 200 % slider in steps of 5 % for a strength of 0.0 to 2.0 (ADR-0136).
pub(super) fn percent_slider(strength: f64) -> RowKind {
    percent_slider_between(strength, 0.0)
}

/// A normalized 0.0..=1.0 value as a 0..=100 % slider in steps of 5 %.
pub(super) fn toolbar_size_slider(value: f64, min: f64, max: f64) -> RowKind {
    RowKind::Slider {
        min,
        max,
        step: 5.0,
        value: (value * 100.0).round(),
    }
}

pub(super) fn normalized_percent_slider(value: f64) -> RowKind {
    RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 5.0,
        value: (value * 100.0).round(),
    }
}

pub(super) fn pixel_slider(min: f64, max: f64, value: f64) -> RowKind {
    RowKind::Slider {
        min,
        max,
        step: 1.0,
        value: value.round(),
    }
}

/// A percent slider from `min` percent to 200, in steps of 5 %.
/// A percent slider of a share from `least` % to all of it.
pub(super) fn share_slider(share: f32, least: f64) -> RowKind {
    RowKind::Slider {
        min: least,
        max: 100.0,
        step: 1.0,
        value: (f64::from(share) * 100.0).round(),
    }
}

pub(super) fn percent_slider_between(strength: f64, min: f64) -> RowKind {
    RowKind::Slider {
        min,
        max: 200.0,
        step: 5.0,
        value: (strength * 100.0).round(),
    }
}
