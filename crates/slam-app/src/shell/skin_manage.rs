//! The skin actions of the settings panel (ADR-0210): the searchable skin list's texts,
//! rename, export as `.osk` and delete. The file work is the `slam-skins` thread's
//! ([`crate::skin_manage`]); this side validates what the player typed, hands tasks over
//! and takes the reports: a toast, the selection, the refreshed list.

use std::path::PathBuf;
use std::sync::Arc;

use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::settings_screen::{SettingsScreen, SkinAction};

use super::{ShellState, rows};
use crate::settings::Settings;
use crate::settings::skins::{skin_path, skins_root};
use crate::skin_manage::picker_texts;
use crate::skin_manage::{self, Done, NameError, SkinWorker, Task, Trashed};

/// Gives `screen` the texts of the skin row's searchable list. Allocates: call it as the
/// panel opens and when the skins change.
pub(super) fn set_picker(
    rows: &rows::Rows,
    localizer: Option<&Localizer>,
    screen: &mut SettingsScreen,
) {
    if let Some(localizer) = localizer {
        let (labels, sources) = picker_texts(localizer, rows.skins());
        screen.set_picker(rows::skin_row(), labels, sources);
    }
}

impl ShellState {
    /// Shows the skin list and its action buttons of the open panel again, as the skins or
    /// the selection changed.
    pub(super) fn refresh_skin_panel(&mut self, texts: Option<&mut slam_ui::widgets::PickerTexts>) {
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let Some(panel) = &mut self.panel else {
            return;
        };
        let (options, selected) = self.rows.skin_choice(settings);
        panel
            .screen
            .set_dropdown(rows::skin_row(), options, selected);
        // The library thread made the list's texts; they are swapped in, the old ones go
        // back with the change to be freed there. Nothing is allocated.
        if let Some(texts) = texts {
            panel.screen.swap_picker(rows::skin_row(), texts);
        }
    }

    /// The selected skin's name; `None` for the default skin.
    fn selected_skin(&self) -> Option<String> {
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let (_, selected) = self.rows.skin_choice(settings);
        (selected > 0).then(|| self.rows.skins()[selected - 1].clone())
    }

    fn skins_worker(&mut self) -> Option<&SkinWorker> {
        if self.skin_worker.is_none() {
            match SkinWorker::spawn() {
                Ok(worker) => self.skin_worker = Some(worker),
                Err(e) => tracing::warn!("skins: cannot start the thread: {e}"),
            }
        }
        self.skin_worker.as_ref()
    }

    fn text(&self, key: &str) -> String {
        self.localizer
            .as_ref()
            .map_or_else(|| key.to_owned(), |l| l.format(key, None).into_owned())
    }

    /// Shows the toast `variant` whose hint line is `text`.
    fn skin_toast(&mut self, variant: u8, text: &str, now_ns: u64) {
        self.toast_text = slam_ui::toast::ToastText {
            key: self.toast_text.key.wrapping_add(1),
            text: Arc::from(text),
        };
        self.toast.show_dynamic(variant, now_ns);
    }

    /// [`Self::skin_toast`] with the "Show in folder" button.
    fn skin_toast_action(&mut self, variant: u8, text: &str, now_ns: u64) {
        self.skin_toast(variant, text, now_ns);
        self.toast.show_dynamic_action(variant, now_ns);
        self.toast.mark_success();
    }

    fn skin_failed(&mut self, reason: &str, now_ns: u64) {
        self.skin_toast(crate::import::TOAST_SKIN_FAILED, reason, now_ns);
    }

    /// A button of the skin action row was pressed (delete: held to the end).
    pub(super) fn skin_action(&mut self, action: SkinAction, now_ns: u64) {
        let name = self.selected_skin();
        let songs = self.settings.paths.songs.clone();
        match action {
            SkinAction::Rename => {
                let Some(name) = name else {
                    return;
                };
                if let Some(panel) = &mut self.panel {
                    panel.screen.begin_rename(rows::skin_row(), &name);
                    self.skin_rename_of = Some(name);
                }
            }
            SkinAction::Export => {
                let Some(data) = self.data_dir.clone() else {
                    let reason = self.text("skin-action-no-folder");
                    return self.skin_failed(&reason, now_ns);
                };
                let skin = match &name {
                    Some(name) => match skin_path(songs.as_deref(), Some(name)) {
                        Some(path) => Some(path),
                        None => {
                            let reason = self.text("skin-action-no-folder");
                            return self.skin_failed(&reason, now_ns);
                        }
                    },
                    // The default skin is unpacked by the thread.
                    None => None,
                };
                let name = name.unwrap_or_else(|| self.text("skin-export-default-name"));
                let task = Task::Export {
                    skin,
                    exports: data.join("exports"),
                    name,
                };
                self.submit_skin_task(task, now_ns);
            }
            SkinAction::Delete => {
                let (Some(name), Some(data)) = (name, self.data_dir.clone()) else {
                    return;
                };
                let Some(skin) = skin_path(songs.as_deref(), Some(&name)) else {
                    return;
                };
                let task = Task::Trash {
                    skin,
                    trash: data.join("trash").join("skins"),
                    name,
                };
                self.submit_skin_task(task, now_ns);
            }
        }
    }

    fn submit_skin_task(&mut self, task: Task, now_ns: u64) {
        let sent = self
            .skins_worker()
            .is_some_and(|worker| worker.submit(task));
        if !sent {
            let reason = self.text("skin-action-failed-thread");
            self.skin_failed(&reason, now_ns);
        }
    }

    /// Enter in the rename field: takes the name, or shows what is wrong with it.
    pub(super) fn skin_rename_submit(&mut self, now_ns: u64) {
        let Some(old) = self.skin_rename_of.clone() else {
            return;
        };
        let Some(typed) = self
            .panel
            .as_ref()
            .and_then(|panel| panel.screen.rename_text().map(str::to_owned))
        else {
            return;
        };
        let error = match skin_manage::check_name(&typed, &old, self.rows.skins()) {
            Ok(new) => {
                if let Some(panel) = &mut self.panel {
                    panel.screen.end_rename();
                }
                self.skin_rename_of = None;
                if new == old {
                    return;
                }
                let Some(root) = skins_root_of(&self.settings) else {
                    let reason = self.text("skin-action-no-folder");
                    return self.skin_failed(&reason, now_ns);
                };
                let profiles = self.data_dir.as_ref().map(|d| d.join("skin-profiles"));
                let task = Task::Rename {
                    root,
                    old,
                    new,
                    profiles,
                };
                return self.submit_skin_task(task, now_ns);
            }
            Err(NameError::Empty) => self.text("settings-skin-rename-empty"),
            Err(NameError::Invalid) => self.text("settings-skin-rename-invalid"),
            Err(NameError::Taken) => {
                let mut args = FluentArgs::new();
                args.set("name", typed.trim().to_owned());
                self.localizer.as_ref().map_or_else(
                    || typed.clone(),
                    |l| {
                        l.format("settings-skin-rename-taken", Some(&args))
                            .into_owned()
                    },
                )
            }
        };
        if let Some(panel) = &mut self.panel {
            panel.screen.set_rename_error(Some(Arc::from(error)));
        }
    }

    /// Shows the toast of the skin exported to `file`, with its "Show in folder" button.
    pub(crate) fn skin_exported(&mut self, file: PathBuf, now_ns: u64) {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut args = FluentArgs::new();
        args.set("file", name);
        let text = self.localizer.as_ref().map_or_else(String::new, |l| {
            l.format("skin-exported-where", Some(&args)).into_owned()
        });
        self.skin_toast_action(crate::import::TOAST_SKIN_EXPORTED, &text, now_ns);
        self.toast_path = Some(file);
    }

    /// Takes what the skins thread finished.
    pub(super) fn tick_skin_manage(&mut self, now_ns: u64) {
        while let Some(report) = self.skin_worker.as_ref().and_then(SkinWorker::poll) {
            match report {
                Ok(Done::Renamed { old, new }) => {
                    for settings in std::iter::once(&mut self.settings).chain(self.editing.as_mut())
                    {
                        if settings.skin.name.as_deref() == Some(old.as_str()) {
                            settings.skin.name = Some(new.clone());
                        }
                    }
                    self.save_request = Some(Box::new(self.settings.clone()));
                    self.settings_changed = true;
                    // The list shows the new name once the library has listed the folder.
                    self.skins_unlisted = true;
                }
                Ok(Done::Exported { file }) => self.skin_exported(file, now_ns),
                Ok(Done::Trashed { name, to }) => {
                    if self.selected_skin().as_deref() == Some(name.as_str()) {
                        self.select_skin(None);
                    }
                    self.skins_unlisted = true;
                    let text = match to {
                        Trashed::System => name,
                        Trashed::Folder => {
                            let mut args = FluentArgs::new();
                            args.set("name", name);
                            self.localizer.as_ref().map_or_else(String::new, |l| {
                                l.format("skin-trashed-folder", Some(&args)).into_owned()
                            })
                        }
                    };
                    self.skin_toast(crate::import::TOAST_SKIN_TRASHED, &text, now_ns);
                }
                Err(reason) => self.skin_failed(&reason, now_ns),
            }
        }
    }
}

/// The `Skins` folder next to the songs folder of `settings`.
fn skins_root_of(settings: &Settings) -> Option<PathBuf> {
    skins_root(settings.paths.songs.as_deref()?)
}
