//! The interface sounds (ADR-0120, ADR-0254): which events make one and what it is called
//! in a skin. SLAM's own are the files of `assets/sounds`, made by `tools/ui-sounds`.

use slam_audio::{Sample, SampleError};

/// Level of SLAM's own sounds: the one figure to turn when the set is too loud or too quiet.
const LEVEL: f32 = 0.6;

/// Interface events that make a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuSound {
    /// The pointer or the focus moves onto a button or row.
    Hover,
    /// A button is pressed.
    Click,
    /// A row, a tab or a list item is pressed.
    ClickSoft,
    /// A step deeper: a screen opens.
    Enter,
    /// A step back.
    Back,
    /// A switch turns on.
    ToggleOn,
    /// A switch turns off.
    ToggleOff,
    /// A slider or a volume moves by a step.
    SliderStep,
    /// A character is typed (lazer's `key-press`).
    Type,
    /// A character or a word is erased (lazer's `key-delete`).
    Erase,
    /// A panel slides in.
    Open,
    /// A panel slides out.
    Close,
    /// The mod select slides in.
    ModsOpen,
    /// The mod select slides out.
    ModsClose,
    /// The mod select's columns pop in.
    ModColumn,
    /// A beatmap is selected in the song select.
    SelectCard,
    /// A beatmap is started.
    Play,
    /// A hold to confirm goes on.
    HoldTick,
    /// A hold to confirm is complete.
    HoldDone,
    /// A notification appears.
    Notify,
    /// A warning appears.
    Warn,
    /// An error appears.
    Error,
    /// The results' score counts up.
    Tally,
    /// The results' rank appears.
    Rank,
    /// A list or a section opens.
    Expand,
    /// A list or a section closes.
    Collapse,
    /// Something is picked at random.
    Random,
    /// An item is taken to be dragged.
    Grab,
    /// A dragged item is put down.
    Drop,
    /// A screenshot is taken.
    Shutter,
    /// A press on something unavailable.
    Denied,
    /// The main menu's logo is pressed: its buttons come out.
    Logo,
    /// Play in the main menu.
    MenuPlay,
}

impl MenuSound {
    /// Every sound, in the order of the enum.
    pub const ALL: [MenuSound; 33] = [
        MenuSound::Hover,
        MenuSound::Click,
        MenuSound::ClickSoft,
        MenuSound::Enter,
        MenuSound::Back,
        MenuSound::ToggleOn,
        MenuSound::ToggleOff,
        MenuSound::SliderStep,
        MenuSound::Type,
        MenuSound::Erase,
        MenuSound::Open,
        MenuSound::Close,
        MenuSound::ModsOpen,
        MenuSound::ModsClose,
        MenuSound::ModColumn,
        MenuSound::SelectCard,
        MenuSound::Play,
        MenuSound::HoldTick,
        MenuSound::HoldDone,
        MenuSound::Notify,
        MenuSound::Warn,
        MenuSound::Error,
        MenuSound::Tally,
        MenuSound::Rank,
        MenuSound::Expand,
        MenuSound::Collapse,
        MenuSound::Random,
        MenuSound::Grab,
        MenuSound::Drop,
        MenuSound::Shutter,
        MenuSound::Denied,
        MenuSound::Logo,
        MenuSound::MenuPlay,
    ];

    /// Its place in [`MenuSound::ALL`].
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Its name in the settings file (ADR-0255): never changes.
    pub fn name(self) -> &'static str {
        match self {
            MenuSound::Hover => "hover",
            MenuSound::Click => "click",
            MenuSound::ClickSoft => "click-soft",
            MenuSound::Enter => "enter",
            MenuSound::Back => "back",
            MenuSound::ToggleOn => "toggle-on",
            MenuSound::ToggleOff => "toggle-off",
            MenuSound::SliderStep => "slider-step",
            MenuSound::Type => "type",
            MenuSound::Erase => "erase",
            MenuSound::Open => "open",
            MenuSound::Close => "close",
            MenuSound::ModsOpen => "mods-open",
            MenuSound::ModsClose => "mods-close",
            MenuSound::ModColumn => "mod-column",
            MenuSound::SelectCard => "select-card",
            MenuSound::Play => "play",
            MenuSound::HoldTick => "hold-tick",
            MenuSound::HoldDone => "hold-done",
            MenuSound::Notify => "notify",
            MenuSound::Warn => "warn",
            MenuSound::Error => "error",
            MenuSound::Tally => "tally",
            MenuSound::Rank => "rank",
            MenuSound::Expand => "expand",
            MenuSound::Collapse => "collapse",
            MenuSound::Random => "random",
            MenuSound::Grab => "grab",
            MenuSound::Drop => "drop",
            MenuSound::Shutter => "shutter",
            MenuSound::Denied => "denied",
            MenuSound::Logo => "logo",
            MenuSound::MenuPlay => "menu-play",
        }
    }

    /// The file of SLAM's own sound.
    fn file(self) -> &'static [u8] {
        macro_rules! sound {
            ($name:literal) => {
                include_bytes!(concat!("../../../assets/sounds/", $name, ".ogg")).as_slice()
            };
        }
        match self {
            MenuSound::Hover => sound!("hover"),
            MenuSound::Click => sound!("click"),
            MenuSound::ClickSoft => sound!("click-soft"),
            MenuSound::Enter => sound!("enter"),
            MenuSound::Back => sound!("back"),
            MenuSound::ToggleOn => sound!("toggle-on"),
            MenuSound::ToggleOff => sound!("toggle-off"),
            MenuSound::SliderStep => sound!("slider-step"),
            MenuSound::Type => sound!("type"),
            MenuSound::Erase => sound!("erase"),
            MenuSound::Open => sound!("open"),
            MenuSound::Close => sound!("close"),
            MenuSound::ModsOpen => sound!("mods-open"),
            MenuSound::ModsClose => sound!("mods-close"),
            MenuSound::ModColumn => sound!("mod-column"),
            MenuSound::SelectCard => sound!("select-card"),
            MenuSound::Play => sound!("play"),
            MenuSound::HoldTick => sound!("hold-tick"),
            MenuSound::HoldDone => sound!("hold-done"),
            MenuSound::Notify => sound!("notify"),
            MenuSound::Warn => sound!("warn"),
            MenuSound::Error => sound!("error"),
            MenuSound::Tally => sound!("tally"),
            MenuSound::Rank => sound!("rank"),
            MenuSound::Expand => sound!("expand"),
            MenuSound::Collapse => sound!("collapse"),
            MenuSound::Random => sound!("random"),
            MenuSound::Grab => sound!("grab"),
            MenuSound::Drop => sound!("drop"),
            MenuSound::Shutter => sound!("shutter"),
            MenuSound::Denied => sound!("denied"),
            MenuSound::Logo => sound!("logo"),
            MenuSound::MenuPlay => sound!("menu-play"),
        }
    }

    /// The sound called `name`.
    pub fn from_name(name: &str) -> Option<MenuSound> {
        MenuSound::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The skin sample names standing for it, in lookup order; none: always SLAM's own.
    pub fn skin_names(self) -> &'static [&'static str] {
        match self {
            MenuSound::Hover | MenuSound::SliderStep => &["click-short"],
            MenuSound::Click | MenuSound::ClickSoft => &["click-short-confirm", "menuclick"],
            MenuSound::Enter | MenuSound::Play | MenuSound::Logo | MenuSound::MenuPlay => {
                &["menuhit"]
            }
            MenuSound::Back => &["menuback"],
            MenuSound::ToggleOn => &["check-on"],
            MenuSound::ToggleOff => &["check-off"],
            MenuSound::Type => &["key-press-1"],
            MenuSound::Erase => &["key-delete"],
            MenuSound::Open
            | MenuSound::Close
            | MenuSound::HoldTick
            | MenuSound::HoldDone
            | MenuSound::Notify
            | MenuSound::Warn
            | MenuSound::Error
            | MenuSound::Rank
            | MenuSound::Collapse
            | MenuSound::Grab
            | MenuSound::Drop
            | MenuSound::Denied => &[],
            MenuSound::ModsOpen => &["mod-select-overlay-pop-in"],
            MenuSound::ModsClose => &["mod-select-overlay-pop-out"],
            MenuSound::ModColumn => &["mod-column-pop-in"],
            MenuSound::SelectCard => &["select-difficulty"],
            MenuSound::Tally => &["score-tick"],
            MenuSound::Expand => &["select-expand"],
            MenuSound::Random => &["select-random"],
            MenuSound::Shutter => &["shutter"],
        }
    }

    /// How specific an answer to an action it is: of several in one tick only the highest
    /// is heard (ADR-0254). `None`: it answers nothing and is heard along with the rest.
    pub const fn rank(self) -> Option<u8> {
        Some(match self {
            MenuSound::HoldDone => 9,
            MenuSound::Play | MenuSound::MenuPlay | MenuSound::Logo | MenuSound::Random => 8,
            MenuSound::Denied => 7,
            MenuSound::ToggleOn | MenuSound::ToggleOff => 6,
            MenuSound::ModsOpen
            | MenuSound::ModsClose
            | MenuSound::Enter
            | MenuSound::Back
            | MenuSound::Open
            | MenuSound::Close => 5,
            // Typing filters the list, which may move the selection too.
            MenuSound::Click | MenuSound::Type | MenuSound::Erase => 4,
            MenuSound::SelectCard
            | MenuSound::Expand
            | MenuSound::Collapse
            | MenuSound::Grab
            | MenuSound::Drop => 3,
            MenuSound::SliderStep => 2,
            MenuSound::ClickSoft => 1,
            MenuSound::Hover => 0,
            MenuSound::ModColumn
            | MenuSound::HoldTick
            | MenuSound::Notify
            | MenuSound::Warn
            | MenuSound::Error
            | MenuSound::Tally
            | MenuSound::Rank
            | MenuSound::Shutter => return None,
        })
    }

    /// The least time between two of it: moving along a list, dragging a slider.
    pub const fn repeat_ns(self) -> u64 {
        match self {
            MenuSound::Hover => 50_000_000,
            MenuSound::SliderStep | MenuSound::Tally => 30_000_000,
            MenuSound::Type | MenuSound::Erase => 20_000_000,
            // Every sound needs a moment to be heard: started again each tick, it is cut
            // off by the mixer before its attack ends and only silence is left.
            _ => 40_000_000,
        }
    }

    /// Playback rate of the voice: `at` in 0 ..= 1 is how far the slider or the hold is,
    /// `jitter` in 0 ..= 1 a random draw that keeps repeats from sounding mechanical.
    pub fn voice_rate(self, at: f32, jitter: f32) -> f64 {
        let at = at.clamp(0.0, 1.0);
        let spread = jitter.clamp(0.0, 1.0) * 2.0 - 1.0;
        f64::from(match self {
            MenuSound::SliderStep => 0.9 + 0.35 * at + 0.01 * spread,
            MenuSound::HoldTick => 0.9 + 0.5 * at,
            MenuSound::Hover | MenuSound::Type | MenuSound::Erase | MenuSound::Tally => {
                1.0 + 0.02 * spread
            }
            MenuSound::Click | MenuSound::ClickSoft | MenuSound::SelectCard => 1.0 + 0.01 * spread,
            _ => 1.0,
        })
    }
}

/// The startup intro's recordings at `rate` Hz, in stereo: its cuts and impact, and its voice
/// (ADR-0256, `tools/intro-sounds`). Both start with the intro. Decodes: call it off the hot
/// paths.
pub fn load_intro(voice: bool, rate: u32) -> [Result<Option<Sample>, SampleError>; 2] {
    let load = |bytes: &[u8]| Sample::load(bytes, Some("ogg"), rate, 2).map(Some);
    [
        load(include_bytes!("../../../assets/intro/effects.ogg")),
        if voice {
            load(include_bytes!("../../../assets/intro/voice.ogg"))
        } else {
            Ok(None)
        },
    ]
}

/// The goodbye at the exit at `rate` Hz, in stereo (ADR-0257). Decodes: call it off the hot
/// paths.
pub fn load_goodbye(rate: u32) -> Result<Sample, SampleError> {
    let bytes = include_bytes!("../../../assets/intro/goodbye.ogg");
    Sample::load(bytes, Some("ogg"), rate, 2)
}

/// SLAM's own sound for `sound` at `rate` Hz, in stereo. Decodes: call it off the hot paths.
pub fn load(sound: MenuSound, rate: u32) -> Result<Sample, SampleError> {
    let sample = Sample::load(sound.file(), Some("ogg"), rate, 2)?;
    let data = sample.data().iter().map(|v| v * LEVEL).collect();
    Sample::from_interleaved(data, rate, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn seconds(sound: MenuSound) -> f32 {
        load(sound, RATE).unwrap().frames() as f32 / RATE as f32
    }

    fn peak(sound: MenuSound) -> f32 {
        let sample = load(sound, RATE).unwrap();
        sample.data().iter().fold(0.0_f32, |p, v| p.max(v.abs()))
    }

    #[test]
    fn all_lists_the_sounds_in_order_with_names_of_their_own() {
        for (i, sound) in MenuSound::ALL.into_iter().enumerate() {
            assert_eq!(sound.index(), i);
            assert_eq!(MenuSound::from_name(sound.name()), Some(sound));
        }
        assert_eq!(MenuSound::from_name("harp"), None);
    }

    #[test]
    fn every_sound_loads_at_any_rate_starts_at_once_and_ends_in_silence() {
        for rate in [44_100, 48_000] {
            for sound in MenuSound::ALL {
                let sample = load(sound, rate).unwrap();
                let data = sample.data();
                let top = data.iter().fold(0.0_f32, |p, v| p.max(v.abs()));
                assert!((0.05..=0.6).contains(&top), "{sound:?} {top}");
                // Under way within 40 ms of the press, the whooshes that swell too.
                let early = &data[..rate as usize * 40 / 1_000 * 2];
                assert!(early.iter().any(|v| v.abs() > 0.08 * top), "{sound:?}");
                let end = &data[data.len() - 8..];
                assert!(end.iter().all(|v| v.abs() < 0.02 * top), "{sound:?}");
            }
        }
    }

    #[test]
    fn frequent_sounds_are_short_and_quieter_than_a_press() {
        for sound in [MenuSound::Hover, MenuSound::SliderStep, MenuSound::Tally] {
            assert!(seconds(sound) <= 0.1, "{sound:?}");
            assert!(peak(sound) < peak(MenuSound::ClickSoft), "{sound:?}");
        }
        assert!(peak(MenuSound::Close) < peak(MenuSound::Open));
    }

    #[test]
    fn the_pitch_follows_the_slider_and_the_hold() {
        for sound in [MenuSound::SliderStep, MenuSound::HoldTick] {
            assert!(sound.voice_rate(1.0, 0.5) > sound.voice_rate(0.0, 0.5));
        }
        assert_eq!(MenuSound::Enter.voice_rate(1.0, 1.0), 1.0);
        let spread = MenuSound::Click.voice_rate(0.0, 1.0) - MenuSound::Click.voice_rate(0.0, 0.0);
        assert!(spread > 0.0 && spread < 0.03);
    }
}
