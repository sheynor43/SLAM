//! The rows' texts: names, hints, options and what the search looks in.

use super::rates::{self, RateList};
use super::*;

/// What the Windows key row says: Linux blocks every desktop shortcut, not one key.
pub(super) const WIN_KEY_LABEL: &str = if cfg!(windows) {
    "settings-gameplay-disable-win-key"
} else {
    "settings-gameplay-disable-shortcuts"
};

/// `value` with at most one decimal and the language's separator.
pub(super) fn one_decimal(localizer: &Localizer, value: f64) -> String {
    let text = format!("{value:.1}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    let separator = localizer.format("number-decimal-separator", None);
    text.replace('.', &separator)
}

/// The latency line under the buffer size (ADR-0210): the time `frames` frames take at
/// `rate` hertz, "≈1.3 ms of output latency at 48 kHz". A rate of 0 (the output is not
/// open yet) is assumed to be 48 kHz, and not named.
pub fn latency_text(localizer: &Localizer, frames: u32, rate: u32) -> String {
    let known = rate > 0;
    let hertz = if known { rate } else { 48_000 };
    let ms = f64::from(frames) * 1000.0 / f64::from(hertz);
    let mut args = FluentArgs::new();
    args.set("ms", one_decimal(localizer, ms));
    if !known {
        return localizer
            .format("settings-audio-latency-unknown", Some(&args))
            .into_owned();
    }
    args.set("rate", one_decimal(localizer, f64::from(hertz) / 1000.0));
    localizer
        .format("settings-audio-latency", Some(&args))
        .into_owned()
}

impl Rows {
    /// What the search of the settings panel looks in, per row (ADR-0095, ADR-0167): the
    /// row's name and its section's, in every built-in language (so a Russian word finds a
    /// row under an English interface and the other way round) and in the language shown,
    /// lowercased. Allocates: the panel asks for it as it opens.
    pub fn search_texts(localizer: &Localizer) -> Arc<[Box<str>]> {
        // Only the names and the hints are looked in (ADR-0210), in every built-in
        // language and the one shown; not the sections', groups' or values' names.
        let text = |keys: &[&str]| {
            let mut fields = Vec::new();
            for key in keys {
                fields.push(localizer.format(key, None));
                fields.extend(localizer.format_every_language(key));
            }
            let fields: Vec<&str> = fields.iter().map(|f| f.as_ref()).collect();
            slam_ui::song_select::search_text(&fields).into_boxed_str()
        };
        Row::ALL
            .iter()
            // A rate's number field is found with its list.
            .map(|row| RateList::of_field(*row).map_or(*row, RateList::list_row))
            .map(|row| match row.hint_key() {
                // A strip and a status line are not found: they name nothing to change.
                _ if matches!(row, Row::SkinPreview | Row::UpdatesVersion) => Box::from(""),
                Some(hint) => text(&[row.label_key(), hint]),
                None => text(&[row.label_key()]),
            })
            .chain(crate::shell::otd::search_keys().map(|key| text(&[key])))
            .chain(crate::shell::sounds_page::search_keys().map(|key| text(&[key])))
            .collect()
    }

    /// The screen's texts in the language of `localizer`.
    pub fn labels(&self, localizer: &Localizer) -> SettingsLabels {
        let text = |key: &str| localizer.format(key, None).into_owned();
        let number = |key: &str, value: String| {
            let mut args = FluentArgs::new();
            args.set("value", value);
            localizer.format(key, Some(&args)).into_owned()
        };
        let rows = Row::ALL
            .iter()
            .map(|row| {
                let options = match row {
                    Row::Backend => self
                        .backends
                        .iter()
                        .map(|b| match b {
                            Some(name) => name.clone(),
                            None => text("settings-option-default"),
                        })
                        .collect(),
                    Row::Device => device_labels(localizer, &self.devices),
                    Row::BufferFrames => self
                        .buffers
                        .iter()
                        .map(|n| number("settings-option-frames", n.to_string()))
                        .collect(),
                    Row::FpsCorner => FpsCorner::ALL
                        .iter()
                        .map(|corner| text(corner_key(*corner)))
                        .collect(),
                    Row::HitsoundDelay => HitsoundDelay::ALL
                        .iter()
                        .map(|delay| text(delay_key(*delay)))
                        .collect(),
                    Row::SkipButton => SkipButtonStyle::ALL
                        .iter()
                        .map(|style| text(skip_button_key(*style)))
                        .collect(),
                    Row::ScreenshotFormat => ScreenshotFormat::ALL
                        .iter()
                        .map(|format| text(screenshot_format_key(*format)))
                        .collect(),
                    Row::ResultsLayout => results_layout_options(localizer, &self.results_layouts),
                    Row::DrawRate => rates::item_names(localizer, RateList::Draw),
                    Row::MenuDrawRate => rates::item_names(localizer, RateList::MenuDraw),
                    Row::UpdateRate => rates::item_names(localizer, RateList::Update),
                    Row::ResultsToolbar => ResultsToolbar::ALL
                        .iter()
                        .map(|mode| text(results_toolbar_key(*mode)))
                        .collect(),
                    Row::UiStyle => vec![
                        text("settings-option-ui-style-slam"),
                        text("settings-option-ui-style-stable"),
                    ],
                    Row::MenuStyle => MenuStyle::ALL
                        .iter()
                        .map(|style| text(menu_style_key(*style)))
                        .collect(),
                    Row::ToolbarStyle => ToolbarStyle::ALL
                        .iter()
                        .map(|style| text(toolbar_style_key(*style)))
                        .collect(),
                    Row::ToolbarVisibility => ToolbarVisibility::ALL
                        .iter()
                        .map(|mode| text(mode.label_key()))
                        .collect(),
                    Row::PinnedStyle => PinnedStyle::ALL
                        .iter()
                        .map(|style| text(pinned_style_key(*style)))
                        .collect(),
                    Row::ToolbarPlayer => ToolbarPlayer::ALL
                        .iter()
                        .map(|player| text(toolbar_player_key(*player)))
                        .collect(),
                    Row::UpdatesChannel => Channel::ALL
                        .iter()
                        .map(|channel| text(channel_key(*channel)))
                        .collect(),
                    Row::Rules => RulesProfile::ALL
                        .iter()
                        .map(|profile| text(rules_profile_key(*profile)))
                        .collect(),
                    Row::PauseMenuStyle => PauseMenuStyle::ALL
                        .iter()
                        .map(|style| text(pause_menu_style_key(*style)))
                        .collect(),
                    Row::ScalingMode => ScalingMode::ALL
                        .iter()
                        .map(|mode| text(scaling_mode_key(*mode)))
                        .collect(),
                    Row::PlayfieldBorder => PlayfieldBorder::ALL
                        .iter()
                        .map(|border| text(playfield_border_key(*border)))
                        .collect(),
                    Row::BreakDisplay => BreakDisplay::ALL
                        .iter()
                        .map(|display| text(break_display_key(*display)))
                        .collect(),
                    Row::KeyOverlayAnimation => KeyOverlayAnimation::ALL
                        .iter()
                        .map(|animation| text(key_animation_key(*animation)))
                        .collect(),
                    Row::ColourScheme => ColourScheme::ALL
                        .iter()
                        .map(|scheme| text(scheme.label_key()))
                        .collect(),
                    Row::VolumeOverlay => OverlayStyle::ALL
                        .iter()
                        .map(|style| text(style.label_key()))
                        .collect(),
                    Row::Animations => Animations::ALL
                        .iter()
                        .map(|mode| text(mode.label_key()))
                        .collect(),
                    Row::SongSelectDifficultyInfo => DifficultyInfo::ALL
                        .iter()
                        .map(|i| text(difficulty_info_key(*i)))
                        .collect(),
                    Row::SongSelectModHotkeys => ModHotkeyStyle::ALL
                        .iter()
                        .map(|h| {
                            text(match h {
                                ModHotkeyStyle::Sequential => {
                                    "settings-song-select-mod-hotkeys-sequential"
                                }
                                ModHotkeyStyle::Classic => {
                                    "settings-song-select-mod-hotkeys-classic"
                                }
                            })
                        })
                        .collect(),
                    Row::SongSelectThumbnails => Thumbnails::ALL
                        .iter()
                        .map(|t| text(thumbnails_key(*t)))
                        .collect(),
                    Row::SongSelectThumbnailStyle => ThumbnailStyle::ALL
                        .iter()
                        .map(|t| text(thumbnail_style_key(*t)))
                        .collect(),
                    Row::MenuCursor | Row::CursorStyle => CursorStyle::ALL
                        .iter()
                        .map(|style| text(cursor_style_key(*style)))
                        .collect(),
                    Row::MenuBackground => MenuBackground::ALL
                        .iter()
                        .map(|background| text(menu_background_key(*background)))
                        .collect(),
                    Row::MenuSounds => MenuSounds::ALL
                        .iter()
                        .map(|sounds| text(menu_sounds_key(*sounds)))
                        .collect(),
                    Row::FpsMode => slam_play::FpsMode::ALL
                        .iter()
                        .map(|mode| text(fps_mode_key(*mode)))
                        .collect(),
                    Row::FpsScreens => FpsScreens::ALL
                        .iter()
                        .map(|screens| text(screens_key(*screens)))
                        .collect(),
                    Row::Skin => skin_options(localizer, &self.skins),
                    Row::SkinActions => vec![
                        text("settings-skin-action-rename"),
                        text("settings-skin-action-export"),
                        text("settings-skin-action-delete"),
                    ],
                    Row::SkinProfile => profile_options(localizer, &self.profiles),
                    Row::SkinHotkeysScope => SkinHotkeyScope::ALL
                        .iter()
                        .map(|scope| text(skin_scope_key(*scope)))
                        .collect(),
                    Row::SkinApplyInPlay => ReskinTiming::ALL
                        .iter()
                        .map(|timing| text(reskin_timing_key(*timing)))
                        .collect(),
                    Row::HudLayout => layout_options(localizer, &self.layouts),
                    // Each language by its own name, as lazer.
                    Row::Language => BUILTIN_LANGUAGES
                        .iter()
                        .map(|l| {
                            localizer
                                .language_name(l.langid)
                                .map_or_else(|| l.langid.to_owned(), Cow::into_owned)
                        })
                        .collect(),
                    Row::ScreenMode => WindowMode::ALL
                        .iter()
                        .map(|mode| text(mode_key(*mode)))
                        .collect(),
                    Row::VideoDriver => VideoDriver::ALL
                        .iter()
                        .map(|driver| text(video_driver_key(*driver)))
                        .collect(),
                    Row::Renderer => RendererChoice::ALL
                        .iter()
                        .map(|renderer| text(renderer_key(*renderer)))
                        .collect(),
                    Row::UpdatesVersion => crate::shell::updates::BADGE_KEYS
                        .iter()
                        .map(|key| text(key))
                        .collect(),
                    _ => Vec::new(),
                };
                let unit = match row {
                    Row::GlobalOffset | Row::HoldToConfirm => text("settings-unit-ms"),
                    Row::MasterVolume
                    | Row::MusicVolume
                    | Row::MenuMusicVolume
                    | Row::UnfocusedVolume
                    | Row::MenuSoundsVolume
                    | Row::HitsoundVolume
                    | Row::EffectsVolume
                    | Row::Parallax
                    | Row::AnimationSpeed
                    | Row::ToolbarTransparency
                    | Row::ToolbarBlur
                    | Row::ToolbarShadowStrength
                    | Row::ToolbarFadeLength
                    | Row::ToolbarIconSize
                    | Row::ToolbarPlayerScale
                    | Row::ToolbarChipWidth
                    | Row::ToolbarPopupWidth
                    | Row::ToolbarPopupHeight
                    | Row::BlurStrength
                    | Row::ShadowStrength
                    | Row::Dim
                    | Row::SongSelectDim
                    | Row::MenuScale
                    | Row::GameScale
                    | Row::HudMeterScale
                    | Row::PauseMenuScale
                    | Row::ScalingWidth
                    | Row::ScalingHeight
                    | Row::ScalingX
                    | Row::ScalingY
                    | Row::ScalingDim
                    | Row::PositionalHitsoundsLevel => text("settings-unit-percent"),
                    Row::ToolbarHeight
                    | Row::ToolbarMarginTop
                    | Row::ToolbarMarginRight
                    | Row::ToolbarMarginBottom
                    | Row::ToolbarMarginLeft
                    | Row::ToolbarGridSize => text("settings-unit-px"),
                    Row::Sensitivity | Row::CursorSize | Row::MenuCursorSize => {
                        text("settings-unit-times")
                    }
                    Row::UpdateHz => text("settings-unit-hz"),
                    Row::DrawHz | Row::MenuDrawHz => text("settings-unit-fps"),
                    _ => String::new(),
                };
                let button = match row {
                    Row::ResetKeys => text("settings-keys-reset-button"),
                    Row::ResetAll => text("settings-general-reset-all-button"),
                    Row::ToolbarResetLayout => text("settings-toolbar-reset-layout-button"),
                    Row::MenuSoundsReset => text("settings-audio-menu-sounds-reset-button"),
                    Row::QuickSetup => text("settings-general-quick-setup-button"),
                    Row::OpenDataFolder => text("settings-general-data-folder-button"),
                    Row::MoveDataFolder => text("settings-general-move-data-button"),
                    Row::OpenLogFile => text("settings-general-log-file-button"),
                    // The placeholder of an empty folder.
                    Row::SongsFolder => text("settings-library-songs-folder-none"),
                    Row::FeedbackHome => text("settings-feedback-home-button"),
                    Row::Documents => text("settings-feedback-documents-button"),
                    Row::Support => text("settings-feedback-support-button"),
                    Row::FeedbackBug => text("settings-feedback-bug-button"),
                    Row::FeedbackFeature => text("settings-feedback-feature-button"),
                    // Its text is the updater's status, which the screen is given.
                    Row::UpdatesStatus => String::new(),
                    Row::UpdatesInstall => text("settings-updates-install-button"),
                    Row::UpdatesRestart => text("settings-updates-restart-button"),
                    Row::UpdatesPage => text("settings-updates-page-button"),
                    Row::SkinBuilder => text("settings-skin-builder-button"),
                    Row::HudLayouts => text("settings-skin-hud-layouts-button"),
                    Row::ResultsLayouts => text("settings-general-results-layouts-button"),
                    _ => String::new(),
                };
                // Lazer shows the stereo separation at zero as "Disabled".
                let zero_text = match row {
                    Row::PositionalHitsoundsLevel => text("settings-option-disabled"),
                    _ => String::new(),
                };
                let field = match RateList::of_field(*row) {
                    Some(list) => {
                        let mut range = FluentArgs::new();
                        range.set("min", list.min_hz() as i64);
                        range.set("max", slam_engine::limiter::MAX_HZ as i64);
                        let unit = if list == RateList::Update {
                            "settings-unit-hz"
                        } else {
                            "settings-unit-fps"
                        };
                        range.set("unit", text(unit));
                        slam_ui::settings_screen::FieldTexts {
                            hints: [
                                "settings-skin-rename-key-save",
                                "settings-rate-apply",
                                "settings-search-key-clear",
                                "settings-skin-rename-cancel",
                            ]
                            .map(text)
                            .to_vec(),
                            error: localizer
                                .format("settings-rate-error", Some(&range))
                                .into_owned(),
                        }
                    }
                    None => Default::default(),
                };
                let mut hint = row.hint_key().map(text).unwrap_or_default();
                if *row == Row::HighPrecisionMouse && PLATFORM_WARNING {
                    // The platform's warning follows the plain description.
                    hint.push('\n');
                    hint.push_str(&text("settings-input-high-precision-warning"));
                }
                // A tile's title is what its button said.
                let label = if matches!(
                    row,
                    Row::FeedbackHome
                        | Row::FeedbackBug
                        | Row::FeedbackFeature
                        | Row::Documents
                        | Row::Support
                ) {
                    button.clone()
                } else if *row == Row::UpdatesVersion {
                    let mut args = FluentArgs::new();
                    args.set("version", env!("CARGO_PKG_VERSION"));
                    localizer.format(row.label_key(), Some(&args)).into_owned()
                } else if RateList::of_field(*row).is_some() {
                    // The list above names the rate.
                    String::new()
                } else {
                    text(row.label_key())
                };
                let subtitle = match row {
                    Row::FeedbackHome => text("settings-feedback-home-subtitle"),
                    Row::Documents => text("settings-feedback-documents-subtitle"),
                    Row::Support => text("settings-feedback-support-subtitle"),
                    Row::FeedbackBug => text("settings-feedback-bug-subtitle"),
                    Row::FeedbackFeature => text("settings-feedback-feature-subtitle"),
                    Row::SkinActions => text("settings-skin-delete-caption"),
                    Row::Design => text("settings-general-design-description"),
                    Row::Sounds => text("settings-audio-sounds-description"),
                    _ => String::new(),
                };
                RowLabels {
                    label,
                    icon: row.icon(),
                    icons: Vec::new(),
                    centred: false,
                    external: row.external(),
                    subtitle,
                    unit,
                    options,
                    notes: RateList::of_list(*row)
                        .map(|rate| rates::item_notes(localizer, rate))
                        .unwrap_or_default(),
                    button,
                    shows_value: *row == Row::SongsFolder,
                    // Lazer shows the cursor size as `{v:0.##}x`.
                    trim_zeros: matches!(
                        row,
                        Row::Sensitivity | Row::CursorSize | Row::MenuCursorSize | Row::Gamma
                    ),
                    zero_text,
                    field,
                    hint,
                    // The status line takes the state's text (ADR-0185).
                    dynamic_label: matches!(
                        row,
                        Row::UpdatesStatus | Row::BufferLatency | Row::OffsetDevice
                    ),
                    picker: (*row == Row::Skin).then(|| skin_picker_labels(localizer)),
                }
            })
            .chain(crate::shell::otd::labels(localizer))
            .chain(crate::shell::sounds_page::labels(localizer))
            .collect();
        let count = |n: usize| {
            let mut args = FluentArgs::new();
            args.set("count", n as i64);
            localizer
                .format("settings-search-results", Some(&args))
                .into_owned()
        };
        SettingsLabels {
            toolbar_pin_names: [
                (Row::Dim, "toolbar-pin-background"),
                (Row::SongSelectDim, "toolbar-pin-background"),
                (Row::GlobalOffset, "toolbar-pin-offset"),
                (Row::MusicVolume, "toolbar-pin-music"),
                (Row::MenuMusicVolume, "toolbar-pin-music"),
            ]
            .into_iter()
            .filter_map(|(row, key)| {
                let index = Row::ALL.iter().position(|candidate| *candidate == row)?;
                Some((index, text(key)))
            })
            .collect(),
            toolbar_icon_hint: text("settings-toolbar-icon-hint"),
            back: text("common-button-back"),
            stable: super::stable::labels(localizer),
            results: (0..=slam_ui::settings_screen::MAX_ROWS)
                .map(count)
                .collect(),
            search_hints: [
                "settings-search-key-move",
                "settings-search-move",
                "settings-search-key-edit",
                "settings-search-edit",
                "settings-search-key-clear",
                "settings-search-clear",
            ]
            .iter()
            .map(|key| text(key))
            .collect(),
            rename_hints: [
                "settings-skin-rename-key-save",
                "settings-skin-rename-save",
                "settings-search-key-clear",
                "settings-skin-rename-cancel",
            ]
            .iter()
            .map(|key| text(key))
            .collect(),
            title: text("settings-title"),
            subtitle: text("settings-subtitle"),
            groups: group_keys()
                .iter()
                .map(|key| {
                    if crate::shell::otd::UNTITLED_GROUPS.contains(key) {
                        String::new()
                    } else {
                        text(key)
                    }
                })
                .collect(),
            help_mark: text("settings-help-mark"),
            search_placeholder: text("settings-search-placeholder"),
            no_results: text("settings-search-no-results"),
            sections: SECTION_KEYS.iter().map(|key| text(key)).collect(),
            rows,
            restart: text("settings-restart-marker"),
            keys: keybinds::key_labels(localizer),
        }
    }
}
