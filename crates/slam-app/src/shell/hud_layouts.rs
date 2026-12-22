//! The HUD layouts screen on the update thread (ADR-0195): its input, the requests it sends
//! to the `slam-hud-layouts` thread and the list that comes back.

use std::sync::Arc;

use slam_ui::hud_layout::Builtin;
use slam_ui::hud_layouts_screen::{LayoutRow, LayoutsEvent, LayoutsScreen, Message};
use slam_ui::i18n::FluentArgs;
use slam_ui::results::ResultsPlacement;
use slam_ui::screen::Nav;
use slam_ui::settings_screen::SettingsInput;

use super::{AppScreen, ScreenInput, ShellState, rows, settings_input};
use crate::hud_layouts::worker::{Reply, Request};
use crate::hud_layouts::{LayoutEntry, LayoutId, unique_copy_name};

/// The layout the settings fall back to when the active one goes.
const FALLBACK: &str = "builtin:stable";

/// The layout that follows the skin's own one (ADR-0252).
const FROM_SKIN: &str = "builtin:skin";

/// The update side's view of the layouts: the last list from the thread.
#[derive(Default)]
pub struct LayoutsSide {
    pub(super) entries: Vec<LayoutEntry>,
    /// The layout a delete request is out for.
    deleting: Option<LayoutId>,
    /// The skin whose lazer layout the toast offers (ADR-0198).
    lazer_offer: Option<String>,
    /// The layout whose results section was asked for (ADR-0199).
    results_for: Option<String>,
    /// Where the active layout puts the results screen's parts.
    pub(super) results_placement: ResultsPlacement,
}

impl ShellState {
    /// A shell whose layouts thread is `link` (ADR-0195); asks it for the list at once.
    pub fn with_layouts_link(
        mut self,
        link: crate::hud_layouts::worker::LayoutsLink,
    ) -> ShellState {
        self.layouts_link = link;
        self.layouts_link.send(Request::List);
        self
    }

    /// The name a layout is shown by.
    fn layout_title(&self, entry: &LayoutEntry) -> String {
        match (Builtin::from_id(entry.id.as_str()), &self.localizer) {
            (Some(builtin), Some(l)) => l
                .format(rows::builtin_layout_key(builtin), None)
                .into_owned(),
            _ => entry.name.clone(),
        }
    }

    /// The rows of the screen and the active one: the layout in the settings, or the stable
    /// one when it is not listed (the play falls back to it too).
    fn layout_rows(&self) -> (Arc<[LayoutRow]>, Option<usize>) {
        let rows: Arc<[LayoutRow]> = self
            .layouts
            .entries
            .iter()
            .map(|e| LayoutRow {
                name: self.layout_title(e),
                builtin: e.builtin,
            })
            .collect();
        let id = self.settings.hud.layout.as_str();
        let entries = &self.layouts.entries;
        let active = entries
            .iter()
            .position(|e| e.id.as_str() == id)
            .or_else(|| entries.iter().position(|e| e.id.as_str() == FALLBACK));
        (rows, active)
    }

    /// Opens the HUD layouts screen over the screen shown. Not over a play: its layout row
    /// applies there. Allocates, as a navigation.
    pub(super) fn open_hud_layouts(&mut self, now_ns: u64) {
        if self.playing() || matches!(self.stack.top(), AppScreen::HudLayouts(_)) {
            return;
        }
        self.close_settings(now_ns);
        let mut screen = LayoutsScreen::new();
        screen.set_hold_ns((self.settings.gameplay.hold_to_confirm_ms * 1e6) as u64);
        let (rows, active) = self.layout_rows();
        let selected = active.unwrap_or(0);
        screen.set_rows(rows, active, selected);
        // The disk may have changed since the last list.
        self.layouts_link.send(Request::List);
        self.stack
            .navigate(Nav::Push(AppScreen::HudLayouts(Box::new(screen))), now_ns);
    }

    /// The screen's input; the navigation it asks for.
    pub(super) fn layouts_input(
        &mut self,
        input: ScreenInput,
        now_ns: u64,
    ) -> Option<Nav<AppScreen>> {
        // The Delete key would start the delete hold, but its release does not reach the
        // screen: deleting is by the pointer only.
        if matches!(input, ScreenInput::Clear) {
            return None;
        }
        let input = settings_input(input)?;
        let layout = self.layouts_layout;
        let AppScreen::HudLayouts(screen) = self.stack.top_mut() else {
            return None;
        };
        let event = screen.input(input, &layout, now_ns)?;
        self.layouts_event(event)
    }

    /// Text typed while the screen renames a layout.
    pub(super) fn layouts_type(&mut self, text: &str, now_ns: u64) {
        let layout = self.layouts_layout;
        let AppScreen::HudLayouts(screen) = self.stack.top_mut() else {
            return;
        };
        for c in text.chars() {
            let _ = screen.input(SettingsInput::Type(c), &layout, now_ns);
        }
    }

    /// The name of a copy of `name`: "<name> (copy)", numbered when taken.
    fn copy_name(&self, name: &str, taken: &[String]) -> String {
        let format = |number: Option<u32>| -> String {
            let Some(l) = &self.localizer else {
                return match number {
                    None => format!("{name} (copy)"),
                    Some(n) => format!("{name} (copy {n})"),
                };
            };
            let mut args = FluentArgs::new();
            args.set("name", name);
            match number {
                None => l.format("hud-layouts-copy", Some(&args)).into_owned(),
                Some(n) => {
                    args.set("number", n);
                    l.format("hud-layouts-copy-numbered", Some(&args))
                        .into_owned()
                }
            }
        };
        unique_copy_name(format, |candidate| {
            let lower = candidate.to_lowercase();
            taken.contains(&lower)
        })
    }

    fn layouts_event(&mut self, event: LayoutsEvent) -> Option<Nav<AppScreen>> {
        match event {
            LayoutsEvent::Back => return Some(Nav::Pop),
            LayoutsEvent::Activate(i) => {
                let id = self.layouts.entries.get(i)?.id.as_str().to_owned();
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.set_active_layout(id);
                let (_, active) = self.layout_rows();
                if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                    screen.set_active(active);
                }
            }
            LayoutsEvent::Duplicate(i) => {
                let from = self.layouts.entries.get(i)?.id.clone();
                let AppScreen::HudLayouts(screen) = self.stack.top() else {
                    return None;
                };
                let rows = screen.rows();
                let name = rows.get(i)?.name.clone();
                let taken: Vec<String> = rows.iter().map(|r| r.name.to_lowercase()).collect();
                let name = self.copy_name(&name, &taken);
                let skin = self.layout_skin().map(|(dir, _)| dir);
                self.layouts_link
                    .send(Request::Duplicate { from, name, skin });
            }
            LayoutsEvent::Rename(i, name) => {
                let id = self.layouts.entries.get(i)?.id.clone();
                self.layouts_link.send(Request::Rename { id, name });
            }
            LayoutsEvent::Export(i) => {
                let entry = self.layouts.entries.get(i)?;
                let (id, title) = (entry.id.clone(), self.layout_title(entry));
                let skin = self.layout_skin().map(|(dir, _)| dir);
                self.layouts_link.send(Request::Export { id, title, skin });
            }
            LayoutsEvent::Delete(i) => {
                let id = self.layouts.entries.get(i)?.id.clone();
                self.layouts.deleting = Some(id.clone());
                self.layouts_link.send(Request::Delete(id));
            }
        }
        None
    }

    /// The folder and name of the skin the settings choose, the open panel's draft first.
    fn layout_skin(&self) -> Option<(std::path::PathBuf, String)> {
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let skin = settings.skin.name.clone()?;
        let dir = crate::settings::skins::skin_path(settings.paths.songs.as_deref(), Some(&skin))?;
        Some((dir, skin))
    }

    /// Asks the layouts thread whether the skin just chosen in the settings has a lazer HUD
    /// layout to offer (ADR-0198), unless the active layout follows the skin's already. On
    /// the player's action only.
    pub(super) fn offer_lazer_layout(&mut self) {
        self.layouts.lazer_offer = None;
        self.notifications.invalidate();
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        if settings.hud.layout == FROM_SKIN {
            return;
        }
        let Some((dir, skin)) = self.layout_skin() else {
            return;
        };
        self.layouts_link.send(Request::OfferLazer { dir, skin });
    }

    pub(super) fn notification_layout_offer(&self) -> bool {
        self.layouts
            .lazer_offer
            .as_ref()
            .is_some_and(|skin| self.can_offer_layout_of(skin))
    }

    /// Whether `skin` is still the one chosen and the layout does not follow it already.
    fn can_offer_layout_of(&self, skin: &str) -> bool {
        let settings = self.live_settings();
        settings.skin.name.as_deref() == Some(skin) && settings.hud.layout != FROM_SKIN
    }

    /// A press on the offer toast: the layout follows the skin's from now on (ADR-0252).
    /// Returns whether there was an offer.
    pub(super) fn accept_lazer_offer(&mut self) -> bool {
        if self.layouts.lazer_offer.take().is_none() {
            return false;
        }
        if let Some(editing) = &mut self.editing {
            editing.hud.layout = FROM_SKIN.to_owned();
        }
        self.set_active_layout(FROM_SKIN.to_owned());
        // A play that is on takes it too.
        self.settings_changed = true;
        self.show_active_layout();
        let (_, active) = self.layout_rows();
        if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
            screen.set_active(active);
        }
        true
    }

    /// Makes `id` the layout of the settings and saves them.
    fn set_active_layout(&mut self, id: String) {
        if self.settings.hud.layout != id {
            self.settings.hud.layout = id;
            self.save_request = Some(Box::new(self.settings.clone()));
        }
    }

    /// Takes what the thread answered and the screen's own timed events. Allocates only
    /// when an answer comes (on the player's actions).
    pub(super) fn tick_hud_layouts(&mut self, now_ns: u64) {
        self.follow_results_section();
        while let Some(reply) = self.layouts_link.poll() {
            match reply {
                // Only while the layout is still the active one.
                Reply::Results { id, section } => {
                    if self.layouts.results_for.as_deref() == Some(id.as_str()) {
                        self.set_results_placement(ResultsPlacement::from_section(&section));
                    }
                }
                // A press on the toast shows the file (ADR-0197).
                Reply::Exported(path) => {
                    self.show_file_notice(
                        crate::import::TOAST_LAYOUT_EXPORTED,
                        None,
                        path,
                        false,
                        now_ns,
                    );
                }
                Reply::Listed { entries, select } => self.take_layout_list(entries, select),
                // Offered only while the skin is still the one chosen (ADR-0198).
                Reply::LazerOffer { skin } => {
                    if self.can_offer_layout_of(&skin) {
                        self.layouts.lazer_offer = Some(skin);
                        self.show_notice(crate::import::TOAST_LAYOUT_OFFER, now_ns);
                    }
                }
                Reply::NoLazerLayout => {}
                Reply::NameTaken => {
                    if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                        screen.set_message(Some(Message::NameTaken));
                    }
                }
                Reply::Failed => {
                    self.layouts.deleting = None;
                    if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                        screen.set_message(Some(Message::Failed));
                    }
                }
            }
        }
        let event = match self.stack.top_mut() {
            AppScreen::HudLayouts(screen) => screen.poll(now_ns),
            _ => None,
        };
        if let Some(event) = event {
            let _ = self.layouts_event(event);
        }
    }

    /// Asks for the results section of the active layout once it changes (ADR-0199): a
    /// built-in one at once, the player's own from the layouts thread. Allocates only then.
    pub(super) fn follow_results_section(&mut self) {
        let active = self.live_settings().hud.layout.as_str();
        if self.layouts.results_for.as_deref() == Some(active) {
            return;
        }
        let active = active.to_owned();
        match LayoutId::parse(&active) {
            Some(id) if id.builtin().is_none() && self.layouts_link.is_running() => {
                self.layouts_link.send(Request::Results(id));
            }
            _ => {
                let section = crate::hud_layouts::migrate::resolve(None, &active).results;
                self.set_results_placement(ResultsPlacement::from_section(&section));
            }
        }
        self.layouts.results_for = Some(active);
    }

    fn set_results_placement(&mut self, placement: ResultsPlacement) {
        if self.layouts.results_placement != placement {
            self.layouts.results_placement = placement;
            self.lay_out_results();
        }
    }

    /// Shows the settings' layout in the open panel's row.
    fn show_active_layout(&mut self) {
        if let Some(panel) = &mut self.panel {
            let settings = self.editing.as_ref().unwrap_or(&self.settings);
            let (options, selected) = self.rows.layout_choice(settings);
            panel
                .screen
                .set_dropdown(rows::layout_row(), options, selected);
        }
    }

    fn take_layout_list(&mut self, entries: Vec<LayoutEntry>, select: Option<LayoutId>) {
        // A deleted layout in use is replaced by the stable one (ADR-0195).
        if let Some(gone) = self.layouts.deleting.take()
            && !entries.iter().any(|e| e.id == gone)
            && self.settings.hud.layout == gone.as_str()
        {
            self.set_active_layout(FALLBACK.to_owned());
        }
        let own: Vec<(String, String)> = entries
            .iter()
            .filter(|e| !e.builtin)
            .map(|e| (e.id.as_str().to_owned(), e.name.clone()))
            .collect();
        self.layouts.entries = entries;
        self.rows.set_layouts(own);
        self.measure_pin_menu();
        self.show_active_layout();
        let (rows, active) = self.layout_rows();
        let selected = select
            .and_then(|id| self.layouts.entries.iter().position(|e| e.id == id))
            .or_else(|| match self.stack.top() {
                AppScreen::HudLayouts(screen) => Some(screen.selected()),
                _ => None,
            });
        if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
            screen.set_rows(rows, active, selected.unwrap_or(0));
        }
    }
}

#[cfg(test)]
mod tests;
