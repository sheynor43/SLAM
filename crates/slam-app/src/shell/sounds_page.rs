//! The "Sounds" page of the settings (ADR-0255): a header per interface sound and one set
//! of rows that edits the open one. They stand in [`SOUNDS_SECTION`], after the tablet
//! page's rows; the rows about every sound at once are in [`Row::ALL`].

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::settings_screen::icons::Icon;
use slam_ui::settings_screen::{
    RowKind, RowLabels, RowSpec, RowValue, SOUNDS_SECTION, SettingsAction, SettingsScreen,
};
use slam_ui::widgets::ButtonIcon;

use super::otd::OtdRow;
use super::ui_sounds::SoundStatus;
use super::{PlayHost, ShellState};
use crate::menu_sounds::MenuSound;
use crate::settings::{Audio, MenuSounds, SoundSettings, SoundSource};

/// The first row's index on the screen.
pub const FIRST: usize = super::rows::Row::ALL.len() + OtdRow::ALL.len();
const SOUNDS: usize = MenuSound::ALL.len();
const EDITORS: usize = 7;
/// Rows of the page's own.
pub const COUNT: usize = SOUNDS + EDITORS;

/// The cards of the page and their sounds, as shown.
const CARDS: [(&str, &[MenuSound]); 5] = {
    use MenuSound::*;
    [
        (
            "settings-group-sounds-presses",
            &[Hover, Click, ClickSoft, Logo, MenuPlay, Enter, Back, Denied],
        ),
        (
            "settings-group-sounds-input",
            &[
                ToggleOn, ToggleOff, SliderStep, Type, Erase, HoldTick, HoldDone,
            ],
        ),
        (
            "settings-group-sounds-panels",
            &[Open, Close, Expand, Collapse, Grab, Drop],
        ),
        (
            "settings-group-sounds-songs",
            &[SelectCard, Random, Play, ModsOpen, ModsClose, ModColumn],
        ),
        (
            "settings-group-sounds-messages",
            &[Notify, Warn, Error, Shutter, Tally, Rank],
        ),
    ]
};

/// One row of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundRow {
    /// The sound's header: its switch, play button and summary.
    Sound(MenuSound),
    // The rows of the open sound.
    Source,
    /// The chosen file and its length.
    FileName,
    PickFile,
    Volume,
    Pitch,
    Length,
    Reset,
}

const EDITOR_ROWS: [SoundRow; EDITORS] = [
    SoundRow::Source,
    SoundRow::FileName,
    SoundRow::PickFile,
    SoundRow::Volume,
    SoundRow::Pitch,
    SoundRow::Length,
    SoundRow::Reset,
];

impl SoundRow {
    /// Every row in screen order.
    pub fn all() -> impl Iterator<Item = SoundRow> {
        CARDS
            .iter()
            .flat_map(|(_, sounds)| sounds.iter().map(|s| SoundRow::Sound(*s)))
            .chain(EDITOR_ROWS)
    }

    /// The row at screen index `index`, if it is one of this page's.
    pub fn at(index: usize) -> Option<SoundRow> {
        SoundRow::all().nth(index.checked_sub(FIRST)?)
    }

    /// This row's screen index.
    pub fn index(self) -> usize {
        FIRST + SoundRow::all().position(|r| r == self).unwrap_or(COUNT - 1)
    }

    /// The key of the name of the card the row is in.
    pub fn group(self) -> &'static str {
        match self {
            SoundRow::Sound(sound) => CARDS
                .iter()
                .find(|(_, sounds)| sounds.contains(&sound))
                .map_or(CARDS[0].0, |(key, _)| key),
            // The rows show under the open sound; a group of their own for the screen.
            _ => "settings-group-sounds-edit",
        }
    }

    fn kind(self) -> RowKind {
        let slider = |min: f64, max: f64, step: f64, value: f64| RowKind::Slider {
            min,
            max,
            step,
            value,
        };
        match self {
            SoundRow::Sound(_) => RowKind::Sound { on: true },
            SoundRow::Source => RowKind::Segmented {
                options: SoundSource::ALL.len(),
                selected: 0,
            },
            SoundRow::FileName => RowKind::Note,
            SoundRow::PickFile => RowKind::Button,
            SoundRow::Volume => slider(0.0, 200.0, 5.0, 100.0),
            SoundRow::Pitch => slider(-12.0, 12.0, 1.0, 0.0),
            SoundRow::Length => slider(25.0, 100.0, 5.0, 100.0),
            SoundRow::Reset => RowKind::Hold,
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            SoundRow::Sound(sound) => sound_key(sound),
            SoundRow::Source => "settings-sounds-source",
            SoundRow::FileName => "settings-sounds-no-file",
            SoundRow::PickFile => "settings-sounds-pick-file",
            SoundRow::Volume => "settings-sounds-volume",
            SoundRow::Pitch => "settings-sounds-pitch",
            SoundRow::Length => "settings-sounds-length",
            SoundRow::Reset => "settings-sounds-reset",
        }
    }
}

fn sound_key(sound: MenuSound) -> &'static str {
    match sound {
        MenuSound::Hover => "settings-sound-hover",
        MenuSound::Click => "settings-sound-click",
        MenuSound::ClickSoft => "settings-sound-click-soft",
        MenuSound::Enter => "settings-sound-enter",
        MenuSound::Back => "settings-sound-back",
        MenuSound::ToggleOn => "settings-sound-toggle-on",
        MenuSound::ToggleOff => "settings-sound-toggle-off",
        MenuSound::SliderStep => "settings-sound-slider-step",
        MenuSound::Type => "settings-sound-type",
        MenuSound::Erase => "settings-sound-erase",
        MenuSound::Open => "settings-sound-open",
        MenuSound::Close => "settings-sound-close",
        MenuSound::ModsOpen => "settings-sound-mods-open",
        MenuSound::ModsClose => "settings-sound-mods-close",
        MenuSound::ModColumn => "settings-sound-mod-column",
        MenuSound::SelectCard => "settings-sound-select-card",
        MenuSound::Play => "settings-sound-play",
        MenuSound::HoldTick => "settings-sound-hold-tick",
        MenuSound::HoldDone => "settings-sound-hold-done",
        MenuSound::Notify => "settings-sound-notify",
        MenuSound::Warn => "settings-sound-warn",
        MenuSound::Error => "settings-sound-error",
        MenuSound::Tally => "settings-sound-tally",
        MenuSound::Rank => "settings-sound-rank",
        MenuSound::Expand => "settings-sound-expand",
        MenuSound::Collapse => "settings-sound-collapse",
        MenuSound::Random => "settings-sound-random",
        MenuSound::Grab => "settings-sound-grab",
        MenuSound::Drop => "settings-sound-drop",
        MenuSound::Shutter => "settings-sound-shutter",
        MenuSound::Denied => "settings-sound-denied",
        MenuSound::Logo => "settings-sound-logo",
        MenuSound::MenuPlay => "settings-sound-menu-play",
    }
}

fn source_key(source: SoundSource) -> &'static str {
    match source {
        SoundSource::Slam => "settings-option-sound-slam",
        SoundSource::Skin => "settings-option-sound-skin",
        SoundSource::File => "settings-option-sound-file",
    }
}

/// The page's rows for the screen; they take their values in [`refresh`].
pub fn specs<'a>(groups: &'a [&'a str]) -> impl Iterator<Item = RowSpec> + 'a {
    SoundRow::all().map(|row| RowSpec {
        section: SOUNDS_SECTION,
        kind: row.kind(),
        restart_required: false,
        group: super::rows::group_index(groups, row.group()),
    })
}

/// The page's row texts in the language of `localizer`.
pub fn labels(localizer: &Localizer) -> impl Iterator<Item = RowLabels> + '_ {
    let text = |key: &str| localizer.format(key, None).into_owned();
    SoundRow::all().map(move |row| {
        let label = text(row.label_key());
        RowLabels {
            button: match row {
                SoundRow::PickFile | SoundRow::Reset => label.clone(),
                _ => String::new(),
            },
            label,
            unit: match row {
                SoundRow::Volume | SoundRow::Length => text("settings-unit-percent"),
                _ => String::new(),
            },
            options: match row {
                SoundRow::Source => SoundSource::ALL.map(|s| text(source_key(s))).to_vec(),
                _ => Vec::new(),
            },
            hint: match row {
                SoundRow::Pitch => text("settings-sounds-pitch-hint"),
                _ => String::new(),
            },
            icon: match row {
                SoundRow::PickFile => Some(ButtonIcon::Msdf(Icon::Library)),
                SoundRow::Reset => Some(ButtonIcon::Msdf(Icon::Reset)),
                _ => None,
            },
            subtitle: String::new(),
            shows_value: false,
            trim_zeros: false,
            zero_text: String::new(),
            dynamic_label: matches!(row, SoundRow::Sound(_) | SoundRow::FileName),
            icons: Vec::new(),
            centred: false,
            external: false,
            picker: None,
            field: Default::default(),
            notes: Default::default(),
        }
    })
}

/// What the page searches in, per row.
pub fn search_keys() -> impl Iterator<Item = &'static str> {
    SoundRow::all().map(|row| row.label_key())
}

/// Where a sound comes from with the settings `audio`.
fn source_of(audio: &Audio, how: &SoundSettings) -> SoundSource {
    how.source.unwrap_or(match audio.menu_sounds {
        MenuSounds::Skin => SoundSource::Skin,
        MenuSounds::Slam | MenuSounds::Off => SoundSource::Slam,
    })
}

/// What a row of the page asks the shell to do besides the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Nothing,
    PickFile,
}

/// Changes `audio` as row `row` says, the open sound being `open`.
pub fn apply(audio: &mut Audio, row: SoundRow, value: RowValue, open: Option<MenuSound>) -> Asked {
    if let (SoundRow::Sound(sound), RowValue::Toggle(on)) = (row, value) {
        audio.edit_sound(sound.name(), |s| s.on = on);
        return Asked::Nothing;
    }
    let Some(name) = open.map(MenuSound::name) else {
        return Asked::Nothing;
    };
    match (row, value) {
        (SoundRow::Source, RowValue::Choice(i)) => {
            let Some(source) = SoundSource::ALL.get(i).copied() else {
                return Asked::Nothing;
            };
            // What every sound does anyway is no setting of this one.
            let common = source_of(audio, &SoundSettings::default());
            audio.edit_sound(name, |s| {
                s.source = (source != common).then_some(source);
            });
            if source == SoundSource::File && audio.sound(name).file.is_none() {
                return Asked::PickFile;
            }
        }
        (SoundRow::Volume, RowValue::Slider(v)) => {
            audio.edit_sound(name, |s| s.volume = (v / 100.0).clamp(0.0, 2.0));
        }
        (SoundRow::Pitch, RowValue::Slider(v)) => {
            audio.edit_sound(name, |s| s.pitch = v.clamp(-12.0, 12.0));
        }
        (SoundRow::Length, RowValue::Slider(v)) => {
            audio.edit_sound(name, |s| s.length = (v / 100.0).clamp(0.25, 1.0));
        }
        (SoundRow::Reset, _) => audio.edit_sound(name, |s| *s = SoundSettings::default()),
        _ => {}
    }
    Asked::Nothing
}

/// Shows the file dialog, and where the chosen files come out.
type Picker = (Box<dyn Fn() + Send>, Receiver<PathBuf>);

/// The shell's side of the page.
pub(super) struct SoundsPage {
    status: [SoundStatus; SOUNDS],
    /// Shows the file dialog; the chosen files come out of the receiver.
    pick: Option<Picker>,
    /// The sound the dialog was opened for.
    picking: Option<MenuSound>,
    /// For the host: a sound to play, a file to copy.
    preview: Option<MenuSound>,
    import: Option<(MenuSound, PathBuf)>,
    /// The common source the summaries were written for.
    source: MenuSounds,
    /// The last file was not taken: a notice tells it.
    refused: bool,
}

impl Default for SoundsPage {
    fn default() -> SoundsPage {
        SoundsPage {
            status: [SoundStatus::default(); SOUNDS],
            pick: None,
            picking: None,
            preview: None,
            import: None,
            source: MenuSounds::default(),
            refused: false,
        }
    }
}

impl ShellState {
    /// How the page asks for a sound file.
    pub(crate) fn with_sound_picker(
        mut self,
        pick: Box<dyn Fn() + Send>,
        picked: Receiver<PathBuf>,
    ) -> ShellState {
        self.sounds.pick = Some((pick, picked));
        self
    }

    /// The sound whose rows are open.
    fn open_sound(&self) -> Option<MenuSound> {
        match SoundRow::at(self.settings_screen()?.open_sound()?)? {
            SoundRow::Sound(sound) => Some(sound),
            _ => None,
        }
    }

    /// Shows the settings on the page's rows. Allocates the summaries: for the player's own
    /// actions in the open panel.
    pub(super) fn refresh_sounds(&mut self) {
        let Some(localizer) = self.localizer.clone() else {
            return;
        };
        if self.panel.is_none() {
            return;
        }
        let audio = self.live_settings().audio.clone();
        let mut names = Vec::with_capacity(COUNT);
        for (card, sounds) in CARDS {
            let on = |s: &&MenuSound| audio.sound(s.name()).on;
            let mut args = FluentArgs::new();
            args.set("on", sounds.iter().filter(on).count() as i64);
            args.set("total", sounds.len() as i64);
            let count = localizer.format("settings-tablet-filters-count", Some(&args));
            for (i, sound) in sounds.iter().enumerate() {
                let status = self.sounds.status[sound.index()];
                let summary = summary(&localizer, &audio, &audio.sound(sound.name()), status);
                let title = localizer.format(sound_key(*sound), None);
                let mut text = format!("{title}\n{summary}");
                // The card's counter stands on its first header.
                if i == 0 {
                    text.push('\n');
                    text.push_str(&count);
                }
                debug_assert_eq!(SoundRow::Sound(*sound).group(), card);
                names.push((SoundRow::Sound(*sound).index(), text));
            }
        }
        let open = self.open_sound();
        if let Some(sound) = open {
            let how = audio.sound(sound.name());
            let text = match &how.file {
                Some(file) => {
                    let status = self.sounds.status[sound.index()];
                    let key = if status.missing {
                        "settings-sounds-file-missing"
                    } else {
                        "settings-sounds-file"
                    };
                    let mut args = FluentArgs::new();
                    args.set("name", file.clone());
                    args.set("seconds", format!("{:.2}", status.seconds));
                    localizer.format(key, Some(&args)).into_owned()
                }
                None => localizer
                    .format("settings-sounds-no-file", None)
                    .into_owned(),
            };
            names.push((SoundRow::FileName.index(), text));
        }
        self.otd.set_extra_names(names);
        let Some(panel) = &mut self.panel else {
            return;
        };
        let screen: &mut SettingsScreen = &mut panel.screen;
        self.otd.refresh(screen);
        screen.set_guests(SoundRow::Source.index(), EDITORS);
        for sound in MenuSound::ALL {
            let how = audio.sound(sound.name());
            let row = SoundRow::Sound(sound).index();
            screen.set_filter_on(row, how.on);
            screen.set_changed(row, how.is_changed());
        }
        let Some(sound) = open else {
            return;
        };
        let how = audio.sound(sound.name());
        let source = source_of(&audio, &how);
        let at = SoundSource::ALL.iter().position(|s| *s == source);
        screen.set_choice(SoundRow::Source.index(), at.unwrap_or(0));
        screen.set_slider(SoundRow::Volume.index(), (how.volume * 100.0).round());
        screen.set_slider(SoundRow::Pitch.index(), how.pitch);
        screen.set_slider(SoundRow::Length.index(), (how.length * 100.0).round());
        for row in [SoundRow::FileName, SoundRow::PickFile] {
            screen.set_hidden(row.index(), source != SoundSource::File);
        }
    }

    /// Puts the page in a state for the screenshots: the settings `edit` makes and `open`
    /// open. Does nothing without an open panel.
    #[cfg(test)]
    pub(crate) fn demo_sounds(&mut self, open: MenuSound, edit: impl FnOnce(&mut Audio)) {
        self.sounds.status = [SoundStatus {
            missing: false,
            seconds: 0.18,
        }; SOUNDS];
        self.sounds.status[MenuSound::Random.index()].missing = true;
        if let Some(editing) = &mut self.editing {
            edit(&mut editing.audio);
        }
        if let Some(panel) = &mut self.panel {
            let row = SoundRow::Sound(open).index();
            panel.screen.set_filter_expanded(row, true);
        }
        self.refresh_sounds();
    }

    /// Does what the settings screen asked for on this page; whether it was for it.
    pub(super) fn sounds_action(&mut self, action: Option<&SettingsAction>) -> bool {
        let Some(action) = action else {
            return false;
        };
        let reset_all = super::rows::Row::ALL
            .iter()
            .position(|r| *r == super::rows::Row::MenuSoundsReset);
        if let SettingsAction::Pressed { row } = action
            && Some(*row) == reset_all
        {
            self.ui_sounds.push(MenuSound::HoldDone);
            self.reset_sounds();
            return true;
        }
        let row = match action {
            SettingsAction::Changed { row, .. }
            | SettingsAction::Pressed { row }
            | SettingsAction::Reset { row }
            | SettingsAction::Slot { row, .. }
            | SettingsAction::Expanded { row, .. } => *row,
            _ => return false,
        };
        // The source of every sound shows in each one's summary.
        let Some(row) = SoundRow::at(row) else {
            return false;
        };
        match action {
            SettingsAction::Changed { value, .. } => {
                let at = match value {
                    RowValue::Slider(_) => self
                        .settings_screen()
                        .and_then(|s| s.slider_fraction(row.index()))
                        .unwrap_or(0.5),
                    _ => 0.5,
                };
                self.ui_sounds
                    .push_at(super::sound_watch::of_value(*value), at);
                self.change_sound(row, *value);
            }
            // The button is heard as the sound it plays, not as a press.
            SettingsAction::Slot { .. } => self.preview_sound(row),
            SettingsAction::Expanded { .. } => self.refresh_sounds(),
            _ if row == SoundRow::PickFile => {
                self.ui_sounds.push(MenuSound::Click);
                self.pick_sound();
            }
            _ if row == SoundRow::Reset => {
                self.ui_sounds.push(MenuSound::HoldDone);
                self.change_sound(row, RowValue::Toggle(true));
            }
            _ => {}
        }
        true
    }

    /// The file chosen is no sound SLAM can take.
    fn sound_refused(&mut self) {
        self.sounds.refused = true;
    }

    /// A change of row `row` of the page.
    pub(super) fn change_sound(&mut self, row: SoundRow, value: RowValue) {
        let open = self.open_sound();
        let Some(editing) = &mut self.editing else {
            return;
        };
        let asked = apply(&mut editing.audio, row, value, open);
        if asked == Asked::PickFile {
            self.pick_sound();
        }
        self.refresh_sounds();
    }

    /// Resets every sound of the page.
    pub(super) fn reset_sounds(&mut self) {
        if let Some(editing) = &mut self.editing {
            editing.audio.sounds.clear();
        }
        self.refresh_sounds();
    }

    /// The play button of header `row`.
    pub(super) fn preview_sound(&mut self, row: SoundRow) {
        if let SoundRow::Sound(sound) = row {
            self.sounds.preview = Some(sound);
        }
    }

    /// Opens the file dialog for the open sound.
    pub(super) fn pick_sound(&mut self) {
        self.sounds.picking = self.open_sound();
        if let (Some((pick, _)), Some(_)) = (&self.sounds.pick, self.sounds.picking) {
            pick();
        }
    }

    /// Takes a file chosen in the dialog.
    pub(super) fn tick_sounds_page(&mut self, now_ns: u64) {
        // The common source stands in every sound's summary.
        let source = self.live_settings().audio.menu_sounds;
        if self.sounds.source != source {
            self.sounds.source = source;
            self.refresh_sounds();
        }
        if std::mem::take(&mut self.sounds.refused) {
            self.show_notice(crate::import::TOAST_SOUND_REFUSED, now_ns);
        }
        let Some((_, picked)) = &self.sounds.pick else {
            return;
        };
        while let Ok(path) = picked.try_recv() {
            if let Some(sound) = self.sounds.picking.take() {
                self.sounds.import = Some((sound, path));
            }
        }
    }

    /// The file for `sound` was copied as `file`: the sound plays it. The panel may have
    /// closed meanwhile.
    fn sound_imported(&mut self, sound: MenuSound, file: &str) {
        let take = |audio: &mut Audio| {
            audio.edit_sound(sound.name(), |s| {
                s.source = Some(SoundSource::File);
                s.file = Some(file.to_owned());
            });
        };
        if let Some(editing) = &mut self.editing {
            take(&mut editing.audio);
        } else {
            take(&mut self.settings.audio);
            self.save_settings();
        }
        self.sounds.preview = Some(sound);
        self.refresh_sounds();
    }
}

/// The line under a sound's name: where it comes from and what is changed.
fn summary(
    localizer: &Localizer,
    audio: &Audio,
    how: &SoundSettings,
    status: SoundStatus,
) -> String {
    let text = |key: &str| localizer.format(key, None).into_owned();
    if !how.on || audio.menu_sounds == MenuSounds::Off {
        return text("settings-sounds-off");
    }
    let source = source_of(audio, how);
    let mut parts = vec![text(source_key(source))];
    match (source, &how.file) {
        _ if status.missing => parts.push(text("settings-sounds-missing")),
        (SoundSource::File, Some(file)) => parts.push(file.clone()),
        _ => {}
    }
    let number = |key: &str, value: f64| {
        let mut args = FluentArgs::new();
        let sign = if value > 0.0 { "+" } else { "" };
        args.set("value", format!("{value:.0}"));
        args.set("signed", format!("{sign}{value:.0}"));
        localizer.format(key, Some(&args)).into_owned()
    };
    if how.volume != 1.0 {
        parts.push(number("settings-sounds-summary-volume", how.volume * 100.0));
    }
    if how.pitch != 0.0 {
        parts.push(number("settings-sounds-summary-pitch", how.pitch));
    }
    if how.length != 1.0 {
        parts.push(number("settings-sounds-summary-length", how.length * 100.0));
    }
    parts.join(" · ")
}

impl PlayHost {
    /// Hands the page what the sounds are and does what it asked for.
    pub(super) fn sounds_page(&mut self, state: &mut ShellState) {
        // Before the files just taken, whose settings the player follows from the next tick:
        // a sound is heard as it is now, never as it was.
        if let Some(sound) = state.sounds.preview
            && self.ui_sounds.is_ready(sound.index())
        {
            state.sounds.preview = None;
            self.ui_sounds.preview(sound.index(), &mut self.audio.mixer);
        }
        if let Some((sound, path)) = state.sounds.import.take() {
            self.ui_sounds.import(sound.index(), path);
        }
        while let Some((index, answer)) = self.ui_sounds.take_imported() {
            match answer {
                Ok(file) => state.sound_imported(MenuSound::ALL[index], &file),
                Err(e) => {
                    tracing::warn!("menu sound: file not taken: {e}");
                    state.sound_refused();
                }
            }
        }
        if self.ui_sounds.take_changed() {
            let status = self.ui_sounds.status();
            if state.sounds.status != status {
                state.sounds.status = status;
                state.refresh_sounds();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_lists_every_sound_once() {
        for sound in MenuSound::ALL {
            let rows = SoundRow::all().filter(|r| *r == SoundRow::Sound(sound));
            assert_eq!(rows.count(), 1, "{sound:?}");
            let row = SoundRow::Sound(sound);
            assert_eq!(SoundRow::at(row.index()), Some(row));
        }
        assert_eq!(SoundRow::all().count(), COUNT);
        assert_eq!(SoundRow::at(FIRST + COUNT), None);
    }

    #[test]
    fn the_rows_edit_the_open_sound() {
        let mut audio = Audio::default();
        let open = Some(MenuSound::Click);
        apply(&mut audio, SoundRow::Volume, RowValue::Slider(150.0), open);
        apply(&mut audio, SoundRow::Pitch, RowValue::Slider(-3.0), open);
        apply(&mut audio, SoundRow::Length, RowValue::Slider(50.0), open);
        let how = audio.sound("click");
        assert_eq!((how.volume, how.pitch, how.length), (1.5, -3.0, 0.5));
        // No sound can be longer than it is.
        apply(&mut audio, SoundRow::Length, RowValue::Slider(180.0), open);
        assert_eq!(audio.sound("click").length, 1.0);
        // A file is asked for when there is none yet.
        let asked = apply(&mut audio, SoundRow::Source, RowValue::Choice(2), open);
        assert_eq!(asked, Asked::PickFile);
        // Back at the source of all the others it is not changed, though it keeps its file.
        audio.edit_sound("click", |s| {
            *s = SoundSettings {
                source: Some(SoundSource::File),
                file: Some("a.wav".to_owned()),
                ..SoundSettings::default()
            }
        });
        assert!(audio.sound("click").is_changed());
        for choice in [1, 0] {
            apply(&mut audio, SoundRow::Source, RowValue::Choice(choice), open);
            assert_eq!(audio.sound("click").is_changed(), choice == 1);
        }
        assert_eq!(audio.sound("click").file.as_deref(), Some("a.wav"));
        // Nothing is left of a sound put back.
        apply(&mut audio, SoundRow::Reset, RowValue::Toggle(true), open);
        assert!(audio.sounds.is_empty());
        // Without an open sound the rows do nothing; a switch works on its own.
        apply(&mut audio, SoundRow::Volume, RowValue::Slider(10.0), None);
        assert!(audio.sounds.is_empty());
        let row = SoundRow::Sound(MenuSound::Hover);
        apply(&mut audio, row, RowValue::Toggle(false), None);
        assert!(!audio.sound("hover").on);
    }

    #[test]
    fn a_summary_tells_the_source_and_the_changes() {
        let localizer = Localizer::builtin().unwrap();
        let mut audio = Audio::default();
        let line = |audio: &Audio, missing| {
            let status = SoundStatus {
                missing,
                seconds: 0.1,
            };
            summary(&localizer, audio, &audio.sound("click"), status)
        };
        let plain = line(&audio, false);
        audio.edit_sound("click", |s| s.pitch = 2.0);
        let raised = line(&audio, false);
        assert!(
            raised.starts_with(&plain) && raised.contains("+2"),
            "{raised}"
        );
        audio.menu_sounds = MenuSounds::Skin;
        assert_ne!(line(&audio, false), raised);
        assert_ne!(line(&audio, false), line(&audio, true));
        audio.edit_sound("click", |s| s.on = false);
        assert!(!line(&audio, false).contains('·'));
    }

    /// The panel open on the page, laid out and settled.
    fn on_page() -> (ShellState, Box<super::super::ShellSnapshot>, u64) {
        use super::super::tests::{at, in_song_select};
        let (mut s, mut snap, _producer) = in_song_select();
        s.localizer = Some(std::sync::Arc::new(Localizer::builtin().unwrap()));
        s.open_settings(at(1));
        s.panel
            .as_mut()
            .unwrap()
            .screen
            .open_page_at(SOUNDS_SECTION);
        let now = at(3_000_000_000);
        s.tick(now, &[], &mut snap);
        (s, snap, now)
    }

    fn act(s: &mut ShellState, action: SettingsAction) {
        s.settings_action(Some(action), 0);
    }

    #[test]
    fn the_page_edits_the_sound_that_is_open() {
        let (mut s, _snap, _) = on_page();
        let row = SoundRow::Sound(MenuSound::Click).index();
        let screen = &mut s.panel.as_mut().unwrap().screen;
        screen.set_filter_expanded(row, true);
        act(&mut s, SettingsAction::Expanded { row, open: true });
        assert_eq!(s.open_sound(), Some(MenuSound::Click));
        let volume = SoundRow::Volume.index();
        let value = RowValue::Slider(50.0);
        act(&mut s, SettingsAction::Changed { row: volume, value });
        assert_eq!(s.live_settings().audio.sound("click").volume, 0.5);
        // Another one open: the rows show its settings.
        let other = SoundRow::Sound(MenuSound::Hover).index();
        let screen = &mut s.panel.as_mut().unwrap().screen;
        screen.set_filter_expanded(other, true);
        act(
            &mut s,
            SettingsAction::Expanded {
                row: other,
                open: true,
            },
        );
        let shown = |s: &ShellState| s.settings_screen().unwrap().slider_fraction(volume);
        assert_eq!(shown(&s), Some(0.5));
        act(&mut s, SettingsAction::Expanded { row, open: true });
        // The play button asks the host for the sound of its own row.
        act(&mut s, SettingsAction::Slot { row, slot: 0 });
        assert_eq!(s.sounds.preview, Some(MenuSound::Click));
    }

    #[test]
    fn the_file_dialog_answers_for_the_sound_it_was_opened_for() {
        let (s, mut snap, now) = on_page();
        let (chosen, picked) = std::sync::mpsc::channel();
        let mut s = s.with_sound_picker(Box::new(|| {}), picked);
        let row = SoundRow::Sound(MenuSound::Rank).index();
        s.panel
            .as_mut()
            .unwrap()
            .screen
            .set_filter_expanded(row, true);
        let source = SoundRow::Source.index();
        let value = RowValue::Choice(2);
        act(&mut s, SettingsAction::Changed { row: source, value });
        chosen.send(PathBuf::from("/music/drum.wav")).unwrap();
        s.tick(now + 1, &[], &mut snap);
        let (sound, path) = s.sounds.import.take().expect("asked to copy");
        assert_eq!(sound, MenuSound::Rank);
        assert!(path.ends_with("drum.wav"));
        s.sound_imported(sound, "drum.wav");
        let how = s.live_settings().audio.sound("rank");
        assert_eq!(how.source, Some(SoundSource::File));
        assert_eq!(how.file.as_deref(), Some("drum.wav"));
        // Resetting them all leaves no sound changed.
        s.reset_sounds();
        assert!(s.live_settings().audio.sounds.is_empty());
    }
}
