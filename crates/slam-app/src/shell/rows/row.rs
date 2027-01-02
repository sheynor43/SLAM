//! The rows themselves: their order, names, groups, sections and what kind of thing each is.

use super::*;

/// A row of the screen; the screen's row index is the position in [`Row::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// Opens the welcome window (ADR-0269).
    QuickSetup,
    /// Opens the game's data folder in the file manager.
    OpenDataFolder,
    /// Moves the game's data to a folder the player picks (ADR-0270).
    MoveDataFolder,
    /// Opens the log of this run, `logs/slam.log`, with the system's opener.
    OpenLogFile,
    MasterVolume,
    MusicVolume,
    EffectsVolume,
    HitsoundVolume,
    /// The music goes quieter while the window is not in focus, and how quiet.
    QuieterUnfocused,
    UnfocusedVolume,
    MenuMusic,
    MenuMusicVolume,
    /// Opens the page of the interface sounds (ADR-0255).
    Sounds,
    HitsoundDelay,
    PositionalHitsoundsLevel,
    Backend,
    /// The output device, applied at the next start (#286).
    Device,
    BufferFrames,
    /// The output latency the buffer size gives, a line under its control: its name is
    /// the computed text (see [`latency_text`]).
    BufferLatency,
    GlobalOffset,
    /// The line under the offset: the output device whose offset the slider edits
    /// (ADR-0231); its name is the computed text.
    OffsetDevice,
    /// Each output device has its own offset (ADR-0231).
    OffsetPerDevice,
    /// The button that opens the key bindings page (ADR-0210); its summary counts the
    /// actions and the conflicts.
    KeyBindings,
    /// The button that opens the tablet page (ADR-0213); its summary is the tablet's name.
    ConfigureTablet,
    MouseButtons,
    HighPrecisionMouse,
    MouseSideButtons,
    Sensitivity,
    /// The file format of screenshots (ADR-0206).
    ScreenshotFormat,
    /// The JPEG quality of screenshots; hidden for PNG (ADR-0206).
    ScreenshotQuality,
    // The rows of the key bindings page, in its groups: gameplay (two plates each),
    // interface, volume, skins, and the danger zone.
    LeftKey1,
    LeftKey2,
    RightKey1,
    RightKey2,
    SmokeKey1,
    SmokeKey2,
    ToggleFpsKey,
    ToggleSettingsKey,
    ScreenshotKey,
    ToggleLeaderboardKey,
    PracticeKey,
    ToggleHudKey,
    ToggleModsKey,
    RandomBeatmapKey,
    BeatmapOptionsKey,
    VolumeUpKey,
    VolumeDownKey,
    VolumePreviousKey,
    VolumeNextKey,
    ToggleMuteKey,
    PreviousSkinKey,
    NextSkinKey,
    RandomSkinKey,
    ResetKeys,
    /// The interface language, applied as it is picked (ADR-0088, ADR-0091).
    Language,
    /// Song titles and artists in the beatmap's own script (ADR-0315).
    OriginalMetadata,
    ScreenMode,
    /// lazer's warning that windowed modes add latency (ADR-0072).
    NotFullscreenNote,
    Display,
    FullscreenSize,
    WindowedSize,
    /// Shown in fullscreen only, as lazer (ADR-0073).
    MinimiseOnFocusLoss,
    /// Screen scaling: what is scaled, the area and what is around it (ADR-0261).
    ScalingMode,
    ScalingWidth,
    ScalingHeight,
    ScalingX,
    ScalingY,
    ScalingBackground,
    ScalingDim,
    /// The video driver SDL starts with on Linux, applied after a restart (ADR-0097).
    VideoDriver,
    /// The renderer on Windows, applied after a restart (ADR-0104).
    Renderer,
    /// Whether the startup intro plays; read at start (ADR-0114).
    Intro,
    /// Whether the startup intro speaks its words; read at start (ADR-0256).
    IntroVoice,
    /// Opens the interface's design settings page (ADR-0219).
    Design,
    /// Which interface it is: SLAM's, and stable's once there is one (ADR-0282).
    UiStyle,
    /// How the main menu's buttons come out (ADR-0186).
    MenuStyle,
    MenuLinks,
    /// The interface colour scheme (ADR-0117).
    ColourScheme,
    /// The volume overlay layout (ADR-0210).
    VolumeOverlay,
    ToolbarEditorHelp,
    ToolbarEditor,
    /// Items dropped on the toolbar snap to a grid (ADR-0235).
    ToolbarGridSnap,
    /// The grid's step (ADR-0235).
    ToolbarGridSize,
    /// Puts the toolbar's items back to the default arrangement (ADR-0235).
    ToolbarResetLayout,
    /// The menus' top toolbar appearance (ADR-0218).
    ToolbarStyle,
    ToolbarVisibility,
    /// How settings pinned to the toolbar are shown (ADR-0218).
    PinnedStyle,
    /// How the toolbar's music player shows itself: a button or a pill (ADR-0232).
    ToolbarPlayer,
    /// How big the player is in the bar (ADR-0233).
    ToolbarPlayerScale,
    /// Toolbar transparency in Glass mode (ADR-0218).
    ToolbarTransparency,
    /// Toolbar background blur in Glass mode (ADR-0218).
    ToolbarBlur,
    /// Height of the top toolbar (ADR-0220).
    ToolbarHeight,
    /// Size of icons on the top toolbar (ADR-0220).
    ToolbarIconSize,
    ToolbarChipWidth,
    ToolbarPopupWidth,
    ToolbarPopupHeight,
    /// Space above the top toolbar (ADR-0220).
    ToolbarMarginTop,
    /// Space to the right of the top toolbar (ADR-0220).
    ToolbarMarginRight,
    /// Space below the top toolbar (ADR-0220).
    ToolbarMarginBottom,
    /// Space to the left of the top toolbar (ADR-0220).
    ToolbarMarginLeft,
    /// Strength of the top toolbar's shadow, independent of global shadows (ADR-0221).
    ToolbarShadowStrength,
    ToolbarFadeLength,
    /// Whether the interface effects are on; applies live (ADR-0123).
    Effects,
    /// Whether the menus' parallax is on; applies live (ADR-0136).
    ParallaxEnabled,
    /// The strength of the menus' parallax; applies live (ADR-0132).
    Parallax,
    /// Whether the menu backgrounds are blurred; applies live (ADR-0136).
    Blur,
    /// The depth of the background blur; applies live (ADR-0136).
    BlurStrength,
    /// Whether buttons, rows and panels cast shadows; applies live (ADR-0136).
    Shadows,
    /// The strength of the shadows; applies live (ADR-0136).
    ShadowStrength,
    /// How much the interface moves (ADR-0210); applies live.
    Animations,
    /// How fast the interface's animations run (ADR-0210); applies live.
    AnimationSpeed,
    /// Whether the keys' hints show next to the controls (ADR-0210); applies live.
    ShowHotkeyHints,
    /// The scale of the menus (ADR-0118).
    MenuScale,
    /// The scale of the HUD and the pause and fail menus (ADR-0118).
    GameScale,
    /// The strip that shows the selected skin's sprites above the skin row (ADR-0210); the
    /// shell draws them over the space the screen reserves.
    SkinPreview,
    Skin,
    /// Rename, export and delete the selected skin, side by side under its row (ADR-0210).
    SkinActions,
    /// The skin profile (ADR-0192, ADR-0193): none, then the profiles in `skin-profiles`.
    SkinProfile,
    /// Where the skin keys act (ADR-0201).
    SkinHotkeysScope,
    /// Whether a switch by the skin keys shows a toast (ADR-0201).
    SkinHotkeyToast,
    /// When a running play takes its new look (ADR-0202).
    SkinApplyInPlay,
    /// Opens the skin builder (ADR-0193); not in a play.
    SkinBuilder,
    /// The active HUD layout (ADR-0195): the built-ins, then the player's own.
    HudLayout,
    HudMeterScale,
    /// Opens the HUD layouts screen (ADR-0195); not in a play.
    HudLayouts,
    BeatmapSkins,
    /// With a skin profile, the beatmap's skin before it (ADR-0192).
    BeatmapSkinOverProfile,
    BeatmapColours,
    BeatmapHitsounds,
    /// The cursor of the menus; applies live (ADR-0124).
    MenuCursor,
    /// The menu cursor turns towards a drag; applies live (ADR-0136).
    MenuCursorRotate,
    /// The menu cursor spins while the pointer rests; applies live (ADR-0136).
    MenuCursorSpin,
    /// The menu cursor leaves a trail; applies live (ADR-0136).
    MenuCursorTrail,
    MenuCursorSize,
    /// The menu cursor sends a ring out at each press; applies live (ADR-0136).
    MenuCursorRipple,
    /// The gameplay cursor (ADR-0124).
    CursorStyle,
    CursorSize,
    AutoCursorSize,
    CursorTrail,
    /// The gameplay cursor sends a ring out at each press (ADR-0159).
    CursorRipple,
    HitLighting,
    /// Lazer's hit animations (ADR-0279).
    HitAnimations,
    ComboBursts,
    /// Where the menu sounds come from (ADR-0120).
    MenuSounds,
    /// The volume of the interface sounds (ADR-0255).
    MenuSoundsVolume,
    /// Puts every interface sound back.
    MenuSoundsReset,
    /// What the main menu shows behind its content (ADR-0119).
    MenuBackground,
    PauseMenuStyle,
    /// How the skip button looks (ADR-0160).
    SkipButton,
    /// Which layout the results screen takes (ADR-0301).
    ResultsLayout,
    /// Opens the results layouts screen (ADR-0301).
    ResultsLayouts,
    /// Whether the top bar stays over the results screen (ADR-0249).
    ResultsToolbar,
    /// The gameplay frame rate's list (ADR-0321).
    DrawRate,
    /// The slider under it while it is on "Custom"; so are the next two pairs.
    DrawHz,
    MenuDrawRate,
    MenuDrawHz,
    UpdateRate,
    UpdateHz,
    ShowFps,
    FpsCorner,
    FpsScreens,
    /// What the FPS counter shows (ADR-0138).
    FpsMode,
    /// Whether the screen before play shows (ADR-0190).
    PlayerLoader,
    /// Which rules profile plays follow (ADR-0150).
    Rules,
    /// Gamma of the play's picture (ADR-0246).
    Gamma,
    /// Whether the gamma slider reaches [`Gameplay::GAMMA_EXTENDED_RANGE`] (ADR-0249).
    ///
    /// [`Gameplay::GAMMA_EXTENDED_RANGE`]: crate::settings::model::Gameplay::GAMMA_EXTENDED_RANGE
    ExtendedGamma,
    Dim,
    SongSelectDim,
    /// Height of a set row in the song list (ADR-0149).
    SongSelectSetHeight,
    /// Height of a difficulty row in the song list (ADR-0149).
    SongSelectDifficultyHeight,
    /// Multipliers of the info panel's width and height, and whether its width follows
    /// its texts (ADR-0168).
    SongSelectCurve,
    SongSelectInfoWidth,
    SongSelectInfoHeight,
    SongSelectInfoAutoWidth,
    /// What a difficulty row shows beside its name (ADR-0151).
    SongSelectDifficultyInfo,
    /// How letter keys toggle mods (ADR-0155).
    SongSelectModHotkeys,
    /// Height of the song list's thumbnails (ADR-0127).
    SongSelectThumbnails,
    /// Where a set's thumbnail goes (ADR-0174).
    SongSelectThumbnailStyle,
    SongSelectSelectedPattern,
    AlwaysPlayFirstComboBreak,
    /// Shows the skin's warning arrows before a break ends (ADR-0142).
    WarningArrows,
    /// Breaks can be skipped as the intro can.
    SkipBreaks,
    /// Practice mode may start (ADR-0262).
    Practice,
    /// The line round the playfield (ADR-0261).
    PlayfieldBorder,
    /// Shows the skin's countdown before the first object (ADR-0142).
    Countdown,
    /// Plays the countdown's and the sections' sounds (ADR-0142).
    ServiceSounds,
    /// What a break shows besides the warning arrows (ADR-0142).
    BreakDisplay,
    DisableWinKey,
    SnakingIn,
    SnakingOut,
    KeyOverlay,
    KeyOverlayAnimation,
    HudAnimations,
    PauseMenuScale,
    /// How long quick retry and quick exit are held (lazer's `UIHoldActivationDelay`).
    HoldToConfirm,
    /// The restart's black cover and sound (ADR-0164).
    RestartAnimation,
    SongsFolder,
    /// Opens the bug report form, filled in.
    FeedbackBug,
    /// Opens the feature request form.
    FeedbackFeature,
    /// Opens the project page.
    FeedbackHome,
    /// The legal documents, in the welcome window (ADR-0281).
    Documents,
    /// Whether the Discord status shows what the player does; applies live (ADR-0170).
    DiscordPresence,
    /// Whether SLAM opens osu! files by double click; registers or removes the OS
    /// associations when the panel closes (ADR-0204).
    FileAssociations,
    /// Opens the page for donations; the last of the screen (ADR-0296).
    Support,
    /// Whether SLAM looks for a newer version at start (ADR-0185).
    UpdatesCheck,
    /// Which releases are offered (ADR-0185).
    UpdatesChannel,
    /// The version running and a badge with where the update stands (ADR-0210).
    UpdatesVersion,
    /// Shows where the update stands; pressed, asks GitHub again (ADR-0185).
    UpdatesStatus,
    /// Downloads the version found; shown while one is available (ADR-0185).
    UpdatesInstall,
    /// Restarts into the downloaded version; shown once it is ready (ADR-0185).
    UpdatesRestart,
    /// Opens the release page where the update cannot be installed here (ADR-0185).
    UpdatesPage,
    /// Puts every setting back to its default but the folders, the keys included; asks
    /// for a hold. Last, so that it ends the General section.
    ResetAll,
}

impl Row {
    pub const ALL: [Row; 212] = [
        Row::QuickSetup,
        Row::OpenDataFolder,
        Row::MoveDataFolder,
        Row::OpenLogFile,
        Row::MasterVolume,
        Row::MusicVolume,
        Row::EffectsVolume,
        Row::HitsoundVolume,
        Row::QuieterUnfocused,
        Row::UnfocusedVolume,
        Row::MenuMusic,
        Row::MenuMusicVolume,
        Row::Sounds,
        Row::HitsoundDelay,
        Row::PositionalHitsoundsLevel,
        Row::Backend,
        Row::Device,
        Row::BufferFrames,
        Row::BufferLatency,
        Row::GlobalOffset,
        Row::OffsetDevice,
        Row::OffsetPerDevice,
        Row::KeyBindings,
        Row::ConfigureTablet,
        Row::MouseButtons,
        Row::HighPrecisionMouse,
        Row::MouseSideButtons,
        Row::Sensitivity,
        Row::ScreenshotFormat,
        Row::ScreenshotQuality,
        Row::LeftKey1,
        Row::LeftKey2,
        Row::RightKey1,
        Row::RightKey2,
        Row::SmokeKey1,
        Row::SmokeKey2,
        Row::ToggleFpsKey,
        Row::ToggleSettingsKey,
        Row::ScreenshotKey,
        Row::ToggleLeaderboardKey,
        Row::PracticeKey,
        Row::ToggleHudKey,
        Row::ToggleModsKey,
        Row::RandomBeatmapKey,
        Row::BeatmapOptionsKey,
        Row::VolumeUpKey,
        Row::VolumeDownKey,
        Row::VolumePreviousKey,
        Row::VolumeNextKey,
        Row::ToggleMuteKey,
        Row::PreviousSkinKey,
        Row::NextSkinKey,
        Row::RandomSkinKey,
        Row::ResetKeys,
        Row::Language,
        Row::OriginalMetadata,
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
        Row::VideoDriver,
        Row::Renderer,
        Row::Intro,
        Row::IntroVoice,
        Row::Design,
        Row::UiStyle,
        Row::MenuStyle,
        Row::MenuLinks,
        Row::ColourScheme,
        Row::VolumeOverlay,
        Row::ToolbarEditorHelp,
        Row::ToolbarEditor,
        Row::ToolbarGridSnap,
        Row::ToolbarGridSize,
        Row::ToolbarResetLayout,
        Row::ToolbarStyle,
        Row::ToolbarVisibility,
        Row::PinnedStyle,
        Row::ToolbarPlayer,
        Row::ToolbarPlayerScale,
        Row::ToolbarTransparency,
        Row::ToolbarBlur,
        Row::ToolbarHeight,
        Row::ToolbarIconSize,
        Row::ToolbarChipWidth,
        Row::ToolbarPopupWidth,
        Row::ToolbarPopupHeight,
        Row::ToolbarMarginTop,
        Row::ToolbarMarginRight,
        Row::ToolbarMarginBottom,
        Row::ToolbarMarginLeft,
        Row::ToolbarShadowStrength,
        Row::ToolbarFadeLength,
        Row::Effects,
        Row::ParallaxEnabled,
        Row::Parallax,
        Row::Blur,
        Row::BlurStrength,
        Row::Shadows,
        Row::ShadowStrength,
        Row::Animations,
        Row::AnimationSpeed,
        Row::ShowHotkeyHints,
        Row::MenuScale,
        Row::GameScale,
        Row::SkinPreview,
        Row::Skin,
        Row::SkinActions,
        Row::SkinProfile,
        Row::SkinHotkeysScope,
        Row::SkinHotkeyToast,
        Row::SkinApplyInPlay,
        Row::SkinBuilder,
        Row::HudLayout,
        Row::HudMeterScale,
        Row::HudLayouts,
        Row::BeatmapSkins,
        Row::BeatmapSkinOverProfile,
        Row::BeatmapColours,
        Row::BeatmapHitsounds,
        Row::MenuCursor,
        Row::MenuCursorRotate,
        Row::MenuCursorSpin,
        Row::MenuCursorTrail,
        Row::MenuCursorSize,
        Row::MenuCursorRipple,
        Row::CursorStyle,
        Row::CursorSize,
        Row::AutoCursorSize,
        Row::CursorTrail,
        Row::CursorRipple,
        Row::HitLighting,
        Row::HitAnimations,
        Row::ComboBursts,
        Row::MenuSounds,
        Row::MenuSoundsVolume,
        Row::MenuSoundsReset,
        Row::MenuBackground,
        Row::PauseMenuStyle,
        Row::SkipButton,
        Row::ResultsLayout,
        Row::ResultsLayouts,
        Row::ResultsToolbar,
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
        Row::PlayerLoader,
        Row::Rules,
        Row::Gamma,
        Row::ExtendedGamma,
        Row::Dim,
        Row::SongSelectDim,
        Row::SongSelectSetHeight,
        Row::SongSelectDifficultyHeight,
        Row::SongSelectCurve,
        Row::SongSelectInfoWidth,
        Row::SongSelectInfoHeight,
        Row::SongSelectInfoAutoWidth,
        Row::SongSelectDifficultyInfo,
        Row::SongSelectModHotkeys,
        Row::SongSelectThumbnails,
        Row::SongSelectThumbnailStyle,
        Row::SongSelectSelectedPattern,
        Row::AlwaysPlayFirstComboBreak,
        Row::WarningArrows,
        Row::SkipBreaks,
        Row::Practice,
        Row::PlayfieldBorder,
        Row::Countdown,
        Row::ServiceSounds,
        Row::BreakDisplay,
        Row::DisableWinKey,
        Row::SnakingIn,
        Row::SnakingOut,
        Row::KeyOverlay,
        Row::KeyOverlayAnimation,
        Row::HudAnimations,
        Row::PauseMenuScale,
        Row::HoldToConfirm,
        Row::RestartAnimation,
        Row::SongsFolder,
        Row::FeedbackBug,
        Row::FeedbackFeature,
        Row::FeedbackHome,
        Row::Documents,
        Row::DiscordPresence,
        Row::FileAssociations,
        Row::Support,
        Row::UpdatesCheck,
        Row::UpdatesChannel,
        Row::UpdatesVersion,
        Row::UpdatesStatus,
        Row::UpdatesInstall,
        Row::UpdatesRestart,
        Row::UpdatesPage,
        Row::ResetAll,
    ];

    /// The page a Feedback row opens.
    pub fn feedback(self) -> Option<crate::feedback::Kind> {
        use crate::feedback::Kind;
        match self {
            Row::FeedbackHome => Some(Kind::Github),
            Row::FeedbackBug => Some(Kind::Bug),
            Row::FeedbackFeature => Some(Kind::Feature),
            Row::Support => Some(Kind::Support),
            Row::UpdatesPage => Some(Kind::Releases),
            _ => None,
        }
    }

    /// Whether the row is a button of the self-updater that talks to its thread
    /// (ADR-0185); the page row opens a link like the feedback rows.
    pub fn is_updater_button(self) -> bool {
        matches!(
            self,
            Row::UpdatesStatus | Row::UpdatesInstall | Row::UpdatesRestart
        )
    }

    /// The key a key row edits.
    pub fn key_slot(self) -> Option<KeySlot> {
        Some(match self {
            Row::LeftKey1 => KeySlot::Play(Actions::LEFT, 0),
            Row::LeftKey2 => KeySlot::Play(Actions::LEFT, 1),
            Row::RightKey1 => KeySlot::Play(Actions::RIGHT, 0),
            Row::RightKey2 => KeySlot::Play(Actions::RIGHT, 1),
            Row::SmokeKey1 => KeySlot::Play(Actions::SMOKE, 0),
            Row::SmokeKey2 => KeySlot::Play(Actions::SMOKE, 1),
            Row::ToggleFpsKey => KeySlot::ToggleFps,
            Row::ToggleSettingsKey => KeySlot::ToggleSettings,
            Row::VolumeUpKey => KeySlot::VolumeUp,
            Row::VolumeDownKey => KeySlot::VolumeDown,
            Row::VolumePreviousKey => KeySlot::VolumePrevious,
            Row::VolumeNextKey => KeySlot::VolumeNext,
            Row::ToggleMuteKey => KeySlot::ToggleMute,
            Row::PreviousSkinKey => KeySlot::PreviousSkin,
            Row::NextSkinKey => KeySlot::NextSkin,
            Row::RandomSkinKey => KeySlot::RandomSkin,
            Row::ScreenshotKey => KeySlot::Screenshot,
            Row::ToggleLeaderboardKey => KeySlot::ToggleLeaderboard,
            Row::PracticeKey => KeySlot::Practice,
            Row::ToggleHudKey => KeySlot::ToggleHud,
            Row::ToggleModsKey => KeySlot::ToggleMods,
            Row::RandomBeatmapKey => KeySlot::RandomBeatmap,
            Row::BeatmapOptionsKey => KeySlot::BeatmapOptions,
            _ => return None,
        })
    }

    /// The screen's row index of the key row for `slot`.
    pub fn key_row(slot: KeySlot) -> Option<usize> {
        Row::ALL.iter().position(|row| row.key_slot() == Some(slot))
    }

    /// The row's name in the settings file (ADR-0168): its label key without the `settings-`
    /// prefix, unique among the rows and stable: a renamed key keeps the old name here.
    pub fn name(self) -> &'static str {
        match self {
            // The two share a label.
            Row::FullscreenSize => return "layout-resolution-fullscreen",
            Row::WindowedSize => return "layout-resolution-windowed",
            // A rate's number field shares its list's label.
            Row::DrawHz => return "frame-draw-rate-custom",
            Row::MenuDrawHz => return "frame-menu-draw-rate-custom",
            Row::UpdateHz => return "frame-update-rate-custom",
            _ => {}
        }
        let key = self.label_key();
        key.strip_prefix("settings-").unwrap_or(key)
    }

    /// The row called `name` in the settings file.
    pub fn from_name(name: &str) -> Option<Row> {
        Row::ALL.into_iter().find(|row| row.name() == name)
    }

    /// Settings values and destinations can be pinned. Status, irreversible actions and
    /// controls missing on this platform stay in the settings panel.
    pub fn pinnable(self) -> bool {
        match self {
            Row::VideoDriver => VIDEO_DRIVER_ROW,
            Row::Renderer => RENDERER_ROW,
            Row::DisableWinKey => WIN_KEY_ROW,
            Row::MenuCursorSpin
            // The list is pinned; its number field only shows under it.
            | Row::DrawHz
            | Row::MenuDrawHz
            | Row::UpdateHz
            | Row::BufferLatency
            | Row::OffsetDevice
            | Row::SkinPreview
            | Row::SkinActions
            | Row::NotFullscreenNote
            | Row::ToolbarEditor
            | Row::ToolbarEditorHelp
            | Row::ToolbarResetLayout
            | Row::MenuSoundsReset
            | Row::ResetAll
            | Row::ResetKeys
            | Row::QuickSetup
            | Row::OpenDataFolder
            | Row::MoveDataFolder
            | Row::OpenLogFile
            | Row::UpdatesVersion
            | Row::UpdatesStatus
            | Row::UpdatesInstall
            | Row::UpdatesRestart
            | Row::UpdatesPage
            | Row::FeedbackHome
            | Row::Support
            | Row::Documents
            // The other look is not there yet (ADR-0282).
            | Row::UiStyle
            | Row::FeedbackBug
            | Row::FeedbackFeature => false,
            _ => true,
        }
    }

    pub fn pin_icons(self) -> [Icon; 4] {
        use Icon::*;
        match self {
            Row::Dim | Row::SongSelectDim => [Sun, Moon, Contrast, Monitor],
            Row::GlobalOffset => [Offset, Wave, Sliders, Centre],
            Row::MasterVolume
            | Row::MusicVolume
            | Row::MenuMusicVolume
            | Row::UnfocusedVolume
            | Row::EffectsVolume
            | Row::HitsoundVolume => [Audio, Wave, Headphones, Note],
            Row::QuieterUnfocused => [Audio, Monitor, Headphones, Wave],
            Row::MenuMusic => [Note, Audio, Headphones, Wave],
            Row::Skin | Row::SkinProfile | Row::SkinBuilder => [Skin, Layers, Library, Pin],
            Row::Display | Row::WindowedSize | Row::FullscreenSize | Row::ScreenMode => {
                [Monitor, Layers, Centre, Gear]
            }
            Row::Sensitivity => [Cursor, Centre, Frame, Sliders],
            Row::ConfigureTablet => [Tablet, Centre, Sliders, Link],
            Row::KeyBindings => [Keys, Gear, Link, Pin],
            _ if self.key_slot().is_some() => [Keys, Gear, Link, Pin],
            _ => {
                let first = slam_ui::settings_screen::icons::icon(self.section());
                [first, Sliders, Pin, Link]
            }
        }
    }

    /// The key of the row's hint text, if it has one.
    pub fn hint_key(self) -> Option<&'static str> {
        match self {
            Row::HitsoundDelay => Some("settings-audio-hitsound-delay-hint"),
            Row::UnfocusedVolume => Some("settings-audio-unfocused-volume-hint"),
            Row::PositionalHitsoundsLevel => Some("settings-audio-positional-hitsounds-level-hint"),
            Row::Backend => Some("settings-audio-backend-hint"),
            Row::GlobalOffset => Some("settings-offset-global-hint"),
            Row::OffsetPerDevice => Some("settings-offset-per-device-hint"),
            Row::MouseButtons => Some("settings-keys-mouse-buttons-hint"),
            Row::HighPrecisionMouse => Some("settings-input-high-precision-hint"),
            Row::MouseSideButtons => Some("settings-input-mouse-side-buttons-hint"),
            Row::VolumeOverlay => Some("settings-general-volume-overlay-hint"),
            Row::Design => Some("settings-general-design-hint"),
            Row::ToolbarGridSnap => Some("settings-toolbar-grid-snap-hint"),
            Row::ToolbarStyle => Some("settings-general-toolbar-style-hint"),
            Row::ToolbarVisibility => Some("settings-general-toolbar-visibility-hint"),
            Row::PinnedStyle => Some("settings-general-pinned-style-hint"),
            Row::ToolbarPlayer => Some("settings-general-toolbar-player-hint"),
            Row::ToolbarTransparency => Some("settings-general-toolbar-transparency-hint"),
            Row::ToolbarBlur => Some("settings-general-toolbar-blur-hint"),
            Row::ToolbarShadowStrength => Some("settings-general-toolbar-shadow-strength-hint"),
            Row::ToolbarFadeLength => Some("settings-general-toolbar-fade-length-hint"),
            Row::Effects => Some("settings-general-effects-hint"),
            Row::Animations => Some("settings-general-animations-hint"),
            Row::ShowHotkeyHints => Some("settings-general-show-hotkey-hints-hint"),
            Row::OriginalMetadata => Some("settings-general-original-metadata-hint"),
            Row::MoveDataFolder => Some("settings-general-move-data-hint"),
            Row::MenuScale => Some("settings-general-menu-scale-hint"),
            Row::GameScale => Some("settings-general-game-scale-hint"),
            Row::MenuBackground => Some("settings-general-menu-background-hint"),
            Row::MenuStyle => Some("settings-general-menu-style-hint"),
            Row::UiStyle => Some("settings-general-ui-style-hint"),
            Row::MenuLinks => Some("settings-general-menu-links-hint"),
            Row::ScreenMode => Some("settings-layout-screen-mode-hint"),
            Row::VideoDriver => Some("settings-layout-video-driver-hint"),
            Row::Renderer => Some("settings-layout-renderer-hint"),
            Row::UpdateRate => Some("settings-frame-update-rate-hint"),
            Row::DrawRate => Some("settings-frame-draw-rate-hint"),
            Row::MenuDrawRate => Some("settings-frame-menu-draw-rate-hint"),
            Row::FpsMode => Some("settings-frame-fps-mode-hint"),
            Row::PlayerLoader => Some("settings-gameplay-player-loader-hint"),
            Row::ExtendedGamma => Some("settings-gameplay-extended-gamma-hint"),
            Row::SongSelectInfoAutoWidth => Some("settings-song-select-info-auto-width-hint"),
            Row::SongSelectModHotkeys => Some("settings-song-select-mod-hotkeys-hint"),
            Row::BreakDisplay => Some("settings-gameplay-break-display-hint"),
            Row::SkipBreaks => Some("settings-gameplay-skip-breaks-hint"),
            Row::Practice => Some("settings-gameplay-practice-hint"),
            Row::ScalingMode => Some("settings-scaling-mode-hint"),
            Row::AlwaysPlayFirstComboBreak => {
                Some("settings-gameplay-always-play-first-combo-break-hint")
            }
            Row::ServiceSounds => Some("settings-gameplay-service-sounds-hint"),
            Row::SnakingIn => Some("settings-gameplay-snaking-in-hint"),
            Row::SnakingOut => Some("settings-gameplay-snaking-out-hint"),
            Row::HitLighting => Some("settings-gameplay-hit-lighting-hint"),
            Row::HitAnimations => Some("settings-gameplay-hit-animations-hint"),
            Row::ComboBursts => Some("settings-gameplay-combo-bursts-hint"),
            Row::HudAnimations => Some("settings-gameplay-hud-animations-hint"),
            Row::HoldToConfirm => Some("settings-gameplay-hold-to-confirm-hint"),
            Row::Gamma => Some("settings-gameplay-gamma-hint"),
            Row::RestartAnimation => Some("settings-gameplay-restart-animation-hint"),
            Row::BeatmapSkins => Some("settings-gameplay-beatmap-skins-hint"),
            Row::BeatmapColours => Some("settings-gameplay-beatmap-colours-hint"),
            Row::BeatmapHitsounds => Some("settings-gameplay-beatmap-hitsounds-hint"),
            Row::BeatmapSkinOverProfile => Some("settings-gameplay-beatmap-skin-over-profile-hint"),
            Row::AutoCursorSize => Some("settings-gameplay-auto-cursor-size-hint"),
            Row::SkipButton => Some("settings-gameplay-skip-button-hint"),
            Row::PauseMenuStyle => Some("settings-gameplay-pause-menu-style-hint"),
            Row::ResultsLayout => Some("settings-general-results-layout-hint"),
            Row::ResultsToolbar => Some("settings-general-results-toolbar-hint"),
            Row::SkinProfile => Some("settings-skin-profile-hint"),
            Row::SkinHotkeysScope => Some("settings-skin-hotkeys-scope-hint"),
            Row::SkinApplyInPlay => Some("settings-skin-apply-in-play-hint"),
            Row::HudLayout => Some("settings-skin-hud-layout-hint"),
            Row::HudMeterScale => Some("settings-skin-hud-meter-scale-hint"),
            Row::DiscordPresence if crate::discord::registered() => {
                Some("settings-feedback-discord-hint")
            }
            Row::DiscordPresence => Some("settings-feedback-discord-soon"),
            Row::UpdatesChannel => Some("settings-updates-channel-hint"),
            Row::Sensitivity => Some("settings-input-sensitivity-hint"),
            Row::Rules => Some("settings-gameplay-rules-hint"),
            Row::FileAssociations => Some("settings-feedback-file-associations-hint"),
            _ => None,
        }
    }

    /// The icon of a button or tile row. The set has no file, bug or arrow icons: the
    /// nearest are used.
    pub fn icon(self) -> Option<ButtonIcon> {
        let icon = match self {
            Row::OpenDataFolder | Row::SongsFolder => Icon::Library,
            Row::QuickSetup => Icon::Sliders,
            Row::MoveDataFolder => Icon::Swap,
            Row::OpenLogFile => Icon::File,
            Row::ConfigureTablet => Icon::Tablet,
            Row::Design => Icon::Layout,
            Row::UpdatesStatus => Icon::Reset,
            Row::UpdatesInstall => Icon::Plus,
            Row::UpdatesRestart => Icon::Power,
            Row::UpdatesPage => Icon::External,
            Row::ResetKeys | Row::ResetAll | Row::ToolbarResetLayout | Row::MenuSoundsReset => {
                Icon::Reset
            }
            Row::Sounds => Icon::Audio,
            Row::SkinBuilder => Icon::Skin,
            Row::HudLayouts | Row::ResultsLayouts => Icon::Layout,
            Row::FeedbackBug => Icon::Bug,
            Row::FeedbackFeature => Icon::Mods,
            Row::FeedbackHome => Icon::Branch,
            Row::Documents => Icon::File,
            Row::Support => Icon::Heart,
            _ => return None,
        };
        Some(ButtonIcon::Msdf(icon))
    }

    /// Whether the row's button opens something outside the game: it ends in an arrow.
    pub fn external(self) -> bool {
        matches!(
            self,
            Row::OpenDataFolder | Row::OpenLogFile | Row::UpdatesPage
        )
    }

    /// Whether the row's choice may be a segmented control when it has two to four options:
    /// not for those whose options are the machine's or the player's own, or long names.
    pub fn segmented(self) -> bool {
        !matches!(
            self,
            Row::Display
                | Row::Backend
                | Row::FullscreenSize
                | Row::WindowedSize
                | Row::Skin
                | Row::SkinActions
                | Row::SkinProfile
                | Row::ToolbarStyle
                | Row::HudLayout
                | Row::ResultsLayout
                | Row::Device
                | Row::Language
                // Names too long for a segment of the panel, in at least one language.
                | Row::MenuBackground
                | Row::PauseMenuStyle
                | Row::FpsMode
                | Row::KeyOverlayAnimation
                | Row::UpdatesChannel
                | Row::SongSelectDifficultyInfo
                | Row::SkinHotkeysScope
                | Row::FpsCorner
                | Row::FpsScreens
        )
    }

    /// The key of the name of the group (card) the row is in. The rows of a group follow one
    /// another within their section in [`Row::ALL`].
    pub fn group(self) -> &'static str {
        match self {
            Row::QuickSetup | Row::OpenDataFolder | Row::MoveDataFolder | Row::OpenLogFile => {
                "settings-group-game"
            }
            Row::ResetAll => "settings-group-danger-zone",
            Row::MasterVolume
            | Row::MusicVolume
            | Row::EffectsVolume
            | Row::HitsoundVolume
            | Row::QuieterUnfocused
            | Row::UnfocusedVolume => "settings-group-volume",
            Row::MenuMusic | Row::MenuMusicVolume => "settings-group-main-menu",
            Row::Sounds => "settings-group-sounds",
            Row::MenuSounds | Row::MenuSoundsVolume | Row::MenuSoundsReset => {
                "settings-group-sounds-all"
            }
            Row::HitsoundDelay | Row::PositionalHitsoundsLevel => "settings-group-hitsounds",
            Row::Backend | Row::Device | Row::BufferFrames | Row::BufferLatency => {
                "settings-group-device"
            }
            Row::GlobalOffset | Row::OffsetDevice | Row::OffsetPerDevice => "settings-group-offset",
            Row::KeyBindings => "settings-group-bindings",
            Row::ConfigureTablet => "settings-group-tablet-configure",
            Row::Design => "settings-group-design",
            Row::MouseButtons
            | Row::HighPrecisionMouse
            | Row::MouseSideButtons
            | Row::Sensitivity => "settings-group-mouse",
            Row::ScreenshotFormat | Row::ScreenshotQuality => "settings-group-screenshots",
            Row::LeftKey1
            | Row::LeftKey2
            | Row::RightKey1
            | Row::RightKey2
            | Row::SmokeKey1
            | Row::SmokeKey2 => "settings-group-bind-gameplay",
            Row::ToggleFpsKey
            | Row::ToggleSettingsKey
            | Row::ScreenshotKey
            | Row::ToggleLeaderboardKey
            | Row::PracticeKey
            | Row::ToggleHudKey => "settings-group-bind-interface",
            Row::ToggleModsKey | Row::RandomBeatmapKey | Row::BeatmapOptionsKey => {
                "settings-group-bind-song-select"
            }
            Row::VolumeUpKey
            | Row::VolumeDownKey
            | Row::VolumePreviousKey
            | Row::VolumeNextKey
            | Row::ToggleMuteKey => "settings-group-bind-volume",
            Row::PreviousSkinKey | Row::NextSkinKey | Row::RandomSkinKey => {
                "settings-group-bind-skins"
            }
            Row::ResetKeys => "settings-group-danger-zone",
            Row::Language | Row::OriginalMetadata => "settings-group-language",
            Row::ScreenMode
            | Row::NotFullscreenNote
            | Row::Display
            | Row::FullscreenSize
            | Row::WindowedSize
            | Row::MinimiseOnFocusLoss => "settings-group-window",
            Row::ScalingMode
            | Row::ScalingWidth
            | Row::ScalingHeight
            | Row::ScalingX
            | Row::ScalingY
            | Row::ScalingBackground
            | Row::ScalingDim => "settings-group-scaling",
            Row::VideoDriver | Row::Renderer => "settings-group-renderer",
            Row::Intro
            | Row::IntroVoice
            | Row::UiStyle
            | Row::MenuStyle
            | Row::MenuLinks
            | Row::ColourScheme
            | Row::VolumeOverlay => "settings-group-menu",
            Row::ToolbarEditorHelp
            | Row::ToolbarEditor
            | Row::ToolbarGridSnap
            | Row::ToolbarGridSize
            | Row::ToolbarResetLayout => "settings-group-toolbar-layout",
            Row::ToolbarStyle
            | Row::ToolbarVisibility
            | Row::PinnedStyle
            | Row::ToolbarPlayer
            | Row::ToolbarPlayerScale
            | Row::ToolbarTransparency
            | Row::ToolbarBlur
            | Row::ToolbarHeight
            | Row::ToolbarIconSize
            | Row::ToolbarChipWidth
            | Row::ToolbarPopupWidth
            | Row::ToolbarPopupHeight
            | Row::ToolbarMarginTop
            | Row::ToolbarMarginRight
            | Row::ToolbarMarginBottom
            | Row::ToolbarMarginLeft
            | Row::ToolbarShadowStrength
            | Row::ToolbarFadeLength => "settings-group-toolbar",
            Row::Effects
            | Row::ParallaxEnabled
            | Row::Parallax
            | Row::Blur
            | Row::BlurStrength
            | Row::Shadows
            | Row::ShadowStrength => "settings-group-effects",
            Row::Animations | Row::AnimationSpeed | Row::ShowHotkeyHints => {
                "settings-group-animation"
            }
            Row::MenuScale | Row::GameScale => "settings-group-scale",
            Row::SkinPreview
            | Row::Skin
            | Row::SkinActions
            | Row::SkinProfile
            | Row::SkinHotkeysScope
            | Row::SkinHotkeyToast
            | Row::SkinApplyInPlay
            | Row::SkinBuilder => "settings-group-skin",
            Row::HudLayout | Row::HudMeterScale | Row::HudLayouts => "settings-group-hud",
            Row::BeatmapSkins
            | Row::BeatmapSkinOverProfile
            | Row::BeatmapColours
            | Row::BeatmapHitsounds => "settings-group-beatmap-skins",
            Row::MenuCursor
            | Row::MenuCursorRotate
            | Row::MenuCursorSpin
            | Row::MenuCursorTrail
            | Row::MenuCursorSize
            | Row::MenuCursorRipple => "settings-group-menu-cursor",
            Row::CursorStyle
            | Row::CursorSize
            | Row::AutoCursorSize
            | Row::CursorTrail
            | Row::CursorRipple => "settings-group-cursor",
            Row::HitLighting
            | Row::HitAnimations
            | Row::ComboBursts
            | Row::MenuBackground
            | Row::PauseMenuStyle
            | Row::SkipButton
            | Row::ResultsLayout
            | Row::ResultsLayouts
            | Row::ResultsToolbar => "settings-group-elements",
            Row::UpdateRate
            | Row::UpdateHz
            | Row::DrawRate
            | Row::DrawHz
            | Row::MenuDrawRate
            | Row::MenuDrawHz => "settings-group-rates",
            Row::ShowFps | Row::FpsCorner | Row::FpsScreens | Row::FpsMode => {
                "settings-group-fps-counter"
            }
            Row::PlayerLoader | Row::Rules | Row::Gamma | Row::ExtendedGamma | Row::Dim => {
                "settings-group-general"
            }
            Row::SongSelectDim
            | Row::SongSelectSetHeight
            | Row::SongSelectDifficultyHeight
            | Row::SongSelectCurve
            | Row::SongSelectInfoWidth
            | Row::SongSelectInfoHeight
            | Row::SongSelectInfoAutoWidth
            | Row::SongSelectDifficultyInfo
            | Row::SongSelectModHotkeys
            | Row::SongSelectThumbnails
            | Row::SongSelectThumbnailStyle
            | Row::SongSelectSelectedPattern => "settings-group-song-select",
            Row::AlwaysPlayFirstComboBreak
            | Row::WarningArrows
            | Row::SkipBreaks
            | Row::Practice
            | Row::PlayfieldBorder
            | Row::Countdown
            | Row::ServiceSounds
            | Row::BreakDisplay
            | Row::DisableWinKey => "settings-group-play",
            Row::SnakingIn | Row::SnakingOut => "settings-group-objects",
            Row::KeyOverlay | Row::KeyOverlayAnimation | Row::HudAnimations => {
                "settings-group-hud-overlay"
            }
            Row::PauseMenuScale | Row::HoldToConfirm | Row::RestartAnimation => {
                "settings-group-pause"
            }
            Row::SongsFolder => "settings-group-folders",
            Row::FeedbackHome | Row::FeedbackBug | Row::FeedbackFeature | Row::Documents => {
                "settings-group-links"
            }
            Row::DiscordPresence | Row::FileAssociations => "settings-group-integration",
            Row::Support => "settings-group-support",
            Row::UpdatesCheck
            | Row::UpdatesChannel
            | Row::UpdatesVersion
            | Row::UpdatesStatus
            | Row::UpdatesInstall
            | Row::UpdatesRestart
            | Row::UpdatesPage => "settings-group-updates",
        }
    }

    /// The section of the screen the row is in: one of the `section::*` indices.
    pub fn section(self) -> usize {
        match self {
            Row::MasterVolume
            | Row::MusicVolume
            | Row::MenuMusic
            | Row::MenuMusicVolume
            | Row::QuieterUnfocused
            | Row::UnfocusedVolume
            | Row::Sounds
            | Row::HitsoundVolume
            | Row::EffectsVolume
            | Row::HitsoundDelay
            | Row::PositionalHitsoundsLevel
            | Row::Backend
            | Row::Device
            | Row::BufferFrames
            | Row::BufferLatency => section::AUDIO,
            Row::GlobalOffset | Row::OffsetDevice | Row::OffsetPerDevice => section::OFFSET,
            Row::KeyBindings
            | Row::ConfigureTablet
            | Row::MouseButtons
            | Row::HighPrecisionMouse
            | Row::MouseSideButtons
            | Row::Sensitivity
            | Row::ScreenshotFormat
            | Row::ScreenshotQuality => section::KEYS,
            // The key bindings page's rows are in no section of the list.
            Row::LeftKey1
            | Row::LeftKey2
            | Row::RightKey1
            | Row::RightKey2
            | Row::SmokeKey1
            | Row::SmokeKey2
            | Row::ToggleFpsKey
            | Row::ToggleSettingsKey
            | Row::ScreenshotKey
            | Row::ToggleLeaderboardKey
            | Row::PracticeKey
            | Row::ToggleHudKey
            | Row::ToggleModsKey
            | Row::RandomBeatmapKey
            | Row::BeatmapOptionsKey
            | Row::VolumeUpKey
            | Row::VolumeDownKey
            | Row::VolumePreviousKey
            | Row::VolumeNextKey
            | Row::ToggleMuteKey
            | Row::PreviousSkinKey
            | Row::NextSkinKey
            | Row::RandomSkinKey
            | Row::ResetKeys => section::PAGE,
            Row::Language
            | Row::OriginalMetadata
            | Row::ScreenMode
            | Row::NotFullscreenNote
            | Row::Display
            | Row::FullscreenSize
            | Row::WindowedSize
            | Row::MinimiseOnFocusLoss
            | Row::ScalingMode
            | Row::ScalingWidth
            | Row::ScalingHeight
            | Row::ScalingX
            | Row::ScalingY
            | Row::ScalingBackground
            | Row::ScalingDim
            | Row::VideoDriver
            | Row::Renderer
            | Row::Intro
            | Row::IntroVoice
            | Row::Design
            | Row::GameScale => section::LAYOUT,
            Row::UiStyle
            | Row::MenuStyle
            | Row::MenuLinks
            | Row::ToolbarStyle
            | Row::ToolbarVisibility
            | Row::PinnedStyle
            | Row::ToolbarPlayer
            | Row::ToolbarPlayerScale
            | Row::ToolbarTransparency
            | Row::ToolbarBlur
            | Row::ToolbarHeight
            | Row::ToolbarIconSize
            | Row::ToolbarChipWidth
            | Row::ToolbarPopupWidth
            | Row::ToolbarPopupHeight
            | Row::ToolbarMarginTop
            | Row::ToolbarMarginRight
            | Row::ToolbarMarginBottom
            | Row::ToolbarMarginLeft
            | Row::ToolbarShadowStrength
            | Row::ToolbarFadeLength
            | Row::ToolbarEditorHelp
            | Row::ToolbarEditor
            | Row::ToolbarGridSnap
            | Row::ToolbarGridSize
            | Row::ToolbarResetLayout
            | Row::ColourScheme
            | Row::VolumeOverlay
            | Row::Effects
            | Row::ParallaxEnabled
            | Row::Parallax
            | Row::Blur
            | Row::BlurStrength
            | Row::Shadows
            | Row::ShadowStrength
            | Row::Animations
            | Row::AnimationSpeed
            | Row::ShowHotkeyHints
            | Row::MenuScale
            | Row::MenuBackground
            | Row::MenuCursor
            | Row::MenuCursorRotate
            | Row::MenuCursorSpin
            | Row::MenuCursorTrail
            | Row::MenuCursorSize
            | Row::MenuCursorRipple
            | Row::PauseMenuStyle
            | Row::ResultsLayout
            | Row::ResultsLayouts
            | Row::ResultsToolbar
            | Row::PauseMenuScale
            | Row::SongSelectDim
            | Row::SongSelectSetHeight
            | Row::SongSelectDifficultyHeight
            | Row::SongSelectCurve
            | Row::SongSelectInfoWidth
            | Row::SongSelectInfoHeight
            | Row::SongSelectInfoAutoWidth
            | Row::SongSelectDifficultyInfo
            | Row::SongSelectThumbnails
            | Row::SongSelectThumbnailStyle
            | Row::SongSelectSelectedPattern => section::DESIGN,
            // Everything that takes its look or sound from the skin, or is about the
            // cursor (ADR-0133). The rows show in the order of `Row::ALL`.
            Row::SkinPreview
            | Row::Skin
            | Row::SkinActions
            | Row::SkinProfile
            | Row::SkinHotkeysScope
            | Row::SkinHotkeyToast
            | Row::SkinApplyInPlay
            | Row::SkinBuilder
            | Row::HudLayout
            | Row::HudMeterScale
            | Row::HudLayouts
            | Row::BeatmapSkins
            | Row::BeatmapSkinOverProfile
            | Row::BeatmapColours
            | Row::BeatmapHitsounds
            | Row::CursorStyle
            | Row::CursorSize
            | Row::AutoCursorSize
            | Row::CursorTrail
            | Row::CursorRipple
            | Row::HitLighting
            | Row::HitAnimations
            | Row::ComboBursts
            | Row::SkipButton => section::SKIN,
            Row::MenuSounds | Row::MenuSoundsVolume | Row::MenuSoundsReset => section::SOUNDS,
            Row::UpdateRate
            | Row::UpdateHz
            | Row::DrawRate
            | Row::DrawHz
            | Row::MenuDrawRate
            | Row::MenuDrawHz
            | Row::ShowFps
            | Row::FpsCorner
            | Row::FpsScreens
            | Row::FpsMode => section::FRAME,
            Row::SongSelectModHotkeys
            | Row::Rules
            | Row::Gamma
            | Row::ExtendedGamma
            | Row::Dim
            | Row::PlayerLoader
            | Row::AlwaysPlayFirstComboBreak
            | Row::WarningArrows
            | Row::SkipBreaks
            | Row::Practice
            | Row::PlayfieldBorder
            | Row::Countdown
            | Row::ServiceSounds
            | Row::BreakDisplay
            | Row::DisableWinKey
            | Row::SnakingIn
            | Row::SnakingOut
            | Row::KeyOverlay
            | Row::KeyOverlayAnimation
            | Row::HudAnimations
            | Row::HoldToConfirm
            | Row::RestartAnimation => section::GAMEPLAY,
            Row::QuickSetup
            | Row::OpenDataFolder
            | Row::MoveDataFolder
            | Row::OpenLogFile
            | Row::ResetAll
            | Row::UpdatesCheck
            | Row::UpdatesChannel
            | Row::UpdatesVersion
            | Row::UpdatesStatus
            | Row::UpdatesInstall
            | Row::UpdatesRestart
            | Row::UpdatesPage => section::GENERAL,
            Row::SongsFolder => section::LIBRARY,
            Row::FeedbackHome
            | Row::Documents
            | Row::FeedbackBug
            | Row::FeedbackFeature
            | Row::DiscordPresence
            | Row::FileAssociations
            | Row::Support => section::FEEDBACK,
        }
    }

    pub(in crate::shell) fn label_key(self) -> &'static str {
        match self {
            Row::MasterVolume => "settings-audio-master-volume",
            Row::MusicVolume => "settings-audio-music-volume",
            Row::MenuMusic => "settings-audio-menu-music",
            Row::QuieterUnfocused => "settings-audio-quieter-unfocused",
            Row::UnfocusedVolume => "settings-audio-unfocused-volume",
            Row::MenuMusicVolume => "settings-audio-menu-music-volume",
            Row::HitsoundVolume => "settings-audio-hitsound-volume",
            Row::EffectsVolume => "settings-audio-effects-volume",
            Row::HitsoundDelay => "settings-audio-hitsound-delay",
            Row::PositionalHitsoundsLevel => "settings-audio-positional-hitsounds-level",
            Row::Backend => "settings-audio-backend",
            Row::Device => "settings-audio-device",
            Row::BufferFrames => "settings-audio-buffer",
            Row::BufferLatency => "settings-audio-latency-note",
            Row::GlobalOffset => "settings-offset-global",
            Row::OffsetDevice => "settings-offset-device-note",
            Row::OffsetPerDevice => "settings-offset-per-device",
            Row::KeyBindings => "settings-keys-edit-bindings",
            Row::ConfigureTablet => "settings-tablet-configure",
            Row::Design => "settings-general-design",
            Row::MouseButtons => "settings-keys-mouse-buttons",
            Row::HighPrecisionMouse => "settings-input-high-precision",
            Row::MouseSideButtons => "settings-input-mouse-side-buttons",
            Row::Sensitivity => "settings-input-sensitivity",
            Row::LeftKey1 => "settings-keys-left-1",
            Row::LeftKey2 => "settings-keys-left-2",
            Row::RightKey1 => "settings-keys-right-1",
            Row::RightKey2 => "settings-keys-right-2",
            Row::SmokeKey1 => "settings-keys-smoke-1",
            Row::SmokeKey2 => "settings-keys-smoke-2",
            Row::ToggleFpsKey => "settings-keys-toggle-fps",
            Row::ToggleSettingsKey => "settings-keys-toggle-settings",
            Row::VolumeUpKey => "settings-keys-volume-up",
            Row::VolumeDownKey => "settings-keys-volume-down",
            Row::VolumePreviousKey => "settings-keys-volume-previous",
            Row::VolumeNextKey => "settings-keys-volume-next",
            Row::ToggleMuteKey => "settings-keys-toggle-mute",
            Row::PreviousSkinKey => "settings-keys-previous-skin",
            Row::NextSkinKey => "settings-keys-next-skin",
            Row::RandomSkinKey => "settings-keys-random-skin",
            Row::ScreenshotKey => "settings-keys-screenshot",
            Row::ToggleLeaderboardKey => "settings-keys-toggle-leaderboard",
            Row::PracticeKey => "settings-keys-practice",
            Row::ToggleHudKey => "settings-keys-toggle-hud",
            Row::ToggleModsKey => "settings-keys-toggle-mods",
            Row::RandomBeatmapKey => "settings-keys-random-beatmap",
            Row::BeatmapOptionsKey => "settings-keys-beatmap-options",
            Row::ScreenshotFormat => "settings-general-screenshot-format",
            Row::ScreenshotQuality => "settings-general-screenshot-quality",
            Row::ResetKeys => "settings-keys-reset",
            Row::Language => "settings-layout-language",
            Row::OriginalMetadata => "settings-general-original-metadata",
            Row::Intro => "settings-general-intro",
            Row::IntroVoice => "settings-general-intro-voice",
            Row::ColourScheme => "settings-general-colour-scheme",
            Row::VolumeOverlay => "settings-general-volume-overlay",
            Row::ToolbarStyle => "settings-general-toolbar-style",
            Row::ToolbarVisibility => "settings-general-toolbar-visibility",
            Row::PinnedStyle => "settings-general-pinned-style",
            Row::ToolbarPlayer => "settings-general-toolbar-player",
            Row::ToolbarPlayerScale => "settings-general-toolbar-player-scale",
            Row::ToolbarTransparency => "settings-general-toolbar-transparency",
            Row::ToolbarBlur => "settings-general-toolbar-blur",
            Row::ToolbarHeight => "settings-general-toolbar-height",
            Row::ToolbarIconSize => "settings-general-toolbar-icon-size",
            Row::ToolbarChipWidth => "settings-general-toolbar-chip-width",
            Row::ToolbarPopupWidth => "settings-general-toolbar-popup-width",
            Row::ToolbarPopupHeight => "settings-general-toolbar-popup-height",
            Row::ToolbarMarginTop => "settings-general-toolbar-margin-top",
            Row::ToolbarMarginRight => "settings-general-toolbar-margin-right",
            Row::ToolbarMarginBottom => "settings-general-toolbar-margin-bottom",
            Row::ToolbarMarginLeft => "settings-general-toolbar-margin-left",
            Row::ToolbarShadowStrength => "settings-general-toolbar-shadow-strength",
            Row::ToolbarFadeLength => "settings-general-toolbar-fade-length",
            Row::ToolbarEditorHelp => "settings-toolbar-editor-help",
            Row::ToolbarEditor => "settings-toolbar-editor",
            Row::ToolbarGridSnap => "settings-toolbar-grid-snap",
            Row::ToolbarGridSize => "settings-toolbar-grid-size",
            Row::ToolbarResetLayout => "settings-toolbar-reset-layout",
            Row::Effects => "settings-general-effects",
            Row::Parallax => "settings-general-parallax",
            Row::ParallaxEnabled => "settings-general-parallax-enabled",
            Row::Blur => "settings-general-blur",
            Row::BlurStrength => "settings-general-blur-strength",
            Row::Shadows => "settings-general-shadows",
            Row::ShadowStrength => "settings-general-shadow-strength",
            Row::MenuCursorRotate => "settings-general-cursor-rotate",
            Row::MenuCursorSpin => "settings-general-cursor-spin",
            Row::MenuCursorTrail => "settings-general-cursor-trail",
            Row::MenuCursorSize => "settings-menu-cursor-size",
            Row::MenuCursorRipple => "settings-general-cursor-ripple",
            Row::Animations => "settings-general-animations",
            Row::AnimationSpeed => "settings-general-animation-speed",
            Row::ShowHotkeyHints => "settings-general-show-hotkey-hints",
            Row::MenuScale => "settings-general-menu-scale",
            Row::GameScale => "settings-general-game-scale",
            Row::MenuBackground => "settings-general-menu-background",
            Row::MenuCursor => "settings-general-menu-cursor",
            Row::CursorStyle => "settings-gameplay-cursor-style",
            Row::MenuSounds => "settings-audio-menu-sounds",
            Row::MenuSoundsVolume => "settings-audio-menu-sounds-volume",
            Row::MenuSoundsReset => "settings-audio-menu-sounds-reset",
            Row::Sounds => "settings-audio-sounds",
            Row::ScreenMode => "settings-layout-screen-mode",
            Row::NotFullscreenNote => "settings-layout-not-fullscreen-note",
            Row::Display => "settings-layout-display",
            Row::FullscreenSize | Row::WindowedSize => "settings-layout-resolution",
            Row::MinimiseOnFocusLoss => "settings-layout-minimise-on-focus-loss",
            Row::ScalingMode => "settings-scaling-mode",
            Row::ScalingWidth => "settings-scaling-width",
            Row::ScalingHeight => "settings-scaling-height",
            Row::ScalingX => "settings-scaling-x",
            Row::ScalingY => "settings-scaling-y",
            Row::ScalingBackground => "settings-scaling-background",
            Row::ScalingDim => "settings-scaling-dim",
            Row::VideoDriver => "settings-layout-video-driver",
            Row::Renderer => "settings-layout-renderer",
            Row::UpdateRate | Row::UpdateHz => "settings-frame-update-rate",
            Row::DrawRate | Row::DrawHz => "settings-frame-draw-rate",
            Row::MenuDrawRate | Row::MenuDrawHz => "settings-frame-menu-draw-rate",
            Row::ShowFps => "settings-frame-show-fps",
            Row::FpsCorner => "settings-frame-fps-corner",
            Row::FpsScreens => "settings-frame-fps-screens",
            Row::FpsMode => "settings-frame-fps-mode",
            Row::Dim => "settings-gameplay-dim",
            Row::Gamma => "settings-gameplay-gamma",
            Row::ExtendedGamma => "settings-gameplay-extended-gamma",
            Row::PlayerLoader => "settings-gameplay-player-loader",
            Row::SongSelectDim => "settings-song-select-dim",
            Row::SongSelectSetHeight => "settings-song-select-set-height",
            Row::SongSelectDifficultyHeight => "settings-song-select-difficulty-height",
            Row::SongSelectCurve => "settings-song-select-curve",
            Row::SongSelectInfoWidth => "settings-song-select-info-width",
            Row::SongSelectInfoHeight => "settings-song-select-info-height",
            Row::SongSelectInfoAutoWidth => "settings-song-select-info-auto-width",
            Row::SongSelectDifficultyInfo => "settings-song-select-difficulty-info",
            Row::SongSelectModHotkeys => "settings-song-select-mod-hotkeys",
            Row::SongSelectThumbnails => "settings-song-select-thumbnails",
            Row::SongSelectThumbnailStyle => "settings-song-select-thumbnail-style",
            Row::SongSelectSelectedPattern => "settings-song-select-selected-pattern",
            Row::BeatmapSkins => "settings-gameplay-beatmap-skins",
            Row::BeatmapSkinOverProfile => "settings-gameplay-beatmap-skin-over-profile",
            Row::BeatmapColours => "settings-gameplay-beatmap-colours",
            Row::BeatmapHitsounds => "settings-gameplay-beatmap-hitsounds",
            Row::AlwaysPlayFirstComboBreak => "settings-gameplay-always-play-first-combo-break",
            Row::WarningArrows => "settings-gameplay-warning-arrows",
            Row::SkipBreaks => "settings-gameplay-skip-breaks",
            Row::Practice => "settings-gameplay-practice",
            Row::PlayfieldBorder => "settings-gameplay-playfield-border",
            Row::Countdown => "settings-gameplay-countdown",
            Row::ServiceSounds => "settings-gameplay-service-sounds",
            Row::BreakDisplay => "settings-gameplay-break-display",
            Row::DisableWinKey => WIN_KEY_LABEL,
            Row::SnakingIn => "settings-gameplay-snaking-in",
            Row::SnakingOut => "settings-gameplay-snaking-out",
            Row::HitLighting => "settings-gameplay-hit-lighting",
            Row::HitAnimations => "settings-gameplay-hit-animations",
            Row::ComboBursts => "settings-gameplay-combo-bursts",
            Row::KeyOverlay => "settings-gameplay-key-overlay",
            Row::KeyOverlayAnimation => "settings-gameplay-key-overlay-animation",
            Row::HudAnimations => "settings-gameplay-hud-animations",
            Row::CursorTrail => "settings-gameplay-cursor-trail",
            Row::CursorRipple => "settings-gameplay-cursor-ripple",
            Row::CursorSize => "settings-gameplay-cursor-size",
            Row::AutoCursorSize => "settings-gameplay-auto-cursor-size",
            Row::Rules => "settings-gameplay-rules",
            Row::PauseMenuStyle => "settings-gameplay-pause-menu-style",
            Row::SkipButton => "settings-gameplay-skip-button",
            Row::ResultsLayout => "settings-general-results-layout",
            Row::ResultsLayouts => "settings-general-results-layouts",
            Row::ResultsToolbar => "settings-general-results-toolbar",
            Row::UiStyle => "settings-general-ui-style",
            Row::MenuStyle => "settings-general-menu-style",
            Row::MenuLinks => "settings-general-menu-links",
            Row::PauseMenuScale => "settings-gameplay-pause-menu-scale",
            Row::HoldToConfirm => "settings-gameplay-hold-to-confirm",
            Row::RestartAnimation => "settings-gameplay-restart-animation",
            Row::SkinPreview => "settings-skin-preview",
            Row::Skin => "settings-gameplay-skin",
            Row::SkinActions => "settings-skin-actions",
            Row::SkinProfile => "settings-skin-profile",
            Row::SkinHotkeysScope => "settings-skin-hotkeys-scope",
            Row::SkinHotkeyToast => "settings-skin-hotkey-toast",
            Row::SkinApplyInPlay => "settings-skin-apply-in-play",
            Row::SkinBuilder => "settings-skin-builder",
            Row::HudLayout => "settings-skin-hud-layout",
            Row::HudMeterScale => "settings-skin-hud-meter-scale",
            Row::HudLayouts => "settings-skin-hud-layouts",
            Row::QuickSetup => "settings-general-quick-setup",
            Row::OpenDataFolder => "settings-general-data-folder",
            Row::SongsFolder => "settings-library-songs-folder",
            Row::FeedbackHome => "settings-feedback-home",
            Row::Documents => "settings-feedback-documents",
            Row::Support => "settings-feedback-support",
            Row::FeedbackBug => "settings-feedback-bug",
            Row::FeedbackFeature => "settings-feedback-feature",
            Row::DiscordPresence => "settings-feedback-discord",
            Row::FileAssociations => "settings-feedback-file-associations",
            Row::UpdatesCheck => "settings-updates-check",
            Row::UpdatesChannel => "settings-updates-channel",
            Row::UpdatesVersion => "settings-updates-version",
            Row::UpdatesStatus => "settings-updates-status-button",
            Row::MoveDataFolder => "settings-general-move-data",
            Row::OpenLogFile => "settings-general-log-file",
            Row::ResetAll => "settings-general-reset-all",
            Row::UpdatesInstall => "settings-updates-install",
            Row::UpdatesRestart => "settings-updates-restart",
            Row::UpdatesPage => "settings-updates-page",
        }
    }

    /// Whether a change only takes effect after a restart: the video driver does, SDL
    /// reads it once at startup (ADR-0097), and so does the renderer, chosen when the
    /// window is made (ADR-0104), and the startup intro, which only plays then (ADR-0114).
    /// Other rows apply when the screen closes, the
    /// output reopened (ADR-0089), the language as it is picked (ADR-0091); the offset,
    /// mouse buttons and background from the next play (ADR-0048).
    pub fn restart_required(self) -> bool {
        matches!(
            self,
            Row::VideoDriver | Row::Renderer | Row::Intro | Row::IntroVoice
        )
    }
}
