//! The lists of options that come from outside: devices, displays, skins, profiles and
//! layouts.

use super::*;

/// The settings screen's device dropdown over `devices`, `saved` being the chosen one
/// (ADR-0089). Lays its texts out: call it off the hot paths.
pub fn device_view(
    registry: &Arc<FontRegistry>,
    theme: Theme,
    localizer: &Localizer,
    devices: Vec<DeviceInfo>,
    saved: Option<&str>,
) -> DropdownView {
    let options = device_labels(localizer, &device_options(devices, saved));
    DropdownView::new(Arc::clone(registry), theme, &options)
}

/// The indices of the display, fullscreen size and windowed size rows (ADR-0072).
pub fn display_rows() -> [usize; 4] {
    let [display, fullscreen, windowed] = [Row::Display, Row::FullscreenSize, Row::WindowedSize]
        .map(|row| {
            Row::ALL
                .iter()
                .position(|r| *r == row)
                .expect("Row::ALL lists every row")
        });
    [
        display,
        fullscreen,
        windowed,
        crate::shell::otd::OtdRow::Display.index(),
    ]
}

/// The option texts of the displays: model and size, the connector for equal ones (ADR-0072).
pub fn display_texts(localizer: &Localizer, entries: Vec<(String, [i32; 4])>) -> Vec<String> {
    crate::displays::display_labels(&entries, |model, width, height, connector| {
        let mut args = FluentArgs::new();
        args.set("name", model.to_owned());
        args.set("width", width.to_string());
        args.set("height", height.to_string());
        match connector {
            Some(c) => {
                args.set("connector", c.to_owned());
                localizer.format("settings-option-display-connector", Some(&args))
            }
            None => localizer.format("settings-option-display", Some(&args)),
        }
        // A display may have no name of its own.
        .trim_start_matches([' ', '\u{b7}'])
        .to_owned()
    })
}

/// The draw thread's dropdowns of the display and resolution rows for `lists` (ADR-0072).
/// Allocates: the `slam-displays` thread.
pub fn display_views(
    registry: &Arc<FontRegistry>,
    theme: Theme,
    localizer: &Localizer,
    displays: &Displays,
    lists: &DisplayLists,
) -> DisplayViews {
    let size = |[w, h]: [u16; 2]| {
        let mut args = FluentArgs::new();
        args.set("width", w.to_string());
        args.set("height", h.to_string());
        localizer
            .format("settings-option-size", Some(&args))
            .into_owned()
    };
    let view = |options: &[String]| DropdownView::new(Arc::clone(registry), theme, options);
    let names = display_texts(
        localizer,
        displays
            .list
            .iter()
            .map(|d| (d.name.clone(), d.bounds))
            .collect(),
    );
    let default = localizer
        .format("settings-option-default", None)
        .into_owned();
    let mut tablet = names.clone();
    tablet.push(
        localizer
            .format("settings-tablet-all-displays", None)
            .into_owned(),
    );
    DisplayViews {
        generation: lists.generation,
        display: view(&names),
        tablet: view(&tablet),
        fullscreen: lists
            .displays
            .iter()
            .map(|sizes| {
                let options: Vec<String> = sizes
                    .fullscreen
                    .iter()
                    .map(|s| s.map_or_else(|| default.clone(), size))
                    .collect();
                view(&options)
            })
            .collect(),
        windowed: lists
            .displays
            .iter()
            .map(|sizes| {
                let options: Vec<String> = sizes.windowed.iter().map(|s| size(*s)).collect();
                view(&options)
            })
            .collect(),
    }
}

/// The texts of the skin row's searchable list besides the options (ADR-0210).
pub fn skin_picker_labels(localizer: &Localizer) -> slam_ui::widgets::PickerLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    slam_ui::widgets::PickerLabels {
        placeholder: text("settings-skin-search-placeholder"),
        counter: text("settings-skin-search-counter"),
        hints: [
            "settings-search-key-move",
            "settings-search-move",
            "settings-skin-search-key-select",
            "settings-skin-search-select",
            "settings-search-key-clear",
            "settings-skin-search-close",
        ]
        .iter()
        .map(|key| text(key))
        .collect(),
    }
}

/// The skin row's option labels for `skins`: the default skin, then the folders.
pub fn skin_options(localizer: &Localizer, skins: &[String]) -> Vec<String> {
    std::iter::once(
        localizer
            .format("settings-option-default-skin", None)
            .into_owned(),
    )
    .chain(skins.iter().cloned())
    .collect()
}

/// The profile row's option labels for `profiles`: none, then the profiles (ADR-0193).
pub fn profile_options(localizer: &Localizer, profiles: &[String]) -> Vec<String> {
    std::iter::once(
        localizer
            .format("settings-option-no-profile", None)
            .into_owned(),
    )
    .chain(profiles.iter().cloned())
    .collect()
}

/// The key of a built-in layout's name.
pub fn builtin_layout_key(builtin: Builtin) -> &'static str {
    match builtin {
        Builtin::Stable => "hud-layout-builtin-stable",
        Builtin::Skin => "hud-layout-builtin-skin",
    }
}

/// The layout row's option labels for the player's own layouts `own` (`(id, name)`): the
/// built-ins by their localised names, then `own` as given (ADR-0195).
pub fn layout_options(localizer: &Localizer, own: &[(String, String)]) -> Vec<String> {
    Builtin::ALL
        .iter()
        .map(|b| localizer.format(builtin_layout_key(*b), None).into_owned())
        .chain(own.iter().map(|(_, name)| name.clone()))
        .collect()
}

/// The results layout row's options: the built-ins, then the player's own (ADR-0301).
pub fn results_layout_options(localizer: &Localizer, own: &[(String, String)]) -> Vec<String> {
    slam_ui::results::choice::ResultsChoice::OFFERED
        .iter()
        .map(|c| {
            localizer
                .format(super::option_keys::results_layout_key(*c), None)
                .into_owned()
        })
        .chain(own.iter().map(|(_, name)| name.clone()))
        .collect()
}

/// An option of the output device row (#286).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DeviceOption {
    /// The id the stream opens; `None` follows the system default.
    pub(super) id: Option<String>,
    /// The backend's name for the device; empty for the default.
    pub(super) name: String,
    /// Whether the backend listed it: a saved device that is not connected stays offered,
    /// so that the file keeps it until the player picks another.
    pub(super) listed: bool,
}

/// The device row's options: the system default, the `listed` devices, and `saved` if the
/// backend did not list it.
pub(super) fn device_options(listed: Vec<DeviceInfo>, saved: Option<&str>) -> Vec<DeviceOption> {
    let mut options: Vec<DeviceOption> = std::iter::once(DeviceOption {
        id: None,
        name: String::new(),
        listed: true,
    })
    .chain(listed.into_iter().map(|device| DeviceOption {
        id: Some(device.id),
        name: device.name,
        listed: true,
    }))
    .collect();
    if let Some(saved) = saved
        && !options.iter().any(|o| o.id.as_deref() == Some(saved))
    {
        options.push(DeviceOption {
            id: Some(saved.to_owned()),
            name: saved.to_owned(),
            listed: false,
        });
    }
    options
}

/// The device row's option texts.
pub(super) fn device_labels(localizer: &Localizer, devices: &[DeviceOption]) -> Vec<String> {
    devices
        .iter()
        .map(|d| match &d.id {
            None => localizer
                .format("settings-option-default", None)
                .into_owned(),
            Some(_) if d.listed => d.name.clone(),
            Some(id) => {
                let mut args = FluentArgs::new();
                args.set("name", id.clone());
                localizer
                    .format("settings-option-unavailable-device", Some(&args))
                    .into_owned()
            }
        })
        .collect()
}

/// `presets` with `current` in its place if it is not one of them.
pub(super) fn with_current<T: PartialOrd + Copy>(presets: &[T], current: T) -> Vec<T> {
    let mut list = presets.to_vec();
    if !list.contains(&current) {
        let at = list.iter().position(|p| *p > current).unwrap_or(list.len());
        list.insert(at, current);
    }
    list
}

impl Rows {
    /// The rows with the output devices the backend lists, `saved` being the chosen one
    /// (#286, ADR-0089): the same options as the dropdown made for the list.
    pub fn set_devices(&mut self, devices: Vec<DeviceInfo>, saved: Option<&str>) {
        self.devices = device_options(devices, saved);
    }

    /// The device row's option count and the option `settings` choose.
    pub fn device_choice(&self, settings: &Settings) -> (usize, usize) {
        let selected = self
            .devices
            .iter()
            .position(|d| d.id == settings.audio.device)
            .unwrap_or(0);
        (self.devices.len(), selected)
    }

    /// The number of the display lists shown (ADR-0072).
    pub fn display_generation(&self) -> u64 {
        self.displays.generation
    }

    /// Exchanges the display lists with `displays`, for a new display list (ADR-0072).
    pub fn swap_displays(&mut self, displays: &mut Box<DisplayLists>) {
        std::mem::swap(&mut self.displays, displays);
    }

    /// The display shown for `settings` and its resolutions; `None` before the first list.
    /// Keeps the window's title bar height for fitting windowed sizes (ADR-0073).
    pub fn set_title_bar(&mut self, top: i32) {
        self.title_bar = top;
    }

    /// The refresh rate of the display the window is on, 0 when not known.
    pub(in crate::shell) fn refresh_hz(&self) -> f64 {
        self.refresh_hz
    }

    /// Takes the refresh rate of the display the window is on; whether it is a new one.
    pub(in crate::shell) fn set_refresh_hz(&mut self, hz: f64) -> bool {
        std::mem::replace(&mut self.refresh_hz, hz) != hz
    }

    pub(super) fn shown_display(
        &self,
        settings: &Settings,
    ) -> Option<(usize, &crate::displays::SizeLists)> {
        let shown = self.displays.shown(settings.window.display)?;
        Some((shown, &self.displays.displays[shown]))
    }

    /// Option `at` of a resolution row as text; `None` for the display's own size.
    pub(in crate::shell) fn size_text(
        &self,
        row: Row,
        at: usize,
        settings: &Settings,
    ) -> Option<String> {
        let (_, sizes) = self.shown_display(settings)?;
        let size = if row == Row::FullscreenSize {
            *sizes.fullscreen.get(at)?
        } else {
            sizes.windowed.get(at).copied()
        };
        size.map(|[width, height]| format!("{width} \u{d7} {height}"))
    }

    /// The option count and choice of the display and resolution rows for `settings`.
    pub(in crate::shell) fn display_choice(&self, row: Row, settings: &Settings) -> (usize, usize) {
        let window = &settings.window;
        let Some((shown, sizes)) = self.shown_display(settings) else {
            return (0, 0);
        };
        match row {
            Row::Display => (self.displays.displays.len(), shown),
            // A size no mode has shows as the default one, and stays saved until the player
            // picks another.
            Row::FullscreenSize => (
                sizes.fullscreen.len(),
                sizes
                    .fullscreen
                    .iter()
                    .position(|s| *s == window.fullscreen_size)
                    .unwrap_or(0),
            ),
            Row::WindowedSize => (
                sizes.windowed.len(),
                sizes
                    .windowed
                    .iter()
                    .position(|s| *s == window.windowed_size)
                    .unwrap_or(0),
            ),
            _ => (0, 0),
        }
    }

    /// The skin row's option count and the option `settings` choose. A saved skin that is
    /// no longer there shows as the default one, and stays saved until the player picks
    /// another.
    pub fn skin_choice(&self, settings: &Settings) -> (usize, usize) {
        let selected = settings
            .skin
            .name
            .as_ref()
            .and_then(|name| self.skins.iter().position(|n| n == name))
            .map_or(0, |i| i + 1);
        (self.skins.len() + 1, selected)
    }

    /// The profile row's option count and the option `settings` choose. A saved profile
    /// that is no longer there shows as none, and stays saved until the player picks
    /// another.
    pub fn profile_choice(&self, settings: &Settings) -> (usize, usize) {
        let selected = settings
            .skin
            .profile
            .as_ref()
            .and_then(|name| self.profiles.iter().position(|n| n == name))
            .map_or(0, |i| i + 1);
        (self.profiles.len() + 1, selected)
    }

    /// The layout row's option count and the option `settings` choose. An id that is not
    /// listed plays as the stable layout, so that is what shows.
    pub fn layout_choice(&self, settings: &Settings) -> (usize, usize) {
        let id = settings.hud.layout.as_str();
        let selected = Builtin::ALL
            .iter()
            .position(|b| b.id() == id)
            .or_else(|| {
                self.layouts
                    .iter()
                    .position(|(own, _)| own == id)
                    .map(|i| i + Builtin::ALL.len())
            })
            .unwrap_or(0);
        (Builtin::ALL.len() + self.layouts.len(), selected)
    }

    /// The results layout row's option count and the option `settings` choose. An id that
    /// is not listed shows as SLAM, as the results screen falls back to it (ADR-0301).
    pub fn results_layout_choice(&self, settings: &Settings) -> (usize, usize) {
        use slam_ui::results::choice::ResultsChoice;
        let builtins = ResultsChoice::OFFERED.len();
        let slam = ResultsChoice::OFFERED
            .iter()
            .position(|c| *c == ResultsChoice::Slam)
            .unwrap_or(0);
        let selected = match settings.results.is_own() {
            true => self
                .results_layouts
                .iter()
                .position(|(own, _)| *own == settings.results.layout)
                .map_or(slam, |i| i + builtins),
            false => ResultsChoice::OFFERED
                .iter()
                .position(|c| *c == settings.results.choice().shown())
                .unwrap_or(slam),
        };
        (builtins + self.results_layouts.len(), selected)
    }

    /// Takes a new list of the player's own results layouts (ADR-0301).
    pub fn set_results_layouts(&mut self, layouts: Vec<(String, String)>) {
        self.results_layouts = layouts;
    }

    /// The id of option `i` of the layout row.
    pub(super) fn layout_id(&self, i: usize) -> Option<String> {
        match Builtin::ALL.get(i) {
            Some(b) => Some(b.id().to_owned()),
            None => self
                .layouts
                .get(i - Builtin::ALL.len())
                .map(|(id, _)| id.clone()),
        }
    }

    /// The player's own layouts the layout row lists after the built-ins.
    pub fn layouts(&self) -> &[(String, String)] {
        &self.layouts
    }

    /// Takes a new list of the player's own layouts (ADR-0195).
    pub fn set_layouts(&mut self, layouts: Vec<(String, String)>) {
        self.layouts = layouts;
    }

    /// The profile names the profile row lists after "none".
    pub fn profiles(&self) -> &[String] {
        &self.profiles
    }

    /// Takes a new list of profile names (ADR-0193).
    pub fn set_profiles(&mut self, profiles: Vec<String>) {
        self.profiles = profiles;
    }

    /// The skin folder names the skin row lists after the default skin.
    pub fn skins(&self) -> &[String] {
        &self.skins
    }

    /// Exchanges the skin folder names with `skins`, for a new songs folder (ADR-0064).
    pub fn swap_skins(&mut self, skins: &mut Vec<String>) {
        std::mem::swap(&mut self.skins, skins);
    }
}
