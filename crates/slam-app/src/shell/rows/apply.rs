//! Values from the screen put into the settings, and the rounding before they are saved.

use super::rates::RateList;
use super::*;
use crate::settings::MIN_UPDATE_HZ;

/// The frame rate a slider's `value` is: 0 is unlimited, a rate out of the limiter's range is
/// refused.
pub(super) fn draw_rate_of(value: f64) -> Option<DrawRate> {
    if value == 0.0 {
        return Some(DrawRate::Unlimited);
    }
    DrawRate::Hz(value.round()).validate().ok()
}

impl Rows {
    /// Writes the new `value` of screen row `row` into `settings`. A row or value of the
    /// wrong kind changes nothing.
    pub fn apply(&self, settings: &mut Settings, row: usize, value: RowValue) {
        let Some(row) = Row::ALL.get(row) else {
            return;
        };
        let percent = |v: f64| round_to(v / 100.0, 2);
        match (row, value) {
            (Row::MasterVolume, RowValue::Slider(v)) => settings.audio.master_volume = percent(v),
            (Row::MusicVolume, RowValue::Slider(v)) => settings.audio.music_volume = percent(v),
            (Row::MenuMusic, RowValue::Toggle(v)) => settings.audio.menu_music = v,
            (Row::MenuMusicVolume, RowValue::Slider(v)) => {
                settings.audio.menu_music_volume = percent(v);
            }
            (Row::QuieterUnfocused, RowValue::Toggle(v)) => settings.audio.quieter_unfocused = v,
            (Row::UnfocusedVolume, RowValue::Slider(v)) => {
                settings.audio.unfocused_volume = percent(v);
            }
            (Row::HitsoundVolume, RowValue::Slider(v)) => {
                settings.audio.hitsound_volume = percent(v);
            }
            (Row::EffectsVolume, RowValue::Slider(v)) => {
                settings.audio.effects_volume = percent(v);
            }
            (Row::Dim, RowValue::Slider(v)) => settings.gameplay.dim = percent(v),
            (Row::Gamma, RowValue::Slider(v)) => {
                let range = settings.gameplay.gamma_range();
                settings.gameplay.gamma = round_to(v, 2).clamp(*range.start(), *range.end());
            }
            (Row::ExtendedGamma, RowValue::Toggle(v)) => settings.gameplay.set_extended_gamma(v),
            (Row::SongSelectDim, RowValue::Slider(v)) => {
                settings.song_select.background_dim = percent(v);
            }
            (Row::SongSelectSetHeight, RowValue::Slider(v)) => {
                settings.song_select.set_height = v.round().clamp(48.0, 120.0) as f32;
            }
            (Row::SongSelectDifficultyHeight, RowValue::Slider(v)) => {
                settings.song_select.difficulty_height = v.round().clamp(30.0, 90.0) as f32;
            }
            (Row::SongSelectCurve, RowValue::Slider(v)) => {
                settings.song_select.curve = (v.clamp(0.0, 2.0) * 10.0).round() as f32 / 10.0;
            }
            (Row::SongSelectInfoWidth, RowValue::Slider(v)) => {
                settings.song_select.info_width = (v.clamp(0.5, 1.5) * 20.0).round() as f32 / 20.0;
            }
            (Row::SongSelectInfoHeight, RowValue::Slider(v)) => {
                settings.song_select.info_height = (v.clamp(0.5, 1.5) * 20.0).round() as f32 / 20.0;
            }
            (Row::SongSelectInfoAutoWidth, RowValue::Toggle(v)) => {
                settings.song_select.info_auto_width = v;
            }
            (Row::SongSelectSelectedPattern, RowValue::Toggle(v)) => {
                settings.song_select.selected_pattern = v;
            }
            (Row::PositionalHitsoundsLevel, RowValue::Slider(v)) => {
                settings.audio.positional_hitsounds_level = percent(v).clamp(0.0, 1.0) as f32;
            }
            (Row::MenuCursorSize, RowValue::Slider(v)) => {
                settings.general.menu_cursor_size =
                    round_to(v, 2).clamp(MENU_CURSOR_SIZE_RANGE.0, MENU_CURSOR_SIZE_RANGE.1);
            }
            (Row::CursorSize, RowValue::Slider(v)) => {
                settings.gameplay.cursor_size =
                    round_to(v, 2).clamp(CURSOR_SIZE_RANGE.0, CURSOR_SIZE_RANGE.1);
            }
            (Row::HoldToConfirm, RowValue::Slider(v)) => {
                settings.gameplay.hold_to_confirm_ms = v.round().clamp(
                    *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.start(),
                    *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.end(),
                );
            }
            (Row::GlobalOffset, RowValue::Slider(v)) => {
                let ms = v.round();
                match self.own_offset_key(settings) {
                    // The first edit makes the device's entry (ADR-0231).
                    Some(key) => {
                        settings.timing.device_offsets.insert(key.to_owned(), ms);
                    }
                    None => settings.timing.global_offset_ms = ms,
                }
            }
            (Row::OffsetPerDevice, RowValue::Toggle(v)) => settings.timing.offset_per_device = v,
            (Row::MouseButtons, RowValue::Toggle(v)) => settings.gameplay.mouse_buttons = v,
            (Row::HighPrecisionMouse, RowValue::Toggle(v)) => {
                settings.input.high_precision_mouse = v;
            }
            (Row::MouseSideButtons, RowValue::Toggle(v)) => {
                settings.input.mouse_side_buttons = v;
            }
            (Row::Sensitivity, RowValue::Slider(v)) => {
                settings.input.sensitivity = InputSettings::clean_sensitivity(v);
            }
            (Row::ScalingMode, RowValue::Choice(i)) => {
                if let Some(mode) = ScalingMode::ALL.get(i) {
                    settings.scaling.mode = *mode;
                }
            }
            (Row::ScalingWidth, RowValue::Slider(v)) => settings.scaling.width = share(v, 0.2),
            (Row::ScalingHeight, RowValue::Slider(v)) => settings.scaling.height = share(v, 0.2),
            (Row::ScalingX, RowValue::Slider(v)) => settings.scaling.x = share(v, 0.0),
            (Row::ScalingY, RowValue::Slider(v)) => settings.scaling.y = share(v, 0.0),
            (Row::ScalingDim, RowValue::Slider(v)) => settings.scaling.dim = share(v, 0.0),
            (Row::ScalingBackground, RowValue::Toggle(v)) => settings.scaling.background = v,
            (Row::MinimiseOnFocusLoss, RowValue::Toggle(v)) => {
                settings.window.minimise_on_focus_loss = v;
            }
            (Row::ShowFps, RowValue::Toggle(v)) => settings.frame.show_fps = v,
            (Row::BeatmapSkins, RowValue::Toggle(v)) => settings.gameplay.beatmap_skins = v,
            (Row::BeatmapSkinOverProfile, RowValue::Toggle(v)) => {
                settings.gameplay.beatmap_skin_over_profile = v;
            }
            (Row::PlayerLoader, RowValue::Toggle(v)) => settings.gameplay.player_loader = v,
            (Row::BeatmapColours, RowValue::Toggle(v)) => settings.gameplay.beatmap_colours = v,
            (Row::BeatmapHitsounds, RowValue::Toggle(v)) => settings.gameplay.beatmap_hitsounds = v,
            (Row::AlwaysPlayFirstComboBreak, RowValue::Toggle(v)) => {
                settings.gameplay.always_play_first_combo_break = v
            }
            (Row::WarningArrows, RowValue::Toggle(v)) => settings.gameplay.warning_arrows = v,
            (Row::PlayfieldBorder, RowValue::Choice(i)) => {
                if let Some(border) = PlayfieldBorder::ALL.get(i) {
                    settings.gameplay.playfield_border = *border;
                }
            }
            (Row::SkipBreaks, RowValue::Toggle(v)) => settings.gameplay.skip_breaks = v,
            (Row::Practice, RowValue::Toggle(v)) => settings.gameplay.practice = v,
            (Row::Countdown, RowValue::Toggle(v)) => settings.gameplay.countdown = v,
            (Row::ServiceSounds, RowValue::Toggle(v)) => settings.gameplay.service_sounds = v,
            (Row::BreakDisplay, RowValue::Choice(i)) => {
                if let Some(display) = BreakDisplay::ALL.get(i) {
                    settings.gameplay.break_display = *display;
                }
            }
            (Row::DisableWinKey, RowValue::Toggle(v)) => settings.gameplay.disable_win_key = v,
            (Row::SnakingIn, RowValue::Toggle(v)) => settings.gameplay.snaking_in = v,
            (Row::SnakingOut, RowValue::Toggle(v)) => settings.gameplay.snaking_out = v,
            (Row::HitLighting, RowValue::Toggle(v)) => settings.gameplay.hit_lighting = v,
            (Row::HitAnimations, RowValue::Toggle(v)) => settings.gameplay.hit_animations = v,
            (Row::ComboBursts, RowValue::Toggle(v)) => settings.gameplay.combo_bursts = v,
            (Row::KeyOverlay, RowValue::Toggle(v)) => settings.gameplay.key_overlay = v,
            (Row::HudAnimations, RowValue::Toggle(v)) => settings.gameplay.hud_animations = v,
            (Row::RestartAnimation, RowValue::Toggle(v)) => settings.gameplay.restart_animation = v,
            (Row::KeyOverlayAnimation, RowValue::Choice(i)) => {
                if let Some(animation) = KeyOverlayAnimation::ALL.get(i) {
                    settings.gameplay.key_overlay_animation = *animation;
                }
            }
            (Row::SkipButton, RowValue::Choice(i)) => {
                if let Some(style) = SkipButtonStyle::ALL.get(i) {
                    settings.gameplay.skip_button = *style;
                }
            }
            (Row::MenuLinks, RowValue::Toggle(v)) => settings.general.menu_links = v,
            (Row::UiStyle, RowValue::Choice(i)) => {
                // The screens with their own setting take the interface's look with it
                // (ADR-0320); choosing the one in force changes nothing.
                if let Some(style) = UiStyle::ALL.get(i)
                    && settings.general.ui_style != *style
                {
                    style.apply_to(settings);
                }
            }
            (Row::MenuStyle, RowValue::Choice(i)) => {
                if let Some(style) = MenuStyle::ALL.get(i) {
                    settings.general.menu_style = *style;
                }
            }
            (Row::ToolbarStyle, RowValue::Choice(i)) => {
                if let Some(style) = ToolbarStyle::ALL.get(i) {
                    settings.general.toolbar_style = *style;
                }
            }
            (Row::ToolbarVisibility, RowValue::Choice(i)) => {
                if let Some(mode) = ToolbarVisibility::ALL.get(i) {
                    settings.general.toolbar_visibility = *mode;
                }
            }
            (Row::PinnedStyle, RowValue::Choice(i)) => {
                if let Some(style) = PinnedStyle::ALL.get(i) {
                    settings.general.pinned_style = *style;
                }
            }
            (Row::ToolbarPlayer, RowValue::Choice(i)) => {
                if let Some(player) = ToolbarPlayer::ALL.get(i) {
                    settings.general.toolbar_player = *player;
                }
            }
            (Row::ToolbarTransparency, RowValue::Slider(v)) => {
                settings.general.toolbar_transparency = normalized_percent_from_slider(v);
            }
            (Row::ToolbarBlur, RowValue::Slider(v)) => {
                settings.general.toolbar_blur = normalized_percent_from_slider(v);
            }
            (Row::ToolbarHeight, RowValue::Slider(v)) => {
                settings.general.toolbar_height = v.round().clamp(28.0, 80.0);
            }
            (Row::ToolbarIconSize, RowValue::Slider(v)) => {
                settings.general.toolbar_icon_size = (v.round() / 100.0).clamp(0.25, 0.85);
            }
            (Row::ToolbarGridSnap, RowValue::Toggle(v)) => settings.general.toolbar_grid_snap = v,
            (Row::ToolbarGridSize, RowValue::Slider(v)) => {
                settings.general.toolbar_grid_size = v.round().clamp(4.0, 64.0);
            }
            (Row::ToolbarPlayerScale, RowValue::Slider(v)) => {
                settings.general.toolbar_player_scale = (v.round() / 100.0).clamp(0.75, 1.5);
            }
            (Row::ToolbarChipWidth, RowValue::Slider(v)) => {
                settings.general.toolbar_chip_width = (v.round() / 100.0).clamp(0.60, 2.00);
            }
            (Row::ToolbarPopupWidth, RowValue::Slider(v)) => {
                settings.general.toolbar_popup_width = (v.round() / 100.0).clamp(0.70, 1.60);
            }
            (Row::ToolbarPopupHeight, RowValue::Slider(v)) => {
                settings.general.toolbar_popup_height = (v.round() / 100.0).clamp(0.75, 1.50);
            }
            (Row::ToolbarMarginTop, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_top = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarMarginRight, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_right = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarMarginBottom, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_bottom = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarMarginLeft, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_left = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarShadowStrength, RowValue::Slider(v)) => {
                settings.general.toolbar_shadow_strength = percent_from_slider(v);
            }
            (Row::ToolbarFadeLength, RowValue::Slider(v)) => {
                settings.general.toolbar_fade_length =
                    round_to((v / 5.0).round() * 5.0 / 100.0, 2).clamp(0.0, 4.0);
            }
            (Row::ResultsLayout, RowValue::Choice(i)) => match ResultsChoice::OFFERED.get(i) {
                Some(choice) => {
                    // The old setting's choice stays as it is while the same is shown.
                    if settings.results.is_own() || settings.results.choice().shown() != *choice {
                        settings.results.layout = choice.id().to_owned();
                    }
                }
                None => {
                    if let Some((id, _)) =
                        self.results_layouts.get(i - ResultsChoice::OFFERED.len())
                    {
                        settings.results.layout = id.clone();
                    }
                }
            },
            (Row::ResultsToolbar, RowValue::Choice(i)) => {
                if let Some(mode) = ResultsToolbar::ALL.get(i) {
                    settings.general.results_toolbar = *mode;
                }
            }
            (Row::Rules, RowValue::Choice(i)) => {
                if let Some(profile) = RulesProfile::ALL.get(i) {
                    settings.gameplay.rules = *profile;
                }
            }
            (Row::PauseMenuStyle, RowValue::Choice(i)) => {
                if let Some(style) = PauseMenuStyle::ALL.get(i) {
                    settings.gameplay.pause_menu_style = *style;
                }
            }
            (Row::PauseMenuScale, RowValue::Slider(v)) => {
                settings.gameplay.pause_menu_scale = scale_from_percent(v);
            }
            (Row::CursorTrail, RowValue::Toggle(v)) => settings.gameplay.cursor_trail = v,
            (Row::CursorRipple, RowValue::Toggle(v)) => settings.gameplay.cursor_ripple = v,
            (Row::AutoCursorSize, RowValue::Toggle(v)) => {
                settings.gameplay.auto_cursor_size = v;
            }
            (Row::Skin, RowValue::Choice(i)) => {
                let before = settings.skin.name.clone();
                match i {
                    0 => settings.skin.name = None,
                    _ => {
                        if let Some(name) = self.skins.get(i - 1) {
                            settings.skin.name = Some(name.clone());
                        }
                    }
                }
                // A preset belongs to its skin (ADR-0194).
                if settings.skin.name != before {
                    settings.skin.profile = None;
                }
            }
            (Row::SkinHotkeysScope, RowValue::Choice(i)) => {
                if let Some(scope) = SkinHotkeyScope::ALL.get(i) {
                    settings.skin.hotkeys_scope = *scope;
                }
            }
            (Row::SkinHotkeyToast, RowValue::Toggle(v)) => settings.skin.hotkey_toast = v,
            (Row::SkinApplyInPlay, RowValue::Choice(i)) => {
                if let Some(timing) = ReskinTiming::ALL.get(i) {
                    settings.skin.apply_in_play = *timing;
                }
            }
            (Row::SkinProfile, RowValue::Choice(i)) => match i {
                0 => settings.skin.profile = None,
                _ => {
                    if let Some(name) = self.profiles.get(i - 1) {
                        settings.skin.profile = Some(name.clone());
                    }
                }
            },
            (Row::HudLayout, RowValue::Choice(i)) => {
                if let Some(id) = self.layout_id(i) {
                    settings.hud.layout = id;
                }
            }
            (Row::HudMeterScale, RowValue::Slider(v)) => {
                let percent = v
                    .round()
                    .clamp(METER_SCALE_PERCENT.0, METER_SCALE_PERCENT.1);
                settings.hud.stable_meter_scale = (percent / 100.0) as f32;
            }
            (Row::Intro, RowValue::Toggle(v)) => settings.general.intro = v,
            (Row::IntroVoice, RowValue::Toggle(v)) => settings.general.intro_voice = v,
            (Row::DiscordPresence, RowValue::Toggle(v)) => settings.general.discord_presence = v,
            (Row::FileAssociations, RowValue::Toggle(v)) => settings.general.file_associations = v,
            (Row::UpdatesCheck, RowValue::Toggle(v)) => settings.updates.check = v,
            (Row::UpdatesChannel, RowValue::Choice(i)) => {
                if let Some(channel) = Channel::ALL.get(i) {
                    settings.updates.channel = *channel;
                }
            }
            (Row::Effects, RowValue::Toggle(v)) => settings.general.effects = v,
            (Row::ParallaxEnabled, RowValue::Toggle(v)) => settings.general.parallax_enabled = v,
            (Row::Parallax, RowValue::Slider(v)) => {
                settings.general.parallax = percent_from_slider(v);
            }
            (Row::Blur, RowValue::Toggle(v)) => settings.general.blur = v,
            (Row::BlurStrength, RowValue::Slider(v)) => {
                settings.general.blur_strength = percent_from_slider(v);
            }
            (Row::Shadows, RowValue::Toggle(v)) => settings.general.shadows = v,
            (Row::ShadowStrength, RowValue::Slider(v)) => {
                settings.general.shadow_strength = percent_from_slider(v);
            }
            (Row::MenuCursorRotate, RowValue::Toggle(v)) => settings.general.cursor_rotate = v,
            (Row::MenuCursorSpin, RowValue::Toggle(v)) => settings.general.cursor_spin = v,
            (Row::MenuCursorTrail, RowValue::Toggle(v)) => settings.general.cursor_trail = v,
            (Row::MenuCursorRipple, RowValue::Toggle(v)) => settings.general.cursor_ripple = v,
            (Row::MenuScale, RowValue::Slider(v)) => {
                settings.general.menu_scale = scale_from_percent(v);
            }
            (Row::GameScale, RowValue::Slider(v)) => {
                settings.general.game_scale = scale_from_percent(v);
            }
            (Row::ScreenshotFormat, RowValue::Choice(i)) => {
                if let Some(format) = ScreenshotFormat::ALL.get(i) {
                    settings.general.screenshot_format = *format;
                }
            }
            (Row::ScreenshotQuality, RowValue::Slider(v)) => {
                settings.general.screenshot_quality = v.round().clamp(1.0, 100.0) as u8;
            }
            (Row::ColourScheme, RowValue::Choice(i)) => {
                if let Some(scheme) = ColourScheme::ALL.get(i) {
                    settings.general.colour_scheme = *scheme;
                }
            }
            (Row::VolumeOverlay, RowValue::Choice(i)) => {
                if let Some(style) = OverlayStyle::ALL.get(i) {
                    settings.general.volume_overlay = *style;
                }
            }
            (Row::Animations, RowValue::Choice(i)) => {
                if let Some(mode) = Animations::ALL.get(i) {
                    settings.general.animations = *mode;
                }
            }
            (Row::AnimationSpeed, RowValue::Slider(v)) => {
                settings.general.animation_speed = percent_from_slider(v).clamp(0.5, 2.0);
            }
            (Row::ShowHotkeyHints, RowValue::Toggle(v)) => settings.general.show_hotkey_hints = v,
            (Row::OriginalMetadata, RowValue::Toggle(v)) => settings.general.original_metadata = v,
            (Row::SongSelectDifficultyInfo, RowValue::Choice(i)) => {
                if let Some(info) = DifficultyInfo::ALL.get(i) {
                    settings.song_select.difficulty_info = *info;
                }
            }
            (Row::SongSelectModHotkeys, RowValue::Choice(i)) => {
                if let Some(style) = ModHotkeyStyle::ALL.get(i) {
                    settings.song_select.mod_hotkeys = *style;
                }
            }
            (Row::SongSelectThumbnails, RowValue::Choice(i)) => {
                if let Some(thumbnails) = Thumbnails::ALL.get(i) {
                    settings.song_select.thumbnails = *thumbnails;
                }
            }
            (Row::SongSelectThumbnailStyle, RowValue::Choice(i)) => {
                if let Some(style) = ThumbnailStyle::ALL.get(i) {
                    settings.song_select.thumbnail_style = *style;
                }
            }
            (Row::MenuCursor, RowValue::Choice(i)) => {
                if let Some(style) = CursorStyle::ALL.get(i) {
                    settings.general.menu_cursor = *style;
                }
            }
            (Row::CursorStyle, RowValue::Choice(i)) => {
                if let Some(style) = CursorStyle::ALL.get(i) {
                    settings.gameplay.cursor_style = *style;
                }
            }
            (Row::MenuBackground, RowValue::Choice(i)) => {
                if let Some(background) = MenuBackground::ALL.get(i) {
                    settings.general.menu_background = *background;
                }
            }
            (Row::MenuSoundsVolume, RowValue::Slider(v)) => {
                settings.audio.menu_sounds_volume = (v / 100.0).clamp(0.0, 1.0);
            }
            (Row::MenuSounds, RowValue::Choice(i)) => {
                if let Some(sounds) = MenuSounds::ALL.get(i) {
                    settings.audio.menu_sounds = *sounds;
                }
            }
            (Row::Language, RowValue::Choice(i)) => {
                if let Some(language) = BUILTIN_LANGUAGES.get(i) {
                    settings.general.language = Some(language.langid.to_owned());
                }
            }
            (Row::HitsoundDelay, RowValue::Choice(i)) => {
                if let Some(delay) = HitsoundDelay::ALL.get(i) {
                    settings.audio.hitsound_delay = *delay;
                }
            }
            (Row::Backend, RowValue::Choice(i)) => {
                if let Some(backend) = self.backends.get(i) {
                    settings.audio.backend = backend.clone();
                }
            }
            (Row::Device, RowValue::Choice(i)) => {
                if let Some(device) = self.devices.get(i) {
                    settings.audio.device = device.id.clone();
                }
            }
            (Row::BufferFrames, RowValue::Choice(i)) => {
                if let Some(frames) = self.buffers.get(i) {
                    settings.audio.buffer_frames = *frames;
                }
            }
            (Row::DrawRate, RowValue::Choice(i)) => self.choose_rate(RateList::Draw, settings, i),
            (Row::MenuDrawRate, RowValue::Choice(i)) => {
                self.choose_rate(RateList::MenuDraw, settings, i)
            }
            (Row::UpdateRate, RowValue::Choice(i)) => {
                self.choose_rate(RateList::Update, settings, i)
            }
            (Row::UpdateHz, RowValue::Slider(hz)) => {
                self.hold_custom(RateList::Update, settings);
                if (MIN_UPDATE_HZ..=slam_engine::limiter::MAX_HZ).contains(&hz.round()) {
                    settings.frame.update_hz = hz.round();
                }
            }
            (Row::DrawHz, RowValue::Slider(hz)) => {
                self.hold_custom(RateList::Draw, settings);
                if let Some(rate) = draw_rate_of(hz) {
                    settings.frame.draw = rate;
                }
            }
            (Row::MenuDrawHz, RowValue::Slider(hz)) => {
                self.hold_custom(RateList::MenuDraw, settings);
                if let Some(rate) = draw_rate_of(hz) {
                    settings.frame.menu_draw = rate;
                }
            }
            (Row::FpsCorner, RowValue::Choice(i)) => {
                if let Some(corner) = FpsCorner::ALL.get(i) {
                    settings.frame.fps_corner = *corner;
                }
            }
            (Row::ScreenMode, RowValue::Choice(i)) => {
                if let Some(mode) = WindowMode::ALL.get(i) {
                    settings.window.mode = *mode;
                }
            }
            (Row::VideoDriver, RowValue::Choice(i)) => {
                if let Some(driver) = VideoDriver::ALL.get(i) {
                    settings.window.video_driver = *driver;
                }
            }
            (Row::Renderer, RowValue::Choice(i)) => {
                if let Some(renderer) = RendererChoice::ALL.get(i) {
                    settings.window.renderer = *renderer;
                }
            }
            (Row::Display, RowValue::Choice(i)) => {
                if i < self.displays.displays.len() {
                    settings.window.display = u8::try_from(i).unwrap_or(u8::MAX);
                }
            }
            (Row::FullscreenSize, RowValue::Choice(i)) => {
                if let Some(size) = self
                    .shown_display(settings)
                    .and_then(|(_, sizes)| sizes.fullscreen.get(i))
                {
                    settings.window.fullscreen_size = *size;
                }
            }
            (Row::WindowedSize, RowValue::Choice(i)) => {
                if let Some((_, sizes)) = self.shown_display(settings)
                    && let Some(&size) = sizes.windowed.get(i)
                    && size != settings.window.windowed_size
                {
                    let (size, position) = crate::displays::fit_windowed(
                        size,
                        sizes.bounds,
                        sizes.usable,
                        self.title_bar as f32,
                    );
                    settings.window.windowed_size = size;
                    settings.window.windowed_position = position;
                }
            }
            (Row::FpsMode, RowValue::Choice(i)) => {
                if let Some(mode) = slam_play::FpsMode::ALL.get(i) {
                    settings.frame.fps_mode = *mode;
                }
            }
            (Row::FpsScreens, RowValue::Choice(i)) => {
                if let Some(screens) = FpsScreens::ALL.get(i) {
                    settings.frame.fps_screens = *screens;
                }
            }
            _ => {}
        }
    }
}

pub(super) fn normalized_percent_from_slider(value: f64) -> f64 {
    round_to((value / 5.0).round() * 5.0 / 100.0, 2).clamp(0.0, 1.0)
}

/// The share a percent slider's value stands for.
pub(super) fn share(value: f64, least: f64) -> f32 {
    round_to(value.round() / 100.0, 2).clamp(least, 1.0) as f32
}

/// The strength, 0.0 to 2.0, of a percent slider's value, in steps of 5 %.
pub(super) fn percent_from_slider(value: f64) -> f64 {
    round_to((value / 5.0).round() * 5.0 / 100.0, 2).clamp(0.0, 2.0)
}

pub(super) fn round_to(value: f64, decimals: i32) -> f64 {
    let factor = 10_f64.powi(decimals);
    (value * factor).round() / factor
}

/// Rounds the values the sliders edit to their steps, so that the file holds `0.3` and not
/// `0.30000000000000004`: volumes and the dim to two decimals, the offset to whole
/// milliseconds.
pub fn round_for_save(settings: &mut Settings) {
    let audio = &mut settings.audio;
    for volume in [
        &mut audio.master_volume,
        &mut audio.music_volume,
        &mut audio.hitsound_volume,
        &mut audio.effects_volume,
        &mut settings.gameplay.dim,
        &mut settings.song_select.background_dim,
        &mut settings.general.parallax,
        &mut settings.general.blur_strength,
        &mut settings.general.shadow_strength,
        &mut settings.general.toolbar_transparency,
        &mut settings.general.toolbar_blur,
        &mut settings.general.toolbar_shadow_strength,
        &mut settings.general.toolbar_fade_length,
        &mut settings.general.toolbar_icon_size,
        &mut settings.general.toolbar_chip_width,
        &mut settings.general.toolbar_popup_width,
        &mut settings.general.toolbar_popup_height,
        &mut settings.general.toolbar_player_scale,
        &mut settings.general.animation_speed,
    ] {
        *volume = round_to(*volume, 2);
    }
    settings.general.toolbar_grid_size = settings.general.toolbar_grid_size.round();
    settings.general.toolbar_height = settings.general.toolbar_height.round();
    settings.general.toolbar_margin_top = settings.general.toolbar_margin_top.round();
    settings.general.toolbar_margin_right = settings.general.toolbar_margin_right.round();
    settings.general.toolbar_margin_bottom = settings.general.toolbar_margin_bottom.round();
    settings.general.toolbar_margin_left = settings.general.toolbar_margin_left.round();
    settings.audio.positional_hitsounds_level =
        round_to(f64::from(settings.audio.positional_hitsounds_level), 2) as f32;
    settings.input.sensitivity = InputSettings::clean_sensitivity(settings.input.sensitivity);
    settings.timing.global_offset_ms = settings.timing.global_offset_ms.round();
    for ms in settings.timing.device_offsets.values_mut() {
        *ms = ms.round();
    }
    settings.song_select.set_height = settings.song_select.set_height.round();
    settings.song_select.difficulty_height = settings.song_select.difficulty_height.round();
}
