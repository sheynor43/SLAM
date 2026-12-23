//! The skin builder screen on the update thread (ADR-0193): its input, the requests it
//! sends to the `slam-skin-builder` thread and the state that comes back.

use std::sync::Arc;

use slam_skin::profile::ElementSource;
use slam_ui::screen::Nav;
use slam_ui::settings_screen::SettingsInput;
use slam_ui::skin_builder::{
    BuilderEvent, PlayPicture, Preview as UiPreview, SkinBuilder, SourceChoice, Thumb, ThumbShows,
    Thumbs,
};

use super::{AppScreen, ScreenInput, ShellState, settings_input};
use crate::skin_builder::{BuilderState, Failure, Preview, Reply, Request, ThumbKey};

/// The images of the two previews, for the draw thread to resolve.
pub type PreviewImages = [Option<crate::menu_cursor::SkinImage>; 2];

/// A small picture of the lists: asked for, or there with the source's own files.
struct HeldThumb {
    key: ThumbKey,
    shown: Option<(Preview, Arc<str>)>,
}

/// The update side's view of the builder: the last state from the thread and the previews
/// whose textures it holds.
#[derive(Default)]
pub struct BuilderSide {
    pub(super) state: BuilderState,
    pub(super) now: Option<Preview>,
    pub(super) candidate: Option<Preview>,
    /// The element shown, for the requests that name it.
    pub(super) shown: Option<&'static str>,
    /// Goes up when the open profile or its files change otherwise than by a source.
    epoch: u32,
    /// Goes up with every change of the profile, for the play's picture.
    revision: u64,
    thumbs: Vec<HeldThumb>,
    /// What the small pictures were last listed for.
    listed: u64,
    /// The images of [`slam_ui::skin_builder::Thumbs`], by their number.
    pub(super) images: Arc<[crate::menu_cursor::SkinImage]>,
    /// The revision and the beatmap of the play's picture asked for.
    picture_of: Option<u64>,
}

impl BuilderSide {
    /// Another beatmap: the picture is asked for anew.
    pub(super) fn forget_picture(&mut self) {
        self.picture_of = None;
    }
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
        if let Some(l) = &self.localizer {
            let names = slam_skin::registry::ELEMENTS
                .iter()
                .map(|e| {
                    l.format(&format!("skin-element-{}", e.id), None)
                        .into_owned()
                })
                .collect();
            builder.set_element_names(names);
        }
        self.builder = BuilderSide::default();
        self.builder_link.send(Request::Open {
            profiles_dir: dirs.skin_profiles(),
            songs: self.settings.paths.songs.clone(),
            skin: self.settings.skin.name.clone(),
            selected: self.settings.skin.profile.clone(),
        });
        let screen = AppScreen::SkinBuilder(Box::new(builder));
        self.navigate_screens(Nav::Push(screen), now_ns);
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
        self.ui_sounds.push(crate::menu_sounds::MenuSound::Type);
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
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                Request::Select(self.builder.state.profiles.get(i)?.clone())
            }
            BuilderEvent::SaveAsSkin => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                Request::SaveAsSkin
            }
            BuilderEvent::NewProfile => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                let stem = self.localizer.as_ref().map_or_else(
                    || "Profile".to_owned(),
                    |l| l.format("skin-builder-default-name", None).into_owned(),
                );
                Request::New {
                    stem,
                    base: self.settings.skin.name.clone(),
                }
            }
            BuilderEvent::Rename(name) => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                Request::Rename(name)
            }
            BuilderEvent::DeleteProfile => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::HoldDone);
                Request::Delete
            }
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
                self.builder_link
                    .send(Request::SetSource { element, source });
                // The current source is another one now.
                Request::Show(element)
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
        for thumb in std::mem::take(&mut self.builder.thumbs) {
            if let Some((preview, _)) = thumb.shown {
                self.builder_link.retire(&preview);
            }
        }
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
                Reply::Thumb(thumb) => {
                    let (key, preview, files) = *thumb;
                    match self.builder.thumbs.iter_mut().find(|t| t.key == key) {
                        Some(held) if held.shown.is_none() => held.shown = Some((preview, files)),
                        // Scrolled away meanwhile.
                        _ => self.builder_link.retire(&preview),
                    }
                    self.builder.listed = 0;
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
                    // Until another source is looked at, the current one is chosen.
                    ui_preview(
                        self.builder
                            .candidate
                            .as_ref()
                            .or(self.builder.now.as_ref()),
                    ),
                );
            }
        }
        self.follow_thumbs();
        let event = match self.stack.top_mut() {
            AppScreen::SkinBuilder(builder) => builder.poll(now_ns),
            _ => None,
        };
        if let Some(event) = event {
            let _ = self.builder_event(event);
        }
        seq
    }

    /// Asks for the small pictures of the rows in view and lets those out of it go.
    /// Allocates only when the rows or the profile change.
    fn follow_thumbs(&mut self) {
        let layout = self.builder_layout;
        let AppScreen::SkinBuilder(screen) = self.stack.top() else {
            return;
        };
        if !screen.has_profile() {
            return;
        }
        let shown = screen.shown().map(|e| e.id);
        // FNV over what the pictures depend on.
        let mut seen = 0xcbf2_9ce4_8422_2325u64;
        let mut note = |v: u64| seen = (seen ^ (v + 1)).wrapping_mul(0x100_0000_01b3);
        let (elements, sources) = screen.in_view(&layout);
        elements.for_each(|i| note(i as u64));
        note(u64::MAX - 1);
        sources.for_each(|i| note(i as u64));
        note(self.builder.revision);
        shown
            .into_iter()
            .flat_map(str::bytes)
            .for_each(|b| note(b.into()));
        let seen = seen.max(1);
        if self.builder.listed == seen {
            return;
        }
        self.builder.listed = seen;

        let epoch = self.builder.epoch;
        let state = &self.builder.state;
        let own = |id: &str| {
            let (_, profile) = state.open.as_ref()?;
            profile.source(id).cloned()
        };
        let (elements, sources) = screen.in_view(&layout);
        let elements: Vec<(usize, ThumbKey)> = elements
            .map(|i| {
                let element = slam_skin::registry::ELEMENTS[i].id;
                let source = own(element);
                (
                    i,
                    ThumbKey {
                        element,
                        source,
                        epoch,
                    },
                )
            })
            .collect();
        let sources: Vec<(usize, ThumbKey)> = sources
            .filter_map(|entry| {
                let source = match screen.choice_at(entry) {
                    None => None,
                    Some(choice) => Some(source_of(choice, &state.skins)?),
                };
                let key = ThumbKey {
                    element: shown?,
                    source,
                    epoch,
                };
                Some((entry, key))
            })
            .collect();
        let wanted = || elements.iter().chain(&sources).map(|(_, key)| key);

        let mut kept = Vec::with_capacity(self.builder.thumbs.len());
        for held in std::mem::take(&mut self.builder.thumbs) {
            if wanted().any(|key| *key == held.key) {
                kept.push(held);
            } else if let Some((preview, _)) = &held.shown {
                self.builder_link.retire(preview);
            }
        }
        let mut missing: Vec<ThumbKey> = Vec::new();
        for key in wanted() {
            let room = kept.len() < crate::skin_builder::MAX_THUMBS;
            if room && !kept.iter().any(|t| t.key == *key) {
                kept.push(HeldThumb {
                    key: key.clone(),
                    shown: None,
                });
                missing.push(key.clone());
            }
        }
        let mut images = Vec::new();
        let mut thumbs = Thumbs::default();
        let lists = [
            (&elements, &mut thumbs.elements),
            (&sources, &mut thumbs.sources),
        ];
        for (keys, out) in lists {
            for (at, key) in keys {
                let held = kept.iter().find(|t| t.key == *key);
                let (shows, files) = match held.and_then(|t| t.shown.as_ref()) {
                    None => (ThumbShows::Pending, Arc::from("")),
                    Some((Preview::None, files)) => (ThumbShows::Nothing, Arc::clone(files)),
                    Some((Preview::Sample(_), files)) => (ThumbShows::Sound, Arc::clone(files)),
                    Some((Preview::Image(image), files)) => {
                        images.push(*image);
                        (ThumbShows::Image(images.len() - 1), Arc::clone(files))
                    }
                };
                out.push((*at, Thumb { shows, files }));
            }
        }
        self.builder.thumbs = kept;
        self.builder.images = images.into();
        if !missing.is_empty() {
            self.builder_link.send(Request::Thumbs(missing));
        }
        if let AppScreen::SkinBuilder(screen) = self.stack.top_mut() {
            screen.set_thumbs(Arc::new(thumbs));
        }
    }

    /// Keeps the picture of a play with the open profile. The thread that draws the HUD
    /// layouts' pictures makes it (ADR-0252).
    pub(super) fn follow_builder_picture(&mut self, now_ns: u64) {
        use crate::hud_preview::{Job, Shown, Stand};
        let start = self.preview_start(now_ns);
        let follows = self.preview_music(now_ns).is_some();
        let Some((name, profile)) = &self.builder.state.open else {
            self.layouts.preview.clear();
            self.builder.picture_of = None;
            return;
        };
        if self.builder.picture_of != Some(self.builder.revision)
            && let Some(start_ms) = start
            && let Some((map, _)) = self.layouts.preview_map.clone()
            && let Some(dirs) = crate::settings::Dirs::detect()
        {
            self.builder.picture_of = Some(self.builder.revision);
            let songs = self.settings.paths.songs.as_deref();
            let options = crate::loader::PlayOptions {
                hud_layout: slam_ui::hud_layout::Builtin::Stable.id().to_owned(),
                skin: crate::settings::skins::skin_path(songs, profile.base.as_deref()),
                skin_profile: songs.and_then(crate::settings::skins::skins_root).map(
                    |skins_root| crate::skin_profiles::ProfileChoice {
                        file: crate::skin_profiles::profile_file(&dirs.skin_profiles(), name),
                        skins_root,
                        beatmap_first: false,
                    },
                ),
                // The beatmap's own skin would hide what is chosen.
                beatmap_skins: false,
                skin_generation: self.builder.revision,
                ..super::play_options(&self.settings)
            };
            self.layouts.preview.show(Job {
                map,
                start_ms,
                follows,
                palette: Default::default(),
                options,
                sample_rate: slam_audio::DEFAULT_SAMPLE_RATE,
                // In the order of the modes: without the HUD and with it.
                layouts: vec![
                    Shown::Edited(Vec::new().into(), None),
                    Shown::Stored(
                        crate::hud_layouts::LayoutId::parse(
                            slam_ui::hud_layout::Builtin::Stable.id(),
                        )
                        .expect("a built-in id"),
                    ),
                ],
                revision: 0,
            });
        }
        let picture = match self.layouts.preview.stand() {
            Stand::Nothing => PlayPicture::None,
            Stand::Working => PlayPicture::Loading,
            Stand::Ready(_) => PlayPicture::Ready,
        };
        if let AppScreen::SkinBuilder(screen) = self.stack.top_mut() {
            screen.set_picture(picture);
        }
    }

    fn take_builder_state(&mut self, state: BuilderState) {
        // A source changed gives its own key; anything else may change every picture.
        let sources_only = match (&state.open, &self.builder.state.open) {
            (Some((name, new)), Some((was, old))) => {
                name == was && new.base == old.base && new.overrides != old.overrides
            }
            _ => false,
        };
        if !sources_only {
            self.builder.epoch = self.builder.epoch.wrapping_add(1);
        }
        self.builder.revision += 1;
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
        let candidate = match &self.builder.candidate {
            None => &self.builder.now,
            candidate => candidate,
        };
        [image(&self.builder.now), image(candidate)]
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
