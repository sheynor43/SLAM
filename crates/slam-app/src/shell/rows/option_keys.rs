//! The localization keys of the options rows choose from.

use super::*;

/// The Fluent key of a corner option.
pub(super) fn corner_key(corner: FpsCorner) -> &'static str {
    match corner {
        FpsCorner::TopLeft => "settings-option-top-left",
        FpsCorner::TopRight => "settings-option-top-right",
        FpsCorner::BottomLeft => "settings-option-bottom-left",
        FpsCorner::BottomRight => "settings-option-bottom-right",
    }
}

/// The Fluent key of a key overlay animation option.
pub(super) fn skip_button_key(style: SkipButtonStyle) -> &'static str {
    match style {
        SkipButtonStyle::Skin => "settings-option-skip-button-skin",
        SkipButtonStyle::Lazer => "settings-option-skip-button-lazer",
        SkipButtonStyle::Slam => "settings-option-skip-button-slam",
    }
}

pub(super) fn channel_key(channel: Channel) -> &'static str {
    match channel {
        Channel::Prerelease => "settings-option-channel-prerelease",
        Channel::Stable => "settings-option-channel-stable",
    }
}

pub(super) fn menu_style_key(style: MenuStyle) -> &'static str {
    match style {
        MenuStyle::Slam => "settings-option-menu-style-slam",
        MenuStyle::Stable => "settings-option-menu-style-stable",
    }
}

pub(super) fn toolbar_style_key(style: ToolbarStyle) -> &'static str {
    match style {
        ToolbarStyle::Solid => "settings-option-toolbar-style-solid",
        ToolbarStyle::Glass => "settings-option-toolbar-style-glass",
        ToolbarStyle::Floating => "settings-option-toolbar-style-floating",
        ToolbarStyle::Fade => "settings-option-toolbar-style-fade",
    }
}

pub(super) fn pinned_style_key(style: PinnedStyle) -> &'static str {
    match style {
        PinnedStyle::Icons => "settings-option-pinned-style-icons",
        PinnedStyle::Chips => "settings-option-pinned-style-chips",
        PinnedStyle::Menu => "settings-option-pinned-style-menu",
        PinnedStyle::Slider => "settings-option-pinned-style-slider",
    }
}

pub(super) fn toolbar_player_key(player: ToolbarPlayer) -> &'static str {
    match player {
        ToolbarPlayer::Button => "settings-option-toolbar-player-button",
        ToolbarPlayer::Pill => "settings-option-toolbar-player-pill",
        ToolbarPlayer::Off => "settings-option-toolbar-player-off",
    }
}

pub(super) fn screenshot_format_key(format: ScreenshotFormat) -> &'static str {
    match format {
        ScreenshotFormat::Jpeg => "settings-option-screenshot-format-jpeg",
        ScreenshotFormat::Png => "settings-option-screenshot-format-png",
    }
}

pub(super) fn results_toolbar_key(mode: ResultsToolbar) -> &'static str {
    match mode {
        ResultsToolbar::Auto => "settings-option-results-toolbar-auto",
        ResultsToolbar::Shown => "settings-option-results-toolbar-shown",
        ResultsToolbar::Hidden => "settings-option-results-toolbar-hidden",
    }
}

pub(super) fn results_layout_key(choice: ResultsChoice) -> &'static str {
    match choice {
        ResultsChoice::Stable => "settings-option-results-layout-stable",
        ResultsChoice::Skin | ResultsChoice::FromStyle => "settings-option-results-layout-skin",
        ResultsChoice::Slam => "settings-option-results-layout-slam",
    }
}

pub(super) fn rules_profile_key(profile: RulesProfile) -> &'static str {
    match profile {
        RulesProfile::Lazer => "settings-option-rules-lazer",
        RulesProfile::Stable => "settings-option-rules-stable",
    }
}

pub(super) fn pause_menu_style_key(style: PauseMenuStyle) -> &'static str {
    match style {
        PauseMenuStyle::Slam => "settings-option-pause-menu-style-slam",
        PauseMenuStyle::Stable => "settings-option-pause-menu-style-stable",
    }
}

/// The Fluent key of a break display option.
pub(super) fn scaling_mode_key(mode: ScalingMode) -> &'static str {
    match mode {
        ScalingMode::Off => "settings-option-scaling-off",
        ScalingMode::Gameplay => "settings-option-scaling-gameplay",
        ScalingMode::Everything => "settings-option-scaling-everything",
    }
}

pub(super) fn playfield_border_key(border: PlayfieldBorder) -> &'static str {
    match border {
        PlayfieldBorder::None => "settings-option-playfield-border-none",
        PlayfieldBorder::Corners => "settings-option-playfield-border-corners",
        PlayfieldBorder::Full => "settings-option-playfield-border-full",
    }
}

pub(super) fn break_display_key(display: BreakDisplay) -> &'static str {
    match display {
        BreakDisplay::Section => "settings-option-break-display-section",
        BreakDisplay::Slam => "settings-option-break-display-slam",
    }
}

pub(super) fn key_animation_key(animation: KeyOverlayAnimation) -> &'static str {
    match animation {
        KeyOverlayAnimation::Stable => "settings-option-key-overlay-animation-stable",
        KeyOverlayAnimation::StableThree => "settings-option-key-overlay-animation-stable-three",
        KeyOverlayAnimation::LazerThree => "settings-option-key-overlay-animation-lazer-three",
        KeyOverlayAnimation::Lazer => "settings-option-key-overlay-animation-lazer",
    }
}

/// The Fluent key of a difficulty info option (ADR-0151).
pub(super) fn difficulty_info_key(info: DifficultyInfo) -> &'static str {
    match info {
        DifficultyInfo::Stars => "settings-song-select-difficulty-info-stars",
        DifficultyInfo::Pp => "settings-song-select-difficulty-info-pp",
        DifficultyInfo::StarsAndPp => "settings-song-select-difficulty-info-stars-and-pp",
    }
}

/// The Fluent key of a skin keys' scope option (ADR-0201).
pub(super) fn skin_scope_key(scope: SkinHotkeyScope) -> &'static str {
    match scope {
        SkinHotkeyScope::Everywhere => "settings-option-skin-keys-everywhere",
        SkinHotkeyScope::OutsidePlay => "settings-option-skin-keys-outside-play",
        SkinHotkeyScope::Menus => "settings-option-skin-keys-menus",
    }
}

/// The Fluent key of a new look's timing option (ADR-0202).
pub(super) fn reskin_timing_key(timing: ReskinTiming) -> &'static str {
    match timing {
        ReskinTiming::Now => "settings-option-reskin-now",
        ReskinTiming::Pause => "settings-option-reskin-pause",
    }
}

/// The Fluent key of a thumbnails option.
pub(super) fn thumbnails_key(thumbnails: Thumbnails) -> &'static str {
    match thumbnails {
        Thumbnails::Off => "settings-option-thumbnails-off",
        Thumbnails::H64 => "settings-option-thumbnails-64",
        Thumbnails::H128 => "settings-option-thumbnails-128",
        Thumbnails::H256 => "settings-option-thumbnails-256",
    }
}

/// The Fluent key of a thumbnail style option (ADR-0174).
pub(super) fn thumbnail_style_key(style: ThumbnailStyle) -> &'static str {
    match style {
        ThumbnailStyle::Left => "settings-option-thumbnail-style-left",
        ThumbnailStyle::Full => "settings-option-thumbnail-style-full",
    }
}

/// The Fluent key of a cursor style option (ADR-0124).
pub(super) fn cursor_style_key(style: CursorStyle) -> &'static str {
    match style {
        CursorStyle::Slam => "settings-option-cursor-slam",
        CursorStyle::Skin => "settings-option-cursor-skin",
        CursorStyle::System => "settings-option-cursor-system",
    }
}

/// The Fluent key of a main menu background option.
pub(super) fn menu_background_key(background: MenuBackground) -> &'static str {
    match background {
        MenuBackground::Beatmap => "settings-option-menu-background-beatmap",
        MenuBackground::Skin => "settings-option-menu-background-skin",
        MenuBackground::None => "settings-option-menu-background-none",
    }
}

/// The Fluent key of a menu sounds option.
pub(super) fn menu_sounds_key(sounds: MenuSounds) -> &'static str {
    match sounds {
        MenuSounds::Slam => "settings-option-menu-sounds-slam",
        MenuSounds::Skin => "settings-option-menu-sounds-skin",
        MenuSounds::Off => "settings-option-menu-sounds-off",
    }
}

/// The Fluent key of a hitsound delay option.
pub(super) fn delay_key(delay: HitsoundDelay) -> &'static str {
    match delay {
        HitsoundDelay::None => "settings-option-hitsound-delay-none",
        HitsoundDelay::Stable => "settings-option-hitsound-delay-stable",
    }
}

/// The Fluent key of an option of what the FPS counter shows (ADR-0138).
pub(super) fn fps_mode_key(mode: slam_play::FpsMode) -> &'static str {
    match mode {
        slam_play::FpsMode::Fps => "settings-option-fps-mode-fps",
        slam_play::FpsMode::Draw => "settings-option-fps-mode-draw",
        slam_play::FpsMode::Update => "settings-option-fps-mode-update",
        slam_play::FpsMode::Full => "settings-option-fps-mode-full",
    }
}

/// The Fluent key of an option of where the FPS counter shows.
pub(super) fn screens_key(screens: FpsScreens) -> &'static str {
    match screens {
        FpsScreens::Everywhere => "settings-option-fps-everywhere",
        FpsScreens::Gameplay => "settings-option-fps-gameplay",
        FpsScreens::Menus => "settings-option-fps-menus",
    }
}

/// The Fluent key of a window mode option.
pub(super) fn mode_key(mode: WindowMode) -> &'static str {
    match mode {
        WindowMode::Windowed => "settings-option-windowed",
        WindowMode::Borderless => "settings-option-borderless",
        WindowMode::Fullscreen => "settings-option-fullscreen",
    }
}

/// The Fluent key of a video driver option.
pub(super) fn video_driver_key(driver: VideoDriver) -> &'static str {
    match driver {
        VideoDriver::Auto => "settings-option-auto",
        VideoDriver::Wayland => "settings-option-wayland",
        VideoDriver::X11 => "settings-option-x11",
    }
}

/// The Fluent key of a renderer option.
pub(super) fn renderer_key(renderer: RendererChoice) -> &'static str {
    match renderer {
        RendererChoice::OpenGl => "settings-option-opengl",
        RendererChoice::D3d11 => "settings-option-direct3d11",
    }
}
