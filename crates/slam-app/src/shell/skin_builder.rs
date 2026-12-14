//! The skin builder screen on the update thread (ADR-0193): its input, the requests it
//! sends to the `slam-skin-builder` thread and the state that comes back.

use std::sync::Arc;

use slam_skin::profile::ElementSource;
use slam_ui::screen::Nav;
use slam_ui::settings_screen::SettingsInput;
use slam_ui::skin_builder::{BuilderEvent, Preview as UiPreview, SkinBuilder, SourceChoice};

use super::{AppScreen, ScreenInput, ShellState, settings_input};
use crate::skin_builder::{BuilderState, Failure, Preview, Reply, Request};

/// The images of the two previews, for the draw thread to resolve.
pub type PreviewImages = [Option<crate::menu_cursor::SkinImage>; 2];

/// The update side's view of the builder: the last state from the thread and the previews
/// whose textures it holds.
#[derive(Default)]
pub struct BuilderSide {
    pub(super) state: BuilderState,
    pub(super) now: Option<Preview>,
    pub(super) candidate: Option<Preview>,
    /// The element shown, for the requests that name it.
    pub(super) shown: Option<&'static str>,
}

/// The thread's source of a screen choice; `None` when the skin is no longer listed.
fn source_of(choice: SourceChoice, skins: &[String]) -> Option<ElementSource> {
    Some(match choice {
        SourceChoice::Default => ElementSource::Default,
        SourceChoice::Files => ElementSource::Files,
        SourceChoice::Skin(i) => ElementSource::Skin(skins.get(i)?.clone()),
    })
}

/// The screen choice of a source; `None` for a skin missing from `skins`.
fn choice_of(source: &ElementSource, skins: &[String]) -> Option<SourceChoice> {
    Some(match source {
        ElementSource::Default => SourceChoice::Default,
        ElementSource::Files => SourceChoice::Files,
        ElementSource::Skin(name) => SourceChoice::Skin(skins.iter().position(|s| s == name)?),
    })
}

fn ui_preview(preview: Option<&Preview>) -> UiPreview {
    match preview {
        None | Some(Preview::None) => UiPreview::None,
        // The draw thread puts the texture in once it is uploaded.
        Some(Preview::Image(_)) => UiPreview::Pending,
        Some(Preview::Sample(_)) => UiPreview::Sample,
    }
}

impl ShellState {
    /// A shell whose settings list `profiles` in the skin profile row (ADR-0193).
    pub fn with_profiles(mut self, profiles: Vec<String>) -> ShellState {
        self.rows.set_profiles(profiles);
        self.measure_pin_menu();
        self
    }

    /// Opens the skin builder over the screen shown (ADR-0193). Not over a play: its
    /// profile row applies there. Allocates, as a navigation.
    pub(super) fn open_skin_builder(&mut self, now_ns: u64) {
        if self.playing() || matches!(self.stack.top(), AppScreen::SkinBuilder(_)) {
            return;
        }
        self.close_settings(now_ns);
        let Some(dirs) = crate::settings::Dirs::detect() else {
            tracing::warn!("skin builder: no data folder");
            return;
        };
        let mut builder = SkinBuilder::new();
        builder.set_hold_ns((self.settings.gameplay.hold_to_confirm_ms * 1e6) as u64);
        self.builder = BuilderSide::default();
        self.builder_link.send(Request::Open {
            profiles_dir: dirs.skin_profiles(),
            songs: self.settings.paths.songs.clone(),
            skin: self.settings.skin.name.clone(),
            selected: self.settings.skin.profile.clone(),
        });
        self.stack
            .navigate(Nav::Push(AppScreen::SkinBuilder(Box::new(builder))), now_ns);
    }

    /// The builder's input; the navigation it asks for.
    pub(super) fn builder_input(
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
        let layout = self.builder_layout;
        let AppScreen::SkinBuilder(builder) = self.stack.top_mut() else {
            return None;
        };
        let event = builder.input(input, &layout, now_ns)?;
        self.builder_event(event)
    }

    /// Text typed while the builder renames a profile.
    pub(super) fn builder_type(&mut self, text: &str, now_ns: u64) {
        let layout = self.builder_layout;
        let AppScreen::SkinBuilder(builder) = self.stack.top_mut() else {
            return;
        };
        for c in text.chars() {
            let _ = builder.input(SettingsInput::Type(c), &layout, now_ns);
        }
    }

    fn builder_event(&mut self, event: BuilderEvent) -> Option<Nav<AppScreen>> {
        let skins = Arc::clone(&self.builder.state.skins);
        let request = match event {
            BuilderEvent::Back => {
                self.leave_skin_builder();
                return Some(Nav::Pop);
            }
            BuilderEvent::SelectProfile(i) => {
                Request::Select(self.builder.state.profiles.get(i)?.clone())
            }
            BuilderEvent::SaveAsSkin => Request::SaveAsSkin,
            BuilderEvent::NewProfile => {
                let stem = self.localizer.as_ref().map_or_else(
                    || "Profile".to_owned(),
                    |l| l.format("skin-builder-default-name", None).into_owned(),
                );
                Request::New {
                    stem,
                    base: self.settings.skin.name.clone(),
                }
            }
            BuilderEvent::Rename(name) => Request::Rename(name),
            BuilderEvent::DeleteProfile => Request::Delete,
            BuilderEvent::ElementShown(id) => {
                self.builder.shown = Some(id);
                self.retire_previews(true, true);
                Request::Show(id)
            }
            BuilderEvent::Candidate(choice) => {
                let element = self.builder.shown?;
                let source = match choice {
                    None => None,
                    Some(choice) => Some(source_of(choice, &skins)?),
                };
                self.retire_previews(false, true);
                Request::Candidate {
                    element,
                    source: Some(source),
                }
            }
            BuilderEvent::SetSource { element, source } => {
                let source = match source {
                    None => None,
                    Some(choice) => Some(source_of(choice, &skins)?),
                };
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                Request::SetSource { element, source }
            }
            // No path plays a file from the update thread yet (ADR-0193).
            BuilderEvent::PlaySample(_) => return None,
        };
        self.builder_link.send(request);
        None
    }

    /// Lets go of the previews' textures (once the draw thread no longer shows them).
    fn retire_previews(&mut self, now: bool, candidate: bool) {
        for (take, slot) in [
            (now, &mut self.builder.now),
            (candidate, &mut self.builder.candidate),
        ] {
            if take && let Some(preview) = slot.take() {
                self.builder_link.retire(&preview);
            }
        }
    }

    /// The builder goes: its previews and the thread's skin cache too.
    fn leave_skin_builder(&mut self) {
        self.retire_previews(true, true);
        self.builder.shown = None;
        self.builder_link.send(Request::Close);
    }

    /// A file dropped while the builder is shown becomes the shown element's own file
    /// (ADR-0193); `false` when the builder is not shown or the file is not an image or a
    /// sample, so that it is imported as usual.
    pub(super) fn builder_drop(&mut self, path: &std::path::Path) -> bool {
        if !matches!(self.stack.top(), AppScreen::SkinBuilder(_)) {
            return false;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(
            ext.as_deref(),
            Some("png" | "jpg" | "jpeg" | "wav" | "ogg" | "mp3")
        ) {
            return false;
        }
        if let (Some(element), Some(_)) = (self.builder.shown, &self.builder.state.open) {
            self.builder_link.send(Request::AddFile {
                element,
                path: path.to_path_buf(),
            });
        }
        true
    }

    /// Takes what the thread answered and the screen's own timed events. Allocates only
    /// when an answer comes (on the player's actions).
    pub(super) fn tick_skin_builder(&mut self, now_ns: u64) -> u32 {
        let seq = self.builder_link.tick();
        while let Some(reply) = self.builder_link.poll() {
            match reply {
                Reply::State(state) => self.take_builder_state(*state),
                Reply::Profiles(profiles) => self.take_profile_list(&profiles),
                Reply::Saved(folder) => {
                    use slam_ui::skin_builder::{NameBuf, Notice};
                    let notice = match &folder {
                        Some(name) => Notice::Saved(NameBuf::from_text(name)),
                        None => Notice::SaveFailed,
                    };
                    if let AppScreen::SkinBuilder(builder) = self.stack.top_mut() {
                        builder.set_notice(Some(notice));
                    }
                    // The settings' skin row lists the new folder (ADR-0194).
                    if folder.is_some()
                        && let Some(songs) = &mut self.songs
                    {
                        songs.rescan();
                    }
                }
                Reply::Now(preview) => {
                    self.retire_previews(true, false);
                    self.builder.now = Some(preview);
                }
                Reply::Candidate(preview) => {
                    self.retire_previews(false, true);
                    self.builder.candidate = Some(preview);
                }
                Reply::Failed(failure) => {
                    if let AppScreen::SkinBuilder(builder) = self.stack.top_mut() {
                        builder.set_name_taken(failure == Failure::NameTaken);
                    }
                }
            }
            if let AppScreen::SkinBuilder(builder) = self.stack.top_mut() {
                builder.set_previews(
                    ui_preview(self.builder.now.as_ref()),
                    ui_preview(self.builder.candidate.as_ref()),
                );
            }
        }
        let event = match self.stack.top_mut() {
            AppScreen::SkinBuilder(builder) => builder.poll(now_ns),
            _ => None,
        };
        if let Some(event) = event {
            let _ = self.builder_event(event);
        }
        seq
    }

    fn take_builder_state(&mut self, state: BuilderState) {
        // The open profile is the one plays use (ADR-0193).
        let open = state.open.as_ref().map(|(name, _)| name.clone());
        if *state.profiles != *self.rows.profiles() {
            self.rows.set_profiles(state.profiles.to_vec());
            self.measure_pin_menu();
        }
        if open != self.settings.skin.profile {
            self.settings.skin.profile = open;
            self.save_request = Some(Box::new(self.settings.clone()));
        }
        if let AppScreen::SkinBuilder(builder) = self.stack.top_mut() {
            let profiles_changed = !Arc::ptr_eq(&state.profiles, &self.builder.state.profiles)
                && (*state.profiles != *self.builder.state.profiles
                    || state.selected() != self.builder.state.selected());
            builder.set_skins(Arc::clone(&state.skins));
            if profiles_changed || self.builder.state.open.is_none() {
                builder.set_profiles(Arc::clone(&state.profiles), state.selected());
            }
            let base = state
                .open
                .as_ref()
                .and_then(|(_, p)| p.base.as_deref())
                .map(Arc::from);
            builder.set_base_name(base);
            builder.clear_sources();
            if let Some((_, profile)) = &state.open {
                for (id, source) in &profile.overrides {
                    if let Some(choice) = choice_of(source, &state.skins) {
                        builder.set_source(id, Some(choice));
                    }
                }
            }
            builder.set_files_available(state.files_available);
            builder.set_name_taken(false);
        }
        self.builder.state = state;
    }

    /// Takes the presets of the skin the settings show (ADR-0194).
    fn take_profile_list(&mut self, profiles: &[String]) {
        self.rows.set_profiles(profiles.to_vec());
        self.measure_pin_menu();
        if let Some(panel) = &mut self.panel {
            let settings = self.editing.as_ref().unwrap_or(&self.settings);
            let (options, selected) = self.rows.profile_choice(settings);
            panel
                .screen
                .set_dropdown(super::rows::profile_row(), options, selected);
        }
    }

    /// Asks for the presets of the skin `skin` (ADR-0194): the settings' skin row changed.
    pub(super) fn list_presets_for(&mut self, skin: Option<String>) {
        if let Some(dirs) = crate::settings::Dirs::detect() {
            self.builder_link.send(Request::ListFor {
                profiles_dir: dirs.skin_profiles(),
                skin,
            });
        }
    }

    /// The previews' images, for the snapshot.
    pub(super) fn builder_images(&self) -> PreviewImages {
        let image = |p: &Option<Preview>| match p {
            Some(Preview::Image(image)) => Some(*image),
            _ => None,
        };
        [image(&self.builder.now), image(&self.builder.candidate)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_and_choices_map_both_ways() {
        let skins = ["A".to_owned(), "B".to_owned()];
        for (choice, source) in [
            (SourceChoice::Default, ElementSource::Default),
            (SourceChoice::Files, ElementSource::Files),
            (SourceChoice::Skin(1), ElementSource::Skin("B".into())),
        ] {
            assert_eq!(source_of(choice, &skins), Some(source.clone()));
            assert_eq!(choice_of(&source, &skins), Some(choice));
        }
        assert_eq!(source_of(SourceChoice::Skin(5), &skins), None);
        assert_eq!(choice_of(&ElementSource::Skin("Gone".into()), &skins), None);
    }
}
