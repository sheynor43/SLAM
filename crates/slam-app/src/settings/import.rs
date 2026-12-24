//! Bringing over the settings of osu!stable or osu!lazer (#400).
//!
//! Never comes over: the audio offset (`Offset`, `AudioOffset`), which was tuned to the other
//! game's sound latency; and lazer's keys, skin and slider snaking, which it keeps in
//! `client.realm`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use slam_osu::replay::Actions;
use slam_play::input::{Binding, Bindings, Input};

use super::dirs::{Os, absolute_env};
use super::keys::{key_from_name, key_name};
use super::model::{Combo, InputSettings, KeySlot, Settings};
use super::stable::{self, Fs, RealFs};

/// The game settings come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Stable,
    Lazer,
}

/// Folders found: `None` when the game is not there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The stable installation.
    pub stable: Option<PathBuf>,
    /// Lazer's own data folder; its `storage.ini` may point further, which [`read`] follows.
    pub lazer: Option<PathBuf>,
}

/// Looks for both games. A stable installation holding the `songs` folder wins over the
/// usual places.
pub fn find(
    env: &dyn Fn(&str) -> Option<OsString>,
    fs: &dyn Fs,
    os: Os,
    songs: Option<&Path>,
) -> Found {
    let stable = songs
        .and_then(Path::parent)
        .filter(|folder| stable::is_install(folder, fs))
        .map(Path::to_path_buf)
        .or_else(|| {
            stable::candidates(env, fs, os)
                .into_iter()
                .find(|folder| stable::is_install(folder, fs))
        });
    let data = match os {
        Os::Windows => absolute_env(env, "APPDATA"),
        Os::Unix => absolute_env(env, "XDG_DATA_HOME")
            .or_else(|| absolute_env(env, "HOME").map(|h| h.join(".local").join("share"))),
    };
    let lazer = data
        .map(|data| data.join("osu"))
        .filter(|folder| fs.is_file(&lazer_storage(folder, fs).join("game.ini")));
    Found { stable, lazer }
}

/// [`find`] on the real environment and file system.
pub fn detect(songs: Option<&Path>) -> Found {
    find(
        &|name| std::env::var_os(name),
        &RealFs,
        Os::current(),
        songs,
    )
}

/// The name of the OS user, which names their stable configuration.
pub fn user_name(env: &dyn Fn(&str) -> Option<OsString>) -> Option<String> {
    ["USER", "USERNAME"]
        .into_iter()
        .find_map(|name| env(name)?.into_string().ok().filter(|v| !v.is_empty()))
}

/// Where lazer keeps `game.ini`: the folder its `storage.ini` names, if that holds one.
fn lazer_storage(folder: &Path, fs: &dyn Fs) -> PathBuf {
    Ini::read(&folder.join("storage.ini"), fs)
        .and_then(|ini| ini.text("FullPath").map(PathBuf::from))
        .filter(|custom| !custom.as_os_str().is_empty() && fs.is_file(&custom.join("game.ini")))
        .unwrap_or_else(|| folder.to_path_buf())
}

/// A file of `Key = Value` lines; keys ignore case.
#[derive(Default)]
struct Ini(HashMap<String, String>);

impl Ini {
    fn read(path: &Path, fs: &dyn Fs) -> Option<Ini> {
        let text = fs.read_to_string(path)?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        Some(Ini(text
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect()))
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.0.get(&key.to_ascii_lowercase()).map(String::as_str)
    }

    /// A finite number.
    fn number(&self, key: &str) -> Option<f64> {
        self.text(key)?.parse().ok().filter(|v: &f64| v.is_finite())
    }

    /// A number scaled down by `full` and clamped to 0..=1.
    fn share(&self, key: &str, full: f64) -> Option<f64> {
        self.number(key).map(|v| (v / full).clamp(0.0, 1.0))
    }

    fn flag(&self, key: &str) -> Option<bool> {
        let v = self.text(key)?;
        if v == "1" || v.eq_ignore_ascii_case("true") {
            Some(true)
        } else if v == "0" || v.eq_ignore_ascii_case("false") {
            Some(false)
        } else {
            None
        }
    }
}

/// One thing that can come over; order is the order shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Volume,
    Keys,
    MouseButtons,
    Sensitivity,
    Dim,
    CursorSize,
    Skin,
    BeatmapSkins,
    Snaking,
    HitLighting,
    KeyOverlay,
}

impl Item {
    pub const ALL: [Item; 11] = [
        Item::Volume,
        Item::Keys,
        Item::MouseButtons,
        Item::Sensitivity,
        Item::Dim,
        Item::CursorSize,
        Item::Skin,
        Item::BeatmapSkins,
        Item::Snaking,
        Item::HitLighting,
        Item::KeyOverlay,
    ];
}

/// The actions stable's configuration names keys for.
const KEY_SETTINGS: [(&str, Actions); 3] = [
    ("keyOsuLeft", Actions::LEFT),
    ("keyOsuRight", Actions::RIGHT),
    ("keyOsuSmoke", Actions::SMOKE),
];

/// What a game's settings would change, already checked and clamped to SLAM's ranges.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Import {
    pub master_volume: Option<f64>,
    pub music_volume: Option<f64>,
    pub hitsound_volume: Option<f64>,
    pub effects_volume: Option<f64>,
    /// Keys of left, right and smoke. `Some(None)`: the game has no key for the action.
    pub keys: [Option<Option<u16>>; 3],
    pub mouse_buttons: Option<bool>,
    pub sensitivity: Option<f64>,
    pub dim: Option<f64>,
    pub cursor_size: Option<f64>,
    pub auto_cursor_size: Option<bool>,
    /// `Some(None)`: the default skin.
    pub skin: Option<Option<String>>,
    pub beatmap_skins: Option<bool>,
    pub beatmap_colours: Option<bool>,
    pub beatmap_hitsounds: Option<bool>,
    pub snaking_in: Option<bool>,
    pub snaking_out: Option<bool>,
    pub hit_lighting: Option<bool>,
    pub key_overlay: Option<bool>,
}

/// Reads the settings of the game in `folder`, as [`find`] returns it. `user` picks among
/// several stable configurations. `None`: the settings file cannot be read.
pub fn read(source: Source, folder: &Path, fs: &dyn Fs, user: Option<&str>) -> Option<Import> {
    match source {
        Source::Stable => read_stable(folder, fs, user),
        Source::Lazer => read_lazer(folder, fs),
    }
}

fn read_stable(folder: &Path, fs: &dyn Fs, user: Option<&str>) -> Option<Import> {
    let configs = stable::user_configs(folder, fs);
    let own = user.and_then(|user| {
        let name = format!("osu!.{user}.cfg");
        configs.iter().find(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&name))
        })
    });
    let ini = Ini::read(own.or_else(|| configs.first())?, fs)?;
    Some(Import {
        master_volume: ini.share("VolumeUniversal", 100.0),
        music_volume: ini.share("VolumeMusic", 100.0),
        hitsound_volume: ini.share("VolumeEffect", 100.0),
        effects_volume: ini.share("VolumeEffect", 100.0),
        // F11 and the like are SLAM's own.
        keys: KEY_SETTINGS.map(|(setting, action)| {
            stable_key(ini.text(setting)?).filter(|key| {
                key.is_none_or(|code| {
                    let combo = Combo::plain(Input::Key(code));
                    Settings::key_allowed(KeySlot::Play(action, 0), combo)
                })
            })
        }),
        mouse_buttons: ini.flag("MouseDisableButtons").map(|off| !off),
        sensitivity: ini
            .number("MouseSpeed")
            .map(InputSettings::clean_sensitivity),
        dim: ini.share("DimLevel", 100.0),
        cursor_size: ini.number("CursorSize").map(clean_cursor_size),
        auto_cursor_size: ini.flag("AutomaticCursorSizing"),
        skin: ini.text("Skin").and_then(|name| skin(folder, name, fs)),
        beatmap_skins: ini.flag("IgnoreBeatmapSkins").map(|ignore| !ignore),
        beatmap_colours: None,
        beatmap_hitsounds: ini.flag("IgnoreBeatmapSamples").map(|ignore| !ignore),
        snaking_in: ini.flag("SnakingSliders"),
        snaking_out: ini.flag("SnakingSliders"),
        hit_lighting: ini.flag("HitLighting"),
        key_overlay: ini.flag("KeyOverlay"),
    })
}

fn read_lazer(folder: &Path, fs: &dyn Fs) -> Option<Import> {
    let storage = lazer_storage(folder, fs);
    let game = Ini::read(&storage.join("game.ini"), fs)?;
    // The framework's file stays behind when the player moves the data folder.
    let framework = Ini::read(&folder.join("framework.ini"), fs)
        .or_else(|| Ini::read(&storage.join("framework.ini"), fs))
        .unwrap_or_default();
    Some(Import {
        master_volume: framework.share("VolumeUniversal", 1.0),
        music_volume: framework.share("VolumeMusic", 1.0),
        effects_volume: framework.share("VolumeEffect", 1.0),
        // Lazer plays hitsounds at the effects' volume; some versions have their own.
        hitsound_volume: game
            .share("HitsoundVolume", 1.0)
            .or_else(|| framework.share("VolumeEffect", 1.0)),
        sensitivity: framework
            .number("CursorSensitivity")
            .map(InputSettings::clean_sensitivity),
        mouse_buttons: game.flag("MouseDisableButtons").map(|off| !off),
        dim: game.share("DimLevel", 1.0),
        cursor_size: game.number("GameplayCursorSize").map(clean_cursor_size),
        auto_cursor_size: game.flag("AutoCursorSize"),
        beatmap_skins: game.flag("BeatmapSkins"),
        beatmap_colours: game.flag("BeatmapColours"),
        beatmap_hitsounds: game.flag("BeatmapHitsounds"),
        hit_lighting: game.flag("HitLighting"),
        key_overlay: game.flag("KeyOverlay"),
        ..Import::default()
    })
}

/// The range and step of `gameplay.cursor_size` in the settings file.
fn clean_cursor_size(size: f64) -> f64 {
    (size.clamp(0.1, 2.0) * 100.0).round() / 100.0
}

/// The skin called `name`, `None` if its folder is not there.
fn skin(folder: &Path, name: &str, fs: &dyn Fs) -> Option<Option<String>> {
    if name.is_empty() || name.eq_ignore_ascii_case("Default") {
        return Some(None);
    }
    // A folder name, not a path out of `Skins`.
    if name == "." || name == ".." || name.contains(['/', '\\']) {
        return None;
    }
    fs.is_dir(&folder.join("Skins").join(name))
        .then(|| Some(name.to_string()))
}

/// The key of an XNA `Keys` name: `Some(None)` for `None`, `None` for an unknown name.
fn stable_key(name: &str) -> Option<Option<u16>> {
    const NAMED: &[(&str, &str)] = &[
        ("LeftShift", "LShift"),
        ("RightShift", "RShift"),
        ("LeftControl", "LCtrl"),
        ("RightControl", "RCtrl"),
        ("LeftAlt", "LAlt"),
        ("RightAlt", "RAlt"),
        ("Back", "Backspace"),
        ("OemComma", ","),
        ("OemPeriod", "."),
        ("OemMinus", "-"),
        ("OemPlus", "="),
        ("OemOpenBrackets", "["),
        ("OemCloseBrackets", "]"),
        ("OemPipe", "\\"),
        ("OemSemicolon", ";"),
        ("OemQuotes", "'"),
        ("OemTilde", "`"),
        ("OemQuestion", "/"),
    ];
    // Keys SLAM's settings file has no names for.
    const SCANCODES: &[(&str, u16)] = &[
        ("Insert", 73),
        ("Home", 74),
        ("PageUp", 75),
        ("Delete", 76),
        ("End", 77),
        ("PageDown", 78),
    ];
    if name.eq_ignore_ascii_case("None") {
        return Some(None);
    }
    if let Some(&(_, ours)) = NAMED.iter().find(|(xna, _)| xna.eq_ignore_ascii_case(name)) {
        return key_from_name(ours).map(Some);
    }
    if let Some(&(_, code)) = SCANCODES
        .iter()
        .find(|(xna, _)| xna.eq_ignore_ascii_case(name))
    {
        return Some(Some(code));
    }
    let lower = name.to_ascii_lowercase();
    if let Some(digit) = lower.strip_prefix("numpad") {
        // SDL's keypad: 1 to 9 from 89, then 0.
        return match digit.parse::<u16>().ok().filter(|_| digit.len() == 1)? {
            0 => Some(Some(98)),
            n => Some(Some(88 + n)),
        };
    }
    // Digits are `D0` to `D9` in XNA; a bare digit or SLAM's own names are not its.
    if let Some(digit) = lower.strip_prefix('d')
        && digit.len() == 1
        && digit.bytes().all(|b| b.is_ascii_digit())
    {
        return key_from_name(digit).map(Some);
    }
    let letter = lower.len() == 1 && lower.bytes().all(|b| b.is_ascii_lowercase());
    let function = lower.len() > 1 && lower.starts_with('f');
    let same = [
        "space", "enter", "tab", "escape", "capslock", "left", "right", "up", "down",
    ];
    if letter || function || same.contains(&lower.as_str()) {
        key_from_name(&lower).map(Some)
    } else {
        None
    }
}

impl Import {
    /// Whether there is anything to bring over for `item`.
    pub fn has(&self, item: Item) -> bool {
        match item {
            Item::Volume => [
                self.master_volume,
                self.music_volume,
                self.hitsound_volume,
                self.effects_volume,
            ]
            .iter()
            .any(Option::is_some),
            Item::Keys => self.keys.iter().any(Option::is_some),
            Item::MouseButtons => self.mouse_buttons.is_some(),
            Item::Sensitivity => self.sensitivity.is_some(),
            Item::Dim => self.dim.is_some(),
            Item::CursorSize => self.cursor_size.is_some() || self.auto_cursor_size.is_some(),
            Item::Skin => self.skin.is_some(),
            Item::BeatmapSkins => {
                self.beatmap_skins.is_some()
                    || self.beatmap_colours.is_some()
                    || self.beatmap_hitsounds.is_some()
            }
            Item::Snaking => self.snaking_in.is_some() || self.snaking_out.is_some(),
            Item::HitLighting => self.hit_lighting.is_some(),
            Item::KeyOverlay => self.key_overlay.is_some(),
        }
    }

    /// The value to show, not localized; `None` for switches and missing items.
    pub fn text(&self, item: Item) -> Option<String> {
        if !self.has(item) {
            return None;
        }
        let percent = |v: f64| format!("{:.0}%", v * 100.0);
        let times = |v: f64| format!("{v:.2}×");
        match item {
            // Master, music, effects.
            Item::Volume => Some(
                [
                    self.master_volume,
                    self.music_volume,
                    self.hitsound_volume.or(self.effects_volume),
                ]
                .map(|v| v.map_or_else(|| "—".to_string(), |v| format!("{:.0}", v * 100.0)))
                .join(" / ")
                    + "%",
            ),
            Item::Keys => {
                let name = |key: Option<Option<u16>>| {
                    key.flatten().map_or_else(|| "—".to_string(), key_name)
                };
                let [left, right, smoke] = self.keys;
                Some(if left.is_none() && right.is_none() {
                    name(smoke)
                } else {
                    format!("{} · {}", name(left), name(right))
                })
            }
            Item::Sensitivity => self.sensitivity.map(times),
            Item::Dim => self.dim.map(percent),
            Item::CursorSize => self.cursor_size.map(times),
            Item::Skin => self
                .skin
                .as_ref()
                .map(|name| name.as_deref().unwrap_or("Default").to_string()),
            Item::MouseButtons
            | Item::BeatmapSkins
            | Item::Snaking
            | Item::HitLighting
            | Item::KeyOverlay => None,
        }
    }

    /// Puts every value there is into `settings`.
    pub fn apply(&self, settings: &mut Settings) {
        fn set<T: Copy>(to: &mut T, value: Option<T>) {
            if let Some(value) = value {
                *to = value;
            }
        }
        let audio = &mut settings.audio;
        set(&mut audio.master_volume, self.master_volume);
        set(&mut audio.music_volume, self.music_volume);
        set(&mut audio.hitsound_volume, self.hitsound_volume);
        set(&mut audio.effects_volume, self.effects_volume);
        set(&mut settings.input.sensitivity, self.sensitivity);
        let gameplay = &mut settings.gameplay;
        set(&mut gameplay.mouse_buttons, self.mouse_buttons);
        set(&mut gameplay.dim, self.dim);
        set(&mut gameplay.cursor_size, self.cursor_size);
        set(&mut gameplay.auto_cursor_size, self.auto_cursor_size);
        set(&mut gameplay.beatmap_skins, self.beatmap_skins);
        set(&mut gameplay.beatmap_colours, self.beatmap_colours);
        set(&mut gameplay.beatmap_hitsounds, self.beatmap_hitsounds);
        set(&mut gameplay.snaking_in, self.snaking_in);
        set(&mut gameplay.snaking_out, self.snaking_out);
        set(&mut gameplay.hit_lighting, self.hit_lighting);
        set(&mut gameplay.key_overlay, self.key_overlay);
        if let Some(skin) = &self.skin {
            settings.skin.name.clone_from(skin);
        }
        self.apply_keys(&mut settings.input);
        // One input does one thing: a hotkey on a key that came over goes, as when the player
        // binds it.
        for code in self.keys.iter().flatten().flatten() {
            let combo = Combo::plain(Input::Key(*code));
            for slot in KeySlot::HOTKEYS {
                if settings.key(slot) == Some(combo) {
                    settings.clear_key(slot);
                }
            }
        }
    }

    /// The imported keys replace the keyboard bindings of their actions and take their inputs
    /// from any other binding; they go first, as the settings screen's first slot.
    fn apply_keys(&self, input: &mut InputSettings) {
        let mut list: Vec<Binding> = Vec::new();
        for (key, (_, action)) in self.keys.iter().zip(KEY_SETTINGS) {
            if let Some(Some(code)) = *key {
                let new = Input::Key(code);
                list.retain(|b| b.input != new);
                list.push(Binding { input: new, action });
            }
        }
        let new = list.len();
        for binding in input.bindings.as_slice() {
            let replaced = matches!(binding.input, Input::Key(_))
                && self
                    .keys
                    .iter()
                    .zip(KEY_SETTINGS)
                    .any(|(key, (_, action))| key.is_some() && action == binding.action);
            if !replaced && !list[..new].iter().any(|b| b.input == binding.input) {
                list.push(*binding);
            }
        }
        input.bindings = Bindings::new(&list);
    }
}

#[cfg(test)]
mod tests;
