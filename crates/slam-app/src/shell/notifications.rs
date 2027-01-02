//! The notification centre (ADR-0210), including the history of every transient toast.

use std::collections::VecDeque;

use slam_ui::i18n::FluentArgs;
use slam_ui::notifications::{
    NotificationAction, NotificationContent, NotificationGroup, NotificationItem, NotificationKind,
    NotificationLabels, NotificationPanel,
};

use super::*;
use crate::menu_sounds::MenuSound;
use crate::notifications::{History, Record, now_seconds};
use crate::{import, local_time};

#[derive(Default)]
pub(super) struct NotificationSide {
    pub history: History,
    pub panel: NotificationPanel,
    pub badge: slam_ui::toolbar::NotificationBadge,
    pub toast_id: u64,
    toast_language: Option<u64>,
    update_offer_id: Option<u64>,
    layout_offer_id: Option<u64>,
    read_revision: Option<u64>,
    pub(super) content: Option<Arc<NotificationContent>>,
    prepared: Option<PreparedFor>,
    imports: (u32, u32), // finished, submitted
    /// The folders of the imported sets by the id of their notice: a press on one leads
    /// to its set. The newest [`IMPORTED_MAPS`].
    imported_maps: VecDeque<(u64, PathBuf)>,
    /// The key of the set a press asked for that the list does not have yet: it is
    /// selected when a list brings it.
    pub(super) wanted_set: Option<u64>,
    clock_at_ns: u64,
    local_day: Option<i64>,
}

#[derive(Clone, Copy, PartialEq)]
struct PreparedFor {
    revision: u64,
    language: u64,
    size: [f32; 2],
    theme: Theme,
    layout_offer: bool,
    assoc_offer: bool,
}

/// How many imported sets a press on their notice still leads to.
const IMPORTED_MAPS: usize = 64;

impl NotificationSide {
    /// Remembers that the notice `id` tells of the set imported into `dir`.
    pub(super) fn note_imported_map(&mut self, id: u64, dir: PathBuf) {
        if self.imported_maps.len() == IMPORTED_MAPS {
            self.imported_maps.pop_front();
        }
        self.imported_maps.push_back((id, dir));
    }

    /// The folder of the set the notice `id` tells of, if it is one.
    fn imported_map(&self, id: u64) -> Option<&PathBuf> {
        self.imported_maps
            .iter()
            .find(|(of, _)| *of == id)
            .map(|(_, dir)| dir)
    }

    pub(super) fn invalidate(&mut self) {
        self.prepared = None;
    }

    pub(super) fn import_started(&mut self) {
        self.imports.1 = self.imports.1.saturating_add(1);
        self.invalidate();
    }

    pub(super) fn import_finished(&mut self) {
        self.imports.0 = self.imports.0.saturating_add(1);
        if self.imports.0 >= self.imports.1 {
            self.imports = (0, 0);
        }
        self.invalidate();
    }
}

fn kind(variant: u8) -> NotificationKind {
    match variant {
        import::TOAST_IMPORT_FAILED
        | import::TOAST_ASSOC_FAILED
        | import::TOAST_DATA_FAILED
        | import::TOAST_SKIN_FAILED
        | import::TOAST_SCREENSHOT_FAILED
        | import::TOAST_AUDIO_FAILED
        | import::TOAST_AUDIO_LOST => NotificationKind::Error,
        5
        | import::TOAST_PIN_FULL
        | import::TOAST_PRESET_SKIN
        | import::TOAST_PRESET_EXISTS
        | import::TOAST_SOUND_REFUSED
        | import::TOAST_SCREENSHOT_UNSUPPORTED
        | import::TOAST_DATA_MISSING
        | import::TOAST_AUDIO_PREVIOUS
        | import::TOAST_AUDIO_SUBSTITUTE
        | import::TOAST_ASSOC_OFFER => NotificationKind::Warning,
        updates::TOAST_AVAILABLE
        | updates::TOAST_READY
        | import::TOAST_LAYOUT_OFFER
        | import::TOAST_DATA_MOVING
        | import::TOAST_SKIN
        | import::TOAST_PINNED
        | import::TOAST_UNPINNED => NotificationKind::Info,
        _ => NotificationKind::Success,
    }
}

/// The card a notice of `variant` is listed in.
fn group(variant: u8) -> NotificationGroup {
    match variant {
        import::TOAST_SCREENSHOT_SAVED
        | import::TOAST_SCREENSHOT_FAILED
        | import::TOAST_SCREENSHOT_UNSUPPORTED => NotificationGroup::Screenshots,
        // A dropped file's outcome: a map, a skin, a replay, a layout, or why not.
        1..=5 | import::TOAST_LAYOUT_IMPORTED => NotificationGroup::Import,
        _ => NotificationGroup::System,
    }
}

impl ShellState {
    pub fn with_notification_history(mut self, history: History) -> Self {
        self.notifications.history = history;
        self
    }

    pub(super) fn show_notice(&mut self, variant: u8, now_ns: u64) {
        self.show_notice_with(variant, None, None, false, now_ns, None);
    }

    pub(super) fn show_dynamic_notice(&mut self, variant: u8, detail: String, now_ns: u64) {
        self.show_notice_with(variant, Some(detail), None, false, now_ns, None);
    }

    pub(super) fn show_failure(
        &mut self,
        variant: u8,
        failure: crate::failure::Failure,
        now_ns: u64,
    ) {
        let detail = self
            .localizer
            .as_ref()
            .map_or_else(|| failure.to_string(), |l| failure.render(l));
        self.show_notice_with(variant, Some(detail), None, false, now_ns, Some(failure));
    }

    pub(super) fn show_file_notice(
        &mut self,
        variant: u8,
        detail: Option<String>,
        path: PathBuf,
        button: bool,
        now_ns: u64,
    ) {
        self.show_notice_with(variant, detail, Some(path), button, now_ns, None);
    }

    fn show_notice_with(
        &mut self,
        variant: u8,
        detail: Option<String>,
        path: Option<PathBuf>,
        button: bool,
        now_ns: u64,
        failure: Option<crate::failure::Failure>,
    ) {
        if let Some(detail) = &detail {
            self.toast_text = slam_ui::toast::ToastText {
                key: self.toast_text.key.wrapping_add(1),
                text: Arc::from(detail.as_str()),
            };
            if button {
                self.toast.show_dynamic_action(variant, now_ns);
            } else {
                self.toast.show_dynamic(variant, now_ns);
            }
        } else {
            self.toast.show_variant(variant, now_ns);
        }
        self.toast.set_kind(kind(variant));
        // Over a play it stays silent (ADR-0254); a screenshot has the shutter already.
        if !matches!(self.stack.top(), AppScreen::Play(_))
            && variant != import::TOAST_SCREENSHOT_SAVED
        {
            self.ui_sounds.push(match kind(variant) {
                NotificationKind::Info | NotificationKind::Success => MenuSound::Notify,
                NotificationKind::Warning => MenuSound::Warn,
                NotificationKind::Error => MenuSound::Error,
            });
        }
        if variant == import::TOAST_SCREENSHOT_SAVED {
            self.toast.set_icon(slam_text::Icon::Monitor);
        }
        self.notifications.toast_language = None;
        self.notifications.toast_id = self.notifications.history.push_with_failure(
            variant,
            detail,
            path,
            now_seconds(),
            false,
            failure,
        );
        self.refresh_toast_geometry();
        self.notifications.badge.note_arrival();
        match variant {
            updates::TOAST_AVAILABLE | updates::TOAST_READY => {
                self.notifications.update_offer_id = Some(self.notifications.toast_id)
            }
            import::TOAST_LAYOUT_OFFER => {
                self.notifications.layout_offer_id = Some(self.notifications.toast_id)
            }
            _ => {}
        }
        if self.notifications.panel.is_open() {
            self.toast.dismiss(now_ns);
        }
    }

    pub(super) fn refresh_toast_geometry(&mut self) {
        if !self.toast.is_shown() {
            return;
        }
        let frame = self.toast.frame();
        let (Some(fonts), Some(localizer), Some(&(title, hint))) = (
            &self.fonts,
            &self.localizer,
            import::toast_keys().get(frame.variant as usize),
        ) else {
            return;
        };
        let generation = localizer.generation();
        if self.notifications.toast_language == Some(generation) {
            return;
        }
        if self.notifications.toast_language.is_some()
            && let Some(reason) = self
                .notifications
                .history
                .get(self.notifications.toast_id)
                .and_then(|record| record.failure.as_ref())
        {
            self.toast_text.key = self.toast_text.key.wrapping_add(1);
            self.toast_text.text = Arc::from(reason.render(localizer));
        }
        self.notifications.toast_language = Some(generation);
        let title = localizer.format(title, None);
        let hint = if frame.dynamic {
            std::borrow::Cow::Borrowed(self.toast_text.text.as_ref())
        } else {
            hint.map(|key| localizer.format(key, None))
                .unwrap_or_default()
        };
        let action = frame
            .action
            .then(|| localizer.format("toast-show-in-folder", None));
        self.toast.set_geometry(slam_ui::toast::geometry(
            Arc::clone(fonts),
            &self.theme,
            &title,
            &hint,
            action.as_deref(),
        ));
    }

    /// Only the latest offer of a given type can still be actionable. File actions retain
    /// their target on each record, so clicking an older replay cannot reveal the latest.
    fn notice_action_key(&self, record: &Record) -> Option<&'static str> {
        if self.notifications.imported_map(record.id).is_some() {
            return Some("notification-go-to-map");
        }
        if record.path.is_some() {
            return Some("toast-show-in-folder");
        }
        if record.answered
            || self
                .notifications
                .history
                .records()
                .iter()
                .find(|r| r.variant == record.variant)
                .map(|r| r.id)
                != Some(record.id)
        {
            return None;
        }
        match record.variant {
            import::TOAST_LAYOUT_OFFER
                if self.notification_layout_offer()
                    && self.notifications.layout_offer_id == Some(record.id) =>
            {
                Some("notification-use-skin-layout")
            }
            import::TOAST_AUDIO_FAILED..=import::TOAST_AUDIO_SUBSTITUTE => {
                Some("notification-open-audio-settings")
            }
            import::TOAST_ASSOC_OFFER if self.notification_assoc_offer() => {
                Some("notification-enable-associations")
            }
            updates::TOAST_AVAILABLE | updates::TOAST_READY
                if self.notifications.update_offer_id == Some(record.id) =>
            {
                self.updates.notification_action_key(record.variant)
            }
            _ => None,
        }
    }

    pub(super) fn answer_notice(&mut self, id: u64, run_action: bool, now_ns: u64) {
        let Some(record) = self.notifications.history.get(id) else {
            return;
        };
        let key = run_action.then(|| self.notice_action_key(record)).flatten();
        let variant = record.variant;
        let mut answered = false;
        if key.is_some() {
            if let Some(dir) = self.notifications.imported_map(id).cloned() {
                self.go_to_imported_set(&dir, now_ns);
            } else if let Some(path) = &record.path {
                crate::reveal::reveal(path.clone());
            } else {
                answered = match variant {
                    import::TOAST_LAYOUT_OFFER => self.accept_lazer_offer(),
                    import::TOAST_ASSOC_OFFER => self.accept_file_assoc_offer(),
                    import::TOAST_AUDIO_FAILED..=import::TOAST_AUDIO_SUBSTITUTE => {
                        if self.settings_allowed() {
                            if self.notifications.panel.is_open() {
                                self.close_notifications(now_ns);
                            }
                            self.open_pin_setting(rows::device_row(), now_ns);
                        }
                        // Stays a way there.
                        false
                    }
                    updates::TOAST_AVAILABLE | updates::TOAST_READY => {
                        if self.updates.answer_toast(variant) {
                            self.feedback_request = Some(crate::feedback::Kind::Releases);
                        }
                        true
                    }
                    _ => false,
                };
            }
        }
        self.notifications.history.read(id, answered);
    }

    pub(super) fn toggle_notifications(&mut self, now_ns: u64) {
        if self.notifications.panel.is_open() {
            self.close_notifications(now_ns);
        } else {
            let toolbar = self.toolbar_layout();
            self.toolbar.pointer(-1.0, -1.0, &toolbar);
            self.notifications.panel.open(now_ns, &self.theme);
            self.notifications.read_revision = None;
            self.notifications.invalidate();
            self.refresh_notifications(now_ns);
            self.toast.dismiss(now_ns);
        }
    }

    fn close_notifications(&mut self, now_ns: u64) {
        self.finish_notification_removals(now_ns, true);
        self.notifications.panel.close(now_ns, &self.theme);
        self.notifications.history.read_all();
    }

    fn refresh_notifications(&mut self, now_ns: u64) {
        if !self.notifications.panel.is_open() {
            return;
        }
        // Tests and the screenshot harness can open the panel without the normal boot wiring.
        if self.localizer.is_none() {
            self.localizer = Localizer::builtin().ok().map(Arc::new);
        }
        let Some(localizer) = &self.localizer else {
            return;
        };
        if now_ns >= self.notifications.clock_at_ns || self.notifications.local_day.is_none() {
            let day = local_time::day_at(now_seconds());
            if Some(day) != self.notifications.local_day {
                self.notifications.local_day = Some(day);
                self.notifications.invalidate();
            }
            self.notifications.clock_at_ns = now_ns.saturating_add(1_000_000_000);
        }
        let key = PreparedFor {
            revision: self.notifications.history.revision(),
            language: localizer.generation(),
            size: self.size,
            theme: self.theme,
            layout_offer: self.notification_layout_offer(),
            assoc_offer: self.notification_assoc_offer(),
        };
        if self.notifications.prepared == Some(key) {
            return;
        }
        let text = |key| localizer.format(key, None).into_owned();
        let labels = NotificationLabels {
            title: text("toolbar-notifications"),
            clear: text("notification-clear-all"),
            empty: text("notification-empty"),
            groups: [
                text("notification-in-progress"),
                text("notification-screenshots"),
                text("notification-import"),
                text("notification-system"),
            ],
            filters: [
                text("notification-filter-all"),
                text("notification-filter-downloads"),
                text("notification-screenshots"),
                text("notification-system"),
            ],
        };
        let day = self.notifications.local_day;
        let mut items = Vec::new();
        let (finished, submitted) = self.notifications.imports;
        if submitted > 0 {
            let mut args = FluentArgs::new();
            args.set("finished", finished);
            args.set("total", submitted);
            // The count stands where the other rows have their time.
            items.push(NotificationItem {
                id: 0,
                group: NotificationGroup::InProgress,
                title: text("notification-importing"),
                body: String::new(),
                time: localizer
                    .format("notification-importing-count", Some(&args))
                    .into_owned(),
                action: None,
                kind: NotificationKind::Info,
                icon: None,
                read: true,
                progress: Some(finished as f32 / submitted as f32),
            });
        }
        if let Some(progress) = self.updates.notification_progress() {
            let mut args = FluentArgs::new();
            args.set("percent", (progress * 100.0).round() as i64);
            items.push(NotificationItem {
                id: u64::MAX,
                group: NotificationGroup::InProgress,
                title: text("notification-downloading"),
                body: String::new(),
                time: localizer
                    .format("notification-percent", Some(&args))
                    .into_owned(),
                action: None,
                kind: NotificationKind::Info,
                icon: None,
                read: true,
                progress: Some(progress),
            });
        }
        if let Some(progress) = self.data_move.progress() {
            let mut args = FluentArgs::new();
            args.set("percent", (progress * 100.0).round() as i64);
            items.push(NotificationItem {
                id: u64::MAX - 1,
                group: NotificationGroup::InProgress,
                title: text("data-move-started"),
                body: String::new(),
                time: localizer
                    .format("notification-percent", Some(&args))
                    .into_owned(),
                action: None,
                kind: NotificationKind::Info,
                icon: None,
                read: true,
                progress: Some(progress),
            });
        }
        for record in self.notifications.history.records() {
            let Some(&(title, hint)) = import::toast_keys().get(record.variant as usize) else {
                continue;
            };
            let stamp = local_time::text_at(record.seconds);
            let record_day = local_time::day_at(record.seconds);
            let time = if Some(record_day) == day {
                stamp.get(11..16).unwrap_or_default().to_owned()
            } else if Some(record_day + 1) == day {
                text("notification-yesterday")
            } else {
                stamp.get(..10).unwrap_or_default().to_owned()
            };
            let body = record
                .failure
                .as_ref()
                .map(|e| e.render(localizer))
                .or_else(|| record.detail.clone())
                .or_else(|| {
                    record
                        .path
                        .as_ref()
                        .and_then(|path| path.file_name())
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| hint.map(text).unwrap_or_default());
            items.push(NotificationItem {
                id: record.id,
                group: group(record.variant),
                title: text(title),
                body,
                time,
                action: self.notice_action_key(record).map(text),
                kind: kind(record.variant),
                icon: (record.variant == import::TOAST_SCREENSHOT_SAVED)
                    .then_some(slam_text::Icon::Monitor),
                read: record.read,
                progress: None,
            });
        }
        let fonts = self
            .fonts
            .clone()
            .unwrap_or_else(|| Arc::new(FontRegistry::with_builtin()));
        let content = Arc::new(NotificationContent::prepare(
            items,
            labels,
            fonts,
            &self.theme,
            self.size[0],
            self.size[1],
        ));
        self.notifications.panel.replace_content(
            self.notifications.content.as_deref(),
            &content,
            now_ns,
            &self.theme,
        );
        self.notifications.content = Some(content);
        self.notifications.prepared = Some(key);
    }

    pub(super) fn notification_input(&mut self, input: InputKind, now_ns: u64) -> bool {
        if !self.notifications.panel.is_open() {
            return false;
        }
        self.refresh_notifications(now_ns);
        if self.hotkey(input) == Some(KeySlot::Screenshot) {
            self.request_screenshot();
            return true;
        }
        match input {
            InputKind::Key {
                scancode: KEY_ESCAPE,
                down: true,
            } => self.close_notifications(now_ns),
            InputKind::Key {
                scancode: scancode @ (KEY_LEFT | KEY_RIGHT),
                down: true,
            } => {
                let step = if scancode == KEY_LEFT { -1 } else { 1 };
                if self
                    .notifications
                    .panel
                    .step_filter(step, now_ns, &self.theme)
                {
                    self.ui_sounds.push(MenuSound::ClickSoft);
                }
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            } => {
                let [x, y] = self.cursor;
                // The bell is under the panel: the panel takes the press, and a press outside
                // it (or Escape) closes it.
                if let Some(content) = &self.notifications.content {
                    let action =
                        self.notifications
                            .panel
                            .begin_press([x, y], content, now_ns, &self.theme);
                    self.apply_notification_action(action, now_ns);
                }
            }
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } => {
                if let Some(content) = &self.notifications.content {
                    let action = self.notifications.panel.release_press(
                        self.cursor,
                        content,
                        now_ns,
                        &self.theme,
                    );
                    self.apply_notification_action(action, now_ns);
                }
            }
            InputKind::MouseMove { .. } => {
                if let Some(content) = &self.notifications.content {
                    self.notifications
                        .panel
                        .pointer_at(self.cursor, content, now_ns, &self.theme);
                }
            }
            InputKind::MouseWheel { y, .. } => {
                if let Some(content) = &self.notifications.content {
                    self.notifications.panel.wheel(
                        y * 65.0 * self.theme.scale(self.size[1]),
                        content,
                        now_ns,
                        &self.theme,
                    );
                }
            }
            _ => {}
        }
        true
    }

    fn apply_notification_action(&mut self, action: NotificationAction, now_ns: u64) {
        match action {
            NotificationAction::Close => self.close_notifications(now_ns),
            NotificationAction::ClearThrough(last) => {
                self.ui_sounds.push(MenuSound::Close);
                self.notifications.history.clear_through(last);
                if self.notifications.toast_id <= last {
                    self.toast.dismiss(now_ns);
                }
            }
            NotificationAction::Remove(id) => {
                self.ui_sounds.push(MenuSound::Collapse);
                self.notifications.history.remove(id);
            }
            NotificationAction::Open(id) => {
                self.ui_sounds.push(MenuSound::ClickSoft);
                self.answer_notice(id, false, now_ns);
            }
            NotificationAction::Action(id) => {
                self.ui_sounds.push(MenuSound::Click);
                self.answer_notice(id, true, now_ns);
            }
            NotificationAction::Filter(filter) => {
                if self
                    .notifications
                    .panel
                    .set_filter(filter, now_ns, &self.theme)
                {
                    self.ui_sounds.push(MenuSound::ClickSoft);
                }
            }
            NotificationAction::None | NotificationAction::ClearAll => {}
        }
    }

    pub(super) fn finish_notification_removals(&mut self, now_ns: u64, force: bool) {
        let action = self
            .notifications
            .panel
            .poll_removal(now_ns, &self.theme, force);
        self.apply_notification_action(action, now_ns);
    }

    pub(super) fn tick_notifications(&mut self, now_ns: u64, snapshot: &mut ShellSnapshot) {
        if self.notifications.panel.is_open() && !self.toolbar_available(now_ns) {
            self.close_notifications(now_ns);
        }
        self.finish_notification_removals(now_ns, false);
        self.refresh_notifications(now_ns);
        // Clear the bell once the open animation has made the new cards visible. Keep
        // their emphasis for this viewing; reopening prepares them with the read style.
        if let Some(content) = &self.notifications.content
            && self
                .notifications
                .panel
                .settled(now_ns, &self.theme, content)
            && self.notifications.read_revision != Some(self.notifications.history.revision())
        {
            self.notifications.history.read_all();
            let revision = self.notifications.history.revision();
            self.notifications.read_revision = Some(revision);
            if let Some(prepared) = &mut self.notifications.prepared {
                prepared.revision = revision;
            }
        }
        if self.notifications.panel.is_open()
            && let Some(content) = &self.notifications.content
        {
            self.notifications
                .panel
                .pointer_at(self.cursor, content, now_ns, &self.theme);
        }
        if self.notifications.panel.active(now_ns, &self.theme) {
            snapshot
                .notifications
                .clone_from(&self.notifications.content);
            if let Some(content) = &snapshot.notifications {
                snapshot.notifications_frame =
                    self.notifications.panel.frame(now_ns, &self.theme, content);
            }
        } else {
            snapshot.notifications = None;
            snapshot.notifications_frame = Default::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visible_failure_follows_the_language_without_changing_its_path() {
        let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
            .with_fonts(Arc::new(slam_text::FontRegistry::with_builtin()));
        let loc = Arc::new(Localizer::builtin().unwrap());
        state.set_localizer(Arc::clone(&loc));
        state.show_failure(
            import::TOAST_DATA_FAILED,
            crate::failure::Failure::new("data-move-gone").with_argument("folder", "D:/游戏"),
            1,
        );
        let before = state.toast_text.key;
        assert!(state.toast_text.text.contains("D:/游戏"));
        loc.set_language("zh-CN").unwrap();
        state.refresh_toast_geometry();
        assert_ne!(before, state.toast_text.key);
        assert_eq!(&*state.toast_text.text, "新文件夹已不存在：D:/游戏");
        state.show_dynamic_notice(import::TOAST_SKIN, "User skin".into(), 2);
        loc.set_language("en").unwrap();
        state.refresh_toast_geometry();
        assert_eq!(&*state.toast_text.text, "User skin");
    }

    #[test]
    fn each_toast_reaches_history_and_bell_and_the_centre_takes_its_input() {
        let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0);
        let mut snapshot = ShellSnapshot::default();
        state.show_notice(import::TOAST_PINNED, 1);
        state.show_dynamic_notice(import::TOAST_SKIN, "Long skin name".into(), 2);
        state.replay_saved("first.osr".into(), 3);
        state.replay_saved("second.osr".into(), 4);
        state.tick(500_000_000, &[], &mut snapshot);
        assert_eq!(snapshot.toolbar.unread_notifications, 4);
        assert_eq!(
            state.notifications.history.records()[1].path.as_deref(),
            Some(Path::new("first.osr"))
        );
        let [x, y] = state.toolbar_input_layout().notifications.centre();
        let events = [
            InputEvent {
                time_ns: 0,
                kind: InputKind::MouseMove { x, y },
            },
            InputEvent {
                time_ns: 0,
                kind: InputKind::MouseButton {
                    button: MouseButton::Left,
                    down: true,
                },
            },
        ];
        state.tick(600_000_000, &events, &mut snapshot);
        state.tick(900_000_000, &[], &mut snapshot);
        assert!(snapshot.toolbar.notifications_open);
        assert!(
            snapshot
                .notifications
                .as_ref()
                .is_some_and(|content| content.items().count() == 4)
        );
        let volume = state.settings().audio.master_volume;
        state.tick(
            1_000_000_000,
            &[InputEvent {
                time_ns: 0,
                kind: InputKind::MouseWheel { x: 0.0, y: -1.0 },
            }],
            &mut snapshot,
        );
        assert_eq!(state.settings().audio.master_volume, volume);
        assert_eq!(snapshot.toolbar.unread_notifications, 0);
        assert!(snapshot.aside < 0.0);
        state.tick(
            1_100_000_000,
            &[InputEvent {
                time_ns: 0,
                kind: InputKind::Key {
                    scancode: KEY_ESCAPE,
                    down: true,
                },
            }],
            &mut snapshot,
        );
        assert!(!snapshot.toolbar.notifications_open);
        assert_eq!(snapshot.toolbar.unread_notifications, 0);
        assert!(matches!(state.stack().top(), AppScreen::Menu(_)));
    }

    #[test]
    fn notices_fall_into_the_categories_the_chips_show() {
        use NotificationGroup as G;
        assert_eq!(group(import::TOAST_SCREENSHOT_SAVED), G::Screenshots);
        assert_eq!(group(import::TOAST_SCREENSHOT_FAILED), G::Screenshots);
        assert_eq!(group(import::TOAST_IMPORT_FAILED), G::Import);
        assert_eq!(group(1), G::Import);
        assert_eq!(group(import::TOAST_LAYOUT_IMPORTED), G::Import);
        assert_eq!(group(slam_ui::toast::REPLAY_SAVED), G::System);
        assert_eq!(group(import::TOAST_SKIN), G::System);
        assert_eq!(group(updates::TOAST_AVAILABLE), G::System);
    }

    #[test]
    fn arrows_and_chips_change_the_category_of_the_open_centre() {
        use slam_ui::notifications::NotificationFilter;
        let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0);
        let mut snapshot = ShellSnapshot::default();
        state.show_notice(import::TOAST_PINNED, 1);
        state.toggle_notifications(100_000_000);
        let key = |scancode| InputEvent {
            time_ns: 0,
            kind: InputKind::Key {
                scancode,
                down: true,
            },
        };
        state.tick(
            200_000_000,
            &[key(KEY_RIGHT), key(KEY_RIGHT)],
            &mut snapshot,
        );
        assert_eq!(
            snapshot.notifications_frame.filter,
            NotificationFilter::Screenshots
        );
        state.tick(900_000_000, &[key(KEY_LEFT)], &mut snapshot);
        assert_eq!(
            snapshot.notifications_frame.filter,
            NotificationFilter::Downloads
        );
    }

    #[test]
    fn the_toolbar_badge_appears_and_retains_its_count_while_read_notices_fade() {
        let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0);
        let mut snapshot = ShellSnapshot::default();
        state.show_notice(import::TOAST_PINNED, 1);
        state.tick(1, &[], &mut snapshot);
        assert_eq!(snapshot.toolbar.unread_notifications, 1);
        assert_eq!(snapshot.toolbar.notification_badge.unwrap().opacity, 0.0);
        state.tick(300_000_000, &[], &mut snapshot);
        assert_eq!(snapshot.toolbar.notification_badge.unwrap().opacity, 1.0);
        state.notifications.history.read_all();
        state.tick(400_000_000, &[], &mut snapshot);
        assert_eq!(snapshot.toolbar.unread_notifications, 0);
        assert_eq!(snapshot.toolbar.notification_badge.unwrap().count, 1);
        assert_eq!(snapshot.toolbar.notification_badge.unwrap().opacity, 1.0);
        state.tick(700_000_000, &[], &mut snapshot);
        assert_eq!(snapshot.toolbar.notification_badge.unwrap().opacity, 0.0);
    }

    #[test]
    fn new_notices_in_the_open_centre_do_not_flash_a_leaving_toast() {
        let mut state = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0);
        let mut snapshot = ShellSnapshot::default();
        state.show_notice(import::TOAST_PINNED, 1);
        state.toggle_notifications(100_000_000);
        state.show_notice(import::TOAST_UNPINNED, 200_000_000);
        state.tick(200_000_000, &[], &mut snapshot);
        assert!(snapshot.notifications_frame.open);
        assert!(!snapshot.toast.visible);
        assert_eq!(snapshot.toast.since_ns, 0);
        assert_eq!(snapshot.notifications.as_ref().unwrap().items().count(), 2);
    }

    #[test]
    fn swiping_the_toast_and_panel_removes_only_the_selected_history_record() {
        let theme = Theme::default().with_animations(slam_ui::theme::Animations::Off, 1.0);
        let mut state = ShellState::new(theme, 1280.0, 720.0, 1.0);
        let mut snapshot = ShellSnapshot::default();
        state.show_notice(import::TOAST_PINNED, 1);
        let first = state.notifications.toast_id;
        state.show_dynamic_notice(import::TOAST_SKIN, "A new skin".into(), 2);
        let second = state.notifications.toast_id;
        let layout = state.toast_layout();
        let [x, y] = layout.rect.centre();
        let pointer = |x, y| InputEvent {
            time_ns: 0,
            kind: InputKind::MouseMove { x, y },
        };
        let button = |down| InputEvent {
            time_ns: 0,
            kind: InputKind::MouseButton {
                button: MouseButton::Left,
                down,
            },
        };
        state.tick(500_000_000, &[pointer(x, y), button(true)], &mut snapshot);
        assert!(snapshot.toast.visible);
        state.tick(
            600_000_000,
            &[pointer(x + layout.rect.width * 0.4, y), button(false)],
            &mut snapshot,
        );
        assert!(!snapshot.toast.visible);
        assert!(state.notifications.history.get(first).is_some());
        assert!(state.notifications.history.get(second).is_none());
        assert_eq!(snapshot.toolbar.unread_notifications, 1);

        state.show_notice(import::TOAST_UNPINNED, 700_000_000);
        let third = state.notifications.toast_id;
        state.toggle_notifications(800_000_000);
        state.tick(1_500_000_000, &[], &mut snapshot);
        let content = snapshot.notifications.as_ref().unwrap();
        // Locate a point on the actual prepared card; its layout may wrap at any zoom.
        let point = (50..650)
            .step_by(5)
            .find_map(|y| {
                (880..1240).step_by(5).find_map(|x| {
                    (state.notifications.panel.press(
                        x as f32,
                        y as f32,
                        content,
                        1_500_000_000,
                        &state.theme,
                    ) == NotificationAction::Open(third))
                    .then_some([x as f32, y as f32])
                })
            })
            .expect("visible history card");
        state.tick(
            1_600_000_000,
            &[pointer(point[0], point[1]), button(true)],
            &mut snapshot,
        );
        assert!(state.notifications.history.get(third).is_some());
        state.tick(
            1_700_000_000,
            &[pointer(point[0] + 140.0, point[1]), button(false)],
            &mut snapshot,
        );
        state.tick(2_000_000_000, &[], &mut snapshot);
        assert!(state.notifications.history.get(third).is_none());
        assert!(state.notifications.history.get(first).is_some());
        assert!(
            snapshot
                .notifications
                .as_ref()
                .unwrap()
                .items()
                .all(|item| item.id != third)
        );
    }
}
