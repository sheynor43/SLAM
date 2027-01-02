//! The rows in the stable interface's settings panel (ADR-0320): stable's sections in its
//! order, with its icons, and SLAM's rows in groups where a player of stable looks for them.
//! SLAM's own panel keeps [`Row::section`] and [`Row::group`]; this is the one place the
//! stable panel's sections and groups are set.

use slam_ui::settings_screen::{StableLabels, StablePlace};

use super::*;

/// The sections of stable's panel, in its order (the user's recording of stable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    General,
    Graphics,
    Gameplay,
    Audio,
    Skin,
    Input,
    Editor,
    Online,
    Maintenance,
}

impl Section {
    pub const ALL: [Section; 9] = [
        Section::General,
        Section::Graphics,
        Section::Gameplay,
        Section::Audio,
        Section::Skin,
        Section::Input,
        Section::Editor,
        Section::Online,
        Section::Maintenance,
    ];

    /// The key of the section's name.
    pub fn key(self) -> &'static str {
        match self {
            Section::General => "settings-stable-section-general",
            Section::Graphics => "settings-stable-section-graphics",
            Section::Gameplay => "settings-stable-section-gameplay",
            Section::Audio => "settings-stable-section-audio",
            Section::Skin => "settings-stable-section-skin",
            Section::Input => "settings-stable-section-input",
            Section::Editor => "settings-stable-section-editor",
            Section::Online => "settings-stable-section-online",
            Section::Maintenance => "settings-stable-section-maintenance",
        }
    }

    /// The icon of the section's tab: what stable's means, drawn in SLAM's set.
    pub fn icon(self) -> Icon {
        match self {
            Section::General => Icon::Gear,
            Section::Graphics => Icon::Monitor,
            Section::Gameplay => Icon::Ring,
            Section::Audio => Icon::Audio,
            Section::Skin => Icon::Skin,
            Section::Input => Icon::Gameplay,
            Section::Editor => Icon::Pen,
            Section::Online => Icon::Globe,
            Section::Maintenance => Icon::Wrench,
        }
    }

    /// Where a row SLAM files under `slam` (one of the `section::*` indices) goes when
    /// [`GROUPS`] does not list it; `None` for a page's rows.
    fn nearest(slam: usize) -> Option<Section> {
        Some(match slam {
            section::GENERAL => Section::General,
            section::AUDIO | section::OFFSET => Section::Audio,
            section::KEYS => Section::Input,
            section::LAYOUT | section::FRAME => Section::Graphics,
            section::SKIN => Section::Skin,
            section::GAMEPLAY => Section::Gameplay,
            section::LIBRARY | section::FEEDBACK => Section::Maintenance,
            _ => return None,
        })
    }
}

/// The groups of stable's panel in their order: the section, the key of the group's name
/// and its rows in their order. Stable's own groups come first in a section, under its
/// names; the groups only SLAM has follow under SLAM's. A group's key is used in one
/// section only. The rows of a page are not listed: they stay on it, but for the design
/// page's, which stable has in its sections; the design page keeps the top bar's.
pub const GROUPS: &[(Section, &str, &[Row])] = &[
    (
        Section::General,
        "settings-group-language",
        &[Row::Language, Row::OriginalMetadata],
    ),
    (
        Section::General,
        "settings-stable-group-interface",
        &[
            Row::UiStyle,
            Row::ColourScheme,
            Row::Design,
            Row::MenuScale,
            Row::GameScale,
            Row::Animations,
            Row::AnimationSpeed,
            Row::ShowHotkeyHints,
            Row::VolumeOverlay,
        ],
    ),
    (
        Section::General,
        "settings-group-updates",
        &[
            Row::UpdatesVersion,
            Row::UpdatesStatus,
            Row::UpdatesCheck,
            Row::UpdatesChannel,
            Row::UpdatesInstall,
            Row::UpdatesRestart,
            Row::UpdatesPage,
            Row::OpenDataFolder,
        ],
    ),
    (
        Section::Graphics,
        "settings-group-renderer",
        &[
            Row::DrawRate,
            Row::DrawHz,
            Row::MenuDrawRate,
            Row::MenuDrawHz,
            Row::UpdateRate,
            Row::UpdateHz,
            Row::ShowFps,
            Row::FpsCorner,
            Row::FpsScreens,
            Row::FpsMode,
            Row::VideoDriver,
            Row::Renderer,
        ],
    ),
    (
        Section::Graphics,
        "settings-stable-group-layout",
        &[
            Row::ScreenMode,
            Row::NotFullscreenNote,
            Row::Display,
            Row::FullscreenSize,
            Row::WindowedSize,
            Row::MinimiseOnFocusLoss,
            Row::ScalingMode,
            Row::ScalingWidth,
            Row::ScalingHeight,
            Row::ScalingX,
            Row::ScalingY,
            Row::ScalingBackground,
            Row::ScalingDim,
        ],
    ),
    (
        Section::Graphics,
        "settings-stable-group-detail",
        &[
            Row::SnakingIn,
            Row::SnakingOut,
            Row::ComboBursts,
            Row::HitLighting,
            Row::HitAnimations,
            Row::Effects,
            Row::Blur,
            Row::BlurStrength,
            Row::Shadows,
            Row::ShadowStrength,
            Row::ScreenshotFormat,
            Row::ScreenshotQuality,
        ],
    ),
    (
        Section::Graphics,
        "settings-group-main-menu",
        &[
            Row::MenuStyle,
            Row::MenuLinks,
            Row::MenuBackground,
            Row::Intro,
            Row::IntroVoice,
            Row::ParallaxEnabled,
            Row::Parallax,
            Row::MenuMusic,
            Row::MenuMusicVolume,
        ],
    ),
    (
        Section::Graphics,
        "settings-group-song-select",
        &[
            Row::SongSelectThumbnails,
            Row::SongSelectThumbnailStyle,
            Row::SongSelectDim,
            Row::SongSelectSetHeight,
            Row::SongSelectDifficultyHeight,
            Row::SongSelectCurve,
            Row::SongSelectInfoWidth,
            Row::SongSelectInfoHeight,
            Row::SongSelectInfoAutoWidth,
            Row::SongSelectDifficultyInfo,
            Row::SongSelectSelectedPattern,
        ],
    ),
    (
        Section::Gameplay,
        "settings-group-general",
        &[
            Row::Dim,
            Row::PlayerLoader,
            Row::Rules,
            Row::Gamma,
            Row::ExtendedGamma,
            Row::KeyOverlay,
            Row::KeyOverlayAnimation,
            Row::HudAnimations,
            Row::PlayfieldBorder,
        ],
    ),
    (
        Section::Gameplay,
        "settings-group-play",
        &[
            Row::AlwaysPlayFirstComboBreak,
            Row::WarningArrows,
            Row::SkipBreaks,
            Row::Practice,
            Row::Countdown,
            Row::ServiceSounds,
            Row::BreakDisplay,
        ],
    ),
    (
        Section::Gameplay,
        "settings-group-pause",
        &[
            Row::PauseMenuScale,
            Row::HoldToConfirm,
            Row::RestartAnimation,
        ],
    ),
    (
        Section::Audio,
        "settings-group-device",
        &[
            Row::Backend,
            Row::Device,
            Row::BufferFrames,
            Row::BufferLatency,
        ],
    ),
    (
        Section::Audio,
        "settings-group-volume",
        &[
            Row::MasterVolume,
            Row::MusicVolume,
            Row::EffectsVolume,
            Row::HitsoundVolume,
            Row::QuieterUnfocused,
            Row::UnfocusedVolume,
        ],
    ),
    (
        Section::Audio,
        "settings-group-offset",
        &[Row::GlobalOffset, Row::OffsetDevice, Row::OffsetPerDevice],
    ),
    (
        Section::Audio,
        "settings-group-hitsounds",
        &[Row::HitsoundDelay, Row::PositionalHitsoundsLevel],
    ),
    (Section::Audio, "settings-group-sounds", &[Row::Sounds]),
    (
        Section::Skin,
        "settings-group-skin",
        &[
            Row::SkinPreview,
            Row::Skin,
            Row::SkinActions,
            Row::SkinProfile,
            Row::SkinBuilder,
            Row::BeatmapSkins,
            Row::BeatmapSkinOverProfile,
            Row::BeatmapColours,
            Row::BeatmapHitsounds,
            Row::CursorStyle,
            Row::CursorSize,
            Row::AutoCursorSize,
            Row::CursorTrail,
            Row::CursorRipple,
            Row::SkinHotkeysScope,
            Row::SkinHotkeyToast,
            Row::SkinApplyInPlay,
        ],
    ),
    (
        Section::Skin,
        "settings-group-menu-cursor",
        &[
            Row::MenuCursor,
            Row::MenuCursorRotate,
            Row::MenuCursorSpin,
            Row::MenuCursorTrail,
            Row::MenuCursorSize,
            Row::MenuCursorRipple,
        ],
    ),
    (
        Section::Skin,
        "settings-group-hud",
        &[Row::HudLayout, Row::HudMeterScale, Row::HudLayouts],
    ),
    (
        Section::Skin,
        "settings-group-elements",
        &[
            Row::PauseMenuStyle,
            Row::SkipButton,
            Row::ResultsLayout,
            Row::ResultsLayouts,
            Row::ResultsToolbar,
        ],
    ),
    (
        Section::Input,
        "settings-group-mouse",
        &[
            Row::Sensitivity,
            Row::HighPrecisionMouse,
            Row::MouseButtons,
            Row::MouseSideButtons,
        ],
    ),
    (
        Section::Input,
        "settings-stable-group-keyboard",
        &[
            Row::KeyBindings,
            Row::SongSelectModHotkeys,
            Row::DisableWinKey,
        ],
    ),
    (
        Section::Input,
        "settings-stable-group-other",
        &[Row::ConfigureTablet],
    ),
    (
        Section::Online,
        "settings-group-integration",
        &[Row::DiscordPresence, Row::FileAssociations],
    ),
    (
        Section::Maintenance,
        "settings-stable-group-general",
        &[
            Row::SongsFolder,
            Row::MoveDataFolder,
            Row::OpenLogFile,
            Row::QuickSetup,
            Row::ResetAll,
        ],
    ),
    (
        Section::Maintenance,
        "settings-group-links",
        &[
            Row::FeedbackHome,
            Row::FeedbackBug,
            Row::FeedbackFeature,
            Row::Documents,
        ],
    ),
    (
        Section::Maintenance,
        "settings-group-support",
        &[Row::Support],
    ),
];

/// The section, the group's key and the rank of `row` in stable's panel; `None` for a
/// row that stays on its page. A row [`GROUPS`] does not list goes after the listed ones
/// of the section nearest to SLAM's, in its SLAM group.
pub fn place(row: Row) -> Option<(Section, &'static str, u16)> {
    let mut rank = 0_u16;
    for (section, group, rows) in GROUPS {
        if let Some(at) = rows.iter().position(|r| *r == row) {
            return Some((*section, group, rank + at as u16));
        }
        rank += rows.len() as u16;
    }
    let index = Row::ALL.iter().position(|r| *r == row).unwrap_or(0);
    Section::nearest(row.section()).map(|section| (section, row.group(), rank + index as u16))
}

/// The sections that have rows, in stable's order: stable's panel shows these. Editor has
/// none (SLAM has no editor).
pub fn sections() -> Vec<Section> {
    let placed: Vec<Section> = Row::ALL
        .iter()
        .filter_map(|row| place(*row))
        .map(|(section, _, _)| section)
        .collect();
    Section::ALL
        .into_iter()
        .filter(|section| placed.contains(section))
        .collect()
}

/// The keys of the groups' names stable's panel adds to SLAM's ([`group_keys`]).
pub fn group_keys() -> impl Iterator<Item = &'static str> {
    GROUPS.iter().map(|(_, key, _)| *key)
}

/// Per row of [`Row::ALL`]: its place in stable's panel, the groups numbered as `groups`
/// ([`group_keys`]). A page's row keeps its page and group.
pub fn places(groups: &[&str]) -> Vec<StablePlace> {
    let shown = sections();
    Row::ALL
        .iter()
        .map(|row| match place(*row) {
            Some((section, key, rank)) => StablePlace {
                section: shown.iter().position(|s| *s == section).unwrap_or(0),
                group: group_index(groups, key),
                rank,
            },
            None => StablePlace {
                section: row.section(),
                group: group_index(groups, row.group()),
                rank: u16::MAX,
            },
        })
        .collect()
}

/// Tells `screen` where the rows stand in stable's panel.
pub fn place_rows(screen: &mut SettingsScreen) {
    screen.set_stable_places(&places(&super::group_keys()), sections().len());
}

/// The section of stable's panel `row` is in, numbered as the panel shows them; `None` for
/// a page's row.
pub fn section_index(row: Row) -> Option<usize> {
    let (section, _, _) = place(row)?;
    sections().iter().position(|s| *s == section)
}

/// The names and icons of stable's sections, and the rows' places, in the language of
/// `localizer`.
pub fn labels(localizer: &Localizer) -> StableLabels {
    let shown = sections();
    StableLabels {
        sections: shown
            .iter()
            .map(|section| localizer.format(section.key(), None).into_owned())
            .collect(),
        icons: shown.iter().map(|section| section.icon()).collect(),
        places: places(&super::group_keys()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_ui::settings_screen::is_page_section;

    #[test]
    fn every_row_of_the_list_is_placed_once_by_hand() {
        let mut seen = Vec::new();
        for (_, _, rows) in GROUPS {
            for row in *rows {
                assert!(!seen.contains(row), "{row:?} is listed twice");
                seen.push(*row);
            }
        }
        for row in Row::ALL {
            let page = is_page_section(row.section());
            // The design page's rows are in stable's sections, but the top bar's.
            let design = row.section() == section::DESIGN;
            if !page {
                assert!(
                    seen.contains(&row),
                    "{row:?} has no place in stable's panel: add it to `GROUPS`"
                );
            } else if !design {
                assert!(!seen.contains(&row), "{row:?} is a page's row");
            }
        }
    }

    #[test]
    fn sections_keep_stables_order_and_a_group_stays_in_one_section() {
        let order = |s: Section| Section::ALL.iter().position(|x| *x == s).unwrap();
        for pair in GROUPS.windows(2) {
            assert!(order(pair[0].0) <= order(pair[1].0), "{:?}", pair[1].1);
        }
        for (i, (section, key, _)) in GROUPS.iter().enumerate() {
            for (other, again, _) in &GROUPS[i + 1..] {
                assert!(key != again || section == other, "{key} in two sections");
            }
        }
        // Stable's panel shows the sections with rows: all but the editor's.
        let shown = sections();
        assert_eq!(shown.len(), Section::ALL.len() - 1);
        assert!(!shown.contains(&Section::Editor));
        for section in &shown {
            assert!(GROUPS.iter().any(|(s, _, _)| s == section), "{section:?}");
        }
    }

    #[test]
    fn rows_land_where_stables_players_look_for_them() {
        let at = |row: Row| place(row).map(|(section, key, _)| (section, key));
        assert_eq!(
            at(Row::GlobalOffset),
            Some((Section::Audio, "settings-group-offset"))
        );
        assert_eq!(
            at(Row::KeyBindings),
            Some((Section::Input, "settings-stable-group-keyboard"))
        );
        assert_eq!(
            at(Row::DrawRate),
            Some((Section::Graphics, "settings-group-renderer"))
        );
        assert_eq!(
            at(Row::Language),
            Some((Section::General, "settings-group-language"))
        );
        assert_eq!(at(Row::HudLayout).map(|p| p.0), Some(Section::Skin));
        assert_eq!(
            at(Row::SongsFolder).map(|p| p.0),
            Some(Section::Maintenance)
        );
        assert_eq!(at(Row::DiscordPresence).map(|p| p.0), Some(Section::Online));
        // The way back to SLAM's interface is in the first section.
        assert_eq!(at(Row::UiStyle).map(|p| p.0), Some(Section::General));
        // The key bindings and the top bar stay on their pages.
        assert_eq!(at(Row::LeftKey1), None);
        assert_eq!(at(Row::ToolbarStyle), None);
    }

    #[test]
    fn the_icons_differ_and_name_what_stables_do() {
        let icons: Vec<Icon> = Section::ALL.iter().map(|s| s.icon()).collect();
        for (i, a) in icons.iter().enumerate() {
            assert!(!icons[i + 1..].contains(a), "{a:?} twice");
        }
        assert_eq!(Section::General.icon(), Icon::Gear);
        assert_eq!(Section::Gameplay.icon(), Icon::Ring);
        assert_eq!(Section::Maintenance.icon(), Icon::Wrench);
    }

    /// Runs `test` on a thread with room for the screen.
    fn on_big_stack(test: fn()) {
        let thread = std::thread::Builder::new()
            .stack_size(16 << 20)
            .spawn(test)
            .expect("test thread");
        if let Err(panic) = thread.join() {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn the_screen_shows_stables_sections_in_stables_panel() {
        on_big_stack(|| {
            let settings = Settings::default();
            let rows = Rows::new(&settings);
            let mut screen = rows.screen(&settings);
            rows.refresh(&mut screen, &settings);
            let stable = Theme {
                ui_stable: true,
                ..Theme::new(ColourScheme::Pink, 1.0)
            };
            let layout = slam_ui::settings_screen::panel::panel_layout(1920.0, 1080.0, &stable);
            screen.tick(0, &layout);
            let shown = sections();
            assert_eq!(screen.sections(), shown.len());
            // Every section has rows, in stable's order; a row stands in its section.
            let headers: Vec<usize> = (0..shown.len())
                .map(|s| screen.header(s).expect("a section with rows"))
                .collect();
            assert!(headers.windows(2).all(|w| w[0] < w[1]));
            let index = |row: Row| Row::ALL.iter().position(|r| *r == row).unwrap();
            let section_of = |row: Row| {
                let slot = screen.slot(index(row));
                headers.iter().rposition(|h| *h < slot).unwrap()
            };
            for row in [
                Row::Language,
                Row::UiStyle,
                Row::DrawRate,
                Row::Skin,
                Row::KeyBindings,
            ] {
                assert_eq!(Some(section_of(row)), section_index(row), "{row:?}");
            }
            assert_eq!(section_of(Row::UiStyle), 0);
            // A group's rows stand together: one first row per group.
            let snap = screen.snapshot();
            let mut firsts = Vec::new();
            for row in 0..Row::ALL.len() {
                if !snap.hidden[row] && snap.edges[row] & slam_ui::settings_screen::EDGE_FIRST != 0
                {
                    assert!(!firsts.contains(&snap.groups[row]), "{:?}", Row::ALL[row]);
                    firsts.push(snap.groups[row]);
                }
            }
            // SLAM's panel keeps its own sections.
            let slam = slam_ui::settings_screen::panel::panel_layout(
                1920.0,
                1080.0,
                &Theme::new(ColourScheme::Pink, 1.0),
            );
            screen.tick(1, &slam);
            assert_eq!(screen.sections(), SECTIONS);
        });
    }

    #[test]
    fn stables_sections_are_named_in_every_language() {
        let localizer = Localizer::builtin().unwrap();
        for language in ["en", "ru", "zh-CN"] {
            localizer.set_language(language).unwrap();
            let labels = labels(&localizer);
            assert_eq!(labels.sections.len(), sections().len());
            assert_eq!(labels.icons.len(), sections().len());
            for name in &labels.sections {
                assert!(!name.starts_with("settings-"), "{language}: {name}");
            }
            for (_, key, _) in GROUPS {
                let name = localizer.format(key, None);
                assert!(!name.starts_with("settings-"), "{language}: {key}");
            }
        }
        localizer.set_language("ru").unwrap();
        let ru = labels(&localizer);
        assert_eq!(ru.sections[0], "Общее");
        assert_eq!(ru.icons[0], Icon::Gear);
    }

    #[test]
    fn every_row_gets_a_place_and_ranks_are_unique_in_the_list() {
        let groups = super::super::group_keys();
        let places = places(&groups);
        assert_eq!(places.len(), Row::ALL.len());
        let mut ranks: Vec<u16> = places
            .iter()
            .filter(|p| !is_page_section(p.section))
            .map(|p| p.rank)
            .collect();
        let n = ranks.len();
        ranks.sort_unstable();
        ranks.dedup();
        assert_eq!(ranks.len(), n);
        // Every group named is among the screen's groups.
        for (_, key, _) in GROUPS {
            assert!(groups.contains(key), "{key}");
        }
    }
}
