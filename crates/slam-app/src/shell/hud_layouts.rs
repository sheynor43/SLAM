//! The HUD layouts screen on the update thread (ADR-0195): its input, the requests it sends
//! to the `slam-hud-layouts` thread and the list that comes back.

use std::sync::Arc;

use slam_ui::hud_editor::SaveProblem;
use slam_ui::hud_layout::Builtin;
use slam_ui::hud_screen::{
    Badge, HudMeasure, HudScreen, HudScreenLabels, LayoutRow, Message, Picture, ScreenEvent,
    ScreenLayout,
};
use slam_ui::i18n::FluentArgs;
use slam_ui::results::ResultsPlacement;
use slam_ui::screen::Nav;
use slam_ui::settings_screen::SettingsInput;

use super::{AppScreen, ScreenInput, ShellState, rows, settings_input};
use crate::hud_layouts::sprites::SkinRef;
use crate::hud_layouts::worker::{Reply, Request};
use crate::hud_layouts::{LayoutEntry, LayoutId, unique_copy_name};
use crate::hud_preview::{Job, PreviewLink, Shown, Stand};
use crate::loader::PlayOptions;

/// The layout the settings fall back to when the active one goes.
const FALLBACK: &str = "builtin:stable";

/// The layout that follows the skin's own one (ADR-0252).
const FROM_SKIN: &str = "builtin:skin";

/// What asks for an image file, and where the file chosen comes.
type ImagePicker = (
    Box<dyn Fn() + Send>,
    std::sync::mpsc::Receiver<std::path::PathBuf>,
);

/// Music that has not moved for this long is not followed.
const STILL_NS: u64 = 250_000_000;
/// How long a seek of the music takes at most.
const SETTLE_NS: u64 = 400_000_000;
/// How long after its beatmap the music is followed at most, ms.
const OVER_MS: f64 = 1_500.0;
/// The music starts fading out this long before the picture's end, ms.
const TURN_AHEAD_MS: f64 = 500.0;
/// The least of a beatmap worth starting over for, ms.
const LEAST_RUN_MS: f64 = 10_000.0;

/// Where the music starts over at the end of a beatmap `length` long, whose preview is at
/// `preview_ms` (negative: none): there, or earlier when too little would be left. `None`:
/// the beatmap is too short to go round.
fn turn_point(preview_ms: f64, length: f64) -> Option<f64> {
    let far = |start: &f64| length - start >= LEAST_RUN_MS;
    let preview = (preview_ms >= 0.0).then_some(preview_ms);
    preview.into_iter().chain([0.4 * length, 0.0]).find(far)
}

/// The music has started over by then.
const TURN_AGAIN_NS: u64 = 3_000_000_000;
/// About how long a scene takes to make, ms.
const SCENE_MS: f64 = 500.0;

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
    /// Lays the screen's texts out, in the language it was opened in.
    measure: Option<Box<HudMeasure>>,
    /// The open screen's layout. Boxed: the shell's state is moved about as it is built.
    layout: Option<Box<ScreenLayout>>,
    /// The elements of the lazer layout of the skin shown; `None` when it has none.
    skin_elements: Option<usize>,
    /// The skin the layouts are shown with, by its folder's name (`None`: the default one),
    /// while it is another than the settings'.
    pub(super) shown_skin: Option<Option<String>>,
    pub(super) preview: PreviewLink,
    /// The beatmap of the picture and where it starts: the one heard as the screen opened.
    pub(super) preview_map: Option<(std::path::PathBuf, f64)>,
    /// Where the music was heard last and since when it is there.
    heard: Option<(f64, u64)>,
    /// The pictures do not follow the music before this.
    follow_from_ns: u64,
    /// The music plays on long after the beatmap.
    over: bool,
    /// The music is not started over before this.
    turn_from_ns: u64,
    /// The editor stopped the music.
    held_music: bool,
    /// The list asked for as the screen opened has not come: the pictures wait for it.
    awaiting_list: bool,
    /// Goes up when the layouts' files may have changed.
    revision: u64,
    /// What the last job was made of besides the lists: the skin's files and the scales.
    preview_of: Option<(u64, u32, u32)>,
    /// Asks the player for a `.slamhud` file; `None` without a window.
    /// Asks for an image file for the editor; what was chosen.
    pub(super) pick_image: Option<ImagePicker>,
    pick_file: Option<Box<dyn Fn() + Send>>,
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

    /// A shell that knows where the layouts' files are, to open their folders.
    pub fn with_layout_store(mut self, store: crate::hud_layouts::LayoutStore) -> ShellState {
        self.layouts_store = Some(store);
        self
    }

    /// A shell that shows the layouts with the pictures of `link` (ADR-0252).
    pub fn with_hud_preview(mut self, link: PreviewLink) -> ShellState {
        self.layouts.preview = link;
        self
    }

    /// A shell whose Import button on the layouts screen calls `pick`, which asks for a file
    /// and imports it as if dropped on the window.
    pub fn with_layout_picker(mut self, pick: Box<dyn Fn() + Send>) -> ShellState {
        self.layouts.pick_file = Some(pick);
        self
    }

    /// A shell whose layout editor calls `pick` to ask for an image; the file chosen comes
    /// through `picked`.
    pub fn with_image_picker(
        mut self,
        pick: Box<dyn Fn() + Send>,
        picked: std::sync::mpsc::Receiver<std::path::PathBuf>,
    ) -> ShellState {
        self.layouts.pick_image = Some((pick, picked));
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
                note: self.layout_note(e),
                badge: match (e.builtin, e.independent) {
                    (true, _) => Badge::FollowsSkin,
                    (false, true) => Badge::Independent,
                    (false, false) => Badge::SkinSprites,
                },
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

    /// What a card says of its layout.
    fn layout_note(&self, entry: &LayoutEntry) -> String {
        let Some(l) = &self.localizer else {
            return String::new();
        };
        let key = match (Builtin::from_id(entry.id.as_str()), entry.independent) {
            (Some(Builtin::Stable), _) => "hud-layouts-about-stable",
            (Some(Builtin::Skin), _) => match self.layouts.skin_elements {
                Some(count) => {
                    let mut args = FluentArgs::new();
                    args.set("skin", self.shown_skin_title());
                    args.set("count", count);
                    return l.format("hud-layouts-about-skin", Some(&args)).into_owned();
                }
                None => "hud-layouts-about-skin-none",
            },
            (None, true) => "hud-layouts-about-independent",
            (None, false) => "hud-layouts-about-skin-sprites",
        };
        l.format(key, None).into_owned()
    }

    /// The folder name of the skin the layouts are shown with; `None`: the default skin.
    fn shown_skin(&self) -> Option<&str> {
        match &self.layouts.shown_skin {
            Some(skin) => skin.as_deref(),
            None => self.settings.skin.name.as_deref(),
        }
    }

    pub(super) fn default_skin_title(&self) -> String {
        self.localizer.as_ref().map_or_else(String::new, |l| {
            l.format("settings-option-default-skin", None).into_owned()
        })
    }

    pub(super) fn shown_skin_title(&self) -> String {
        self.shown_skin()
            .map_or_else(|| self.default_skin_title(), str::to_owned)
    }

    /// The names in the screen's skin list, the default skin first, and the one shown.
    pub(super) fn skin_choices(&self) -> (Arc<[Box<str>]>, usize) {
        let skins = self.rows.skins();
        let shown = self
            .shown_skin()
            .and_then(|name| skins.iter().position(|s| s == name));
        let names = std::iter::once(self.default_skin_title())
            .chain(skins.iter().cloned())
            .map(String::into_boxed_str)
            .collect();
        (names, shown.map_or(0, |i| i + 1))
    }

    /// The settings of a play with the skin the layouts are shown with.
    pub(super) fn shown_options(&self) -> PlayOptions {
        let mut options = self.play_options();
        // The stable layout is shown as it plays, whichever is active.
        options.meter_scale = self.live_settings().hud.stable_meter_scale;
        if let Some(skin) = &self.layouts.shown_skin {
            options.skin = crate::settings::skins::skin_path(
                self.settings.paths.songs.as_deref(),
                skin.as_deref(),
            );
            options.skin_profile = None;
        }
        options
    }

    /// Lays the open screen out for the window. Allocates: after new rows, a resize or
    /// another theme or language.
    pub(super) fn lay_out_layouts(&mut self, fresh_texts: bool) {
        let AppScreen::HudLayouts(screen) = self.stack.top() else {
            self.layouts.layout = None;
            return;
        };
        if fresh_texts || self.layouts.measure.is_none() {
            let Some(l) = &self.localizer else { return };
            let fonts = self
                .fonts
                .clone()
                .unwrap_or_else(|| Arc::new(slam_text::FontRegistry::with_builtin()));
            let labels = HudScreenLabels::from_localizer(l);
            self.layouts.measure = Some(Box::new(HudMeasure::new(fonts, &self.theme, &labels)));
        }
        let Some(measure) = &mut self.layouts.measure else {
            return;
        };
        let [width, height] = self.size;
        let layout = ScreenLayout::new(width, height, &self.theme, measure, screen.rows());
        self.layouts.layout = Some(Box::new(layout));
    }

    /// Puts the last list on the open screen, with row `selected`, or the one selected now.
    fn show_layout_rows(&mut self, selected: Option<usize>, now_ns: u64) {
        let (rows, active) = self.layout_rows();
        let AppScreen::HudLayouts(screen) = self.stack.top_mut() else {
            return;
        };
        let selected = selected.unwrap_or(screen.selected());
        screen.set_rows(rows, active, selected);
        self.lay_out_layouts(false);
        if let (AppScreen::HudLayouts(screen), Some(layout)) =
            (self.stack.top_mut(), &self.layouts.layout)
        {
            screen.reveal_selected(layout, now_ns);
        }
    }

    /// Keeps the pictures on the beatmap that is heard and on its place in it.
    fn follow_music(&mut self, now_ns: u64) {
        let file = self
            .menu_track
            .or_else(|| self.selected())
            // No music: any beatmap shows the layouts.
            .or(Some((0, 0)))
            .and_then(|(set, difficulty)| self.files.get(set)?.get(difficulty));
        if let Some(file) = file
            && self
                .layouts
                .preview_map
                .as_ref()
                .is_none_or(|(path, _)| *path != file.path)
        {
            self.layouts.preview_map = Some((file.path.clone(), f64::from(file.preview_ms)));
            self.layouts.preview_of = None;
            self.builder.forget_picture();
            self.editor.forget_picture();
            self.let_music_go(None);
        }
        // Music that stands still, paused or over, is not followed.
        let ms = self.menu_track.and(self.menu_track_ms);
        match (ms, self.layouts.heard) {
            (Some(ms), Some((last, _))) if ms == last => {}
            (Some(ms), _) => self.layouts.heard = Some((ms, now_ns)),
            (None, _) => self.layouts.heard = None,
        }
        let asked = self.layouts.preview.asked();
        let current = asked
            .zip(self.layouts.preview_map.as_ref())
            .is_some_and(|(job, (map, _))| job.map == *map);
        let length = self.layouts.preview.length().filter(|_| current);
        let ends = length.map_or(f64::INFINITY, |length| length + crate::hud_preview::TAIL_MS);
        // Long after the beatmap the picture goes round what it has instead of staying dark.
        self.layouts.over = ms.is_some_and(|ms| ms > ends + OVER_MS);
        if !current || self.editor.held_ms().is_some() {
            return;
        }
        if let Some(ms) = self.preview_music(now_ns) {
            self.layouts.preview.follow(ms);
        }
        // The music starts over with the beatmap, faded out as the picture gets dark.
        let plays = self.layouts.heard.is_some_and(|(_, at)| at == now_ns);
        let preview_ms = self.layouts.preview_map.as_ref().map_or(-1.0, |m| m.1);
        if plays
            && now_ns >= self.layouts.turn_from_ns
            && let Some((ms, length)) = ms.zip(length)
            && ms > ends - TURN_AHEAD_MS
            && let Some(start) = turn_point(preview_ms, length)
        {
            self.music_commands.turn_ms = Some(start);
            self.layouts.turn_from_ns = now_ns + TURN_AGAIN_NS;
        }
    }

    /// Where the music is in the beatmap of the pictures, while they go with it.
    pub(super) fn preview_music(&self, now_ns: u64) -> Option<f64> {
        let (ms, moved_ns) = self.layouts.heard?;
        (now_ns.saturating_sub(moved_ns) < STILL_NS
            && now_ns >= self.layouts.follow_from_ns
            && !self.layouts.over)
            .then_some(ms)
    }

    /// Where in the beatmap of the pictures a job for them starts: where the last one did,
    /// or a little ahead of the music, as the scene takes a while.
    pub(super) fn preview_start(&self, now_ns: u64) -> Option<f64> {
        let (map, start_ms) = self.layouts.preview_map.as_ref()?;
        Some(match self.layouts.preview.asked() {
            Some(asked) if asked.map == *map => asked.start_ms,
            _ => self
                .preview_music(now_ns)
                .map_or(*start_ms, |ms| ms + SCENE_MS),
        })
    }

    /// Stops the music as the editor holds its picture.
    pub(super) fn hold_music(&mut self, now_ns: u64) {
        // Just let go, it may not be heard yet.
        let heard = self.layouts.heard;
        let plays = heard.is_some_and(|(_, at)| now_ns.saturating_sub(at) < STILL_NS);
        if plays || now_ns < self.layouts.follow_from_ns {
            self.layouts.held_music = true;
            self.music_commands.hold = Some(true);
        }
    }

    /// The music the editor stopped plays on, from `at_ms` if it is told.
    pub(super) fn let_music_go(&mut self, at: Option<(f64, u64)>) {
        if !std::mem::take(&mut self.layouts.held_music) {
            return;
        }
        self.music_commands.hold = Some(false);
        if let Some((ms, now_ns)) = at {
            self.music_commands.seek_ms = Some(ms);
            // Until the music is there the picture goes by itself.
            self.layouts.follow_from_ns = now_ns + SETTLE_NS;
        }
    }

    /// Keeps the pictures on what the screen shows and tells it how far they are. Allocates
    /// only when something they are made of changed.
    fn follow_pictures(&mut self, now_ns: u64) {
        let editing = matches!(self.stack.top(), AppScreen::HudEditor(_));
        if !editing {
            self.let_music_go(None);
        }
        if editing
            || matches!(
                self.stack.top(),
                AppScreen::SkinBuilder(_) | AppScreen::HudLayouts(_)
            )
        {
            self.follow_music(now_ns);
        }
        if matches!(self.stack.top(), AppScreen::HudEditor(_)) {
            // The editor has the picture now; back here it is asked for anew.
            self.layouts.preview_of = None;
            return;
        }
        if matches!(self.stack.top(), AppScreen::SkinBuilder(_)) {
            self.layouts.preview_of = None;
            self.follow_builder_picture(now_ns);
            return;
        }
        if !matches!(self.stack.top(), AppScreen::HudLayouts(_)) {
            self.layouts.preview.clear();
            self.layouts.preview_map = None;
            self.layouts.preview_of = None;
            return;
        }
        let of = self.pictures_of();
        if self.layouts.preview_of != Some(of)
            && !self.layouts.awaiting_list
            && let Some(start_ms) = self.preview_start(now_ns)
            && let Some((map, _)) = self.layouts.preview_map.clone()
            && !self.layouts.entries.is_empty()
        {
            self.layouts.preview_of = Some(of);
            let job = Job {
                map,
                start_ms,
                follows: self.preview_music(now_ns).is_some(),
                palette: Default::default(),
                options: PlayOptions {
                    // The pictures do not depend on the active layout.
                    hud_layout: FALLBACK.to_owned(),
                    ..self.shown_options()
                },
                sample_rate: slam_audio::DEFAULT_SAMPLE_RATE,
                layouts: self
                    .layouts
                    .entries
                    .iter()
                    .map(|e| Shown::Stored(e.id.clone()))
                    .collect(),
                revision: self.layouts.revision,
            };
            self.layouts.preview.show(job);
        }
        let stand = self.layouts.preview.stand();
        if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
            let (picture, thumbs) = match stand {
                Stand::Nothing => (Picture::None, 0),
                Stand::Working => (Picture::Loading, 0),
                Stand::Ready(thumbs) => (Picture::Ready, thumbs),
            };
            screen.set_picture(picture, now_ns);
            screen.set_thumbs(thumbs);
        }
    }

    /// Opens the HUD layouts screen over the screen shown. Not over a play: its layout row
    /// applies there. Allocates, as a navigation.
    pub(super) fn open_hud_layouts(&mut self, now_ns: u64) {
        if self.playing() || matches!(self.stack.top(), AppScreen::HudLayouts(_)) {
            return;
        }
        self.close_settings(now_ns);
        let mut screen = HudScreen::new(now_ns);
        screen.set_hold_ns((self.settings.gameplay.hold_to_confirm_ms * 1e6) as u64);
        let (rows, active) = self.layout_rows();
        let selected = active.unwrap_or(0);
        screen.set_rows(rows, active, selected);
        self.layouts.shown_skin = None;
        self.layouts.awaiting_list = self.layouts_link.is_running();
        let (skins, shown) = self.skin_choices();
        screen.set_skins(skins, shown);
        // The disk may have changed since the last list.
        self.layouts_link.send(Request::List);
        self.describe_skin();
        self.navigate_screens(Nav::Push(AppScreen::HudLayouts(Box::new(screen))), now_ns);
        self.lay_out_layouts(true);
    }

    /// Shows the layouts with skin `i` of [`Self::skin_choices`].
    pub(super) fn show_with_skin(&mut self, i: usize) {
        let name = i.checked_sub(1).and_then(|i| self.rows.skins().get(i));
        // The settings' own skin comes back with its profile.
        self.layouts.shown_skin = (name != self.settings.skin.name.as_ref()).then(|| name.cloned());
        self.layouts.preview_of = None;
        self.describe_skin();
    }

    /// Says on the open layouts screen why an action was refused.
    fn refuse_layout(&mut self, message: Message) {
        if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
            screen.set_message(Some(message));
        }
    }

    /// What the pictures are made of besides the layouts and the skin's name: the skin's
    /// files and the scales.
    pub(super) fn pictures_of(&self) -> (u64, u32, u32) {
        let live = self.live_settings();
        (
            self.skin_generation,
            live.general.game_scale.to_bits(),
            live.hud.stable_meter_scale.to_bits(),
        )
    }

    /// Asks for the lazer layout of the skin shown, for its card.
    pub(super) fn describe_skin(&self) {
        let dir = self.shown_options().skin;
        self.layouts_link.send(Request::Describe(dir));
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
        let (AppScreen::HudLayouts(screen), Some(layout)) =
            (self.stack.top_mut(), &self.layouts.layout)
        else {
            return None;
        };
        let event = screen.input(input, layout, now_ns)?;
        self.layouts_event(event)
    }

    /// Typed text: a layout's new name, or the screen's letter keys.
    pub(super) fn layouts_type(&mut self, text: &str, now_ns: u64) {
        for c in text.chars() {
            let (AppScreen::HudLayouts(screen), Some(layout)) =
                (self.stack.top_mut(), &self.layouts.layout)
            else {
                return;
            };
            if let Some(event) = screen.input(SettingsInput::Type(c), layout, now_ns) {
                let _ = self.layouts_event(event);
            }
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

    fn layouts_event(&mut self, event: ScreenEvent) -> Option<Nav<AppScreen>> {
        self.ui_sounds.push(match event {
            ScreenEvent::Back => crate::menu_sounds::MenuSound::Back,
            _ => crate::menu_sounds::MenuSound::Click,
        });
        match event {
            ScreenEvent::Selected(_) => {}
            ScreenEvent::New => {
                let name = match &self.localizer {
                    Some(l) => l.format("hud-layouts-new-name", None).into_owned(),
                    None => "New layout".to_owned(),
                };
                let taken: Vec<String> = self
                    .layouts
                    .entries
                    .iter()
                    .map(|e| self.layout_title(e).to_lowercase())
                    .collect();
                let name = if taken.contains(&name.to_lowercase()) {
                    self.copy_name(&name, &taken)
                } else {
                    name
                };
                self.layouts_link.send(Request::Duplicate {
                    from: LayoutId::parse(FALLBACK)?,
                    name,
                    skin: self.skin_ref(),
                    sprites: false,
                });
            }
            ScreenEvent::Import => {
                if let Some(pick) = &self.layouts.pick_file {
                    pick();
                }
            }
            ScreenEvent::PreviewSkin(i) => {
                self.show_with_skin(i);
                let (skins, shown) = self.skin_choices();
                if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                    screen.set_skins(skins, shown);
                }
            }
            ScreenEvent::Edit(i) => {
                let id = self.layouts.entries.get(i)?.id.clone();
                self.edit_layout(id);
            }
            ScreenEvent::Back => return Some(Nav::Pop),
            ScreenEvent::Activate(i) => {
                let id = self.layouts.entries.get(i)?.id.as_str().to_owned();
                self.set_active_layout(id);
                let (_, active) = self.layout_rows();
                if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                    screen.set_active(active);
                }
            }
            ScreenEvent::Duplicate(i) => {
                let from = self.layouts.entries.get(i)?.id.clone();
                let AppScreen::HudLayouts(screen) = self.stack.top() else {
                    return None;
                };
                let rows = screen.rows();
                let name = rows.get(i)?.name.clone();
                let taken: Vec<String> = rows.iter().map(|r| r.name.to_lowercase()).collect();
                let name = self.copy_name(&name, &taken);
                let skin = self.skin_ref();
                self.layouts_link.send(Request::Duplicate {
                    from,
                    name,
                    skin,
                    sprites: true,
                });
            }
            ScreenEvent::Rename(i, name) => {
                let id = self.layouts.entries.get(i)?.id.clone();
                self.layouts_link.send(Request::Rename { id, name });
            }
            ScreenEvent::Export(i) => {
                let entry = self.layouts.entries.get(i)?;
                let (id, title) = (entry.id.clone(), self.layout_title(entry));
                let skin = self.skin_ref();
                self.layouts_link.send(Request::Export { id, title, skin });
            }
            ScreenEvent::Delete(i) => {
                let id = self.layouts.entries.get(i)?.id.clone();
                self.layouts.deleting = Some(id.clone());
                self.forget_copied(&id);
                self.layouts_link.send(Request::Delete(id));
            }
        }
        None
    }

    /// The skin a play would take now, for a copy or a package of a built-in layout.
    pub(super) fn skin_ref(&self) -> SkinRef {
        let options = self.shown_options();
        SkinRef {
            dir: options.skin,
            profile: options.skin_profile,
        }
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
                Reply::Listed { entries, select } => self.take_layout_list(entries, select, now_ns),
                // Offered only while the skin is still the one chosen (ADR-0198).
                Reply::LazerOffer { skin } => {
                    if self.can_offer_layout_of(&skin) {
                        self.layouts.lazer_offer = Some(skin);
                        self.show_notice(crate::import::TOAST_LAYOUT_OFFER, now_ns);
                    }
                }
                Reply::NoLazerLayout => {}
                Reply::SkinLayout(elements) => {
                    self.layouts.skin_elements = elements;
                    self.show_layout_rows(None, now_ns);
                }
                Reply::Opened { id, skin, layout } => {
                    self.open_editor(id, skin, *layout, now_ns);
                }
                Reply::NotOpened => self.refuse_layout(Message::Failed),
                Reply::Saved(saved) => self.editor_saved(saved),
                Reply::SaveNameTaken => self.editor_refused(SaveProblem::NameTaken),
                Reply::SaveFailed => self.editor_refused(SaveProblem::Failed),
                Reply::SpritesFailed => {
                    if let AppScreen::HudEditor(screen) = self.stack.top_mut() {
                        screen.action_failed();
                    }
                }
                Reply::Images { skin, names } => self.editor_images(&skin, names),
                Reply::ImageAdded {
                    id,
                    number,
                    at,
                    folder,
                    name,
                } => self.editor_image_added(&id, number, at, folder, &name),
                Reply::Brought { id, number, folder } => {
                    self.editor_brought(&id, number, folder);
                }
                Reply::Sprites { id, number, folder } => {
                    self.editor_sprites(&id, number, folder);
                }
                Reply::NameTaken => {
                    if let AppScreen::HudLayouts(screen) = self.stack.top_mut() {
                        screen.set_message(Some(Message::NameTaken));
                    }
                }
                Reply::Failed => {
                    self.layouts.deleting = None;
                    match self.stack.top_mut() {
                        AppScreen::HudLayouts(screen) => screen.set_message(Some(Message::Failed)),
                        AppScreen::HudEditor(screen) => screen.action_failed(),
                        _ => {}
                    }
                }
            }
        }
        self.follow_pictures(now_ns);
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

    fn take_layout_list(
        &mut self,
        entries: Vec<LayoutEntry>,
        select: Option<LayoutId>,
        now_ns: u64,
    ) {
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
        self.layouts.awaiting_list = false;
        self.layouts.revision += 1;
        self.layouts.preview_of = None;
        let selected = select.and_then(|id| self.layouts.entries.iter().position(|e| e.id == id));
        self.show_layout_rows(selected, now_ns);
    }
}

#[cfg(test)]
mod tests;
