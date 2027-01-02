//! The steps and what can be pressed on them, and the setting behind each.

use super::*;

pub(in crate::shell) const DOCUMENTS_STEP: usize = 1;

pub(in crate::shell::welcome) const IMPORT_STEP: usize = 2;

pub(in crate::shell::welcome) const SCREEN_STEP: usize = 3;

pub(in crate::shell::welcome) const OWN_STEP: usize = 4;

pub(in crate::shell::welcome) const GAME_STEP: usize = 5;

pub(in crate::shell::welcome) const LOOK_STEP: usize = 6;

pub(in crate::shell::welcome) const GUIDE_STEP: usize = 7;

pub(in crate::shell::welcome) const FOLDER: Id = 1;

pub(in crate::shell::welcome) const STABLE: Id = 2;

pub(in crate::shell::welcome) const LAZER: Id = 3;

pub(in crate::shell::welcome) const NOTHING: Id = 4;

pub(in crate::shell::welcome) const LEFT_KEY: Id = 5;

pub(in crate::shell::welcome) const RIGHT_KEY: Id = 6;

pub(in crate::shell::welcome) const SKIN: Id = 7;

pub(super) const SCALE: Id = 10;

pub(super) const MASTER: Id = 11;

pub(super) const MUSIC: Id = 12;

pub(super) const HITSOUNDS: Id = 13;

pub(super) const MOUSE: Id = 20;

pub(super) const HINTS: Id = 21;

pub(super) const PRACTICE: Id = 22;

pub(super) const DRAW: Id = 14;

pub(super) const MENU_DRAW: Id = 15;

pub(super) const HUD_SIZE: Id = 16;

pub(super) const CURSOR_SIZE: Id = 17;

pub(super) const DIM: Id = 18;

pub(super) const SENSITIVITY: Id = 19;

pub(super) const PRECISE: Id = 23;

pub(super) const SKINS: Id = 24;

pub(super) const COLOURS: Id = 25;

pub(super) const LIGHTING: Id = 26;

pub(super) const SOUNDS: Id = 27;

pub(super) const HIT_ANIMATIONS: Id = 28;

pub(super) const TRAIL: Id = 29;

pub(super) const SCREEN_MODE: Id = 60;

pub(super) const DISPLAY: Id = 61;

pub(in crate::shell::welcome) const FULLSCREEN_SIZE: Id = 62;

pub(super) const WINDOWED_SIZE: Id = 63;

pub(super) const DRIVER: Id = 64;

pub(super) const RENDERER: Id = 65;

pub(in crate::shell::welcome) const DEVICE: Id = 66;

pub(super) const MINIMISE: Id = 67;

pub(in crate::shell::welcome) const UI_SLAM: Id = 70;

pub(in crate::shell::welcome) const UI_STABLE: Id = 75;

pub(super) const MENU_STYLE: Id = 71;

pub(super) const PAUSE_STYLE: Id = 72;

pub(super) const RESULTS_STYLE: Id = 73;

pub(in crate::shell::welcome) const DOCUMENT: Id = 74;

pub(in crate::shell::welcome) const STANDARD: Id = 31;

pub(in crate::shell::welcome) const PERFORMANCE: Id = 32;

pub(in crate::shell::welcome) const USUAL: Id = 33;

pub(in crate::shell::welcome) const SPORT: Id = 34;

/// The first colour scheme; the others follow it.
pub(in crate::shell::welcome) const SCHEME: Id = 40;

/// Of what cannot be chosen.
pub(super) const SOON: Id = 30;

/// The first language; the others follow it, up to the last id.
pub(in crate::shell::welcome) const LANGUAGE: Id = 100;

pub(in crate::shell::welcome) fn slider_row(id: Id) -> Option<Row> {
    Some(match id {
        SCALE => Row::MenuScale,
        MASTER => Row::MasterVolume,
        MUSIC => Row::MusicVolume,
        HITSOUNDS => Row::HitsoundVolume,
        HUD_SIZE => Row::GameScale,
        CURSOR_SIZE => Row::CursorSize,
        DIM => Row::Dim,
        SENSITIVITY => Row::Sensitivity,
        _ => return None,
    })
}

/// The list that `id` steps through.
pub(in crate::shell::welcome) fn list_row(id: Id) -> Option<Row> {
    Some(match id {
        SCREEN_MODE => Row::ScreenMode,
        DISPLAY => Row::Display,
        FULLSCREEN_SIZE => Row::FullscreenSize,
        WINDOWED_SIZE => Row::WindowedSize,
        DRIVER => Row::VideoDriver,
        RENDERER => Row::Renderer,
        DEVICE => Row::Device,
        MENU_STYLE => Row::MenuStyle,
        PAUSE_STYLE => Row::PauseMenuStyle,
        RESULTS_STYLE => Row::ResultsLayout,
        _ => return None,
    })
}

pub(in crate::shell::welcome) fn toggle_row(id: Id) -> Option<Row> {
    Some(match id {
        MOUSE => Row::MouseButtons,
        HINTS => Row::ShowHotkeyHints,
        PRACTICE => Row::Practice,
        PRECISE => Row::HighPrecisionMouse,
        SKINS => Row::BeatmapSkins,
        COLOURS => Row::BeatmapColours,
        LIGHTING => Row::HitLighting,
        HIT_ANIMATIONS => Row::HitAnimations,
        TRAIL => Row::CursorTrail,
        SOUNDS => Row::BeatmapHitsounds,
        MINIMISE => Row::MinimiseOnFocusLoss,
        _ => return None,
    })
}

pub(in crate::shell::welcome) fn key_slot(id: Id) -> Option<KeySlot> {
    match id {
        LEFT_KEY => Some(KeySlot::Play(Actions::LEFT, 0)),
        RIGHT_KEY => Some(KeySlot::Play(Actions::RIGHT, 0)),
        _ => None,
    }
}

pub(in crate::shell::welcome) fn scheme_of(id: Id) -> Option<ColourScheme> {
    let index = usize::from(id.checked_sub(SCHEME)?);
    ColourScheme::ALL.get(index).copied()
}
